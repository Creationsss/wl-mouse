use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use anyhow::{bail, Result};
use gtk::{gio, glib};

use crate::gui::page::{Ctx, LocalFuture, Page};
use crate::gui::widgets::*;
use crate::gui::worker::DevInfo;
use crate::screen::{
	delete_images, kind_for_model, load_images, read_state, send_images, write_default, write_mic,
	write_state, write_touch_link, ScreenKind, ScreenState,
};

const RECT_DEFAULTS: [(u8, &str); 3] = [(1, "Mouse Stats"), (2, "USB Monitor"), (3, "Media")];
const ROUND_DEFAULTS: [(u8, &str); 2] = [(0, "Off"), (1, "On")];

#[derive(Clone, Debug, PartialEq)]
struct Settings {
	screen: bool,
	default: u8,
	touch: Option<bool>,
	mic: Option<bool>,
}

pub struct Screen {
	ctx: Rc<Ctx>,
	root: adw::PreferencesPage,
	display: adw::PreferencesGroup,
	screen: adw::SwitchRow,
	default: adw::ComboRow,
	touch: adw::SwitchRow,
	mic: adw::SwitchRow,
	images: adw::PreferencesGroup,
	upload: adw::ButtonRow,
	progress_row: adw::ActionRow,
	progress: gtk::ProgressBar,
	delete: adw::ButtonRow,
	codes: RefCell<Vec<u8>>,
	loaded: Snapshot<Settings>,
	working: Cell<bool>,
	busy: Cell<bool>,
}

fn default_items(rect: bool, code: u8) -> Vec<(u8, String)> {
	let base: &[(u8, &str)] = if rect {
		&RECT_DEFAULTS
	} else {
		&ROUND_DEFAULTS
	};
	let mut items: Vec<(u8, String)> = base.iter().map(|&(c, s)| (c, s.to_string())).collect();
	if !items.iter().any(|(c, _)| *c == code) {
		items.push((code, format!("Unknown ({code})")));
	}
	items
}

fn plural(n: usize, one: &str, many: &str) -> String {
	if n == 1 {
		format!("{n} {one}")
	} else {
		format!("{n} {many}")
	}
}

fn formats_text(kind: Option<ScreenKind>) -> String {
	match kind {
		Some(ScreenKind::Rect { w, h }) => format!(
			"PNG, JPEG or GIF of exactly {w}×{h}, up to {} in total; the first image is the main one",
			fmt_unit(ScreenKind::Rect { w, h }.limit_kb() / 1024, "MB")
		),
		Some(ScreenKind::Round { w, h }) => format!(
			"{w}×{h} BMP or PPM, raw big-endian RGB565 ({}) or 224×224 GIF, up to {} in total; \
			 the first image is the main one",
			fmt_unit(w as usize * h as usize * 2, "bytes"),
			fmt_unit(ScreenKind::Round { w, h }.limit_kb(), "KB"),
		),
		None => "Unknown model: the image format is not known".into(),
	}
}

fn upload_heading(count: usize) -> String {
	if count == 1 {
		"Upload Image?".into()
	} else {
		format!("Upload {count} Images?")
	}
}

fn progress_text(current: usize, count: usize) -> String {
	format!("Image {} of {count}", (current + 1).min(count))
}

fn file_filter(kind: ScreenKind) -> gtk::FileFilter {
	let f = gtk::FileFilter::new();
	f.set_name(Some("Supported Images"));
	let exts: &[&str] = match kind {
		ScreenKind::Rect { .. } => &["png", "jpg", "jpeg", "gif"],
		ScreenKind::Round { .. } => &["bmp", "ppm", "gif", "raw", "rgb565", "bin"],
	};
	for e in exts {
		f.add_suffix(e);
	}
	f
}

fn overall_permille(image: usize, packet: usize, packets: usize, images: usize) -> u32 {
	if images == 0 || packets == 0 {
		return 0;
	}
	((image * 1000 + packet * 1000 / packets) / images).min(1000) as u32
}

impl Screen {
	pub fn new(ctx: Rc<Ctx>) -> Rc<dyn Page> {
		let screen = switch_row("Display On", None);
		let default = combo_row("Default Screen", None, &[]);
		let touch = switch_row(
			"Double-Tap Link",
			Some("Double-tap the screen to switch views"),
		);
		let mic = switch_row("Microphone", Some("Dongle microphone"));
		let display = group("Display", None);
		display.add(&screen);
		display.add(&default);
		display.add(&touch);
		display.add(&mic);

		let upload = button_row("Upload Images…", None);
		upload.set_start_icon_name(Some("document-send-symbolic"));

		let progress_row = adw::ActionRow::new();
		progress_row.set_title("Uploading");
		let progress = gtk::ProgressBar::new();
		progress.set_valign(gtk::Align::Center);
		progress.set_hexpand(true);
		progress.set_width_request(120);
		progress.update_property(&[gtk::accessible::Property::Label("Upload Progress")]);
		progress_row.add_suffix(&progress);
		progress_row.set_visible(false);

		let delete = button_row("Delete Uploaded Images…", Some("destructive-action"));

		let images = group("Images", None);
		images.add(&upload);
		images.add(&progress_row);
		images.add(&delete);

		let root = page_with_groups(&[&display, &images]);
		let page = Rc::new(Self {
			ctx: ctx.clone(),
			root,
			display,
			screen,
			default,
			touch,
			mic,
			images,
			upload,
			progress_row,
			progress,
			delete,
			codes: RefCell::new(Vec::new()),
			loaded: Snapshot::new(),
			working: Cell::new(false),
			busy: Cell::new(false),
		});

		notify_on_change(
			&ctx,
			[
				page.screen.upcast_ref::<glib::Object>(),
				page.default.upcast_ref(),
				page.touch.upcast_ref(),
				page.mic.upcast_ref(),
			],
		);

		{
			let weak = Rc::downgrade(&page);
			page.screen.connect_active_notify(move |_| {
				if let Some(p) = weak.upgrade() {
					p.sync_display();
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.upload.connect_activated(move |_| {
				if let Some(p) = weak.upgrade() {
					let ctx = p.ctx.clone();
					ctx.spawn(async move {
						if let Err(e) = p.clone().run_upload().await {
							p.ctx.error(&e);
						}
					});
				}
			});
		}
		{
			let weak = Rc::downgrade(&page);
			page.delete.connect_activated(move |_| {
				if let Some(p) = weak.upgrade() {
					let ctx = p.ctx.clone();
					ctx.spawn(async move {
						if let Err(e) = p.clone().run_delete().await {
							p.ctx.error(&e);
						}
					});
				}
			});
		}
		page.sync_display();
		page
	}

	fn kind(&self) -> Option<ScreenKind> {
		self.ctx.info()?.model.as_ref().and_then(kind_for_model)
	}

	fn sync_display(&self) {
		let on = self.screen.is_active();
		for row in [
			self.default.upcast_ref::<gtk::Widget>(),
			self.touch.upcast_ref(),
			self.mic.upcast_ref(),
		] {
			row.set_sensitive(on);
		}
	}

	fn set_working(&self, on: bool, show_progress: bool) {
		self.working.set(on);
		if !on {
			self.root.set_sensitive(!self.busy.get());
		}
		self.display.set_sensitive(!on);
		self.upload.set_sensitive(!on);
		self.delete.set_sensitive(!on);
		self.progress_row.set_visible(on && show_progress);
	}

	async fn choose_files(&self, kind: ScreenKind) -> Result<Option<Vec<PathBuf>>> {
		let dialog = gtk::FileDialog::new();
		dialog.set_title("Choose Images");
		dialog.set_accept_label(Some("_Select"));
		let filters = gio::ListStore::new::<gtk::FileFilter>();
		let filter = file_filter(kind);
		filters.append(&filter);
		let all = gtk::FileFilter::new();
		all.set_name(Some("All Files"));
		all.add_pattern("*");
		filters.append(&all);
		dialog.set_filters(Some(&filters));
		dialog.set_default_filter(Some(&filter));
		let window = self.root.root().and_downcast::<gtk::Window>();
		let list = match dialog.open_multiple_future(window.as_ref()).await {
			Ok(l) => l,
			Err(e)
				if e.matches(gtk::DialogError::Dismissed)
					|| e.matches(gtk::DialogError::Cancelled) =>
			{
				return Ok(None)
			}
			Err(e) => bail!("cannot open the file chooser: {e}"),
		};
		let files = (0..list.n_items())
			.filter_map(|i| list.item(i).and_downcast::<gio::File>())
			.filter_map(|f| f.path())
			.collect();
		Ok(Some(files))
	}

	async fn run_upload(self: Rc<Self>) -> Result<()> {
		if self.working.get() {
			return Ok(());
		}
		let Some(kind) = self.kind() else {
			bail!("unknown model: cannot tell which image format the dongle screen takes");
		};
		let Some(files) = self.choose_files(kind).await? else {
			return Ok(());
		};
		if files.is_empty() {
			bail!("no local files were selected");
		}

		let f2 = files.clone();
		self.set_working(true, false);
		let images = self.ctx.worker.call(move |_| load_images(&f2, kind)).await;
		self.set_working(false, false);
		let images = images?;
		let total: usize = images.iter().map(|i| i.data.len()).sum();
		let names: Vec<String> = files
			.iter()
			.map(|f| {
				f.file_name()
					.map(|n| n.to_string_lossy().into_owned())
					.unwrap_or_else(|| f.display().to_string())
			})
			.collect();
		let count = images.len();
		let mut body = format!(
			"{} ({}).",
			names.join(", "),
			fmt_unit(total.div_ceil(1024), "KB")
		);
		if count > 1 {
			body.push_str(
				" The first image becomes the main image, the others are shown at random.",
			);
		}
		if !confirm(&self.root, &upload_heading(count), &body, "_Upload", false).await {
			return Ok(());
		}

		let done = Arc::new(AtomicU32::new(0));
		let current = Arc::new(AtomicU32::new(0));
		self.progress.set_fraction(0.0);
		self.progress_row.set_subtitle(&progress_text(0, count));
		self.set_working(true, true);
		let src = {
			let bar = self.progress.clone();
			let row = self.progress_row.clone();
			let (done, current) = (done.clone(), current.clone());
			glib::timeout_add_local(Duration::from_millis(100), move || {
				let pm = done.load(Ordering::Relaxed);
				let n = current.load(Ordering::Relaxed) as usize;
				bar.set_fraction(pm as f64 / 1000.0);
				row.set_subtitle(&progress_text(n, count));
				glib::ControlFlow::Continue
			})
		};
		let res = self
			.ctx
			.worker
			.call(move |d| {
				send_images(d, &images, &files, |n, k, packets| {
					current.store(n as u32, Ordering::Relaxed);
					done.store(overall_permille(n, k, packets, count), Ordering::Relaxed);
				})
			})
			.await;
		src.remove();
		self.set_working(false, false);
		res?;
		self.ctx
			.toast(format!("Uploaded {}", plural(count, "image", "images")));
		Ok(())
	}

	async fn run_delete(self: Rc<Self>) -> Result<()> {
		if self.working.get() {
			return Ok(());
		}
		if !confirm(
			&self.root,
			"Delete Uploaded Images?",
			"All uploaded images will be removed from the dongle.",
			"_Delete",
			true,
		)
		.await
		{
			return Ok(());
		}
		self.set_working(true, false);
		let res = self.ctx.worker.call(delete_images).await;
		self.set_working(false, false);
		res?;
		self.ctx.toast("Uploaded images deleted");
		Ok(())
	}

	fn current(&self) -> Settings {
		Settings {
			screen: self.screen.is_active(),
			default: self
				.codes
				.borrow()
				.get(self.default.selected() as usize)
				.copied()
				.unwrap_or(0),
			touch: self.touch.is_visible().then(|| self.touch.is_active()),
			mic: self.mic.is_visible().then(|| self.mic.is_active()),
		}
	}

	fn fill(&self, st: &ScreenState) {
		self.screen.set_active(st.screen);
		let items = default_items(st.rect, st.default);
		let labels: Vec<String> = items.iter().map(|(_, s)| s.clone()).collect();
		set_combo_items(&self.default, &labels);
		let codes: Vec<u8> = items.iter().map(|(c, _)| *c).collect();
		self.default
			.set_selected(codes.iter().position(|c| *c == st.default).unwrap_or(0) as u32);
		*self.codes.borrow_mut() = codes;
		if st.rect {
			self.default.set_title("Default Screen");
			self.default
				.set_subtitle("View shown when the dongle wakes");
		} else {
			self.default.set_title("Parameter Display");
			self.default
				.set_subtitle("Shows mouse parameters on the screen");
		}
		self.touch.set_visible(st.touch.is_some());
		self.touch.set_active(st.touch.unwrap_or(false));
		self.mic.set_visible(st.mic.is_some());
		self.mic.set_active(st.mic.unwrap_or(false));
		self.images
			.set_description(Some(&formats_text(self.kind())));
		self.sync_display();
	}
}

impl Page for Screen {
	fn id(&self) -> &'static str {
		"screen"
	}
	fn title(&self) -> &'static str {
		"Dongle Screen"
	}
	fn icon(&self) -> &'static str {
		"video-display-symbolic"
	}
	fn widget(&self) -> gtk::Widget {
		self.root.clone().upcast()
	}
	fn supported(&self, info: &DevInfo) -> bool {
		info.model.as_ref().is_some_and(|m| m.screen()) && info.conn.is_some() && !info.is_wired()
	}
	fn needs_mouse(&self) -> bool {
		false
	}
	fn set_busy(&self, busy: bool) {
		self.busy.set(busy);
		if !self.working.get() {
			self.root.set_sensitive(!busy);
		}
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async move {
			let st = self.ctx.worker.call(read_state).await?;
			self.fill(&st);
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
			self.ctx
				.worker
				.call(move |d| {
					if new.screen && !old.screen {
						write_state(d, true)?;
					}
					if new.default != old.default {
						write_default(d, new.default)?;
					}
					if let (Some(t), true) = (new.touch, new.touch != old.touch) {
						write_touch_link(d, t)?;
					}
					if let (Some(m), true) = (new.mic, new.mic != old.mic) {
						write_mic(d, m)?;
					}
					if !new.screen && old.screen {
						write_state(d, false)?;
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
	fn default_item_codes() {
		let r = default_items(true, 2);
		assert_eq!(r.iter().map(|i| i.0).collect::<Vec<_>>(), vec![1, 2, 3]);
		let u = default_items(true, 0);
		assert_eq!(u.last().unwrap().0, 0);
		assert_eq!(u.len(), 4);
		let h = default_items(false, 1);
		assert_eq!(h.iter().map(|i| i.0).collect::<Vec<_>>(), vec![0, 1]);
	}

	#[test]
	fn progress_permille() {
		assert_eq!(overall_permille(0, 0, 10, 2), 0);
		assert_eq!(overall_permille(0, 10, 10, 2), 500);
		assert_eq!(overall_permille(1, 5, 10, 2), 750);
		assert_eq!(overall_permille(1, 10, 10, 2), 1000);
		assert_eq!(overall_permille(0, 0, 0, 0), 0);
	}

	#[test]
	fn plurals() {
		assert_eq!(plural(1, "image", "images"), "1 image");
		assert_eq!(plural(3, "image", "images"), "3 images");
		assert_eq!(upload_heading(1), "Upload Image?");
		assert_eq!(upload_heading(2), "Upload 2 Images?");
		assert_eq!(progress_text(1, 3), "Image 2 of 3");
		assert_eq!(progress_text(5, 3), "Image 3 of 3");
	}

	#[test]
	fn formats_mention_size() {
		assert!(formats_text(Some(ScreenKind::Rect { w: 320, h: 170 })).contains("320×170"));
		assert!(formats_text(Some(ScreenKind::Round { w: 360, h: 360 }))
			.contains("259200\u{202F}bytes"));
	}
}
