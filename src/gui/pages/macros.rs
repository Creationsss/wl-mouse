use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use anyhow::Result;
use gtk::{gdk, glib};

use super::key_capture::event_usage;
use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::gui::worker::DevInfo;
use crate::keys;
use crate::macros::{
	check_name, delete_macro, encode_tokens, list_slots, macro_stats, read_macro, rename_macro,
	save_macro,
};

const SLOTS: u16 = 4;
const NAME_MAX: i32 = 25;

const HELP: &[(&str, &str)] = &[
	("+a  -a", "Press or release a key"),
	("press:a", "Press and release a key"),
	("+lctrl  -lctrl", "Press or release a modifier"),
	("+mouse:left", "Press a mouse button"),
	("-mouse:left", "Release a mouse button"),
	("wheel:up  wheel:down", "Scroll the wheel"),
	("50ms  1.5s", "Wait"),
];

#[derive(Clone, Debug, PartialEq)]
struct Slot {
	id: u16,
	name: String,
	size: u32,
	empty: bool,
	events: Option<Vec<String>>,
}

struct SlotRow {
	row: adw::ActionRow,
	delete: gtk::Button,
	hint: gtk::Image,
}

pub struct Macros {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	rows: Vec<SlotRow>,
	slots: RefCell<Vec<Slot>>,
}

fn default_name(id: u16) -> String {
	format!("Macro {id}")
}

fn fmt_duration(ms: u64) -> String {
	if ms < 1000 {
		fmt_unit(ms, "ms")
	} else if ms.is_multiple_of(1000) {
		fmt_unit(ms / 1000, "s")
	} else {
		fmt_unit(format!("{:.1}", ms as f64 / 1000.0), "s")
	}
}

fn summary(slot: &Slot) -> String {
	if slot.empty {
		return "Not set".to_string();
	}
	match slot.events.as_deref().map(macro_stats) {
		Some(Ok((n, ms))) => format!(
			"{n} {} · {}",
			if n == 1 { "event" } else { "events" },
			fmt_duration(ms)
		),
		_ => fmt_unit(slot.size, if slot.size == 1 { "byte" } else { "bytes" }),
	}
}

fn slot_title(slot: &Slot) -> String {
	if slot.empty {
		"Empty Slot".to_string()
	} else {
		slot.name.clone()
	}
}

fn tokens_of(text: &str) -> Vec<String> {
	text.split_whitespace().map(str::to_string).collect()
}

fn record_token(usage: u8, down: bool) -> String {
	let sign = if down { '+' } else { '-' };
	match keys::modifier_usage_bit(usage).and_then(keys::modifier_long) {
		Some(m) => format!("{sign}{m}"),
		None => format!("{sign}{}", keys::key_name(usage)),
	}
}

#[derive(Default)]
struct Recorder {
	held: Vec<u8>,
	last: Option<u32>,
}

impl Recorder {
	fn event(&mut self, usage: u8, down: bool, time: u32) -> Vec<String> {
		if down == self.held.contains(&usage) {
			return Vec::new();
		}
		if down {
			self.held.push(usage);
		} else {
			self.held.retain(|u| *u != usage);
		}
		let mut out = Vec::new();
		if let Some(t) = self.last {
			let ms = time.wrapping_sub(t);
			if ms > 0 {
				out.push(format!("{ms}ms"));
			}
		}
		self.last = Some(time);
		out.push(record_token(usage, down));
		out
	}
}

fn buffer_text(buffer: &gtk::TextBuffer) -> glib::GString {
	buffer.text(&buffer.start_iter(), &buffer.end_iter(), false)
}

fn append_tokens(buffer: &gtk::TextBuffer, tokens: &[String]) {
	if tokens.is_empty() {
		return;
	}
	let text = buffer_text(buffer);
	let mut s = String::new();
	if !text.is_empty() && !text.ends_with(char::is_whitespace) {
		s.push(' ');
	}
	s.push_str(&tokens.join(" "));
	buffer.insert(&mut buffer.end_iter(), &s);
}

fn help_button() -> gtk::MenuButton {
	let grid = gtk::Grid::new();
	grid.set_row_spacing(6);
	grid.set_column_spacing(18);
	grid.set_margin_top(12);
	grid.set_margin_bottom(12);
	grid.set_margin_start(12);
	grid.set_margin_end(12);
	let intro = gtk::Label::new(Some("Separate events with spaces"));
	intro.add_css_class("heading");
	intro.set_xalign(0.0);
	grid.attach(&intro, 0, 0, 2, 1);
	for (i, (tok, desc)) in HELP.iter().enumerate() {
		let t = gtk::Label::new(Some(tok));
		t.add_css_class("monospace");
		t.set_xalign(0.0);
		let d = gtk::Label::new(Some(desc));
		d.set_xalign(0.0);
		grid.attach(&t, 0, i as i32 + 1, 1, 1);
		grid.attach(&d, 1, i as i32 + 1, 1, 1);
	}
	let outro = gtk::Label::new(Some("Record captures key presses with their timing"));
	outro.add_css_class("dimmed");
	outro.set_xalign(0.0);
	outro.set_wrap(true);
	grid.attach(&outro, 0, HELP.len() as i32 + 1, 2, 1);
	let popover = gtk::Popover::new();
	popover.set_child(Some(&grid));
	let b = gtk::MenuButton::new();
	b.set_label("?");
	b.add_css_class("flat");
	b.add_css_class("circular");
	b.set_valign(gtk::Align::Center);
	b.set_tooltip_text(Some("Event Syntax"));
	b.update_property(&[gtk::accessible::Property::Label("Event Syntax Help")]);
	b.set_popover(Some(&popover));
	b
}

fn connect_recorder(
	dialog: &adw::Dialog,
	view: &gtk::TextView,
	record: &gtk::ToggleButton,
	clear: &gtk::Button,
) {
	let buffer = view.buffer();
	let rec = Rc::new(RefCell::new(Recorder::default()));
	{
		let (rec, view) = (rec.clone(), view.clone());
		record.connect_toggled(move |b| {
			*rec.borrow_mut() = Recorder::default();
			b.set_label(if b.is_active() { "Stop" } else { "Record" });
			view.set_editable(!b.is_active());
		});
	}
	let keyc = gtk::EventControllerKey::new();
	keyc.set_propagation_phase(gtk::PropagationPhase::Capture);
	let on_key = {
		let (rec, record, buffer) = (rec.clone(), record.clone(), buffer.clone());
		Rc::new(
			move |c: &gtk::EventControllerKey, keyval: gdk::Key, code: u32, down: bool| {
				if !record.is_active() {
					return glib::Propagation::Proceed;
				}
				if let Some(u) = event_usage(keyval, code) {
					let toks = rec.borrow_mut().event(u, down, c.current_event_time());
					append_tokens(&buffer, &toks);
				}
				glib::Propagation::Stop
			},
		)
	};
	{
		let on_key = on_key.clone();
		keyc.connect_key_pressed(move |c, keyval, code, _| on_key(c, keyval, code, true));
	}
	keyc.connect_key_released(move |c, keyval, code, _| {
		on_key(c, keyval, code, false);
	});
	dialog.add_controller(keyc);
	clear.connect_clicked(move |_| {
		buffer.set_text("");
		*rec.borrow_mut() = Recorder::default();
	});
}

struct EditorState {
	name: String,
	tokens: Vec<String>,
}

impl Macros {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let g = group(
			"Macros",
			Some("Assign a macro to a button on the Buttons page"),
		);
		let mut rows = Vec::new();
		for id in 1..=SLOTS {
			let row = adw::ActionRow::new();
			row.set_use_markup(false);
			row.set_title("Empty Slot");
			row.set_subtitle("Not set");
			row.set_activatable(true);
			let delete = icon_button(
				"user-trash-symbolic",
				"Delete Macro",
				&format!("Delete Macro {id}"),
			);
			delete.set_visible(false);
			row.add_suffix(&delete);
			let hint = gtk::Image::builder()
				.icon_name("list-add-symbolic")
				.accessible_role(gtk::AccessibleRole::Presentation)
				.build();
			row.add_suffix(&hint);
			g.add(&row);
			rows.push(SlotRow { row, delete, hint });
		}
		let root = page_with_groups(&[&g]);
		let page = Rc::new(Self {
			ctx,
			root,
			rows,
			slots: RefCell::new(Vec::new()),
		});
		for (i, r) in page.rows.iter().enumerate() {
			let id = i as u16 + 1;
			let p = Rc::downgrade(&page);
			r.row.connect_activated(move |_| {
				if let Some(p) = p.upgrade() {
					p.open_editor(id);
				}
			});
			let p = Rc::downgrade(&page);
			r.delete.connect_clicked(move |_| {
				if let Some(p) = p.upgrade() {
					let pg = p.clone();
					p.ctx.spawn(async move { pg.ask_delete(id).await });
				}
			});
		}
		page
	}

	fn fill(&self, slots: &[Slot]) {
		for (row, s) in self.rows.iter().zip(slots) {
			row.row.set_title(&slot_title(s));
			row.row.set_subtitle(&summary(s));
			row.delete.set_visible(!s.empty);
			row.hint.set_icon_name(Some(if s.empty {
				"list-add-symbolic"
			} else {
				"go-next-symbolic"
			}));
			row.delete
				.update_property(&[gtk::accessible::Property::Label(&if s.empty {
					format!("Delete Macro {}", s.id)
				} else {
					format!("Delete Macro {} ({})", s.id, s.name)
				})]);
		}
		*self.slots.borrow_mut() = slots.to_vec();
	}

	fn slot(&self, id: u16) -> Option<Slot> {
		self.slots.borrow().get(id as usize - 1).cloned()
	}

	fn reload(self: &Rc<Self>) {
		let p = self.clone();
		glib::spawn_future_local(async move {
			if let Err(e) = p.clone().load().await {
				p.ctx.error(&e);
			}
		});
	}

	async fn ask_delete(self: Rc<Self>, id: u16) {
		let name = self
			.slot(id)
			.map(|s| s.name)
			.unwrap_or_else(|| default_name(id));
		let ok = confirm(
			&self.root,
			"Delete Macro?",
			&format!(
				"“{name}” is erased from the mouse. Buttons that run it are reset to their default action in every profile."
			),
			"_Delete",
			true,
		)
		.await;
		if !ok {
			return;
		}
		self.root.set_sensitive(false);
		let res = self.ctx.worker.call(move |d| delete_macro(d, id)).await;
		self.root.set_sensitive(true);
		match res {
			Ok(unbound) => {
				if unbound.is_empty() {
					self.ctx.toast(format!("“{name}” deleted"));
				} else {
					self.ctx.toast(format!(
						"“{name}” deleted; reset {} to default",
						unbound.join(", ")
					));
				}
				self.ctx.macro_changed(id, None);
			}
			Err(e) => self.ctx.error(&e),
		}
		self.ctx.invalidate_others();
		self.reload();
	}

	fn open_editor(self: &Rc<Self>, id: u16) {
		let slot = self.slot(id);
		match slot {
			Some(s) if s.empty => self.show_editor(id, None, ""),
			Some(Slot {
				name,
				events: Some(ev),
				..
			}) => self.show_editor(id, Some(&name), &ev.join(" ")),
			_ => {
				let p = self.clone();
				self.root.set_sensitive(false);
				glib::spawn_future_local(async move {
					let res = p.ctx.worker.call(move |d| read_macro(d, id)).await;
					p.root.set_sensitive(true);
					match res {
						Ok(m) if m.size == 0 => p.show_editor(id, None, ""),
						Ok(m) => p.show_editor(id, Some(&m.name), &m.events.join(" ")),
						Err(e) => p.ctx.error(&e),
					}
				});
			}
		}
	}

	fn show_editor(self: &Rc<Self>, id: u16, name: Option<&str>, text: &str) {
		let is_new = name.is_none();
		let initial = Rc::new(EditorState {
			name: name.unwrap_or_default().to_string(),
			tokens: tokens_of(text),
		});
		let dialog = adw::Dialog::new();
		dialog.set_title(name.unwrap_or("New Macro"));
		dialog.set_content_width(560);
		dialog.set_content_height(520);
		dialog.set_can_close(false);

		let header = adw::HeaderBar::new();
		header.set_show_start_title_buttons(false);
		header.set_show_end_title_buttons(false);
		let cancel = gtk::Button::with_label("Cancel");
		let save = gtk::Button::with_label("Save");
		save.add_css_class("suggested-action");
		header.pack_start(&cancel);
		header.pack_end(&save);

		let name_row = adw::EntryRow::new();
		name_row.set_title("Name");
		name_row.set_use_markup(false);
		name_row.set_max_length(NAME_MAX);
		name_row.set_text(&initial.name);
		let name_group = adw::PreferencesGroup::new();
		name_group.add(&name_row);

		let record = gtk::ToggleButton::with_label("Record");
		record.set_tooltip_text(Some("Capture key presses and releases with their timing"));
		let clear = gtk::Button::with_label("Clear");
		clear.set_tooltip_text(Some("Remove all events"));
		let tools = gtk::Box::new(gtk::Orientation::Horizontal, 6);
		let events_label = gtk::Label::new(Some("Events"));
		events_label.add_css_class("heading");
		events_label.set_xalign(0.0);
		events_label.set_hexpand(true);
		tools.append(&events_label);
		tools.append(&record);
		tools.append(&clear);
		tools.append(&help_button());

		let buffer = gtk::TextBuffer::new(None);
		buffer.set_text(text);
		let view = gtk::TextView::with_buffer(&buffer);
		view.set_wrap_mode(gtk::WrapMode::WordChar);
		view.set_monospace(true);
		view.set_top_margin(8);
		view.set_bottom_margin(8);
		view.set_left_margin(8);
		view.set_right_margin(8);
		view.update_property(&[gtk::accessible::Property::Label("Macro Events")]);
		let scroll = gtk::ScrolledWindow::builder()
			.hscrollbar_policy(gtk::PolicyType::Never)
			.child(&view)
			.vexpand(true)
			.build();
		scroll.add_css_class("card");
		scroll.set_overflow(gtk::Overflow::Hidden);
		let status = gtk::Label::new(None);
		status.set_wrap(true);
		status.set_xalign(0.0);
		status.set_selectable(true);
		status.add_css_class("error");
		status.set_visible(false);
		let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
		body.set_margin_top(12);
		body.set_margin_bottom(12);
		body.set_margin_start(12);
		body.set_margin_end(12);
		body.append(&name_group);
		body.append(&tools);
		body.append(&scroll);
		body.append(&status);
		let tv = adw::ToolbarView::new();
		tv.add_top_bar(&header);
		tv.set_content(Some(&body));
		dialog.set_child(Some(&tv));

		{
			let save = save.clone();
			name_row.connect_changed(move |r| {
				let bad = check_name(r.text().trim()).is_err();
				if bad {
					r.add_css_class("error");
				} else {
					r.remove_css_class("error");
				}
				save.set_sensitive(!bad);
			});
		}

		connect_recorder(&dialog, &view, &record, &clear);

		let busy = Rc::new(Cell::new(false));
		let changed = {
			let (name_row, buffer, initial) = (name_row.clone(), buffer.clone(), initial.clone());
			Rc::new(move || {
				name_row.text().trim() != initial.name.trim()
					|| tokens_of(&buffer_text(&buffer)) != initial.tokens
			})
		};
		{
			let changed = changed.clone();
			let record = record.clone();
			let busy = busy.clone();
			dialog.connect_close_attempt(move |d| {
				if busy.get() {
					return;
				}
				record.set_active(false);
				if !changed() {
					d.force_close();
					return;
				}
				let d = d.clone();
				glib::spawn_future_local(async move {
					if confirm(
						&d,
						"Discard Changes?",
						"Your edits to this macro will be lost.",
						"_Discard",
						true,
					)
					.await
					{
						d.force_close();
					}
				});
			});
		}
		{
			let d = dialog.clone();
			cancel.connect_clicked(move |_| {
				d.close();
			});
		}

		let weak = Rc::downgrade(self);
		let d = dialog.clone();
		save.connect_clicked(move |save| {
			let Some(p) = weak.upgrade() else { return };
			if busy.get() {
				return;
			}
			record.set_active(false);
			if !changed() && !is_new {
				d.force_close();
				return;
			}
			let fail = |e: anyhow::Error| {
				status.set_text(&format!("{e:#}"));
				status.set_visible(true);
			};
			let typed = name_row.text().trim().to_string();
			if let Err(e) = check_name(&typed) {
				fail(e);
				return;
			}
			let final_name = if typed.is_empty() {
				default_name(id)
			} else {
				typed
			};
			let tokens = tokens_of(&buffer_text(&buffer));
			let content_changed = is_new || tokens != initial.tokens;
			let encoded = if content_changed {
				match encode_tokens(&tokens) {
					Ok(e) => Some(e),
					Err(e) => {
						fail(e);
						return;
					}
				}
			} else {
				None
			};
			status.set_visible(false);
			busy.set(true);
			save.set_sensitive(false);
			body.set_sensitive(false);
			let held = encoded.as_ref().map(|e| e.held.clone()).unwrap_or_default();
			let data = encoded.map(|e| e.data);
			let (d, status, save, busy, body) = (
				d.clone(),
				status.clone(),
				save.clone(),
				busy.clone(),
				body.clone(),
			);
			glib::spawn_future_local(async move {
				let res = p
					.ctx
					.worker
					.call(move |dev| match data {
						Some(data) => save_macro(dev, id, &data, Some(final_name)).map(|(n, _)| n),
						None => rename_macro(dev, id, &final_name),
					})
					.await;
				busy.set(false);
				save.set_sensitive(true);
				body.set_sensitive(true);
				match res {
					Ok(name) => {
						d.force_close();
						let mut msg = format!("“{name}” saved");
						if !held.is_empty() {
							msg.push_str(&format!("; still held at the end: {}", held.join(", ")));
						}
						p.ctx.toast(msg);
						p.ctx.macro_changed(id, Some(&name));
						p.ctx.invalidate_others();
						p.reload();
					}
					Err(e) => {
						status.set_text(&format!("{e:#}"));
						status.set_visible(true);
					}
				}
			});
		});
		dialog.present(Some(&self.root));
	}
}

impl Page for Macros {
	fn id(&self) -> &'static str {
		"macros"
	}
	fn title(&self) -> &'static str {
		"Macros"
	}
	fn icon(&self) -> &'static str {
		"media-record-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}

	fn supported(&self, info: &DevInfo) -> bool {
		info.macros
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let slots = self
				.ctx
				.worker
				.call(|d| {
					Ok(list_slots(d)?
						.into_iter()
						.map(|s| {
							let events = if s.empty {
								Some(Vec::new())
							} else {
								read_macro(d, s.id).ok().map(|m| m.events)
							};
							Slot {
								id: s.id,
								name: s.name,
								size: s.size,
								empty: s.empty,
								events,
							}
						})
						.collect::<Vec<_>>())
				})
				.await?;
			self.fill(&slots);
			Ok(())
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn recorder_tokens_parse() {
		let mut r = Recorder::default();
		let mut toks = Vec::new();
		toks.extend(r.event(0xE0, true, 1000));
		toks.extend(r.event(6, true, 1020));
		toks.extend(r.event(6, true, 1050));
		toks.extend(r.event(6, false, 1100));
		toks.extend(r.event(0xE0, false, 1100));
		toks.extend(r.event(4, false, 1200));
		assert_eq!(toks, vec!["+lctrl", "20ms", "+c", "80ms", "-c", "-lctrl"]);
		let enc = encode_tokens(&toks).unwrap();
		assert!(enc.held.is_empty());
		assert_eq!(enc.tokens, toks);
	}

	#[test]
	fn record_token_names() {
		assert_eq!(record_token(0xE7, true), "+rwin");
		assert_eq!(record_token(44, false), "-space");
		assert_eq!(record_token(104, true), "+f13");
	}

	fn slot(empty: bool, events: Option<&[&str]>) -> Slot {
		Slot {
			id: 1,
			name: "Copy".into(),
			size: 12,
			empty,
			events: events.map(|e| e.iter().map(|s| s.to_string()).collect()),
		}
	}

	#[test]
	fn slot_summaries() {
		assert_eq!(summary(&slot(true, Some(&[]))), "Not set");
		assert_eq!(slot_title(&slot(true, Some(&[]))), "Empty Slot");
		assert_eq!(slot_title(&slot(false, None)), "Copy");
		assert_eq!(
			summary(&slot(
				false,
				Some(&["+lctrl", "20ms", "press:c", "1.2s", "-lctrl"])
			)),
			"4 events · 1.2\u{202F}s"
		);
		assert_eq!(
			summary(&slot(false, Some(&["press:a"]))),
			"2 events · 0\u{202F}ms"
		);
		assert_eq!(
			summary(&slot(false, Some(&["+a"]))),
			"1 event · 0\u{202F}ms"
		);
		assert_eq!(summary(&slot(false, None)), "12\u{202F}bytes");
		let mut one = slot(false, None);
		one.size = 1;
		assert_eq!(summary(&one), "1\u{202F}byte");
		assert_eq!(fmt_duration(2000), "2\u{202F}s");
		assert_eq!(fmt_duration(350), "350\u{202F}ms");
	}
}
