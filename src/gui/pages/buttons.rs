use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use anyhow::{bail, Result};
use gtk::glib;

use super::button_editor::Editor;
use super::gated_toggle;
use crate::buttons::api::{
	btn_label, check_left_click, describe, left_clicks, read_mappings, write_mappings, Action, Btn,
	DONGLE_BUTTONS, MOUSE_BUTTONS,
};
use crate::device::Device;
use crate::extras::{set_toggle, COMBINE};
use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::protocol::is_unsupported;

const GUARD_TEXT: &str = "At least one button must be Left Click";

fn read_combine(d: &Device, gate: Option<bool>, p: u8) -> Result<Option<bool>> {
	match gated_toggle(d, COMBINE, gate, p) {
		Err(e) if is_unsupported(&e) => Ok(None),
		res => res,
	}
}

fn drop_macro(btns: &[Btn], loaded: &mut [Option<Action>], staged: &mut [Option<Action>], id: u16) {
	let runs = |a: &Option<Action>| a.as_ref().and_then(Action::macro_id) == Some(id);
	for ((btn, l), s) in btns.iter().zip(loaded).zip(staged) {
		if runs(l) {
			*l = Some(btn.default_action());
		}
		if runs(s) {
			s.clone_from(l);
		}
	}
}

#[derive(Clone, Debug, PartialEq)]
struct State {
	actions: Vec<Option<Action>>,
	combine: Option<bool>,
}

struct BtnRow {
	btn: Btn,
	row: adw::ActionRow,
	dot: gtk::Label,
}

pub struct Buttons {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	guard: adw::PreferencesGroup,
	mouse: adw::PreferencesGroup,
	dongle: adw::PreferencesGroup,
	options: adw::PreferencesGroup,
	combine: adw::SwitchRow,
	rows: Vec<BtnRow>,
	staged: RefCell<Vec<Option<Action>>>,
	combine_supported: Cell<bool>,
	macro_names: RefCell<Vec<String>>,
	loaded: Snapshot<State>,
}

fn btn_row(btn: Btn) -> BtnRow {
	let row = adw::ActionRow::new();
	row.set_title(btn_label(btn));
	row.set_use_markup(false);
	row.set_activatable(true);
	let dot = dirty_dot();
	dot.set_visible(false);
	dot.set_valign(gtk::Align::Center);
	row.add_suffix(&dot);
	let arrow = gtk::Image::builder()
		.icon_name("go-next-symbolic")
		.accessible_role(gtk::AccessibleRole::Presentation)
		.build();
	row.add_suffix(&arrow);
	BtnRow { btn, row, dot }
}

impl Buttons {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let guard_row = adw::ActionRow::new();
		guard_row.set_title(GUARD_TEXT);
		guard_row.set_use_markup(false);
		guard_row.add_css_class("error");
		guard_row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
		guard_row.update_property(&[gtk::accessible::Property::Description(
			"Apply is refused until a mouse button is set to Left Click",
		)]);
		let guard = adw::PreferencesGroup::new();
		guard.add(&guard_row);
		guard.set_visible(false);
		let mouse = group("Mouse Buttons", None);
		let dongle = group("Dongle Buttons", None);
		dongle.set_visible(false);
		let mut rows = Vec::new();
		for b in MOUSE_BUTTONS {
			let r = btn_row(b);
			mouse.add(&r.row);
			rows.push(r);
		}
		for b in DONGLE_BUTTONS {
			let r = btn_row(b);
			dongle.add(&r.row);
			rows.push(r);
		}
		let combine = switch_row("Button Combination", Some("Allow chorded button shortcuts"));
		let options = group("Options", None);
		options.add(&combine);
		options.set_visible(false);
		let reset = button_row("Reset All Buttons…", Some("destructive-action"));
		let reset_group = adw::PreferencesGroup::new();
		reset_group.add(&reset);
		let root = page_with_groups(&[&guard, &mouse, &dongle, &options, &reset_group]);
		let n = rows.len();
		let page = Rc::new(Self {
			ctx: ctx.clone(),
			root,
			guard,
			mouse,
			dongle,
			options,
			combine,
			rows,
			staged: RefCell::new(vec![None; n]),
			combine_supported: Cell::new(false),
			macro_names: RefCell::new(Vec::new()),
			loaded: Snapshot::new(),
		});
		notify_on_change(&ctx, [page.combine.upcast_ref::<glib::Object>()]);
		for (i, r) in page.rows.iter().enumerate() {
			let p = Rc::downgrade(&page);
			r.row.connect_activated(move |_| {
				if let Some(p) = p.upgrade() {
					p.open_editor(i);
				}
			});
		}
		let p = Rc::downgrade(&page);
		reset.connect_activated(move |_| {
			if let Some(p) = p.upgrade() {
				let pg = p.clone();
				p.ctx.spawn(async move { pg.confirm_reset().await });
			}
		});
		page
	}

	async fn confirm_reset(self: Rc<Self>) {
		let ok = confirm(
			&self.root,
			"Reset All Buttons?",
			&format!(
				"All buttons of profile {} return to their default actions when you apply the changes.",
				self.ctx.profile()
			),
			"_Reset",
			true,
		)
		.await;
		if !ok {
			return;
		}
		{
			let mut staged = self.staged.borrow_mut();
			for (r, a) in self.rows.iter().zip(staged.iter_mut()) {
				if a.is_some() {
					*a = Some(r.btn.default_action());
				}
			}
		}
		self.refresh();
		self.ctx.dirty_changed();
	}

	fn open_editor(self: &Rc<Self>, idx: usize) {
		let Some(info) = self.ctx.info() else { return };
		let Some(action) = self.staged.borrow().get(idx).cloned().flatten() else {
			return;
		};
		let btn = self.rows[idx].btn;
		let profile = self.ctx.profile();
		let editor = Editor::new(&info, &self.macro_names.borrow(), &action);
		editor.set_action(&action);

		let dialog = adw::Dialog::new();
		dialog.set_title(btn_label(btn));
		dialog.set_content_width(420);
		let header = adw::HeaderBar::new();
		header.set_show_start_title_buttons(false);
		header.set_show_end_title_buttons(false);
		let cancel = gtk::Button::with_mnemonic("_Cancel");
		let done = gtk::Button::with_mnemonic("_Done");
		done.add_css_class("suggested-action");
		header.pack_start(&cancel);
		header.pack_end(&done);
		let restore = gtk::Button::with_mnemonic("_Restore Default");
		restore.add_css_class("flat");
		restore.set_halign(gtk::Align::Center);
		let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
		body.set_margin_top(12);
		body.set_margin_bottom(24);
		body.set_margin_start(12);
		body.set_margin_end(12);
		body.append(&editor.group);
		body.append(&restore);
		let clamp = adw::Clamp::new();
		clamp.set_child(Some(&body));
		let scroll = gtk::ScrolledWindow::builder()
			.hscrollbar_policy(gtk::PolicyType::Never)
			.propagate_natural_height(true)
			.child(&clamp)
			.build();
		let tv = adw::ToolbarView::new();
		tv.add_top_bar(&header);
		tv.set_content(Some(&scroll));
		dialog.set_child(Some(&tv));
		dialog.set_default_widget(Some(&done));

		{
			let done = done.clone();
			*editor.on_change.borrow_mut() = Some(Rc::new(move |ok| done.set_sensitive(ok)));
		}
		editor.refresh();
		{
			let d = dialog.clone();
			cancel.connect_clicked(move |_| {
				d.close();
			});
		}
		{
			let e = editor.clone();
			restore.connect_clicked(move |_| e.set_action(&btn.default_action()));
		}
		{
			let p = Rc::downgrade(self);
			let d = dialog.clone();
			let e = editor.clone();
			done.connect_clicked(move |_| {
				let Some(p) = p.upgrade() else { return };
				let Ok(a) = e.current() else { return };
				if p.ctx.profile() != profile {
					d.close();
					p.ctx.error_toast(format!(
						"The mouse switched away from profile {profile}; the button was not changed"
					));
					return;
				}
				if let Some(slot) = p.staged.borrow_mut().get_mut(idx) {
					*slot = Some(a);
				}
				p.refresh();
				p.ctx.dirty_changed();
				d.close();
			});
		}
		{
			let e = editor.clone();
			dialog.connect_closed(move |_| {
				e.on_change.replace(None);
			});
		}
		dialog.present(Some(&self.root));
	}

	fn staged_actions(&self) -> Vec<(Btn, Action)> {
		self.rows
			.iter()
			.zip(self.staged.borrow().iter())
			.filter_map(|(r, a)| a.clone().map(|a| (r.btn, a)))
			.collect()
	}

	fn refresh(&self) {
		let loaded = self.loaded.get();
		let staged = self.staged.borrow();
		for (i, (r, a)) in self.rows.iter().zip(staged.iter()).enumerate() {
			r.row.set_visible(a.is_some());
			let Some(a) = a else { continue };
			r.row.set_subtitle(&describe(a));
			let changed = loaded
				.as_ref()
				.and_then(|l| l.actions.get(i))
				.is_some_and(|l| l.as_ref() != Some(a));
			r.dot.set_visible(changed);
		}
		drop(staged);
		let list = self.staged_actions();
		let has_mouse = list.iter().any(|(b, _)| !b.is_dongle());
		self.guard.set_visible(has_mouse && left_clicks(&list) == 0);
		self.dongle
			.set_visible(list.iter().any(|(b, _)| b.is_dongle()));
	}

	fn current(&self) -> State {
		State {
			actions: self.staged.borrow().clone(),
			combine: self
				.combine_supported
				.get()
				.then(|| self.combine.is_active()),
		}
	}
}

impl Page for Buttons {
	fn id(&self) -> &'static str {
		"buttons"
	}
	fn title(&self) -> &'static str {
		"Buttons"
	}
	fn icon(&self) -> &'static str {
		"preferences-desktop-keyboard-shortcuts-symbolic"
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
			let gate = info.model.as_ref().map(|m| m.combine_key());
			let macros = info.macros;
			let (maps, names, combine) = self
				.ctx
				.worker
				.call(move |d| {
					let maps = read_mappings(d, p)?;
					let names: Vec<String> = macros
						.then(|| crate::macros::list_slots(d).ok())
						.flatten()
						.map(|l| {
							l.into_iter()
								.map(|s| if s.empty { String::new() } else { s.name })
								.collect()
						})
						.unwrap_or_default();
					let combine = read_combine(d, gate, p)?;
					Ok((maps, names, combine))
				})
				.await?;
			let actions: Vec<Option<Action>> = self
				.rows
				.iter()
				.map(|r| {
					maps.iter()
						.find(|(b, _)| *b == r.btn)
						.map(|(_, a)| a.clone())
				})
				.collect();
			self.mouse
				.set_description(Some(&self.ctx.saved_in_profile_caption()));
			*self.macro_names.borrow_mut() = names;
			*self.staged.borrow_mut() = actions;
			self.combine_supported.set(combine.is_some());
			self.combine.set_active(combine.unwrap_or(false));
			self.options.set_visible(combine.is_some());
			self.loaded.set(self.current());
			self.refresh();
			Ok(())
		})
	}

	fn dirty(&self) -> bool {
		self.loaded.differs(&self.current())
	}

	fn macro_changed(&self, id: u16, name: Option<&str>) {
		if let Some(slot) = self
			.macro_names
			.borrow_mut()
			.get_mut((id as usize).saturating_sub(1))
		{
			*slot = name.unwrap_or_default().to_string();
		}
		if name.is_some() {
			return;
		}
		let Some(mut loaded) = self.loaded.get() else {
			return;
		};
		let btns: Vec<Btn> = self.rows.iter().map(|r| r.btn).collect();
		drop_macro(
			&btns,
			&mut loaded.actions,
			&mut self.staged.borrow_mut(),
			id,
		);
		self.loaded.set(loaded);
		self.refresh();
		self.ctx.dirty_changed();
	}

	fn apply(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let Some(old) = self.loaded.get() else {
				return Ok(());
			};
			let new = self.current();
			let list = self.staged_actions();
			let changes: Vec<(Btn, Action)> = self
				.rows
				.iter()
				.zip(new.actions.iter().zip(old.actions.iter()))
				.filter_map(|(r, (n, o))| match n {
					Some(a) if n != o => Some((r.btn, a.clone())),
					_ => None,
				})
				.collect();
			if changes.iter().any(|(b, _)| !b.is_dongle()) {
				check_left_click(&list)?;
			}
			let combine = new.combine.filter(|_| new.combine != old.combine);
			if changes.is_empty() && combine.is_none() {
				return Ok(());
			}
			let p = self.ctx.profile();
			self.ctx
				.worker
				.call(move |d| {
					if !changes.is_empty() {
						write_mappings(d, p, &changes)?;
					}
					if let Some(on) = combine {
						set_toggle(d, COMBINE, p, on)?;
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
	use crate::buttons::api::MacroMode;

	#[test]
	fn deleted_macro_is_dropped_from_staged_and_loaded() {
		let mac = |id| {
			Some(Action::Macro {
				id,
				mode: MacroMode::Times(1),
			})
		};
		let btns = [Btn::Left, Btn::Right, Btn::Middle, Btn::Back];
		let left = Some(Btn::Left.default_action());
		let right = Some(Btn::Right.default_action());
		let mut loaded = vec![left.clone(), right.clone(), mac(2), mac(2)];
		let mut staged = vec![right.clone(), mac(2), mac(2), mac(3)];
		drop_macro(&btns, &mut loaded, &mut staged, 2);
		let middle = Some(Btn::Middle.default_action());
		let back = Some(Btn::Back.default_action());
		assert_eq!(loaded, [left, right.clone(), middle.clone(), back]);
		assert_eq!(staged, [right.clone(), right, middle, mac(3)]);
	}
}
