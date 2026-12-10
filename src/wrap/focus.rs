use anyhow::{bail, Context, Result};

use super::process::exit_code;
use super::request::Request;
use super::session::{finish_and_exit, OpenFail, Session};
use super::signals::{spawn, Signals};

#[cfg(not(unix))]
pub(super) fn run_focus(_: Option<&str>, _: &Request, _: &[String], _: &Signals) -> Result<()> {
	bail!("--focus requires Hyprland, which is not available on this platform")
}

#[cfg(unix)]
pub(super) struct Lazy {
	path: Option<String>,
	req: Request,
	session: Option<Session>,
	disabled: bool,
}

#[cfg(unix)]
impl Lazy {
	fn applied(&self) -> bool {
		self.session.as_ref().is_some_and(|s| s.applied)
	}

	fn sync(&mut self, want: bool) -> Result<()> {
		if self.session.is_none() && want && !self.disabled {
			match Session::open(self.path.as_deref(), &self.req) {
				Ok(s) => self.session = Some(s),
				Err(OpenFail::Invalid(e)) => {
					self.disabled = true;
					bail!("{e:#}; focus tracking will not change settings");
				}
				Err(OpenFail::Unavailable(e)) => return Err(e),
			}
		}
		match self.session.as_mut() {
			Some(s) if want => s.apply("Focused"),
			Some(s) => s.revert("Unfocused"),
			None => Ok(()),
		}
	}
}

#[cfg(unix)]
pub(super) fn run_focus(
	path: Option<&str>,
	req: &Request,
	cmd: &[String],
	signals: &Signals,
) -> Result<()> {
	use std::collections::HashSet;
	use std::time::{Duration, Instant};

	use crate::hyprland::{self, Event, FocusMonitor, Poll};

	let mut monitor = FocusMonitor::connect()?;
	let session = match Session::open(path, req) {
		Ok(s) => Some(s),
		Err(OpenFail::Invalid(e)) => return Err(e),
		Err(OpenFail::Unavailable(e)) => {
			crate::elog!("Warning: {e:#}; will retry when the window gets focus");
			None
		}
	};
	let mut lazy = Lazy {
		path: path.map(str::to_string),
		req: req.clone(),
		session,
		disabled: false,
	};
	if let Some(s) = signals.received() {
		finish_and_exit(lazy.session.take(), 128 + s);
	}
	let mut child = spawn(cmd, signals)?;
	let root = child.id();
	let started = Instant::now();
	let mut tracking = true;
	let mut windows: HashSet<String> = HashSet::new();
	let mut active: Option<String> = None;
	let mut rescan = true;
	let mut last_scan: Option<Instant> = None;
	let mut warned_wait = false;
	let mut scan_error: Option<String> = None;
	let mut last_want = false;
	let mut last_fail: Option<Instant> = None;

	let status = loop {
		if let Some(st) = child.try_wait().context("waiting for the command")? {
			break st;
		}
		if tracking {
			match monitor.poll() {
				Poll::Event(Event::Active(a)) => active = a,
				Poll::Event(Event::Open(_)) => rescan = true,
				Poll::Event(Event::Close(a)) => {
					windows.remove(&a);
				}
				Poll::Idle => {}
				Poll::Closed(why) => {
					crate::elog!(
						"Warning: {why}; focus tracking stopped, settings stay applied until the command exits"
					);
					tracking = false;
				}
			}
			if rescan || last_scan.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
				rescan = false;
				last_scan = Some(Instant::now());
				match hyprland::windows_of_tree(root) {
					Ok(found) => {
						scan_error = None;
						let new = found.iter().any(|w| !windows.contains(w));
						windows = found;
						if new {
							match hyprland::active_window() {
								Ok(a) => active = a,
								Err(e) => crate::elog!("Warning: {e:#}"),
							}
						}
					}
					Err(e) => {
						let msg = format!("{e:#}");
						if scan_error.as_deref() != Some(msg.as_str()) {
							crate::elog!("Warning: {msg}");
						}
						scan_error = Some(msg);
					}
				}
			}
			if windows.is_empty() && !warned_wait && started.elapsed() > Duration::from_secs(30) {
				warned_wait = true;
				crate::elog!(
					"Warning: no window of {} has appeared yet; still waiting",
					cmd[0]
				);
			}
		} else {
			std::thread::sleep(Duration::from_millis(200));
		}
		let want = !tracking || active.as_ref().is_some_and(|a| windows.contains(a));
		if want != last_want {
			last_want = want;
			last_fail = None;
		}
		if want != lazy.applied() && last_fail.is_none_or(|t| t.elapsed() > Duration::from_secs(5))
		{
			match lazy.sync(want) {
				Ok(()) => last_fail = None,
				Err(e) => {
					crate::elog!("Warning: {e:#}; will retry");
					last_fail = Some(Instant::now());
				}
			}
		}
	};
	finish_and_exit(lazy.session.take(), exit_code(status))
}
