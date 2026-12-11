use anyhow::{bail, Result};
use clap::Args;
use serde::Serialize;

use super::open_mouse;
use crate::consts::REPORT_SIZE;
use crate::device::Device;
use crate::protocol::{at, base, Buf};

pub const PROFILE_NAME_MAX_CHARS: usize = 25;

pub fn encode_profile_name(name: &str) -> Result<Vec<u8>> {
	if name.chars().count() > PROFILE_NAME_MAX_CHARS {
		bail!("profile name is limited to {PROFILE_NAME_MAX_CHARS} characters");
	}
	if name.chars().any(|c| c.is_control()) {
		bail!("profile name must not contain control characters");
	}
	let (bytes, _, had_errors) = encoding_rs::GBK.encode(name);
	if had_errors {
		bail!("profile name contains characters that cannot be encoded as GBK");
	}
	Ok(bytes.into_owned())
}

fn decode_profile_name(bytes: &[u8]) -> String {
	let (s, _) = encoding_rs::GBK.decode_without_bom_handling(bytes);
	if s.contains('\0') {
		String::new()
	} else {
		s.into_owned()
	}
}

pub fn build_set_profile_name(profile: u8, gbk: &[u8]) -> Buf {
	let len = gbk.len().min(REPORT_SIZE - 8);
	let mut buf = base(0x02, len as u8 + 2, 0x00, 0x0E);
	buf[6] = profile;
	buf[7] = len as u8;
	buf[8..8 + len].copy_from_slice(&gbk[..len]);
	buf
}

pub fn build_get_profile_name(profile: u8) -> Buf {
	let mut buf = base(0x02, 58, 0x00, 0x8E);
	buf[6] = profile;
	buf
}

pub fn parse_profile_name(resp: &Buf, h: u8) -> String {
	let len = (at(resp, h, 8) as usize).min(REPORT_SIZE + h as usize - 9);
	let bytes: Vec<u8> = (0..len).map(|i| at(resp, h, 9 + i)).collect();
	decode_profile_name(&bytes)
}

pub(crate) fn read_profile_name(dev: &Device, profile: u8) -> Result<String> {
	let resp = dev.query(&build_get_profile_name(profile))?;
	Ok(parse_profile_name(&resp, dev.h()))
}

#[derive(Args)]
pub struct ProfileNameArgs {
	#[arg(help = "New name (max 25 characters; empty string clears it)")]
	pub name: Option<String>,
	#[arg(
		short,
		long,
		help = "Profile (default: all when reading, active when setting)"
	)]
	pub profile: Option<u8>,
	#[arg(long, conflicts_with = "name", help = "Clear the name")]
	pub clear: bool,
}

#[derive(Serialize)]
struct ProfileNameOut {
	profile: u8,
	name: String,
	active: bool,
}

pub fn run_profile_name(path: Option<&str>, json: bool, args: ProfileNameArgs) -> Result<()> {
	let dev = open_mouse(path)?;
	let active = dev.active_profile()?;
	let new_name = if args.clear {
		Some(String::new())
	} else {
		args.name
	};
	let get = |p: u8| -> Result<ProfileNameOut> {
		Ok(ProfileNameOut {
			profile: p,
			name: read_profile_name(&dev, p)?,
			active: p == active,
		})
	};
	if let Some(name) = new_name {
		let gbk = encode_profile_name(&name)?;
		let profile = match args.profile {
			Some(p) => {
				dev.check_profile(p)?;
				p
			}
			None => active,
		};
		dev.query(&build_set_profile_name(profile, &gbk))?;
		let r = get(profile)?;
		return crate::print_output(r, json, |r| {
			if r.name.is_empty() {
				crate::out!("Profile {} name cleared", r.profile);
			} else {
				crate::out!("Profile {} renamed to \"{}\"", r.profile, r.name);
			}
		});
	}
	if let Some(p) = args.profile {
		dev.check_profile(p)?;
		let r = get(p)?;
		return crate::print_output(r, json, |r| {
			if r.name.is_empty() {
				crate::out!("Profile {}: (no name)", r.profile);
			} else {
				crate::out!("Profile {}: {}", r.profile, r.name);
			}
		});
	}
	let count = dev.profile_count()?;
	let all = (1..=count).map(get).collect::<Result<Vec<_>>>()?;
	crate::print_output(all, json, |all| {
		for r in all {
			let marker = if r.active { " *" } else { "" };
			let name = if r.name.is_empty() {
				"(no name)"
			} else {
				r.name.as_str()
			};
			crate::out!("Profile {}: {name}{marker}", r.profile);
		}
	})
}

pub fn build_reset_profile(profile: u8) -> Buf {
	let mut buf = base(0x02, 0x01, 0x00, 0x0D);
	buf[6] = profile;
	buf
}

#[derive(Args)]
pub struct ProfileResetArgs {
	#[arg(short, long, help = "Profile to reset (default: active)")]
	pub profile: Option<u8>,
	#[arg(short, long, help = "Skip confirmation prompt")]
	pub yes: bool,
}

pub fn run_profile_reset(path: Option<&str>, json: bool, args: ProfileResetArgs) -> Result<()> {
	let dev = open_mouse(path)?;
	let profile = dev.resolve_profile(args.profile)?;
	if !args.yes
		&& !crate::confirm(&format!(
			"Reset profile {profile} on {} to defaults?",
			dev.name
		))? {
		bail!("aborted");
	}
	dev.query(&build_reset_profile(profile))?;
	crate::print_output(
		serde_json::json!({ "profile": profile, "reset": true }),
		json,
		|_| crate::out!("Profile {profile} reset to defaults"),
	)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::extras::test_util::resp;

	#[test]
	fn profile_name_packets_match_hub() {
		let b = build_set_profile_name(2, b"Game");
		assert_eq!(b[2..12], [2, 6, 0, 0x0E, 2, 4, b'G', b'a', b'm', b'e']);
		let e = build_set_profile_name(1, &[]);
		assert_eq!(e[2..9], [2, 2, 0, 0x0E, 1, 0, 0]);
		assert_eq!(build_get_profile_name(3)[2..8], [2, 58, 0, 0x8E, 3, 0]);
		for h in [0u8, 1] {
			let r = resp(h, &[(8, 3), (9, b'a'), (10, b'b'), (11, b'c'), (12, b'x')]);
			assert_eq!(parse_profile_name(&r, h), "abc");
			let z = resp(h, &[(8, 2), (9, b'a'), (10, 0)]);
			assert_eq!(parse_profile_name(&z, h), "");
		}
	}

	#[test]
	fn profile_name_gbk() {
		assert_eq!(encode_profile_name("FPS").unwrap(), b"FPS");
		let g = encode_profile_name("游戏").unwrap();
		assert_eq!(g, [0xD3, 0xCE, 0xCF, 0xB7]);
		assert_eq!(decode_profile_name(&g), "游戏");
		assert!(encode_profile_name(&"a".repeat(26)).is_err());
		assert!(encode_profile_name(&"a".repeat(25)).is_ok());
		assert!(encode_profile_name("bad\nname").is_err());
		assert!(encode_profile_name("\u{1F600}").is_err());
	}

	#[test]
	fn reset_profile_matches_hub() {
		assert_eq!(build_reset_profile(2)[2..8], [2, 1, 0, 0x0D, 2, 0]);
	}
}
