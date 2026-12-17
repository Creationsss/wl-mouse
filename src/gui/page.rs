use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use anyhow::Result;
use gtk::glib;
use gtk::prelude::*;

use super::worker::{DevInfo, Worker};

pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;
type Callback = RefCell<Option<Rc<dyn Fn()>>>;
type ToastCallback = RefCell<Option<Rc<dyn Fn(String, bool)>>>;
type NavigateCallback = RefCell<Option<Rc<dyn Fn(&str)>>>;
type ProfileCallback = RefCell<Option<Rc<dyn Fn(u8)>>>;
type MacroCallback = RefCell<Option<Rc<dyn Fn(u16, Option<&str>)>>>;

pub struct Ctx {
	pub worker: Worker,
	pub info: RefCell<Option<DevInfo>>,
	pub profile: Cell<u8>,
	pub on_dirty: Callback,
	pub on_toast: ToastCallback,
	pub on_reopen: Callback,
	pub on_invalidate: Callback,
	pub on_navigate: NavigateCallback,
	pub on_switch_profile: ProfileCallback,
	pub on_macro_changed: MacroCallback,
}

impl Ctx {
	pub fn new(worker: Worker) -> Rc<Self> {
		Rc::new(Self {
			worker,
			info: RefCell::new(None),
			profile: Cell::new(1),
			on_dirty: RefCell::new(None),
			on_toast: RefCell::new(None),
			on_reopen: RefCell::new(None),
			on_invalidate: RefCell::new(None),
			on_navigate: RefCell::new(None),
			on_switch_profile: RefCell::new(None),
			on_macro_changed: RefCell::new(None),
		})
	}

	pub fn info(&self) -> Option<DevInfo> {
		self.info.borrow().clone()
	}

	pub fn profile(&self) -> u8 {
		self.profile.get()
	}

	pub fn dirty_changed(&self) {
		let cb = self.on_dirty.borrow().clone();
		if let Some(cb) = cb {
			cb();
		}
	}

	pub fn saved_in_profile_caption(&self) -> String {
		format!("Saved in profile {}", self.profile())
	}

	pub fn toast(&self, msg: impl Into<String>) {
		self.send_toast(msg.into(), false);
	}

	pub fn error_toast(&self, msg: impl Into<String>) {
		self.send_toast(msg.into(), true);
	}

	fn send_toast(&self, msg: String, error: bool) {
		let cb = self.on_toast.borrow().clone();
		if let Some(cb) = cb {
			cb(msg, error);
		}
	}

	pub fn switch_profile(&self, profile: u8) {
		let cb = self.on_switch_profile.borrow().clone();
		if let Some(cb) = cb {
			cb(profile);
		}
	}

	pub fn macro_changed(&self, id: u16, name: Option<&str>) {
		let cb = self.on_macro_changed.borrow().clone();
		if let Some(cb) = cb {
			cb(id, name);
		}
	}

	pub fn navigate(&self, id: &str) {
		let cb = self.on_navigate.borrow().clone();
		if let Some(cb) = cb {
			cb(id);
		}
	}

	pub fn invalidate_others(&self) {
		let cb = self.on_invalidate.borrow().clone();
		if let Some(cb) = cb {
			cb();
		}
	}

	pub fn request_reopen(&self) {
		let cb = self.on_reopen.borrow().clone();
		if let Some(cb) = cb {
			cb();
		}
	}

	pub fn error(&self, err: &anyhow::Error) {
		self.error_toast(format!("{err:#}"));
	}

	pub fn spawn<F: Future<Output = ()> + 'static>(&self, f: F) {
		glib::spawn_future_local(f);
	}
}

pub trait Page {
	fn id(&self) -> &'static str;
	fn title(&self) -> &'static str;
	fn icon(&self) -> &'static str;
	fn widget(&self) -> gtk::Widget;

	fn supported(&self, _info: &DevInfo) -> bool {
		true
	}

	fn needs_mouse(&self) -> bool {
		true
	}

	fn load(self: Rc<Self>) -> LocalFuture<Result<()>>;

	fn dirty(&self) -> bool {
		false
	}

	fn apply(self: Rc<Self>) -> LocalFuture<Result<()>> {
		Box::pin(async { Ok(()) })
	}

	fn set_busy(&self, busy: bool) {
		self.widget().set_sensitive(!busy);
	}

	fn leave(&self) {}

	fn macro_changed(&self, _id: u16, _name: Option<&str>) {}

	fn live_preview(&self, _speed: u16, _ratio: f64) {}
}
