use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::future::Future;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::{gio, glib};

use super::events::{Changes, EventWatch};
use super::page::{Ctx, Page};
use super::pages;
use super::widgets::{dirty_dot, fmt_unit, toggle_group, PageFrame};
use super::worker::{conn_title, DevInfo, Worker};
use crate::battery::{status, Status};
use crate::device::DeviceEntry;
use crate::models::Conn;

const SEARCHING: &str = "searching";
const EMPTY: &str = "empty";
const MAIN: &str = "main";
const OWN_EVENT_GRACE: Duration = Duration::from_millis(1500);
const PREFETCH_POLL: Duration = Duration::from_millis(50);
const TOAST_SECS: u32 = 5;
const ERROR_TOAST_SECS: u32 = 8;
const DIRTY_TOOLTIP: &str = "Apply or discard changes first";

enum ProfileSel {
	None,
	Toggle(adw::ToggleGroup),
	Drop(gtk::DropDown),
}

pub struct App {
	ctx: Rc<Ctx>,
	toasts: adw::ToastOverlay,
	live_toasts: RefCell<Vec<(String, glib::WeakRef<adw::Toast>)>>,
	outer: gtk::Stack,
	empty_error: gtk::Label,
	split: adw::NavigationSplitView,
	sidebar: gtk::ListBox,
	rows: Vec<gtk::ListBoxRow>,
	dots: Vec<gtk::Label>,
	stack: gtk::Stack,
	frames: Vec<PageFrame>,
	content_page: adw::NavigationPage,
	content_view: adw::ToolbarView,
	banner: adw::Banner,
	title: adw::WindowTitle,
	device_model: gtk::StringList,
	device_drop: gtk::DropDown,
	profile_box: gtk::Box,
	profile_holder: gtk::Box,
	profile_sel: RefCell<ProfileSel>,
	conn: Cell<Option<Conn>>,
	action_bar: gtk::ActionBar,
	pending: gtk::Label,
	apply_spinner: adw::Spinner,
	apply_label: gtk::Label,
	apply_action: gio::SimpleAction,
	pages: Vec<Rc<dyn Page>>,
	devices: RefCell<Vec<DeviceEntry>>,
	loaded: RefCell<HashSet<&'static str>>,
	loading: RefCell<HashSet<&'static str>>,
	generations: Vec<Cell<u64>>,
	prefetch_epoch: Cell<u64>,
	current: Cell<usize>,
	quiet: Cell<bool>,
	busy: Cell<bool>,
	held_pages: RefCell<HashSet<usize>>,
	applying: Cell<bool>,
	events: RefCell<Option<EventWatch>>,
	ignore_events_until: Cell<Instant>,
	sync_queued: Cell<bool>,
	verify_queued: Cell<bool>,
}

fn primary_menu() -> gtk::MenuButton {
	let menu = gio::Menu::new();
	menu.append(Some("Reload"), Some("win.reload"));
	menu.append(Some("About WLmouse"), Some("win.about"));
	let b = gtk::MenuButton::new();
	b.set_icon_name("open-menu-symbolic");
	b.set_tooltip_text(Some("Main Menu"));
	b.set_menu_model(Some(&menu));
	b.set_primary(true);
	b
}

fn status_view(status: &adw::StatusPage) -> adw::ToolbarView {
	let header = adw::HeaderBar::new();
	header.set_show_title(false);
	header.pack_end(&primary_menu());
	let view = adw::ToolbarView::new();
	view.add_top_bar(&header);
	view.set_content(Some(status));
	view
}

fn searching_page() -> adw::ToolbarView {
	let status = adw::StatusPage::builder()
		.title("Searching for Devices")
		.build();
	status.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&status))));
	status_view(&status)
}

fn empty_page() -> (adw::ToolbarView, gtk::Button, gtk::Label) {
	let status = adw::StatusPage::builder()
		.icon_name("input-mouse-symbolic")
		.title("No Mouse Connected")
		.description("Connect a supported WLmouse with a cable or its wireless dongle.")
		.build();
	let retry = gtk::Button::with_label("Retry");
	retry.add_css_class("pill");
	retry.add_css_class("suggested-action");
	retry.set_halign(gtk::Align::Center);
	let error = gtk::Label::new(None);
	error.add_css_class("dimmed");
	error.set_selectable(true);
	error.set_wrap(true);
	error.set_xalign(0.0);
	error.set_visible(false);
	let hint = gtk::Label::new(Some(
		"If it is connected, install the udev rule from the README and replug it.",
	));
	hint.set_wrap(true);
	hint.set_xalign(0.0);
	let details_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
	details_box.set_margin_top(6);
	details_box.append(&error);
	details_box.append(&hint);
	let details = gtk::Expander::new(Some("Details"));
	details.set_child(Some(&details_box));
	details.set_halign(gtk::Align::Center);
	let child = gtk::Box::new(gtk::Orientation::Vertical, 24);
	child.set_halign(gtk::Align::Center);
	child.append(&retry);
	child.append(&details);
	status.set_child(Some(&child));
	(status_view(&status), retry, error)
}

fn sidebar_row(page: &dyn Page) -> (gtk::ListBoxRow, gtk::Label) {
	let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
	row_box.set_margin_top(6);
	row_box.set_margin_bottom(6);
	row_box.set_margin_start(6);
	row_box.set_margin_end(6);
	row_box.append(&gtk::Image::from_icon_name(page.icon()));
	let label = gtk::Label::new(Some(page.title()));
	label.set_xalign(0.0);
	label.set_hexpand(true);
	label.set_ellipsize(gtk::pango::EllipsizeMode::End);
	row_box.append(&label);
	let dot = dirty_dot();
	dot.set_visible(false);
	row_box.append(&dot);
	let row = gtk::ListBoxRow::new();
	row.set_child(Some(&row_box));
	(row, dot)
}

pub fn build(app: &adw::Application, path: Option<String>) {
	let ctx = Ctx::new(Worker::spawn());
	let pages = pages::all(&ctx);
	let start_page = std::env::var("WL_MOUSE_GUI_PAGE")
		.ok()
		.and_then(|id| pages.iter().position(|p| p.id() == id))
		.unwrap_or(0);

	let window = adw::ApplicationWindow::builder()
		.application(app)
		.title("WLmouse")
		.default_width(920)
		.default_height(700)
		.width_request(360)
		.height_request(294)
		.build();
	let toasts = adw::ToastOverlay::new();

	let sidebar = gtk::ListBox::new();
	sidebar.add_css_class("navigation-sidebar");
	let mut rows = Vec::new();
	let mut dots = Vec::new();
	for page in &pages {
		let (row, dot) = sidebar_row(page.as_ref());
		sidebar.append(&row);
		rows.push(row);
		dots.push(dot);
	}

	let profile_caption = gtk::Label::new(Some("Profile"));
	profile_caption.add_css_class("caption-heading");
	profile_caption.add_css_class("dimmed");
	profile_caption.set_xalign(0.0);
	let profile_holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
	let profile_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
	profile_box.append(&profile_caption);
	profile_box.append(&profile_holder);
	profile_box.set_visible(false);

	let sidebar_top = gtk::Box::new(gtk::Orientation::Vertical, 12);
	sidebar_top.set_margin_start(12);
	sidebar_top.set_margin_end(12);
	sidebar_top.set_margin_top(6);
	sidebar_top.set_margin_bottom(6);
	sidebar_top.append(&profile_box);

	let sidebar_scroll = gtk::ScrolledWindow::builder()
		.hscrollbar_policy(gtk::PolicyType::Never)
		.child(&sidebar)
		.vexpand(true)
		.build();
	let sidebar_content = gtk::Box::new(gtk::Orientation::Vertical, 0);
	sidebar_content.append(&sidebar_top);
	sidebar_content.append(&sidebar_scroll);

	let device_model = gtk::StringList::new(&[]);
	let device_drop = gtk::DropDown::new(Some(device_model.clone()), gtk::Expression::NONE);
	device_drop.set_tooltip_text(Some("Device"));
	device_drop.set_visible(false);
	let title = adw::WindowTitle::new("WLmouse", "");
	let sidebar_header = adw::HeaderBar::new();
	sidebar_header.set_title_widget(Some(&title));
	sidebar_header.pack_start(&device_drop);
	sidebar_header.pack_end(&primary_menu());
	let sidebar_view = adw::ToolbarView::new();
	sidebar_view.add_top_bar(&sidebar_header);
	sidebar_view.set_content(Some(&sidebar_content));
	let sidebar_page = adw::NavigationPage::new(&sidebar_view, "WLmouse");

	let stack = gtk::Stack::new();
	stack.set_transition_type(gtk::StackTransitionType::Crossfade);
	let mut frames = Vec::new();
	for page in &pages {
		let frame = PageFrame::new(&page.widget());
		stack.add_named(&frame.widget(), Some(page.id()));
		frames.push(frame);
	}

	let banner = adw::Banner::new("Mouse not connected — move it to wake it up");
	banner.set_button_label(Some("Reload"));
	banner.set_use_markup(false);

	let discard = gtk::Button::with_label("Discard");
	let apply_spinner = adw::Spinner::new();
	apply_spinner.set_visible(false);
	let apply_label = gtk::Label::new(Some("Apply"));
	let apply_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
	apply_box.append(&apply_spinner);
	apply_box.append(&apply_label);
	let apply = gtk::Button::new();
	apply.set_child(Some(&apply_box));
	apply.add_css_class("suggested-action");
	apply.set_action_name(Some("win.apply"));
	let pending = gtk::Label::new(Some("Unsaved changes"));
	pending.add_css_class("dimmed");
	pending.set_ellipsize(gtk::pango::EllipsizeMode::End);
	pending.set_xalign(0.0);
	let action_bar = gtk::ActionBar::new();
	action_bar.pack_start(&pending);
	action_bar.pack_end(&apply);
	action_bar.pack_end(&discard);

	let content_view = adw::ToolbarView::new();
	content_view.add_top_bar(&adw::HeaderBar::new());
	content_view.add_top_bar(&banner);
	content_view.add_bottom_bar(&action_bar);
	content_view.set_reveal_bottom_bars(false);
	content_view.set_content(Some(&stack));
	let content_page = adw::NavigationPage::new(&content_view, "Overview");

	let split = adw::NavigationSplitView::new();
	split.set_sidebar(Some(&sidebar_page));
	split.set_content(Some(&content_page));
	split.set_min_sidebar_width(200.0);

	let (empty, retry, empty_error) = empty_page();
	let outer = gtk::Stack::new();
	outer.set_transition_type(gtk::StackTransitionType::Crossfade);
	outer.add_named(&searching_page(), Some(SEARCHING));
	outer.add_named(&empty, Some(EMPTY));
	outer.add_named(&split, Some(MAIN));
	outer.set_visible_child_name(SEARCHING);
	toasts.set_child(Some(&outer));
	window.set_content(Some(&toasts));

	if let Ok(cond) = adw::BreakpointCondition::parse("max-width: 560sp") {
		let bp = adw::Breakpoint::new(cond);
		bp.add_setter(&split, "collapsed", Some(&true.to_value()));
		window.add_breakpoint(bp);
	}

	let apply_action = gio::SimpleAction::new("apply", None);
	apply_action.set_enabled(false);

	let app = Rc::new(App {
		ctx,
		toasts,
		live_toasts: RefCell::new(Vec::new()),
		outer,
		empty_error,
		split,
		sidebar,
		rows,
		dots,
		stack,
		frames,
		content_page,
		content_view,
		banner,
		title,
		device_model,
		device_drop,
		profile_box,
		profile_holder,
		profile_sel: RefCell::new(ProfileSel::None),
		conn: Cell::new(None),
		action_bar,
		pending,
		apply_spinner,
		apply_label,
		apply_action,
		generations: pages.iter().map(|_| Cell::new(0)).collect(),
		pages,
		devices: RefCell::new(Vec::new()),
		loaded: RefCell::new(HashSet::new()),
		loading: RefCell::new(HashSet::new()),
		prefetch_epoch: Cell::new(0),
		sync_queued: Cell::new(false),
		verify_queued: Cell::new(false),
		current: Cell::new(start_page),
		quiet: Cell::new(false),
		busy: Cell::new(false),
		held_pages: RefCell::new(HashSet::new()),
		applying: Cell::new(false),
		events: RefCell::new(None),
		ignore_events_until: Cell::new(Instant::now()),
	});

	app.connect_ctx();
	app.add_actions(&window);

	for (i, frame) in app.frames.iter().enumerate() {
		let a = app.clone();
		frame.connect_retry(move || {
			a.spawn(move |a| async move { a.reload_page(&a.pages[i], false).await });
		});
	}
	let a = app.clone();
	app.sidebar.connect_row_activated(move |_, row| {
		let idx = row.index();
		if idx >= 0 {
			a.select_page(idx as usize, false);
			a.split.set_show_content(true);
		}
	});
	let a = app.clone();
	app.device_drop.connect_selected_notify(move |d| {
		if a.quiet.get() {
			return;
		}
		let idx = d.selected() as usize;
		let path = a.devices.borrow().get(idx).map(|e| e.path.clone());
		if let Some(path) = path {
			a.spawn(|a| async move { a.open(Some(path)).await });
		}
	});
	let a = app.clone();
	app.banner
		.connect_button_clicked(move |_| a.spawn(|a| async move { a.reload().await }));
	let a = app.clone();
	retry.connect_clicked(move |_| a.spawn(|a| async move { a.refresh_devices(None).await }));
	let a = app.clone();
	discard.connect_clicked(move |_| a.spawn(|a| async move { a.discard_all().await }));
	let a = app.clone();
	window.connect_close_request(move |w| {
		if a.any_dirty() && a.ctx.info.borrow().is_some() {
			let w = w.clone();
			a.spawn(|a| async move { a.confirm_close(&w).await });
		} else {
			a.force_close(w);
		}
		glib::Propagation::Stop
	});

	window.present();
	app.spawn(|a| async move { a.refresh_devices(path).await });
}

impl App {
	fn spawn<F: Future<Output = ()> + 'static>(self: &Rc<Self>, f: impl FnOnce(Rc<Self>) -> F) {
		glib::spawn_future_local(f(self.clone()));
	}

	fn connect_ctx(self: &Rc<Self>) {
		let ctx = &self.ctx;
		let a = self.clone();
		*ctx.on_dirty.borrow_mut() = Some(Rc::new(move || a.update_dirty()));
		let a = self.clone();
		*ctx.on_toast.borrow_mut() = Some(Rc::new(move |m, err| a.toast(&m, err)));
		let a = self.clone();
		*ctx.on_reopen.borrow_mut() = Some(Rc::new(move || {
			a.spawn(|a| async move { a.reopen_after_reset().await });
		}));
		let a = self.clone();
		*ctx.on_invalidate.borrow_mut() = Some(Rc::new(move || {
			a.invalidate_others();
			a.spawn(|a| async move { a.refresh_info().await });
		}));
		let a = self.clone();
		*ctx.on_navigate.borrow_mut() = Some(Rc::new(move |id| a.navigate(id)));
		let a = self.clone();
		*ctx.on_switch_profile.borrow_mut() = Some(Rc::new(move |p| {
			a.spawn(move |a| async move { a.switch_profile(p).await });
		}));
		let a = self.clone();
		*ctx.on_macro_changed.borrow_mut() = Some(Rc::new(move |id, name| {
			for p in &a.pages {
				p.macro_changed(id, name);
			}
		}));
	}

	fn add_actions(self: &Rc<Self>, window: &adw::ApplicationWindow) {
		let reload = gio::SimpleAction::new("reload", None);
		let a = self.clone();
		reload.connect_activate(move |_, _| a.spawn(|a| async move { a.reload().await }));
		window.add_action(&reload);
		let about = gio::SimpleAction::new("about", None);
		let w = window.clone();
		about.connect_activate(move |_, _| show_about(&w));
		window.add_action(&about);
		let a = self.clone();
		self.apply_action.connect_activate(move |_, _| {
			a.spawn(|a| async move {
				a.apply_all().await;
			});
		});
		window.add_action(&self.apply_action);
	}

	fn toast(&self, msg: &str, error: bool) {
		let mut live = self.live_toasts.borrow_mut();
		live.retain(|(title, weak)| match weak.upgrade() {
			Some(t) if title == msg => {
				t.dismiss();
				false
			}
			Some(_) => true,
			None => false,
		});
		let t = adw::Toast::builder()
			.title(msg)
			.use_markup(false)
			.timeout(if error { ERROR_TOAST_SECS } else { TOAST_SECS })
			.build();
		live.push((msg.to_string(), t.downgrade()));
		drop(live);
		self.toasts.add_toast(t);
	}

	async fn confirm_close(self: &Rc<Self>, w: &adw::ApplicationWindow) {
		let dialog = adw::AlertDialog::new(
			Some("Unsaved Changes"),
			Some("Changes have not been applied to the mouse."),
		);
		dialog.add_responses(&[
			("cancel", "_Cancel"),
			("discard", "_Discard"),
			("apply", "_Apply"),
		]);
		dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
		dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
		dialog.set_default_response(Some("apply"));
		dialog.set_close_response("cancel");
		let response = dialog.choose_future(Some(w)).await;
		let close = match response.as_str() {
			"discard" => true,
			"apply" => self.apply_all().await,
			_ => false,
		};
		if close {
			self.force_close(w);
		}
	}

	fn force_close(self: &Rc<Self>, w: &adw::ApplicationWindow) {
		self.quiet.set(true);
		self.stop_prefetch();
		for p in &self.pages {
			p.leave();
		}
		self.stop_events();
		let w = w.clone();
		let ctx = self.ctx.clone();
		glib::spawn_future_local(async move {
			glib::timeout_future(Duration::ZERO).await;
			ctx.worker.close().await;
			w.destroy();
		});
	}

	fn navigate(self: &Rc<Self>, id: &str) {
		if let Some(idx) = self.pages.iter().position(|p| p.id() == id) {
			if self.rows[idx].is_visible() {
				self.select_page(idx, false);
				self.split.set_show_content(true);
			}
		}
	}

	fn forget(&self, idx: usize) {
		if let Some(page) = self.pages.get(idx) {
			self.loaded.borrow_mut().remove(page.id());
			let g = &self.generations[idx];
			g.set(g.get().wrapping_add(1));
		}
	}

	fn forget_all(&self) {
		for i in 0..self.pages.len() {
			self.forget(i);
		}
	}

	fn invalidate_others(&self) {
		let cur = self.current.get();
		let applying = self.applying.get();
		for (i, p) in self.pages.iter().enumerate() {
			if (i != cur || applying) && !p.dirty() {
				self.forget(i);
			}
		}
	}

	fn any_dirty(&self) -> bool {
		self.pages.iter().any(|p| p.dirty())
	}

	fn dirty_pages(&self) -> Vec<Rc<dyn Page>> {
		self.pages.iter().filter(|p| p.dirty()).cloned().collect()
	}

	fn update_dirty(self: &Rc<Self>) {
		let mut titles = Vec::new();
		for (page, dot) in self.pages.iter().zip(&self.dots) {
			let d = page.dirty();
			dot.set_visible(d);
			if d {
				titles.push(page.title());
			}
		}
		let dirty = !titles.is_empty();
		if dirty {
			let shown = self.ctx.profile();
			let other = self.device_profile().is_some_and(|p| p != shown);
			self.pending
				.set_text(&pending_text(&titles, other.then_some(shown)));
		}
		self.content_view
			.set_reveal_bottom_bars(dirty || self.applying.get());
		let busy = self.busy.get();
		self.apply_action.set_enabled(dirty && !busy);
		let free = !dirty && !busy;
		self.profile_holder.set_sensitive(free);
		self.profile_holder
			.set_tooltip_text(if dirty { Some(DIRTY_TOOLTIP) } else { None });
		self.device_drop.set_sensitive(free);
		self.queue_profile_sync();
	}

	fn device_profile(&self) -> Option<u8> {
		self.ctx
			.info
			.borrow()
			.as_ref()
			.filter(|i| i.mouse_online && i.active_profile > 0)
			.map(|i| i.active_profile)
	}

	fn device_path(&self) -> Option<String> {
		self.ctx.info.borrow().as_ref().map(|i| i.path.clone())
	}

	fn profile_to_adopt(&self) -> Option<u8> {
		if self.busy.get() || self.applying.get() || !self.showing_device() || self.any_dirty() {
			return None;
		}
		self.device_profile().filter(|p| *p != self.ctx.profile())
	}

	fn queue_profile_sync(self: &Rc<Self>) {
		if self.profile_to_adopt().is_none() || self.sync_queued.replace(true) {
			return;
		}
		self.spawn(|a| async move {
			glib::timeout_future(Duration::ZERO).await;
			a.sync_queued.set(false);
			if let Some(p) = a.profile_to_adopt() {
				a.adopt_profile(p);
			}
		});
	}

	fn adopt_profile(self: &Rc<Self>, p: u8) {
		self.ctx.profile.set(p);
		if let Some(i) = self.ctx.info.borrow_mut().as_mut() {
			i.active_profile = p;
		}
		self.show_profile(p);
		self.forget_all();
		self.select_page(self.current.get(), false);
		self.start_prefetch();
	}

	fn device_switched_profile(self: &Rc<Self>, p: u8) {
		let known = self.device_profile() == Some(p);
		if let Some(i) = self.ctx.info.borrow_mut().as_mut() {
			i.active_profile = p;
		}
		let shown = self.ctx.profile();
		if p != shown && !known && self.any_dirty() {
			self.toast(
				&format!(
					"The mouse switched to profile {p}; your unsaved changes are for profile {shown}"
				),
				false,
			);
		}
		self.update_dirty();
	}

	fn verify_profile(self: &Rc<Self>) {
		if self.verify_queued.replace(true) {
			return;
		}
		self.spawn(|a| async move {
			while a.busy.get() || Instant::now() < a.ignore_events_until.get() {
				glib::timeout_future(Duration::from_millis(200)).await;
			}
			a.verify_queued.set(false);
			if !a.showing_device() || !a.mouse_online() {
				return;
			}
			if let Ok(p) = a.ctx.worker.call(|d| d.active_profile()).await {
				if p > 0 && !a.busy.get() {
					a.device_switched_profile(p);
				}
			}
		});
	}

	fn set_busy(self: &Rc<Self>, busy: bool) {
		self.busy.set(busy);
		self.ignore_events_until
			.set(Instant::now() + OWN_EVENT_GRACE);
		if busy {
			self.hold_page(self.current.get());
		} else {
			for i in self.held_pages.take() {
				self.pages[i].set_busy(false);
			}
		}
		self.update_dirty();
	}

	fn hold_page(&self, idx: usize) {
		self.held_pages.borrow_mut().insert(idx);
		self.pages[idx].set_busy(true);
	}

	fn detach(&self) {
		self.stop_prefetch();
		self.stop_events();
		self.ctx.info.replace(None);
	}

	fn set_applying(self: &Rc<Self>, applying: bool) {
		self.applying.set(applying);
		self.action_bar.set_sensitive(!applying);
		self.apply_spinner.set_visible(applying);
		self.apply_label
			.set_text(if applying { "Applying…" } else { "Apply" });
		self.update_dirty();
	}

	fn show_searching(&self) {
		if !self.showing_main() {
			self.outer.set_visible_child_name(SEARCHING);
		}
	}

	fn show_empty(self: &Rc<Self>, msg: Option<String>) {
		self.detach();
		self.empty_error.set_visible(msg.is_some());
		self.empty_error.set_text(msg.as_deref().unwrap_or(""));
		self.outer.set_visible_child_name(EMPTY);
		self.update_dirty();
	}

	async fn refresh_devices(self: &Rc<Self>, prefer: Option<String>) {
		self.show_searching();
		let list = match self.ctx.worker.list().await {
			Ok(l) => l,
			Err(e) => {
				self.show_empty(Some(format!("{e:#}")));
				return;
			}
		};
		let prefer = prefer.and_then(|p| {
			std::fs::canonicalize(&p)
				.ok()
				.map(|c| c.to_string_lossy().into_owned())
				.or(Some(p))
		});
		let idx = prefer
			.as_ref()
			.and_then(|p| list.iter().position(|e| &e.path == p))
			.or_else(|| list.iter().position(|e| !e.shadowed))
			.or((!list.is_empty()).then_some(0));
		self.quiet.set(true);
		self.device_model
			.splice(0, self.device_model.n_items(), &[]);
		for e in &list {
			self.device_model
				.append(&format!("{} ({})", e.name, conn_title(e.connection)));
		}
		*self.devices.borrow_mut() = list;
		if let Some(i) = idx {
			self.device_drop.set_selected(i as u32);
		}
		self.device_drop
			.set_visible(self.devices.borrow().len() > 1);
		self.quiet.set(false);
		match idx {
			Some(i) => {
				let path = self.devices.borrow()[i].path.clone();
				self.open(Some(path)).await;
			}
			None => {
				self.ctx.worker.close().await;
				self.show_empty(None);
			}
		}
	}

	fn showing_main(&self) -> bool {
		self.outer.visible_child_name().as_deref() == Some(MAIN)
	}

	fn showing_device(&self) -> bool {
		self.showing_main() && self.ctx.info.borrow().is_some()
	}

	async fn open(self: &Rc<Self>, path: Option<String>) {
		if self.any_dirty() && self.showing_device() {
			self.toast(DIRTY_TOOLTIP, false);
			return;
		}
		self.stop_events();
		self.set_busy(true);
		let res = self.ctx.worker.open(path).await;
		self.set_busy(false);
		match res {
			Ok(info) => self.opened(info),
			Err(e) => self.show_empty(Some(format!("{e:#}"))),
		}
	}

	fn opened(self: &Rc<Self>, mut info: DevInfo) {
		info.keep_battery(self.ctx.info.borrow().as_ref());
		self.ctx.profile.set(info.active_profile.max(1));
		self.fill_sidebar(&info);
		for (row, page) in self.rows.iter().zip(&self.pages) {
			row.set_visible(page.supported(&info));
		}
		self.start_events(&info);
		self.ctx.info.replace(Some(info));
		self.apply_online();
		self.forget_all();
		self.outer.set_visible_child_name(MAIN);
		let cur = self.current.get();
		let cur = if self.rows[cur].is_visible() { cur } else { 0 };
		self.select_page(cur, false);
		let stale: Vec<Rc<dyn Page>> = self
			.pages
			.iter()
			.enumerate()
			.filter(|(i, p)| *i != cur && p.dirty() && self.rows[*i].is_visible())
			.map(|(_, p)| p.clone())
			.collect();
		for page in stale {
			self.spawn(move |a| async move { a.load_page(page, true).await });
		}
		self.start_prefetch();
	}

	fn stop_prefetch(&self) -> u64 {
		let epoch = self.prefetch_epoch.get().wrapping_add(1);
		self.prefetch_epoch.set(epoch);
		epoch
	}

	fn start_prefetch(self: &Rc<Self>) {
		let epoch = self.stop_prefetch();
		self.spawn(move |a| async move { a.prefetch(epoch).await });
	}

	async fn prefetch_idle(&self, epoch: u64) -> bool {
		loop {
			if self.prefetch_epoch.get() != epoch || self.ctx.info.borrow().is_none() {
				return false;
			}
			if !self.busy.get() && self.loading.borrow().is_empty() {
				return true;
			}
			glib::timeout_future(PREFETCH_POLL).await;
		}
	}

	async fn prefetch(self: &Rc<Self>, epoch: u64) {
		let pages = self.pages.clone();
		for (i, page) in pages.iter().enumerate() {
			if !self.prefetch_idle(epoch).await {
				return;
			}
			if !self.rows[i].is_visible()
				|| self.loaded.borrow().contains(page.id())
				|| page.dirty()
				|| !self.reachable(page.as_ref())
			{
				continue;
			}
			self.load_page(page.clone(), false).await;
		}
	}

	fn fill_sidebar(self: &Rc<Self>, info: &DevInfo) {
		self.title.set_title(&info.model_name());
		self.conn.set(info.conn);
		self.rebuild_profiles(info);
		self.set_battery(info.shown_battery());
	}

	async fn refresh_info(self: &Rc<Self>) {
		if !self.showing_device() {
			return;
		}
		let Ok(mut info) = self.ctx.worker.info().await else {
			return;
		};
		info.keep_battery(self.ctx.info.borrow().as_ref());
		self.fill_sidebar(&info);
		self.ctx.info.replace(Some(info));
		self.update_dirty();
	}

	fn set_battery(&self, battery: Option<(u8, bool)>) {
		self.title
			.set_subtitle(&header_subtitle(self.conn.get(), battery));
	}

	fn rebuild_profiles(self: &Rc<Self>, info: &DevInfo) {
		while let Some(c) = self.profile_holder.first_child() {
			self.profile_holder.remove(&c);
		}
		self.profile_sel.replace(ProfileSel::None);
		if !info.mouse_online {
			self.profile_box.set_visible(false);
			return;
		}
		let n = info.profile_count.max(1);
		let active = self.ctx.profile().clamp(1, n);
		self.quiet.set(true);
		if n <= 5 {
			let labels: Vec<String> = (1..=n).map(|p| p.to_string()).collect();
			let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
			let g = toggle_group(&refs);
			g.set_homogeneous(true);
			g.set_hexpand(true);
			for p in 1..=n {
				if let Some(t) = g.toggle(p as u32 - 1) {
					t.set_tooltip(&info.profile_label(p));
				}
			}
			g.set_active(active as u32 - 1);
			let a = self.clone();
			g.connect_active_notify(move |g| {
				if a.quiet.get() || g.active() == gtk::INVALID_LIST_POSITION {
					return;
				}
				let p = g.active() as u8 + 1;
				a.spawn(move |a| async move { a.switch_profile(p).await });
			});
			self.profile_holder.append(&g);
			self.profile_sel.replace(ProfileSel::Toggle(g));
		} else {
			let labels: Vec<String> = (1..=n)
				.map(|p| match info.profile_name(p) {
					Some(name) => format!("{p} · {name}"),
					None => format!("Profile {p}"),
				})
				.collect();
			let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
			let d = gtk::DropDown::from_strings(&refs);
			d.set_selected(active as u32 - 1);
			d.set_tooltip_text(Some("Active Profile"));
			let a = self.clone();
			d.connect_selected_notify(move |d| {
				if a.quiet.get() || d.selected() == gtk::INVALID_LIST_POSITION {
					return;
				}
				let p = d.selected() as u8 + 1;
				a.spawn(move |a| async move { a.switch_profile(p).await });
			});
			self.profile_holder.append(&d);
			self.profile_sel.replace(ProfileSel::Drop(d));
		}
		self.quiet.set(false);
		self.profile_box.set_visible(true);
	}

	fn show_profile(&self, p: u8) {
		if p == 0 {
			return;
		}
		self.quiet.set(true);
		match &*self.profile_sel.borrow() {
			ProfileSel::Toggle(g) if (p as u32) <= g.n_toggles() => g.set_active(p as u32 - 1),
			ProfileSel::Drop(d) => d.set_selected(p as u32 - 1),
			_ => {}
		}
		self.quiet.set(false);
	}

	fn mouse_online(&self) -> bool {
		self.ctx
			.info
			.borrow()
			.as_ref()
			.is_some_and(|i| i.mouse_online)
	}

	fn reachable(&self, page: &dyn Page) -> bool {
		!page.needs_mouse() || self.mouse_online()
	}

	fn apply_online(&self) {
		let online = self.mouse_online();
		self.banner.set_revealed(!online);
		for ((row, frame), page) in self.rows.iter().zip(&self.frames).zip(&self.pages) {
			if page.needs_mouse() {
				row.set_sensitive(online);
				frame.widget().set_sensitive(online);
			}
		}
	}

	fn select_page(self: &Rc<Self>, idx: usize, quiet: bool) {
		let Some(page) = self.pages.get(idx).cloned() else {
			return;
		};
		if !self.reachable(page.as_ref()) && !page.dirty() && idx != 0 {
			self.select_page(0, quiet);
			return;
		}
		let prev = self.current.get();
		if prev != idx {
			if let Some(p) = self.pages.get(prev) {
				p.leave();
			}
		}
		self.current.set(idx);
		self.sidebar.select_row(Some(&self.rows[idx]));
		self.content_page.set_title(page.title());
		self.stack.set_visible_child_name(page.id());
		if self.ctx.info.borrow().is_none() || !self.reachable(page.as_ref()) {
			return;
		}
		if !self.loaded.borrow().contains(page.id()) {
			self.spawn(move |a| async move { a.load_page(page, quiet).await });
		}
	}

	async fn load_page(self: &Rc<Self>, page: Rc<dyn Page>, quiet: bool) {
		let id = page.id();
		let Some(idx) = self.pages.iter().position(|p| p.id() == id) else {
			return;
		};
		if !self.loading.borrow_mut().insert(id) {
			return;
		}
		let frame = &self.frames[idx];
		let quiet = quiet && !frame.is_error();
		if !quiet {
			frame.show_loading();
			page.set_busy(true);
		}
		let (res, fresh) = loop {
			let generation = self.generations[idx].get();
			let res = page.clone().load().await;
			let fresh = self.generations[idx].get() == generation;
			if fresh || self.ctx.info.borrow().is_none() {
				break (res, fresh);
			}
		};
		if !quiet {
			if self.busy.get() && self.current.get() == idx {
				self.hold_page(idx);
			} else {
				page.set_busy(false);
			}
		}
		self.loading.borrow_mut().remove(id);
		match res {
			Ok(()) => {
				if fresh {
					self.loaded.borrow_mut().insert(id);
				}
				frame.show_content();
			}
			Err(e) if quiet => {
				frame.show_content();
				if fresh {
					self.toast(&format!("{}: {e:#}", page.title()), true);
				}
			}
			Err(e) => frame.show_error(&format!("{e:#}")),
		}
		self.update_dirty();
	}

	async fn reload(self: &Rc<Self>) {
		if self.busy.get() {
			return;
		}
		if self.any_dirty() && self.showing_device() {
			self.toast(DIRTY_TOOLTIP, false);
			return;
		}
		match self.ctx.worker.info().await {
			Ok(info) => self.opened(info),
			Err(_) => {
				let path = self.device_path();
				self.refresh_devices(path).await;
			}
		}
	}

	async fn switch_profile(self: &Rc<Self>, p: u8) {
		if p == self.ctx.profile() {
			return;
		}
		if self.any_dirty() || self.busy.get() {
			self.show_profile(self.ctx.profile());
			self.toast(DIRTY_TOOLTIP, false);
			return;
		}
		self.set_busy(true);
		let res = self.ctx.worker.call(move |d| d.set_active_profile(p)).await;
		self.set_busy(false);
		match res {
			Ok(()) => self.adopt_profile(p),
			Err(e) => {
				self.show_profile(self.ctx.profile());
				self.toast(&format!("{e:#}"), true);
			}
		}
	}

	async fn apply_all(self: &Rc<Self>) -> bool {
		if self.busy.get() || self.applying.get() {
			return false;
		}
		let dirty = self.dirty_pages();
		if dirty.is_empty() {
			return true;
		}
		self.set_applying(true);
		self.set_busy(true);
		let mut done = Vec::new();
		let mut failure = None;
		for page in &dirty {
			match page.clone().apply().await {
				Ok(()) => done.push(page.clone()),
				Err(e) => {
					failure = Some(format!("{}: {e:#}", page.title()));
					break;
				}
			}
		}
		self.set_busy(false);
		self.set_applying(false);
		for page in &done {
			self.reload_page(page, true).await;
		}
		self.refresh_info().await;
		self.reload_current_if_stale().await;
		self.update_dirty();
		self.start_prefetch();
		match failure {
			Some(msg) => {
				self.toast(&msg, true);
				false
			}
			None => {
				self.toast("Changes applied", false);
				true
			}
		}
	}

	async fn reload_current_if_stale(self: &Rc<Self>) {
		let cur = self.current.get();
		let Some(page) = self.pages.get(cur).cloned() else {
			return;
		};
		if page.dirty()
			|| self.loaded.borrow().contains(page.id())
			|| !self.showing_device()
			|| !self.reachable(page.as_ref())
		{
			return;
		}
		self.load_page(page, true).await;
	}

	async fn discard_all(self: &Rc<Self>) {
		for page in &self.dirty_pages() {
			self.reload_page(page, true).await;
		}
		self.update_dirty();
	}

	async fn reload_page(self: &Rc<Self>, page: &Rc<dyn Page>, quiet: bool) {
		if let Some(idx) = self.pages.iter().position(|p| p.id() == page.id()) {
			self.forget(idx);
		}
		self.load_page(page.clone(), quiet).await;
	}

	fn stop_events(&self) {
		self.events.replace(None);
	}

	fn start_events(self: &Rc<Self>, info: &DevInfo) {
		if self
			.events
			.borrow()
			.as_ref()
			.is_some_and(|w| w.running() && w.path() == info.path)
		{
			return;
		}
		self.stop_events();
		let weak = Rc::downgrade(self);
		let watch = EventWatch::start(info.vid, info.pid, info.path.clone(), move |c| {
			if let Some(a) = weak.upgrade() {
				a.on_device_changes(c);
			}
		});
		self.events.replace(Some(watch));
	}

	fn on_device_changes(self: &Rc<Self>, c: Changes) {
		if self.ctx.info.borrow().is_none() {
			return;
		}
		if c.gone {
			self.detach();
			self.outer.set_visible_child_name(SEARCHING);
			self.toast("The device was disconnected", false);
			self.spawn(move |a| async move { a.refresh_devices(None).await });
			return;
		}
		if let Some((speed, ratio)) = c.preview {
			if let Some(p) = self.pages.get(self.current.get()) {
				p.live_preview(speed, ratio);
			}
		}
		if let Some(connected) = c.link.filter(|l| *l != self.mouse_online()) {
			self.on_link(connected);
			return;
		}
		if let Some(b) = c.battery {
			if let Some(i) = self.ctx.info.borrow_mut().as_mut() {
				i.battery = Some(b);
			}
			self.set_battery(Some(b));
		}
		let profile = c.profile.filter(|p| *p > 0);
		if self.busy.get() || Instant::now() < self.ignore_events_until.get() {
			if profile.is_some_and(|p| p != self.ctx.profile()) {
				self.verify_profile();
			}
			return;
		}
		if c.battery.is_some() {
			self.mark_stale(&["overview"]);
		}
		if let Some(p) = profile {
			self.device_switched_profile(p);
			if p != self.ctx.profile() {
				return;
			}
		}
		if c.settings {
			let ids: Vec<&'static str> = self.pages.iter().map(|p| p.id()).collect();
			if self.mark_stale(&ids) {
				self.toast("Mouse settings changed on the device", false);
			}
		}
	}

	fn mark_stale(self: &Rc<Self>, ids: &[&'static str]) -> bool {
		let mut skipped_dirty = false;
		for (i, page) in self.pages.iter().enumerate() {
			if !ids.contains(&page.id()) {
				continue;
			}
			if page.dirty() {
				skipped_dirty = true;
				continue;
			}
			self.forget(i);
		}
		let cur = self.current.get();
		if let Some(page) = self.pages.get(cur) {
			if ids.contains(&page.id()) && !page.dirty() && self.showing_main() {
				self.select_page(cur, true);
			}
		}
		skipped_dirty
	}

	fn on_link(self: &Rc<Self>, connected: bool) {
		if self.any_dirty() {
			if let Some(i) = self.ctx.info.borrow_mut().as_mut() {
				i.mouse_online = connected;
			}
			self.apply_online();
			if !connected {
				self.set_battery(None);
			}
			self.toast(
				if connected {
					"Mouse reconnected; apply or discard changes to reload"
				} else {
					"Mouse disconnected"
				},
				false,
			);
			self.select_page(self.current.get(), true);
			return;
		}
		let path = self.device_path();
		self.spawn(move |a| async move {
			if connected {
				glib::timeout_future(Duration::from_millis(500)).await;
			}
			a.open(path).await;
		});
	}

	async fn reopen_after_reset(self: &Rc<Self>) {
		let path = self.device_path();
		self.discard_all().await;
		self.detach();
		self.outer.set_visible_child_name(SEARCHING);
		glib::timeout_future(Duration::from_millis(800)).await;
		self.refresh_devices(path).await;
	}
}

fn show_about(window: &adw::ApplicationWindow) {
	let about = adw::AboutDialog::builder()
		.application_name("WLmouse")
		.application_icon("input-mouse-symbolic")
		.version(env!("CARGO_PKG_VERSION"))
		.comments(env!("CARGO_PKG_DESCRIPTION"))
		.license_type(gtk::License::Agpl30)
		.website(env!("CARGO_PKG_REPOSITORY"))
		.issue_url(format!("{}/issues", env!("CARGO_PKG_REPOSITORY")))
		.build();
	about.present(Some(window));
}

fn pending_text(titles: &[&str], profile: Option<u8>) -> String {
	let mut text = format!("Unsaved changes in {}", titles.join(", "));
	if let Some(p) = profile {
		text.push_str(&format!(" for profile {p}"));
	}
	text
}

fn header_subtitle(conn: Option<Conn>, battery: Option<(u8, bool)>) -> String {
	let mut parts = vec![conn_title(conn).to_string()];
	if let Some((pct, charging)) = battery {
		parts.push(fmt_unit(pct, "%"));
		match status(pct, charging, conn) {
			Status::Charging => parts.push("Charging".to_string()),
			Status::Full => parts.push("Full".to_string()),
			Status::Discharging => {}
		}
	}
	parts.join(" · ")
}

#[cfg(test)]
mod tests {
	use super::{header_subtitle, pending_text};
	use crate::models::Conn;

	#[test]
	fn pending_text_names_the_profile_when_the_mouse_is_on_another() {
		assert_eq!(
			pending_text(&["Buttons", "Sensor"], None),
			"Unsaved changes in Buttons, Sensor"
		);
		assert_eq!(
			pending_text(&["Buttons"], Some(1)),
			"Unsaved changes in Buttons for profile 1"
		);
	}

	#[test]
	fn subtitle_joins_connection_and_battery() {
		assert_eq!(header_subtitle(Some(Conn::Dongle8k), None), "8K Dongle");
		assert_eq!(
			header_subtitle(Some(Conn::Dongle8k), Some((90, false))),
			"8K Dongle · 90\u{202F}%"
		);
		assert_eq!(
			header_subtitle(Some(Conn::Wired), Some((99, true))),
			"Wired · 99\u{202F}% · Charging"
		);
		assert_eq!(
			header_subtitle(Some(Conn::Wired), Some((100, false))),
			"Wired · 100\u{202F}% · Full"
		);
	}
}
