use anyhow::{Context, Result};

#[cfg(unix)]
mod sig {
	use std::sync::atomic::{AtomicI32, Ordering};
	use std::sync::Arc;

	use anyhow::{bail, Result};

	const SIGNALS: [libc::c_int; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

	pub fn forwarded(sig: i32) -> bool {
		sig == libc::SIGTERM || sig == libc::SIGHUP
	}

	fn set() -> libc::sigset_t {
		unsafe {
			let mut s: libc::sigset_t = std::mem::zeroed();
			libc::sigemptyset(&mut s);
			for sig in SIGNALS {
				libc::sigaddset(&mut s, sig);
			}
			s
		}
	}

	pub struct Signals {
		child: Arc<AtomicI32>,
		got: Arc<AtomicI32>,
	}

	impl Signals {
		pub fn install() -> Result<Self> {
			let s = set();
			let r = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &s, std::ptr::null_mut()) };
			if r != 0 {
				bail!(
					"cannot block signals: {}",
					std::io::Error::from_raw_os_error(r)
				);
			}
			let child = Arc::new(AtomicI32::new(0));
			let got = Arc::new(AtomicI32::new(0));
			let (c, g) = (child.clone(), got.clone());
			std::thread::Builder::new()
				.name("wrap-signals".into())
				.spawn(move || loop {
					let mut sig: libc::c_int = 0;
					if unsafe { libc::sigwait(&s, &mut sig) } != 0 {
						continue;
					}
					g.store(sig, Ordering::SeqCst);
					let pid = c.load(Ordering::SeqCst);
					if pid > 0 && forwarded(sig) {
						unsafe { libc::kill(pid, sig) };
						crate::elog!(
								"wrap: got signal {sig}, forwarded it; restoring settings once the command exits"
							);
					} else if pid > 0 {
						crate::elog!(
							"wrap: got signal {sig}; restoring settings once the command exits"
						);
					} else {
						crate::elog!("wrap: got signal {sig}; not starting the command");
					}
				})?;
			Ok(Signals { child, got })
		}

		pub fn received(&self) -> Option<i32> {
			Some(self.got.load(Ordering::SeqCst)).filter(|&s| s != 0)
		}

		pub fn set_child(&self, pid: u32) {
			let Ok(pid) = i32::try_from(pid) else {
				return;
			};
			self.child.store(pid, Ordering::SeqCst);
			if let Some(s) = self.received().filter(|&s| forwarded(s)) {
				unsafe { libc::kill(pid, s) };
			}
		}

		pub fn prepare(cmd: &mut std::process::Command) {
			use std::os::unix::process::CommandExt;
			let s = set();
			unsafe {
				cmd.pre_exec(move || {
					libc::pthread_sigmask(libc::SIG_UNBLOCK, &s, std::ptr::null_mut());
					Ok(())
				});
			}
		}
	}
}

#[cfg(not(unix))]
mod sig {
	use anyhow::Result;

	pub struct Signals;

	impl Signals {
		pub fn install() -> Result<Self> {
			Ok(Signals)
		}
		pub fn received(&self) -> Option<i32> {
			None
		}
		pub fn set_child(&self, _pid: u32) {}
		pub fn prepare(_cmd: &mut std::process::Command) {}
	}
}

pub(super) use sig::Signals;

pub(super) fn spawn(cmd: &[String], signals: &Signals) -> Result<std::process::Child> {
	let mut c = std::process::Command::new(&cmd[0]);
	c.args(&cmd[1..]);
	Signals::prepare(&mut c);
	let child = c
		.spawn()
		.with_context(|| format!("cannot run {}", cmd[0]))?;
	signals.set_child(child.id());
	Ok(child)
}
