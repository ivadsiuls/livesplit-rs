//! Persistent application settings, the equivalent of LiveSplit's `settings.cfg`.

use std::{
	fs,
	path::{Path, PathBuf},
};

use livesplit_core::{HotkeyConfig, TimingMethod, hotkey::Hotkey};
use serde::{Deserialize, Serialize};

/// How many entries the "Open Splits" and "Open Layout" menus remember.
pub const MAX_RECENT: usize = 10;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct RecentSplits {
	pub path: PathBuf,
	pub game: String,
	pub category: String,
	/// The layout that was active the last time these splits were used.
	pub layout: Option<PathBuf>,
}

impl RecentSplits {
	pub fn label(&self) -> String {
		let name = match (self.game.is_empty(), self.category.is_empty()) {
			(true, true) => String::new(),
			(false, true) => self.game.clone(),
			(true, false) => self.category.clone(),
			(false, false) => format!("{} - {}", self.game, self.category),
		};
		let file = self.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
		if name.is_empty() {
			file
		} else {
			format!("{name}  ({file})")
		}
	}
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct WindowGeometry {
	pub width: f32,
	pub height: f32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
	pub splits_path: Option<PathBuf>,
	pub layout_path: Option<PathBuf>,
	pub recent_splits: Vec<RecentSplits>,
	pub recent_layouts: Vec<PathBuf>,
	pub hotkeys: HotkeyConfig,
	/// LiveSplit's "Toggle Global Hotkeys" hotkey.
	pub toggle_global_hotkeys: Option<Hotkey>,
	pub global_hotkeys: bool,
	pub double_tap_prevention: bool,
	pub hotkey_delay: f64,
	pub warn_on_reset: bool,
	pub simple_sum_of_best: bool,
	pub refresh_rate: u32,
	pub server_port: u16,
	pub start_server: bool,
	pub always_on_top: bool,
	pub comparison: Option<String>,
	pub timing_method: Option<SavedTimingMethod>,
	pub window: Option<WindowGeometry>,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum SavedTimingMethod {
	RealTime,
	GameTime,
}

impl From<TimingMethod> for SavedTimingMethod {
	fn from(method: TimingMethod) -> Self {
		match method {
			TimingMethod::RealTime => Self::RealTime,
			TimingMethod::GameTime => Self::GameTime,
		}
	}
}

impl From<SavedTimingMethod> for TimingMethod {
	fn from(method: SavedTimingMethod) -> Self {
		match method {
			SavedTimingMethod::RealTime => Self::RealTime,
			SavedTimingMethod::GameTime => Self::GameTime,
		}
	}
}

impl Default for Config {
	fn default() -> Self {
		Self {
			splits_path: None,
			layout_path: None,
			recent_splits: Vec::new(),
			recent_layouts: Vec::new(),
			hotkeys: HotkeyConfig::default(),
			toggle_global_hotkeys: None,
			global_hotkeys: true,
			double_tap_prevention: true,
			hotkey_delay: 0.0,
			warn_on_reset: true,
			simple_sum_of_best: false,
			refresh_rate: 60,
			server_port: 16834,
			start_server: true,
			always_on_top: false,
			comparison: None,
			timing_method: None,
			window: None,
		}
	}
}

pub fn config_dir() -> PathBuf {
	dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("livesplit-rs")
}

fn config_path() -> PathBuf {
	config_dir().join("settings.json")
}

impl Config {
	pub fn load() -> Self {
		fs::read(config_path())
			.ok()
			.and_then(|data| serde_json::from_slice(&data).ok())
			.unwrap_or_default()
	}

	pub fn save(&self) {
		let path = config_path();
		if let Some(parent) = path.parent() {
			let _ = fs::create_dir_all(parent);
		}
		match serde_json::to_vec_pretty(self) {
			Ok(data) => {
				if let Err(error) = fs::write(&path, data) {
					log::error!("Failed to write settings to {}: {error}", path.display());
				}
			}
			Err(error) => log::error!("Failed to serialize settings: {error}"),
		}
	}

	pub fn add_recent_splits(&mut self, entry: RecentSplits) {
		self.recent_splits.retain(|recent| recent.path != entry.path);
		self.recent_splits.insert(0, entry);
		self.recent_splits.truncate(MAX_RECENT);
	}

	pub fn add_recent_layout(&mut self, path: &Path) {
		self.recent_layouts.retain(|recent| recent != path);
		self.recent_layouts.insert(0, path.to_path_buf());
		self.recent_layouts.truncate(MAX_RECENT);
	}
}
