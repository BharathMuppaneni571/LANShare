//! Keeps this computer from falling asleep while another device watches, listens, downloads or uploads. The screen may still
//! turn off. Closing the lid or choosing Sleep still works.

use crate::{St, activity};
use std::{collections::HashMap, sync::atomic::Ordering, time::{Duration, Instant}};

/// A player reads ahead and is then quiet, and the next episode may take a moment.
const LINGER: Duration = Duration::from_secs(10 * 60);
/// A film that was paused and forgotten keeps its connection open. That's not being used.
const FORGOTTEN: Duration = Duration::from_secs(30 * 60);

/// Tells from what is being moved whether someone needs this computer.
#[derive(Default)]
struct Watch {
    seen: HashMap<u64, (u64, Instant)>, // what was moved for each job, and since when it's that much
    used: Option<Instant>,
}

impl Watch {
    fn needed(&mut self, jobs: &[(u64, u64)], now: Instant) -> bool {
        self.seen.retain(|id, _| jobs.iter().any(|j| j.0 == *id));
        for &(id, done) in jobs {
            let at = self.seen.entry(id).or_insert((done, now));
            if at.0 != done { *at = (done, now) }
            if now - at.1 < FORGOTTEN { self.used = Some(now) }
        }
        self.used.is_some_and(|at| now - at < LINGER)
    }
}

/// On a thread of its own: Windows ties the request to the thread that made it.
pub fn start(s: St) {
    std::thread::spawn(move || {
        let (mut watch, mut hold) = (Watch::default(), Hold::default());
        loop {
            let mut jobs = activity::moved(&s);
            if s.sending.load(Ordering::Relaxed) > 0 { jobs.push((0, s.sent.load(Ordering::Relaxed))) } // from one device to another, by way of this one
            let needed = watch.needed(&jobs, Instant::now());
            hold.set(needed && s.cfg.lock().unwrap().awake);
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

#[cfg(windows)]
#[derive(Default)]
struct Hold(u32);

#[cfg(windows)]
impl Hold {
    fn set(&mut self, on: bool) {
        use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        let want = match on {
            false => ES_CONTINUOUS,
            true if sleeps_anyway() => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
            true => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
        };
        if want != self.0 && (on || self.0 != 0) {
            unsafe { SetThreadExecutionState(want) };
            self.0 = want;
        }
    }
}

/// Laptops with Modern Standby that run on battery sleep five minutes after the screen went off, whatever programs ask for.
/// Only a screen that stays on prevents that.
#[cfg(windows)]
fn sleeps_anyway() -> bool {
    use windows_sys::Win32::System::Power::{GetPwrCapabilities, GetSystemPowerStatus, SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS};
    unsafe {
        let (mut can, mut now): (SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS) = (std::mem::zeroed(), std::mem::zeroed());
        GetSystemPowerStatus(&mut now) != 0 && now.ACLineStatus == 0 && GetPwrCapabilities(&mut can) != 0 && can.AoAc != 0
    }
}

/// A program that comes with the system keeps it awake for as long as `cat` runs, which ends when this one lets go of it or is gone.
#[cfg(not(windows))]
#[derive(Default)]
struct Hold(Option<std::process::Child>);

#[cfg(not(windows))]
impl Hold {
    fn set(&mut self, on: bool) {
        use std::process::{Command, Stdio};
        if let Some(c) = self.0.as_mut().filter(|_| !on) {
            drop(c.stdin.take());
            let _ = c.wait();
            self.0 = None;
        }
        if !on || self.0.is_some() { return }
        let (program, options): (&str, &[&str]) = if cfg!(target_os = "macos") { ("/usr/bin/caffeinate", &["-i"]) }
            else { ("systemd-inhibit", &["--what=idle:sleep", "--who=LAN Share", "--why=Another device is using shared files", "--mode=block"]) };
        self.0 = Command::new(program).args(options).arg("cat").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn awake_while_it_is_used() {
        let (mut w, start) = (Watch::default(), Instant::now());
        let at = |min: u64| start + Duration::from_secs(min * 60);
        assert!(!w.needed(&[], at(0)), "nobody is there");
        assert!(w.needed(&[(1, 0)], at(1)));
        assert!(w.needed(&[(1, 5000)], at(40)), "still watching");
        assert!(w.needed(&[], at(45)), "the next episode");
        assert!(!w.needed(&[], at(51)));
        assert!(w.needed(&[(2, 10)], at(60)));
        assert!(w.needed(&[(2, 10)], at(80)), "paused");
        assert!(!w.needed(&[(2, 10)], at(125)), "paused and forgotten");
        assert!(w.needed(&[(2, 11)], at(126)), "and played again");
    }

    /// The system itself says who keeps it awake. Windows tells only administrators, which the builds on GitHub are.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_system_knows() {
        let asks = || {
            let (program, options) = if cfg!(windows) { ("powercfg", ["/requests"].as_slice()) } else { ("pmset", ["-g", "assertions"].as_slice()) };
            let out = std::process::Command::new(program).args(options).output().unwrap();
            let (text, name) = (String::from_utf8_lossy(&out.stdout).to_lowercase(), if cfg!(windows) { "lanshare" } else { "caffeinate" });
            out.status.success().then(|| text.contains(name))
        };
        if asks() != Some(false) { return }
        let mut h = Hold::default();
        h.set(true);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(asks(), Some(true));
        h.set(false);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(asks(), Some(false));
    }

    /// Ends the other program when it's not needed any more. Skipped where there is none.
    #[cfg(not(windows))]
    #[test]
    fn lets_go() {
        let mut h = Hold::default();
        h.set(true);
        let Some(pid) = h.0.as_ref().map(|c| c.id()) else { return };
        h.set(true);
        assert_eq!(h.0.as_ref().map(|c| c.id()), Some(pid), "one is enough");
        h.set(false);
        assert!(h.0.is_none());
    }
}
