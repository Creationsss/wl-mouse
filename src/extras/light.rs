use anyhow::{bail, Result};
use clap::{Args, ValueEnum};
use serde::Serialize;

use super::{hex_rgb, parse_rgb};
use crate::device::Device;
use crate::models::Model;
use crate::protocol::{at, base, Buf};

const LIGHT_PAGE: u8 = 0x02;

fn light_target(wired: bool, light_device_id: u8) -> (u8, u8) {
	if wired {
		(2, 1)
	} else {
		(light_device_id, 0)
	}
}

fn wave_speed_raw(speed: u8) -> u8 {
	match speed {
		6 => 128,
		5 => 108,
		4 => 88,
		3 => 68,
		2 => 48,
		_ => 28,
	}
}

fn wave_speed_from_raw(raw: u8) -> Option<u8> {
	match raw {
		128 => Some(6),
		108 => Some(5),
		88 => Some(4),
		68 => Some(3),
		48 => Some(2),
		28 => Some(1),
		_ => None,
	}
}

pub fn build_set_light_effect(dev_id: u8, effect: u8, speed: u8, rgb: [u8; 3]) -> Buf {
	let mut buf = base(dev_id, 8, LIGHT_PAGE, 0x00);
	buf[6] = 1;
	buf[7] = 0;
	buf[8] = effect;
	buf[9] = u8::from(effect == 2);
	let raw = if effect == 2 {
		wave_speed_raw(speed)
	} else {
		speed
	};
	buf[10] = 7u8.wrapping_sub(raw);
	buf[11..14].copy_from_slice(&rgb);
	buf
}

fn build_get_light_effect(dev_id: u8) -> Buf {
	let mut buf = base(dev_id, 26, LIGHT_PAGE, 0x80);
	buf[6] = 1;
	buf
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightEffectState {
	pub effect: u8,
	pub flag: u8,
	pub speed_raw: u8,
	pub rgb: [u8; 3],
}

fn parse_light_effect(resp: &Buf, h: u8) -> LightEffectState {
	LightEffectState {
		effect: at(resp, h, 9),
		flag: at(resp, h, 10),
		speed_raw: at(resp, h, 11),
		rgb: [at(resp, h, 12), at(resp, h, 13), at(resp, h, 14)],
	}
}

pub fn decode_light_speed(effect: u8, raw: u8) -> Option<u8> {
	let inv = 7u8.wrapping_sub(raw);
	if effect == 2 {
		return wave_speed_from_raw(inv).or_else(|| wave_speed_from_raw(raw));
	}
	(1..=6).contains(&inv).then_some(inv)
}

fn brightness_raw(pct: u8) -> u8 {
	(pct.min(100) as u32 * 255 / 100) as u8
}

fn brightness_pct(raw: u8) -> u8 {
	(raw as u32 * 100).div_ceil(255) as u8
}

pub fn build_set_brightness(dev_id: u8, zone: u8, pct: u8) -> Buf {
	let mut buf = base(dev_id, 3, LIGHT_PAGE, 0x02);
	buf[6] = 1;
	buf[7] = zone;
	buf[8] = brightness_raw(pct);
	buf
}

fn build_get_brightness(dev_id: u8, zone: u8) -> Buf {
	let mut buf = base(dev_id, 3, LIGHT_PAGE, 0x82);
	buf[6] = 1;
	buf[7] = zone;
	buf
}

fn parse_brightness(resp: &Buf, h: u8) -> u8 {
	brightness_pct(at(resp, h, 9))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum LightEffect {
	Off,
	Spectrum,
	Wave,
	Static,
	Breath,
	Battery,
}

impl LightEffect {
	pub fn code(self) -> u8 {
		match self {
			LightEffect::Off => 0,
			LightEffect::Spectrum => 1,
			LightEffect::Wave => 2,
			LightEffect::Static => 4,
			LightEffect::Breath => 5,
			LightEffect::Battery => 6,
		}
	}

	pub fn from_code(code: u8) -> Option<Self> {
		match code {
			0 => Some(LightEffect::Off),
			1 => Some(LightEffect::Spectrum),
			2 => Some(LightEffect::Wave),
			4 => Some(LightEffect::Static),
			5 => Some(LightEffect::Breath),
			6 => Some(LightEffect::Battery),
			_ => None,
		}
	}

	pub fn name(self) -> &'static str {
		match self {
			LightEffect::Off => "off",
			LightEffect::Spectrum => "spectrum",
			LightEffect::Wave => "wave",
			LightEffect::Static => "static",
			LightEffect::Breath => "breath",
			LightEffect::Battery => "battery",
		}
	}

	pub(crate) fn uses_color(code: u8) -> bool {
		code == 4 || code == 5
	}

	pub(crate) fn uses_speed(code: u8) -> bool {
		code == 2 || code == 5
	}
}

#[derive(Args)]
pub struct LightArgs {
	#[arg(short, long, value_enum, help = "Lighting effect")]
	pub effect: Option<LightEffect>,
	#[arg(short, long, help = "Colour as RRGGBB (static and breath)")]
	pub color: Option<String>,
	#[arg(short, long, help = "Effect speed 1-6 (wave and breath)", value_parser = clap::value_parser!(u8).range(1..=6))]
	pub speed: Option<u8>,
	#[arg(short, long, help = "Brightness in percent (0-100)", value_parser = clap::value_parser!(u8).range(0..=100))]
	pub brightness: Option<u8>,
}

#[derive(Serialize)]
struct LightInfo {
	effect: String,
	effect_code: u8,
	color: String,
	speed: Option<u8>,
	speed_raw: u8,
	brightness: u8,
}

pub(crate) fn read_light(dev: &Device, dev_id: u8, zone: u8) -> Result<(LightEffectState, u8)> {
	let resp = dev.query(&build_get_light_effect(dev_id))?;
	let st = parse_light_effect(&resp, dev.h());
	let resp = dev.query(&build_get_brightness(dev_id, zone))?;
	Ok((st, parse_brightness(&resp, dev.h())))
}

pub(crate) fn write_light(
	dev: &Device,
	dev_id: u8,
	zone: u8,
	pct: u8,
	effect: Option<(u8, u8, [u8; 3])>,
) -> Result<()> {
	dev.query(&build_set_brightness(dev_id, zone, pct))?;
	if let Some((effect, speed, rgb)) = effect {
		dev.query(&build_set_light_effect(dev_id, effect, speed, rgb))?;
	}
	Ok(())
}

pub(crate) fn device_light_target(dev: &Device) -> (u8, u8) {
	let light_id = dev.model().map(|m| m.light_device_id()).unwrap_or(1);
	light_target(dev.is_wired(), light_id)
}

pub(crate) fn allowed_light_effects(model: Option<&Model>) -> Vec<u8> {
	match model {
		Some(m) => {
			let mut v = vec![0];
			v.extend(m.light_effects());
			v
		}
		None => vec![0, 1, 2, 4, 5, 6],
	}
}

fn light_info(st: &LightEffectState, brightness: u8) -> LightInfo {
	LightInfo {
		effect: LightEffect::from_code(st.effect)
			.map(|e| e.name().to_string())
			.unwrap_or_else(|| format!("unknown ({})", st.effect)),
		effect_code: st.effect,
		color: hex_rgb(st.rgb),
		speed: decode_light_speed(st.effect, st.speed_raw),
		speed_raw: st.speed_raw,
		brightness,
	}
}

pub fn run_light(path: Option<&str>, json: bool, args: LightArgs) -> Result<()> {
	let dev = Device::open(path)?;
	match dev.model() {
		Some(m) if !m.light_enabled_for(dev.pid()) => {
			bail!("lighting not available on this device/connection");
		}
		Some(_) => {}
		None => crate::elog!("Warning: unknown model; lighting may not be supported"),
	}
	let allowed = allowed_light_effects(dev.model());
	let (dev_id, zone) = device_light_target(&dev);
	if dev_id == 2 {
		dev.require_mouse()?;
	}

	let color = args.color.as_deref().map(parse_rgb).transpose()?;
	if let Some(e) = args.effect {
		if !allowed.contains(&e.code()) {
			let names: Vec<&str> = allowed
				.iter()
				.filter_map(|c| LightEffect::from_code(*c))
				.map(|e| e.name())
				.collect();
			bail!(
				"effect '{}' is not supported here (valid: {})",
				e.name(),
				names.join(", ")
			);
		}
	}
	let changes_effect = args.effect.is_some() || color.is_some() || args.speed.is_some();

	if changes_effect || args.brightness.is_some() {
		let (cur, cur_brightness) = read_light(&dev, dev_id, zone)?;
		if changes_effect {
			let effect = args.effect.map(|e| e.code()).unwrap_or(cur.effect);
			if color.is_some() && !LightEffect::uses_color(effect) {
				bail!("--color only applies to the static and breath effects");
			}
			if args.speed.is_some() && !LightEffect::uses_speed(effect) {
				bail!("--speed only applies to the wave and breath effects");
			}
			let speed = args
				.speed
				.or_else(|| decode_light_speed(cur.effect, cur.speed_raw))
				.unwrap_or(3);
			let rgb = color.unwrap_or(cur.rgb);
			let pct = args.brightness.unwrap_or(cur_brightness);
			write_light(&dev, dev_id, zone, pct, Some((effect, speed, rgb)))?;
		} else if let Some(pct) = args.brightness {
			write_light(&dev, dev_id, zone, pct, None)?;
		}
	}

	let (st, brightness) = read_light(&dev, dev_id, zone)?;
	let info = light_info(&st, brightness);
	crate::print_output(info, json, |i| {
		crate::out!("Effect:     {}", i.effect);
		if LightEffect::uses_color(i.effect_code) {
			crate::out!("Colour:     {}", i.color);
		}
		if LightEffect::uses_speed(i.effect_code) {
			match i.speed {
				Some(s) => crate::out!("Speed:      {s}"),
				None => crate::out!("Speed:      unknown (raw {})", i.speed_raw),
			}
		}
		crate::out!("Brightness: {}%", i.brightness);
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::extras::test_util::resp;

	#[test]
	fn light_effect_set_matches_hub() {
		let b = build_set_light_effect(1, 4, 3, [0x11, 0x22, 0x33]);
		assert_eq!(b[2..14], [1, 8, 2, 0, 1, 0, 4, 0, 4, 0x11, 0x22, 0x33]);
		assert!(b[14..].iter().all(|&x| x == 0));
		let w = build_set_light_effect(2, 2, 6, [0, 0, 0]);
		assert_eq!(w[8..11], [2, 1, 7u8.wrapping_sub(128)]);
		assert_eq!(w[10], 135);
		let w1 = build_set_light_effect(2, 2, 1, [0, 0, 0]);
		assert_eq!(w1[10], 7u8.wrapping_sub(28));
		let br = build_set_light_effect(0, 5, 6, [1, 2, 3]);
		assert_eq!(br[8..11], [5, 0, 1]);
	}

	#[test]
	fn light_effect_get_matches_hub() {
		let b = build_get_light_effect(1);
		assert_eq!(b[2..8], [1, 26, 2, 0x80, 1, 0]);
		for h in [0u8, 1] {
			let r = resp(
				h,
				&[(9, 5), (10, 0), (11, 4), (12, 0xAA), (13, 0xBB), (14, 0xCC)],
			);
			let st = parse_light_effect(&r, h);
			assert_eq!(
				st,
				LightEffectState {
					effect: 5,
					flag: 0,
					speed_raw: 4,
					rgb: [0xAA, 0xBB, 0xCC]
				}
			);
			assert_eq!(decode_light_speed(st.effect, st.speed_raw), Some(3));
		}
	}

	#[test]
	fn light_speed_roundtrip() {
		for s in 1..=6u8 {
			let w = build_set_light_effect(1, 2, s, [0; 3]);
			assert_eq!(decode_light_speed(2, w[10]), Some(s));
			let b = build_set_light_effect(1, 5, s, [0; 3]);
			assert_eq!(decode_light_speed(5, b[10]), Some(s));
		}
		assert_eq!(decode_light_speed(2, 128), Some(6));
		assert_eq!(decode_light_speed(5, 0), None);
	}

	#[test]
	fn brightness_packets_match_hub() {
		assert_eq!(
			build_set_brightness(2, 1, 50)[2..10],
			[2, 3, 2, 2, 1, 1, 127, 0]
		);
		assert_eq!(build_set_brightness(1, 0, 100)[8], 255);
		assert_eq!(build_set_brightness(1, 0, 0)[8], 0);
		assert_eq!(build_set_brightness(1, 0, 33)[8], 84);
		assert_eq!(build_get_brightness(1, 0)[2..9], [1, 3, 2, 0x82, 1, 0, 0]);
		assert_eq!(build_get_brightness(2, 1)[7], 1);
		assert_eq!(parse_brightness(&resp(1, &[(9, 127)]), 1), 50);
		assert_eq!(parse_brightness(&resp(0, &[(9, 255)]), 0), 100);
		assert_eq!(brightness_pct(84), 33);
		for p in 0..=100u8 {
			assert_eq!(brightness_pct(brightness_raw(p)), p);
		}
	}

	#[test]
	fn light_target_and_effect_codes() {
		assert_eq!(light_target(true, 0), (2, 1));
		assert_eq!(light_target(false, 0), (0, 0));
		assert_eq!(light_target(false, 1), (1, 0));
		for e in [
			LightEffect::Off,
			LightEffect::Spectrum,
			LightEffect::Wave,
			LightEffect::Static,
			LightEffect::Breath,
			LightEffect::Battery,
		] {
			assert_eq!(LightEffect::from_code(e.code()), Some(e));
		}
		assert_eq!(LightEffect::from_code(3), None);
	}
}
