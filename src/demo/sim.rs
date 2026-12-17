use std::collections::HashMap;
use std::time::Duration;

use super::DemoConfig;
use crate::consts::{REPORT_SIZE, WL_VID};
use crate::extras::{
	build_set_brightness, build_set_dpi_colors, build_set_light_effect, build_set_profile_name,
	build_toggle_set, build_write_mouse_pid, encode_profile_name, snap_dpi, COMBINE, DPI_INDICATOR,
	DPI_XY,
};
use crate::models::Conn;
use crate::protocol::*;

const MOUSE: u8 = 0x02;
const DONGLE: u8 = 0x00;
const RECEIVER: u8 = 0x01;
const PROFILE_NAMES: [&str; 3] = ["Default", "FPS", "Desktop"];
const SERIAL: &[u8; 15] = b"WLDEMO000000001";
const MOUSE_FW: [u8; 4] = [0, 0, 1, 30];
const DONGLE_FW: [u8; 4] = [0, 0, 1, 12];
const BATTERY: u8 = 72;
const STAGES: [u16; 5] = [400, 800, 1600, 3200, 6400];
const ACTIVE_STAGE: u8 = 2;
const STAGE_COLORS: [[u8; 3]; 5] = [
	[0xE0, 0x1B, 0x24],
	[0xFF, 0x78, 0x00],
	[0xF6, 0xD3, 0x2D],
	[0x33, 0xD1, 0x7A],
	[0x35, 0x84, 0xE4],
];
const LIGHT_RGB: [u8; 3] = [0x35, 0x84, 0xE4];
const DYNAMIC_POINTS: [(u16, u16); 3] = [(0, 100), (30, 125), (60, 150)];
const MACRO_SLOTS: usize = 4;
const MACRO_MAX_BYTES: usize = 0xFFFF;
const NO_MACRO_MODELS: [&str; 1] = ["BEAST MINI PRO"];
const MACRO_NAME: &str = "Reload";
const MACRO_EVENTS: [&str; 7] = [
	"+r",
	"30ms",
	"-r",
	"200ms",
	"+mouse:left",
	"20ms",
	"-mouse:left",
];

type Key = (u8, u8, u8, Vec<u8>);

#[derive(Clone, Default)]
struct MacroSlot {
	name: Vec<u8>,
	data: Vec<u8>,
}

pub struct DemoMouse {
	cfg: DemoConfig,
	new_proto: bool,
	store: HashMap<Key, Buf>,
	macros: Vec<MacroSlot>,
	reply: Buf,
	latency: bool,
	ticks: u64,
}

fn packet(dev: u8, page: u8, cmd: u8, data: &[u8]) -> Buf {
	let mut buf = base(dev, data.len() as u8, page, cmd);
	buf[6..6 + data.len()].copy_from_slice(data);
	buf
}

fn to_buf(v: Vec<u8>) -> Buf {
	let mut buf = [0u8; REPORT_SIZE];
	let n = v.len().min(REPORT_SIZE);
	buf[..n].copy_from_slice(&v[..n]);
	buf
}

fn be32(b: &[u8]) -> usize {
	u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
}

#[cfg(feature = "gui")]
fn curve_at(points: &[(f64, f64)], speed: f64) -> f64 {
	let Some(i) = points.iter().position(|p| p.0 >= speed) else {
		return points.last().map_or(1.0, |p| p.1);
	};
	let (s1, r1) = points[i];
	if i == 0 || s1 == speed {
		return r1;
	}
	let (s0, r0) = points[i - 1];
	r0 + (r1 - r0) * (speed - s0) / (s1 - s0)
}

impl DemoMouse {
	pub fn new(cfg: &DemoConfig) -> Self {
		let mut m = DemoMouse {
			cfg: cfg.clone(),
			new_proto: cfg.model.is_new_protocol.trim() != "0",
			store: HashMap::new(),
			macros: Vec::new(),
			reply: [0; REPORT_SIZE],
			latency: true,
			ticks: 0,
		};
		m.factory_reset();
		m
	}

	#[cfg(test)]
	pub fn without_latency(mut self) -> Self {
		self.latency = false;
		self
	}

	pub fn send(&mut self, req: &Buf) {
		if self.latency {
			self.ticks = self.ticks.wrapping_add(1);
			std::thread::sleep(Duration::from_millis(2 + self.ticks * 7 % 4));
		}
		self.reply = self.handle(req);
	}

	pub fn recv(&mut self) -> Buf {
		self.reply
	}

	fn wired(&self) -> bool {
		self.cfg.conn == Conn::Wired
	}

	fn key_len(&self, page: u8, cmd: u8) -> usize {
		match (page, cmd) {
			(0x00, 0x01 | 0x02 | 0x03 | 0x05 | 0x06 | 0x0A | 0x0B | 0x15 | 0x26) => 0,
			(0x05 | 0x06, _) => 0,
			(0x03, 0x00) | (0x02, 0x02) => 2,
			(0x03, 0x01) | (0x02, 0x04) | (0x01, 0x0D) => usize::from(self.new_proto),
			_ => 1,
		}
	}

	fn key(&self, req: &Buf) -> Key {
		let cmd = req[5] & 0x7F;
		let n = self.key_len(req[4], cmd);
		(req[2], req[4], cmd, req[6..6 + n].to_vec())
	}

	fn put(&mut self, buf: Buf) {
		let key = self.key(&buf);
		self.store.insert(key, buf);
	}

	fn supports(&self, page: u8, cmd: u8) -> bool {
		let m = &self.cfg.model;
		match (page, cmd) {
			(0x00, 0x00 | 0x0D) => true,
			(0x01, 0x17) => m.has_dpi_special(),
			(0x04, _) => !NO_MACRO_MODELS.contains(&m.model_en.as_str()),
			(0x05, 0x00 | 0x04 | 0x05 | 0x09) => m.screen(),
			_ => self
				.store
				.keys()
				.any(|(_, p, c, _)| (*p, *c) == (page, cmd)),
		}
	}

	#[cfg(feature = "gui")]
	pub fn preview_sample(&self, secs: f64) -> Option<(u16, f64)> {
		let read = |key: Key| self.store.get(&key);
		if read((MOUSE, 0x01, 0x1A, vec![0]))?[7] != 1 {
			return None;
		}
		let profile = read((MOUSE, 0x00, 0x05, vec![])).map_or(1, |b| b[6]);
		let speed = 60.0 * (1.0 - (secs * 1.5).cos());
		let ratio = read((MOUSE, 0x01, 0x1A, vec![profile]))
			.filter(|b| b[7] == 1)
			.map_or(1.0, |b| {
				let n = (b[9] as usize).min(5);
				let pts: Vec<(f64, f64)> = b[10..10 + 4 * n]
					.chunks_exact(4)
					.map(|c| {
						(
							u16::from_be_bytes([c[0], c[1]]) as f64,
							u16::from_be_bytes([c[2], c[3]]) as f64 / 100.0,
						)
					})
					.collect();
				curve_at(&pts, speed)
			});
		Some((speed.round() as u16, ratio))
	}

	fn handle(&mut self, req: &Buf) -> Buf {
		let mut resp = *req;
		if !self.supports(req[4], req[5] & 0x7F) {
			resp[0] = STATUS_UNSUPPORTED;
			return resp;
		}
		resp[0] = STATUS_OK;
		let (page, cmd) = (req[4], req[5]);
		match (page, cmd) {
			(0x04, _) => self.macro_cmd(req, &mut resp),
			(0x00, 0x00) => self.system(req),
			(0x00, 0x0D) => {
				for p in self.profile_packets(req[6]) {
					self.put(p);
				}
			}
			(0x01, 0x9A) => self.adaptive_get(req, &mut resp),
			_ if cmd & 0x80 != 0 => self.get(req, &mut resp),
			_ => self.put(*req),
		}
		resp
	}

	fn system(&mut self, req: &Buf) {
		if req[6] == 0xC0 && req[2] == MOUSE && req[7] == 1 {
			self.factory_reset();
		}
	}

	fn get(&self, req: &Buf, resp: &mut Buf) {
		let key = self.key(req);
		resp[6 + key.3.len()..].fill(0);
		if let Some(stored) = self.store.get(&key) {
			resp[6..].copy_from_slice(&stored[6..]);
		}
	}

	fn adaptive_get(&self, req: &Buf, resp: &mut Buf) {
		resp[7..].fill(0);
		let key = (req[2], 0x01, 0x1A, vec![req[6]]);
		if let Some(s) = self.store.get(&key) {
			let n = (s[9] as usize).min(5);
			resp[7] = s[7];
			resp[11] = n as u8;
			resp[12..12 + 4 * n].copy_from_slice(&s[10..10 + 4 * n]);
		}
	}

	fn slot(&mut self, id: u16) -> Option<&mut MacroSlot> {
		(id as usize)
			.checked_sub(1)
			.and_then(|i| self.macros.get_mut(i))
	}

	fn macro_cmd(&mut self, req: &Buf, resp: &mut Buf) {
		let id = u16::from_be_bytes([req[6], req[7]]);
		match req[5] {
			0x01 => {
				let size = be32(&req[8..12]);
				match self.slot(id) {
					Some(s) if size <= MACRO_MAX_BYTES => s.data = vec![0; size],
					_ => resp[0] = STATUS_UNSUPPORTED,
				}
			}
			0x02 => {
				if let Some(s) = self.slot(id) {
					*s = MacroSlot::default();
				}
			}
			0x03 => {
				let off = be32(&req[8..12]);
				let n = (req[12] as usize).min(REPORT_SIZE - 13);
				if off + n > MACRO_MAX_BYTES {
					resp[0] = STATUS_UNSUPPORTED;
				} else if let Some(s) = self.slot(id) {
					if s.data.len() < off + n {
						s.data.resize(off + n, 0);
					}
					s.data[off..off + n].copy_from_slice(&req[13..13 + n]);
				}
			}
			0x06 => {
				let n = (req[7] as usize).min(REPORT_SIZE - 8);
				let name = req[8..8 + n].to_vec();
				if let Some(s) = self.slot(req[6] as u16) {
					s.name = name;
				}
			}
			0x81 => {
				let size = self.slot(id).map(|s| s.data.len()).unwrap_or(0) as u32;
				resp[8..].fill(0);
				resp[8..12].copy_from_slice(&size.to_be_bytes());
			}
			0x83 => {
				let off = be32(&req[8..12]);
				let n = (req[12] as usize).min(REPORT_SIZE - 13);
				let data = self.slot(id).map(|s| s.data.as_slice()).unwrap_or_default();
				resp[13..].fill(0);
				for k in 0..n {
					resp[13 + k] = data.get(off + k).copied().unwrap_or(0);
				}
			}
			0x85 => {
				resp[8..].fill(0);
				let count = (id as usize).min(self.macros.len()).min(27);
				for i in 0..count {
					if !self.macros[i].data.is_empty() {
						let v = (i as u16 + 1).to_be_bytes();
						resp[10 + 2 * i..12 + 2 * i].copy_from_slice(&v);
					}
				}
			}
			0x86 => {
				let name = self
					.slot(req[6] as u16)
					.map(|s| s.name.as_slice())
					.unwrap_or_default();
				let n = name.len().min(REPORT_SIZE - 8);
				resp[7..].fill(0);
				resp[7] = n as u8;
				resp[8..8 + n].copy_from_slice(&name[..n]);
			}
			_ => {}
		}
	}

	fn polling_for(&self, profile: u8) -> u16 {
		let rates = self.cfg.model.polling_rates(self.cfg.conn);
		let best = rates
			.iter()
			.copied()
			.filter(|r| [1000, 2000, 4000, 8000].contains(r))
			.max()
			.unwrap_or(1000);
		match profile {
			1 => best,
			3 if rates.contains(&2000) => 2000,
			_ => 1000,
		}
	}

	fn profile_packets(&self, p: u8) -> Vec<Buf> {
		let m = &self.cfg.model;
		let limits = (50, m.dpi_max(), m.dpi_step());
		let stages: Vec<(u16, u16)> = STAGES
			.iter()
			.take(m.dpi_max_stages() as usize)
			.map(|&v| {
				let v = snap_dpi(v, limits);
				(v, v)
			})
			.collect();
		let lods = m.lod_options();
		let lod = if lods.iter().any(|l| (l - 1.0).abs() < 0.01) {
			1.0
		} else {
			lods.first().copied().unwrap_or(1.0)
		};
		let lod_mode = if m.lod_multi_gear() {
			LOD_MODE_STANDARD
		} else {
			LOD_MODE_PLAIN
		};
		let np = self.new_proto;
		let fps = p == 2;
		let mut out = vec![
			build_set_dpi_stages(p, &stages),
			build_set_active_dpi(p, ACTIVE_STAGE.min(stages.len() as u8)),
			build_set_dpi_colors(p, &STAGE_COLORS),
			build_set_lod(p, lod, lod_mode),
			build_set_debounce(p, if fps { 1 } else { 2 }),
			build_set_angle_snap(p, false),
			build_set_motion_sync(p, fps),
			build_set_ripple_control(p, false),
			build_set_hyper_mode(p, p != 3),
			build_set_turbo_mode(p, false),
			build_set_sleep_time(p, if p == 3 { 300 } else { 120 }),
		];
		if m.angle_tune() {
			out.push(build_set_angle_tune(p, 0));
		}
		for (has, toggle, on) in [
			(m.combine_key(), COMBINE, false),
			(m.dpi_indicator(), DPI_INDICATOR, true),
			(m.dpi_xy(), DPI_XY, false),
		] {
			if has {
				out.push(build_toggle_set(toggle.0, toggle.1, p, on, np));
			}
		}
		if m.sensor_perf() {
			out.push(crate::sensor::build_set_bhop(p, 0, 10));
			out.push(crate::sensor::build_set_cog(p, 0, 0));
		}
		if m.dynamic_dpi() {
			out.push(crate::sensor::build_set_adaptive(p, false, &DYNAMIC_POINTS));
		}
		out.extend(build_set_polling_rate(p, self.polling_for(p)));
		let dongle = m
			.has_receiver_keys()
			.then(|| m.receiver_key_binding_device_id());
		out.extend(crate::buttons::default_binding_packets(p, dongle));
		out
	}

	fn global_packets(&self) -> Vec<Buf> {
		let m = &self.cfg.model;
		let mut sn = vec![0u8, 0];
		sn.extend_from_slice(SERIAL);
		let mut out = vec![
			packet(MOUSE, 0x00, 0x01, &MOUSE_FW),
			packet(DONGLE, 0x00, 0x01, &DONGLE_FW),
			packet(RECEIVER, 0x00, 0x01, &DONGLE_FW),
			packet(MOUSE, 0x00, 0x03, &[u8::from(self.wired()), BATTERY]),
			packet(MOUSE, 0x00, 0x02, &sn),
			packet(MOUSE, 0x00, 0x06, &[PROFILE_NAMES.len() as u8]),
			packet(RECEIVER, 0x00, 0x15, &[0xFF]),
			build_set_profile_id(1),
			build_write_mouse_pid(RECEIVER, WL_VID, m.wired_pid().unwrap_or(0)),
		];
		if m.dynamic_dpi() {
			out.push(crate::sensor::build_set_adaptive(0, false, &[]));
		}
		if m.screen() {
			out.extend([
				to_buf(crate::screen::build_set_state(REPORT_SIZE, true)),
				to_buf(crate::screen::build_set_default(REPORT_SIZE, 1)),
			]);
			if m.touch_double_link() {
				out.push(to_buf(crate::screen::build_set_touch_link(
					REPORT_SIZE,
					true,
				)));
			}
			if !m.uses_lcd512() {
				out.push(to_buf(crate::screen::build_set_mic(true)));
			}
		}
		for (i, name) in PROFILE_NAMES.iter().enumerate() {
			if let Ok(gbk) = encode_profile_name(name) {
				out.push(build_set_profile_name(i as u8 + 1, &gbk));
			}
		}
		let effects = m.light_effects();
		let effect = if effects.contains(&4) || effects.is_empty() {
			4
		} else {
			effects[0]
		};
		let mut light_devs = vec![MOUSE, m.light_device_id()];
		light_devs.dedup();
		for dev in light_devs {
			out.push(build_set_light_effect(dev, effect, 3, LIGHT_RGB));
			for zone in 0..=1 {
				out.push(build_set_brightness(dev, zone, 80));
			}
		}
		out
	}

	fn seed_macros(&mut self) {
		self.macros = vec![MacroSlot::default(); MACRO_SLOTS];
		let tokens: Vec<String> = MACRO_EVENTS.iter().map(|s| s.to_string()).collect();
		if let Ok(enc) = crate::macros::encode_tokens(&tokens) {
			self.macros[0] = MacroSlot {
				name: MACRO_NAME.as_bytes().to_vec(),
				data: enc.data,
			};
		}
	}

	fn factory_reset(&mut self) {
		self.store.clear();
		for p in self.global_packets() {
			self.put(p);
		}
		for profile in 1..=PROFILE_NAMES.len() as u8 {
			for p in self.profile_packets(profile) {
				self.put(p);
			}
		}
		self.seed_macros();
	}
}
