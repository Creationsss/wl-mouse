use anyhow::{bail, Result};

use super::{sleep_ms, Bl, Bl512};

fn bl_open_hint(e: &anyhow::Error, vid: u16, pid: u16) -> Option<anyhow::Error> {
	let msg = e.to_string();
	msg.contains("permission denied").then(|| {
		anyhow::anyhow!(
			"{msg}\nThe bootloader ({vid:04x}:{pid:04x}) needs a udev rule, e.g.:\n\
			 SUBSYSTEM==\"hidraw\", ATTRS{{idVendor}}==\"{vid:04x}\", ATTRS{{idProduct}}==\"{pid:04x}\", TAG+=\"uaccess\"\n\
			 The device stays in bootloader mode; fix permissions and run `wl-mouse update` again to resume."
		)
	})
}

pub fn wait_for_bl(vid: u16, pid: u16, dev: u8, tries: u32) -> Result<(Bl, [u8; 4])> {
	let mut last_err = None;
	for _ in 0..tries {
		match Bl::open(vid, pid) {
			Ok(mut bl) => {
				if let Some(v) = bl.strict_bl(dev) {
					return Ok((bl, v));
				}
			}
			Err(e) => {
				if e.to_string().contains("devices with ID") {
					return Err(e);
				}
				last_err = Some(e);
			}
		}
		sleep_ms(500);
	}
	if let Some(h) = last_err.as_ref().and_then(|e| bl_open_hint(e, vid, pid)) {
		return Err(h);
	}
	bail!("bootloader {vid:04x}:{pid:04x} (MCU {dev}) did not report bootloader mode")
}

pub fn wait_for_app(vid: u16, pid: u16, dev: u8, tries: u32) -> Result<[u8; 4]> {
	for _ in 0..tries {
		if let Ok(bl) = Bl::open(vid, pid) {
			if let Some(v) = bl.app_version(dev) {
				return Ok(v);
			}
		}
		sleep_ms(500);
	}
	bail!("device {vid:04x}:{pid:04x} did not come back after the update")
}

pub fn wait_for_512(vid: u16, pid: u16, tries: u32, interval_ms: u64) -> Option<Bl512> {
	for _ in 0..tries {
		if let Ok(b) = Bl512::open(vid, pid) {
			return Some(b);
		}
		sleep_ms(interval_ms);
	}
	None
}

pub fn wait_for_app512(vid: u16, pid: u16, dev: u8, tries: u32) -> Result<[u8; 4]> {
	for _ in 0..tries {
		if let Ok(b) = Bl512::open(vid, pid) {
			if let Some(v) = b.app_version(dev) {
				return Ok(v);
			}
		}
		sleep_ms(500);
	}
	bail!("display MCU did not come back after the update")
}
