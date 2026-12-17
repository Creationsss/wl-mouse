use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use gtk::glib;

use crate::demo::DemoMouse;
use crate::watch::{open_event_node, parse_event, Event};

const READ_TIMEOUT_MS: i32 = 250;
const POLL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq)]
enum Msg {
	Event(Event),
	Gone,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Changes {
	pub profile: Option<u8>,
	pub settings: bool,
	pub battery: Option<(u8, bool)>,
	pub link: Option<bool>,
	pub gone: bool,
	pub preview: Option<(u16, f64)>,
}

impl Changes {
	fn add(&mut self, msg: &Msg) {
		let ev = match msg {
			Msg::Gone => {
				self.gone = true;
				return;
			}
			Msg::Event(ev) => ev,
		};
		match ev {
			Event::Profile { profile } => {
				self.profile = Some(*profile);
				self.settings = true;
			}
			Event::Battery { percent, charging } => self.battery = Some((*percent, *charging)),
			Event::Link { connected } => self.link = Some(*connected),
			Event::Dpi { .. }
			| Event::Lod { .. }
			| Event::PollingRate { .. }
			| Event::HighSpeed { .. }
			| Event::MotionSync { .. }
			| Event::RippleControl { .. }
			| Event::AngleSnap { .. }
			| Event::SleepTime { .. }
			| Event::Debounce { .. }
			| Event::SpecialDpi { .. }
			| Event::ButtonCombine { .. }
			| Event::DpiXy { .. }
			| Event::AngleTune { .. }
			| Event::LcdDefaultScreen { .. } => self.settings = true,
			Event::AdaptivePreview { speed, ratio } => self.preview = Some((*speed, *ratio)),
			Event::Unknown { .. } => {}
		}
	}

	fn is_empty(&self) -> bool {
		*self == Self::default()
	}
}

pub struct EventWatch {
	path: String,
	stop: Arc<AtomicBool>,
}

impl EventWatch {
	pub fn start(vid: u16, pid: u16, path: String, on_changes: impl Fn(Changes) + 'static) -> Self {
		let stop = Arc::new(AtomicBool::new(false));
		let (tx, rx) = mpsc::channel::<Msg>();
		let thread_stop = stop.clone();
		let cmd_path = path.clone();
		let spawned = std::thread::Builder::new()
			.name("wl-mouse-events".into())
			.spawn(move || reader(vid, pid, &cmd_path, &thread_stop, &tx));
		if spawned.is_err() {
			stop.store(true, Ordering::Relaxed);
		}
		let poll_stop = stop.clone();
		glib::timeout_add_local(POLL, move || {
			if poll_stop.load(Ordering::Relaxed) {
				return glib::ControlFlow::Break;
			}
			let mut changes = Changes::default();
			let mut closed = false;
			loop {
				match rx.try_recv() {
					Ok(m) => changes.add(&m),
					Err(mpsc::TryRecvError::Empty) => break,
					Err(mpsc::TryRecvError::Disconnected) => {
						closed = true;
						break;
					}
				}
			}
			if !changes.is_empty() {
				on_changes(changes);
			}
			if closed || poll_stop.load(Ordering::Relaxed) {
				poll_stop.store(true, Ordering::Relaxed);
				glib::ControlFlow::Break
			} else {
				glib::ControlFlow::Continue
			}
		});
		Self { path, stop }
	}

	pub fn path(&self) -> &str {
		&self.path
	}

	pub fn running(&self) -> bool {
		!self.stop.load(Ordering::Relaxed)
	}
}

impl Drop for EventWatch {
	fn drop(&mut self) {
		self.stop.store(true, Ordering::Relaxed);
	}
}

fn demo_reader(sim: &Mutex<DemoMouse>, stop: &AtomicBool, tx: &mpsc::Sender<Msg>) {
	let started = Instant::now();
	while !stop.load(Ordering::Relaxed) {
		std::thread::sleep(POLL);
		let sample = crate::demo::lock(sim).preview_sample(started.elapsed().as_secs_f64());
		if let Some((speed, ratio)) = sample {
			if tx
				.send(Msg::Event(Event::AdaptivePreview { speed, ratio }))
				.is_err()
			{
				return;
			}
		}
	}
}

fn reader(vid: u16, pid: u16, cmd_path: &str, stop: &AtomicBool, tx: &mpsc::Sender<Msg>) {
	if let Some(sim) = crate::demo::shared_for(cmd_path) {
		return demo_reader(&sim, stop, tx);
	}
	let hid = match open_event_node(vid, pid, cmd_path) {
		Ok(Some((hid, node))) if node != cmd_path => hid,
		_ => return,
	};
	let mut buf = [0u8; 64];
	while !stop.load(Ordering::Relaxed) {
		let n = match hid.read_timeout(&mut buf, READ_TIMEOUT_MS) {
			Ok(n) => n,
			Err(_) => {
				if !stop.load(Ordering::Relaxed) {
					let _ = tx.send(Msg::Gone);
				}
				return;
			}
		};
		if n == 0 {
			continue;
		}
		if let Some(ev) = parse_event(&buf[..n]) {
			if tx.send(Msg::Event(ev)).is_err() {
				return;
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn changes(raw: &[&[u8]]) -> Changes {
		let mut c = Changes::default();
		for r in raw {
			c.add(&Msg::Event(parse_event(r).unwrap()));
		}
		c
	}

	#[test]
	fn settings_events_mark_stale() {
		let c = changes(&[&[4, 1, 2, 0x03, 0x20, 0x03, 0x20], &[4, 8, 64]]);
		assert!(c.settings);
		assert_eq!(c.profile, None);
		assert!(!c.is_empty());
	}

	#[test]
	fn profile_battery_and_link() {
		let c = changes(&[&[4, 2, 1], &[4, 2, 3], &[4, 3, 0, 55, 1], &[4, 6, 0]]);
		assert_eq!(c.profile, Some(3));
		assert_eq!(c.battery, Some((55, true)));
		assert_eq!(c.link, Some(false));
		assert!(c.settings);
		assert!(!c.gone);
	}

	#[test]
	fn events_that_do_not_touch_settings() {
		let c = changes(&[&[4, 0x29, 0x0F, 0xA0, 0x00, 0x96], &[4, 0xCD, 0xE9]]);
		assert_eq!(
			c,
			Changes {
				preview: Some((40, 1.5)),
				..Default::default()
			}
		);
		assert!(changes(&[&[4, 0xCD, 0xE9]]).is_empty());
		let c = changes(&[&[4, 3, 0, 80, 0]]);
		assert!(!c.settings);
		assert_eq!(c.battery, Some((80, false)));
	}

	#[test]
	fn removal() {
		let mut c = Changes::default();
		c.add(&Msg::Gone);
		assert!(c.gone);
	}
}
