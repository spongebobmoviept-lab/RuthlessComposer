//! The MCP protocol over the stdio transport, with no controller: an in-memory pipe stands
//! in for the client's stdin and stdout.

use c4_ctx::{Args, Ctx};
use c4_mcp::{stdio, Class, Options, Out, Server, Tool, ToolFuture};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf};

struct Client {
    to_server: WriteHalf<DuplexStream>,
    from_server: Lines<BufReader<ReadHalf<DuplexStream>>>,
    task: tokio::task::JoinHandle<()>,
}

/// Every tool in the list, and an AI that may change things.
fn can_change() -> Options {
    Options { access: Some(c4_ctx::AiAccess::Change), all_tools: true, ..Options::default() }
}

fn start(opts: Options) -> Client {
    start_with(opts, Vec::new())
}

fn start_with(opts: Options, extra: Vec<Tool>) -> Client {
    // No controller is configured: every tool that needs one answers not_connected.
    let server: Arc<Server> = Server::with_extra_tools(Ctx::new(Default::default()), opts, extra);
    let (ours, theirs) = tokio::io::duplex(1 << 20);
    let (their_read, their_write) = tokio::io::split(theirs);
    let (our_read, our_write) = tokio::io::split(ours);
    let task = tokio::spawn(async move { stdio::serve(server, BufReader::new(their_read), their_write).await });
    Client { to_server: our_write, from_server: BufReader::new(our_read).lines(), task }
}

impl Client {
    async fn send_raw(&mut self, line: &str) {
        self.to_server.write_all(line.as_bytes()).await.unwrap();
        self.to_server.write_all(b"\n").await.unwrap();
    }
    async fn send(&mut self, msg: Value) {
        self.send_raw(&msg.to_string()).await;
    }
    async fn next(&mut self) -> Value {
        let line = tokio::time::timeout(std::time::Duration::from_secs(10), self.from_server.next_line())
            .await
            .expect("an answer in time")
            .unwrap()
            .expect("the server is still there");
        assert!(!line.contains('\n'));
        serde_json::from_str(&line).expect("one JSON document per line")
    }
    async fn ask(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await;
        let r = self.next().await;
        assert_eq!(r["id"], id);
        assert_eq!(r["jsonrpc"], "2.0");
        r
    }
    async fn call(&mut self, id: i64, tool: &str, args: Value) -> Value {
        self.ask(id, "tools/call", json!({ "name": tool, "arguments": args })).await
    }
    /// Close our end and wait for the server to stop by itself.
    async fn finish(mut self) {
        self.to_server.shutdown().await.unwrap();
        drop(self.to_server);
        tokio::time::timeout(std::time::Duration::from_secs(10), self.task).await.expect("stops on EOF").unwrap();
    }
}

fn text(r: &Value) -> &str {
    r["result"]["content"][0]["text"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn initialize_list_and_call() {
    let mut c = start(can_change());
    let r = c
        .ask(1, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } }))
        .await;
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r["result"]["serverInfo"]["name"], "c4-mcp");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert!(r["result"]["instructions"].as_str().unwrap().contains("confirm_write"));
    // A notification gets no answer; the next answer on the wire belongs to the ping.
    c.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;
    assert_eq!(c.ask(2, "ping", json!({})).await["result"], json!({}));

    // An older client is answered in its own protocol version, an unknown one in ours.
    let r = c.ask(3, "initialize", json!({ "protocolVersion": "2024-11-05" })).await;
    assert_eq!(r["result"]["protocolVersion"], "2024-11-05");
    let r = c.ask(4, "initialize", json!({ "protocolVersion": "1999-01-01" })).await;
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");

    let r = c.ask(5, "tools/list", json!({})).await;
    let tools = r["result"]["tools"].as_array().unwrap();
    assert!(tools.len() >= 79, "{} tools", tools.len());
    let by_name = |n: &str| tools.iter().find(|t| t["name"] == n).unwrap_or_else(|| panic!("tool {n}"));
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        assert!(t["description"].as_str().unwrap().len() > 20, "{}", t["name"]);
    }
    let read = by_name("list_items");
    assert_eq!(read["annotations"]["readOnlyHint"], true);
    assert!(read["inputSchema"]["properties"]["confirm_write"].is_null());
    let write = by_name("remove_item");
    assert_eq!(write["annotations"]["readOnlyHint"], false);
    assert_eq!(write["annotations"]["destructiveHint"], true);
    assert_eq!(write["inputSchema"]["properties"]["confirm_write"]["type"], "boolean");
    assert!(write["description"].as_str().unwrap().starts_with("CHANGES THE LIVE PROJECT."));
    assert!(by_name("add_binding")["description"].as_str().unwrap().contains("UNTESTED LIVE"));
    assert!(by_name("send_device_command")["description"].as_str().unwrap().starts_with("CONTROLS A REAL DEVICE."));
    // c4_call can run a write op, so it must not be announced as read-only.
    assert_eq!(by_name("c4_call")["annotations"]["readOnlyHint"], false);

    // A tool that needs no controller answers.
    let r = c.call(6, "c4_status", json!({})).await;
    assert_ne!(r["result"]["isError"], true);
    let status: Value = serde_json::from_str(text(&r)).unwrap();
    assert_eq!(status["session"]["state"], "disconnected");
    assert_eq!(status["server"]["writes_need_confirm_write"], true);

    // No controller: a plain tool error, not a protocol error.
    let r = c.call(7, "list_items", json!({})).await;
    assert_eq!(r["result"]["isError"], true);
    assert!(text(&r).contains("[not_connected]"), "{}", text(&r));

    // A write without the confirmation is refused before anything else happens.
    let r = c.call(8, "add_room", json!({ "id_floor": 5, "name": "Den" })).await;
    assert_eq!(r["result"]["isError"], true);
    assert!(text(&r).contains("Nothing was changed"), "{}", text(&r));
    assert!(text(&r).contains("[needs_confirmation]"));

    // Wrong arguments are named.
    let r = c.call(9, "get_item", json!({})).await;
    assert_eq!(r["result"]["isError"], true);
    assert!(text(&r).contains("iditem"), "{}", text(&r));

    // Protocol errors.
    let r = c.call(10, "no_such_tool", json!({})).await;
    assert_eq!(r["error"]["code"], -32602);
    let r = c.ask(11, "no/such/method", json!({})).await;
    assert_eq!(r["error"]["code"], -32601);
    c.send_raw("{ this is not json").await;
    let r = c.next().await;
    assert_eq!(r["error"]["code"], -32700);
    assert!(r["id"].is_null());

    // The optional lists exist and are empty, so clients that ask do not see an error.
    assert_eq!(c.ask(12, "resources/list", json!({})).await["result"]["resources"], json!([]));
    assert_eq!(c.ask(13, "prompts/list", json!({})).await["result"]["prompts"], json!([]));
    c.finish().await;
}

#[tokio::test]
async fn a_batch_is_answered_as_a_batch() {
    let mut c = start(can_change());
    c.send(json!([
        { "jsonrpc": "2.0", "id": "a", "method": "ping" },
        { "jsonrpc": "2.0", "method": "notifications/initialized" },
        { "jsonrpc": "2.0", "id": "b", "method": "tools/call", "params": { "name": "c4_status", "arguments": {} } },
    ]))
    .await;
    let r = c.next().await;
    let list = r.as_array().expect("an array back");
    assert_eq!(list.len(), 2, "the notification has no answer");
    assert!(list.iter().any(|x| x["id"] == "a"));
    assert!(list.iter().any(|x| x["id"] == "b" && x["result"]["content"][0]["type"] == "text"));
    c.finish().await;
}

#[tokio::test]
async fn read_only_hides_and_refuses_everything_that_changes_something() {
    let mut c = start(Options { read_only: true, ..can_change() });
    let r = c.ask(1, "tools/list", json!({})).await;
    let tools = r["result"]["tools"].as_array().unwrap();
    assert!(tools.len() > 30);
    for t in tools {
        let name = t["name"].as_str().unwrap();
        assert!(
            t["annotations"]["readOnlyHint"] == true || ["c4_call", "c4_batch", "c4_undo"].contains(&name),
            "{name} is offered in read-only mode"
        );
    }
    for gone in ["add_room", "remove_item", "send_device_command", "save_project", "add_binding"] {
        assert!(!tools.iter().any(|t| t["name"] == gone), "{gone}");
        let r = c.call(2, gone, json!({ "confirm_write": true })).await;
        assert_eq!(r["result"]["isError"], true, "{gone}");
        assert!(text(&r).contains("[read_only]"), "{}", text(&r));
    }
    c.finish().await;
}

#[tokio::test]
async fn confirmation_can_be_switched_off_by_the_operator() {
    let mut c = start(Options { confirm_writes: false, ..can_change() });
    let r = c.ask(1, "tools/list", json!({})).await;
    let tools = r["result"]["tools"].as_array().unwrap();
    let add = tools.iter().find(|t| t["name"] == "add_room").unwrap();
    assert!(add["inputSchema"]["properties"]["confirm_write"].is_null());
    // The call now gets as far as the controller, which is not there.
    let r = c.call(2, "add_room", json!({ "id_floor": 5, "name": "Den" })).await;
    assert!(text(&r).contains("[not_connected]"), "{}", text(&r));
    c.finish().await;
}

fn slow<'a>(_s: &'a Server, _a: &'a Args) -> ToolFuture<'a> {
    Box::pin(async {
        tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        Ok(Out::Text("far too late".to_string()))
    })
}

#[tokio::test]
async fn slow_calls_do_not_block_the_line_and_can_be_cancelled() {
    let extra = Tool {
        name: "test_slow",
        title: "Slow",
        group: "test",
        class: Class::Local,
        destructive: false,
        idempotent: true,
        untested_live: false,
        description: "Waits for an hour. Only in this test.",
        params: Vec::new(),
        handler: slow,
        preview: None,
    };
    let mut c = start_with(can_change(), vec![extra]);
    c.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "test_slow", "arguments": {} } })).await;
    // The slow call is running; the line stays free for other requests.
    assert_eq!(c.ask(2, "ping", json!({})).await["result"], json!({}));
    let r = c.call(3, "c4_status", json!({})).await;
    assert_ne!(r["result"]["isError"], true);
    // Cancel it. A cancelled request gets no answer, so the next thing on the wire is the
    // answer to the ping. Cancelling something unknown is not an error either.
    c.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 1, "reason": "test" } })).await;
    c.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 999 } })).await;
    assert_eq!(c.ask(4, "ping", json!({})).await["result"], json!({}));
    // With nothing left running the server stops as soon as the client goes away. Had the
    // cancel not worked, this would wait for the hour-long call and time out.
    c.finish().await;
}

#[tokio::test]
async fn a_call_that_takes_too_long_is_stopped_and_says_so() {
    let extra = Tool {
        name: "test_slow",
        title: "Slow",
        group: "test",
        class: Class::Local,
        destructive: false,
        idempotent: true,
        untested_live: false,
        description: "Waits for an hour. Only in this test.",
        params: Vec::new(),
        handler: slow,
        preview: None,
    };
    let opts = Options { call_timeout: std::time::Duration::from_millis(200), ..can_change() };
    let mut c = start_with(opts, vec![extra]);
    let r = c.call(1, "test_slow", json!({})).await;
    assert_eq!(r["result"]["isError"], true);
    assert!(text(&r).contains("[timeout]"), "{}", text(&r));
    c.finish().await;
}
