use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::keys;

const USAGE_ESC: u8 = 41;
const USAGE_BACKSPACE: u8 = 42;

pub(super) fn event_usage(keyval: gdk::Key, keycode: u32) -> Option<u8> {
	keycode
		.checked_sub(8)
		.and_then(keys::usage_from_evdev)
		.or_else(|| keyval.name().and_then(|n| keys::usage_from_gdk_name(&n)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Capture {
	Clear,
	Set(u8, u8),
}

#[derive(Default)]
struct CaptureState {
	mods: u8,
	finished: bool,
}

impl CaptureState {
	fn press(&mut self, usage: u8) -> Option<Option<Capture>> {
		if self.finished {
			return None;
		}
		let res = self.press_inner(usage);
		self.finished = res.is_some();
		res
	}

	fn press_inner(&mut self, usage: u8) -> Option<Option<Capture>> {
		if self.mods == 0 && usage == USAGE_ESC {
			return Some(None);
		}
		if self.mods == 0 && usage == USAGE_BACKSPACE {
			return Some(Some(Capture::Clear));
		}
		match keys::modifier_usage_bit(usage) {
			Some(bit) => {
				self.mods |= bit;
				None
			}
			None => Some(Some(Capture::Set(self.mods, usage))),
		}
	}

	fn release(&mut self, usage: u8) -> Option<Capture> {
		if self.finished || keys::modifier_usage_bit(usage).is_none() || self.mods == 0 {
			return None;
		}
		self.finished = true;
		Some(Capture::Set(self.mods, 0))
	}

	fn preview(&self) -> String {
		if self.mods == 0 {
			String::new()
		} else {
			format!("{}+…", keys::shortcut_label(self.mods, 0))
		}
	}
}

pub(super) fn record_shortcut(parent: &impl IsA<gtk::Widget>, done: impl Fn(Capture) + 'static) {
	let dialog = adw::Dialog::new();
	dialog.set_title("Record Shortcut");
	dialog.set_content_width(360);
	let title = gtk::Label::new(Some("Press a key combination"));
	title.add_css_class("title-2");
	title.set_wrap(true);
	title.set_justify(gtk::Justification::Center);
	let hint = gtk::Label::new(Some("Press Esc to cancel or Backspace to clear"));
	hint.add_css_class("dimmed");
	hint.set_wrap(true);
	hint.set_justify(gtk::Justification::Center);
	let preview = gtk::Label::new(None);
	preview.add_css_class("heading");
	preview.add_css_class("accent");
	let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
	body.set_margin_top(12);
	body.set_margin_bottom(36);
	body.set_margin_start(24);
	body.set_margin_end(24);
	body.append(&title);
	body.append(&hint);
	body.append(&preview);
	let header = adw::HeaderBar::new();
	header.set_show_title(false);
	let tv = adw::ToolbarView::new();
	tv.add_top_bar(&header);
	tv.set_content(Some(&body));
	dialog.set_child(Some(&tv));

	let state = Rc::new(RefCell::new(CaptureState::default()));
	let done = Rc::new(done);
	let keyc = gtk::EventControllerKey::new();
	keyc.set_propagation_phase(gtk::PropagationPhase::Capture);
	{
		let (state, done, dialog, preview) =
			(state.clone(), done.clone(), dialog.clone(), preview.clone());
		keyc.connect_key_pressed(move |_, keyval, code, _| {
			let Some(u) = event_usage(keyval, code) else {
				return glib::Propagation::Stop;
			};
			let res = state.borrow_mut().press(u);
			match res {
				Some(result) => {
					dialog.close();
					if let Some(c) = result {
						done(c);
					}
				}
				None => preview.set_text(&state.borrow().preview()),
			}
			glib::Propagation::Stop
		});
	}
	{
		let (state, done, dialog) = (state.clone(), done.clone(), dialog.clone());
		keyc.connect_key_released(move |_, keyval, code, _| {
			let Some(u) = event_usage(keyval, code) else {
				return;
			};
			let res = state.borrow_mut().release(u);
			if let Some(c) = res {
				dialog.close();
				done(c);
			}
		});
	}
	dialog.add_controller(keyc);
	dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn capture_keys() {
		let mut c = CaptureState::default();
		assert_eq!(c.press(USAGE_ESC), Some(None));
		assert_eq!(c.press(4), None);
		assert_eq!(
			CaptureState::default().press(USAGE_BACKSPACE),
			Some(Some(Capture::Clear))
		);
		let mut c = CaptureState::default();
		assert_eq!(c.press(0xE0), None);
		assert_eq!(c.preview(), "Ctrl+…");
		assert_eq!(c.press(0xE1), None);
		assert_eq!(c.press(6), Some(Some(Capture::Set(0x03, 6))));
		assert_eq!(c.release(0xE0), None);
		let mut c = CaptureState::default();
		assert_eq!(c.press(0xE0), None);
		assert_eq!(
			c.press(USAGE_ESC),
			Some(Some(Capture::Set(0x01, USAGE_ESC)))
		);
		let mut c = CaptureState::default();
		assert_eq!(c.press(0xE0), None);
		assert_eq!(c.release(0xE0), Some(Capture::Set(0x01, 0)));
		assert_eq!(CaptureState::default().release(0xE0), None);
		assert_eq!(CaptureState::default().release(4), None);
	}
}
