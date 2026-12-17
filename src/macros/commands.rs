use std::time::Duration;

use anyhow::{bail, Result};
use serde::Serialize;

use super::events::*;
use super::packets::*;
use super::tokens::*;
use super::{MacroAction, MacroArgs};
use crate::device::Device;

fn default_name(id: u16) -> String {
	format!("Macro {id}")
}

fn check_id(id: u16) -> Result<()> {
	if !(1..=MACRO_SLOTS).contains(&id) {
		bail!("macro id must be 1-{MACRO_SLOTS}");
	}
	Ok(())
}

pub fn macro_size(dev: &Device, id: u16) -> Result<u32> {
	let resp = dev.query_delay(&build_size(id), 50)?;
	Ok(parse_size(&resp, dev.h()))
}

#[cfg(feature = "gui")]
pub(crate) fn supports_macros(dev: &Device) -> Option<bool> {
	match dev.transport().send_and_recv_opts(&build_size(1), 50, 2) {
		Ok(_) => Some(true),
		Err(e) if crate::protocol::is_unsupported(&e) => Some(false),
		Err(_) => None,
	}
}

fn read_data(dev: &Device, id: u16, size: u32) -> Result<Vec<u8>> {
	let size = size as usize;
	if size > MAX_MACRO_BYTES {
		bail!("macro {id} reports an implausible size ({size} bytes)");
	}
	let mut data = Vec::with_capacity(size);
	let mut offset = 0usize;
	while offset < size {
		let n = (size - offset).min(READ_CHUNK);
		let resp = dev.query(&build_read(id, offset as u32, n as u8))?;
		data.extend(parse_read(&resp, dev.h(), n));
		offset += n;
	}
	Ok(data)
}

fn id_list(dev: &Device) -> Result<Vec<u16>> {
	let resp = dev.query(&build_id_list(MACRO_SLOTS))?;
	Ok(parse_id_list(&resp, dev.h(), MACRO_SLOTS))
}

fn macro_name(dev: &Device, id: u16) -> Result<String> {
	let resp = dev.query(&build_get_name(id))?;
	let name = parse_name(&resp, dev.h());
	Ok(if name.trim().is_empty() {
		default_name(id)
	} else {
		name
	})
}

fn current_name(dev: &Device, id: u16) -> String {
	match id_list(dev) {
		Ok(ids) if ids.contains(&id) => macro_name(dev, id).unwrap_or_else(|_| default_name(id)),
		_ => default_name(id),
	}
}

fn allocate(dev: &Device, id: u16, size: u32) -> Result<()> {
	let mut last = None;
	for _ in 0..ALLOCATE_TRIES {
		std::thread::sleep(Duration::from_millis(30));
		match dev
			.transport()
			.send_and_recv_opts(&build_allocate(id, size), 30, 2)
		{
			Ok(_) => return Ok(()),
			Err(e) => last = Some(e),
		}
	}
	Err(last
		.unwrap_or_else(|| anyhow::anyhow!("allocation failed"))
		.context(format!("could not allocate {size} bytes for macro {id}")))
}

#[derive(Serialize)]
pub(crate) struct SlotInfo {
	pub(crate) id: u16,
	pub(crate) name: String,
	pub(crate) size: u32,
	pub(crate) empty: bool,
}

#[derive(Serialize)]
pub(crate) struct MacroInfo {
	pub(crate) id: u16,
	pub(crate) name: String,
	pub(crate) size: u32,
	pub(crate) events: Vec<String>,
}

pub(crate) struct Encoded {
	pub(crate) tokens: Vec<String>,
	pub(crate) data: Vec<u8>,
	pub(crate) held: Vec<String>,
}

pub(crate) fn list_slots(dev: &Device) -> Result<Vec<SlotInfo>> {
	let ids = id_list(dev)?;
	let mut slots = Vec::new();
	for id in 1..=MACRO_SLOTS {
		let size = macro_size(dev, id)?;
		let name = if ids.contains(&id) {
			macro_name(dev, id)?
		} else {
			default_name(id)
		};
		slots.push(SlotInfo {
			id,
			name,
			size,
			empty: size == 0,
		});
	}
	Ok(slots)
}

pub(crate) fn read_macro(dev: &Device, id: u16) -> Result<MacroInfo> {
	check_id(id)?;
	let size = macro_size(dev, id)?;
	let name = current_name(dev, id);
	let events = if size == 0 {
		Vec::new()
	} else {
		let data = read_data(dev, id, size)?;
		decode_events(&data)?.iter().map(Event::token).collect()
	};
	Ok(MacroInfo {
		id,
		name,
		size,
		events,
	})
}

pub(crate) fn delete_macro(dev: &Device, id: u16) -> Result<Vec<String>> {
	check_id(id)?;
	dev.query_delay(&build_delete(id), 60)?;
	crate::buttons::reset_macro_bindings(dev, id)
}

pub(crate) fn rename_macro(dev: &Device, id: u16, name: &str) -> Result<String> {
	check_id(id)?;
	let bytes = encode_name(name)?;
	if macro_size(dev, id)? == 0 {
		bail!("macro {id} is empty; save it first with `wl-mouse macro set {id} ...`");
	}
	dev.query(&build_rename(id, &bytes))?;
	Ok(name.trim().to_string())
}

pub(crate) fn encode_tokens(tokens: &[String]) -> Result<Encoded> {
	let parsed = parse_tokens(tokens)?;
	let data = encode_events(&parsed)?;
	if data.len() > MAX_MACRO_BYTES {
		bail!(
			"macro is too large ({} bytes, max {MAX_MACRO_BYTES})",
			data.len()
		);
	}
	Ok(Encoded {
		tokens: parsed.iter().map(Event::token).collect(),
		held: unbalanced(&parsed),
		data,
	})
}

#[cfg(feature = "gui")]
pub(crate) fn check_name(name: &str) -> Result<()> {
	encode_name(name).map(|_| ())
}

#[cfg(feature = "gui")]
pub(crate) fn macro_stats(tokens: &[String]) -> Result<(usize, u64)> {
	let parsed = parse_tokens(tokens)?;
	let events = parsed
		.iter()
		.filter(|e| !matches!(e, Event::Delay(_)))
		.count();
	let ms = parsed
		.iter()
		.map(|e| match e {
			Event::Delay(d) => u64::from(*d),
			_ => 0,
		})
		.sum();
	Ok((events, ms))
}

pub(crate) fn save_macro(
	dev: &Device,
	id: u16,
	data: &[u8],
	name: Option<String>,
) -> Result<(String, u32)> {
	check_id(id)?;
	if data.is_empty() || data.len() > MAX_MACRO_BYTES {
		bail!(
			"macro data must be 1-{MAX_MACRO_BYTES} bytes (got {})",
			data.len()
		);
	}
	let (final_name, name_bytes) = match name {
		Some(n) => {
			let b = encode_name(&n)?;
			(n.trim().to_string(), b)
		}
		None => {
			let n = current_name(dev, id);
			match encode_name(&n) {
				Ok(b) => (n, b),
				Err(_) => {
					let n = default_name(id);
					let b = encode_name(&n)?;
					(n, b)
				}
			}
		}
	};
	allocate(dev, id, data.len() as u32)?;
	for (i, chunk) in data.chunks(WRITE_CHUNK).enumerate() {
		dev.query(&build_write(id, (i * WRITE_CHUNK) as u32, chunk))?;
	}
	let size = macro_size(dev, id)?;
	if size as usize != data.len() {
		bail!(
			"verification failed: macro {id} reports {size} bytes, expected {}",
			data.len()
		);
	}
	let back = read_data(dev, id, size)?;
	if back != data {
		bail!("verification failed: macro {id} data read back differs from what was written");
	}
	dev.query(&build_rename(id, &name_bytes))?;
	Ok((final_name, size))
}

#[derive(Serialize)]
struct DeleteResult {
	id: u16,
	unbound: Vec<String>,
}

#[derive(Serialize)]
struct RenameResult {
	id: u16,
	name: String,
}

pub fn run(path: Option<&str>, json: bool, args: MacroArgs) -> Result<()> {
	run_action(path, json, args).map_err(|e| {
		if crate::protocol::is_unsupported(&e) {
			e.context("this mouse's firmware does not support macros")
		} else {
			e
		}
	})
}

fn run_action(path: Option<&str>, json: bool, args: MacroArgs) -> Result<()> {
	match args.action.unwrap_or(MacroAction::List) {
		MacroAction::List => {
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			let slots = list_slots(&dev)?;
			crate::print_output(slots, json, |items| {
				for s in items {
					if s.empty {
						crate::out!("{}: {} (empty)", s.id, s.name);
					} else {
						crate::out!("{}: {} ({} bytes)", s.id, s.name, s.size);
					}
				}
			})
		}
		MacroAction::Show { id } => {
			check_id(id)?;
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			let info = read_macro(&dev, id)?;
			crate::print_output(info, json, |m| {
				if m.events.is_empty() {
					crate::out!("Macro {} ({}): empty", m.id, m.name);
				} else {
					crate::out!("Macro {} ({}, {} bytes):", m.id, m.name, m.size);
					crate::out!("{}", m.events.join(" "));
				}
			})
		}
		MacroAction::Delete { id, yes } => {
			check_id(id)?;
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			if !yes && !crate::confirm(&format!("Delete macro {id}?"))? {
				bail!("aborted");
			}
			let unbound = delete_macro(&dev, id)?;
			crate::print_output(DeleteResult { id, unbound }, json, |r| {
				crate::out!("Macro {} deleted", r.id);
				for b in r.unbound {
					crate::out!("  reset {b} to its default");
				}
			})
		}
		MacroAction::Rename { id, name } => {
			check_id(id)?;
			encode_name(&name)?;
			let dev = Device::open(path)?;
			dev.require_mouse()?;
			let name = rename_macro(&dev, id, &name)?;
			crate::print_output(RenameResult { id, name }, json, |r| {
				crate::out!("Macro {} renamed to {}", r.id, r.name);
			})
		}
		MacroAction::Set { id, name, events } => {
			check_id(id)?;
			let enc = encode_tokens(&events)?;
			if let Some(n) = &name {
				encode_name(n)?;
			}
			if !enc.held.is_empty() {
				crate::elog!(
					"Warning: still held at the end of the macro: {}",
					enc.held.join(", ")
				);
			}

			let dev = Device::open(path)?;
			dev.require_mouse()?;
			let (final_name, size) = save_macro(&dev, id, &enc.data, name)?;
			crate::print_output(
				MacroInfo {
					id,
					name: final_name,
					size,
					events: enc.tokens,
				},
				json,
				|m| {
					crate::out!(
						"Macro {} ({}) saved: {} events, {} bytes",
						m.id,
						m.name,
						m.events.len(),
						m.size
					);
				},
			)
		}
	}
}

#[cfg(all(test, feature = "gui"))]
mod tests {
	use super::*;

	#[test]
	fn stats_count_events_and_delays() {
		let toks: Vec<String> = ["+lctrl", "20ms", "press:c", "1.5s", "-lctrl"]
			.iter()
			.map(|s| s.to_string())
			.collect();
		assert_eq!(macro_stats(&toks).unwrap(), (4, 1520));
		assert!(macro_stats(&[]).is_err());
		assert!(check_name("Copy").is_ok());
		assert!(check_name(&"a".repeat(26)).is_err());
	}
}
