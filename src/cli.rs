use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "wl-mouse", version, about = "CLI for WLmouse gaming mice")]
pub struct Cli {
	#[arg(
		short,
		long,
		global = true,
		help = "HID device path (auto-detects if not specified)"
	)]
	pub device: Option<String>,

	#[arg(short, long, global = true, help = "Output in JSON format")]
	pub json: bool,

	#[command(subcommand)]
	pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
	#[command(about = "Show device info (firmware, battery, serial)")]
	Info,

	#[command(about = "List connected WLmouse devices")]
	List,

	#[command(about = "Show or switch profiles")]
	Profile {
		#[arg(short, long, help = "Profile ID to read (default: active)")]
		id: Option<u8>,
		#[command(subcommand)]
		action: Option<ProfileAction>,
	},

	#[command(about = "Get or set DPI stages")]
	Dpi {
		#[command(subcommand)]
		action: Option<DpiAction>,
	},

	#[command(about = "Get or set polling rate")]
	PollingRate {
		#[arg(
			help = "Rate in Hz (125/250/500/1000/2000/4000/8000, depends on model and connection)"
		)]
		rate: Option<u16>,
	},

	#[command(about = "Get or set lift-off distance")]
	Lod {
		#[arg(help = "LOD in mm (model dependent: 0.7, 1, 2; 0.7-1.7 with --precise)")]
		value: Option<f32>,
		#[arg(long, help = "Use precise LOD mode (HUAN M, BEAST X V2)")]
		precise: bool,
	},

	#[command(about = "Get or set debounce time")]
	Debounce {
		#[arg(help = "Debounce time in ms (0-15)")]
		ms: Option<u8>,
	},

	#[command(about = "Get or set angle snapping")]
	AngleSnap {
		#[arg(help = "Enable/disable (on/off)")]
		value: Option<String>,
	},

	#[command(about = "Get or set motion sync")]
	MotionSync {
		#[arg(help = "Enable/disable (on/off)")]
		value: Option<String>,
	},

	#[command(about = "Get or set sensor angle tuning")]
	AngleTune {
		#[arg(help = "Angle tune value (-30 to 30)", allow_hyphen_values = true)]
		value: Option<i8>,
	},

	#[command(about = "Get or set ripple control")]
	RippleControl {
		#[arg(help = "Enable/disable (on/off)")]
		value: Option<String>,
	},

	#[command(about = "Get or set high-speed mode (lower input lag, more battery drain)")]
	HighSpeed {
		#[arg(help = "Enable/disable (on/off)")]
		value: Option<String>,
	},

	#[command(about = "Get or set turbo mode (fixed 20K FPS sensor, needs high-speed mode)")]
	Turbo {
		#[arg(help = "Enable/disable (on/off)")]
		value: Option<String>,
	},

	#[command(about = "Get or set sleep time")]
	SleepTime {
		#[arg(help = "Sleep time in minutes (0 = never, 1-30)")]
		minutes: Option<u16>,
	},

	#[command(about = "Remap mouse and dongle buttons")]
	Button(crate::buttons::ButtonArgs),

	#[command(about = "Manage on-board macros")]
	Macro(crate::macros::MacroArgs),

	#[command(about = "Get or set lighting")]
	Light(crate::extras::LightArgs),

	#[command(about = "Get or set button combinations (pairing / dongle-switch shortcuts)")]
	ButtonCombine(crate::extras::ButtonCombineArgs),

	#[command(about = "Pair a mouse with a dongle (both connected by USB)")]
	Pair(crate::extras::PairArgs),

	#[command(about = "Get or set BHop wheel (BEAST X V2)")]
	Bhop(crate::sensor::BhopArgs),

	#[command(about = "Get or set simulated sensor position (BEAST X V2)")]
	SensorPosition(crate::sensor::CogArgs),

	#[command(about = "Get or set the dynamic DPI curve (BEAST X V2)")]
	DynamicDpi(crate::sensor::DynamicDpiArgs),

	#[command(about = "Dongle screen settings (HUAN, HUAN M, BEAST X V2)")]
	Screen(crate::screen::ScreenArgs),

	#[command(about = "Print events the mouse sends (DPI button, profile, battery, ...)")]
	Watch(crate::watch::WatchArgs),

	#[command(about = "Apply settings, run a command, then restore")]
	Wrap(crate::wrap::WrapArgs),

	#[command(about = "Restore settings left behind by an interrupted wrap")]
	Restore(crate::wrap::RestoreArgs),

	#[command(about = "Update firmware from gm.wlmouse.gg (mouse/dongle must be wired)")]
	Update(crate::update::UpdateArgs),

	#[cfg(feature = "gui")]
	#[command(about = "Open the graphical settings window")]
	Gui(crate::gui::GuiArgs),

	#[command(about = "Factory reset the device")]
	Reset {
		#[arg(short, long, help = "Skip confirmation prompt")]
		yes: bool,
	},
}

#[derive(Subcommand)]
pub enum ProfileAction {
	#[command(about = "Switch the active profile")]
	Set {
		#[arg(help = "Profile number")]
		id: u8,
	},
	#[command(about = "Get or set a profile name")]
	Name(crate::extras::ProfileNameArgs),
	#[command(about = "Reset one profile to defaults")]
	Reset(crate::extras::ProfileResetArgs),
}

#[derive(Subcommand)]
pub enum DpiAction {
	#[command(about = "Set DPI (e.g. dpi set 1600 or dpi set 800 -s 2)")]
	Set {
		#[arg(help = "DPI value")]
		dpi: u16,
		#[arg(short, long, help = "Stage number (default: active stage)")]
		stage: Option<u8>,
		#[arg(short, long, help = "Also set Y-axis DPI separately")]
		y_dpi: Option<u16>,
	},
	#[command(about = "Set the active DPI stage")]
	Active {
		#[arg(help = "Stage number")]
		stage: u8,
	},
	#[command(about = "Get or set the number of DPI stages")]
	Stages(crate::extras::DpiStagesArgs),
	#[command(about = "Get or set separate X/Y DPI mode")]
	Xy(crate::extras::DpiXyArgs),
	#[command(about = "Get or set DPI stage colours")]
	Colors(crate::extras::DpiColorsArgs),
	#[command(about = "Get or set the DPI indicator")]
	Indicator(crate::extras::DpiIndicatorArgs),
}
