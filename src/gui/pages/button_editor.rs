use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use anyhow::{anyhow, bail, Result};
use gtk::glib;

use super::key_capture::{record_shortcut, Capture};
use crate::buttons::api::{
	button_label, dpi_label, media_codes, media_label, mouse_codes, profile_label, Action,
	MacroMode, DPI_ACTIONS,
};
use crate::gui::widgets::*;
use crate::gui::worker::DevInfo;
use crate::keys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cat {
	Button,
	Key,
	Media,
	Dpi,
	Profile,
	Polling,
	Lod,
	Macro,
	Double,
	Disable,
	Custom,
}

const CATEGORIES: [Cat; 11] = [
	Cat::Button,
	Cat::Key,
	Cat::Media,
	Cat::Dpi,
	Cat::Profile,
	Cat::Polling,
	Cat::Lod,
	Cat::Macro,
	Cat::Double,
	Cat::Disable,
	Cat::Custom,
];

impl Cat {
	fn label(self) -> &'static str {
		match self {
			Cat::Button => "Mouse Button",
			Cat::Key => "Keyboard Shortcut",
			Cat::Media => "Media Key",
			Cat::Dpi => "DPI",
			Cat::Profile => "Profile",
			Cat::Polling => "Cycle Polling Rate",
			Cat::Lod => "Cycle Lift-Off Distance",
			Cat::Macro => "Macro",
			Cat::Double => "Double Click",
			Cat::Disable => "Disabled",
			Cat::Custom => "Custom Action",
		}
	}
}

fn visible_categories(macros: bool, current: Cat) -> Vec<Cat> {
	CATEGORIES
		.into_iter()
		.filter(|c| *c != Cat::Macro || macros || current == Cat::Macro)
		.collect()
}

fn cat_position(cats: &[Cat], cat: Cat) -> u32 {
	cats.iter()
		.position(|c| *c == cat)
		.or_else(|| cats.iter().position(|c| *c == Cat::Custom))
		.unwrap_or(0) as u32
}

fn cat_at(cats: &[Cat], pos: u32) -> Cat {
	cats.get(pos as usize).copied().unwrap_or(Cat::Custom)
}

const DPI_LOCK_INDEX: u32 = 4;

const MODE_LABELS: [&str; 3] = [
	"Run a Number of Times",
	"Repeat While Held",
	"Toggle Repeat",
];

#[derive(Clone, Debug, PartialEq)]
struct Spec {
	cat: Cat,
	button: u32,
	key: String,
	media: u32,
	dpi: u32,
	dpi_x: u16,
	dpi_y: u16,
	profile: u32,
	macro_id: u32,
	mode: u32,
	times: u8,
	custom: String,
}

impl Default for Spec {
	fn default() -> Self {
		Self {
			cat: Cat::Button,
			button: 0,
			key: String::new(),
			media: 0,
			dpi: 0,
			dpi_x: 800,
			dpi_y: 800,
			profile: 0,
			macro_id: 0,
			mode: 0,
			times: 1,
			custom: String::new(),
		}
	}
}

fn key_text(mods: u8, usage: u8) -> String {
	let s = Action::Key { mods, usage }.to_string();
	s.strip_prefix("key:").unwrap_or(&s).to_string()
}

impl Spec {
	fn from_action(a: &Action, base: &Spec) -> Spec {
		let mut s = base.clone();
		s.custom = a.to_string();
		match a {
			Action::Button(c) => match mouse_codes().iter().position(|(x, _)| x == c) {
				Some(i) => {
					s.cat = Cat::Button;
					s.button = i as u32;
				}
				None => s.cat = Cat::Custom,
			},
			Action::Key { mods, usage } => {
				s.cat = Cat::Key;
				s.key = key_text(*mods, *usage);
			}
			Action::Media(u) => match media_codes().iter().position(|(x, _)| x == u) {
				Some(i) => {
					s.cat = Cat::Media;
					s.media = i as u32;
				}
				None => s.cat = Cat::Custom,
			},
			Action::Dpi(c) => match DPI_ACTIONS.iter().position(|x| x == c) {
				Some(i) => {
					s.cat = Cat::Dpi;
					s.dpi = i as u32;
				}
				None => s.cat = Cat::Custom,
			},
			Action::DpiLock(x, y) => {
				s.cat = Cat::Dpi;
				s.dpi = DPI_LOCK_INDEX;
				s.dpi_x = *x;
				s.dpi_y = *y;
			}
			Action::Profile(c) if (1..=4).contains(c) => {
				s.cat = Cat::Profile;
				s.profile = *c as u32 - 1;
			}
			Action::Profile(_) | Action::Raw { .. } => s.cat = Cat::Custom,
			Action::PollingCycle => s.cat = Cat::Polling,
			Action::LodCycle => s.cat = Cat::Lod,
			Action::Macro { id, mode } => {
				s.cat = Cat::Macro;
				s.macro_id = id.saturating_sub(1) as u32;
				match mode {
					MacroMode::Times(n) => {
						s.mode = 0;
						s.times = *n;
					}
					MacroMode::Hold => s.mode = 1,
					MacroMode::Toggle => s.mode = 2,
				}
			}
			Action::DoubleClick => s.cat = Cat::Double,
			Action::Disable => s.cat = Cat::Disable,
		}
		s
	}

	fn action(&self, xy: bool) -> Result<Action> {
		Ok(match self.cat {
			Cat::Button => Action::Button(
				mouse_codes()
					.get(self.button as usize)
					.map(|(c, _)| *c)
					.ok_or_else(|| anyhow!("choose a mouse button"))?,
			),
			Cat::Key => {
				if self.key.trim().is_empty() {
					bail!("record a key combination");
				}
				match Action::parse(&format!("key:{}", self.key.trim()))? {
					a @ Action::Key { .. } => a,
					_ => bail!("invalid key combination"),
				}
			}
			Cat::Media => Action::Media(
				media_codes()
					.get(self.media as usize)
					.map(|(c, _)| *c)
					.ok_or_else(|| anyhow!("choose a media key"))?,
			),
			Cat::Dpi if self.dpi == DPI_LOCK_INDEX => {
				Action::DpiLock(self.dpi_x, if xy { self.dpi_y } else { self.dpi_x })
			}
			Cat::Dpi => Action::Dpi(
				DPI_ACTIONS
					.get(self.dpi as usize)
					.copied()
					.ok_or_else(|| anyhow!("choose a DPI action"))?,
			),
			Cat::Profile => Action::Profile((self.profile as u8 + 1).clamp(1, 4)),
			Cat::Polling => Action::PollingCycle,
			Cat::Lod => Action::LodCycle,
			Cat::Macro => Action::Macro {
				id: (self.macro_id as u16 + 1).clamp(1, 4),
				mode: match self.mode {
					1 => MacroMode::Hold,
					2 => MacroMode::Toggle,
					_ => MacroMode::Times(self.times.max(1)),
				},
			},
			Cat::Double => Action::DoubleClick,
			Cat::Disable => Action::Disable,
			Cat::Custom => Action::parse(&self.custom)?,
		})
	}
}

fn strings(items: &[&str]) -> Vec<String> {
	items.iter().map(|s| s.to_string()).collect()
}

fn shortcut_text(key: &str) -> Option<String> {
	match Action::parse(&format!("key:{}", key.trim())) {
		Ok(Action::Key { mods, usage }) => Some(keys::shortcut_label(mods, usage)),
		_ => None,
	}
}

fn macro_items(names: &[String]) -> Vec<String> {
	(1..=4usize)
		.map(|i| match names.get(i - 1) {
			Some(n) if !n.trim().is_empty() && *n != format!("Macro {i}") => {
				format!("Macro {i} · {n}")
			}
			_ => format!("Macro {i}"),
		})
		.collect()
}

type ValidCallback = Rc<dyn Fn(bool)>;

pub(super) struct Editor {
	pub(super) group: adw::PreferencesGroup,
	cats: Vec<Cat>,
	cat: adw::ComboRow,
	button: adw::ComboRow,
	shortcut: adw::ActionRow,
	record: gtk::Button,
	key: RefCell<String>,
	media: adw::ComboRow,
	dpi: adw::ComboRow,
	dpi_x: adw::SpinRow,
	dpi_y: adw::SpinRow,
	profile: adw::ComboRow,
	macro_id: adw::ComboRow,
	mode: adw::ComboRow,
	times: adw::SpinRow,
	custom: adw::EntryRow,
	xy: bool,
	pub(super) on_change: RefCell<Option<ValidCallback>>,
}

impl Editor {
	pub(super) fn new(info: &DevInfo, macro_names: &[String], action: &Action) -> Rc<Self> {
		let group = adw::PreferencesGroup::new();
		let cats = visible_categories(info.macros, Spec::from_action(action, &Spec::default()).cat);
		let labels: Vec<String> = cats.iter().map(|c| c.label().to_string()).collect();
		let cat = combo_row("Action", None, &labels);
		let button = combo_row(
			"Mouse Button",
			None,
			&mouse_codes()
				.iter()
				.map(|(c, _)| button_label(*c))
				.collect::<Vec<_>>(),
		);
		let shortcut = adw::ActionRow::new();
		shortcut.set_title("Shortcut");
		shortcut.set_use_markup(false);
		shortcut.add_css_class("property");
		let record = gtk::Button::with_label("Record Shortcut…");
		record.set_valign(gtk::Align::Center);
		shortcut.add_suffix(&record);
		shortcut.set_activatable_widget(Some(&record));
		let media = combo_row(
			"Media Key",
			None,
			&media_codes()
				.iter()
				.map(|(c, _)| media_label(*c))
				.collect::<Vec<_>>(),
		);
		media.set_enable_search(true);
		let dpi_items: Vec<String> = DPI_ACTIONS
			.iter()
			.map(|c| dpi_label(*c).to_string())
			.chain(std::iter::once("DPI Lock".to_string()))
			.collect();
		let dpi = combo_row("DPI Action", None, &dpi_items);
		let xy = info.model.as_ref().is_some_and(|m| m.dpi_xy());
		let (min, max, step) = info.dpi_limits;
		let dpi_x = spin_row(
			if xy { "Locked DPI X" } else { "Locked DPI" },
			Some("While the button is held"),
			min as f64,
			max as f64,
			step as f64,
		);
		let dpi_y = spin_row("Locked DPI Y", None, min as f64, max as f64, step as f64);
		for r in [&dpi_x, &dpi_y] {
			r.set_snap_to_ticks(true);
		}
		let profile = combo_row(
			"Profile Action",
			None,
			&(1..=4u8)
				.map(|c| profile_label(c).to_string())
				.collect::<Vec<_>>(),
		);
		let macro_id = combo_row("Macro", None, &macro_items(macro_names));
		let mode = combo_row("Mode", None, &strings(&MODE_LABELS));
		let times = spin_row("Repeat Count", None, 1.0, 255.0, 1.0);
		let custom = adw::EntryRow::new();
		custom.set_title("Action (CLI Syntax)");
		custom.set_use_markup(false);
		for w in [
			cat.upcast_ref::<gtk::Widget>(),
			button.upcast_ref(),
			shortcut.upcast_ref(),
			media.upcast_ref(),
			dpi.upcast_ref(),
			dpi_x.upcast_ref(),
			dpi_y.upcast_ref(),
			profile.upcast_ref(),
			macro_id.upcast_ref(),
			mode.upcast_ref(),
			times.upcast_ref(),
			custom.upcast_ref(),
		] {
			group.add(w);
		}
		let ed = Rc::new(Self {
			group,
			cats,
			cat,
			button,
			shortcut,
			record,
			key: RefCell::new(String::new()),
			media,
			dpi,
			dpi_x,
			dpi_y,
			profile,
			macro_id,
			mode,
			times,
			custom,
			xy,
			on_change: RefCell::new(None),
		});
		let objs: Vec<glib::Object> = vec![
			ed.cat.clone().upcast(),
			ed.button.clone().upcast(),
			ed.media.clone().upcast(),
			ed.dpi.clone().upcast(),
			ed.dpi_x.clone().upcast(),
			ed.dpi_y.clone().upcast(),
			ed.profile.clone().upcast(),
			ed.macro_id.clone().upcast(),
			ed.mode.clone().upcast(),
			ed.times.clone().upcast(),
			ed.custom.clone().upcast(),
		];
		for o in objs {
			let e = Rc::downgrade(&ed);
			o.connect_notify_local(None, move |_, spec| {
				if matches!(spec.name(), "selected" | "value" | "text") {
					if let Some(e) = e.upgrade() {
						e.refresh();
					}
				}
			});
		}
		let e = Rc::downgrade(&ed);
		ed.record.connect_clicked(move |b| {
			let Some(e) = e.upgrade() else { return };
			let w = Rc::downgrade(&e);
			record_shortcut(b, move |c| {
				if let Some(e) = w.upgrade() {
					e.set_key(match c {
						Capture::Clear => String::new(),
						Capture::Set(m, u) => key_text(m, u),
					});
				}
			});
		});
		ed.refresh();
		ed
	}

	fn set_key(&self, key: String) {
		self.key.replace(key);
		self.refresh();
	}

	fn spec(&self) -> Spec {
		Spec {
			cat: self.selected_cat(),
			button: self.button.selected(),
			key: self.key.borrow().clone(),
			media: self.media.selected(),
			dpi: self.dpi.selected(),
			dpi_x: self.dpi_x.value() as u16,
			dpi_y: self.dpi_y.value() as u16,
			profile: self.profile.selected(),
			macro_id: self.macro_id.selected(),
			mode: self.mode.selected(),
			times: self.times.value() as u8,
			custom: self.custom.text().to_string(),
		}
	}

	fn selected_cat(&self) -> Cat {
		cat_at(&self.cats, self.cat.selected())
	}

	pub(super) fn current(&self) -> Result<Action> {
		self.spec().action(self.xy)
	}

	pub(super) fn set_action(&self, a: &Action) {
		let s = Spec::from_action(a, &self.spec());
		self.button.set_selected(s.button);
		self.key.replace(s.key);
		self.media.set_selected(s.media);
		self.dpi.set_selected(s.dpi);
		self.dpi_x.set_value(s.dpi_x as f64);
		self.dpi_y.set_value(s.dpi_y as f64);
		self.profile.set_selected(s.profile);
		self.macro_id.set_selected(s.macro_id);
		self.mode.set_selected(s.mode);
		self.times.set_value(s.times as f64);
		self.custom.set_text(&s.custom);
		self.cat.set_selected(cat_position(&self.cats, s.cat));
		self.refresh();
	}

	pub(super) fn refresh(&self) {
		let cat = self.selected_cat();
		self.button.set_visible(cat == Cat::Button);
		self.shortcut.set_visible(cat == Cat::Key);
		self.media.set_visible(cat == Cat::Media);
		self.dpi.set_visible(cat == Cat::Dpi);
		let lock = cat == Cat::Dpi && self.dpi.selected() == DPI_LOCK_INDEX;
		self.dpi_x.set_visible(lock);
		self.dpi_y.set_visible(lock && self.xy);
		self.profile.set_visible(cat == Cat::Profile);
		self.macro_id.set_visible(cat == Cat::Macro);
		self.mode.set_visible(cat == Cat::Macro);
		self.times
			.set_visible(cat == Cat::Macro && self.mode.selected() == 0);
		self.custom.set_visible(cat == Cat::Custom);
		self.shortcut.set_subtitle(
			&shortcut_text(&self.key.borrow()).unwrap_or_else(|| "Not set".to_string()),
		);
		let cur = self.current();
		let ok = cur.is_ok();
		for w in [
			self.shortcut.upcast_ref::<gtk::Widget>(),
			self.custom.upcast_ref(),
		] {
			if w.is_visible() && !ok {
				w.add_css_class("error");
			} else {
				w.remove_css_class("error");
			}
		}
		let err = cur.err().map(|e| format!("{e:#}"));
		self.custom.set_tooltip_text(err.as_deref());
		let cb = self.on_change.borrow().clone();
		if let Some(cb) = cb {
			cb(ok);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn spec_round_trip() {
		let base = Spec::default();
		for s in [
			"left",
			"scroll-down",
			"key:ctrl+shift+a",
			"key:alt",
			"media:volume-up",
			"media:0x1234",
			"dpi-up",
			"dpi-cycle-down",
			"dpi-lock:800",
			"dpi-lock:800x1600",
			"profile-cycle",
			"polling-cycle",
			"lod-cycle",
			"macro:2",
			"macro:3:times=7",
			"macro:4:hold",
			"macro:1:toggle",
			"double-click",
			"disable",
			"raw:20:0102",
		] {
			let a = Action::parse(s).unwrap();
			let spec = Spec::from_action(&a, &base);
			assert_eq!(spec.action(true).unwrap(), a, "{s}");
		}
		let lock = Spec::from_action(&Action::parse("dpi-lock:800x1600").unwrap(), &base);
		assert_eq!(lock.action(false).unwrap(), Action::DpiLock(800, 800));
		let raw = Spec::from_action(&Action::parse("raw:20:0102").unwrap(), &base);
		assert_eq!(raw.cat, Cat::Custom);
	}

	#[test]
	fn spec_errors() {
		let mut s = Spec {
			cat: Cat::Key,
			..Spec::default()
		};
		assert!(s.action(false).is_err());
		s.key = "ctrl+nope".into();
		assert!(s.action(false).is_err());
		s.key = "ctrl+c".into();
		assert_eq!(s.action(false).unwrap(), Action::Key { mods: 1, usage: 6 });
		let c = Spec {
			cat: Cat::Custom,
			custom: "frobnicate".into(),
			..Spec::default()
		};
		assert!(c.action(false).is_err());
	}

	#[test]
	fn key_text_format() {
		assert_eq!(key_text(0x01 | 0x02, 4), "ctrl+shift+a");
		assert_eq!(key_text(0x04, 0), "alt");
		assert_eq!(key_text(0, 41), "esc");
		assert_eq!(
			shortcut_text("ctrl+shift+a").as_deref(),
			Some("Ctrl+Shift+A")
		);
		assert_eq!(shortcut_text(""), None);
	}

	#[test]
	fn dpi_lock_follows_dpi_actions() {
		assert_eq!(DPI_ACTIONS.len() as u32, DPI_LOCK_INDEX);
	}

	#[test]
	fn category_positions_round_trip() {
		for macros in [true, false] {
			for current in CATEGORIES {
				let cats = visible_categories(macros, current);
				for (i, c) in cats.iter().enumerate() {
					assert_eq!(cat_position(&cats, *c), i as u32);
					assert_eq!(cat_at(&cats, i as u32), *c);
				}
				assert!(cats.contains(&current));
			}
		}
		assert_eq!(visible_categories(true, Cat::Button), CATEGORIES);
		assert_eq!(cat_at(&CATEGORIES, gtk::INVALID_LIST_POSITION), Cat::Custom);
	}

	#[test]
	fn macro_category_hidden_without_macro_support() {
		let cats = visible_categories(false, Cat::Button);
		assert_eq!(cats.len(), CATEGORIES.len() - 1);
		assert!(!cats.contains(&Cat::Macro));
		assert_eq!(cat_at(&cats, 7), Cat::Double);
		assert_eq!(cat_position(&cats, Cat::Disable), 8);
		assert_eq!(
			cat_position(&cats, Cat::Macro),
			cat_position(&cats, Cat::Custom)
		);
		let bound = visible_categories(false, Cat::Macro);
		assert_eq!(bound, CATEGORIES);
	}

	#[test]
	fn macro_binding_survives_without_macro_category() {
		let cats = visible_categories(false, Cat::Button);
		let a = Action::parse("macro:3:times=7").unwrap();
		let mut s = Spec::from_action(&a, &Spec::default());
		assert_eq!(s.cat, Cat::Macro);
		s.cat = cat_at(&cats, cat_position(&cats, s.cat));
		assert_eq!(s.cat, Cat::Custom);
		assert_eq!(s.action(false).unwrap(), a);
	}

	#[test]
	fn macro_names_in_combo() {
		let items = macro_items(&["Copy".into(), String::new(), "Macro 3".into()]);
		assert_eq!(items, ["Macro 1 · Copy", "Macro 2", "Macro 3", "Macro 4"]);
	}
}
