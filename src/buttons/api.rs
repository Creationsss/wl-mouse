use anyhow::{bail, Result};

pub(crate) use super::action::{Action, MacroMode};
use super::action::{BUTTON_CODES, DPI_CYCLE, DPI_CYCLE_DOWN, DPI_DOWN, DPI_UP, MEDIA};
pub(crate) use super::btn::{Btn, DONGLE_BUTTONS, MOUSE_BUTTONS};
use super::commands::{apply, validate_action};
pub(crate) use super::describe::{
	btn_label, button_label, describe, dpi_label, media_label, profile_label,
};
use super::dongle::{buttons_for, read_button};
use crate::device::Device;

pub(crate) const DPI_ACTIONS: [u8; 4] = [DPI_UP, DPI_DOWN, DPI_CYCLE, DPI_CYCLE_DOWN];

pub(crate) fn mouse_codes() -> &'static [(u8, &'static str)] {
	BUTTON_CODES
}

pub(crate) fn media_codes() -> &'static [(u16, &'static str)] {
	MEDIA
}

pub(crate) fn read_mappings(dev: &Device, profile: u8) -> Result<Vec<(Btn, Action)>> {
	let mut out = Vec::new();
	for (btn, device_id) in buttons_for(dev, false) {
		out.push((btn, read_button(dev, device_id, profile, btn)?));
	}
	Ok(out)
}

pub(crate) fn left_clicks(list: &[(Btn, Action)]) -> usize {
	let left = Action::Button(1);
	list.iter()
		.filter(|(b, a)| !b.is_dongle() && *a == left)
		.count()
}

pub(crate) fn check_left_click(list: &[(Btn, Action)]) -> Result<()> {
	if left_clicks(list) == 0 {
		bail!(
			"this would leave no button mapped to left click; map another button to 'left' first"
		);
	}
	Ok(())
}

pub(crate) fn write_order(changes: &[(Btn, Action)]) -> Vec<(Btn, Action)> {
	let left = Action::Button(1);
	let mut out = changes.to_vec();
	out.sort_by_key(|(_, a)| *a != left);
	out
}

pub(crate) fn write_mappings(dev: &Device, profile: u8, changes: &[(Btn, Action)]) -> Result<()> {
	for (_, action) in changes {
		validate_action(dev, action, true, false)?;
	}
	for (btn, action) in write_order(changes) {
		apply(dev, profile, btn, &action, true)?;
	}
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn left_click_guard_and_order() {
		let swap = vec![
			(Btn::Left, Action::Button(2)),
			(Btn::Right, Action::Button(1)),
			(Btn::DongleTop, Action::Button(1)),
		];
		assert_eq!(left_clicks(&swap), 1);
		assert!(check_left_click(&swap).is_ok());
		let none = vec![
			(Btn::Left, Action::Disable),
			(Btn::Right, Action::Button(2)),
			(Btn::DongleTop, Action::Button(1)),
		];
		assert!(check_left_click(&none).is_err());
		let order = write_order(&swap[..2]);
		assert_eq!(order[0].0, Btn::Right);
		assert_eq!(order[1].0, Btn::Left);
	}
}
