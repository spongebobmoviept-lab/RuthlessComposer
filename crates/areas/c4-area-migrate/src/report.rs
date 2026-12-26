//! What was done and what is left, as a text a person can keep.
use crate::state::{Is, Saved, Step, Whole};
use crate::wires::At;
use c4_ctx::{AreaResult, Ctx};

fn steps(t: &mut String, head: &str, list: &[Step]) {
    if list.is_empty() { return }
    *t += &format!("\n{head}\n");
    for s in list {
        let is = match s.is { Is::Done => "done", Is::Skipped => "not needed", Is::ByHand => "BY HAND", Is::Asks => "WAITS FOR YOU", Is::Failed => "FAILED", Is::Running => "BROKEN OFF", Is::Waiting => "not reached" };
        *t += &format!("  [{is}] {}{}{}\n", s.title, if s.said.is_empty() { "" } else { ": " }, s.said);
    }
}
pub fn text(s: &Saved) -> String {
    let end = match s.is { Whole::Done => "Finished.", Whole::BackDone => "Taken back. The old controller is in use again.", Whole::Asks => "Waits for you.", Whole::Failed => "Stopped at a failure.", Whole::BackFailed => "The way back stopped at a failure.", Whole::Stopped => "Stopped.", Whole::Running | Whole::GoingBack => "Not finished." };
    let c = |c: &crate::state::Side| format!("{} ({}, {}, version {})", c.name, c.model, c.address, c.version);
    let mut t = format!("Move to a new controller\n{}\n\nProject:  {}\nFrom:     {}\nTo:       {}\nBegan:    {}\nEnded:    {}\nBackup:   {}\n", end, s.project, c(&s.old), c(&s.new), s.began, s.ended, if s.backup.is_empty() { "none yet" } else { &s.backup });
    if !s.file.is_empty() { t += &format!("          {}\n", s.file) }
    let (old, new) = s.stand();
    t += &format!("\nHow they stand\n  {old}\n  {new}\n");
    if !s.way().is_empty() { t += &format!("  {}\n", s.way()) }
    steps(&mut t, "Steps", &s.steps);
    steps(&mut t, "The way back", &s.back);
    if s.is == Whole::BackDone { return t }
    let left: Vec<&Step> = s.steps.iter().filter(|x| x.is == Is::ByHand).collect();
    if !left.is_empty() || !s.alone.is_empty() {
        t += "\nLeft for you\n";
        for x in left { t += &format!("  - {}\n", x.said) }
        for a in &s.alone { t += &format!("  - Connect by hand: {} ({}) was on \"{}\" of {}. {}\n", a.other_name, a.class, a.old_name, s.old.name, a.why) }
    }
    if !s.wires.is_empty() {
        t += "\nConnections\n";
        for w in &s.wires {
            let at = match w.at { At::New => "moved", At::Old => "still on the old one", At::Left => "left on purpose", At::Nowhere => "ON NEITHER" };
            t += &format!("  [{at}] {}: from \"{}\" to \"{}\" ({})\n", w.other_name, w.old_name, w.new_name, w.class);
        }
    }
    if !s.warnings.is_empty() { t += "\nGood to know\n"; for w in &s.warnings { t += &format!("  - {w}\n") } }
    t
}
/// Beside the state, one file for each move.
pub fn write(ctx: &Ctx, s: &Saved) -> AreaResult<String> {
    let f = ctx.data_dir(crate::KEY)?.join(format!("report {}.txt", s.id));
    std::fs::write(&f, text(s))?;
    Ok(f.to_string_lossy().into())
}
