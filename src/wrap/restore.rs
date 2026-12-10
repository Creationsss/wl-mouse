use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use super::fields::{restore_fields, ALL_FIELDS};
use super::process::owner_alive;
use super::state::{load_state, reopen, state_files, state_lock, WrapState, STATE_KIND};
use super::RestoreArgs;
use crate::device::{Device, ProfileSnapshot, Snapshot};

#[derive(Serialize)]
pub(super) struct RestoreItem {
	file: String,
	kind: &'static str,
	status: &'static str,
	errors: Vec<String>,
}

impl RestoreItem {
	fn finished(file: &Path, kind: &'static str, errors: Vec<String>) -> Self {
		RestoreItem {
			file: file.display().to_string(),
			kind,
			status: if errors.is_empty() {
				"restored"
			} else {
				"partial"
			},
			errors,
		}
	}
}

pub(super) enum Loaded {
	Wrap(WrapState),
	Update(Snapshot),
	Profile(ProfileSnapshot),
}

pub(super) fn detect_format(bytes: &[u8]) -> Result<Loaded> {
	let v: serde_json::Value = serde_json::from_slice(bytes).context("not a JSON file")?;
	if v.get("kind").and_then(|k| k.as_str()) == Some(STATE_KIND) || v.get("owners").is_some() {
		return Ok(Loaded::Wrap(serde_json::from_value(v)?));
	}
	if v.get("profiles").is_some() {
		return Ok(Loaded::Update(serde_json::from_value(v)?));
	}
	if v.get("profile").is_some() {
		return Ok(Loaded::Profile(serde_json::from_value(v)?));
	}
	bail!("unrecognized snapshot format")
}

fn restore_state_file(
	file: &Path,
	path: Option<&str>,
	force: bool,
	st: Option<WrapState>,
) -> RestoreItem {
	let name = file.display().to_string();
	let item = |status, errors| RestoreItem {
		file: name.clone(),
		kind: "wrap",
		status,
		errors,
	};
	let st = match st {
		Some(s) => s,
		None => match load_state(file) {
			Ok(Some(s)) => s,
			Ok(None) => return item("missing", vec![]),
			Err(e) => return item("failed", vec![format!("{e:#}")]),
		},
	};
	let _g = match state_lock(&st.path) {
		Ok(g) => g,
		Err(e) => return item("failed", vec![format!("{e:#}")]),
	};
	let st = match load_state(file) {
		Ok(Some(s)) => s,
		Ok(None) if file.exists() => st,
		Ok(None) => return item("missing", vec![]),
		Err(_) => st,
	};
	let live: Vec<u32> = st
		.owners
		.iter()
		.filter(|o| owner_alive(o))
		.map(|o| o.pid)
		.collect();
	if !live.is_empty() && !force {
		let pids: Vec<String> = live.iter().map(|p| p.to_string()).collect();
		return item(
			"skipped",
			vec![format!(
				"wrap still running (pid {}); use --force to restore anyway",
				pids.join(", ")
			)],
		);
	}
	let dev = match path {
		Some(p) => Device::open(Some(p)),
		None => reopen(&st.key()),
	};
	let dev = match dev {
		Ok(d) => d,
		Err(e) => return item("failed", vec![format!("{e:#}")]),
	};
	let errors = restore_fields(&dev, st.profile, &st.original, &ALL_FIELDS);
	if errors.is_empty() {
		let _ = std::fs::remove_file(file);
	}
	RestoreItem::finished(file, "wrap", errors)
}

pub fn run_restore(path: Option<&str>, json: bool, args: RestoreArgs) -> Result<()> {
	let mut items = Vec::new();
	if let Some(file) = &args.snapshot {
		let bytes =
			std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
		let loaded = detect_format(&bytes).with_context(|| file.display().to_string())?;
		items.push(match loaded {
			Loaded::Wrap(st) => restore_state_file(file, path, args.force, Some(st)),
			Loaded::Update(snap) => {
				let dev = match path {
					Some(p) => Device::open(Some(p))?,
					None => snap.reopen()?,
				};
				RestoreItem::finished(file, "update", snap.restore_to(&dev))
			}
			Loaded::Profile(ps) => {
				let dev = Device::open(path)?;
				RestoreItem::finished(file, "profile", ps.restore(&dev))
			}
		});
	} else {
		let dir = crate::lock::runtime_dir();
		let wanted = path.map(|p| {
			std::fs::canonicalize(p)
				.map(|c| c.to_string_lossy().to_string())
				.unwrap_or_else(|_| p.to_string())
		});
		for file in state_files(&dir) {
			if let Some(w) = &wanted {
				match load_state(&file) {
					Ok(Some(st)) if &st.path == w || Some(st.path.as_str()) == path => {}
					_ => continue,
				}
			}
			items.push(restore_state_file(&file, path, args.force, None));
		}
	}
	let failed = items
		.iter()
		.any(|i| matches!(i.status, "failed" | "partial"));
	let empty = items.is_empty();
	crate::print_output(&items, json, |items| {
		if empty {
			crate::out!("Nothing to restore.");
			let dir = crate::lock::runtime_dir();
			if let Ok(rd) = std::fs::read_dir(&dir) {
				for e in rd.flatten() {
					let n = e.file_name().to_string_lossy().to_string();
					if n.starts_with("update-snapshot-") && n.ends_with(".json") {
						crate::out!(
							"An update snapshot exists: use `wl-mouse restore --snapshot {}`",
							e.path().display()
						);
					}
				}
			}
		}
		for i in items {
			match i.status {
				"restored" => crate::out!("Restored settings from {}", i.file),
				"skipped" => crate::out!("Skipped {}", i.file),
				"missing" => crate::out!("{} is gone (already restored)", i.file),
				_ => crate::out!("Could not fully restore {}", i.file),
			}
			for e in &i.errors {
				crate::elog!("Warning: {e}");
			}
		}
	})?;
	if failed {
		bail!("some settings could not be restored");
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::wrap::fields::empty_values;

	#[test]
	fn detects_update_snapshot() {
		let snap = Snapshot {
			vid: 0x36a7,
			pid: 0xa887,
			serial: None,
			active_profile: 1,
			profiles: vec![empty_values(1)],
		};
		let bytes = serde_json::to_vec(&snap).unwrap();
		assert!(matches!(detect_format(&bytes).unwrap(), Loaded::Update(_)));
		let bytes = serde_json::to_vec(&empty_values(1)).unwrap();
		assert!(matches!(detect_format(&bytes).unwrap(), Loaded::Profile(_)));
		assert!(detect_format(b"{\"x\":1}").is_err());
		assert!(detect_format(b"nope").is_err());
	}
}
