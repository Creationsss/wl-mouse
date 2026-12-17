use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use anyhow::{bail, Result};
use gtk::gdk;

use super::{gated_toggle, header_button};
use crate::extras::{
	allowed_light_effects, build_set_dpi_colors, decode_light_speed, device_light_target,
	merge_colors, parse_default_dpi_colors, read_dpi_colors, read_light, set_toggle, write_light,
	LightEffect, DPI_INDICATOR,
};
use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::gui::worker::DevInfo;

#[derive(Clone, Debug, PartialEq, Default)]
struct Light {
	effect: u8,
	rgb: [u8; 3],
	speed: u8,
	brightness: u8,
	colors: Vec<[u8; 3]>,
	indicator: Option<bool>,
}

struct Raw {
	light: Light,
	stage_count: usize,
}

pub struct Lighting {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	effect: adw::ComboRow,
	color_row: adw::ActionRow,
	color: gtk::ColorDialogButton,
	speed: adw::SpinRow,
	brightness: adw::SpinRow,
	stages_group: adw::PreferencesGroup,
	stage_rows: RefCell<Vec<(adw::ActionRow, gtk::ColorDialogButton)>>,
	reset: gtk::Button,
	indicator: adw::SwitchRow,
	effects: RefCell<Vec<u8>>,
	defaults: RefCell<Vec<[u8; 3]>>,
	loaded: Snapshot<Light>,
}

fn effect_label(code: u8) -> String {
	match LightEffect::from_code(code) {
		Some(LightEffect::Off) => "Off".into(),
		Some(LightEffect::Spectrum) => "Spectrum".into(),
		Some(LightEffect::Wave) => "Wave".into(),
		Some(LightEffect::Static) => "Static".into(),
		Some(LightEffect::Breath) => "Breathing".into(),
		Some(LightEffect::Battery) => "Battery Level".into(),
		None => format!("Unknown ({code})"),
	}
}

fn to_u8(v: f32) -> u8 {
	(v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn rgb_of(b: &gtk::ColorDialogButton) -> [u8; 3] {
	let c = b.rgba();
	[to_u8(c.red()), to_u8(c.green()), to_u8(c.blue())]
}

fn set_rgb(b: &gtk::ColorDialogButton, c: [u8; 3]) {
	b.set_rgba(&gdk::RGBA::new(
		c[0] as f32 / 255.0,
		c[1] as f32 / 255.0,
		c[2] as f32 / 255.0,
		1.0,
	));
}

fn color_button(a11y_label: &str) -> gtk::ColorDialogButton {
	let dialog = gtk::ColorDialog::new();
	dialog.set_with_alpha(false);
	dialog.set_title(a11y_label);
	let b = gtk::ColorDialogButton::new(Some(dialog));
	b.set_valign(gtk::Align::Center);
	b.update_property(&[gtk::accessible::Property::Label(a11y_label)]);
	b
}

fn effect_options(allowed: &[u8], current: u8) -> Vec<u8> {
	let mut v = allowed.to_vec();
	if !v.contains(&current) {
		v.push(current);
	}
	v
}

impl Lighting {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let effect = combo_row("Effect", None, &[]);
		let color = color_button("Effect Color");
		let color_row = adw::ActionRow::new();
		color_row.set_title("Color");
		color_row.add_suffix(&color);
		color_row.set_activatable_widget(Some(&color));
		let speed = spin_row("Speed", Some("1 is slowest"), 1.0, 6.0, 1.0);
		let brightness = spin_row("Brightness", None, 0.0, 100.0, 1.0);
		set_row_unit(&brightness, "\u{202F}%");

		let light = group("Effect", None);
		light.add(&effect);
		light.add(&color_row);
		light.add(&speed);
		light.add(&brightness);

		let reset = header_button(None, "Reset to Defaults");
		let indicator = switch_row(
			"DPI Indicator",
			Some("Shows the stage color when the DPI changes"),
		);
		let stages_group = group("DPI Stage Colors", None);
		stages_group.set_header_suffix(Some(&reset));
		stages_group.add(&indicator);

		let root = page_with_groups(&[&light, &stages_group]);
		let page = Rc::new(Self {
			ctx: ctx.clone(),
			root,
			effect,
			color_row,
			color,
			speed,
			brightness,
			stages_group,
			stage_rows: RefCell::new(Vec::new()),
			reset,
			indicator,
			effects: RefCell::new(Vec::new()),
			defaults: RefCell::new(Vec::new()),
			loaded: Snapshot::new(),
		});

		notify_on_change(
			&ctx,
			[
				page.speed.upcast_ref::<gtk::glib::Object>(),
				page.brightness.upcast_ref(),
				page.color.upcast_ref(),
				page.indicator.upcast_ref(),
			],
		);
		{
			let p = Rc::downgrade(&page);
			page.effect.connect_selected_notify(move |_| {
				if let Some(p) = p.upgrade() {
					p.sync_effect_rows();
					p.ctx.dirty_changed();
				}
			});
		}
		{
			let p = Rc::downgrade(&page);
			page.reset.connect_clicked(move |_| {
				if let Some(p) = p.upgrade() {
					p.reset_colors();
				}
			});
		}
		page
	}

	fn selected_effect(&self) -> u8 {
		self.effects
			.borrow()
			.get(self.effect.selected() as usize)
			.copied()
			.unwrap_or(0)
	}

	fn sync_effect_rows(&self) {
		let e = self.selected_effect();
		let on = LightEffect::from_code(e) != Some(LightEffect::Off);
		self.color_row.set_visible(on && LightEffect::uses_color(e));
		self.speed.set_visible(on && LightEffect::uses_speed(e));
		self.brightness.set_visible(on);
	}

	fn reset_colors(&self) {
		let rows = self.stage_rows.borrow();
		let current: Vec<[u8; 3]> = rows.iter().map(|(_, b)| rgb_of(b)).collect();
		let colors = merge_colors(&self.defaults.borrow(), &current, rows.len());
		for ((_, b), c) in rows.iter().zip(colors) {
			set_rgb(b, c);
		}
	}

	fn current(&self) -> Light {
		Light {
			effect: self.selected_effect(),
			rgb: rgb_of(&self.color),
			speed: (self.speed.value() as u8).clamp(1, 6),
			brightness: self.brightness.value().round().clamp(0.0, 100.0) as u8,
			colors: self
				.stage_rows
				.borrow()
				.iter()
				.map(|(_, b)| rgb_of(b))
				.collect(),
			indicator: self
				.indicator
				.is_visible()
				.then(|| self.indicator.is_active()),
		}
	}

	fn rebuild_stage_rows(&self, n: usize) {
		let mut rows = self.stage_rows.borrow_mut();
		if rows.len() == n {
			return;
		}
		for (r, _) in rows.drain(..) {
			self.stages_group.remove(&r);
		}
		for i in 0..n {
			let b = color_button(&format!("Stage {} Color", i + 1));
			let row = adw::ActionRow::new();
			row.set_title(&format!("Stage {}", i + 1));
			row.add_suffix(&b);
			row.set_activatable_widget(Some(&b));
			let c = self.ctx.clone();
			b.connect_rgba_notify(move |_| c.dirty_changed());
			self.stages_group.add(&row);
			rows.push((row, b));
		}
	}

	fn fill(&self, info: &DevInfo, raw: &Raw) {
		let v = &raw.light;
		self.stages_group
			.set_description(Some(&self.ctx.saved_in_profile_caption()));
		let effects = effect_options(&allowed_light_effects(info.model.as_ref()), v.effect);
		set_combo_items(
			&self.effect,
			&effects.iter().map(|c| effect_label(*c)).collect::<Vec<_>>(),
		);
		let sel = effects.iter().position(|c| *c == v.effect).unwrap_or(0);
		*self.effects.borrow_mut() = effects;
		self.effect.set_selected(sel as u32);
		self.sync_effect_rows();
		set_rgb(&self.color, v.rgb);
		self.speed.set_value(v.speed as f64);
		self.brightness.set_value(v.brightness as f64);

		self.rebuild_stage_rows(v.colors.len());
		for (i, ((row, b), c)) in self.stage_rows.borrow().iter().zip(&v.colors).enumerate() {
			set_rgb(b, *c);
			row.set_visible(i < raw.stage_count);
		}
		let defaults = info
			.model
			.as_ref()
			.map(|m| parse_default_dpi_colors(&m.default_dpi_colors))
			.unwrap_or_default();
		self.reset.set_visible(!defaults.is_empty());
		*self.defaults.borrow_mut() = defaults;
		self.indicator.set_visible(v.indicator.is_some());
		self.indicator.set_active(v.indicator.unwrap_or(false));
	}
}

impl Page for Lighting {
	fn id(&self) -> &'static str {
		"lighting"
	}
	fn title(&self) -> &'static str {
		"Lighting"
	}
	fn icon(&self) -> &'static str {
		"display-brightness-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}

	fn supported(&self, info: &DevInfo) -> bool {
		info.model
			.as_ref()
			.is_none_or(|m| m.light_enabled_for(info.pid))
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let Some(info) = self.ctx.info() else {
				bail!("no device");
			};
			let p = self.ctx.profile();
			let indicator_gate = info.model.as_ref().map(|m| m.dpi_indicator());
			let raw = self
				.ctx
				.worker
				.call(move |d| {
					let (dev_id, zone) = device_light_target(d);
					let (st, brightness) = read_light(d, dev_id, zone)?;
					let n = d.max_dpi_stages() as usize;
					let colors = read_dpi_colors(d, p, n)?;
					let (_, stages) = d.dpi_stages(p)?;
					let indicator = gated_toggle(d, DPI_INDICATOR, indicator_gate, p)?;
					Ok(Raw {
						light: Light {
							effect: st.effect,
							rgb: st.rgb,
							speed: decode_light_speed(st.effect, st.speed_raw).unwrap_or(3),
							brightness,
							colors,
							indicator,
						},
						stage_count: stages.len(),
					})
				})
				.await?;
			self.fill(&info, &raw);
			self.loaded.set(self.current());
			Ok(())
		})
	}

	fn dirty(&self) -> bool {
		self.loaded.differs(&self.current())
	}

	fn apply(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let Some(old) = self.loaded.get() else {
				return Ok(());
			};
			let new = self.current();
			let p = self.ctx.profile();
			self.ctx
				.worker
				.call(move |d| {
					let (dev_id, zone) = device_light_target(d);
					let effect_changed =
						new.effect != old.effect || new.rgb != old.rgb || new.speed != old.speed;
					if effect_changed {
						write_light(
							d,
							dev_id,
							zone,
							new.brightness,
							Some((new.effect, new.speed, new.rgb)),
						)?;
					} else if new.brightness != old.brightness {
						write_light(d, dev_id, zone, new.brightness, None)?;
					}
					if new.colors != old.colors {
						d.query(&build_set_dpi_colors(p, &new.colors))?;
					}
					if let (Some(on), true) = (new.indicator, new.indicator != old.indicator) {
						set_toggle(d, DPI_INDICATOR, p, on)?;
					}
					Ok(())
				})
				.await
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn color_roundtrip() {
		for v in 0..=255u8 {
			assert_eq!(to_u8(v as f32 / 255.0), v);
		}
	}

	#[test]
	fn effect_options_keep_current() {
		assert_eq!(effect_options(&[0, 4], 4), vec![0, 4]);
		assert_eq!(effect_options(&[0, 4], 3), vec![0, 4, 3]);
		assert_eq!(effect_label(5), "Breathing");
		assert_eq!(effect_label(9), "Unknown (9)");
	}
}
