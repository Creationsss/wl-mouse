mod sim;

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use anyhow::Result;

use crate::consts::WL_VID;
use crate::device::{make_entry, DeviceEntry};
use crate::models::{self, hex_u16, Conn, Model};

pub use sim::DemoMouse;

pub const ENV_VAR: &str = "WL_MOUSE_DEMO";
pub const DEMO_PATH: &str = "demo";
pub const DEFAULT_MODEL: &str = "BEAST X V2";

#[derive(Clone, Debug)]
pub struct DemoConfig {
	pub model: Model,
	pub conn: Conn,
	pub pid: u16,
}

fn find_model<'a>(models: &'a [Model], name: &str) -> Option<&'a Model> {
	let want = name.trim().to_ascii_uppercase();
	models
		.iter()
		.find(|m| m.model_en.to_ascii_uppercase() == want)
		.or_else(|| {
			models
				.iter()
				.filter(|m| m.model_en.to_ascii_uppercase().contains(&want))
				.min_by_key(|m| m.model_en.len())
		})
}

impl DemoConfig {
	pub fn parse(hint: &str) -> Option<Self> {
		let hint = hint.trim();
		let (name, wired) = match hint.rsplit_once(':') {
			Some((n, c)) => (n.trim(), c.trim().eq_ignore_ascii_case("wired")),
			None => (hint, false),
		};
		let name = if name.is_empty() || name == "1" {
			DEFAULT_MODEL
		} else {
			name
		};
		let all = models::bundled();
		let model = find_model(all, name).or_else(|| find_model(all, DEFAULT_MODEL))?;
		Self::for_model(model, wired)
	}

	pub fn for_model(model: &Model, wired: bool) -> Option<Self> {
		let dongle = [
			(&model.dongle_8k, Conn::Dongle8k),
			(&model.dongle_4k, Conn::Dongle4k),
			(&model.dongle_1k, Conn::Dongle1k),
		]
		.into_iter()
		.find_map(|(p, c)| hex_u16(p).map(|p| (p, c)));
		let (pid, conn) = match (wired, model.wired_pid(), dongle) {
			(true, Some(p), _) | (false, Some(p), None) => (p, Conn::Wired),
			(_, _, Some(d)) => d,
			(_, None, None) => return None,
		};
		Some(Self {
			model: model.clone(),
			conn,
			pid,
		})
	}

	pub fn entry(&self) -> DeviceEntry {
		make_entry(WL_VID, self.pid, DEMO_PATH.to_string())
	}
}

fn config() -> Option<&'static DemoConfig> {
	static CONFIG: OnceLock<Option<DemoConfig>> = OnceLock::new();
	CONFIG
		.get_or_init(|| {
			let v = std::env::var(ENV_VAR).ok()?;
			if v.trim() == "0" {
				return None;
			}
			DemoConfig::parse(&v)
		})
		.as_ref()
}

pub fn active() -> bool {
	config().is_some()
}

pub fn entry() -> Option<DeviceEntry> {
	config().map(DemoConfig::entry)
}

pub fn shared_for(path: &str) -> Option<Arc<Mutex<DemoMouse>>> {
	static SIM: OnceLock<Arc<Mutex<DemoMouse>>> = OnceLock::new();
	let cfg = config()?;
	if path != DEMO_PATH {
		return None;
	}
	Some(
		SIM.get_or_init(|| Arc::new(Mutex::new(DemoMouse::new(cfg))))
			.clone(),
	)
}

pub fn lock(sim: &Mutex<DemoMouse>) -> MutexGuard<'_, DemoMouse> {
	sim.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn unavailable(what: &str) -> anyhow::Error {
	anyhow::anyhow!("{what}: not available in demo mode")
}

pub fn ensure_hardware(what: &str) -> Result<()> {
	if active() {
		return Err(unavailable(what));
	}
	Ok(())
}

#[cfg(test)]
thread_local! {
	pub(crate) static HID_ATTEMPTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub fn hid_api() -> Result<hidapi::HidApi> {
	#[cfg(test)]
	{
		HID_ATTEMPTS.with(|c| c.set(c.get() + 1));
		Err(anyhow::anyhow!("HID access is disabled in tests"))
	}
	#[cfg(not(test))]
	{
		ensure_hardware("direct HID access")?;
		Ok(hidapi::HidApi::new()?)
	}
}

#[cfg(test)]
mod tests;
