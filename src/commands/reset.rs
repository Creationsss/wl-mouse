use anyhow::{bail, Result};

use crate::device::Device;
use crate::{confirm, print_output};

pub(crate) fn cmd_reset(path: Option<&str>, yes: bool, json: bool) -> Result<()> {
	let dev = Device::open(path)?;
	if !yes
		&& !confirm(&format!(
			"Factory reset {}? All profiles will be lost.",
			dev.name
		))? {
		bail!("aborted");
	}
	dev.factory_reset()?;
	print_output(serde_json::json!({ "reset": true }), json, |_| {
		out!("Factory reset sent.")
	})
}
