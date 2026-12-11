use crate::device::Device;
use crate::models::Model;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScreenKind {
	Rect { w: u16, h: u16 },
	Round { w: u16, h: u16 },
}

impl ScreenKind {
	pub fn limit_kb(self) -> usize {
		match self {
			ScreenKind::Rect { .. } => 13 * 1024,
			ScreenKind::Round { .. } => 650,
		}
	}
}

pub(super) fn screen_kind(dev: &Device) -> Option<ScreenKind> {
	kind_for_model(dev.model()?)
}

pub(crate) fn kind_for_model(m: &Model) -> Option<ScreenKind> {
	if m.is_folder("WL_X_V2") {
		let (w, h) = m.screen_size().unwrap_or((320, 170));
		return Some(ScreenKind::Rect { w, h });
	}
	if m.screen() {
		let (w, h) = m.screen_size().unwrap_or((360, 360));
		return Some(ScreenKind::Round { w, h });
	}
	None
}
