#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FeatureReport {
	pub id: u8,
	pub bits: usize,
	pub max_count: usize,
}

impl FeatureReport {
	pub fn bytes(&self) -> usize {
		self.bits.div_ceil(8)
	}
}

pub fn feature_reports(desc: &[u8]) -> Vec<FeatureReport> {
	#[derive(Clone, Copy, Default)]
	struct Globals {
		size: u32,
		count: u32,
		id: u8,
	}
	let mut g = Globals::default();
	let mut stack: Vec<Globals> = Vec::new();
	let mut out: Vec<FeatureReport> = Vec::new();
	let mut i = 0;
	while i < desc.len() {
		let prefix = desc[i];
		if prefix == 0xFE {
			let Some(&n) = desc.get(i + 1) else { break };
			i += 3 + n as usize;
			continue;
		}
		let n = match prefix & 0x03 {
			3 => 4,
			x => x as usize,
		};
		if i + 1 + n > desc.len() {
			break;
		}
		let mut v: u32 = 0;
		for (j, b) in desc[i + 1..i + 1 + n].iter().enumerate() {
			v |= (*b as u32) << (8 * j);
		}
		match prefix & 0xFC {
			0x74 => g.size = v,
			0x94 => g.count = v,
			0x84 => g.id = v as u8,
			0xA4 => stack.push(g),
			0xB4 => g = stack.pop().unwrap_or_default(),
			0xB0 => {
				let bits = (g.size as usize).saturating_mul(g.count as usize);
				match out.iter_mut().find(|r| r.id == g.id) {
					Some(r) => {
						r.bits = r.bits.saturating_add(bits);
						r.max_count = r.max_count.max(g.count as usize);
					}
					None => out.push(FeatureReport {
						id: g.id,
						bits,
						max_count: g.count as usize,
					}),
				}
			}
			_ => {}
		}
		i += 1 + n;
	}
	out
}

pub fn has_feature_size(desc: &[u8], size: usize) -> bool {
	feature_reports(desc)
		.iter()
		.any(|r| r.bytes() == size || r.max_count == size)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn descriptor_parser() {
		let desc_512: Vec<u8> = vec![
			0x06, 0xFF, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08,
			0x96, 0x00, 0x02, 0x09, 0x01, 0xB1, 0x02, 0xC0,
		];
		let r = feature_reports(&desc_512);
		assert_eq!(r.len(), 1);
		assert_eq!(r[0].id, 0);
		assert_eq!(r[0].bytes(), 512);
		assert!(has_feature_size(&desc_512, 512));
		assert!(!has_feature_size(&desc_512, 64));

		let desc_64: Vec<u8> = vec![
			0x06, 0xFF, 0xFF, 0x09, 0x00, 0xA1, 0x01, 0x75, 0x08, 0x95, 0x40, 0x09, 0x00, 0xB1,
			0x02, 0x85, 0x04, 0x95, 0x10, 0x09, 0x00, 0x81, 0x02, 0xC0,
		];
		let r = feature_reports(&desc_64);
		assert_eq!(
			r,
			vec![FeatureReport {
				id: 0,
				bits: 512,
				max_count: 64
			}]
		);
		assert!(has_feature_size(&desc_64, 64));
		assert!(!has_feature_size(&desc_64, 512));

		let pushpop: Vec<u8> = vec![
			0x75, 0x08, 0x95, 0x20, 0xA4, 0x85, 0x05, 0x95, 0x04, 0xB1, 0x02, 0xB4, 0xB1, 0x02,
			0xB1, 0x02, 0xFE, 0x02, 0x00, 0xAA, 0xBB,
		];
		let r = feature_reports(&pushpop);
		assert_eq!(r.len(), 2);
		assert_eq!(
			r[0],
			FeatureReport {
				id: 5,
				bits: 32,
				max_count: 4
			}
		);
		assert_eq!(
			r[1],
			FeatureReport {
				id: 0,
				bits: 512,
				max_count: 32
			}
		);

		assert!(feature_reports(&[0x75]).is_empty());
		assert!(feature_reports(&[0x96, 0x00]).is_empty());
	}
}
