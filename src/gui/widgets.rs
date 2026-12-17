use std::cell::{Cell, RefCell};
use std::fmt::Display;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;

use super::page::Ctx;

const LOADING_DELAY: Duration = Duration::from_millis(300);
const LOADING: &str = "loading";
const ERROR: &str = "error";
const CONTENT: &str = "content";

pub fn page_with_groups(groups: &[&adw::PreferencesGroup]) -> adw::PreferencesPage {
	let page = adw::PreferencesPage::new();
	for g in groups {
		page.add(*g);
	}
	page
}

pub fn group(title: &str, description: Option<&str>) -> adw::PreferencesGroup {
	let g = adw::PreferencesGroup::new();
	g.set_title(title);
	if let Some(d) = description {
		g.set_description(Some(d));
	}
	g
}

pub fn info_row(title: &str) -> adw::ActionRow {
	let row = adw::ActionRow::new();
	row.set_title(title);
	row.set_use_markup(false);
	row.add_css_class("property");
	row.set_subtitle_selectable(true);
	row
}

pub fn switch_row(title: &str, subtitle: Option<&str>) -> adw::SwitchRow {
	let row = adw::SwitchRow::new();
	row.set_title(title);
	if let Some(s) = subtitle {
		row.set_subtitle(s);
	}
	row
}

pub fn spin_row(
	title: &str,
	subtitle: Option<&str>,
	min: f64,
	max: f64,
	step: f64,
) -> adw::SpinRow {
	let row = adw::SpinRow::with_range(min, max, step);
	row.set_title(title);
	if let Some(s) = subtitle {
		row.set_subtitle(s);
	}
	row.set_numeric(true);
	row.set_update_policy(gtk::SpinButtonUpdatePolicy::IfValid);
	row
}

pub fn combo_row(title: &str, subtitle: Option<&str>, items: &[String]) -> adw::ComboRow {
	let row = adw::ComboRow::new();
	row.set_title(title);
	if let Some(s) = subtitle {
		row.set_subtitle(s);
	}
	set_combo_items(&row, items);
	row
}

pub fn set_combo_items(row: &adw::ComboRow, items: &[String]) {
	let refs: Vec<&str> = items.iter().map(String::as_str).collect();
	row.set_model(Some(&gtk::StringList::new(&refs)));
}

pub fn notify_on_change<I>(ctx: &Rc<Ctx>, objects: I)
where
	I: IntoIterator,
	I::Item: AsRef<glib::Object>,
{
	for o in objects {
		let c = ctx.clone();
		o.as_ref().connect_notify_local(None, move |_, spec| {
			if matches!(
				spec.name(),
				"active" | "value" | "selected" | "text" | "rgba"
			) {
				c.dirty_changed();
			}
		});
	}
}

pub async fn confirm(
	parent: &impl IsA<gtk::Widget>,
	heading: &str,
	body: &str,
	ok_label: &str,
	destructive: bool,
) -> bool {
	let dialog = adw::AlertDialog::new(Some(heading), Some(body));
	dialog.add_responses(&[("cancel", "_Cancel"), ("ok", ok_label)]);
	dialog.set_response_appearance(
		"ok",
		if destructive {
			adw::ResponseAppearance::Destructive
		} else {
			adw::ResponseAppearance::Suggested
		},
	);
	dialog.set_default_response(Some("cancel"));
	dialog.set_close_response("cancel");
	dialog.choose_future(Some(parent)).await == "ok"
}

pub fn icon_button(icon: &str, tooltip: &str, a11y_label: &str) -> gtk::Button {
	let b = gtk::Button::from_icon_name(icon);
	b.add_css_class("flat");
	b.set_valign(gtk::Align::Center);
	b.set_tooltip_text(Some(tooltip));
	b.update_property(&[gtk::accessible::Property::Label(a11y_label)]);
	b
}

pub fn button_row(title: &str, css: Option<&str>) -> adw::ButtonRow {
	let row = adw::ButtonRow::new();
	row.set_title(title);
	row.set_use_underline(true);
	if let Some(c) = css {
		row.add_css_class(c);
	}
	row
}

pub fn compact_spin(min: f64, max: f64, step: f64, digits: u32) -> gtk::SpinButton {
	let s = gtk::SpinButton::with_range(min, max, step);
	s.set_digits(digits);
	s.set_numeric(true);
	s.set_width_chars(6);
	s.set_valign(gtk::Align::Center);
	s.set_update_policy(gtk::SpinButtonUpdatePolicy::IfValid);
	s
}

fn unit_text(value: f64, digits: u32, unit: &str) -> String {
	format!("{value:.0$}{unit}", digits as usize)
}

fn parse_unit(text: &str, unit: &str) -> Result<f64, ()> {
	let t = text.trim();
	t.strip_suffix(unit.trim())
		.unwrap_or(t)
		.trim()
		.replace(',', ".")
		.parse::<f64>()
		.ok()
		.filter(|v| v.is_finite())
		.ok_or(())
}

pub fn set_row_unit(row: &adw::SpinRow, unit: &'static str) {
	row.set_numeric(false);
	row.connect_input(move |r| Some(parse_unit(&r.text(), unit)));
	row.connect_output(move |r| {
		let text = unit_text(r.value(), r.digits(), unit);
		if r.text() != text {
			r.set_text(&text);
		}
		true
	});
	row.update();
}

pub fn set_spin_unit(spin: &gtk::SpinButton, unit: &'static str) {
	spin.set_numeric(false);
	spin.connect_input(move |s| Some(parse_unit(&s.text(), unit)));
	spin.connect_output(move |s| {
		let text = unit_text(s.value(), s.digits(), unit);
		if s.text() != text {
			s.set_text(&text);
		}
		glib::Propagation::Stop
	});
	spin.update();
}

pub fn unit_label(text: &str) -> gtk::Label {
	let l = gtk::Label::new(Some(text));
	l.add_css_class("dimmed");
	l.set_valign(gtk::Align::Center);
	l
}

pub fn fmt_unit(value: impl Display, unit: &str) -> String {
	format!("{value}\u{202F}{unit}")
}

pub fn or_unknown(value: Option<String>) -> String {
	value
		.filter(|v| !v.trim().is_empty())
		.unwrap_or_else(|| "Unknown".to_string())
}

pub fn toggle_group(labels: &[&str]) -> adw::ToggleGroup {
	let g = adw::ToggleGroup::new();
	g.set_valign(gtk::Align::Center);
	for l in labels {
		let t = adw::Toggle::new();
		t.set_label(Some(l));
		t.set_name(Some(l));
		g.add(t);
	}
	g
}

pub fn stat_card(title: &str, value: &str, caption: &str) -> (gtk::Box, gtk::Label, gtk::Label) {
	let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
	card.add_css_class("card");
	card.set_width_request(124);
	let inner = gtk::Box::new(gtk::Orientation::Vertical, 4);
	inner.set_margin_top(12);
	inner.set_margin_bottom(12);
	inner.set_margin_start(12);
	inner.set_margin_end(12);
	inner.set_valign(gtk::Align::Center);
	let title_label = gtk::Label::new(Some(title));
	title_label.add_css_class("caption-heading");
	title_label.add_css_class("dimmed");
	title_label.set_xalign(0.5);
	title_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
	let value_label = gtk::Label::new(Some(value));
	value_label.add_css_class("title-2");
	value_label.add_css_class("numeric");
	value_label.set_xalign(0.5);
	value_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
	let caption_label = gtk::Label::new(Some(caption));
	caption_label.add_css_class("caption");
	caption_label.add_css_class("dimmed");
	caption_label.set_xalign(0.5);
	caption_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
	inner.append(&title_label);
	inner.append(&value_label);
	inner.append(&caption_label);
	card.append(&inner);
	(card, value_label, caption_label)
}

pub fn dirty_dot() -> gtk::Label {
	let l = gtk::Label::new(Some("•"));
	l.add_css_class("accent");
	l.set_tooltip_text(Some("Unsaved changes"));
	l.update_property(&[gtk::accessible::Property::Label("Unsaved changes")]);
	l
}

#[derive(Debug)]
pub struct Snapshot<T>(RefCell<Option<T>>);

impl<T> Default for Snapshot<T> {
	fn default() -> Self {
		Self(RefCell::new(None))
	}
}

impl<T: Clone + PartialEq> Snapshot<T> {
	pub fn new() -> Self {
		Self::default()
	}

	pub fn set(&self, value: T) {
		self.0.replace(Some(value));
	}

	pub fn get(&self) -> Option<T> {
		self.0.borrow().clone()
	}

	pub fn differs(&self, current: &T) -> bool {
		self.0.borrow().as_ref().is_some_and(|v| v != current)
	}
}

pub struct PageFrame {
	stack: gtk::Stack,
	error: adw::StatusPage,
	retry: gtk::Button,
	generation: Rc<Cell<u64>>,
}

impl PageFrame {
	pub fn new(content: &impl IsA<gtk::Widget>) -> Self {
		let stack = gtk::Stack::new();
		stack.set_transition_type(gtk::StackTransitionType::Crossfade);
		let loading = adw::StatusPage::new();
		loading.add_css_class("compact");
		loading.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&loading))));
		let error = adw::StatusPage::builder()
			.icon_name("dialog-error-symbolic")
			.title("Could Not Read Settings")
			.build();
		let retry = gtk::Button::with_label("Retry");
		retry.add_css_class("pill");
		retry.set_halign(gtk::Align::Center);
		error.set_child(Some(&retry));
		stack.add_named(content, Some(CONTENT));
		stack.add_named(&loading, Some(LOADING));
		stack.add_named(&error, Some(ERROR));
		stack.set_visible_child_name(CONTENT);
		Self {
			stack,
			error,
			retry,
			generation: Rc::new(Cell::new(0)),
		}
	}

	pub fn widget(&self) -> gtk::Widget {
		self.stack.clone().upcast()
	}

	fn bump(&self) -> u64 {
		let g = self.generation.get().wrapping_add(1);
		self.generation.set(g);
		g
	}

	pub fn show_loading(&self) {
		let g = self.bump();
		let generation = self.generation.clone();
		let stack = self.stack.downgrade();
		glib::timeout_add_local_once(LOADING_DELAY, move || {
			if generation.get() == g {
				if let Some(s) = stack.upgrade() {
					s.set_visible_child_name(LOADING);
				}
			}
		});
	}

	pub fn show_content(&self) {
		self.bump();
		self.stack.set_visible_child_name(CONTENT);
	}

	pub fn show_error(&self, message: &str) {
		self.bump();
		self.error.set_description(Some(message));
		self.stack.set_visible_child_name(ERROR);
	}

	pub fn is_error(&self) -> bool {
		self.stack.visible_child_name().as_deref() == Some(ERROR)
	}

	pub fn connect_retry(&self, f: impl Fn() + 'static) {
		self.retry.connect_clicked(move |_| f());
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn units_use_narrow_nbsp() {
		assert_eq!(fmt_unit(1600, "DPI"), "1600\u{202F}DPI");
		assert_eq!(fmt_unit(1.5, "mm"), "1.5\u{202F}mm");
		assert_eq!(fmt_unit("50", "%"), "50\u{202F}%");
	}

	#[test]
	fn unit_text_round_trips() {
		for (v, digits, unit, text) in [
			(8.0, 0, "\u{202F}ms", "8\u{202F}ms"),
			(-30.0, 0, "°", "-30°"),
			(1.5, 2, "×", "1.50×"),
		] {
			assert_eq!(unit_text(v, digits, unit), text);
			assert_eq!(parse_unit(text, unit), Ok(v));
		}
	}

	#[test]
	fn unit_input_accepts_plain_numbers() {
		let ms = "\u{202F}ms";
		assert_eq!(parse_unit("10", ms), Ok(10.0));
		assert_eq!(parse_unit(" 10 ms ", ms), Ok(10.0));
		assert_eq!(parse_unit("10ms", ms), Ok(10.0));
		assert_eq!(parse_unit("1,25", "×"), Ok(1.25));
		for bad in ["", "ms", "abc", "nan", "inf", "10 s"] {
			assert_eq!(parse_unit(bad, ms), Err(()));
		}
	}

	#[test]
	fn unknown_placeholder() {
		assert_eq!(or_unknown(None), "Unknown");
		assert_eq!(or_unknown(Some("  ".into())), "Unknown");
		assert_eq!(or_unknown(Some("1.2".into())), "1.2");
	}

	#[test]
	fn snapshot_tracks_loaded_value() {
		let s: Snapshot<Vec<u8>> = Snapshot::new();
		assert_eq!(s.get(), None);
		assert!(!s.differs(&vec![1]));
		s.set(vec![1, 2]);
		assert_eq!(s.get(), Some(vec![1, 2]));
		assert!(!s.differs(&vec![1, 2]));
		assert!(s.differs(&vec![1]));
	}
}
