use anyhow::{bail, Result};

use super::profile::print_stage_lines;
use crate::cli::DpiAction;
use crate::device::Device;
use crate::types::*;
use crate::{extras, print_output};

pub(crate) fn cmd_dpi(path: Option<&str>, action: Option<DpiAction>, json: bool) -> Result<()> {
	match action {
		Some(DpiAction::Stages(a)) => return extras::run_dpi_stages(path, json, a),
		Some(DpiAction::Xy(a)) => return extras::run_dpi_xy(path, json, a),
		Some(DpiAction::Colors(a)) => return extras::run_dpi_colors(path, json, a),
		Some(DpiAction::Indicator(a)) => return extras::run_dpi_indicator(path, json, a),
		_ => {}
	}

	let dev = Device::open(path)?;
	dev.require_mouse()?;
	let profile = dev.active_profile()?;

	match action {
		Some(DpiAction::Set { dpi, stage, y_dpi }) => {
			dev.check_dpi(dpi)?;
			if let Some(y) = y_dpi {
				dev.check_dpi(y)?;
			}
			let (active, mut stages) = dev.dpi_stages(profile)?;
			let stage = stage.unwrap_or(active);
			if stage == 0 || stage as usize > stages.len() {
				bail!(
					"stage {stage} doesn't exist (profile has {} stages; change with `dpi stages`)",
					stages.len()
				);
			}
			let y = y_dpi.unwrap_or(dpi);
			stages[stage as usize - 1] = (dpi, y);
			dev.set_dpi_stages(profile, &stages)?;
			print_output(
				serde_json::json!({ "stage": stage, "dpi": dpi, "y_dpi": y }),
				json,
				|_| {
					if y == dpi {
						out!("Stage {stage} set to {dpi} DPI")
					} else {
						out!("Stage {stage} set to X={dpi} Y={y} DPI")
					}
				},
			)
		}
		Some(DpiAction::Active { stage }) => {
			let (_, stages) = dev.dpi_stages(profile)?;
			if stage == 0 || stage as usize > stages.len() {
				bail!("stage must be 1-{}", stages.len());
			}
			dev.set_active_dpi(profile, stage)?;
			print_output(serde_json::json!({ "active_stage": stage }), json, |_| {
				out!("Active DPI stage set to {stage}")
			})
		}
		_ => {
			let (active, stages) = dev.dpi_stages(profile)?;
			let list = dpi_stages_from_raw(active, &stages);
			print_output(list, json, |stages| print_stage_lines("Stage ", &stages))
		}
	}
}
