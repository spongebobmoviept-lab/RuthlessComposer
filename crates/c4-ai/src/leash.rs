//! What this program starts ends with it, however it ends itself: also when it is killed and can do nothing any more.
//!
//! Mac and Linux: a small shell stands beside it and waits at a pipe whose other end only this program has. The system closes that
//! end however the program goes, and then the shell ends the whole group. (Linux could send a signal by itself, but only to the
//! direct child, and it goes by the thread that started it; a Mac has nothing like it.) Windows: a job, which ends everything in
//! it with its last handle. There a program also counts whose parent is gone already.
//!
//! Only what is given to [`Leash::hold`] is ever ended, and what that started itself. An AI that a person started and that joins
//! through `composer --mcp` is not among it.

pub use own::Leash;

#[cfg(unix)]
mod own {
    use std::io::Write;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    /// The first line is the group. A second line: it is over, nobody has to be ended. No second line: this program is gone.
    const WATCH: &str = r#"read -r group || exit 0; read -r over && exit 0; kill -s KILL -- "-$group""#;

    pub struct Leash { watch: Option<Child>, group: Option<i32> }
    impl Leash {
        /// Before the program is started: nothing is lost in between then.
        pub fn new() -> Leash {
            // A group of its own: whoever ends this program with its group does not end the one that has to clean up.
            let watch = Command::new("/bin/sh").args(["-c", WATCH, "composer-watch"]).env_clear().current_dir("/").process_group(0).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            if let Err(e) = &watch { tracing::warn!("nobody watches over what is started: {e}") }
            Leash { watch: watch.ok(), group: None }
        }
        /// `id`: a program that was started with `process_group(0)` and was not waited for yet.
        pub fn hold(&mut self, id: u32) {
            let Some(id) = i32::try_from(id).ok().filter(|i| *i > 1) else { return };
            self.group = Some(id);
            if let Some(to) = self.watch.as_mut().and_then(|w| w.stdin.as_mut()) { let _ = to.write_all(format!("{id}\n").as_bytes()); }
        }
        /// Ends all of it now. `false`: it cannot do that here.
        pub fn end(&mut self) -> bool {
            unsafe extern "C" { fn kill(process: i32, signal: i32) -> i32; }
            const KILL: i32 = 9;
            // SAFETY: a plain call of the system. The number is never 0 or 1, which would mean something else.
            if let Some(g) = self.group.take() { unsafe { kill(-g, KILL) }; }
            if let Some(mut w) = self.watch.take() {
                if let Some(mut to) = w.stdin.take() { let _ = to.write_all(b"\n"); }
                // It ends at once; somebody has to take note of it.
                let _ = std::thread::Builder::new().name("watch over".into()).spawn(move || w.wait());
            }
            true
        }
    }
}

#[cfg(windows)]
mod own {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct Limits { process_time: i64, job_time: i64, flags: u32, least: usize, most: usize, processes: u32, affinity: usize, priority: u32, scheduling: u32, io: [u64; 6], process_memory: usize, job_memory: usize, process_peak: usize, job_peak: usize }
    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(size_of::<Limits>() == 144);
    const EXTENDED_LIMITS: i32 = 9;
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const TERMINATE_AND_SET_QUOTA: u32 = 0x0101;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(security: *const c_void, name: *const u16) -> isize;
        fn SetInformationJobObject(job: isize, class: i32, info: *const c_void, size: u32) -> i32;
        fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
        fn TerminateJobObject(job: isize, code: u32) -> i32;
        fn OpenProcess(access: u32, inherit: i32, id: u32) -> isize;
        fn CloseHandle(handle: isize) -> i32;
    }

    /// The job, and whether something is in it.
    pub struct Leash { job: Option<isize>, held: bool }
    impl Leash {
        /// Before the program is started.
        pub fn new() -> Leash {
            // SAFETY: plain calls of the system, `l` is as long as is said. The handle goes to no child: it was made without that.
            let job = unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                let l = Limits { flags: KILL_ON_JOB_CLOSE, ..Default::default() };
                if job != 0 && SetInformationJobObject(job, EXTENDED_LIMITS, (&raw const l).cast(), size_of::<Limits>() as u32) == 0 { CloseHandle(job); 0 } else { job }
            };
            if job == 0 { tracing::warn!("nobody watches over what is started: {}", std::io::Error::last_os_error()) }
            Leash { job: Some(job).filter(|j| *j != 0), held: false }
        }
        /// `id`: a program that was just started and is still held by its `Child`, so that the number is no other one's. What it
        /// starts from now on is in it too.
        pub fn hold(&mut self, id: u32) {
            let Some(job) = self.job else { return };
            // SAFETY: plain calls of the system with handles that are open.
            unsafe {
                let p = OpenProcess(TERMINATE_AND_SET_QUOTA, 0, id);
                if p == 0 { return tracing::warn!("nobody watches over program {id}: {}", std::io::Error::last_os_error()) }
                self.held = AssignProcessToJobObject(job, p) != 0;
                if !self.held { tracing::warn!("nobody watches over program {id}: {}", std::io::Error::last_os_error()) }
                CloseHandle(p);
            }
        }
        /// Ends all of it now. `false`: it cannot do that here.
        pub fn end(&mut self) -> bool {
            let Some(job) = self.job.take() else { return false };
            // SAFETY: the handle is open, and nobody has it after this.
            unsafe { let done = self.held && TerminateJobObject(job, 1) != 0; CloseHandle(job); done }
        }
    }
}

impl Default for Leash { fn default() -> Self { Self::new() } }
impl Drop for Leash { fn drop(&mut self) { self.end(); } }

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::Command;

    #[test]
    fn only_what_it_holds_is_ended() {
        let sleep = || Command::new("sleep").arg("30").process_group(0).spawn().unwrap();
        let (mut mine, mut other) = (sleep(), sleep());
        let mut l = Leash::new();
        l.hold(mine.id());
        assert!(mine.try_wait().unwrap().is_none(), "it runs until somebody ends it");
        l.end();
        assert_eq!(mine.wait().unwrap().signal(), Some(9));
        assert!(other.try_wait().unwrap().is_none());
        // Nothing was given to it: nothing is ended.
        drop(Leash::new());
        assert!(other.try_wait().unwrap().is_none());
        other.kill().unwrap();
        other.wait().unwrap();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const NO_WINDOW: u32 = 0x0800_0000;

    /// The real program hangs below one that is gone already: nothing that goes from parent to child finds it.
    #[test]
    fn a_program_whose_parent_has_ended_ends_too() {
        let runs = |id: u32| { let o = Command::new("tasklist").args(["/NH", "/FI", &format!("PID eq {id}")]).creation_flags(NO_WINDOW).output().unwrap(); String::from_utf8_lossy(&o.stdout).contains(&id.to_string()) };
        let mut l = Leash::new();
        // It starts the other one only when it is told to, and by then it is held.
        let mut parent = Command::new("powershell").args(["-NoProfile", "-Command", "$null = [Console]::In.ReadLine(); (Start-Process ping -ArgumentList '-n','60','127.0.0.1' -WindowStyle Hidden -PassThru).Id"]).creation_flags(NO_WINDOW).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        l.hold(parent.id());
        parent.stdin.take().unwrap().write_all(b"go\r\n").unwrap();
        let said = parent.wait_with_output().unwrap();
        let id: u32 = String::from_utf8_lossy(&said.stdout).trim().parse().expect("the number of the program");
        assert!(runs(id), "it goes on without its parent");
        assert!(l.end());
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!runs(id), "it still runs");
    }
}
