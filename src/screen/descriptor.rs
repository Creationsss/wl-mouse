use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ReportDesc {
	pub collections: Vec<(u16, u16)>,
	pub feature_bytes: Vec<(u8, usize)>,
	pub input_ids: Vec<u8>,
}

impl ReportDesc {
	pub fn has_feature_size(&self, bytes: usize) -> bool {
		self.feature_bytes.iter().any(|&(_, b)| b == bytes)
	}

	pub fn has_collection(&self, page: u16, usage: u16) -> bool {
		self.collections.contains(&(page, usage))
	}
}

pub fn parse_report_descriptor(d: &[u8]) -> ReportDesc {
	let mut out = ReportDesc::default();
	let mut bits: Vec<(u8, usize)> = Vec::new();
	let (mut page, mut size, mut count, mut id) = (0u32, 0u32, 0u32, 0u8);
	let mut stack: Vec<(u32, u32, u32, u8)> = Vec::new();
	let mut usages: Vec<u32> = Vec::new();
	let mut depth = 0usize;
	let mut i = 0usize;
	while i < d.len() {
		let b = d[i];
		if b == 0xFE {
			let len = d.get(i + 1).copied().unwrap_or(0) as usize;
			i += 3 + len;
			continue;
		}
		let sz = [0usize, 1, 2, 4][(b & 3) as usize];
		let mut val = 0u32;
		for k in 0..sz {
			val |= (d.get(i + 1 + k).copied().unwrap_or(0) as u32) << (8 * k);
		}
		i += 1 + sz;
		match b & 0xFC {
			0x04 => page = val,
			0x74 => size = val,
			0x94 => count = val,
			0x84 => id = val as u8,
			0xA4 => stack.push((page, size, count, id)),
			0xB4 => {
				if let Some(s) = stack.pop() {
					(page, size, count, id) = s;
				}
			}
			0x08 => usages.push(if sz == 4 { val & 0xFFFF } else { val }),
			0xA0 => {
				if depth == 0 {
					let u = usages.first().copied().unwrap_or(0);
					out.collections.push((page as u16, u as u16));
				}
				depth += 1;
				usages.clear();
			}
			0xC0 => {
				depth = depth.saturating_sub(1);
				usages.clear();
			}
			0x80 => {
				if !out.input_ids.contains(&id) {
					out.input_ids.push(id);
				}
				usages.clear();
			}
			0x90 => usages.clear(),
			0xB0 => {
				let add = (size as usize).saturating_mul(count as usize);
				match bits.iter_mut().find(|(rid, _)| *rid == id) {
					Some(e) => e.1 = e.1.saturating_add(add),
					None => bits.push((id, add)),
				}
				usages.clear();
			}
			_ => {}
		}
	}
	out.feature_bytes = bits.into_iter().map(|(r, b)| (r, b.div_ceil(8))).collect();
	out
}

#[derive(Clone, Debug)]
pub struct Sibling {
	pub path: String,
	pub usage_page: u16,
	pub usage: u16,
}

fn usb_parent(path: &str) -> Option<PathBuf> {
	let name = Path::new(path).file_name()?.to_str()?;
	if !name.starts_with("hidraw") {
		return None;
	}
	let dev = std::fs::canonicalize(format!("/sys/class/hidraw/{name}/device")).ok()?;
	Some(dev.parent()?.parent()?.to_path_buf())
}

pub fn siblings(api: &hidapi::HidApi, vid: u16, pid: u16, own_path: &str) -> Vec<Sibling> {
	let all: Vec<Sibling> = api
		.device_list()
		.filter(|i| i.vendor_id() == vid && i.product_id() == pid)
		.map(|i| Sibling {
			path: i.path().to_string_lossy().to_string(),
			usage_page: i.usage_page(),
			usage: i.usage(),
		})
		.collect();
	let Some(own) = usb_parent(own_path) else {
		return all;
	};
	let same: Vec<Sibling> = all
		.iter()
		.filter(|s| usb_parent(&s.path).as_ref() == Some(&own))
		.cloned()
		.collect();
	if same.is_empty() {
		all
	} else {
		same
	}
}

pub fn unique_paths(sibs: &[Sibling]) -> Vec<String> {
	let mut v: Vec<String> = Vec::new();
	for s in sibs {
		if !v.contains(&s.path) {
			v.push(s.path.clone());
		}
	}
	v
}

pub fn read_descriptor(api: &hidapi::HidApi, path: &str) -> Option<Vec<u8>> {
	if let Some(name) = Path::new(path).file_name().and_then(|n| n.to_str()) {
		if name.starts_with("hidraw") {
			if let Ok(d) =
				std::fs::read(format!("/sys/class/hidraw/{name}/device/report_descriptor"))
			{
				if !d.is_empty() {
					return Some(d);
				}
			}
		}
	}
	let c = std::ffi::CString::new(path).ok()?;
	let h = api.open_path(&c).ok()?;
	let mut buf = vec![0u8; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
	let n = h.get_report_descriptor(&mut buf).ok()?;
	buf.truncate(n);
	(!buf.is_empty()).then_some(buf)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn hex(s: &str) -> Vec<u8> {
		(0..s.len())
			.step_by(2)
			.map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
			.collect()
	}

	const DESC_64: &str = "06ffff0900a10109001500250175089540b102c0";
	const DESC_EVENTS: &str = "050c0901a101850119002a3c021500263c02751095018100c005010980a1018502198129831500250195037501810295058101c005010906a1018503050719e029e71500250175019508810295017508810195057501050819012905910295017503910195067508150026ff000507190029df8100c006a0ff0901a10185040902150026ff00950875088102c006ffff0901a10185050901150026ff00950875088102c0";

	#[test]
	fn descriptor_64_feature() {
		let d = parse_report_descriptor(&hex(DESC_64));
		assert_eq!(d.collections, vec![(0xFFFF, 0)]);
		assert_eq!(d.feature_bytes, vec![(0, 64)]);
		assert!(d.has_feature_size(64));
		assert!(!d.has_feature_size(512));
	}

	#[test]
	fn descriptor_event_collection() {
		let d = parse_report_descriptor(&hex(DESC_EVENTS));
		assert!(d.has_collection(0xFFA0, 1));
		assert!(d.has_collection(0x000C, 1));
		assert!(d.has_collection(0xFFFF, 1));
		assert_eq!(d.input_ids, vec![1, 2, 3, 4, 5]);
		assert!(d.feature_bytes.is_empty());
	}

	#[test]
	fn descriptor_512_feature_with_push_pop() {
		let d = hex("06ffff0901a10185000901a4150026ff007508960002b102b40901750895019100c0");
		let r = parse_report_descriptor(&d);
		assert_eq!(r.collections, vec![(0xFFFF, 1)]);
		assert!(r.has_feature_size(512));
	}
}
