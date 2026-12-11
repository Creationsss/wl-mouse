use std::fmt;

use anyhow::{bail, Result};

use super::action::*;
use super::packets::GET_DATA_LEN;
use crate::keys;

impl Action {
	pub fn parse(s: &str) -> Result<Action> {
		let s = s.trim();
		let lower = s.to_ascii_lowercase();
		if let Some((c, _)) = BUTTON_CODES.iter().find(|(_, n)| *n == lower) {
			return Ok(Action::Button(*c));
		}
		let simple = match lower.as_str() {
			"disable" | "disabled" | "off" | "none" => Some(Action::Disable),
			"double-click" | "doubleclick" => Some(Action::DoubleClick),
			"dpi-up" => Some(Action::Dpi(DPI_UP)),
			"dpi-down" => Some(Action::Dpi(DPI_DOWN)),
			"dpi-cycle" | "dpi-cycle-up" | "dpi-loop" => Some(Action::Dpi(DPI_CYCLE)),
			"dpi-cycle-down" | "dpi-loop-down" => Some(Action::Dpi(DPI_CYCLE_DOWN)),
			"profile-up" => Some(Action::Profile(1)),
			"profile-down" => Some(Action::Profile(2)),
			"profile-cycle" | "profile-cycle-up" | "profile-loop" => Some(Action::Profile(3)),
			"profile-cycle-down" | "profile-loop-down" => Some(Action::Profile(4)),
			"polling-cycle" | "polling-rate-cycle" => Some(Action::PollingCycle),
			"lod-cycle" => Some(Action::LodCycle),
			_ => None,
		};
		if let Some(a) = simple {
			return Ok(a);
		}
		let Some((head, rest)) = s.split_once(':') else {
			bail!("unknown action '{s}' (see `wl-mouse button set --help`)");
		};
		match head.to_ascii_lowercase().as_str() {
			"dpi-lock" => parse_dpi_lock(rest),
			"media" => parse_media(rest).map(Action::Media),
			"key" => parse_key_combo(rest),
			"macro" => parse_macro(rest),
			"raw" => parse_raw(rest),
			_ => bail!("unknown action '{s}' (see `wl-mouse button set --help`)"),
		}
	}
}

impl fmt::Display for Action {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Action::Disable => write!(f, "disable"),
			Action::Button(c) => {
				let name = BUTTON_CODES
					.iter()
					.find(|(code, _)| code == c)
					.map(|(_, n)| *n)
					.unwrap_or("?");
				write!(f, "{name}")
			}
			Action::DoubleClick => write!(f, "double-click"),
			Action::Key { mods, usage } => {
				let mut parts: Vec<String> = keys::modifier_bits()
					.filter(|b| mods & b != 0)
					.filter_map(keys::modifier_short)
					.map(str::to_string)
					.collect();
				if *usage != 0 || parts.is_empty() {
					parts.push(keys::key_name(*usage));
				}
				write!(f, "key:{}", parts.join("+"))
			}
			Action::Media(u) => match MEDIA.iter().find(|(c, _)| c == u) {
				Some((_, n)) => write!(f, "media:{n}"),
				None => write!(f, "media:0x{u:04x}"),
			},
			Action::Dpi(c) => write!(
				f,
				"{}",
				match *c {
					DPI_UP => "dpi-up",
					DPI_DOWN => "dpi-down",
					DPI_CYCLE => "dpi-cycle",
					_ => "dpi-cycle-down",
				}
			),
			Action::DpiLock(x, y) if x == y => write!(f, "dpi-lock:{x}"),
			Action::DpiLock(x, y) => write!(f, "dpi-lock:{x}x{y}"),
			Action::Profile(c) => write!(
				f,
				"{}",
				match *c {
					1 => "profile-up",
					2 => "profile-down",
					3 => "profile-cycle",
					_ => "profile-cycle-down",
				}
			),
			Action::PollingCycle => write!(f, "polling-cycle"),
			Action::LodCycle => write!(f, "lod-cycle"),
			Action::Macro { id, mode } => match mode {
				MacroMode::Times(1) => write!(f, "macro:{id}"),
				MacroMode::Times(n) => write!(f, "macro:{id}:times={n}"),
				MacroMode::Hold => write!(f, "macro:{id}:hold"),
				MacroMode::Toggle => write!(f, "macro:{id}:toggle"),
			},
			Action::Raw { kind, data } => {
				let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
				if hex.is_empty() {
					write!(f, "raw:{kind}")
				} else {
					write!(f, "raw:{kind}:{hex}")
				}
			}
		}
	}
}

fn parse_u16_any(s: &str) -> Option<u16> {
	let s = s.trim();
	match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
		Some(h) => u16::from_str_radix(h, 16).ok(),
		None => s.parse().ok(),
	}
}

fn parse_dpi_lock(rest: &str) -> Result<Action> {
	let lower = rest.to_ascii_lowercase();
	let (x, y) = match lower.split_once('x') {
		Some((x, y)) => (x.trim().parse::<u16>(), y.trim().parse::<u16>()),
		None => (lower.trim().parse::<u16>(), lower.trim().parse::<u16>()),
	};
	match (x, y) {
		(Ok(x), Ok(y)) => Ok(Action::DpiLock(x, y)),
		_ => bail!("invalid DPI lock value '{rest}' (expected dpi-lock:<dpi> or dpi-lock:<x>x<y>)"),
	}
}

fn parse_media(rest: &str) -> Result<u16> {
	let n = rest.trim().to_ascii_lowercase();
	if let Some((c, _)) = MEDIA.iter().find(|(_, name)| *name == n) {
		return Ok(*c);
	}
	if let Some((_, c)) = MEDIA_ALIASES.iter().find(|(a, _)| *a == n) {
		return Ok(*c);
	}
	if let Some(v) = n.strip_prefix("0x").and_then(|_| parse_u16_any(&n)) {
		return Ok(v);
	}
	let names: Vec<&str> = MEDIA.iter().map(|(_, n)| *n).collect();
	bail!(
		"unknown media key '{rest}' ({}, or 0xNNNN)",
		names.join(", ")
	)
}

fn parse_key_combo(rest: &str) -> Result<Action> {
	let parts: Vec<&str> = rest.split('+').map(str::trim).collect();
	if parts.iter().any(|p| p.is_empty()) {
		bail!("invalid key combination '{rest}' (example: key:ctrl+shift+a)");
	}
	let mut mods = 0u8;
	let mut usage = 0u8;
	let last = parts.len() - 1;
	for (i, p) in parts.iter().enumerate() {
		if let Some(bit) = keys::modifier_bit(p) {
			mods |= bit;
			continue;
		}
		if i != last {
			bail!("'{p}' is not a modifier (ctrl, shift, alt, win, rctrl, rshift, ralt, rwin)");
		}
		usage = match keys::key_usage(p) {
			Some(u) => u,
			None => bail!("unknown key '{p}'"),
		};
		if (0xE0..=0xE7).contains(&usage) {
			bail!("use modifier names (ctrl, shift, ...) instead of modifier usage codes");
		}
	}
	if mods == 0 && usage == 0 {
		bail!("key action needs a key or a modifier");
	}
	Ok(Action::Key { mods, usage })
}

fn parse_macro(rest: &str) -> Result<Action> {
	let mut it = rest.split(':');
	let id_s = it.next().unwrap_or("");
	let id: u16 = match id_s.trim().parse() {
		Ok(v @ 1..=4) => v,
		_ => bail!("macro id must be 1-4 (got '{id_s}')"),
	};
	let mode = match it.next().map(|m| m.trim().to_ascii_lowercase()) {
		None => MacroMode::Times(1),
		Some(m) if m == "hold" || m == "repeat" => MacroMode::Hold,
		Some(m) if m == "toggle" => MacroMode::Toggle,
		Some(m) => match m.strip_prefix("times=").map(|n| n.parse::<u8>()) {
			Some(Ok(n @ 1..=255)) => MacroMode::Times(n),
			Some(_) => bail!("macro repeat count must be 1-255"),
			None => bail!("unknown macro mode '{m}' (times=N, hold, toggle)"),
		},
	};
	if it.next().is_some() {
		bail!("invalid macro action 'macro:{rest}'");
	}
	Ok(Action::Macro { id, mode })
}

fn parse_raw(rest: &str) -> Result<Action> {
	let (k, hex) = rest.split_once(':').unwrap_or((rest, ""));
	let kind: u8 = match k.trim().parse() {
		Ok(v) if v != 0xFF => v,
		_ => bail!("raw action type must be 0-254"),
	};
	let hex = hex.trim();
	if hex.len() % 2 != 0 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
		bail!("raw action data must be hex bytes");
	}
	let data: Vec<u8> = (0..hex.len())
		.step_by(2)
		.map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0))
		.collect();
	if data.len() > GET_DATA_LEN as usize {
		bail!("raw action data is limited to {GET_DATA_LEN} bytes");
	}
	Ok(Action::Raw { kind, data })
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn aliases_and_errors() {
		assert_eq!(Action::parse("media:vol+").unwrap(), Action::Media(0xE9));
		assert_eq!(
			Action::parse("media:0x1234").unwrap(),
			Action::Media(0x1234)
		);
		assert_eq!(
			Action::parse("key:Ctrl+C").unwrap(),
			Action::Key { mods: 1, usage: 6 }
		);
		assert_eq!(
			Action::parse("key:ctrl+-").unwrap(),
			Action::Key { mods: 1, usage: 45 }
		);
		for bad in [
			"key:",
			"key:a+ctrl+b",
			"key:ctrl++a",
			"key:nope",
			"macro:5",
			"macro:0",
			"macro:1:times=0",
			"macro:1:times=256",
			"macro:1:bogus",
			"media:nope",
			"dpi-lock:abc",
			"raw:255",
			"raw:3:abc",
			"frobnicate",
		] {
			assert!(Action::parse(bad).is_err(), "{bad}");
		}
	}
}
