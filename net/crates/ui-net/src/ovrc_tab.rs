//! The tab OvrC: every customer of the dealer, connected or not. What stands in it is `ovrc.rs`; this is only its place
//! in the program. The Network page has the same [`Shared`], for the device that is open there.
use crate::Go;
use crate::ovrc::Shared;
use area::{Area, Command, Cx, Msg, json};
use egui::Ui;
use kit::Icon;

/// Composer's name for the place where a controller is registered.
const ACCOUNT: &str = "ovrc.account_services";
const HOUSE: &str = "ovrc.this_house";
const NEW: &str = "ovrc.new_customer";
/// Another dealer's system becomes his.
const TAKE: &str = "ovrc.takeover";

pub struct OvrcTab { ovrc: Shared }
impl OvrcTab { pub fn new(ovrc: Shared) -> OvrcTab { OvrcTab { ovrc } } }

impl Area for OvrcTab {
    fn key(&self) -> &'static str { "ovrc" }
    fn name(&self) -> &'static str { "OvrC" }
    fn icon(&self) -> Icon { Icon::Cloud }
    /// Right after Network (72).
    fn order(&self) -> i32 { 73 }
    fn alone(&self) -> bool { true }
    fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut go = None;
        self.ovrc.borrow_mut().ui(ui, cx, &mut go);
        // The one thing here that leads to the Network page: the outlets of a WattBox on this network.
        if let Some(Go::Outlets(ip)) = go { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "outlets", data: json!({ "address": ip }) }) }
    }
    fn anywhere(&self) -> Vec<Command> {
        vec![
            Command::new(ACCOUNT, "Register through OvrC...", Icon::Account).menu("Tools").about("Registers the connected controller through OvrC. It asks before anything is sent. For the 10-digit code instead, use Account Services."),
            Command::new(HOUSE, "This House in OvrC", Icon::Site).about("Shows the house of the connected controller in the tab OvrC"),
            Command::new(NEW, "New Customer in OvrC...", Icon::Add).about("One job, step by step: the customer, his location, the controller, his Control4 account"),
            Command::new(TAKE, "Take Over a System...", Icon::Key).about("Makes a system yours that another dealer looked after, step by step, in the tab OvrC"),
        ]
    }
    fn commands(&self, _: &Cx) -> Vec<Command> { self.anywhere() }
    fn run(&mut self, id: &str, _: &mut Cx) {
        match id { ACCOUNT => self.ovrc.borrow_mut().account_services(), HOUSE => self.ovrc.borrow_mut().this_house(), TAKE => self.ovrc.borrow_mut().take_over(), NEW => self.ovrc.borrow_mut().new_customer(), _ => {} }
    }
    fn accepts(&self, m: &Msg) -> bool { matches!(m, Msg::Other { to: "ovrc", .. }) }
    /// Another area sends `Msg::Show("ovrc")` first, then `what`: `this_house`, `control` (its part Control) or `register`, all for the connected controller;
    /// `takeover` with the `address`, `name` and `mac` of the controller it is about, as far as they are known; `open` with a `location`.
    fn receive(&mut self, m: Msg, _: &mut Cx) {
        let Msg::Other { what, data, .. } = m else { return };
        match what { "this_house" => self.ovrc.borrow_mut().this_house(), "register" => self.ovrc.borrow_mut().account_services(), "takeover" => self.ovrc.borrow_mut().take_over_known(&data), "open" => self.ovrc.borrow_mut().open_house(data["location"].as_str().unwrap_or("")), "control" => self.ovrc.borrow_mut().control_part(), _ => {} }
    }
}
