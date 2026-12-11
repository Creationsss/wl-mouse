use anyhow::{bail, Result};

use super::dongle::{device_id_for, read_button, write_button};
use super::packets::MOUSE_DEVICE_ID;
use super::{Action, Btn, Mapping, MOUSE_BUTTONS};
use crate::device::Device;

fn left_click_after(current: &[(Btn, Action)], target: Btn, new: &Action) -> usize {
	let left = Action::Button(1);
	let mut n = current
		.iter()
		.filter(|(b, a)| *b != target && *a == left)
		.count();
	if *new == left {
		n += 1;
	}
	n
}

pub(super) fn check_left_click(dev: &Device, profile: u8, target: Btn, new: &Action) -> Result<()> {
	if target.is_dongle() {
		return Ok(());
	}
	let mut current = Vec::new();
	for b in MOUSE_BUTTONS {
		current.push((b, read_button(dev, MOUSE_DEVICE_ID, profile, b)?));
	}
	if target == Btn::Dpi {
		current.push((target, read_button(dev, MOUSE_DEVICE_ID, profile, target)?));
	}
	if left_click_after(&current, target, new) == 0 {
		bail!(
			"this would leave no button mapped to left click; map another button to 'left' first or pass --force"
		);
	}
	Ok(())
}

pub(super) fn parse_target(s: &str, advanced: bool) -> Result<Btn> {
	let btn = Btn::parse(s)?;
	if btn == Btn::Dpi && !advanced {
		bail!(
			"the DPI button is not remappable in the official software; pass --advanced to use it"
		);
	}
	Ok(btn)
}

pub(super) fn validate_action(
	dev: &Device,
	action: &Action,
	advanced: bool,
	force: bool,
) -> Result<()> {
	match action {
		Action::DpiLock(x, y) => {
			dev.check_dpi(*x)?;
			dev.check_dpi(*y)?;
			if x != y && dev.model().is_some_and(|m| !m.dpi_xy()) {
				bail!("this model does not support separate X/Y DPI");
			}
		}
		Action::Raw { .. } if !advanced => bail!("raw actions require --advanced"),
		Action::Macro { id, .. } if !force && crate::macros::macro_size(dev, *id)? == 0 => {
			bail!(
				"macro {id} is empty; save it first with `wl-mouse macro set {id} ...` (or pass --force)"
			);
		}
		_ => {}
	}
	Ok(())
}

pub(super) fn apply(
	dev: &Device,
	profile: u8,
	btn: Btn,
	action: &Action,
	force: bool,
) -> Result<Mapping> {
	let device_id = device_id_for(dev, btn)?;
	if !force {
		check_left_click(dev, profile, btn, action)?;
	}
	write_button(dev, device_id, profile, btn, action)?;
	let after = read_button(dev, device_id, profile, btn)?;
	if after != *action {
		bail!(
			"{} reads back as '{after}' instead of '{action}' after writing",
			btn.name()
		);
	}
	Ok(Mapping::new(btn, &after))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn left_click_guard() {
		let cur = vec![
			(Btn::Left, Action::Button(1)),
			(Btn::Right, Action::Button(2)),
			(Btn::Middle, Action::Button(3)),
			(Btn::Back, Action::Button(4)),
			(Btn::Forward, Action::Button(5)),
		];
		assert_eq!(left_click_after(&cur, Btn::Left, &Action::Disable), 0);
		assert_eq!(left_click_after(&cur, Btn::Right, &Action::Disable), 1);
		assert_eq!(left_click_after(&cur, Btn::Back, &Action::Button(1)), 2);
		let none = vec![
			(Btn::Left, Action::Disable),
			(Btn::Right, Action::Button(2)),
		];
		assert_eq!(left_click_after(&none, Btn::Right, &Action::Button(1)), 1);
	}
}
