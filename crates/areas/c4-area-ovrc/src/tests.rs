//! Everything against the stand-in of [`crate::testing`]. The list is section 9 of `native/OVRC.md`.
//! No test can reach the network or the real password store: in a test there is neither.

mod cameras;
mod control;
mod door;
mod entertainment;
mod found;
mod gear;
mod houses;
mod network;
mod newjob;
mod own;
mod people;
mod registering;
mod signing;
mod takeover;
mod updates;
mod watt;
mod wifi;

use crate::testing::*;
use crate::{dispatch, OPS};
use c4_ctx::{json, AreaError, AreaResult, Ctx, CtxConfig, Value};
use std::sync::Arc;

/// A program with the stand-in.
pub struct Desk {
    pub ctx: Ctx,
    pub stand: Arc<Stand>,
    pub drawer: Arc<Drawer>,
    pub dir: tempfile::TempDir,
}

impl Desk {
    pub fn new(start: Start) -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx::new(CtxConfig { data_dir: dir.path().into(), ..Default::default() });
        let drawer = Arc::<Drawer>::default();
        let stand = install_with(&ctx, start, Arc::default(), drawer.clone());
        Desk { ctx, stand, drawer, dir }
    }
    /// Signed in, with the dealer code.
    pub fn on() -> Desk {
        Desk::new(Start { signed_in: true, dealer_code: true })
    }
    pub fn off() -> Desk {
        Desk::new(Start::default())
    }
    /// The program is closed and opened again: the same password store, the same files, nothing in memory.
    pub fn opened_again(&self) {
        self.ctx.invalidate("");
        install_with(&self.ctx, Start::default(), self.stand.clone(), self.drawer.clone());
    }
    /// A second window of the program, with the same password store.
    pub fn beside(&self) -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx::new(CtxConfig { data_dir: dir.path().into(), ..Default::default() });
        install_with(&ctx, Start::default(), self.stand.clone(), self.drawer.clone());
        Desk { ctx, stand: self.stand.clone(), drawer: self.drawer.clone(), dir }
    }
    pub async fn run(&self, op: &str, args: Value) -> AreaResult {
        dispatch(op, args, &self.ctx).await
    }
    pub async fn ok(&self, op: &str, args: Value) -> Value {
        self.run(op, args.clone()).await.unwrap_or_else(|e| panic!("{op} {args}: {e:?}"))
    }
    pub async fn err(&self, op: &str, args: Value) -> AreaError {
        match self.run(op, args.clone()).await {
            Err(e) => e,
            Ok(v) => panic!("{op} {args} should not work: {v}"),
        }
    }
    pub async fn status(&self) -> Value {
        self.ok("status", json!({})).await
    }
    pub async fn sign_in(&self) -> AreaResult {
        self.run("sign_in", json!({ "email": EMAIL, "password": PASSWORD })).await
    }
    /// The token is not from a moment ago any more, and it runs out.
    pub fn runs_out_later(&self) {
        crate::Engine::of(&self.ctx).account.lock().unwrap().kept.token.at = 5;
        self.stand.runs_out();
    }
    pub fn logins(&self) -> usize {
        self.stand.count("POST v1/users/login")
    }
    /// What it was sent that is not a read and not the sign-in.
    pub fn changes(&self) -> Vec<String> {
        self.stand.changes().iter().filter(|a| !a.path.contains("v1/users/")).map(Asked::call).collect()
    }
    /// The number of the question that comes up.
    pub async fn asks(&self, op: &str, args: Value) -> Value {
        let e = self.err(op, args).await;
        assert_eq!((e.status, e.code.as_str()), (409, "needs_yes"), "{e:?}");
        e.detail.unwrap()["ask"].clone()
    }
    /// Ask, and the person says yes.
    pub async fn with_yes(&self, op: &str, args: Value) -> AreaResult {
        let ask = self.asks(op, args).await;
        self.run("answer", json!({ "ask": ask, "yes": true })).await
    }
}

/// `detail` of an error.
pub fn detail(e: &AreaError) -> Value {
    e.detail.clone().unwrap_or(Value::Null)
}
