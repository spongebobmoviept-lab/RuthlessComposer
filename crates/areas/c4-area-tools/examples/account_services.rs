//! Account Services as a person, on a **sealed** test controller only (`app/tools/sealed.sh run legacy-3 ..`).
//!
//!     account_services state
//!     account_services register 0000000000 | check_in | unregister <the controller's name>
//!     account_services look_only
//!
//! Prints the answers, and what the log says about it.
use c4_ctx::log::{log, Filter};
use c4_ctx::{json, Ctx, Program, Run, Value};

#[tokio::main]
async fn main() {
    let sealed = std::env::var("C4_SEALED").unwrap_or_default();
    assert!(sealed.starts_with("legacy-") && std::env::var("C4_HOST").as_deref() == Ok("127.0.0.1"), "only on a sealed controller of this job");
    c4_ctx::log::install();
    let p = Program::new(Ctx::from_env(), vec![c4_ctx::op_set!(c4_area_tools)]);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = |op: &'static str, a: Value| {
        let p = p.clone();
        async move {
            let r = p.run("tools", op, a, Run::person(0)).await;
            match &r {
                Ok(v) => println!("{op}: {v:#}"),
                Err(e) => println!("{op}: ERROR [{}] {}", e.code, e.message),
            }
            r.ok()
        }
    };
    p.ctx().director().await.unwrap();
    match args[0].as_str() {
        "state" => drop(run("account_state", json!({})).await),
        "look_only" => {
            p.ctx().set_read_only(true).unwrap();
            run("account_state", json!({})).await;
            for j in ["register", "check_in", "unregister"] {
                run("account_ask", json!({ "do": j })).await;
            }
            p.ctx().set_read_only(false).unwrap();
        }
        job => {
            if run("account_ask", json!({ "do": job })).await.is_some() {
                let q = run("account_questions", json!({})).await.unwrap();
                let mut a = json!({ "ask": q["questions"][0]["ask"], "yes": true });
                if let Some(x) = args.get(1) {
                    a[if job == "register" { "code_secret" } else { "typed" }] = json!(x);
                }
                run("account_answer", a).await;
            }
        }
    }
    println!("--- log");
    for e in log().find(&Filter::default(), 5000).iter().map(|e| e.line()) {
        if ["SendToDevice", "Account Services", "account_"].iter().any(|w| e.contains(w)) {
            println!("{e}");
        }
    }
}
