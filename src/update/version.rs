use std::cmp::Ordering;

use serde::Serialize;

pub fn version_from_filename(name: &str) -> String {
	for part in name.split('_') {
		if part.contains('.') {
			return part
				.trim_start_matches('v')
				.split('.')
				.map(|c| c.parse::<u64>().unwrap_or(0).to_string())
				.collect::<Vec<_>>()
				.join(".");
		}
	}
	String::new()
}

fn parts(v: &str) -> Vec<u64> {
	v.split('.')
		.map(|p| p.trim().parse().unwrap_or(0))
		.collect()
}

pub fn hub_cmp(current: &str, new: &str) -> Ordering {
	let a = parts(current);
	let b = parts(new);
	for i in 0..a.len().max(b.len()) {
		if i == 0 && a.first() == Some(&9) {
			continue;
		}
		let x = a.get(i).copied().unwrap_or(0);
		let y = b.get(i).copied().unwrap_or(0);
		if x != y {
			return x.cmp(&y);
		}
	}
	Ordering::Equal
}

pub fn needs_update(current: &str, new: &str) -> bool {
	hub_cmp(current, new) == Ordering::Less
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
	Update,
	UpToDate,
	Downgrade,
	Unknown,
	Resume,
}

pub fn oldest(versions: &[Option<String>]) -> Option<String> {
	versions
		.iter()
		.flatten()
		.min_by(|a, b| hub_cmp(a, b))
		.cloned()
}

pub fn decide(current: Option<&str>, new: &str) -> Decision {
	match current {
		None => Decision::Unknown,
		Some(c) => match hub_cmp(c, new) {
			Ordering::Less => Decision::Update,
			Ordering::Equal => Decision::UpToDate,
			Ordering::Greater => Decision::Downgrade,
		},
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn versions_from_filenames() {
		assert_eq!(
			version_from_filename(
				"BEAST MINI PRO 8K Mouse_1_000_Chip_App_v01.00.02.13_20260829-(v506u6).hex"
			),
			"1.0.2.13"
		);
		assert_eq!(
			version_from_filename("WL_BEAST_G_8K_Mouse_305_App_v0.00.02.18_NEW4_20260826.hex"),
			"0.0.2.18"
		);
		assert_eq!(
			version_from_filename(
				"WL_HUAN_M_Mouse_54H_cpurad_AppPeriphconf_v0.1.0.12_NEW2_20260820.hex"
			),
			"0.1.0.12"
		);
		assert_eq!(
			version_from_filename("WL_BEAST_X_V2_8K_Dongle_MH2435_App_v0.0.15.0_20260927.hex"),
			"0.0.15.0"
		);
	}

	#[test]
	fn hub_version_compare() {
		assert!(needs_update("1.0.2.12", "1.0.2.13"));
		assert!(!needs_update("1.0.2.13", "1.0.2.13"));
		assert!(!needs_update("1.0.2.14", "1.0.2.13"));
		assert!(needs_update("1.0.2", "1.0.2.1"));
		assert!(needs_update("1.0.9.0", "1.0.10.0"));
		assert!(needs_update("9.0.2.10", "1.0.2.13"));
		assert!(!needs_update("9.0.2.14", "1.0.2.13"));
		assert!(needs_update("0.0.0.0", "0.0.2.17"));
		assert_eq!(hub_cmp("9.0.2.13", "1.0.2.13"), Ordering::Equal);
		assert_eq!(decide(Some("1.0.2.13"), "1.0.2.13"), Decision::UpToDate);
		assert_eq!(decide(Some("1.0.3.0"), "1.0.2.13"), Decision::Downgrade);
		assert_eq!(decide(Some("1.0.2.0"), "1.0.2.13"), Decision::Update);
		assert_eq!(decide(None, "1.0.2.13"), Decision::Unknown);
	}

	#[test]
	fn oldest_version_wins() {
		assert_eq!(
			oldest(&[Some("0.0.2.18".into()), Some("0.0.2.16".into())]),
			Some("0.0.2.16".into())
		);
		assert_eq!(
			oldest(&[None, Some("1.0.0.1".into())]),
			Some("1.0.0.1".into())
		);
		assert_eq!(oldest(&[None, None]), None);
	}
}
