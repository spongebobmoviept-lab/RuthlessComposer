//! Programming, part 2.
//!
//! * `pane.rs`: the Actions pane beside the script: every device, variable and agent, and all that
//!   each can do. An action goes into the script by dragging, by double click, by Enter or with Add.
//! * `rows.rs`: the list of what the selected thing can do, with the fields of the picked row right under it.
//! * `form.rs`: the fields of one action.
//! * `make.rs`: Add Variable, Add Timer, Add Macro.
//! * `find.rs`, `lists.rs`, `history.rs`, `swap.rs`: the Find page.
//! * `data.rs`: the shapes of the answers.
mod data;
mod find;
mod form;
mod history;
mod lists;
mod make;
mod pane;
mod rows;
mod swap;

use area::{Call, Cx, Module, Step, Value, op_set};

pub fn module() -> Module {
    Module::new().area(pane::Actions::default()).area(find::Find::default())
        .ops(op_set!(c4_area_find)).ops(op_set!(c4_area_programming)).ops(op_set!(c4_area_agents)).ops(op_set!(c4_area_connections)).ops(op_set!(c4_area_system))
}

/// Ops of the find area answer how to take themselves back. Without that there is no undo.
fn remember(cx: &mut Cx, title: impl Into<String>, answer: &Value) {
    let calls = |k: &str| -> Vec<Call> {
        answer[k].as_array().into_iter().flatten().filter_map(|c| Some(Call::new(c["area"].as_str()?, c["op"].as_str()?, c["args"].clone()))).collect()
    };
    let back = calls("undo");
    if !back.is_empty() { cx.undo.push(Step { title: title.into(), back, again: calls("redo") }) }
}
fn count(n: usize, one: &str, many: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{n} {many}") } }
