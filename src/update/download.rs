use anyhow::{bail, Context, Result};
use serde::Serialize;

use super::version::version_from_filename;
use super::{Target, HTTP_TIMEOUT, MAX_DOWNLOAD};
use crate::bootloader::{PROGRAM512_CHUNK, PROGRAM_CHUNK};
use crate::consts::*;
use crate::fwhash::{self, Integrity};
use crate::hex::{self, HexImage};
use crate::models::Model;

pub fn encode_segment(s: &str) -> String {
	let mut out = String::new();
	for b in s.bytes() {
		if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
			out.push(b as char);
		} else {
			out.push_str(&format!("%{b:02X}"));
		}
	}
	out
}

pub(super) fn http_agent() -> ureq::Agent {
	let config = ureq::Agent::config_builder()
		.https_only(true)
		.timeout_global(Some(HTTP_TIMEOUT))
		.build();
	ureq::Agent::new_with_config(config)
}

pub(super) fn fetch(agent: &ureq::Agent, rel: &str) -> Result<Vec<u8>> {
	let url = format!("{CONFIG_BASE}{rel}");
	let mut resp = agent
		.get(&url)
		.call()
		.with_context(|| format!("download failed: {url}"))?;
	resp.body_mut()
		.with_config()
		.limit(MAX_DOWNLOAD)
		.read_to_vec()
		.with_context(|| format!("download failed or larger than {MAX_DOWNLOAD} bytes: {url}"))
}

fn fw_path(model: &Model, file: &str) -> String {
	format!(
		"fwfiles/{}/{}",
		encode_segment(&model.fw_folder),
		encode_segment(file)
	)
}

#[derive(Clone, Debug, Serialize)]
pub struct FwFile {
	pub mcu: usize,
	pub device_id: u8,
	pub channel: &'static str,
	pub file: String,
	pub sha256: String,
	pub pinned: bool,
	pub version: String,
	#[serde(serialize_with = "ser_hex")]
	pub base: u32,
	pub len: usize,
	pub packets: usize,
	#[serde(skip)]
	pub image: HexImage,
}

fn ser_hex<S: serde::Serializer>(v: &u32, s: S) -> std::result::Result<S::Ok, S::Error> {
	s.serialize_str(&format!("{v:#010x}"))
}

pub(super) fn download(
	agent: &ureq::Agent,
	t: &Target,
	allow_unknown: bool,
) -> Result<[Option<FwFile>; 2]> {
	let mut out: [Option<FwFile>; 2] = [None, None];
	for (mcu, name) in t.files.iter().enumerate() {
		let Some(name) = name else { continue };
		crate::elog!("Downloading {name} ...");
		let raw = fetch(agent, &fw_path(&t.model, name))?;
		let (sha256, pinned) = match fwhash::check(name, &raw) {
			Integrity::Pinned => (fwhash::sha256_hex(&raw), true),
			Integrity::Unknown(actual) => {
				if !allow_unknown {
					bail!(
						"{name} is not a known firmware file (sha256 {actual}); \
						 re-run with --allow-unknown-firmware to flash it anyway"
					);
				}
				crate::elog!("Warning: unknown firmware file {name} (sha256 {actual})");
				(actual, false)
			}
			Integrity::Mismatch { expected, actual } => {
				if !allow_unknown {
					bail!(
						"{name} does not match the known checksum (expected {expected}, got {actual}); \
						 the file changed on the server or the download was tampered with. \
						 Re-run with --allow-unknown-firmware to flash it anyway"
					);
				}
				crate::elog!("Warning: {name} sha256 {actual} differs from known {expected}");
				(actual, false)
			}
		};
		let text = std::str::from_utf8(&raw).context("firmware file is not text")?;
		let image =
			hex::parse_str(text).with_context(|| format!("invalid firmware file {name}"))?;
		if !hex::matches_hub(text, &image) {
			bail!(
				"{name}: the image layout is ambiguous (address gaps across segments); \
				 refusing to flash something the vendor tool would place differently"
			);
		}
		let chunk = if t.uses_512(mcu) {
			PROGRAM512_CHUNK
		} else {
			PROGRAM_CHUNK
		};
		out[mcu] = Some(FwFile {
			mcu,
			device_id: t.mcu_device_id(mcu),
			channel: if t.uses_512(mcu) { "512" } else { "64" },
			file: name.clone(),
			sha256,
			pinned,
			version: version_from_filename(name),
			base: image.base,
			len: image.data.len(),
			packets: image.data.len().div_ceil(chunk),
			image,
		});
	}
	Ok(out)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn url_encoding() {
		assert_eq!(
			encode_segment("MIAO 8K Mouse_1_000_Chip_App_v01.00.02.11_20260829-(v506u6).hex"),
			"MIAO%208K%20Mouse_1_000_Chip_App_v01.00.02.11_20260829-%28v506u6%29.hex"
		);
		assert_eq!(encode_segment("WL_X(LM20)"), "WL_X%28LM20%29");
	}
}
