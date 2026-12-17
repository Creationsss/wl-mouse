use std::rc::Rc;

use adw::prelude::*;
use anyhow::Result;

use crate::battery::{status, Status};
use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::gui::worker::DevInfo;

#[derive(Default)]
struct Live {
	dpi: Option<(u8, Vec<(u16, u16)>)>,
	polling: Option<u16>,
}

struct Card {
	root: gtk::Box,
	value: gtk::Label,
	caption: gtk::Label,
}

impl Card {
	fn new(title: &str) -> Self {
		let (root, value, caption) = stat_card(title, "Unknown", "");
		Self {
			root,
			value,
			caption,
		}
	}

	fn set(&self, value: Option<(String, String)>) {
		self.root.set_visible(value.is_some());
		if let Some((v, c)) = value {
			self.value.set_text(&v);
			self.caption.set_text(&c);
		}
	}
}

pub struct Overview {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	model: gtk::Label,
	conn: gtk::Label,
	battery: Card,
	dpi: Card,
	polling: Card,
	profile: Card,
	serial: adw::ActionRow,
	device: adw::ActionRow,
	firmware: adw::ActionRow,
	dongle_fw: adw::ActionRow,
}

fn hero() -> (gtk::Box, gtk::Label, gtk::Label) {
	let icon = gtk::Image::from_icon_name("input-mouse-symbolic");
	icon.set_pixel_size(64);
	icon.add_css_class("dimmed");
	let model = gtk::Label::new(None);
	model.add_css_class("title-1");
	model.set_wrap(true);
	model.set_justify(gtk::Justification::Center);
	let conn = gtk::Label::new(None);
	conn.add_css_class("dimmed");
	let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
	b.set_halign(gtk::Align::Center);
	b.append(&icon);
	b.append(&model);
	b.append(&conn);
	(b, model, conn)
}

fn dpi_text(stage: (u16, u16)) -> String {
	if stage.0 == stage.1 {
		stage.0.to_string()
	} else {
		format!("{} × {}", stage.0, stage.1)
	}
}

impl Overview {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let (hero_box, model, conn) = hero();
		let hero_group = adw::PreferencesGroup::new();
		hero_group.add(&hero_box);

		let battery = Card::new("Battery");
		let dpi = Card::new("DPI");
		let polling = Card::new("Polling Rate");
		let profile = Card::new("Profile");
		let wrap = adw::WrapBox::new();
		wrap.set_child_spacing(12);
		wrap.set_line_spacing(12);
		wrap.set_justify(adw::JustifyMode::Fill);
		wrap.set_wrap_policy(adw::WrapPolicy::Minimum);
		wrap.set_justify_last_line(true);
		for c in [&battery, &dpi, &polling, &profile] {
			wrap.append(&c.root);
		}
		let stats_group = adw::PreferencesGroup::new();
		stats_group.add(&wrap);

		let serial = info_row("Serial Number");
		let device = info_row("Device");
		let firmware = info_row("Mouse Firmware");
		let dongle_fw = info_row("Dongle Firmware");
		let dev_group = group("Device", None);
		for r in [&serial, &device, &firmware, &dongle_fw] {
			dev_group.add(r);
		}

		let check = gtk::Button::with_label("Check…");
		check.set_valign(gtk::Align::Center);
		let updates = adw::ActionRow::new();
		updates.set_title("Firmware Updates");
		updates.add_suffix(&check);
		updates.set_activatable_widget(Some(&check));
		{
			let c = ctx.clone();
			check.connect_clicked(move |_| c.navigate("firmware"));
		}
		let fw_group = adw::PreferencesGroup::new();
		fw_group.add(&updates);

		let root = page_with_groups(&[&hero_group, &stats_group, &dev_group, &fw_group]);
		Rc::new(Self {
			ctx,
			root,
			model,
			conn,
			battery,
			dpi,
			polling,
			profile,
			serial,
			device,
			firmware,
			dongle_fw,
		})
	}

	fn fill(&self, info: &DevInfo, live: &Live) {
		self.model.set_text(&info.model_name());
		self.conn.set_text(info.conn_title());
		self.battery
			.set(info.shown_battery().map(|(pct, charging)| {
				(
					fmt_unit(pct, "%"),
					match status(pct, charging, info.conn) {
						Status::Charging => "Charging",
						Status::Full => "Full",
						Status::Discharging => "Not charging",
					}
					.to_string(),
				)
			}));
		self.dpi.set(live.dpi.as_ref().and_then(|(active, stages)| {
			let stage = *stages.get((*active as usize).checked_sub(1)?)?;
			Some((
				dpi_text(stage),
				format!("Stage {active} of {}", stages.len()),
			))
		}));
		self.polling.set(
			live.polling
				.map(|r| (fmt_unit(r, "Hz"), polling_interval(r))),
		);
		let p = self.ctx.profile();
		self.profile.set(
			info.mouse_online
				.then(|| (p.to_string(), profile_caption(info, p))),
		);
		let serial = info.serial.clone().filter(|s| !s.trim().is_empty());
		self.serial.set_visible(serial.is_some());
		self.serial.set_subtitle(&or_unknown(serial));
		self.device.set_subtitle(&format!(
			"{} · {:04X}:{:04X}",
			info.path, info.vid, info.pid
		));
		self.firmware
			.set_subtitle(&or_unknown(info.firmware.clone()));
		self.dongle_fw.set_visible(!info.is_wired());
		self.dongle_fw
			.set_subtitle(&or_unknown(info.dongle_firmware.clone()));
	}
}

impl Page for Overview {
	fn id(&self) -> &'static str {
		"overview"
	}
	fn title(&self) -> &'static str {
		"Overview"
	}
	fn icon(&self) -> &'static str {
		"input-mouse-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}
	fn needs_mouse(&self) -> bool {
		false
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let profile = self.ctx.profile();
			let (mut info, live) = self
				.ctx
				.worker
				.call(move |d| {
					let info = DevInfo::read(d);
					let live = if info.mouse_online {
						Live {
							dpi: d.dpi_stages(profile).ok(),
							polling: d.polling_rate(profile).ok(),
						}
					} else {
						Live::default()
					};
					Ok((info, live))
				})
				.await?;
			info.keep_battery(self.ctx.info.borrow().as_ref());
			self.fill(&info, &live);
			self.ctx.info.replace(Some(info));
			Ok(())
		})
	}
}

fn profile_caption(info: &DevInfo, p: u8) -> String {
	info.profile_name(p)
		.unwrap_or_else(|| format!("Profile {p} of {}", info.profile_count.max(p)))
}

fn polling_interval(hz: u16) -> String {
	if hz == 0 {
		return String::new();
	}
	let ms = format!("{:.3}", 1000.0 / hz as f64);
	let ms = ms.trim_end_matches('0').trim_end_matches('.');
	format!("Every {}", fmt_unit(ms, "ms"))
}

#[cfg(test)]
mod tests {
	use super::{polling_interval, profile_caption};
	use crate::gui::worker::tests::info;

	#[test]
	fn profile_caption_prefers_name() {
		let i = info(&["FPS", " ", ""]);
		assert_eq!(profile_caption(&i, 1), "FPS");
		assert_eq!(profile_caption(&i, 2), "Profile 2 of 3");
		assert_eq!(profile_caption(&i, 3), "Profile 3 of 3");
	}

	#[test]
	fn polling_interval_text() {
		assert_eq!(polling_interval(1000), "Every 1\u{202F}ms");
		assert_eq!(polling_interval(8000), "Every 0.125\u{202F}ms");
		assert_eq!(polling_interval(4000), "Every 0.25\u{202F}ms");
		assert_eq!(polling_interval(125), "Every 8\u{202F}ms");
		assert_eq!(polling_interval(0), "");
	}
}
