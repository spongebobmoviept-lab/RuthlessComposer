//! What the programming panes tell each other. The fields are those of the ops of
//! `c4-area-programming`, so an [`Action`] goes to `add_step` as it is.
use crate::{Value, json};
use kit::Icon;

/// One event of one item, or of one variable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventRef {
    pub device: i64,
    pub event: i64,
    pub variable: Option<i64>,
    /// The sentence shown above the script: "When the Kitchen->Lights turns on".
    pub title: String,
}

/// Where a step goes: inside `parent` (0: at the top level), before the step `before` (0: at the end).
/// A `parent` below zero is the Else of that If, which is made when a step goes there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScriptPos { pub parent: i64, pub before: i64 }
impl ScriptPos {
    /// Added to the arguments of an op: `parent`, `before`, `otherwise`.
    pub fn put(self, mut args: Value) -> Value {
        (args["parent"], args["before"]) = (json!(self.parent.abs()), json!(self.before));
        if self.parent < 0 { args["otherwise"] = json!(true) }
        args
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StepKind { #[default] Command, If, While, Else, And, Or, Break, Stop, Delay, Comment }
impl StepKind {
    pub fn icon(self) -> Icon {
        match self {
            StepKind::Command => Icon::Command, StepKind::If | StepKind::And | StepKind::Or => Icon::Conditional, StepKind::While => Icon::Loop,
            StepKind::Else => Icon::Else, StepKind::Break => Icon::Break, StepKind::Stop => Icon::Halt, StepKind::Delay => Icon::Delay, StepKind::Comment => Icon::Comment,
        }
    }
    /// Steps can stand inside it.
    pub fn holds(self) -> bool { matches!(self, StepKind::If | StepKind::While | StepKind::Else) }
}

/// Something that can become a step of a script. Dragged with the kind `"action"` and this as data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub device: i64,
    pub variable: Option<i64>,
    /// The key that `programming/actions` gave for it.
    pub key: String,
    /// The parameter values, by name.
    pub values: Value,
    /// A condition used as a loop (While) instead of an If.
    pub looped: bool,
    pub kind: StepKind,
    /// The sentence the script will show.
    pub sentence: String,
}
impl Action {
    /// The `action` argument of `add_step`, `update_step` and `preview`.
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "device": self.device, "key": self.key });
        if let Some(x) = self.variable { v["variable"] = json!(x) }
        if !self.values.is_null() { v["values"] = self.values.clone() }
        if self.looped { v["loop"] = json!(true) }
        v
    }
}
