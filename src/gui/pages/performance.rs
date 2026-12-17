use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use anyhow::{bail, Result};
use gtk::glib;

use super::{gated_toggle, header_button};
use crate::consts::SLEEP_MAX_VAL;
use crate::extras::{default_stage_dpi, set_dpi_xy, DPI_XY};
use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::gui::worker::DevInfo;
use crate::protocol::{LOD_MODE_PRECISE, MAX_STAGE_SLOTS};
use crate::types::normalize_sleep_time;

const SLEEP_CHOICES: [u16; 9] = [0, 1, 2, 3, 5, 10, 15, 20, 30];

#[derive(Clone, Debug, PartialEq, Default)]
struct Perf {
	rate: u16,
	stages: Vec<(u16, u16)>,
	active: u8,
	xy: Option<bool>,
	lod: f32,
	precise: bool,
	debounce: u8,
	motion_sync: bool,
	angle_snap: bool,
	ripple: bool,
	hyper: bool,
	turbo: bool,
	angle_tune: Option<i8>,
	sleep_min: u16,
}

struct StageRow {
	row: adw::ActionRow,
	radio: gtk::CheckButton,
	x_label: gtk::Label,
	x: gtk::SpinButton,
	y_label: gtk::Label,
	y: gtk::SpinButton,
	remove: gtk::Button,
}

impl StageRow {
	fn new(i: usize, group_leader: Option<&gtk::CheckButton>) -> Self {
		let n = i + 1;
		let radio = gtk::CheckButton::new();
		radio.set_valign(gtk::Align::Center);
		radio.set_group(group_leader);
		radio.set_tooltip_text(Some("Active Stage"));
		radio.update_property(&[gtk::accessible::Property::Label(&format!(
			"Make Stage {n} Active"
		))]);
		let x_label = unit_label("X");
		let x = compact_spin(50.0, 26000.0, 50.0, 0);
		x.set_snap_to_ticks(true);
		let y_label = unit_label("Y");
		let y = compact_spin(50.0, 26000.0, 50.0, 0);
		y.set_snap_to_ticks(true);
		y.update_property(&[gtk::accessible::Property::Label(&format!(
			"Stage {n} Y DPI"
		))]);
		let remove = icon_button(
			"user-trash-symbolic",
			"Remove Stage",
			&format!("Remove Stage {n}"),
		);
		let row = adw::ActionRow::new();
		row.set_title(&format!("Stage {n}"));
		row.add_prefix(&radio);
		row.add_suffix(&x_label);
		row.add_suffix(&x);
		row.add_suffix(&y_label);
		row.add_suffix(&y);
		row.add_suffix(&remove);
		row.set_activatable_widget(Some(&radio));
		Self {
			row,
			radio,
			x_label,
			x,
			y_label,
			y,
			remove,
		}
	}

	fn set_xy(&self, n: usize, xy: bool) {
		self.x_label.set_visible(xy);
		self.y_label.set_visible(xy);
		self.y.set_visible(xy);
		let label = if xy {
			format!("Stage {n} X DPI")
		} else {
			format!("Stage {n} DPI")
		};
		self.x
			.update_property(&[gtk::accessible::Property::Label(&label)]);
	}
}

pub struct Performance {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	dpi: adw::PreferencesGroup,
	add: gtk::Button,
	stages: Vec<StageRow>,
	count: Cell<usize>,
	max_stages: Cell<usize>,
	limits: Cell<(u16, u16, u16)>,
	xy: adw::SwitchRow,
	rate: adw::ComboRow,
	lod: adw::ComboRow,
	lod_toggle_row: adw::ActionRow,
	lod_toggles: adw::ToggleGroup,
	lod_toggle_mode: Cell<bool>,
	precise: adw::SwitchRow,
	debounce: adw::SpinRow,
	motion_sync: adw::SwitchRow,
	ripple: adw::SwitchRow,
	angle_snap: adw::SwitchRow,
	angle_tune: adw::SpinRow,
	hyper: adw::SwitchRow,
	turbo: adw::SwitchRow,
	sleep: adw::ComboRow,
	rates: RefCell<Vec<u16>>,
	lods: RefCell<Vec<f32>>,
	sleeps: RefCell<Vec<u16>>,
	loaded: Snapshot<Perf>,
}

fn sleep_from_raw(raw: u16) -> u16 {
	let s = normalize_sleep_time(raw);
	if s == 0 {
		0
	} else {
		s.div_ceil(60).clamp(1, u16::MAX / 60)
	}
}

fn sleep_raw(min: u16) -> u16 {
	if min == 0 {
		SLEEP_MAX_VAL
	} else {
		min.saturating_mul(60)
	}
}

fn sleep_label(min: u16) -> String {
	match min {
		0 => "Never".to_string(),
		1 => "1 minute".to_string(),
		n => format!("{n} minutes"),
	}
}

fn with_current<T: Copy + PartialOrd>(choices: &[T], current: T) -> Vec<T> {
	let mut v = choices.to_vec();
	if !v.contains(&current) {
		v.push(current);
		v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
	}
	v
}

fn sleep_options(current: u16) -> Vec<u16> {
	with_current(&SLEEP_CHOICES, current)
}

fn turbo_blocked(new: &Perf, old: &Perf) -> bool {
	new.turbo && !new.hyper && (new.turbo != old.turbo || new.hyper != old.hyper)
}

fn affects_other_pages(new: &Perf, old: &Perf) -> bool {
	new.rate != old.rate || new.stages != old.stages || new.active != old.active || new.xy != old.xy
}

fn lod_uses_toggles(multi_gear: bool, options: usize) -> bool {
	!multi_gear && (2..=3).contains(&options)
}

fn removed_active(active: usize, removed: usize, count: usize) -> usize {
	if active > removed {
		active - 1
	} else {
		active.min(count.saturating_sub(2))
	}
}

fn suffix_row(title: &str, subtitle: &str) -> adw::ActionRow {
	let row = adw::ActionRow::new();
	row.set_title(title);
	row.set_subtitle(subtitle);
	row
}

impl Performance {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let add = header_button(Some("list-add-symbolic"), "Add Stage");
		let dpi = group("DPI", None);
		dpi.set_header_suffix(Some(&add));
		let mut stages: Vec<StageRow> = Vec::new();
		for i in 0..MAX_STAGE_SLOTS {
			let s = StageRow::new(i, stages.first().map(|s| &s.radio));
			dpi.add(&s.row);
			stages.push(s);
		}
		let xy = switch_row(
			"Separate X/Y DPI",
			Some("Set horizontal and vertical DPI independently"),
		);
		dpi.add(&xy);

		let rate = combo_row(
			"Polling Rate",
			Some("How often the mouse reports to the computer"),
			&[],
		);
		let lod = combo_row(
			"Lift-Off Distance",
			Some("Height at which the sensor stops tracking"),
			&[],
		);
		let lod_toggles = toggle_group(&[]);
		let lod_toggle_row = suffix_row(
			"Lift-Off Distance",
			"Height at which the sensor stops tracking",
		);
		lod_toggle_row.add_suffix(&lod_toggles);
		let precise = switch_row("Precise LOD", Some("Finer lift-off detection gear"));
		let debounce = spin_row(
			"Debounce Time",
			Some("Higher values prevent accidental double clicks"),
			0.0,
			15.0,
			1.0,
		);
		set_row_unit(&debounce, "\u{202F}ms");
		let motion_sync = switch_row("Motion Sync", Some("Aligns sensor data with USB polling"));
		let ripple = switch_row("Ripple Control", Some("Reduces jitter at high DPI"));
		let angle_snap = switch_row(
			"Angle Snapping",
			Some("Straightens horizontal and vertical movement"),
		);
		let angle_tune = spin_row(
			"Angle Tune",
			Some("Rotates the sensor to match your grip"),
			-30.0,
			30.0,
			1.0,
		);
		set_row_unit(&angle_tune, "°");
		let sensor = group("Sensor", None);
		for r in [
			rate.upcast_ref::<gtk::Widget>(),
			lod_toggle_row.upcast_ref(),
			lod.upcast_ref(),
			precise.upcast_ref(),
			debounce.upcast_ref(),
			motion_sync.upcast_ref(),
			ripple.upcast_ref(),
			angle_snap.upcast_ref(),
			angle_tune.upcast_ref(),
		] {
			sensor.add(r);
		}

		let hyper = switch_row(
			"High-Speed Mode",
			Some("Lower input lag, slightly shorter battery life"),
		);
		let turbo = switch_row(
			"Turbo Mode",
			Some("Fixed 20K FPS sensor; needs high-speed mode"),
		);
		let sleep = combo_row("Sleep Time", Some("Idle time before the mouse sleeps"), &[]);
		let power = group("Power", None);
		power.add(&hyper);
		power.add(&turbo);
		power.add(&sleep);

		let root = page_with_groups(&[&dpi, &sensor, &power]);
		let page = Rc::new(Self {
			ctx: ctx.clone(),
			root,
			dpi,
			add,
			stages,
			count: Cell::new(1),
			max_stages: Cell::new(MAX_STAGE_SLOTS),
			limits: Cell::new((50, 26000, 50)),
			xy,
			rate,
			lod,
			lod_toggle_row,
			lod_toggles,
			lod_toggle_mode: Cell::new(false),
			precise,
			debounce,
			motion_sync,
			ripple,
			angle_snap,
			angle_tune,
			hyper,
			turbo,
			sleep,
			rates: RefCell::new(Vec::new()),
			lods: RefCell::new(Vec::new()),
			sleeps: RefCell::new(Vec::new()),
			loaded: Snapshot::new(),
		});

		notify_on_change(
			&ctx,
			[
				page.rate.upcast_ref::<glib::Object>(),
				page.lod.upcast_ref(),
				page.lod_toggles.upcast_ref(),
				page.precise.upcast_ref(),
				page.debounce.upcast_ref(),
				page.motion_sync.upcast_ref(),
				page.ripple.upcast_ref(),
				page.angle_snap.upcast_ref(),
				page.angle_tune.upcast_ref(),
				page.hyper.upcast_ref(),
				page.turbo.upcast_ref(),
				page.sleep.upcast_ref(),
				page.xy.upcast_ref(),
			],
		);
		for s in &page.stages {
			notify_on_change(
				&ctx,
				[
					s.radio.upcast_ref::<glib::Object>(),
					s.x.upcast_ref(),
					s.y.upcast_ref(),
				],
			);
		}

		for (i, s) in page.stages.iter().enumerate() {
			let p = Rc::downgrade(&page);
			s.remove.connect_clicked(move |_| {
				if let Some(p) = p.upgrade() {
					p.remove_stage(i);
				}
			});
		}
		{
			let p = Rc::downgrade(&page);
			page.add.connect_clicked(move |_| {
				if let Some(p) = p.upgrade() {
					p.add_stage();
				}
			});
		}
		{
			let p = Rc::downgrade(&page);
			page.xy.connect_active_notify(move |xy| {
				if let Some(p) = p.upgrade() {
					if xy.is_active() {
						for s in &p.stages {
							s.y.set_value(s.x.value());
						}
					}
					p.sync_stage_rows();
				}
			});
		}
		{
			let p = Rc::downgrade(&page);
			page.hyper.connect_active_notify(move |h| {
				if let Some(p) = p.upgrade() {
					if !h.is_active() {
						p.turbo.set_active(false);
					}
					p.sync_turbo();
				}
			});
		}
		{
			let p = Rc::downgrade(&page);
			page.turbo.connect_active_notify(move |_| {
				if let Some(p) = p.upgrade() {
					p.sync_turbo();
				}
			});
		}
		page
	}

	fn sync_turbo(&self) {
		self.turbo
			.set_sensitive(self.hyper.is_active() || self.turbo.is_active());
	}

	fn xy_on(&self) -> bool {
		self.xy.is_visible() && self.xy.is_active()
	}

	fn active_index(&self) -> usize {
		self.stages
			.iter()
			.take(self.count.get())
			.position(|s| s.radio.is_active())
			.unwrap_or(0)
	}

	fn set_active_index(&self, i: usize) {
		if let Some(s) = self.stages.get(i) {
			s.radio.set_active(true);
		}
	}

	fn sync_stage_rows(&self) {
		let n = self.count.get();
		let xy = self.xy_on();
		for (i, s) in self.stages.iter().enumerate() {
			s.row.set_visible(i < n);
			s.remove.set_sensitive(n > 1);
			s.set_xy(i + 1, xy);
		}
		self.add.set_sensitive(n < self.max_stages.get());
	}

	fn add_stage(&self) {
		let n = self.count.get();
		if n >= self.max_stages.get().min(MAX_STAGE_SLOTS) {
			return;
		}
		let v = default_stage_dpi(n, self.limits.get()) as f64;
		self.stages[n].x.set_value(v);
		self.stages[n].y.set_value(v);
		self.count.set(n + 1);
		self.sync_stage_rows();
		self.ctx.dirty_changed();
	}

	fn remove_stage(&self, i: usize) {
		let n = self.count.get();
		if n <= 1 || i >= n {
			return;
		}
		let active = removed_active(self.active_index(), i, n);
		for j in i..n - 1 {
			self.stages[j].x.set_value(self.stages[j + 1].x.value());
			self.stages[j].y.set_value(self.stages[j + 1].y.value());
		}
		self.count.set(n - 1);
		self.set_active_index(active);
		self.sync_stage_rows();
		self.ctx.dirty_changed();
	}

	fn selected_lod(&self) -> f32 {
		let idx = if self.lod_toggle_mode.get() {
			self.lod_toggles.active()
		} else {
			self.lod.selected()
		};
		self.lods.borrow().get(idx as usize).copied().unwrap_or(1.0)
	}

	fn current(&self) -> Perf {
		let xy = self.xy_on();
		let stages = self
			.stages
			.iter()
			.take(self.count.get())
			.map(|s| {
				let x = s.x.value() as u16;
				let y = if xy { s.y.value() as u16 } else { x };
				(x, y)
			})
			.collect();
		Perf {
			rate: self
				.rates
				.borrow()
				.get(self.rate.selected() as usize)
				.copied()
				.unwrap_or(0),
			stages,
			active: self.active_index() as u8 + 1,
			xy: self.xy.is_visible().then(|| self.xy.is_active()),
			lod: self.selected_lod(),
			precise: self.precise.is_visible() && self.precise.is_active(),
			debounce: self.debounce.value() as u8,
			motion_sync: self.motion_sync.is_active(),
			angle_snap: self.angle_snap.is_active(),
			ripple: self.ripple.is_active(),
			hyper: self.hyper.is_active(),
			turbo: self.turbo.is_active(),
			angle_tune: self
				.angle_tune
				.is_visible()
				.then(|| self.angle_tune.value() as i8),
			sleep_min: self
				.sleeps
				.borrow()
				.get(self.sleep.selected() as usize)
				.copied()
				.unwrap_or(0),
		}
	}

	fn fill_lod(&self, info: &DevInfo, v: &Perf) {
		let lods = if info.lod_options.iter().any(|l| (l - v.lod).abs() < 0.01) {
			info.lod_options.clone()
		} else {
			with_current(&info.lod_options, v.lod)
		};
		let sel = lods
			.iter()
			.position(|l| (l - v.lod).abs() < 0.01)
			.unwrap_or(0) as u32;
		let labels: Vec<String> = lods.iter().map(|l| fmt_unit(l, "mm")).collect();
		let toggles = lod_uses_toggles(info.lod_multi_gear, lods.len());
		self.lod_toggle_mode.set(toggles);
		self.lod_toggle_row.set_visible(toggles);
		self.lod.set_visible(!toggles);
		self.precise.set_visible(!toggles && info.lod_multi_gear);
		self.lod_toggles.remove_all();
		if toggles {
			for l in &labels {
				let t = adw::Toggle::new();
				t.set_label(Some(l));
				t.set_name(Some(l));
				self.lod_toggles.add(t);
			}
			self.lod_toggles.set_active(sel);
		} else {
			set_combo_items(&self.lod, &labels);
			self.lod.set_selected(sel);
		}
		*self.lods.borrow_mut() = lods;
		self.precise.set_active(v.precise);
	}

	fn fill(&self, info: &DevInfo, v: &Perf) {
		self.dpi
			.set_description(Some(&self.ctx.saved_in_profile_caption()));
		let (min, max, step) = info.dpi_limits;
		let step = step.max(1);
		self.limits.set(info.dpi_limits);
		for s in &self.stages {
			for spin in [&s.x, &s.y] {
				spin.adjustment().configure(
					spin.value(),
					min as f64,
					max as f64,
					step as f64,
					step as f64 * 10.0,
					0.0,
				);
			}
		}
		self.max_stages
			.set((info.max_stages.max(1) as usize).min(MAX_STAGE_SLOTS));
		let n = v.stages.len().clamp(1, MAX_STAGE_SLOTS);
		self.count.set(n);
		self.xy.set_visible(v.xy.is_some());
		self.xy.set_active(v.xy.unwrap_or(false));
		if v.stages.is_empty() {
			let d = default_stage_dpi(0, info.dpi_limits) as f64;
			self.stages[0].x.set_value(d);
			self.stages[0].y.set_value(d);
		}
		for (s, (x, y)) in self.stages.iter().zip(&v.stages) {
			s.x.set_value(*x as f64);
			s.y.set_value(*y as f64);
		}
		self.set_active_index((v.active.max(1) as usize - 1).min(n - 1));
		self.sync_stage_rows();

		let rates = with_current(&info.polling_rates, v.rate);
		set_combo_items(
			&self.rate,
			&rates.iter().map(|r| fmt_unit(r, "Hz")).collect::<Vec<_>>(),
		);
		self.rate
			.set_selected(rates.iter().position(|r| *r == v.rate).unwrap_or(0) as u32);
		*self.rates.borrow_mut() = rates;

		self.fill_lod(info, v);

		self.debounce.set_value(v.debounce as f64);
		self.motion_sync.set_active(v.motion_sync);
		self.angle_snap.set_active(v.angle_snap);
		self.ripple.set_active(v.ripple);
		self.hyper.set_active(v.hyper);
		self.turbo.set_active(v.turbo);
		self.sync_turbo();
		self.angle_tune.set_visible(v.angle_tune.is_some());
		self.angle_tune.set_value(v.angle_tune.unwrap_or(0) as f64);

		let sleeps = sleep_options(v.sleep_min);
		set_combo_items(
			&self.sleep,
			&sleeps.iter().map(|m| sleep_label(*m)).collect::<Vec<_>>(),
		);
		self.sleep
			.set_selected(sleeps.iter().position(|m| *m == v.sleep_min).unwrap_or(0) as u32);
		*self.sleeps.borrow_mut() = sleeps;
	}
}

impl Page for Performance {
	fn id(&self) -> &'static str {
		"performance"
	}
	fn title(&self) -> &'static str {
		"Performance"
	}
	fn icon(&self) -> &'static str {
		"preferences-system-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let Some(info) = self.ctx.info() else {
				bail!("no device");
			};
			let p = self.ctx.profile();
			let tune = info.model.as_ref().is_some_and(|m| m.angle_tune());
			let xy_gate = info.model.as_ref().map(|m| m.dpi_xy());
			let v = self
				.ctx
				.worker
				.call(move |d| {
					let (active, stages) = d.dpi_stages(p)?;
					let (lod, mode) = d.lod(p)?;
					Ok(Perf {
						rate: d.polling_rate(p)?,
						stages,
						active,
						xy: gated_toggle(d, DPI_XY, xy_gate, p)?,
						lod,
						precise: mode == LOD_MODE_PRECISE,
						debounce: d.debounce(p)?,
						motion_sync: d.motion_sync(p)?,
						angle_snap: d.angle_snap(p)?,
						ripple: d.ripple_control(p)?,
						hyper: d.hyper_mode(p).unwrap_or(false),
						turbo: d.turbo_mode(p).unwrap_or(false),
						angle_tune: if tune { d.angle_tune(p).ok() } else { None },
						sleep_min: sleep_from_raw(d.sleep_time(p)?),
					})
				})
				.await?;
			self.fill(&info, &v);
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
			if turbo_blocked(&new, &old) {
				bail!("turbo mode needs high-speed mode");
			}
			let p = self.ctx.profile();
			let refresh = affects_other_pages(&new, &old);
			let res = self
				.ctx
				.worker
				.call(move |d| {
					if new.rate != old.rate {
						d.check_polling_rate(new.rate)?;
						d.set_polling_rate(p, new.rate)?;
					}
					let xy_changed = new.xy.is_some() && new.xy != old.xy;
					let stages_changed = new.stages != old.stages || xy_changed;
					if stages_changed {
						for (x, y) in &new.stages {
							d.check_dpi(*x)?;
							d.check_dpi(*y)?;
						}
					}
					if let (Some(on), true) = (new.xy, xy_changed) {
						set_dpi_xy(d, p, on)?;
					}
					let active = new.active.clamp(1, new.stages.len().max(1) as u8);
					let mut active_written = false;
					if stages_changed {
						if old.active as usize > new.stages.len() {
							d.set_active_dpi(p, active)?;
							active_written = true;
						}
						d.set_dpi_stages(p, &new.stages)?;
					}
					if !active_written
						&& (new.active != old.active || new.stages.len() != old.stages.len())
					{
						d.set_active_dpi(p, active)?;
					}
					if new.lod != old.lod || new.precise != old.precise {
						let mode = d.check_lod(new.lod, new.precise)?;
						d.set_lod(p, new.lod, mode)?;
					}
					if new.debounce != old.debounce {
						d.set_debounce(p, new.debounce)?;
					}
					if new.motion_sync != old.motion_sync {
						d.set_motion_sync(p, new.motion_sync)?;
					}
					if new.angle_snap != old.angle_snap {
						d.set_angle_snap(p, new.angle_snap)?;
					}
					if new.ripple != old.ripple {
						d.set_ripple_control(p, new.ripple)?;
					}
					if !new.turbo && old.turbo {
						d.set_turbo_mode(p, false)?;
					}
					if new.hyper != old.hyper {
						d.set_hyper_mode(p, new.hyper)?;
					}
					if new.turbo && !old.turbo {
						d.set_turbo_mode(p, true)?;
					}
					if let (Some(t), true) = (new.angle_tune, new.angle_tune != old.angle_tune) {
						d.set_angle_tune(p, t)?;
					}
					if new.sleep_min != old.sleep_min {
						d.set_sleep_time(p, sleep_raw(new.sleep_min))?;
					}
					Ok(())
				})
				.await;
			if refresh {
				self.ctx.invalidate_others();
			}
			res
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn sleep_choices_include_device_value() {
		assert_eq!(sleep_options(5), SLEEP_CHOICES.to_vec());
		assert_eq!(sleep_options(4), vec![0, 1, 2, 3, 4, 5, 10, 15, 20, 30]);
		assert_eq!(sleep_label(0), "Never");
		assert_eq!(sleep_label(1), "1 minute");
		assert_eq!(sleep_label(10), "10 minutes");
	}

	#[test]
	fn device_values_outside_the_list_are_kept() {
		assert_eq!(with_current(&[125u16, 1000], 500), vec![125, 500, 1000]);
		assert_eq!(with_current(&[125u16, 1000], 1000), vec![125, 1000]);
		assert_eq!(with_current(&[0.7f32, 1.0], 2.0), vec![0.7, 1.0, 2.0]);
		assert_eq!(sleep_from_raw(45 * 60), 45);
		assert_eq!(sleep_from_raw(90), 2);
		assert_eq!(sleep_from_raw(0), 0);
		assert_eq!(sleep_from_raw(0xFFFF), 0);
		assert_eq!(sleep_raw(0), SLEEP_MAX_VAL);
		assert_eq!(sleep_raw(5), 300);
		assert_eq!(sleep_options(45).last(), Some(&45));
	}

	#[test]
	fn turbo_rules() {
		let base = Perf::default();
		let on = Perf {
			turbo: true,
			..Perf::default()
		};
		assert!(turbo_blocked(&on, &base));
		assert!(!turbo_blocked(&on, &on));
		let both = Perf {
			hyper: true,
			turbo: true,
			..Perf::default()
		};
		assert!(!turbo_blocked(&both, &base));
	}

	#[test]
	fn stage_changes_refresh_other_pages() {
		let old = Perf {
			stages: vec![(800, 800), (1600, 1600)],
			active: 2,
			..Perf::default()
		};
		let mut new = old.clone();
		assert!(!affects_other_pages(&new, &old));
		new.debounce = 4;
		assert!(!affects_other_pages(&new, &old));
		new.stages.pop();
		new.active = 1;
		assert!(affects_other_pages(&new, &old));
	}

	#[test]
	fn lod_toggle_layout() {
		assert!(lod_uses_toggles(false, 2));
		assert!(lod_uses_toggles(false, 3));
		assert!(!lod_uses_toggles(false, 4));
		assert!(!lod_uses_toggles(false, 1));
		assert!(!lod_uses_toggles(true, 2));
	}

	#[test]
	fn active_stage_after_remove() {
		assert_eq!(removed_active(3, 1, 5), 2);
		assert_eq!(removed_active(0, 2, 5), 0);
		assert_eq!(removed_active(4, 4, 5), 3);
		assert_eq!(removed_active(2, 2, 5), 2);
	}
}
