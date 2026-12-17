use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use anyhow::Result;
use gtk::glib;

use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::update::{decide, Decision, Installed, PlanData};

const INSTALL_CMD: &str = "wl-mouse update";
const CHECK_TITLE: &str = "Check for Updates";

pub struct Firmware {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	installed: adw::PreferencesGroup,
	mouse_fw: adw::ActionRow,
	dongle_fw: adw::ActionRow,
	main_chip: adw::ActionRow,
	second_chip: adw::ActionRow,
	updates: adw::PreferencesGroup,
	check: adw::ButtonRow,
	reset: adw::ButtonRow,
	plan_rows: RefCell<Vec<gtk::Widget>>,
	plan_path: RefCell<Option<String>>,
}

fn decision_text(d: Decision) -> &'static str {
	match d {
		Decision::Update => "Update available",
		Decision::UpToDate => "Up to date",
		Decision::Downgrade => "Installed firmware is newer",
		Decision::Unknown => "Installed version unknown",
		Decision::Resume => "Resume an interrupted update",
	}
}

fn chip_name(mcu: usize) -> &'static str {
	match mcu {
		0 => "Main Chip",
		_ => "Secondary Chip",
	}
}

fn kind_title(label: &str) -> String {
	let mut c = label.chars();
	match c.next() {
		Some(f) => f.to_uppercase().chain(c).collect(),
		None => String::new(),
	}
}

fn version_change(current: &Option<String>, new: &str) -> String {
	format!("{} → {new}", or_unknown(current.clone()))
}

fn plain_row(title: &str, subtitle: &str) -> adw::ActionRow {
	let row = info_row(title);
	row.set_subtitle(subtitle);
	row
}

fn decision_label(d: Decision) -> gtk::Label {
	let l = gtk::Label::new(Some(decision_text(d)));
	l.add_css_class("caption");
	l.add_css_class(if d == Decision::Update {
		"accent"
	} else {
		"dimmed"
	});
	l.set_valign(gtk::Align::Center);
	l
}

impl Firmware {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let mouse_fw = info_row("Mouse Firmware");
		let dongle_fw = info_row("Dongle Firmware");
		let main_chip = info_row("Main Chip");
		let second_chip = info_row("Secondary Chip");
		let installed = group("Installed", None);
		for r in [&mouse_fw, &dongle_fw, &main_chip, &second_chip] {
			installed.add(r);
		}

		let updates = group(
			"Updates",
			Some("Downloads the latest firmware and verifies its checksum; nothing is written to the device"),
		);
		let check = button_row(CHECK_TITLE, None);
		check.set_start_icon_name(Some("view-refresh-symbolic"));
		updates.add(&check);

		let install = group("Install", None);
		let install_row = adw::ActionRow::new();
		install_row.set_title("Install from Terminal");
		install_row.set_use_markup(true);
		install_row.set_subtitle(&format!("<tt>{INSTALL_CMD}</tt>"));
		install_row.set_subtitle_selectable(true);
		let copy = icon_button("edit-copy-symbolic", "Copy Command", "Copy Install Command");
		install_row.add_suffix(&copy);
		install_row.set_activatable_widget(Some(&copy));
		install.add(&install_row);

		let danger = group("Danger Zone", None);
		let reset = button_row("Factory Reset…", Some("destructive-action"));
		danger.add(&reset);

		let root = page_with_groups(&[&installed, &updates, &install, &danger]);
		let page = Rc::new(Self {
			ctx,
			root,
			installed,
			mouse_fw,
			dongle_fw,
			main_chip,
			second_chip,
			updates,
			check: check.clone(),
			reset: reset.clone(),
			plan_rows: RefCell::new(Vec::new()),
			plan_path: RefCell::new(None),
		});

		{
			let ctx = page.ctx.clone();
			copy.connect_clicked(move |b| {
				b.clipboard().set_text(INSTALL_CMD);
				ctx.toast("Command copied");
			});
		}
		{
			let p = Rc::downgrade(&page);
			check.connect_activated(move |_| {
				if let Some(p) = p.upgrade() {
					glib::spawn_future_local(async move { p.check_updates().await });
				}
			});
		}
		{
			let p = Rc::downgrade(&page);
			reset.connect_activated(move |_| {
				if let Some(p) = p.upgrade() {
					glib::spawn_future_local(async move { p.confirm_reset().await });
				}
			});
		}
		page
	}

	fn clear_plan(&self) {
		for w in self.plan_rows.borrow_mut().drain(..) {
			self.updates.remove(&w);
		}
	}

	fn add_plan_row(&self, w: impl IsA<gtk::Widget>) {
		let w = w.upcast::<gtk::Widget>();
		self.updates.add(&w);
		self.plan_rows.borrow_mut().push(w);
	}

	fn show_plan(&self, plan: &PlanData) {
		self.clear_plan();
		let details = adw::ExpanderRow::new();
		details.set_title("Details");
		details.add_row(&plain_row(
			"Target",
			&format!("{} · {}", plan.model, kind_title(plan.target.label())),
		));
		details.add_row(&plain_row("Available Version", &plan.new_version));
		for f in &plan.mcus {
			let current = match f.mcu {
				0 => &plan.current.mcu0,
				_ => &plan.current.mcu1,
			};
			let decision = if plan.in_bootloader {
				Decision::Resume
			} else {
				decide(current.as_deref(), &f.version)
			};
			let name = chip_name(f.mcu);
			let row = plain_row(name, &version_change(current, &f.version));
			row.add_suffix(&decision_label(decision));
			if !f.pinned {
				let warn = gtk::Image::from_icon_name("dialog-warning-symbolic");
				let msg = "This file is not in the list of known firmware files";
				warn.set_tooltip_text(Some(msg));
				warn.update_property(&[gtk::accessible::Property::Label(msg)]);
				warn.add_css_class("warning");
				row.add_suffix(&warn);
			}
			self.add_plan_row(row);
			for (t, s) in [
				(format!("{name} File"), f.file.clone()),
				(format!("{name} SHA-256"), f.sha256.clone()),
				(
					format!("{name} Checksum"),
					if f.pinned {
						"Known file".to_string()
					} else {
						"Not in the built-in list of known files".to_string()
					},
				),
				(
					format!("{name} Size"),
					format!("{}, {}-byte channel", fmt_unit(f.len, "bytes"), f.channel),
				),
			] {
				details.add_row(&plain_row(&t, &s));
			}
		}
		self.add_plan_row(details);
	}

	fn set_checking(&self, checking: bool) {
		self.check.set_sensitive(!checking);
		self.check
			.set_title(if checking { "Checking…" } else { CHECK_TITLE });
	}

	async fn check_updates(self: Rc<Self>) {
		self.set_checking(true);
		self.clear_plan();
		let res = self.ctx.worker.call(crate::update::plan_only).await;
		self.set_checking(false);
		match res {
			Ok(plan) => {
				self.show_plan(&plan);
				*self.plan_path.borrow_mut() = self.ctx.info().map(|i| i.path);
			}
			Err(e) => {
				self.add_plan_row(plain_row("Check Failed", &format!("{e:#}")));
				self.ctx.error_toast("Could not check for updates");
			}
		}
	}

	async fn confirm_reset(self: Rc<Self>) {
		let name = self
			.ctx
			.info()
			.map(|i| i.model_name())
			.unwrap_or_else(|| "the mouse".into());
		let ok = confirm(
			&self.root,
			&format!("Factory Reset {name}?"),
			"All profiles and settings on the device are reset to their defaults. Unsaved changes in this window are discarded. This cannot be undone.",
			"_Reset",
			true,
		)
		.await;
		if ok {
			self.factory_reset().await;
		}
	}

	async fn factory_reset(self: Rc<Self>) {
		self.root.set_sensitive(false);
		let res = self.ctx.worker.call(|d| d.factory_reset()).await;
		self.root.set_sensitive(true);
		match res {
			Ok(()) => {
				self.ctx.toast("Factory reset sent");
				self.ctx.request_reopen();
			}
			Err(e) => self.ctx.error(&e),
		}
	}

	fn show_installed(&self, inst: Result<Installed>) {
		match inst {
			Ok(i) => {
				self.installed.set_description(Some(&format!(
					"Chip versions of the {} {}",
					i.model,
					i.kind.label()
				)));
				self.main_chip.set_visible(true);
				self.main_chip
					.set_subtitle(&or_unknown(i.versions.mcu0.clone()));
				self.second_chip.set_visible(i.two_mcus);
				self.second_chip
					.set_subtitle(&or_unknown(i.versions.mcu1.clone()));
			}
			Err(e) => {
				self.installed
					.set_description(Some(&format!("Could not read chip versions: {e:#}")));
				self.main_chip.set_visible(false);
				self.second_chip.set_visible(false);
			}
		}
	}
}

impl Page for Firmware {
	fn id(&self) -> &'static str {
		"firmware"
	}
	fn title(&self) -> &'static str {
		"Firmware"
	}
	fn icon(&self) -> &'static str {
		"system-software-install-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}
	fn needs_mouse(&self) -> bool {
		false
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let mut info = self.ctx.worker.info().await?;
			self.mouse_fw.set_subtitle(&match &info.firmware {
				None if !info.mouse_online => "Mouse not connected".to_string(),
				v => or_unknown(v.clone()),
			});
			self.dongle_fw.set_visible(!info.is_wired());
			self.dongle_fw
				.set_subtitle(&or_unknown(info.dongle_firmware.clone()));
			self.reset.set_sensitive(info.mouse_online);
			if self.plan_path.borrow().as_deref() != Some(info.path.as_str()) {
				self.clear_plan();
				*self.plan_path.borrow_mut() = None;
			}
			let inst = self
				.ctx
				.worker
				.call(|d| Ok(crate::update::installed_versions(d)))
				.await?;
			self.show_installed(inst);
			info.keep_battery(self.ctx.info.borrow().as_ref());
			self.ctx.info.replace(Some(info));
			Ok(())
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn decision_texts() {
		assert_eq!(decision_text(Decision::Update), "Update available");
		assert_eq!(decision_text(Decision::UpToDate), "Up to date");
	}

	#[test]
	fn chip_labels() {
		assert_eq!(chip_name(0), "Main Chip");
		assert_eq!(chip_name(1), "Secondary Chip");
		assert_eq!(kind_title("8K dongle"), "8K dongle");
		assert_eq!(kind_title("mouse"), "Mouse");
		assert_eq!(version_change(&None, "0.1.3"), "Unknown → 0.1.3");
		assert_eq!(
			version_change(&Some("0.1.2".into()), "0.1.3"),
			"0.1.2 → 0.1.3"
		);
	}
}
