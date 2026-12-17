use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use anyhow::{anyhow, bail, Result};
use gtk::{gio, glib};

use crate::extras::{
	build_reset_profile, build_set_profile_name, encode_profile_name, read_profile_name,
	PROFILE_NAME_MAX_CHARS,
};
use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;

pub struct ProfilesPage {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	names_group: adw::PreferencesGroup,
	rows: RefCell<Vec<adw::EntryRow>>,
	loaded: Snapshot<Vec<String>>,
}

fn name_error(name: &str) -> Option<String> {
	encode_profile_name(name).err().map(|e| e.to_string())
}

fn profile_menu() -> gio::Menu {
	let menu = gio::Menu::new();
	menu.append(Some("Set as Active"), Some("profile.activate"));
	menu.append(Some("Reset to Defaults…"), Some("profile.reset"));
	menu
}

fn limit_length(row: &adw::EntryRow) {
	if let Some(text) = row.delegate().and_then(|d| d.downcast::<gtk::Text>().ok()) {
		text.set_max_length(PROFILE_NAME_MAX_CHARS as i32);
	}
}

fn show_name_error(row: &adw::EntryRow) {
	match name_error(&row.text()) {
		Some(e) => {
			row.add_css_class("error");
			row.set_tooltip_text(Some(&e));
		}
		None => {
			row.remove_css_class("error");
			row.set_tooltip_text(None);
		}
	}
}

impl ProfilesPage {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let names_group = group(
			"Profiles",
			Some(&format!(
				"Names are stored on the mouse, up to {PROFILE_NAME_MAX_CHARS} characters"
			)),
		);
		let root = page_with_groups(&[&names_group]);
		Rc::new(Self {
			ctx,
			root,
			names_group,
			rows: RefCell::new(Vec::new()),
			loaded: Snapshot::new(),
		})
	}

	fn current(&self) -> Vec<String> {
		self.rows
			.borrow()
			.iter()
			.map(|r| r.text().to_string())
			.collect()
	}

	fn row_actions(self: &Rc<Self>, p: u8, active: bool) -> gio::SimpleActionGroup {
		let actions = gio::SimpleActionGroup::new();
		let activate = gio::SimpleAction::new("activate", None);
		activate.set_enabled(!active);
		{
			let c = self.ctx.clone();
			activate.connect_activate(move |_, _| c.switch_profile(p));
		}
		let reset = gio::SimpleAction::new("reset", None);
		{
			let pg = self.clone();
			reset.connect_activate(move |_, _| {
				let pg = pg.clone();
				glib::spawn_future_local(async move { pg.confirm_reset(p).await });
			});
		}
		actions.add_action(&activate);
		actions.add_action(&reset);
		actions
	}

	fn build_row(self: &Rc<Self>, p: u8, name: &str, active: bool) -> adw::EntryRow {
		let row = adw::EntryRow::new();
		row.set_title(&format!("Profile {p}"));
		limit_length(&row);
		row.set_text(name);
		if active {
			let caption = gtk::Label::new(Some("Active"));
			caption.add_css_class("caption");
			caption.add_css_class("accent");
			caption.set_valign(gtk::Align::Center);
			row.add_suffix(&caption);
		}
		let menu = gtk::MenuButton::new();
		menu.set_icon_name("view-more-symbolic");
		menu.set_menu_model(Some(&profile_menu()));
		menu.add_css_class("flat");
		menu.set_valign(gtk::Align::Center);
		menu.set_tooltip_text(Some("More Options"));
		menu.update_property(&[gtk::accessible::Property::Label(&format!(
			"Profile {p} Options"
		))]);
		row.add_suffix(&menu);
		row.insert_action_group("profile", Some(&self.row_actions(p, active)));
		let c = self.ctx.clone();
		row.connect_changed(move |r| {
			show_name_error(r);
			c.dirty_changed();
		});
		row
	}

	fn rebuild_rows(self: &Rc<Self>, names: &[String], active: u8) {
		let mut rows = self.rows.borrow_mut();
		for r in rows.drain(..) {
			self.names_group.remove(&r);
		}
		for (i, name) in names.iter().enumerate() {
			let p = i as u8 + 1;
			let row = self.build_row(p, name, p == active);
			self.names_group.add(&row);
			rows.push(row);
		}
	}

	async fn confirm_reset(self: Rc<Self>, p: u8) {
		let ok = confirm(
			&self.root,
			&format!("Reset Profile {p}?"),
			"All settings of this profile, including DPI, buttons and lighting, are restored to the factory defaults. This cannot be undone.",
			"_Reset",
			true,
		)
		.await;
		if ok {
			self.reset_profile(p).await;
		}
	}

	async fn reset_profile(self: Rc<Self>, p: u8) {
		self.root.set_sensitive(false);
		let res = self
			.ctx
			.worker
			.call(move |d| {
				d.query(&build_reset_profile(p))?;
				read_profile_name(d, p)
			})
			.await;
		self.root.set_sensitive(true);
		match res {
			Ok(name) => {
				self.ctx.invalidate_others();
				let idx = p as usize - 1;
				if let Some(row) = self.rows.borrow().get(idx) {
					row.set_text(&name);
				}
				if let Some(mut l) = self.loaded.get() {
					if let Some(n) = l.get_mut(idx) {
						*n = name;
					}
					self.loaded.set(l);
				}
				self.ctx.dirty_changed();
				self.ctx.toast(format!("Profile {p} reset to defaults"));
			}
			Err(e) => self.ctx.error(&e),
		}
	}
}

impl Page for ProfilesPage {
	fn id(&self) -> &'static str {
		"profiles"
	}
	fn title(&self) -> &'static str {
		"Profiles"
	}
	fn icon(&self) -> &'static str {
		"view-list-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let names = self
				.ctx
				.worker
				.call(move |d| {
					let count = d.profile_count()?;
					(1..=count)
						.map(|i| read_profile_name(d, i))
						.collect::<Result<Vec<_>>>()
				})
				.await?;
			self.rebuild_rows(&names, self.ctx.profile());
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
			if new.len() != old.len() {
				bail!("the profile list changed; reload and try again");
			}
			let mut renames = Vec::new();
			for (i, name) in new.iter().enumerate() {
				if old.get(i) == Some(name) {
					continue;
				}
				let gbk =
					encode_profile_name(name).map_err(|e| anyhow!("profile {}: {e}", i + 1))?;
				renames.push((i as u8 + 1, gbk));
			}
			if renames.is_empty() {
				return Ok(());
			}
			let res = self
				.ctx
				.worker
				.call(move |d| {
					for (profile, gbk) in &renames {
						d.query(&build_set_profile_name(*profile, gbk))?;
					}
					Ok(())
				})
				.await;
			self.ctx.invalidate_others();
			res
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn name_validation_matches_cli() {
		assert!(name_error("FPS").is_none());
		assert!(name_error("").is_none());
		assert!(name_error("游戏").is_none());
		assert!(name_error(&"a".repeat(26)).is_some());
		assert!(name_error("\u{1F600}").is_some());
	}
}
