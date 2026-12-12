use std::ffi::CString;

use anyhow::{bail, Result};

use super::{has_feature_size, FEATURE512};
use crate::consts::*;
use crate::screen::read_descriptor;

#[derive(Debug, Clone)]
pub struct HidNode {
	pub path: String,
	pub usage_page: u16,
	pub usage: u16,
	pub physical: String,
	pub descriptor: Option<Vec<u8>>,
}

impl HidNode {
	pub fn is_512(&self) -> bool {
		self.descriptor
			.as_deref()
			.is_some_and(|d| has_feature_size(d, FEATURE512))
	}

	pub fn is_cmd64(&self) -> bool {
		self.descriptor
			.as_deref()
			.is_some_and(|d| has_feature_size(d, REPORT_SIZE) && !has_feature_size(d, FEATURE512))
	}

	fn rank(&self) -> u8 {
		if self.is_512() {
			return 0;
		}
		if self.is_cmd64() {
			return 3;
		}
		if self.usage_page == 0xFFFF && self.usage == 0 {
			return 2;
		}
		1
	}
}

fn hidraw_name(path: &str) -> Option<&str> {
	path.strip_prefix("/dev/")
		.filter(|n| n.starts_with("hidraw"))
}

fn physical_id(path: &str) -> String {
	if let Some(name) = hidraw_name(path) {
		if let Ok(p) = std::fs::canonicalize(format!("/sys/class/hidraw/{name}/device")) {
			if let Some(dev) = p.ancestors().nth(2) {
				return dev.to_string_lossy().to_string();
			}
		}
	}
	path.to_string()
}

pub fn list_nodes(api: &hidapi::HidApi, vid: u16, pid: u16) -> Vec<HidNode> {
	let mut out: Vec<HidNode> = Vec::new();
	for info in api.device_list() {
		if info.vendor_id() != vid || info.product_id() != pid {
			continue;
		}
		let path = info.path().to_string_lossy().to_string();
		if let Some(n) = out.iter_mut().find(|n| n.path == path) {
			if info.usage_page() == 0xFFFF && info.usage() == 0 {
				n.usage_page = 0xFFFF;
				n.usage = 0;
			}
			continue;
		}
		out.push(HidNode {
			physical: physical_id(&path),
			descriptor: read_descriptor(api, &path),
			path,
			usage_page: info.usage_page(),
			usage: info.usage(),
		});
	}
	out
}

pub fn physical_devices(nodes: &[HidNode]) -> Vec<String> {
	let mut ids: Vec<String> = nodes.iter().map(|n| n.physical.clone()).collect();
	ids.sort();
	ids.dedup();
	ids
}

pub fn count_devices(vid: u16, pid: u16) -> Result<usize> {
	let api = crate::demo::hid_api()?;
	Ok(physical_devices(&list_nodes(&api, vid, pid)).len())
}

fn single_device(nodes: &[HidNode], vid: u16, pid: u16) -> Result<()> {
	let n = physical_devices(nodes).len();
	if n > 1 {
		bail!(
			"{n} devices with ID {vid:04x}:{pid:04x} are connected; unplug all but the one to update"
		);
	}
	Ok(())
}

fn open_node(api: &hidapi::HidApi, path: &str) -> Result<hidapi::HidDevice> {
	let cpath = CString::new(path)?;
	api.open_path(&cpath)
		.map_err(|e| crate::device::permission_hint(&e, path))
}

pub fn open_cmd_node(vid: u16, pid: u16) -> Result<hidapi::HidDevice> {
	let api = crate::demo::hid_api()?;
	let nodes = list_nodes(&api, vid, pid);
	if nodes.is_empty() {
		bail!("no device {vid:04x}:{pid:04x}");
	}
	single_device(&nodes, vid, pid)?;
	let best = nodes.iter().map(|n| n.rank()).max().unwrap_or(0);
	if best == 0 {
		bail!("device {vid:04x}:{pid:04x} has no 64-byte command interface");
	}
	let mut last = None;
	for n in nodes.iter().filter(|n| n.rank() == best) {
		match open_node(&api, &n.path) {
			Ok(d) => return Ok(d),
			Err(e) => last = Some(e),
		}
	}
	Err(last.unwrap_or_else(|| anyhow::anyhow!("cannot open {vid:04x}:{pid:04x}")))
}

pub fn open_512_node(vid: u16, pid: u16) -> Result<hidapi::HidDevice> {
	let api = crate::demo::hid_api()?;
	let nodes = list_nodes(&api, vid, pid);
	single_device(&nodes, vid, pid)?;
	let found: Vec<&HidNode> = nodes.iter().filter(|n| n.is_512()).collect();
	match found.len() {
		0 => bail!("no 512-byte feature interface on {vid:04x}:{pid:04x}"),
		1 => open_node(&api, &found[0].path),
		n => bail!("{n} 512-byte feature interfaces on {vid:04x}:{pid:04x}; refusing to guess"),
	}
}
