use anyhow::{bail, Context, Result};

use super::{FwFile, Kind, Target};
use crate::bootloader::{self as blm, fmt_app_version, fmt_bl_version, sleep_ms, Bl, Bl512};
use crate::consts::*;
use crate::device::Device;
use crate::types::Delays;

fn flash64(bl: &Bl, f: &FwFile, delays: &Delays) -> Result<()> {
	crate::elog!(
		"Flashing MCU{} ({} bytes at {:#010x})...",
		f.mcu,
		f.len,
		f.base
	);
	bl.erase(f.device_id)?;
	bl.program(f.device_id, f.image.base, &f.image.data, delays)?;
	bl.verify(f.device_id, f.image.base, &f.image.data, delays)
}

fn send_app(pid: u16, pkt: &blm::Pkt) -> Result<()> {
	let bl = Bl::open(WL_VID, pid)?;
	bl.send(pkt)
}

pub(super) fn run_flash(
	t: &Target,
	images: &[Option<FwFile>; 2],
	app_dev: Option<Device>,
) -> Result<String> {
	if let Some(dev) = app_dev {
		crate::elog!("Entering bootloader...");
		dev.enter_bootloader(0);
		drop(dev);
		sleep_ms(500);
	}
	let (mut bl, blv) = blm::wait_for_bl(t.bl_vid, t.bl_pid, 0, 50)?;
	crate::elog!("Bootloader mode: {}", fmt_bl_version(blv));
	sleep_ms(1000);

	let f0 = images[0].as_ref().context("no MCU0 firmware")?;
	flash64(&bl, f0, &Delays::MCU1)?;

	let mut final_ver;
	match t.kind {
		Kind::Mouse => {
			if t.exit_normal() {
				bl.exit_normal(0);
				drop(bl);
				sleep_ms(1000);
				if t.is_x_v2() {
					sleep_ms(2000);
				}
				final_ver = blm::wait_for_app(WL_VID, t.app_pid, 0, 200)?;
			} else {
				bl.exit_bl(0);
				drop(bl);
				sleep_ms(1000);
				blm::wait_for_app(WL_VID, t.app_pid, 0, 50)?;
				crate::elog!("Resetting the mouse to defaults (as the vendor tool does)...");
				let _ = send_app(t.app_pid, &blm::pkt_default_device());
				sleep_ms(1000);
				final_ver = blm::wait_for_app(WL_VID, t.app_pid, 0, 200)?;
			}
			crate::elog!("MCU0 firmware: {}", fmt_app_version(final_ver));
			if let Some(f1) = &images[1] {
				final_ver = flash_mcu1_app(t, f1, true)?;
			}
		}
		Kind::Dongle => {
			if !t.multi_hex || t.lcd512 {
				bl.exit_bl(0);
				drop(bl);
				sleep_ms(2000);
				final_ver = blm::wait_for_app(WL_VID, t.app_pid, 0, 50)?;
				crate::elog!("MCU0 firmware: {}", fmt_app_version(final_ver));
				if let Some(f1) = &images[1] {
					final_ver = if t.lcd512 {
						flash_512(t, f1)?
					} else {
						flash_mcu1_app(t, f1, false)?
					};
				}
			} else {
				let f1 = images[1].as_ref();
				if let Some(f1) = f1 {
					let confirmed = (0..5).find_map(|_| {
						let v = bl.strict_bl(f1.device_id);
						if v.is_none() {
							sleep_ms(200);
						}
						v
					});
					match confirmed.or_else(|| bl.strict_bl(0)) {
						Some(v) => crate::elog!("MCU1 bootloader: {}", fmt_bl_version(v)),
						None => bail!("bootloader stopped answering before the second image"),
					}
					flash64(&bl, f1, &Delays::MCU2)?;
					bl.exit_bl(f1.device_id);
				} else {
					bl.exit_bl(0);
				}
				drop(bl);
				sleep_ms(1000);
				let id = f1.map(|f| f.device_id).unwrap_or(0);
				final_ver = blm::wait_for_app(WL_VID, t.app_pid, id, 50)?;
				final_ver = huan_dongle_reset(t, id).unwrap_or(final_ver);
			}
		}
		Kind::Dongle1k => {
			bl.exit_bl(0);
			drop(bl);
			sleep_ms(500);
			final_ver = blm::wait_for_app(WL_VID, t.app_pid, 0, 50)?;
		}
	}
	Ok(fmt_app_version(final_ver))
}

fn huan_dongle_reset(t: &Target, id: u8) -> Option<[u8; 4]> {
	let f1 = t.files[1].as_deref()?;
	if t.kind != Kind::Dongle || !f1.to_uppercase().contains("HUAN") {
		return None;
	}
	crate::elog!("Resetting the dongle (as the vendor tool does)...");
	let _ = send_app(t.app_pid, &blm::pkt_default_huan_dongle());
	sleep_ms(1000);
	blm::wait_for_app(WL_VID, t.app_pid, id, 50).ok()
}

fn flash_mcu1_app(t: &Target, f1: &FwFile, mouse: bool) -> Result<[u8; 4]> {
	let id = f1.device_id;
	crate::elog!("Entering bootloader on MCU{}...", f1.mcu);
	if let Ok(bl) = Bl::open(WL_VID, t.app_pid) {
		if !t.multi_hex {
			bl.enter_bl(id);
		}
	}
	sleep_ms(50);
	let mut found = None;
	for i in 0..50u32 {
		if let Ok(mut bl) = Bl::open(WL_VID, t.app_pid) {
			if let Some(v) = bl.strict_bl(id) {
				found = Some((bl, v));
				break;
			}
			sleep_ms(500);
			if mouse && i != 0 && i % 4 == 0 && !t.multi_hex {
				bl.enter_bl(id);
				sleep_ms(500);
			}
		} else {
			sleep_ms(500);
		}
	}
	let (bl, v) = found.with_context(|| format!("MCU{} did not enter bootloader mode", f1.mcu))?;
	crate::elog!("MCU{} bootloader: {}", f1.mcu, fmt_bl_version(v));
	sleep_ms(if mouse { 500 } else { 1000 });
	flash64(&bl, f1, &Delays::MCU2)?;
	bl.exit_bl(id);
	drop(bl);
	sleep_ms(1000);
	let ver = blm::wait_for_app(WL_VID, t.app_pid, id, 50)?;
	Ok(huan_dongle_reset(t, id).unwrap_or(ver))
}

fn flash_512(t: &Target, f1: &FwFile) -> Result<[u8; 4]> {
	let id = f1.device_id;
	crate::elog!("Entering bootloader on the display MCU (512-byte channel)...");
	let b = blm::wait_for_512(WL_VID, t.app_pid, 20, 200)
		.context("the 512-byte HID interface did not appear")?;
	b.enter_bl(id);
	sleep_ms(500);
	drop(b);
	blm::wait_for_512(WL_VID, t.app_pid, 20, 200)
		.context("the 512-byte HID interface did not come back after entering the bootloader")?;
	let mut found = None;
	for _ in 0..50 {
		if let Ok(b) = Bl512::open(WL_VID, t.app_pid) {
			if let Some(v) = b.strict_bl(id) {
				found = Some((b, v));
				break;
			}
		}
		sleep_ms(500);
	}
	let (b, v) = found.context("display MCU did not enter bootloader mode; nothing was erased")?;
	crate::elog!("Display MCU bootloader: {}", fmt_bl_version(v));
	sleep_ms(1000);
	crate::elog!(
		"Flashing MCU{} ({} bytes at {:#010x}, 512-byte channel)...",
		f1.mcu,
		f1.len,
		f1.base
	);
	b.erase(id)?;
	b.program(id, f1.image.base, &f1.image.data, &Delays::MCU1)?;
	b.verify(id, f1.image.base, &f1.image.data, &Delays::MCU1)?;
	b.exit_bl(id);
	drop(b);
	sleep_ms(2000);
	blm::wait_for_app512(WL_VID, t.app_pid, id, 150)
}
