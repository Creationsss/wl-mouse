use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use anyhow::{bail, Result};
use gtk::{cairo, glib, graphene, pango};

use super::header_button;
use crate::device::Device;
use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::gui::worker::DevInfo;
use crate::sensor::{
	check_bhop_window, check_cog, check_points, read_bhop, read_cog, read_dynamic, read_preview,
	write_bhop, write_cog, write_dynamic, write_preview, ADAPTIVE_MAX_POINTS, ADAPTIVE_RATIO_MAX,
	ADAPTIVE_RATIO_MIN, ADAPTIVE_RESET, ADAPTIVE_SPEED_MAX, BHOP_WINDOW_DEFAULT, BHOP_WINDOW_MAX,
	BHOP_WINDOW_STEP, COG_RANGE,
};

const PREVIEW_HINT: &str = "Shows your current movement speed on the curve";

const BHOP_DIRS: [&str; 4] = ["Off", "Both", "Up", "Down"];

#[derive(Clone, Debug, PartialEq, Default)]
struct State {
	bhop: Option<(u8, u16)>,
	cog: Option<(i8, i8)>,
	dynamic: Option<(bool, Vec<(u16, u16)>)>,
}

struct Loaded {
	state: State,
	preview: Option<bool>,
}

struct PointRow {
	row: adw::ActionRow,
	speed: gtk::SpinButton,
	ratio: gtk::SpinButton,
	remove: gtk::Button,
}

impl PointRow {
	fn new(i: usize) -> Self {
		let n = i + 1;
		let speed = compact_spin(0.0, ADAPTIVE_SPEED_MAX as f64, 1.0, 0);
		speed.set_tooltip_text(Some("Speed"));
		speed.update_property(&[gtk::accessible::Property::Label(&format!(
			"Point {n} Speed"
		))]);
		let ratio = compact_spin(
			ADAPTIVE_RATIO_MIN as f64 / 100.0,
			ADAPTIVE_RATIO_MAX as f64 / 100.0,
			0.05,
			2,
		);
		set_spin_unit(&ratio, "×");
		ratio.set_tooltip_text(Some("DPI Multiplier"));
		ratio.update_property(&[gtk::accessible::Property::Label(&format!(
			"Point {n} DPI Multiplier"
		))]);
		let remove = icon_button(
			"user-trash-symbolic",
			"Remove Point",
			&format!("Remove Point {n}"),
		);
		let row = adw::ActionRow::new();
		row.set_title(&format!("Point {n}"));
		row.add_suffix(&speed);
		row.add_suffix(&ratio);
		row.add_suffix(&remove);
		Self {
			row,
			speed,
			ratio,
			remove,
		}
	}
}

pub struct Sensor {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	bhop_group: adw::PreferencesGroup,
	bhop_dir: adw::ComboRow,
	bhop_window: adw::SpinRow,
	cog_group: adw::PreferencesGroup,
	cog_x: adw::SpinRow,
	cog_y: adw::SpinRow,
	cog_reset: gtk::Button,
	dyn_group: adw::PreferencesGroup,
	dyn_enabled: adw::SwitchRow,
	preview: adw::SwitchRow,
	points: Vec<PointRow>,
	add: gtk::Button,
	reset: gtk::Button,
	status: adw::ActionRow,
	curve_row: gtk::ListBoxRow,
	curve: gtk::DrawingArea,
	count: Cell<usize>,
	loaded: Snapshot<State>,
	filling: Cell<bool>,
	live: Cell<Option<(u16, f64)>>,
}

fn ratio_raw(v: f64) -> u16 {
	(v * 100.0).round().max(0.0) as u16
}

fn next_point(points: &[(u16, u16)]) -> (u16, u16) {
	match points.last() {
		Some(&(s, r)) => ((s + 20).min(ADAPTIVE_SPEED_MAX), r),
		None => ADAPTIVE_RESET[0],
	}
}

fn round_window(w: u16) -> u16 {
	if w > BHOP_WINDOW_MAX {
		BHOP_WINDOW_DEFAULT
	} else {
		w / BHOP_WINDOW_STEP * BHOP_WINDOW_STEP
	}
}

fn y_top(points: &[(u16, u16)]) -> f64 {
	let max = points
		.iter()
		.map(|&(_, r)| r as f64 / 100.0)
		.fold(0.0, f64::max);
	(max + 0.5).ceil().max(2.0)
}

fn curve_description(points: &[(u16, u16)]) -> String {
	let parts: Vec<String> = points
		.iter()
		.map(|&(s, r)| format!("speed {s} at {:.2}×", r as f64 / 100.0))
		.collect();
	format!("DPI multiplier by speed: {}", parts.join(", "))
}

fn small_layout(area: &gtk::DrawingArea, text: &str) -> (pango::Layout, f64, f64) {
	let layout = area.create_pango_layout(Some(text));
	let attrs = pango::AttrList::new();
	attrs.insert(pango::AttrFloat::new_scale(pango::SCALE_SMALL));
	attrs.insert(pango::AttrFontFeatures::new("tnum=1"));
	layout.set_attributes(Some(&attrs));
	let (w, h) = layout.pixel_size();
	(layout, w as f64, h as f64)
}

fn draw_curve(
	area: &gtk::DrawingArea,
	cr: &cairo::Context,
	w: i32,
	h: i32,
	points: &[(u16, u16)],
	live: Option<(u16, f64)>,
) {
	let fg = area.color();
	let accent = adw::StyleManager::default().accent_color_rgba();
	let (w, h) = (w as f64, h as f64);
	let ymax = y_top(points);
	let xmax = ADAPTIVE_SPEED_MAX as f64;
	let ystep = if ymax > 4.0 { 1.0 } else { 0.5 };
	let yticks: Vec<f64> = (0..)
		.map(|i| i as f64 * ystep)
		.take_while(|r| *r <= ymax + 1e-9)
		.collect();
	let ylabels: Vec<(pango::Layout, f64, f64)> = yticks
		.iter()
		.map(|r| small_layout(area, &format!("{r:.1}×")))
		.collect();
	let xlabels: Vec<(u16, (pango::Layout, f64, f64))> = (0..=ADAPTIVE_SPEED_MAX)
		.step_by(50)
		.map(|s| (s, small_layout(area, &s.to_string())))
		.collect();
	let axis = small_layout(area, "Speed");
	let label_w = ylabels.iter().map(|l| l.1).fold(0.0, f64::max);
	let label_h = axis.2;
	let left = label_w + 10.0;
	let (right, top) = (12.0, label_h / 2.0 + 4.0);
	let bottom = label_h * 2.0 + 8.0;
	let pw = (w - left - right).max(1.0);
	let ph = (h - top - bottom).max(1.0);
	let px = |s: f64| left + s / xmax * pw;
	let py = |r: f64| top + ph - r / ymax * ph;
	let set = |c: &gtk::gdk::RGBA, a: f32| {
		cr.set_source_rgba(
			c.red() as f64,
			c.green() as f64,
			c.blue() as f64,
			(c.alpha() * a) as f64,
		)
	};

	cr.set_line_width(1.0);
	set(&fg, 0.12);
	for r in &yticks {
		cr.move_to(left, py(*r).round() + 0.5);
		cr.line_to(left + pw, py(*r).round() + 0.5);
	}
	for (s, _) in &xlabels {
		cr.move_to(px(*s as f64).round() + 0.5, top);
		cr.line_to(px(*s as f64).round() + 0.5, top + ph);
	}
	let _ = cr.stroke();

	let text = gtk::Snapshot::new();
	let text_color = gtk::gdk::RGBA::new(fg.red(), fg.green(), fg.blue(), fg.alpha() * 0.6);
	let put = |layout: &pango::Layout, x: f64, y: f64| {
		text.save();
		text.translate(&graphene::Point::new(x as f32, y as f32));
		text.append_layout(layout, &text_color);
		text.restore();
	};
	for (r, (layout, lw, lh)) in yticks.iter().zip(&ylabels) {
		put(layout, left - 6.0 - lw, py(*r) - lh / 2.0);
	}
	for (s, (layout, lw, _)) in &xlabels {
		put(layout, px(*s as f64) - lw / 2.0, top + ph + 4.0);
	}
	put(&axis.0, left + pw - axis.1, top + ph + 4.0 + label_h);
	if let Some(node) = text.to_node() {
		node.draw(cr);
	}

	if points.is_empty() {
		return;
	}
	set(&accent, 1.0);
	cr.set_line_width(2.0);
	let first = points[0];
	cr.move_to(px(0.0), py(first.1 as f64 / 100.0));
	for &(s, r) in points {
		cr.line_to(px(s as f64), py(r as f64 / 100.0));
	}
	let last = points[points.len() - 1];
	cr.line_to(px(xmax), py(last.1 as f64 / 100.0));
	let _ = cr.stroke();
	for &(s, r) in points {
		cr.arc(
			px(s as f64),
			py(r as f64 / 100.0),
			4.0,
			0.0,
			std::f64::consts::TAU,
		);
		let _ = cr.fill();
	}
	if let Some((speed, ratio)) = live {
		let x = px((speed as f64).min(xmax));
		let y = py(ratio.clamp(0.0, ymax));
		set(&fg, 0.5);
		cr.set_line_width(1.0);
		cr.move_to(x, top);
		cr.line_to(x, top + ph);
		let _ = cr.stroke();
		set(&fg, 1.0);
		cr.arc(x, y, 6.0, 0.0, std::f64::consts::TAU);
		let _ = cr.fill();
	}
}

fn live_text(live: Option<(u16, f64)>) -> String {
	match live {
		Some((speed, ratio)) => format!("Speed {speed} · {ratio:.2}× DPI"),
		None => PREVIEW_HINT.to_string(),
	}
}

fn preview_off(d: &Device) -> Option<bool> {
	match read_preview(d) {
		Ok(true) => Some(write_preview(d, false).is_err()),
		Ok(false) => Some(false),
		Err(_) => None,
	}
}

impl Sensor {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let items: Vec<String> = BHOP_DIRS.iter().map(|s| s.to_string()).collect();
		let bhop_dir = combo_row(
			"Direction",
			Some("Wheel direction filtered for bunny hopping"),
			&items,
		);
		let bhop_window = spin_row(
			"Window",
			Some("Time during which repeated wheel steps are filtered"),
			0.0,
			BHOP_WINDOW_MAX as f64,
			BHOP_WINDOW_STEP as f64,
		);
		bhop_window.set_snap_to_ticks(true);
		set_row_unit(&bhop_window, "\u{202F}ms");
		let bhop_group = group("BHop Wheel", None);
		bhop_group.add(&bhop_dir);
		bhop_group.add(&bhop_window);

		let r = COG_RANGE as f64;
		let cog_x = spin_row("X Offset", Some("Horizontal shift"), -r, r, 1.0);
		let cog_y = spin_row("Y Offset", Some("Vertical shift"), -r, r, 1.0);
		let cog_reset = header_button(None, "Reset");
		cog_reset.set_tooltip_text(Some("Center the sensor position"));
		let cog_group = group(
			"Sensor Position",
			Some("Shifts the virtual sensor position (center of gravity)"),
		);
		cog_group.set_header_suffix(Some(&cog_reset));
		cog_group.add(&cog_x);
		cog_group.add(&cog_y);

		let dyn_enabled = switch_row("Enabled", Some("Scales DPI with movement speed"));
		let preview = switch_row("Live Preview", Some(PREVIEW_HINT));
		let add = header_button(Some("list-add-symbolic"), "Add Point");
		let reset = header_button(None, "Reset");
		reset.set_tooltip_text(Some("Restore the default curve"));
		let suffix = gtk::Box::new(gtk::Orientation::Horizontal, 6);
		suffix.append(&reset);
		suffix.append(&add);
		let dyn_group = group(
			"Dynamic DPI",
			Some("Each point maps a movement speed to a DPI multiplier; speeds must increase"),
		);
		dyn_group.set_header_suffix(Some(&suffix));
		dyn_group.add(&dyn_enabled);
		dyn_group.add(&preview);

		let curve = gtk::DrawingArea::builder()
			.accessible_role(gtk::AccessibleRole::Img)
			.build();
		curve.update_property(&[gtk::accessible::Property::Label("Dynamic DPI Curve")]);
		curve.set_content_height(200);
		curve.set_hexpand(true);
		curve.set_margin_top(12);
		curve.set_margin_bottom(12);
		curve.set_margin_start(12);
		curve.set_margin_end(12);
		let curve_row = gtk::ListBoxRow::new();
		curve_row.set_activatable(false);
		curve_row.set_selectable(false);
		curve_row.set_child(Some(&curve));
		dyn_group.add(&curve_row);

		let points: Vec<PointRow> = (0..ADAPTIVE_MAX_POINTS).map(PointRow::new).collect();
		for p in &points {
			dyn_group.add(&p.row);
		}

		let status = adw::ActionRow::new();
		status.set_use_markup(false);
		status.add_css_class("error");
		status.set_visible(false);
		dyn_group.add(&status);

		let root = page_with_groups(&[&bhop_group, &cog_group, &dyn_group]);
		let page = Rc::new(Self {
			ctx: ctx.clone(),
			root,
			bhop_group,
			bhop_dir,
			bhop_window,
			cog_group,
			cog_x,
			cog_y,
			cog_reset,
			dyn_group,
			dyn_enabled,
			preview,
			points,
			add,
			reset,
			status,
			curve_row,
			curve,
			count: Cell::new(ADAPTIVE_RESET.len()),
			loaded: Snapshot::new(),
			filling: Cell::new(false),
			live: Cell::new(None),
		});

		notify_on_change(
			&ctx,
			[
				page.bhop_dir.upcast_ref::<glib::Object>(),
				page.bhop_window.upcast_ref(),
				page.cog_x.upcast_ref(),
				page.cog_y.upcast_ref(),
				page.dyn_enabled.upcast_ref(),
			],
		);

		let weak = Rc::downgrade(&page);
		page.curve.set_draw_func(move |area, cr, w, h| {
			if let Some(p) = weak.upgrade() {
				draw_curve(area, cr, w, h, &p.current_points(), p.live.get());
			}
		});
		for (i, row) in page.points.iter().enumerate() {
			for spin in [&row.speed, &row.ratio] {
				let weak = Rc::downgrade(&page);
				spin.connect_value_notify(move |_| {
					if let Some(p) = weak.upgrade() {
						p.curve_changed();
					}
				});
			}
			let weak = Rc::downgrade(&page);
			row.remove.connect_clicked(move |_| {
				if let Some(p) = weak.upgrade() {
					p.remove_point(i);
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.bhop_dir.connect_selected_notify(move |_| {
				if let Some(p) = weak.upgrade() {
					p.sync_bhop();
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.cog_reset.connect_clicked(move |_| {
				if let Some(p) = weak.upgrade() {
					p.cog_x.set_value(0.0);
					p.cog_y.set_value(0.0);
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.dyn_enabled.connect_active_notify(move |_| {
				if let Some(p) = weak.upgrade() {
					p.sync_rows();
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.add.connect_clicked(move |_| {
				if let Some(p) = weak.upgrade() {
					p.add_point();
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.reset.connect_clicked(move |_| {
				if let Some(p) = weak.upgrade() {
					p.set_points(&ADAPTIVE_RESET);
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.preview.connect_active_notify(move |sw| {
				if let Some(p) = weak.upgrade() {
					if !sw.is_active() {
						p.show_live(None);
					}
					if !p.filling.get() {
						p.toggle_preview(sw.is_active());
					}
				}
			});
		}
		page.sync_bhop();
		page.sync_rows();
		page.filling.set(true);
		page.curve_changed();
		page.filling.set(false);
		page
	}

	fn current_points(&self) -> Vec<(u16, u16)> {
		self.points[..self.count.get()]
			.iter()
			.map(|p| (p.speed.value().round() as u16, ratio_raw(p.ratio.value())))
			.collect()
	}

	fn set_points(&self, points: &[(u16, u16)]) {
		let points = if points.is_empty() {
			&ADAPTIVE_RESET[..1]
		} else {
			points
		};
		self.count.set(points.len().min(ADAPTIVE_MAX_POINTS));
		let was = self.filling.replace(true);
		for (row, &(s, r)) in self.points.iter().zip(points) {
			row.speed.set_value(s as f64);
			row.ratio.set_value(r as f64 / 100.0);
		}
		self.filling.set(was);
		self.sync_rows();
		self.curve_changed();
	}

	fn add_point(&self) {
		let mut pts = self.current_points();
		if pts.len() >= ADAPTIVE_MAX_POINTS {
			return;
		}
		pts.push(next_point(&pts));
		self.set_points(&pts);
	}

	fn remove_point(&self, i: usize) {
		let mut pts = self.current_points();
		if pts.len() <= 1 || i >= pts.len() {
			return;
		}
		pts.remove(i);
		self.set_points(&pts);
	}

	fn sync_bhop(&self) {
		self.bhop_window
			.set_sensitive(self.bhop_dir.selected() != 0);
	}

	fn sync_rows(&self) {
		let n = self.count.get();
		let on = self.dyn_enabled.is_active();
		for (i, p) in self.points.iter().enumerate() {
			p.row.set_visible(i < n);
			p.row.set_sensitive(on);
			p.remove.set_sensitive(n > 1);
		}
		self.curve_row.set_sensitive(on);
		self.add.set_sensitive(on && n < ADAPTIVE_MAX_POINTS);
		self.reset.set_sensitive(on);
	}

	fn curve_changed(&self) {
		let pts = self.current_points();
		match check_points(&pts) {
			Ok(()) => self.status.set_visible(false),
			Err(e) => {
				self.status.set_title(&format!("{e:#}"));
				self.status.set_visible(true);
			}
		}
		self.curve
			.update_property(&[gtk::accessible::Property::Description(&curve_description(
				&pts,
			))]);
		self.curve.queue_draw();
		if !self.filling.get() {
			self.ctx.dirty_changed();
		}
	}

	fn show_live(&self, live: Option<(u16, f64)>) {
		if self.live.replace(live) == live {
			return;
		}
		self.preview.set_subtitle(&live_text(live));
		self.curve.queue_draw();
	}

	fn set_preview_quietly(&self, on: bool) {
		let was = self.filling.replace(true);
		self.preview.set_active(on);
		self.filling.set(was);
	}

	fn toggle_preview(self: &Rc<Self>, on: bool) {
		let p = self.clone();
		self.ctx.spawn(async move {
			let res = p.ctx.worker.call(move |d| write_preview(d, on)).await;
			match res {
				Ok(()) => p.ctx.toast(if on {
					"Live preview on"
				} else {
					"Live preview off"
				}),
				Err(e) => {
					p.set_preview_quietly(!on);
					p.ctx.error(&e);
				}
			}
		});
	}

	fn current(&self) -> State {
		State {
			bhop: self.bhop_group.is_visible().then(|| {
				(
					self.bhop_dir.selected().min(3) as u8,
					self.bhop_window.value().round() as u16,
				)
			}),
			cog: self.cog_group.is_visible().then(|| {
				(
					self.cog_x.value().round() as i8,
					self.cog_y.value().round() as i8,
				)
			}),
			dynamic: self
				.dyn_group
				.is_visible()
				.then(|| (self.dyn_enabled.is_active(), self.current_points())),
		}
	}

	fn fill(&self, v: &Loaded) {
		self.filling.set(true);
		self.root
			.set_description(&self.ctx.saved_in_profile_caption());
		self.bhop_group.set_visible(v.state.bhop.is_some());
		if let Some((dir, win)) = v.state.bhop {
			self.bhop_dir.set_selected(dir.min(3) as u32);
			self.bhop_window.set_value(round_window(win) as f64);
		}
		self.cog_group.set_visible(v.state.cog.is_some());
		if let Some((x, y)) = v.state.cog {
			self.cog_x.set_value(x as f64);
			self.cog_y.set_value(y as f64);
		}
		self.dyn_group.set_visible(v.state.dynamic.is_some());
		if let Some((en, pts)) = &v.state.dynamic {
			self.dyn_enabled.set_active(*en);
			self.set_points(pts);
		}
		self.preview.set_visible(v.preview.is_some());
		self.preview.set_active(v.preview.unwrap_or(false));
		self.filling.set(false);
		self.sync_bhop();
		self.sync_rows();
		self.curve_changed();
	}
}

impl Page for Sensor {
	fn id(&self) -> &'static str {
		"sensor"
	}
	fn title(&self) -> &'static str {
		"Sensor"
	}
	fn icon(&self) -> &'static str {
		"find-location-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}
	fn supported(&self, info: &DevInfo) -> bool {
		info.model
			.as_ref()
			.is_some_and(|m| m.sensor_perf() || m.dynamic_dpi())
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let Some(info) = self.ctx.info() else {
				bail!("no device");
			};
			let Some(model) = info.model.as_ref() else {
				bail!("unknown model");
			};
			let perf = model.sensor_perf();
			let dynamic = model.dynamic_dpi();
			let p = self.ctx.profile();
			let v = self
				.ctx
				.worker
				.call(move |d| {
					let state = State {
						bhop: if perf { Some(read_bhop(d, p)?) } else { None },
						cog: if perf { Some(read_cog(d, p)?) } else { None },
						dynamic: if dynamic {
							Some(read_dynamic(d, p)?)
						} else {
							None
						},
					};
					let preview = if dynamic { preview_off(d) } else { None };
					Ok(Loaded { state, preview })
				})
				.await?;
			self.fill(&v);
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
			if let Some((_, win)) = new.bhop {
				check_bhop_window(win)?;
			}
			if let Some((x, y)) = new.cog {
				check_cog(x, "x")?;
				check_cog(y, "y")?;
			}
			if let Some((_, pts)) = &new.dynamic {
				check_points(pts)?;
			}
			let p = self.ctx.profile();
			self.ctx
				.worker
				.call(move |d| {
					if let (Some((dir, win)), true) = (new.bhop, new.bhop != old.bhop) {
						write_bhop(d, p, dir, win)?;
					}
					if let (Some((x, y)), true) = (new.cog, new.cog != old.cog) {
						write_cog(d, p, x, y)?;
					}
					if new.dynamic != old.dynamic {
						if let Some((en, pts)) = &new.dynamic {
							write_dynamic(d, p, *en, pts)?;
						}
					}
					Ok(())
				})
				.await
		})
	}

	fn live_preview(&self, speed: u16, ratio: f64) {
		if self.preview.is_visible() && self.preview.is_active() {
			self.show_live(Some((speed, ratio)));
		}
	}

	fn leave(&self) {
		if !self.preview.is_visible() || !self.preview.is_active() {
			return;
		}
		self.set_preview_quietly(false);
		let ctx = self.ctx.clone();
		self.ctx.spawn(async move {
			if let Err(e) = ctx.worker.call(|d| write_preview(d, false)).await {
				ctx.error(&e);
			}
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn next_point_steps_and_clamps() {
		assert_eq!(next_point(&[(0, 100), (40, 150)]), (60, 150));
		assert_eq!(next_point(&[(240, 300)]), (250, 300));
		assert_eq!(next_point(&[]), ADAPTIVE_RESET[0]);
	}

	#[test]
	fn live_text_shows_reading_or_hint() {
		assert_eq!(live_text(Some((42, 1.35))), "Speed 42 · 1.35× DPI");
		assert_eq!(live_text(None), PREVIEW_HINT);
	}

	#[test]
	fn ratio_and_window_rounding() {
		assert_eq!(ratio_raw(1.5), 150);
		assert_eq!(ratio_raw(0.29), 29);
		assert_eq!(round_window(255), 250);
		assert_eq!(round_window(5000), BHOP_WINDOW_DEFAULT);
	}

	#[test]
	fn y_axis_top() {
		assert_eq!(y_top(&[(0, 100)]), 2.0);
		assert_eq!(y_top(&[(0, 100), (20, 320)]), 4.0);
		assert_eq!(y_top(&[(0, 800)]), 9.0);
	}

	#[test]
	fn curve_is_described() {
		assert_eq!(
			curve_description(&[(0, 100), (40, 150)]),
			"DPI multiplier by speed: speed 0 at 1.00×, speed 40 at 1.50×"
		);
	}
}
