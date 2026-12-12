use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use super::detect::{check_single, locate, Start};
use super::download::{download, fetch, http_agent};
use super::flash::run_flash;
use super::plan::{build_plan, print_plan, verdict, Verdict};
use super::{encode_segment, needs_update, Decision, Kind, Target, UpdateArgs, BEAST_G_WARN_BELOW};
use crate::bootloader::sleep_ms;
use crate::consts::*;
use crate::device::Snapshot;
use crate::models;

fn persist_snapshot(s: &Snapshot, path: &Path) -> Result<()> {
	crate::lock::write_private(path, &serde_json::to_vec_pretty(s)?)
}

fn load_snapshot(path: &Path) -> Option<Snapshot> {
	serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn beast_g_warning(
	agent: &ureq::Agent,
	t: &Target,
	current: Option<&str>,
	yes: bool,
) -> Result<()> {
	if t.model.ui_folder != "WL_G" || !current.is_some_and(|c| needs_update(c, BEAST_G_WARN_BELOW))
	{
		return Ok(());
	}
	crate::elog!(
		"Warning: this BEAST G runs firmware older than {BEAST_G_WARN_BELOW}; the vendor shows a warning before this update."
	);
	let tips = format!(
		"fwfiles/{}/warn_tips/en.txt",
		encode_segment(&t.model.ui_folder)
	);
	if let Ok(raw) = fetch(agent, &tips) {
		let text = String::from_utf8_lossy(&raw);
		if !text.trim().is_empty() && !text.trim_start().starts_with('<') {
			crate::elog!("{}", text.trim());
		}
	}
	if !yes && !crate::confirm("Continue despite the warning?")? {
		bail!("aborted");
	}
	Ok(())
}

pub fn cmd_update(path: Option<&str>, json: bool, args: UpdateArgs) -> Result<()> {
	crate::demo::ensure_hardware("firmware updates")?;
	let _guard = crate::lock::try_named_lock("firmware-update")?
		.context("another firmware update is already running")?;
	let agent = http_agent();
	crate::elog!("Fetching {CONFIG_BASE}env-models.json ...");
	let models = models::parse_models(&fetch(&agent, "env-models.json")?)?;

	let (t, start, versions) = locate(&models, path)?;
	let in_bl = matches!(start, Start::Bootloader);

	if t.lcd512 && t.files[1].is_some() && !args.experimental_512 && !args.dry_run {
		bail!(
			"updating the {} dongle needs the 512-byte HID channel for its display MCU; \
			 this path is untested on hardware. Re-run with --experimental-512 to try it \
			 (use --dry-run to inspect the plan first)",
			t.model.model_en
		);
	}

	check_single(&t, in_bl)?;

	let Verdict {
		new_version: new_ver,
		current,
		decision,
	} = verdict(&t, in_bl, &versions);

	crate::elog!(
		"Model:            {} ({})",
		t.model.model_en,
		t.kind.label()
	);
	match (&versions.mcu0, &versions.mcu1) {
		_ if in_bl => crate::elog!("Current firmware: unknown (device is in bootloader mode)"),
		(Some(a), Some(b)) if a != b => {
			crate::elog!("Current firmware: MCU0 {a}, MCU1 {b} (using the older one)")
		}
		_ => crate::elog!(
			"Current firmware: {}",
			current.as_deref().unwrap_or("unknown")
		),
	}
	crate::elog!("New firmware:     {new_ver}");

	if !args.dry_run {
		match decision {
			Decision::UpToDate if !args.force => {
				crate::out!("Already up to date (use --force to reflash).");
				return Ok(());
			}
			Decision::Downgrade if !args.force => {
				crate::out!(
					"Installed firmware is newer than {new_ver}; use --force to downgrade."
				);
				return Ok(());
			}
			Decision::Unknown if !args.force => {
				bail!(
					"could not read the firmware version of every MCU (one may be stuck in \
					 bootloader mode after an interrupted update); use --force to flash anyway"
				)
			}
			_ => {}
		}
	}

	if args.dry_run {
		let plan = build_plan(&agent, &t, in_bl, versions, args.allow_unknown_firmware)?;
		return print_plan(&plan, json);
	}

	let images = download(&agent, &t, args.allow_unknown_firmware)?;

	beast_g_warning(&agent, &t, current.as_deref(), args.yes)?;

	if decision == Decision::Downgrade
		&& !args.allow_downgrade
		&& !crate::confirm(&format!(
			"This DOWNGRADES the firmware from {} to {new_ver}. Really downgrade?",
			current.as_deref().unwrap_or("?")
		))? {
		bail!("aborted");
	}

	if in_bl
		&& !args.yes
		&& !crate::confirm(&format!(
			"The {} {} is in bootloader mode. Continue flashing from the bootloader?",
			t.model.model_en,
			t.kind.label()
		))? {
		bail!("aborted");
	}

	if !in_bl
		&& !args.yes
		&& !crate::confirm(&format!(
			"\nAbout to flash {} {} firmware {new_ver}. Do NOT unplug the device.\nContinue?",
			t.model.model_en,
			t.kind.label()
		))? {
		bail!("aborted");
	}

	let snap_path = t.snapshot_path();
	let snapshot = match (&start, t.kind) {
		(Start::App(dev), Kind::Mouse) => {
			crate::elog!("Backing up settings...");
			match Snapshot::take(dev) {
				Some(s) => {
					match persist_snapshot(&s, &snap_path) {
						Ok(()) => crate::elog!(
							"Backed up {} profiles to {}",
							s.profile_count(),
							snap_path.display()
						),
						Err(e) => crate::elog!(
							"Warning: could not save the settings backup ({e:#}); keeping it in memory"
						),
					}
					Some(s)
				}
				None => {
					crate::elog!("Warning: could not back up settings; defaults after update.");
					None
				}
			}
		}
		(Start::Bootloader, Kind::Mouse) => {
			let s = load_snapshot(&snap_path);
			if s.is_some() {
				crate::elog!(
					"Found settings backup from the interrupted update: {}",
					snap_path.display()
				);
			}
			s
		}
		_ => None,
	};

	let app_dev = match start {
		Start::App(dev) => Some(*dev),
		Start::Bootloader => None,
	};

	let final_ver = run_flash(&t, &images, app_dev).map_err(|e| {
		let mut msg = format!("{e:#}\nThe update did not complete. If the device stays in bootloader mode, run `wl-mouse update` again to resume.");
		if snapshot.is_some() && snap_path.exists() {
			msg.push_str(&format!(
				"\nYour settings backup is kept at {}; re-apply it later with `wl-mouse restore --snapshot {}`.",
				snap_path.display(),
				snap_path.display()
			));
		}
		anyhow::anyhow!(msg)
	})?;

	crate::elog!("Update successful. Firmware: {final_ver}");

	let mut restored = None;
	if let Some(s) = snapshot {
		sleep_ms(1000);
		match s.restore() {
			Ok(()) => {
				crate::elog!("Settings restored ({} profiles).", s.profile_count());
				let _ = std::fs::remove_file(&snap_path);
				restored = Some(true);
			}
			Err(e) => {
				crate::elog!("Warning: settings restore failed ({e:#}).");
				if snap_path.exists() {
					crate::elog!(
						"The backup is kept at {}; re-apply it with `wl-mouse restore --snapshot {}`.",
						snap_path.display(),
						snap_path.display()
					);
				}
				restored = Some(false);
			}
		}
	}

	#[derive(Serialize)]
	struct Report {
		model: String,
		target: Kind,
		previous: Option<String>,
		firmware: String,
		settings_restored: Option<bool>,
	}
	crate::print_output(
		Report {
			model: t.model.model_en.clone(),
			target: t.kind,
			previous: current,
			firmware: final_ver,
			settings_restored: restored,
		},
		json,
		|r| crate::out!("Firmware updated to {}", r.firmware),
	)
}
