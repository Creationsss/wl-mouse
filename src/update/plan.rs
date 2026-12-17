use anyhow::Result;
use serde::Serialize;

use super::detect::Versions;
use super::download::download;
use super::{decide, oldest, version_from_filename, Decision, FwFile, Kind, Target};
use crate::consts::*;

#[derive(Serialize, Clone, Debug)]
pub struct PlanData {
	pub model: String,
	pub target: Kind,
	pub app_id: String,
	pub bootloader_id: String,
	pub in_bootloader: bool,
	pub current: Versions,
	pub new_version: String,
	pub decision: Decision,
	pub mcus: Vec<FwFile>,
}

pub(super) struct Verdict {
	pub(super) new_version: String,
	pub(super) current: Option<String>,
	pub(super) decision: Decision,
}

pub(super) fn verdict(t: &Target, in_bl: bool, versions: &Versions) -> Verdict {
	let new_version = version_from_filename(t.files[0].as_deref().unwrap_or_default());
	let current = oldest(&[versions.mcu0.clone(), versions.mcu1.clone()]);
	let decision = if in_bl {
		Decision::Resume
	} else if t.files[1].is_some() && versions.mcu1.is_none() {
		Decision::Unknown
	} else {
		decide(current.as_deref(), &new_version)
	};
	Verdict {
		new_version,
		current,
		decision,
	}
}

pub(super) fn build_plan(
	agent: &ureq::Agent,
	t: &Target,
	in_bl: bool,
	versions: Versions,
	allow_unknown: bool,
) -> Result<PlanData> {
	let v = verdict(t, in_bl, &versions);
	let images = download(agent, t, allow_unknown)?;
	Ok(PlanData {
		model: t.model.model_en.clone(),
		target: t.kind,
		app_id: format!("{WL_VID:04x}:{:04x}", t.app_pid),
		bootloader_id: format!("{:04x}:{:04x}", t.bl_vid, t.bl_pid),
		in_bootloader: in_bl,
		current: versions,
		new_version: v.new_version,
		decision: v.decision,
		mcus: images.into_iter().flatten().collect(),
	})
}

#[cfg(feature = "gui")]
pub(crate) fn plan_only(dev: &crate::device::Device) -> Result<PlanData> {
	if dev.is_demo() {
		return Err(crate::demo::unavailable("checking for firmware updates"));
	}
	let agent = super::download::http_agent();
	let models = crate::models::parse_models(&super::download::fetch(&agent, "env-models.json")?)?;
	let (t, in_bl) = super::detect::app_target(&models, dev)?;
	if in_bl {
		anyhow::bail!(
			"the device is in bootloader mode; run `wl-mouse update` to resume the update"
		);
	}
	let versions = super::detect::read_versions(dev, &t);
	build_plan(&agent, &t, false, versions, true)
}

pub(super) fn print_plan(plan: &PlanData, json: bool) -> Result<()> {
	crate::print_output(plan, json, |p| {
		crate::out!("Model:          {} ({})", p.model, p.target.label());
		crate::out!("Application ID: {}", p.app_id);
		crate::out!("Bootloader ID:  {}", p.bootloader_id);
		if p.in_bootloader {
			crate::out!("State:          in bootloader mode (resume)");
		}
		crate::out!(
			"Current:        MCU0 {}{}",
			p.current.mcu0.as_deref().unwrap_or("unknown"),
			p.current
				.mcu1
				.as_deref()
				.map(|v| format!(", MCU1 {v}"))
				.unwrap_or_default()
		);
		crate::out!("New:            {}", p.new_version);
		crate::out!("Decision:       {:?}", p.decision);
		for f in &p.mcus {
			crate::out!(
				"MCU{} (device id {}, {}-byte channel): {}",
				f.mcu,
				f.device_id,
				f.channel,
				f.file
			);
			crate::out!(
				"    base {:#010x}, {} bytes, {} packets, sha256 {}{}",
				f.base,
				f.len,
				f.packets,
				f.sha256,
				if f.pinned { " (known)" } else { " (UNKNOWN)" }
			);
		}
	})
}
