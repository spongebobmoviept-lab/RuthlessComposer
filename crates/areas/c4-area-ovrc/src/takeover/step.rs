//! What Entertainment, the people and your own page have in common: one look, and one change with its question.
use super::change::What;
use super::{told, Todo as Any, Went};
use crate::way::Tries;
use crate::wire::{Call, Id, Rest};
use crate::{soft, Desk};
use c4_ctx::{AreaResult, Value};

/// One change, made from what was read a moment ago.
#[derive(Default)]
pub(super) struct Step {
    pub on: Vec<String>,
    pub body: Value,
    /// Whom or what the question is about.
    pub name: String,
    pub says: String,
    pub warnings: Vec<String>,
    /// What the person has to type.
    pub typed: Option<String>,
    /// What is busy meanwhile.
    pub busy: String,
    /// What was there before, for putting it back.
    pub keep: Option<(&'static str, Id, Value)>,
    /// The answers that are old after it.
    pub stale: Vec<String>,
}

impl Desk {
    /// One look, kept for a minute.
    pub(super) async fn look(&self, about: &str, what: Rest, on: &[&str], ask: &[(&'static str, String)], again: bool) -> AreaResult<Value> {
        let mut key = format!("{about}:{}:{}", what.path(), on.join("/"));
        ask.iter().for_each(|(k, v)| key += &format!("&{k}={v}"));
        let call = Call::Rest { what, on: on.iter().map(|s| s.to_string()).collect(), ask: ask.to_vec(), body: None };
        Ok(self.got(&key, 60, again, call, Tries::Once).await?.v.clone())
    }
    /// The same, for what a device may not have.
    pub(super) async fn look_soft(&self, about: &str, what: Rest, on: &[&str], ask: &[(&'static str, String)], again: bool) -> AreaResult<Option<Value>> {
        soft(self.look(about, what, on, ask, again).await)
    }
    /// A look that is not kept anywhere: a picture, a sign-in, a link.
    pub(super) async fn look_once(&self, what: Rest, on: &[&str], ask: &[(&'static str, String)], body: Option<Value>) -> AreaResult<Value> {
        let call = Call::Rest { what, on: on.iter().map(|s| s.to_string()).collect(), ask: ask.to_vec(), body };
        Ok(self.ask(call, Tries::Once).await?)
    }

    /// Ask, keep the old one, send it once.
    pub(super) async fn step(&self, t: &Any, what: Rest, s: Step, said: &Option<String>) -> AreaResult<Went> {
        self.asked(t, said, &s.name, &s.says, s.warnings, s.typed)?;
        let _busy = self.begin(&s.busy)?;
        let r = self.prepared(What::Rest { what, on: s.on, body: s.body })?;
        if let Some((k, id, v)) = s.keep {
            self.keep_record(k, &id, v)?;
        }
        let went = self.send(r).await;
        // After a no as well: it may have been said because something is different by now.
        self.stale(&s.stale.iter().map(String::as_str).collect::<Vec<_>>());
        went
    }
    /// The same for a change nobody can look at afterwards.
    pub(super) async fn step_told(&self, t: &Any, what: Rest, s: Step, said: &Option<String>, says: &str) -> AreaResult {
        Ok(told(&self.step(t, what, s, said).await?, None, says, c4_ctx::json!({})))
    }
}
