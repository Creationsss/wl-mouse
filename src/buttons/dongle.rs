use anyhow::{bail, Result};

use super::action::Action;
use super::btn::{Btn, DONGLE_BUTTONS, MOUSE_BUTTONS};
use super::packets::*;
use crate::device::Device;
use crate::models::Conn;

enum DongleButtons {
	Available(u8),
	Unknown,
	Unavailable(String),
}

fn dongle_buttons(dev: &Device) -> DongleButtons {
	let Some(model) = dev.model() else {
		return DongleButtons::Unknown;
	};
	if !model.has_receiver_keys() {
		return DongleButtons::Unavailable(format!("{} has no dongle buttons", model.model_en));
	}
	if dev.conn() != Some(Conn::Dongle8k) {
		return DongleButtons::Unavailable(
			"dongle buttons can only be remapped through the 8K dongle".into(),
		);
	}
	let eid = dev
		.transport()
		.send_and_recv_opts(&build_get_receiver_eid(), 100, 1)
		.map(|r| parse_receiver_eid(&r, dev.h()))
		.unwrap_or(0);
	if eid == 1 {
		return DongleButtons::Unavailable("this dongle edition has no remappable buttons".into());
	}
	DongleButtons::Available(model.receiver_key_binding_device_id())
}

pub(super) fn device_id_for(dev: &Device, btn: Btn) -> Result<u8> {
	if !btn.is_dongle() {
		return Ok(MOUSE_DEVICE_ID);
	}
	match dongle_buttons(dev) {
		DongleButtons::Available(id) => Ok(id),
		DongleButtons::Unknown => {
			crate::elog!("Warning: unknown model, assuming dongle buttons use device id 1");
			Ok(1)
		}
		DongleButtons::Unavailable(why) => bail!("{why}"),
	}
}

pub fn read_button(dev: &Device, device_id: u8, profile: u8, btn: Btn) -> Result<Action> {
	let resp = dev.query(&build_get_button(device_id, profile, btn.index()))?;
	let (kind, data) = parse_button(&resp, dev.h());
	Ok(Action::decode(kind, &data))
}

pub fn write_button(
	dev: &Device,
	device_id: u8,
	profile: u8,
	btn: Btn,
	action: &Action,
) -> Result<()> {
	let (kind, data) = action.encode();
	dev.query(&build_set_button(
		device_id,
		profile,
		btn.index(),
		kind,
		&data,
	))?;
	Ok(())
}

pub fn buttons_for(dev: &Device, advanced: bool) -> Vec<(Btn, u8)> {
	let mut list: Vec<(Btn, u8)> = MOUSE_BUTTONS
		.iter()
		.map(|b| (*b, MOUSE_DEVICE_ID))
		.collect();
	if advanced {
		list.push((Btn::Dpi, MOUSE_DEVICE_ID));
	}
	if let DongleButtons::Available(id) = dongle_buttons(dev) {
		list.extend(DONGLE_BUTTONS.iter().map(|b| (*b, id)));
	}
	list
}

pub fn reset_macro_bindings(dev: &Device, macro_id: u16) -> Result<Vec<String>> {
	let count = dev.profile_count()?;
	let buttons = buttons_for(dev, false);
	let mut reset = Vec::new();
	for profile in 1..=count {
		for (btn, device_id) in &buttons {
			let current = read_button(dev, *device_id, profile, *btn)?;
			if current.macro_id() == Some(macro_id) {
				write_button(dev, *device_id, profile, *btn, &btn.default_action())?;
				reset.push(format!("profile {profile} {}", btn.name()));
			}
		}
	}
	Ok(reset)
}
