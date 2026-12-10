use std::sync::OnceLock;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

const BUNDLED: &str = include_str!("../data/env-models.json");

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Model {
	#[serde(rename = "ModelEN")]
	pub model_en: String,
	#[serde(rename = "UIFolder")]
	pub ui_folder: String,
	#[serde(rename = "FWFolder")]
	pub fw_folder: String,
	#[serde(rename = "VIDWired")]
	pub vid_wired: String,
	#[serde(rename = "PIDWired")]
	pub pid_wired: String,
	#[serde(rename = "_8KDongle")]
	pub dongle_8k: String,
	#[serde(rename = "_4KDongle")]
	pub dongle_4k: String,
	#[serde(rename = "_1KDongle")]
	pub dongle_1k: String,
	#[serde(rename = "_1KDongleIDVDVID")]
	pub dongle_1k_alt_vid: String,
	#[serde(rename = "_1KDongleIDVDPID")]
	pub dongle_1k_alt_pid: String,
	#[serde(rename = "PollingRateWired")]
	pub polling_wired: String,
	#[serde(rename = "PollingRateWireless")]
	pub polling_wireless: String,
	#[serde(rename = "_8KDonglePollingRate")]
	pub polling_8k: String,
	#[serde(rename = "_4KDonglePollingRate")]
	pub polling_4k: String,
	#[serde(rename = "_1KDonglePollingRate")]
	pub polling_1k: String,
	#[serde(rename = "DPIMax")]
	pub dpi_max: String,
	#[serde(rename = "DPISliderStep")]
	pub dpi_step: String,
	#[serde(rename = "DPIMaxStageNum")]
	pub dpi_max_stages: String,
	#[serde(rename = "DefaultDPIColors")]
	pub default_dpi_colors: String,
	#[serde(rename = "LOD")]
	pub lod: String,
	#[serde(rename = "LODMutliGearEnable")]
	pub lod_multi_gear: String,
	#[serde(rename = "HyperModeEnable")]
	pub hyper_mode_enable: String,
	#[serde(rename = "AngleTuneEnable")]
	pub angle_tune_enable: String,
	#[serde(rename = "CombineKeyEnable")]
	pub combine_key_enable: String,
	#[serde(rename = "DPIXYEnable")]
	pub dpi_xy_enable: String,
	#[serde(rename = "SleepTimeEnable")]
	pub sleep_time_enable: String,
	#[serde(rename = "DPIIndicatorEnable")]
	pub dpi_indicator_enable: String,
	#[serde(rename = "KeyBindingSeq")]
	pub key_binding_seq: String,
	#[serde(rename = "ReceiverKeyBindingSeq")]
	pub receiver_key_binding_seq: String,
	#[serde(rename = "ReceiverKeyBindingDeviceID")]
	pub receiver_key_binding_device_id: String,
	#[serde(rename = "LightEnablePID")]
	pub light_enable_pid: String,
	#[serde(rename = "LightDeviceID")]
	pub light_device_id: String,
	#[serde(rename = "LightEffects")]
	pub light_effects: String,
	#[serde(rename = "DongleColorEnable")]
	pub dongle_color_enable: String,
	#[serde(rename = "LightScrollEnable")]
	pub light_scroll_enable: String,
	#[serde(rename = "ScreenSetEnable")]
	pub screen_set_enable: String,
	#[serde(rename = "ScreenWidth")]
	pub screen_width: String,
	#[serde(rename = "ScreenHeight")]
	pub screen_height: String,
	#[serde(rename = "ScreenCropShape")]
	pub screen_crop_shape: String,
	#[serde(rename = "SensorPerfSetEnable")]
	pub sensor_perf_enable: String,
	#[serde(rename = "DynamicSensivtyEnable")]
	pub dynamic_dpi_enable: String,
	#[serde(rename = "LCD_TouchDouble_Link")]
	pub lcd_touch_double_link: String,
	#[serde(rename = "IsNewProtocol")]
	pub is_new_protocol: String,
	#[serde(rename = "DeviceBLVID")]
	pub device_bl_vid: String,
	#[serde(rename = "DeviceBLPID")]
	pub device_bl_pid: String,
	#[serde(rename = "DeviceFWFile_00")]
	pub device_fw_00: String,
	#[serde(rename = "DeviceFWFile_01")]
	pub device_fw_01: String,
	#[serde(rename = "ReceiverOneMcuMultiHex")]
	pub one_mcu_multi_hex: String,
	#[serde(rename = "Receiver4K8KBLVID")]
	pub recv_bl_vid: String,
	#[serde(rename = "Receiver4K8KBLPID")]
	pub recv_bl_pid: String,
	#[serde(rename = "Receiver4K8KFWFile_00")]
	pub recv_fw_00: String,
	#[serde(rename = "Receiver4K8KFWFile_01")]
	pub recv_fw_01: String,
	#[serde(rename = "Receiver1KBLVID")]
	pub recv_1k_bl_vid: String,
	#[serde(rename = "Receiver1KBLPID")]
	pub recv_1k_bl_pid: String,
	#[serde(rename = "Receiver1KFWFile_00")]
	pub recv_1k_fw_00: String,
	#[serde(rename = "Receiver1KFWFile_01")]
	pub recv_1k_fw_01: String,
	#[serde(rename = "DownloadFwEnable")]
	pub download_fw_enable: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Conn {
	Wired,
	Dongle8k,
	Dongle4k,
	Dongle1k,
}

impl Conn {
	pub fn is_wired(self) -> bool {
		self == Conn::Wired
	}

	pub fn label(self) -> &'static str {
		match self {
			Conn::Wired => "wired",
			Conn::Dongle8k => "8K dongle",
			Conn::Dongle4k => "4K dongle",
			Conn::Dongle1k => "1K dongle",
		}
	}
}

pub fn hex_u16(s: &str) -> Option<u16> {
	let s = s.trim();
	if s.is_empty() {
		return None;
	}
	u16::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()
}

fn flag(s: &str) -> bool {
	s.trim() == "1"
}

fn num_list(s: &str) -> Vec<u16> {
	s.split(';').filter_map(|p| p.trim().parse().ok()).collect()
}

impl Model {
	pub fn wired_pid(&self) -> Option<u16> {
		hex_u16(&self.pid_wired)
	}

	pub fn conn_for(&self, vid: u16, pid: u16) -> Option<Conn> {
		if vid == crate::consts::WL_VID {
			if self.wired_pid() == Some(pid) {
				return Some(Conn::Wired);
			}
			if hex_u16(&self.dongle_8k) == Some(pid) {
				return Some(Conn::Dongle8k);
			}
			if hex_u16(&self.dongle_4k) == Some(pid) {
				return Some(Conn::Dongle4k);
			}
			if hex_u16(&self.dongle_1k) == Some(pid) {
				return Some(Conn::Dongle1k);
			}
		}
		if hex_u16(&self.dongle_1k_alt_vid) == Some(vid)
			&& hex_u16(&self.dongle_1k_alt_pid) == Some(pid)
		{
			return Some(Conn::Dongle1k);
		}
		None
	}

	pub fn polling_rates(&self, conn: Conn) -> Vec<u16> {
		let list = match conn {
			Conn::Wired => &self.polling_wired,
			Conn::Dongle8k => &self.polling_8k,
			Conn::Dongle4k => &self.polling_4k,
			Conn::Dongle1k => &self.polling_1k,
		};
		let v = num_list(list);
		if v.is_empty() {
			num_list(&self.polling_wireless)
		} else {
			v
		}
	}

	pub fn dpi_max(&self) -> u16 {
		self.dpi_max.trim().parse().unwrap_or(26000)
	}

	pub fn dpi_step(&self) -> u16 {
		self.dpi_step
			.trim()
			.parse()
			.ok()
			.filter(|s| *s > 0)
			.unwrap_or(50)
	}

	pub fn dpi_max_stages(&self) -> u8 {
		self.dpi_max_stages
			.trim()
			.parse()
			.ok()
			.filter(|n| (1..=8).contains(n))
			.unwrap_or(6)
	}

	pub fn lod_options(&self) -> Vec<f32> {
		let v: Vec<f32> = self
			.lod
			.split(';')
			.filter_map(|p| p.trim().parse().ok())
			.collect();
		if v.is_empty() {
			vec![0.7, 1.0, 2.0]
		} else {
			v
		}
	}

	pub fn lod_multi_gear(&self) -> bool {
		flag(&self.lod_multi_gear)
	}

	pub fn angle_tune(&self) -> bool {
		flag(&self.angle_tune_enable)
	}

	pub fn dpi_xy(&self) -> bool {
		flag(&self.dpi_xy_enable)
	}

	pub fn combine_key(&self) -> bool {
		flag(&self.combine_key_enable)
	}

	pub fn dpi_indicator(&self) -> bool {
		flag(&self.dpi_indicator_enable)
	}

	pub fn sensor_perf(&self) -> bool {
		flag(&self.sensor_perf_enable)
	}

	pub fn dynamic_dpi(&self) -> bool {
		flag(&self.dynamic_dpi_enable)
	}

	pub fn screen(&self) -> bool {
		flag(&self.screen_set_enable)
	}

	pub fn touch_double_link(&self) -> bool {
		flag(&self.lcd_touch_double_link)
	}

	pub fn light_enabled_for(&self, pid: u16) -> bool {
		self.light_enable_pid
			.split(';')
			.filter_map(hex_u16)
			.any(|p| p == pid)
	}

	pub fn light_device_id(&self) -> u8 {
		self.light_device_id.trim().parse().unwrap_or(1)
	}

	pub fn light_effects(&self) -> Vec<u8> {
		self.light_effects
			.split(',')
			.filter_map(|p| p.trim().parse().ok())
			.collect()
	}

	pub fn receiver_key_binding_device_id(&self) -> u8 {
		self.receiver_key_binding_device_id
			.trim()
			.parse()
			.unwrap_or(1)
	}

	pub fn has_receiver_keys(&self) -> bool {
		!self.receiver_key_binding_seq.trim().is_empty()
	}

	pub fn screen_size(&self) -> Option<(u16, u16)> {
		let w = self.screen_width.trim().parse().ok()?;
		let h = self.screen_height.trim().parse().ok()?;
		Some((w, h))
	}

	pub fn is_folder(&self, name: &str) -> bool {
		self.fw_folder == name || self.ui_folder == name
	}

	pub fn has_dpi_special(&self) -> bool {
		self.ui_folder.to_uppercase().contains("HUAN")
	}

	pub fn uses_lcd512(&self) -> bool {
		self.is_folder("WL_X_V2") || self.is_folder("WL_X(LM20)")
	}
}

pub fn parse_models(raw: &[u8]) -> Result<Vec<Model>> {
	let values: Vec<Value> =
		serde_json::from_slice(raw).context("env-models.json is not a JSON array")?;
	let mut out = Vec::new();
	for v in values {
		let Value::Object(map) = v else {
			continue;
		};
		let Some(name) = map.get("ModelEN") else {
			continue;
		};
		let name = name.as_str().unwrap_or("?").to_string();
		let obj = map
			.into_iter()
			.map(|(k, v)| {
				let v = match v {
					Value::String(s) => s,
					Value::Null => String::new(),
					other => other.to_string(),
				};
				(k, Value::String(v))
			})
			.collect();
		let m: Model = serde_json::from_value(Value::Object(obj))
			.with_context(|| format!("bad env-models.json entry for {name}"))?;
		out.push(m);
	}
	Ok(out)
}

pub fn bundled() -> &'static [Model] {
	static MODELS: OnceLock<Vec<Model>> = OnceLock::new();
	MODELS.get_or_init(|| parse_models(BUNDLED.as_bytes()).unwrap_or_default())
}

pub fn candidates(models: &[Model], vid: u16, pid: u16) -> Vec<(&Model, Conn)> {
	models
		.iter()
		.filter_map(|m| m.conn_for(vid, pid).map(|c| (m, c)))
		.collect()
}

pub fn is_known(vid: u16, pid: u16) -> bool {
	!candidates(bundled(), vid, pid).is_empty()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn bundled_models_parse() {
		let m = bundled();
		assert!(m.len() >= 13);
		assert!(m.iter().any(|m| m.model_en == "BEAST X V2"));
	}

	#[test]
	fn shared_dongles_have_multiple_candidates() {
		assert!(candidates(bundled(), 0x36A7, 0xA863).len() >= 2);
		assert!(candidates(bundled(), 0x36A7, 0xA882).len() >= 9);
		assert!(candidates(bundled(), 0x373E, 0x0065).len() >= 9);
	}

	#[test]
	fn wired_only_1k_models() {
		let mini = bundled()
			.iter()
			.find(|m| m.wired_pid() == Some(0xA886))
			.unwrap();
		assert_eq!(mini.polling_rates(Conn::Wired), vec![125, 250, 500, 1000]);
		assert_eq!(mini.lod_options(), vec![1.0, 2.0]);
		assert_eq!(mini.dpi_max(), 26000);
		let v2 = bundled()
			.iter()
			.find(|m| m.wired_pid() == Some(0xA857))
			.unwrap();
		assert_eq!(v2.polling_rates(Conn::Wired).last(), Some(&8000));
		assert!(v2.lod_multi_gear());
		assert_eq!(v2.dpi_step(), 1);
	}
}
