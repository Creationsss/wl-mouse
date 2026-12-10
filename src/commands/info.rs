use anyhow::Result;

use crate::device::{self, Device};
use crate::print_output;
use crate::types::*;

pub(crate) fn cmd_list(json: bool) -> Result<()> {
	let list = device::list_devices()?;
	print_output(list, json, |items| {
		if items.is_empty() {
			out!("No WLmouse devices found.");
		} else {
			for item in items {
				out!("{} (PID:{:#06x}) at {}", item.name, item.pid, item.path);
			}
		}
	})
}

pub(crate) fn cmd_info(path: Option<&str>, json: bool) -> Result<()> {
	let dev = Device::open(path)?;

	let online = dev.mouse_online;
	let fw = if online {
		dev.firmware_version().ok()
	} else {
		None
	};
	let dfw = if dev.is_wired() {
		None
	} else {
		dev.dongle_firmware_version().ok()
	};
	let battery = if online {
		dev.battery().ok().flatten()
	} else {
		None
	};
	let sn = if online {
		dev.serial_number().ok().filter(|s| !s.is_empty())
	} else {
		None
	};
	let profile = if online {
		dev.active_profile().ok()
	} else {
		None
	};

	let info = DeviceInfo {
		name: dev.name.clone(),
		model: dev.model().map(|m| m.model_en.clone()),
		connection: dev.conn(),
		mouse_connected: online,
		firmware: fw,
		dongle_firmware: dfw,
		battery_percent: battery.map(|b| b.0),
		charging: battery.map(|b| b.1),
		serial_number: sn,
		active_profile: profile,
	};

	print_output(info, json, |info| {
		out!("WLmouse {}", info.name);
		if !info.mouse_connected {
			out!("  Mouse:            not connected to the dongle");
		}
		if let Some(fw) = &info.firmware {
			out!("  Mouse firmware:   {fw}");
		}
		if let Some(dfw) = &info.dongle_firmware {
			out!("  Dongle firmware:  {dfw}");
		}
		if let (Some(percent), Some(charging)) = (info.battery_percent, info.charging) {
			let text = crate::battery::describe(percent, charging, info.connection);
			out!("  Battery:          {text}");
		}
		if let Some(sn) = &info.serial_number {
			out!("  Serial:           {sn}");
		}
		if let Some(p) = info.active_profile {
			out!("  Active profile:   {p}");
		}
	})
}
