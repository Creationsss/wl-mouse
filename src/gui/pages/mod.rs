#![allow(clippy::new_ret_no_self)]

mod button_editor;
mod buttons;
mod firmware;
mod key_capture;
mod lighting;
mod macros;
mod overview;
mod performance;
mod profiles;
mod screen;
mod sensor;

use std::rc::Rc;

use adw::prelude::*;
use anyhow::Result;

use super::page::{Ctx, Page};
use crate::device::Device;
use crate::extras::get_toggle;

fn gated_toggle(
	d: &Device,
	which: (u8, u8),
	gate: Option<bool>,
	profile: u8,
) -> Result<Option<bool>> {
	match gate {
		Some(true) => get_toggle(d, which, profile).map(Some),
		Some(false) => Ok(None),
		None => Ok(get_toggle(d, which, profile).ok()),
	}
}

fn header_button(icon: Option<&str>, label: &str) -> gtk::Button {
	let b = gtk::Button::new();
	match icon {
		Some(i) => {
			let content = adw::ButtonContent::new();
			content.set_icon_name(i);
			content.set_label(label);
			b.set_child(Some(&content));
		}
		None => b.set_label(label),
	}
	b.add_css_class("flat");
	b.set_valign(gtk::Align::Center);
	b
}

pub fn all(ctx: &Rc<Ctx>) -> Vec<Rc<dyn Page>> {
	vec![
		overview::Overview::new(ctx.clone()),
		performance::Performance::new(ctx.clone()),
		buttons::Buttons::new(ctx.clone()),
		macros::Macros::new(ctx.clone()),
		lighting::Lighting::new(ctx.clone()),
		profiles::ProfilesPage::new(ctx.clone()),
		sensor::Sensor::new(ctx.clone()),
		screen::Screen::new(ctx.clone()),
		firmware::Firmware::new(ctx.clone()),
	]
}
