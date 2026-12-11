use anyhow::{bail, Result};
use serde::Serialize;

use super::channel::{sleep_ms, Lcd};
use super::packets::{
	build_delete_images, build_get_default, build_get_mic, build_get_state, build_get_touch_link,
	build_set_default, build_set_mic, build_set_state, build_set_touch_link,
};
use super::prepare::{screen_kind, ScreenKind};
use crate::device::Device;
use crate::types::onoff;

pub fn default_screen_name(v: u8) -> &'static str {
	match v {
		1 => "mouse",
		2 => "usb",
		3 => "media",
		_ => "unknown",
	}
}

fn parse_default_screen(s: &str) -> Result<u8> {
	Ok(match s.to_lowercase().as_str() {
		"mouse" | "1" => 1,
		"usb" | "monitor" | "2" => 2,
		"media" | "3" => 3,
		_ => bail!("expected mouse, usb or media, got '{s}'"),
	})
}

#[derive(Serialize)]
struct StateOut {
	screen: bool,
	#[serde(skip_serializing_if = "Option::is_none")]
	default_screen: Option<&'static str>,
	#[serde(skip_serializing_if = "Option::is_none")]
	default_screen_code: Option<u8>,
	#[serde(skip_serializing_if = "Option::is_none")]
	parameters: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	touch_link: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	mic: Option<bool>,
}

pub(super) fn open_screen(path: Option<&str>) -> Result<Device> {
	let dev = Device::open(path)?;
	match dev.model() {
		Some(m) if !m.screen() => bail!("{} has no dongle screen", m.model_en),
		Some(_) => {}
		None => crate::elog!("Warning: unknown model, the dongle may have no screen"),
	}
	match dev.conn() {
		Some(c) if c.is_wired() => {
			bail!("screen settings live on the dongle: connect through the dongle, not the cable")
		}
		Some(_) => {}
		None => crate::elog!("Warning: unknown connection type"),
	}
	Ok(dev)
}

fn is_rect(dev: &Device) -> bool {
	matches!(screen_kind(dev), Some(ScreenKind::Rect { .. }))
}

fn touch_supported(dev: &Device) -> bool {
	dev.model().is_none_or(|m| m.touch_double_link())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScreenState {
	pub rect: bool,
	pub screen: bool,
	pub default: u8,
	pub touch: Option<bool>,
	pub mic: Option<bool>,
}

pub(crate) fn read_state(dev: &Device) -> Result<ScreenState> {
	let lcd = Lcd::open(dev)?;
	let size = lcd.size();
	let rect = is_rect(dev);
	let screen = lcd.get_value(&build_get_state(size))? != 0;
	let default = lcd.get_value(&build_get_default(size))?;
	let touch = if rect && touch_supported(dev) {
		Some(lcd.get_value(&build_get_touch_link(size))? == 1)
	} else {
		None
	};
	let mic = if rect {
		None
	} else {
		Lcd::std(dev)
			.get_value(&build_get_mic())
			.ok()
			.map(|v| v != 0)
	};
	Ok(ScreenState {
		rect,
		screen,
		default,
		touch,
		mic,
	})
}

pub(crate) fn write_state(dev: &Device, on: bool) -> Result<()> {
	let lcd = Lcd::open(dev)?;
	lcd.query_lenient(&build_set_state(lcd.size(), on))?;
	sleep_ms(if on { 200 } else { 3000 });
	Ok(())
}

pub(crate) fn write_default(dev: &Device, code: u8) -> Result<()> {
	let lcd = Lcd::open(dev)?;
	lcd.query_lenient(&build_set_default(lcd.size(), code))
}

pub(crate) fn write_touch_link(dev: &Device, on: bool) -> Result<()> {
	if !touch_supported(dev) {
		bail!("touch double-tap link is not supported on this model");
	}
	let lcd = Lcd::open(dev)?;
	lcd.query(&build_set_touch_link(lcd.size(), on))?;
	Ok(())
}

pub(crate) fn write_mic(dev: &Device, on: bool) -> Result<()> {
	if is_rect(dev) {
		bail!("the microphone setting exists only on HUAN / HUAN M dongles");
	}
	Lcd::std(dev).query_lenient(&build_set_mic(on))?;
	sleep_ms(500);
	Ok(())
}

pub(crate) fn delete_images(dev: &Device) -> Result<()> {
	let lcd = Lcd::open(dev)?;
	lcd.query(&build_delete_images(lcd.size()))?;
	sleep_ms(50);
	Ok(())
}

pub(super) fn show(path: Option<&str>, json: bool) -> Result<()> {
	let dev = open_screen(path)?;
	let st = read_state(&dev)?;
	let rect = st.rect;
	let def = st.default;
	let out = StateOut {
		screen: st.screen,
		default_screen: rect.then(|| default_screen_name(def)),
		default_screen_code: rect.then_some(def),
		parameters: (!rect).then_some(def != 0),
		touch_link: st.touch,
		mic: st.mic,
	};
	crate::print_output(out, json, |o| {
		crate::out!("Screen:         {}", onoff(o.screen));
		if let Some(d) = o.default_screen {
			crate::out!("Default screen: {d}");
		}
		if let Some(p) = o.parameters {
			crate::out!("Parameters:     {}", onoff(p));
		}
		if let Some(t) = o.touch_link {
			crate::out!("Touch link:     {}", onoff(t));
		}
		if let Some(m) = o.mic {
			crate::out!("Microphone:     {}", onoff(m));
		}
	})
}

pub(super) fn set_state(path: Option<&str>, json: bool, on: bool) -> Result<()> {
	let dev = open_screen(path)?;
	write_state(&dev, on)?;
	crate::print_output(serde_json::json!({ "screen": on }), json, |_| {
		crate::out!("Screen turned {}", onoff(on))
	})
}

pub(super) fn default_screen(path: Option<&str>, json: bool, value: Option<String>) -> Result<()> {
	let dev = open_screen(path)?;
	let rect = is_rect(&dev);
	let code = match value.as_deref() {
		None => None,
		Some(v) if rect => Some(parse_default_screen(v)?),
		Some(v) => Some(crate::parse_bool(v)? as u8),
	};
	let v = match code {
		Some(c) => {
			write_default(&dev, c)?;
			c
		}
		None => {
			let lcd = Lcd::open(&dev)?;
			lcd.get_value(&build_get_default(lcd.size()))?
		}
	};
	let set = code.is_some();
	if rect {
		let name = default_screen_name(v);
		crate::print_output(
			serde_json::json!({ "default_screen": name, "default_screen_code": v }),
			json,
			|_| {
				if set {
					crate::out!("Default screen set to {name}");
				} else {
					crate::out!("{name}");
				}
			},
		)
	} else {
		let on = v != 0;
		crate::print_output(serde_json::json!({ "parameters": on }), json, |_| {
			if set {
				crate::out!("Parameter display set to {}", onoff(on));
			} else {
				crate::out!("{}", onoff(on));
			}
		})
	}
}

pub(super) fn touch_link(path: Option<&str>, json: bool, value: Option<String>) -> Result<()> {
	let want = value.as_deref().map(crate::parse_bool).transpose()?;
	let dev = open_screen(path)?;
	if !touch_supported(&dev) {
		bail!("touch double-tap link is not supported on this model");
	}
	let on = match want {
		Some(v) => {
			write_touch_link(&dev, v)?;
			v
		}
		None => {
			let lcd = Lcd::open(&dev)?;
			lcd.get_value(&build_get_touch_link(lcd.size()))? == 1
		}
	};
	crate::print_output(serde_json::json!({ "touch_link": on }), json, |_| {
		if want.is_some() {
			crate::out!("Touch link set to {}", onoff(on));
		} else {
			crate::out!("{}", onoff(on));
		}
	})
}

pub(super) fn mic(path: Option<&str>, json: bool, value: Option<String>) -> Result<()> {
	let want = value.as_deref().map(crate::parse_bool).transpose()?;
	let dev = open_screen(path)?;
	if is_rect(&dev) {
		bail!("the microphone setting exists only on HUAN / HUAN M dongles");
	}
	let on = match want {
		Some(v) => {
			write_mic(&dev, v)?;
			v
		}
		None => Lcd::std(&dev).get_value(&build_get_mic())? != 0,
	};
	crate::print_output(serde_json::json!({ "mic": on }), json, |_| {
		if want.is_some() {
			crate::out!("Microphone set to {}", onoff(on));
		} else {
			crate::out!("{}", onoff(on));
		}
	})
}

pub(super) fn clear_images(path: Option<&str>, json: bool, yes: bool) -> Result<()> {
	let dev = open_screen(path)?;
	if !yes
		&& !crate::confirm(&format!(
			"Delete all user images from the {} dongle?",
			dev.name
		))? {
		bail!("aborted");
	}
	delete_images(&dev)?;
	crate::print_output(serde_json::json!({ "images_cleared": true }), json, |_| {
		crate::out!("User images deleted")
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn default_screen_names() {
		assert_eq!(parse_default_screen("USB").unwrap(), 2);
		assert!(parse_default_screen("x").is_err());
		assert_eq!(default_screen_name(3), "media");
	}
}
