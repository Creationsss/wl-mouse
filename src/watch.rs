use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use clap::Args;
use serde::Serialize;

use crate::device::Device;
use crate::models::Conn;
use crate::screen::{parse_report_descriptor, read_descriptor, siblings, unique_paths};
use crate::types::onoff;

pub const EVENT_REPORT_ID: u8 = 4;
pub const EVENT_USAGE_PAGE: u16 = 0xFFA0;
pub const EVENT_USAGE: u16 = 0x0001;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
	Dpi { stage: u8, x: u16, y: u16 },
	Profile { profile: u8 },
	Battery { percent: u8, charging: bool },
	Link { connected: bool },
	Lod { lod: f32, precise: bool },
	PollingRate { rate: Option<u16>, code: u8 },
	HighSpeed { high_speed: bool, turbo: bool },
	MotionSync { enabled: bool },
	RippleControl { enabled: bool },
	AngleSnap { enabled: bool },
	SleepTime { seconds: u16 },
	Debounce { ms: u8 },
	SpecialDpi { x: u16, y: u16 },
	ButtonCombine { enabled: bool },
	DpiXy { enabled: bool },
	AngleTune { value: i16 },
	AdaptivePreview { speed: u16, ratio: f64 },
	LcdDefaultScreen { screen: u8 },
	Unknown { kind: u8, raw: String },
}

fn hex(s: &[u8]) -> String {
	s.iter()
		.map(|b| format!("{b:02X}"))
		.collect::<Vec<_>>()
		.join(" ")
}

pub fn parse_event(s: &[u8]) -> Option<Event> {
	if s.len() < 2 || s[0] != EVENT_REPORT_ID {
		return None;
	}
	let g = |i: usize| s.get(i).copied().unwrap_or(0);
	let g16 = |i: usize| ((g(i) as u16) << 8) | g(i + 1) as u16;
	let ev = match s[1] {
		0x01 => Event::Dpi {
			stage: g(2),
			x: g16(3),
			y: g16(5),
		},
		0x04 => Event::Dpi {
			stage: g(3),
			x: g16(4),
			y: g16(6),
		},
		0x02 => Event::Profile { profile: g(2) },
		0x03 if g(3) > 0 => Event::Battery {
			percent: crate::battery::shown_percent(g(3), g(4) == 1),
			charging: g(4) == 1,
		},
		0x06 if g(2) <= 1 => Event::Link {
			connected: g(2) == 1,
		},
		0x07 => Event::Lod {
			lod: crate::protocol::decode_lod(g(2)),
			precise: g(3) == 11,
		},
		0x08 => Event::PollingRate {
			rate: crate::protocol::polling_from_code(g(2)),
			code: g(2),
		},
		0x0D => Event::HighSpeed {
			high_speed: g(2) == 1,
			turbo: g(3) == 1,
		},
		0x0F => Event::MotionSync { enabled: g(2) == 1 },
		0x10 => Event::RippleControl { enabled: g(2) == 1 },
		0x11 => Event::AngleSnap { enabled: g(2) == 1 },
		0x14 => Event::SleepTime { seconds: g16(3) },
		0x15 => Event::Debounce { ms: g(3) },
		0x21 => Event::SpecialDpi {
			x: g16(2),
			y: g16(4),
		},
		0x22 => Event::ButtonCombine { enabled: g(2) == 1 },
		0x23 => Event::DpiXy { enabled: g(2) == 1 },
		0x28 => Event::AngleTune {
			value: if g(2) > 30 {
				g(2) as i16 - 256
			} else {
				g(2) as i16
			},
		},
		0x29 => Event::AdaptivePreview {
			speed: (g16(2) as f64 / 100.0).round() as u16,
			ratio: g16(4) as f64 / 100.0,
		},
		0x2B => Event::LcdDefaultScreen { screen: g(2) },
		k => Event::Unknown {
			kind: k,
			raw: hex(s),
		},
	};
	Some(ev)
}

pub fn describe(ev: &Event, conn: Option<Conn>) -> String {
	match ev {
		Event::Dpi { stage, x, y } if x == y => format!("dpi: stage {stage}, {x}"),
		Event::Dpi { stage, x, y } => format!("dpi: stage {stage}, {x}x{y}"),
		Event::Profile { profile } => format!("profile: {profile}"),
		Event::Battery { percent, charging } => {
			format!(
				"battery: {}",
				crate::battery::describe(*percent, *charging, conn)
			)
		}
		Event::Link { connected } => {
			format!("link: {}", if *connected { "connected" } else { "lost" })
		}
		Event::Lod { lod, precise } => {
			format!("lod: {lod}mm{}", if *precise { " (precise)" } else { "" })
		}
		Event::PollingRate { rate: Some(r), .. } => format!("polling rate: {r}Hz"),
		Event::PollingRate { rate: None, code } => format!("polling rate: code {code:#04x}"),
		Event::HighSpeed { high_speed, turbo } => {
			format!(
				"high-speed: {}, turbo: {}",
				onoff(*high_speed),
				onoff(*turbo)
			)
		}
		Event::MotionSync { enabled } => format!("motion sync: {}", onoff(*enabled)),
		Event::RippleControl { enabled } => format!("ripple control: {}", onoff(*enabled)),
		Event::AngleSnap { enabled } => format!("angle snap: {}", onoff(*enabled)),
		Event::SleepTime { seconds } => match *seconds {
			0 | 0xFF00 | 0xFFFF => "sleep time: disabled".to_string(),
			s => format!("sleep time: {s}s"),
		},
		Event::Debounce { ms } => format!("debounce: {ms}ms"),
		Event::SpecialDpi { x, y } => format!("special dpi: {x}x{y}"),
		Event::ButtonCombine { enabled } => format!("button combine: {}", onoff(*enabled)),
		Event::DpiXy { enabled } => format!("dpi xy: {}", onoff(*enabled)),
		Event::AngleTune { value } => format!("angle tune: {value}"),
		Event::AdaptivePreview { speed, ratio } => {
			format!("dynamic dpi preview: speed {speed}, ratio x{ratio:.2}")
		}
		Event::LcdDefaultScreen { screen } => format!(
			"screen default: {}",
			match screen {
				1..=3 => crate::screen::default_screen_name(*screen).to_string(),
				s => s.to_string(),
			}
		),
		Event::Unknown { raw, .. } => format!("unknown: {raw}"),
	}
}

fn find_event_node(api: &hidapi::HidApi, vid: u16, pid: u16, path: &str) -> Option<String> {
	let sibs = siblings(api, vid, pid, path);
	if let Some(s) = sibs
		.iter()
		.find(|s| s.usage_page == EVENT_USAGE_PAGE && s.usage == EVENT_USAGE)
	{
		return Some(s.path.clone());
	}
	unique_paths(&sibs).into_iter().find(|p| {
		read_descriptor(api, p)
			.map(|d| parse_report_descriptor(&d).has_collection(EVENT_USAGE_PAGE, EVENT_USAGE))
			.unwrap_or(false)
	})
}

pub(crate) fn open_event_node(
	vid: u16,
	pid: u16,
	path: &str,
) -> Result<Option<(hidapi::HidDevice, String)>> {
	if crate::demo::active() || path == crate::demo::DEMO_PATH {
		return Ok(None);
	}
	let api = crate::demo::hid_api()?;
	let Some(node) = find_event_node(&api, vid, pid, path) else {
		return Ok(None);
	};
	let cpath = std::ffi::CString::new(node.as_str())?;
	let hid = api
		.open_path(&cpath)
		.map_err(|e| crate::device::permission_hint(&e, &node))?;
	Ok(Some((hid, node)))
}

#[derive(Args)]
pub struct WatchArgs {
	#[arg(short = 'n', long, help = "Exit after N events")]
	pub count: Option<u64>,
	#[arg(short, long, help = "Exit after SECS seconds")]
	pub timeout: Option<u64>,
}

pub fn run(path: Option<&str>, json: bool, args: WatchArgs) -> Result<()> {
	if args.count == Some(0) {
		return Ok(());
	}
	crate::demo::ensure_hardware("watching device events")?;
	let dev = Device::open(path)?;
	let Some((hid, node)) = open_event_node(dev.vid(), dev.pid(), dev.path())? else {
		bail!(
			"no event interface (usage page {EVENT_USAGE_PAGE:#06x}) found for {}",
			dev.name
		);
	};
	let conn = dev.conn();
	drop(dev);
	if !json {
		crate::elog!("Watching {node} (Ctrl+C to stop)");
	}
	let deadline = args
		.timeout
		.map(|s| Instant::now() + Duration::from_secs(s));
	let mut seen = 0u64;
	let mut buf = [0u8; 64];
	loop {
		let wait = match deadline {
			Some(d) => {
				let left = d.saturating_duration_since(Instant::now());
				if left.is_zero() {
					return Ok(());
				}
				left.as_millis().clamp(1, 500) as i32
			}
			None => 500,
		};
		let n = match hid.read_timeout(&mut buf, wait) {
			Ok(n) => n,
			Err(e) => {
				crate::elog!("Device disconnected ({e})");
				return Ok(());
			}
		};
		if n == 0 {
			continue;
		}
		let Some(ev) = parse_event(&buf[..n]) else {
			continue;
		};
		if json {
			crate::out!("{}", serde_json::to_string(&ev)?);
		} else {
			crate::out!("{}", describe(&ev, conn));
		}
		seen += 1;
		if args.count.is_some_and(|c| seen >= c) {
			return Ok(());
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ev(b: &[u8]) -> Event {
		parse_event(b).unwrap()
	}

	fn describe_wireless(ev: &Event) -> String {
		describe(ev, Some(Conn::Dongle8k))
	}

	#[test]
	fn battery_stays_below_full_until_charging_ends() {
		let wired = |b: &[u8]| describe(&ev(b), Some(Conn::Wired));
		assert_eq!(wired(&[4, 3, 0, 100, 1]), "battery: 99% (charging)");
		assert_eq!(wired(&[4, 3, 0, 100, 0]), "battery: 100% (full)");
		assert_eq!(describe_wireless(&ev(&[4, 3, 0, 100, 0])), "battery: 100%");
	}

	#[test]
	fn cli_shape() {
		use clap::Parser;
		assert!(
			crate::cli::Cli::try_parse_from(["wl-mouse", "watch", "-n", "3", "-t", "5"]).is_ok()
		);
	}

	#[test]
	fn dpi_events() {
		assert_eq!(
			ev(&[4, 1, 2, 0x03, 0x20, 0x03, 0x20, 0]),
			Event::Dpi {
				stage: 2,
				x: 800,
				y: 800
			}
		);
		assert_eq!(
			ev(&[4, 4, 0, 3, 0x06, 0x40, 0x0C, 0x80]),
			Event::Dpi {
				stage: 3,
				x: 1600,
				y: 3200
			}
		);
		assert_eq!(
			serde_json::to_string(&ev(&[4, 1, 2, 0x03, 0x20, 0x03, 0x20])).unwrap(),
			r#"{"event":"dpi","stage":2,"x":800,"y":800}"#
		);
	}

	#[test]
	fn simple_events() {
		assert_eq!(ev(&[4, 2, 3]), Event::Profile { profile: 3 });
		assert_eq!(
			ev(&[4, 3, 0, 55, 1]),
			Event::Battery {
				percent: 55,
				charging: true
			}
		);
		assert!(matches!(
			ev(&[4, 3, 0, 0, 1]),
			Event::Unknown { kind: 3, .. }
		));
		assert_eq!(ev(&[4, 6, 0]), Event::Link { connected: false });
		assert_eq!(ev(&[4, 6, 1]), Event::Link { connected: true });
		assert_eq!(
			ev(&[4, 7, 0x81, 11]),
			Event::Lod {
				lod: 0.1,
				precise: true
			}
		);
		assert_eq!(
			ev(&[4, 7, 2, 3]),
			Event::Lod {
				lod: 2.0,
				precise: false
			}
		);
		assert_eq!(
			ev(&[4, 8, 64]),
			Event::PollingRate {
				rate: Some(4000),
				code: 64
			}
		);
		assert_eq!(
			ev(&[4, 0x0D, 1, 0]),
			Event::HighSpeed {
				high_speed: true,
				turbo: false
			}
		);
		assert_eq!(ev(&[4, 0x0F, 1]), Event::MotionSync { enabled: true });
		assert_eq!(ev(&[4, 0x10, 0]), Event::RippleControl { enabled: false });
		assert_eq!(ev(&[4, 0x11, 1]), Event::AngleSnap { enabled: true });
		assert_eq!(
			ev(&[4, 0x14, 0, 0x01, 0x2C]),
			Event::SleepTime { seconds: 300 }
		);
		assert_eq!(ev(&[4, 0x15, 0, 4]), Event::Debounce { ms: 4 });
		assert_eq!(
			ev(&[4, 0x21, 0x01, 0x90, 0x00, 0xC8]),
			Event::SpecialDpi { x: 400, y: 200 }
		);
		assert_eq!(ev(&[4, 0x22, 1]), Event::ButtonCombine { enabled: true });
		assert_eq!(ev(&[4, 0x23, 0]), Event::DpiXy { enabled: false });
		assert_eq!(ev(&[4, 0x28, 0xF1]), Event::AngleTune { value: -15 });
		assert_eq!(ev(&[4, 0x28, 30]), Event::AngleTune { value: 30 });
		assert_eq!(
			ev(&[4, 0x29, 0x0F, 0xA0, 0x00, 0x96]),
			Event::AdaptivePreview {
				speed: 40,
				ratio: 1.5
			}
		);
		assert_eq!(ev(&[4, 0x2B, 2]), Event::LcdDefaultScreen { screen: 2 });
	}

	#[test]
	fn unknown_and_foreign_reports() {
		assert_eq!(
			ev(&[4, 0xCD, 0xE9]),
			Event::Unknown {
				kind: 0xCD,
				raw: "04 CD E9".into()
			}
		);
		assert_eq!(parse_event(&[3, 1, 2]), None);
		assert_eq!(parse_event(&[4]), None);
	}

	#[test]
	fn plain_descriptions() {
		assert_eq!(
			describe_wireless(&ev(&[4, 1, 2, 0x03, 0x20, 0x03, 0x20])),
			"dpi: stage 2, 800"
		);
		assert_eq!(describe_wireless(&ev(&[4, 3, 0, 80, 0])), "battery: 80%");
		assert_eq!(
			describe_wireless(&ev(&[4, 0x14, 0, 0xFF, 0xFF])),
			"sleep time: disabled"
		);
		assert_eq!(
			describe_wireless(&ev(&[4, 0x2B, 3])),
			"screen default: media"
		);
	}
}
