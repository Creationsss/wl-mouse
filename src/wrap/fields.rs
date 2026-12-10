use anyhow::{bail, Context, Result};

use super::mouse::Mouse;
use super::request::Targets;
use crate::device::ProfileSnapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
	Rate,
	Dpi,
	Lod,
	Debounce,
	Hyper,
	Turbo,
}

pub(super) const ALL_FIELDS: [Field; 6] = [
	Field::Rate,
	Field::Dpi,
	Field::Lod,
	Field::Debounce,
	Field::Hyper,
	Field::Turbo,
];

impl Field {
	pub(super) fn label(self) -> &'static str {
		match self {
			Field::Rate => "Polling rate",
			Field::Dpi => "DPI",
			Field::Lod => "LOD",
			Field::Debounce => "Debounce",
			Field::Hyper => "High-speed mode",
			Field::Turbo => "Turbo mode",
		}
	}

	pub(super) fn present(self, v: &ProfileSnapshot) -> bool {
		match self {
			Field::Rate => v.polling_rate.is_some(),
			Field::Dpi => v.dpi.is_some(),
			Field::Lod => v.lod.is_some(),
			Field::Debounce => v.debounce.is_some(),
			Field::Hyper => v.hyper_mode.is_some(),
			Field::Turbo => v.turbo_mode.is_some(),
		}
	}

	pub(super) fn differs(self, a: &ProfileSnapshot, b: &ProfileSnapshot) -> bool {
		match self {
			Field::Rate => a.polling_rate != b.polling_rate,
			Field::Dpi => a.dpi != b.dpi,
			Field::Lod => match (a.lod, b.lod) {
				(Some(x), Some(y)) => (x.0 - y.0).abs() > 0.005 || x.1 != y.1,
				(x, y) => x.is_some() != y.is_some(),
			},
			Field::Debounce => a.debounce != b.debounce,
			Field::Hyper => a.hyper_mode != b.hyper_mode,
			Field::Turbo => a.turbo_mode != b.turbo_mode,
		}
	}

	pub(super) fn show(self, v: &ProfileSnapshot) -> String {
		let onoff = |b: Option<bool>| match b {
			Some(true) => "on".to_string(),
			Some(false) => "off".to_string(),
			None => "?".to_string(),
		};
		match self {
			Field::Rate => v.polling_rate.map_or("?".into(), |r| format!("{r} Hz")),
			Field::Dpi => v.dpi.as_ref().map_or("?".into(), |(a, s)| {
				let list: Vec<String> = s
					.iter()
					.map(|&(x, y)| {
						if x == y {
							x.to_string()
						} else {
							format!("{x}x{y}")
						}
					})
					.collect();
				format!("{} (stage {a})", list.join("/"))
			}),
			Field::Lod => v.lod.map_or("?".into(), |(l, _)| format!("{l}mm")),
			Field::Debounce => v.debounce.map_or("?".into(), |d| format!("{d}ms")),
			Field::Hyper => onoff(v.hyper_mode),
			Field::Turbo => onoff(v.turbo_mode),
		}
	}

	pub(super) fn write<M: Mouse + ?Sized>(self, m: &M, p: u8, v: &ProfileSnapshot) -> Result<()> {
		match self {
			Field::Rate => v.polling_rate.map_or(Ok(()), |r| m.set_polling_rate(p, r)),
			Field::Dpi => match &v.dpi {
				Some((active, stages)) => {
					m.set_dpi_stages(p, stages)?;
					m.set_active_dpi(p, *active)
				}
				None => Ok(()),
			},
			Field::Lod => v.lod.map_or(Ok(()), |(l, mode)| m.set_lod(p, l, mode)),
			Field::Debounce => v.debounce.map_or(Ok(()), |d| m.set_debounce(p, d.min(15))),
			Field::Hyper => v.hyper_mode.map_or(Ok(()), |b| m.set_hyper_mode(p, b)),
			Field::Turbo => v.turbo_mode.map_or(Ok(()), |b| m.set_turbo_mode(p, b)),
		}
	}
}

pub(super) fn write_order(target: &ProfileSnapshot) -> [Field; 6] {
	if target.hyper_mode == Some(true) {
		ALL_FIELDS
	} else {
		[
			Field::Turbo,
			Field::Hyper,
			Field::Rate,
			Field::Dpi,
			Field::Lod,
			Field::Debounce,
		]
	}
}

pub(super) fn empty_values(profile: u8) -> ProfileSnapshot {
	ProfileSnapshot {
		profile,
		polling_rate: None,
		dpi: None,
		lod: None,
		debounce: None,
		angle_snap: None,
		motion_sync: None,
		angle_tune: None,
		ripple_control: None,
		sleep_time: None,
		hyper_mode: None,
		turbo_mode: None,
	}
}

pub(super) fn fields_of(v: &ProfileSnapshot) -> Vec<Field> {
	ALL_FIELDS.into_iter().filter(|f| f.present(v)).collect()
}

pub(super) fn read_current<M: Mouse + ?Sized>(
	m: &M,
	p: u8,
	t: &Targets,
) -> Result<ProfileSnapshot> {
	let mut v = empty_values(p);
	if t.rate.is_some() {
		v.polling_rate = Some(m.polling_rate(p).context("reading polling rate")?);
	}
	if t.dpi.is_some() {
		let (active, stages) = m.dpi_stages(p).context("reading DPI stages")?;
		if stages.is_empty() {
			bail!("the mouse reported no DPI stages");
		}
		v.dpi = Some((active, stages));
	}
	if t.lod.is_some() {
		v.lod = Some(m.lod(p).context("reading LOD")?);
	}
	if t.debounce.is_some() {
		v.debounce = Some(m.debounce(p).context("reading debounce")?);
	}
	if t.high_speed || t.turbo {
		v.hyper_mode = Some(m.hyper_mode(p).context("reading high-speed mode")?);
	}
	if t.turbo {
		v.turbo_mode = Some(m.turbo_mode(p).context("reading turbo mode")?);
	}
	Ok(v)
}

pub(super) fn scale_stage(
	(x, y): (u16, u16),
	dpi: u16,
	(min, max, step): (u16, u16, u16),
) -> (u16, u16) {
	if x == 0 || x == y {
		return (dpi, dpi);
	}
	let step = u32::from(step.max(1));
	let raw = (u32::from(dpi) * u32::from(y) + u32::from(x) / 2) / u32::from(x);
	let rounded = (raw + step / 2) / step * step;
	let y = rounded.clamp(u32::from(min), u32::from(max)) as u16;
	(dpi, y)
}

pub(super) fn desired(
	cur: &ProfileSnapshot,
	t: &Targets,
	limits: (u16, u16, u16),
) -> ProfileSnapshot {
	let mut w = cur.clone();
	if let Some(r) = t.rate {
		w.polling_rate = Some(r);
	}
	if let (Some(d), Some((active, stages))) = (t.dpi, &cur.dpi) {
		let stages = stages.iter().map(|&s| scale_stage(s, d, limits)).collect();
		w.dpi = Some((*active, stages));
	}
	if let Some(l) = t.lod {
		w.lod = Some(l);
	}
	if let Some(d) = t.debounce {
		w.debounce = Some(d);
	}
	if t.high_speed || t.turbo {
		w.hyper_mode = Some(true);
	}
	if t.turbo {
		w.turbo_mode = Some(true);
	}
	w
}

#[derive(Debug)]
pub(super) struct ApplyFailure {
	pub(super) field: Field,
	pub(super) error: anyhow::Error,
	pub(super) rollback: Vec<String>,
}

pub(super) fn apply_values<M: Mouse + ?Sized>(
	m: &M,
	p: u8,
	from: &ProfileSnapshot,
	to: &ProfileSnapshot,
) -> std::result::Result<Vec<String>, ApplyFailure> {
	let mut done = Vec::new();
	let mut changes = Vec::new();
	for f in write_order(to) {
		if !f.present(to) || !f.differs(from, to) {
			continue;
		}
		if let Err(error) = f.write(m, p, to) {
			let rollback = restore_fields(m, p, from, &done);
			return Err(ApplyFailure {
				field: f,
				error,
				rollback,
			});
		}
		done.push(f);
		changes.push(format!("{}: {} -> {}", f.label(), f.show(from), f.show(to)));
	}
	Ok(changes)
}

pub(super) fn restore_fields<M: Mouse + ?Sized>(
	m: &M,
	p: u8,
	v: &ProfileSnapshot,
	fields: &[Field],
) -> Vec<String> {
	write_order(v)
		.into_iter()
		.filter(|f| fields.contains(f) && f.present(v))
		.filter_map(|f| {
			f.write(m, p, v)
				.err()
				.map(|e| format!("profile {p} {}: {e:#}", f.label()))
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::wrap::fake::Fake;

	const LIMITS: (u16, u16, u16) = (50, 26000, 50);

	fn all_targets() -> Targets {
		Targets {
			rate: Some(8000),
			dpi: Some(3200),
			lod: Some((2.0, 0)),
			debounce: Some(0),
			high_speed: true,
			turbo: true,
		}
	}

	#[test]
	fn apply_and_restore_round_trip() {
		let m = Fake::new();
		let t = all_targets();
		let cur = read_current(&m, 1, &t).unwrap();
		let want = desired(&cur, &t, LIMITS);
		let changes = apply_values(&m, 1, &cur, &want).unwrap();
		assert_eq!(changes.len(), 6);
		assert_eq!(
			*m.writes.borrow(),
			["rate", "stages", "active", "lod", "debounce", "hyper", "turbo"]
		);
		assert_eq!(*m.rate.borrow(), 8000);
		assert_eq!(
			*m.dpi.borrow(),
			(2, vec![(3200, 3200), (3200, 6400), (3200, 3200)])
		);
		m.writes.borrow_mut().clear();
		let errs = restore_fields(&m, 1, &cur, &ALL_FIELDS);
		assert!(errs.is_empty());
		assert_eq!(
			*m.writes.borrow(),
			["turbo", "hyper", "rate", "stages", "active", "lod", "debounce"]
		);
		assert_eq!(read_current(&m, 1, &t).unwrap(), cur);
	}

	#[test]
	fn apply_skips_unchanged() {
		let m = Fake::new();
		let t = Targets {
			rate: Some(1000),
			debounce: Some(2),
			..Default::default()
		};
		let cur = read_current(&m, 1, &t).unwrap();
		let changes = apply_values(&m, 1, &cur, &desired(&cur, &t, LIMITS)).unwrap();
		assert_eq!(changes, ["Debounce: 4ms -> 2ms"]);
		assert_eq!(*m.writes.borrow(), ["debounce"]);
	}

	#[test]
	fn apply_failure_rolls_back() {
		let m = Fake::new();
		*m.fail_on.borrow_mut() = Some("lod");
		let t = all_targets();
		let cur = read_current(&m, 1, &t).unwrap();
		let err = apply_values(&m, 1, &cur, &desired(&cur, &t, LIMITS)).unwrap_err();
		assert_eq!(err.field, Field::Lod);
		assert!(err.rollback.is_empty());
		assert_eq!(*m.rate.borrow(), 1000);
		assert_eq!(
			*m.dpi.borrow(),
			(2, vec![(400, 400), (800, 1600), (1600, 1600)])
		);
		assert!(!*m.hyper.borrow());
	}

	#[test]
	fn restore_tries_everything() {
		let m = Fake::new();
		let mut v = empty_values(1);
		v.polling_rate = Some(500);
		v.debounce = Some(8);
		v.hyper_mode = Some(false);
		*m.fail_on.borrow_mut() = Some("rate");
		let errs = restore_fields(&m, 1, &v, &ALL_FIELDS);
		assert_eq!(errs.len(), 1);
		assert!(errs[0].contains("Polling rate"));
		assert_eq!(*m.debounce.borrow(), 8);
		assert_eq!(*m.writes.borrow(), ["hyper", "debounce"]);
	}

	#[test]
	fn stage_scaling() {
		assert_eq!(scale_stage((800, 800), 1600, LIMITS), (1600, 1600));
		assert_eq!(scale_stage((800, 1600), 1600, LIMITS), (1600, 3200));
		assert_eq!(scale_stage((800, 1000), 1000, LIMITS), (1000, 1250));
		assert_eq!(scale_stage((400, 100), 100, LIMITS), (100, 50));
		assert_eq!(scale_stage((100, 30000), 26000, LIMITS), (26000, 26000));
	}
}
