use anyhow::{bail, Context, Result};
use clap::Args;
use serde::Serialize;

use super::sleep_ms;
use crate::device::{self, Device, DeviceEntry};
use crate::models::{self, Conn, Model};

mod packets;

pub use packets::*;

fn pair_candidates<'m>(
	entries: &[DeviceEntry],
	all_models: &'m [Model],
) -> Vec<(usize, usize, &'m Model)> {
	let mut out = Vec::new();
	for (mi, m) in entries.iter().enumerate() {
		if m.connection != Some(Conn::Wired) {
			continue;
		}
		for model in all_models.iter().filter(|x| x.wired_pid() == Some(m.pid)) {
			if models::hex_u16(&model.vid_wired).is_some_and(|v| v != m.vid) {
				continue;
			}
			for (di, d) in entries.iter().enumerate() {
				if di == mi || d.connection == Some(Conn::Wired) {
					continue;
				}
				if dongle_type_for(model, d.vid, d.pid).is_some()
					&& !out.iter().any(|(a, b, _)| *a == mi && *b == di)
				{
					out.push((mi, di, model));
				}
			}
		}
	}
	out
}

fn same_path(a: &str, b: &str) -> bool {
	if a == b {
		return true;
	}
	match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
		(Ok(x), Ok(y)) => x == y,
		_ => false,
	}
}

fn select_pair(
	mouse: Option<&str>,
	dongle: Option<&str>,
) -> Result<(DeviceEntry, DeviceEntry, &'static Model)> {
	let entries = device::list_devices()?;
	for (p, what) in [(mouse, "mouse"), (dongle, "dongle")] {
		if let Some(p) = p {
			if !entries.iter().any(|e| same_path(&e.path, p)) {
				bail!("no WLmouse {what} command interface at {p} (see `wl-mouse list`)");
			}
		}
	}
	let cands: Vec<_> = pair_candidates(&entries, models::bundled())
		.into_iter()
		.filter(|(mi, di, _)| {
			mouse.is_none_or(|p| same_path(&entries[*mi].path, p))
				&& dongle.is_none_or(|p| same_path(&entries[*di].path, p))
		})
		.collect();
	match cands.len() {
		0 => bail!(
			"no matching wired mouse + dongle of the same model found; connect both by USB \
			 (or pass --mouse <path> --dongle <path>)"
		),
		1 => {
			let (mi, di, m) = cands[0];
			Ok((entries[mi].clone(), entries[di].clone(), m))
		}
		_ => {
			crate::elog!("Several mouse/dongle combinations match:");
			for (mi, di, m) in &cands {
				crate::elog!(
					"  {}: mouse {} + dongle {}",
					m.model_en,
					entries[*mi].path,
					entries[*di].path
				);
			}
			bail!("use --mouse <path> --dongle <path> to choose")
		}
	}
}

fn reopen_dongle(vid: u16, pid: u16, old_path: &str, check_id: u8) -> Result<Device> {
	for _ in 0..100 {
		if let Ok(list) = device::list_devices() {
			let matches: Vec<DeviceEntry> = list
				.into_iter()
				.filter(|e| e.vid == vid && e.pid == pid)
				.collect();
			let pick = matches
				.iter()
				.find(|e| e.path == old_path)
				.or_else(|| (matches.len() == 1).then(|| &matches[0]))
				.cloned();
			if let Some(entry) = pick {
				if let Ok(dev) = Device::open_entry(entry) {
					if dev
						.firmware_version_of(check_id)
						.is_ok_and(|v| v != "0.0.0.0")
					{
						return Ok(dev);
					}
				}
			}
		}
		sleep_ms(50);
	}
	bail!("the dongle did not come back after reset ({vid:04x}:{pid:04x}); replug it and retry")
}

#[derive(Args)]
pub struct PairArgs {
	#[arg(long, help = "Mouse HID path (wired); auto-detected if omitted")]
	pub mouse: Option<String>,
	#[arg(long, help = "Dongle HID path; auto-detected if omitted")]
	pub dongle: Option<String>,
	#[arg(short, long, help = "Skip confirmation prompt")]
	pub yes: bool,
	#[arg(
		long,
		value_enum,
		help = "Only tell the wired mouse which dongle type to use (8k, 1k, 1k-alt)"
	)]
	pub switch_dongle_type: Option<DongleType>,
}

#[derive(Serialize)]
struct PairOut {
	model: String,
	mouse: String,
	dongle: String,
	mouse_rf_addr: String,
	dongle_rf_addr_before: String,
	dongle_type: u8,
	paired: bool,
}

fn run_switch_dongle_type(
	path: Option<&str>,
	json: bool,
	args: &PairArgs,
	t: DongleType,
) -> Result<()> {
	let dev = Device::open(args.mouse.as_deref().or(path))?;
	if !dev.is_wired() {
		bail!("connect the mouse by USB cable to switch its dongle type");
	}
	if !args.yes
		&& !crate::confirm(&format!(
			"Switch {} to the {}? It will only talk to that dongle type afterwards.",
			dev.name,
			t.label()
		))? {
		bail!("aborted");
	}
	dev.query_delay(&build_switch_dongle_type(t.code()), 200)?;
	crate::print_output(serde_json::json!({ "dongle_type": t.code() }), json, |_| {
		crate::out!("Mouse switched to the {}", t.label())
	})
}

pub fn run_pair(path: Option<&str>, json: bool, args: PairArgs) -> Result<()> {
	if let Some(t) = args.switch_dongle_type {
		return run_switch_dongle_type(path, json, &args, t);
	}
	crate::demo::ensure_hardware("pairing")?;
	let mouse_arg = args.mouse.as_deref().or(path);
	let (mouse_entry, dongle_entry, model) = select_pair(mouse_arg, args.dongle.as_deref())?;
	let dtype = dongle_type_for(model, dongle_entry.vid, dongle_entry.pid)
		.context("dongle does not belong to this model")?;
	let is_v2 = model.ui_folder == "WL_X_V2";

	let mouse = Device::open_entry(mouse_entry.clone())?;
	let dongle = Device::open_entry(dongle_entry.clone())?;

	let mouse_addr = parse_rf_addr(&mouse.query_delay(&build_get_rf_addr(), 200)?, mouse.h());
	if mouse_addr == [0; 4] {
		bail!("could not read the mouse RF address");
	}
	sleep_ms(50);
	let dongle_addr = parse_rf_addr(&dongle.query_delay(&build_get_rf_addr(), 200)?, dongle.h());

	crate::elog!("Pairing plan for {}:", model.model_en);
	crate::elog!(
		"  mouse  {} ({:04x}:{:04x}) RF address {}",
		mouse_entry.path,
		mouse_entry.vid,
		mouse_entry.pid,
		fmt_addr(mouse_addr)
	);
	crate::elog!(
		"  dongle {} ({:04x}:{:04x}) RF address {} -> {}",
		dongle_entry.path,
		dongle_entry.vid,
		dongle_entry.pid,
		fmt_addr(dongle_addr),
		fmt_addr(mouse_addr)
	);
	if is_v2 {
		crate::elog!("  copy the dongle's own RF address into the mouse");
	}
	crate::elog!("  write mouse VID/PID into the dongle, restart the dongle twice");
	crate::elog!("  set the mouse dongle type to: {}", dtype.label());
	if !args.yes && !crate::confirm("Proceed with pairing? Do not unplug either device.")? {
		bail!("aborted");
	}

	sleep_ms(50);
	dongle
		.query_delay(&build_set_rf_addr(1, mouse_addr), 200)
		.context("setting the dongle RF address")?;
	sleep_ms(50);
	if is_v2 {
		let own = parse_rf_addr(
			&dongle.query_delay(&build_get_dongle_rf_addr(), 200)?,
			dongle.h(),
		);
		sleep_ms(50);
		mouse
			.query_delay(&build_set_dongle_rf_addr(2, own), 200)
			.context("writing the dongle RF address to the mouse")?;
		sleep_ms(50);
	}
	dongle
		.query_delay(
			&build_write_mouse_pid(0, mouse_entry.vid, mouse_entry.pid),
			200,
		)
		.context("writing the mouse PID to the dongle")?;
	sleep_ms(500);

	crate::elog!("Restarting dongle...");
	dongle.send_only(&build_default_c0(1))?;
	drop(dongle);
	sleep_ms(2000);
	let dongle = reopen_dongle(dongle_entry.vid, dongle_entry.pid, &dongle_entry.path, 1)?;
	dongle.send_only(&build_default_c0(0))?;
	drop(dongle);
	sleep_ms(2000);
	let dongle = reopen_dongle(dongle_entry.vid, dongle_entry.pid, &dongle_entry.path, 0)?;

	mouse
		.query_delay(&build_switch_dongle_type(dtype.code()), 200)
		.context("switching the mouse dongle type")?;

	let out = PairOut {
		model: model.model_en.clone(),
		mouse: mouse_entry.path,
		dongle: dongle.path().to_string(),
		mouse_rf_addr: fmt_addr(mouse_addr),
		dongle_rf_addr_before: fmt_addr(dongle_addr),
		dongle_type: dtype.code(),
		paired: true,
	};
	crate::print_output(out, json, |o| {
		crate::out!(
			"Paired {} with the dongle (RF address {}). Unplug the cable to use it wirelessly.",
			o.model,
			o.mouse_rf_addr
		)
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	fn entry(vid: u16, pid: u16, path: &str, conn: Option<Conn>) -> DeviceEntry {
		DeviceEntry {
			name: String::new(),
			vid,
			pid,
			path: path.into(),
			connection: conn,
			models: vec![],
			shadowed: false,
		}
	}

	#[test]
	fn pair_candidate_matching() {
		let ms = models::bundled();
		let entries = vec![
			entry(0x36A7, 0xA869, "/m", Some(Conn::Wired)),
			entry(0x36A7, 0xA868, "/d8", Some(Conn::Dongle8k)),
			entry(0x36A7, 0xA856, "/v2", Some(Conn::Dongle8k)),
		];
		let c = pair_candidates(&entries, ms);
		assert_eq!(c.len(), 1);
		assert_eq!((c[0].0, c[0].1), (0, 1));
		assert_eq!(c[0].2.model_en, "BEAST MINI PRO");
		let with_1k = vec![
			entry(0x36A7, 0xA869, "/m", Some(Conn::Wired)),
			entry(0x36A7, 0xA882, "/d1", Some(Conn::Dongle1k)),
			entry(0x36A7, 0xA868, "/d8", Some(Conn::Dongle8k)),
		];
		assert_eq!(pair_candidates(&with_1k, ms).len(), 2);
		let none = vec![entry(0x36A7, 0xA868, "/d8", Some(Conn::Dongle8k))];
		assert!(pair_candidates(&none, ms).is_empty());
	}
}
