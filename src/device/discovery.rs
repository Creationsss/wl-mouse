use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::consts::*;
use crate::models::{self, Conn};

#[derive(Clone, Debug, Serialize)]
pub struct DeviceEntry {
	pub name: String,
	pub vid: u16,
	pub pid: u16,
	pub path: String,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub connection: Option<Conn>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub models: Vec<String>,
	#[serde(skip)]
	pub shadowed: bool,
}

fn is_wl_vid(vid: u16, pid: u16) -> bool {
	vid == WL_VID || models::is_known(vid, pid)
}

fn is_command_interface(info: &hidapi::DeviceInfo) -> bool {
	info.usage_page() == 0xFFFF && info.usage() == 0
}

fn entry_name(vid: u16, pid: u16) -> (String, Option<Conn>, Vec<String>) {
	let cands = models::candidates(models::bundled(), vid, pid);
	if cands.is_empty() {
		return (format!("Unknown ({pid:#06x})"), None, vec![]);
	}
	let conn = cands[0].1;
	let names: Vec<String> = cands.iter().map(|(m, _)| m.model_en.clone()).collect();
	let name = if names.len() == 1 {
		format!("{} ({})", names[0], conn.label())
	} else if names.len() <= 3 {
		format!("{} ({})", names.join(" / "), conn.label())
	} else {
		format!("WLmouse {}", conn.label())
	};
	(name, Some(conn), names)
}

pub(crate) fn make_entry(vid: u16, pid: u16, path: String) -> DeviceEntry {
	let (name, connection, models) = entry_name(vid, pid);
	DeviceEntry {
		name,
		vid,
		pid,
		path,
		connection,
		models,
		shadowed: false,
	}
}

pub fn list_devices() -> Result<Vec<DeviceEntry>> {
	if let Some(e) = crate::demo::entry() {
		return Ok(vec![e]);
	}
	let api = crate::demo::hid_api()?;
	let mut found: Vec<DeviceEntry> = Vec::new();

	for info in api.device_list() {
		let (vid, pid) = (info.vendor_id(), info.product_id());
		if !is_wl_vid(vid, pid) || !is_command_interface(info) {
			continue;
		}
		let path = info.path().to_string_lossy().to_string();
		if found.iter().any(|f| f.path == path) {
			continue;
		}
		found.push(make_entry(vid, pid, path));
	}

	found.sort_by(|a, b| (a.pid, &a.path).cmp(&(b.pid, &b.path)));

	let wired: Vec<String> = found
		.iter()
		.filter(|f| f.connection == Some(Conn::Wired))
		.flat_map(|f| f.models.iter().cloned())
		.collect();
	for f in found.iter_mut() {
		if matches!(f.connection, Some(c) if !c.is_wired()) {
			f.shadowed = wired.iter().any(|m| f.models.contains(m));
		}
	}

	Ok(found)
}

pub(super) fn detect_device() -> Result<DeviceEntry> {
	let devices: Vec<DeviceEntry> = list_devices()?
		.into_iter()
		.filter(|d| !d.shadowed)
		.collect();
	match devices.len() {
		0 => bail!(
			"no WLmouse device found (VID:{WL_VID:#06x}). Is it plugged in? \
			 Unplugged devices and missing permissions both look like this; see `wl-mouse list`."
		),
		1 => Ok(devices.into_iter().next().unwrap()),
		_ => {
			crate::elog!("Multiple WLmouse devices found:");
			for (i, d) in devices.iter().enumerate() {
				crate::elog!("  {}: {} (PID:{:#06x}) at {}", i + 1, d.name, d.pid, d.path);
			}
			bail!("use --device <path> to select one")
		}
	}
}

pub(super) fn find_entry(path: &str) -> Result<DeviceEntry> {
	if let Some(e) = crate::demo::entry() {
		if path == e.path {
			return Ok(e);
		}
		bail!(
			"no HID device at {path} (demo mode only provides \"{}\")",
			e.path
		);
	}
	let api = crate::demo::hid_api()?;
	let resolved = std::fs::canonicalize(path)
		.map(|p| p.to_string_lossy().to_string())
		.unwrap_or_else(|_| path.to_string());
	let at_path = |i: &hidapi::DeviceInfo| {
		let p = i.path().to_string_lossy();
		p == path || p == resolved.as_str()
	};
	let info = api
		.device_list()
		.find(|i| at_path(i) && is_command_interface(i))
		.or_else(|| api.device_list().find(|i| at_path(i)))
		.with_context(|| format!("no HID device at {path}"))?;
	let (vid, pid) = (info.vendor_id(), info.product_id());
	if !is_wl_vid(vid, pid) {
		bail!("{path} is not a WLmouse device (VID:{vid:#06x} PID:{pid:#06x})");
	}
	if !is_command_interface(info) {
		bail!(
			"{path} is not the WLmouse command interface (usage page {:#06x}, usage {:#06x}); \
			 run `wl-mouse list` for the right path",
			info.usage_page(),
			info.usage()
		);
	}
	Ok(make_entry(
		vid,
		pid,
		info.path().to_string_lossy().to_string(),
	))
}

pub fn permission_hint(err: &hidapi::HidError, path: &str) -> anyhow::Error {
	let msg = err.to_string();
	if msg.contains("Permission denied") || msg.contains("EACCES") {
		anyhow::anyhow!(
			"cannot open {path}: permission denied.\n\
			 Install the udev rule shipped with wl-mouse (udev/70-wl-mouse.rules) into \
			 /etc/udev/rules.d/, then run `sudo udevadm control --reload && sudo udevadm trigger`, \
			 and replug the device."
		)
	} else {
		anyhow::anyhow!("cannot open {path}: {msg}")
	}
}
