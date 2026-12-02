//! The application state shared by every window: the timer, the layout, the
//! open files and the user's settings.

use std::{
	fs,
	path::{Path, PathBuf},
	time::{Duration, Instant},
};

use gpui_kit::*;
use livesplit_core::{
	HotkeySystem, Lang, Layout, Run, Segment, SharedTimer, Timer, TimerPhase, TimingMethod,
	layout::{self, LayoutSettings, LayoutState},
	run::{
		LinkedLayout,
		parser::composite,
		saver::livesplit::{IoWrite, save_timer},
	},
	settings::ImageCache,
};

use crate::{
	commands::{self, Command, HotkeySink, Source},
	config::{Config, RecentSplits, SavedTimingMethod},
	dialogs, server,
};

/// Splits and segments are compared against this window to prevent accidental
/// double presses of the same hotkey.
const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(300);

pub struct AppState {
	pub timer: SharedTimer,
	layout: Option<Layout>,
	pub layout_editor: Option<layout::Editor>,
	layout_backup: Option<Layout>,
	pub layout_state: LayoutState,
	pub image_cache: ImageCache,
	pub config: Config,
	pub splits_path: Option<PathBuf>,
	pub layout_path: Option<PathBuf>,
	pub layout_modified: bool,
	hotkeys: Option<HotkeySystem<HotkeySink>>,
	pub hotkey_error: Option<String>,
	pub commands: commands::Sender,
	server: Option<server::Server>,
	pub server_error: Option<String>,
	last_hotkey: Option<Instant>,
	pub run_editor_window: Option<AnyWindowHandle>,
	pub layout_editor_window: Option<AnyWindowHandle>,
	pub settings_window: Option<AnyWindowHandle>,
	pub lang: Lang,
}

pub struct GlobalApp(pub Entity<AppState>);

impl Global for GlobalApp {}

/// Returns the shared application state.
pub fn app(cx: &App) -> Entity<AppState> {
	cx.global::<GlobalApp>().0.clone()
}

pub fn default_run() -> Run {
	let mut run = Run::new();
	run.push_segment(Segment::new("Time"));
	run
}

/// Whether livesplit-core's global hook also receives the keys pressed while
/// our own window is focused. On Wayland without access to `/dev/input` the
/// hook falls back to X11, which never sees keys sent to native Wayland
/// windows, so the timer window has to handle its own hotkeys.
fn global_hook_sees_own_window() -> bool {
	if std::env::var_os("WAYLAND_DISPLAY").is_none() {
		return true;
	}
	let Ok(groups) = fs::read_to_string("/proc/self/status") else {
		return false;
	};
	let Some(input_gid) = fs::read_to_string("/etc/group").ok().and_then(|groups| {
		groups
			.lines()
			.find(|line| line.starts_with("input:"))
			.and_then(|line| line.split(':').nth(2).map(str::to_string))
	}) else {
		return false;
	};
	groups
		.lines()
		.find(|line| line.starts_with("Groups:"))
		.is_some_and(|line| line.split_whitespace().skip(1).any(|gid| gid == input_gid))
}

fn load_run(path: &Path) -> Result<Run, String> {
	let data = fs::read(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
	let parsed = composite::parse_and_fix(&data, Some(path)).map_err(|error| format!("The splits file could not be parsed: {error}"))?;
	Ok(parsed.run)
}

fn load_layout(path: &Path) -> Result<Layout, String> {
	let data = fs::read_to_string(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
	if let Ok(settings) = LayoutSettings::from_json(data.as_bytes()) {
		return Ok(Layout::from_settings(settings));
	}
	layout::parser::parse(&data).map_err(|error| format!("The layout file could not be parsed: {error}"))
}

impl AppState {
	pub fn new(config: Config, commands: commands::Sender) -> Self {
		let lang = Lang::English;
		let mut errors = Vec::new();

		let mut splits_path = None;
		let run = match &config.splits_path {
			Some(path) => match load_run(path) {
				Ok(run) => {
					splits_path = Some(path.clone());
					run
				}
				Err(error) => {
					errors.push(error);
					default_run()
				}
			},
			None => default_run(),
		};

		let mut layout_path = None;
		let layout = match &config.layout_path {
			Some(path) => match load_layout(path) {
				Ok(layout) => {
					layout_path = Some(path.clone());
					layout
				}
				Err(error) => {
					errors.push(error);
					Layout::default_layout(lang)
				}
			},
			None => Layout::default_layout(lang),
		};

		let mut timer = Timer::new(run).unwrap_or_else(|_| Timer::new(default_run()).unwrap());
		if let Some(comparison) = &config.comparison {
			let _ = timer.set_current_comparison(comparison.as_str());
		}
		if let Some(method) = config.timing_method {
			timer.set_current_timing_method(method.into());
		}

		for error in errors {
			log::warn!("{error}");
		}

		let mut state = Self {
			timer: timer.into_shared(),
			layout: Some(layout),
			layout_editor: None,
			layout_backup: None,
			layout_state: LayoutState::default(),
			image_cache: ImageCache::new(),
			config,
			splits_path,
			layout_path,
			layout_modified: false,
			hotkeys: None,
			hotkey_error: None,
			commands,
			server: None,
			server_error: None,
			last_hotkey: None,
			run_editor_window: None,
			layout_editor_window: None,
			settings_window: None,
			lang,
		};
		state.apply_hotkey_settings();
		state.apply_server_settings();
		state
	}

	/// Recomputes the layout state from the current timer state.
	pub fn update_layout_state(&mut self) {
		let timer = self.timer.read().unwrap();
		let snapshot = timer.snapshot();
		if let Some(editor) = &mut self.layout_editor {
			editor.update_layout_state(&mut self.layout_state, &mut self.image_cache, &snapshot, self.lang);
		} else if let Some(layout) = &mut self.layout {
			layout.update_state(&mut self.layout_state, &mut self.image_cache, &snapshot, self.lang);
		}
	}

	pub fn scroll_layout(&mut self, up: bool) {
		if let Some(layout) = &mut self.layout {
			if up {
				layout.scroll_up();
			} else {
				layout.scroll_down();
			}
		}
	}

	pub fn timer_phase(&self) -> TimerPhase {
		self.timer.read().unwrap().current_phase()
	}

	pub fn run_modified(&self) -> bool {
		self.timer.read().unwrap().run().has_been_modified()
	}

	/// Hotkeys handled by the timer window itself, when the global hook is
	/// off or cannot see our own window.
	pub fn local_hotkeys_active(&self) -> bool {
		self.hotkeys.is_none() || !global_hook_sees_own_window()
	}

	/// Explains why hotkeys might not work everywhere, for the settings window.
	pub fn hotkey_status(&self) -> Option<String> {
		if !self.config.global_hotkeys {
			return Some("Global hotkeys are off. Hotkeys only work while the timer window is focused.".to_string());
		}
		if let Some(error) = &self.hotkey_error {
			return Some(format!(
				"Global hotkeys are unavailable ({error}). Hotkeys only work while the timer window is focused."
			));
		}
		if !global_hook_sees_own_window() {
			return Some(
				"On Wayland, global hotkeys need access to /dev/input. Add yourself to the \"input\" group \
				 (sudo usermod -aG input $USER, then log in again), or bind keys in your compositor to \
				 \"livesplit-rs --send startorsplit\" and similar commands."
					.to_string(),
			);
		}
		None
	}

	pub fn apply_hotkey_settings(&mut self) {
		self.hotkeys = None;
		self.hotkey_error = None;
		if !self.config.global_hotkeys {
			return;
		}
		// macOS only delivers global key events to apps the user allowed in
		// System Settings > Privacy & Security; this shows that prompt.
		#[cfg(target_os = "macos")]
		if livesplit_core::hotkey_system::check_permission().is_err() {
			let _ = livesplit_core::hotkey_system::request_permission();
		}
		match HotkeySystem::with_config(HotkeySink(self.commands.clone()), self.config.hotkeys) {
			Ok(system) => self.hotkeys = Some(system),
			Err(error) => {
				log::warn!("Global hotkeys are unavailable: {error}");
				self.hotkey_error = Some(error.to_string());
			}
		}
	}

	pub fn apply_server_settings(&mut self) {
		self.server = None;
		self.server_error = None;
		if !self.config.start_server {
			return;
		}
		match server::Server::start(self.config.server_port, self.timer.clone(), self.commands.clone()) {
			Ok(server) => self.server = Some(server),
			Err(error) => {
				log::warn!("Could not start the TCP server: {error}");
				self.server_error = Some(error.to_string());
			}
		}
	}

	pub fn server_running(&self) -> bool {
		self.server.is_some()
	}

	/// Starts editing the layout. The timer window shows the editor's live preview.
	pub fn begin_layout_edit(&mut self) -> bool {
		let Some(layout) = self.layout.take() else {
			return false;
		};
		self.layout_backup = Some(layout.clone());
		match layout::Editor::new(layout) {
			Ok(editor) => {
				self.layout_editor = Some(editor);
				true
			}
			Err(_) => {
				self.layout = self.layout_backup.take();
				false
			}
		}
	}

	/// Finishes editing the layout, keeping the changes or restoring the old layout.
	pub fn end_layout_edit(&mut self, keep: bool) {
		let Some(editor) = self.layout_editor.take() else {
			return;
		};
		let layout = editor.close();
		let backup = self.layout_backup.take();
		if keep {
			self.layout = Some(layout);
			self.layout_modified = true;
		} else {
			self.layout = backup.or(Some(layout));
		}
	}

	pub fn set_layout(&mut self, layout: Layout, path: Option<PathBuf>) {
		self.layout = Some(layout);
		self.layout_path = path.clone();
		self.layout_modified = false;
		self.config.layout_path = path.clone();
		if let Some(path) = &path {
			self.config.add_recent_layout(path);
		}
		self.image_cache.collect();
		self.save_config();
	}

	fn remember_splits(&mut self) {
		let Some(path) = self.splits_path.clone() else {
			self.config.splits_path = None;
			return;
		};
		let (game, category) = {
			let timer = self.timer.read().unwrap();
			let run = timer.run();
			(run.game_name().to_string(), run.category_name().to_string())
		};
		self.config.splits_path = Some(path.clone());
		self.config.add_recent_splits(RecentSplits {
			path,
			game,
			category,
			layout: self.layout_path.clone(),
		});
	}

	pub fn save_config(&mut self) {
		{
			let timer = self.timer.read().unwrap();
			self.config.comparison = Some(timer.current_comparison().to_string());
			self.config.timing_method = Some(SavedTimingMethod::from(timer.current_timing_method()));
		}
		self.config.save();
	}

	fn execute(&mut self, command: Command, source: Source) {
		if self.run_editor_window.is_some() {
			return;
		}
		if source == Source::Hotkey
			&& self.config.double_tap_prevention
			&& matches!(
				command,
				Command::Split | Command::SplitOrStart | Command::Reset | Command::SkipSplit | Command::UndoSplit
			) {
			let now = Instant::now();
			if self.last_hotkey.is_some_and(|last| now.duration_since(last) < DOUBLE_TAP_WINDOW) {
				return;
			}
			self.last_hotkey = Some(now);
		}

		let mut timer = self.timer.write().unwrap();
		let _ = match command {
			Command::Start => timer.start(),
			Command::Split => timer.split(),
			Command::SplitOrStart => timer.split_or_start(),
			Command::Reset => timer.reset(true),
			Command::UndoSplit => timer.undo_split(),
			Command::SkipSplit => timer.skip_split(),
			Command::TogglePauseOrStart => timer.toggle_pause_or_start(),
			Command::Pause => timer.pause(),
			Command::Resume => timer.resume(),
			Command::UndoAllPauses => timer.undo_all_pauses(),
			Command::PreviousComparison => {
				timer.switch_to_previous_comparison();
				Ok(livesplit_core::event::Event::ComparisonChanged)
			}
			Command::NextComparison => {
				timer.switch_to_next_comparison();
				Ok(livesplit_core::event::Event::ComparisonChanged)
			}
			Command::SetComparison(name) => timer.set_current_comparison(name),
			Command::ToggleTimingMethod => {
				timer.toggle_timing_method();
				Ok(livesplit_core::event::Event::TimingMethodChanged)
			}
			Command::SetTimingMethod(method) => {
				timer.set_current_timing_method(method);
				Ok(livesplit_core::event::Event::TimingMethodChanged)
			}
			Command::InitializeGameTime => timer.initialize_game_time(),
			Command::SetGameTime(time) => timer.set_game_time(time),
			Command::PauseGameTime => timer.pause_game_time(),
			Command::ResumeGameTime => timer.resume_game_time(),
			Command::SetLoadingTimes(time) => timer.set_loading_times(time),
			Command::SetCustomVariable(name, value) => {
				timer.set_custom_variable(name, value);
				Ok(livesplit_core::event::Event::CustomVariableSet)
			}
		};
	}
}

/// Runs a command from any source on the UI thread.
pub fn handle_command(command: Command, source: Source, cx: &mut App) {
	let entity = app(cx);
	let delay = entity.read(cx).config.hotkey_delay;
	if source == Source::Hotkey && delay > 0.0 {
		cx.spawn(async move |cx| {
			cx.background_executor().timer(Duration::from_secs_f64(delay)).await;
			cx.update(|cx| execute(command, source, cx));
		})
		.detach();
	} else {
		execute(command, source, cx);
	}
}

fn execute(command: Command, source: Source, cx: &mut App) {
	if let Command::Reset = command {
		reset(source, cx);
		return;
	}
	app(cx).update(cx, |state, cx| {
		state.execute(command, source);
		cx.notify();
	});
}

/// Resets the timer, asking whether to keep new best times when LiveSplit would.
pub fn reset(source: Source, cx: &mut App) {
	let entity = app(cx);
	let (phase, ask) = {
		let state = entity.read(cx);
		let timer = state.timer.read().unwrap();
		(
			timer.current_phase(),
			state.config.warn_on_reset && timer.current_attempt_has_new_best_times(),
		)
	};
	if phase == TimerPhase::NotRunning {
		return;
	}
	if phase != TimerPhase::Ended && ask {
		let answer = dialogs::message_box(
			"Reset",
			"You have beaten some of your best times.\nDo you want to update them?",
			&["Yes", "No", "Cancel"],
			cx,
		);
		cx.spawn(async move |cx| {
			let update_splits = match answer.await {
				Some(0) => true,
				Some(1) => false,
				_ => return,
			};
			cx.update(|cx| {
				app(cx).update(cx, |state, cx| {
					let _ = state.timer.write().unwrap().reset(update_splits);
					cx.notify();
				});
			});
		})
		.detach();
	} else {
		entity.update(cx, |state, cx| {
			state.execute(Command::Reset, source);
			cx.notify();
		});
	}
}

fn home_dir() -> PathBuf {
	dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

fn suggested_splits_name(cx: &App) -> String {
	let state = app(cx).read(cx);
	let timer = state.timer.read().unwrap();
	let run = timer.run();
	let name = match (run.game_name().is_empty(), run.category_name().is_empty()) {
		(true, true) => "splits".to_string(),
		(false, true) => run.game_name().to_string(),
		(true, false) => run.category_name().to_string(),
		(false, false) => format!("{} - {}", run.game_name(), run.category_name()),
	};
	format!("{}.lss", name.replace(['/', '\\'], "_"))
}

async fn ask_open_path(cx: &mut AsyncApp, prompt: &str) -> Option<PathBuf> {
	let receiver = cx.update(|cx| {
		cx.prompt_for_paths(PathPromptOptions {
			files: true,
			directories: false,
			multiple: false,
			prompt: Some(SharedString::from(prompt.to_string())),
		})
	});
	match receiver.await {
		Ok(Ok(Some(mut paths))) => paths.pop(),
		Ok(Err(error)) => {
			cx.update(|cx| dialogs::error("Error", format!("The file picker could not be opened: {error}"), cx));
			None
		}
		_ => None,
	}
}

async fn ask_save_path(cx: &mut AsyncApp, directory: PathBuf, name: String) -> Option<PathBuf> {
	let receiver = cx.update(|cx| cx.prompt_for_new_path(&directory, Some(&name)));
	match receiver.await {
		Ok(Ok(path)) => path,
		Ok(Err(error)) => {
			cx.update(|cx| dialogs::error("Error", format!("The file picker could not be opened: {error}"), cx));
			None
		}
		Err(_) => None,
	}
}

/// Saves the splits. Resolves to `false` if the user cancelled or saving failed.
pub async fn save_splits(save_as: bool, cx: &mut AsyncApp) -> bool {
	let current = cx.update(|cx| app(cx).read(cx).splits_path.clone());
	let path = match current {
		Some(path) if !save_as => path,
		current => {
			let directory = current
				.as_ref()
				.and_then(|path| path.parent().map(Path::to_path_buf))
				.unwrap_or_else(home_dir);
			let name = cx.update(|cx| suggested_splits_name(cx));
			match ask_save_path(cx, directory, name).await {
				Some(path) => path,
				None => return false,
			}
		}
	};

	cx.update(|cx| {
		let entity = app(cx);
		let result = {
			let state = entity.read(cx);
			let timer = state.timer.read().unwrap();
			let mut buffer = Vec::new();
			save_timer(&timer, IoWrite(&mut buffer))
				.map_err(|error| error.to_string())
				.and_then(|_| fs::write(&path, &buffer).map_err(|error| error.to_string()))
		};
		match result {
			Ok(()) => {
				entity.update(cx, |state, cx| {
					state.timer.write().unwrap().mark_as_unmodified();
					state.splits_path = Some(path.clone());
					state.remember_splits();
					state.save_config();
					cx.notify();
				});
				true
			}
			Err(error) => {
				dialogs::error("Error", format!("The splits could not be saved:\n{error}"), cx);
				false
			}
		}
	})
}

/// Saves the layout. Resolves to `false` if the user cancelled or saving failed.
pub async fn save_layout(save_as: bool, cx: &mut AsyncApp) -> bool {
	let current = cx.update(|cx| app(cx).read(cx).layout_path.clone());
	// livesplit-core cannot write LiveSplit's XML layouts, so those are saved
	// in its JSON format under a new name.
	let writable = current.clone().filter(|path| path.extension().is_none_or(|extension| extension != "lsl"));
	let path = match writable {
		Some(path) if !save_as => path,
		_ => {
			let directory = current
				.as_ref()
				.and_then(|path| path.parent().map(Path::to_path_buf))
				.unwrap_or_else(home_dir);
			let name = current
				.as_ref()
				.and_then(|path| path.file_stem())
				.map(|stem| format!("{}.ls1l", stem.to_string_lossy()))
				.unwrap_or_else(|| "layout.ls1l".to_string());
			match ask_save_path(cx, directory, name).await {
				Some(path) => path,
				None => return false,
			}
		}
	};

	cx.update(|cx| {
		let entity = app(cx);
		let result = {
			let state = entity.read(cx);
			match &state.layout {
				Some(layout) => {
					let mut buffer = Vec::new();
					layout
						.settings()
						.write_json(&mut buffer)
						.map_err(|error| error.to_string())
						.and_then(|_| fs::write(&path, &buffer).map_err(|error| error.to_string()))
				}
				None => Err("Close the layout editor before saving the layout.".to_string()),
			}
		};
		match result {
			Ok(()) => {
				entity.update(cx, |state, cx| {
					state.layout_path = Some(path.clone());
					state.layout_modified = false;
					state.config.layout_path = Some(path.clone());
					state.config.add_recent_layout(&path);
					state.remember_splits();
					state.save_config();
					cx.notify();
				});
				true
			}
			Err(error) => {
				dialogs::error("Error", format!("The layout could not be saved:\n{error}"), cx);
				false
			}
		}
	})
}

/// Asks to save modified splits. Resolves to `false` if the user cancelled.
pub async fn confirm_close_splits(cx: &mut AsyncApp) -> bool {
	let modified = cx.update(|cx| app(cx).read(cx).run_modified());
	if !modified {
		return true;
	}
	let answer = cx
		.update(|cx| {
			dialogs::message_box(
				"Save Splits?",
				"Your splits have been updated but not yet saved.\nDo you want to save your splits now?",
				&["Yes", "No", "Cancel"],
				cx,
			)
		})
		.await;
	match answer {
		Some(0) => save_splits(false, cx).await,
		Some(1) => true,
		_ => false,
	}
}

/// Asks to save a modified layout. Resolves to `false` if the user cancelled.
pub async fn confirm_close_layout(cx: &mut AsyncApp) -> bool {
	let modified = cx.update(|cx| app(cx).read(cx).layout_modified);
	if !modified {
		return true;
	}
	let answer = cx
		.update(|cx| {
			dialogs::message_box(
				"Save Layout?",
				"Your layout has been updated but not yet saved.\nDo you want to save your layout now?",
				&["Yes", "No", "Cancel"],
				cx,
			)
		})
		.await;
	match answer {
		Some(0) => save_layout(false, cx).await,
		Some(1) => true,
		_ => false,
	}
}

fn replace_run(run: Run, path: Option<PathBuf>, cx: &mut App) {
	let entity = app(cx);
	let linked_layout = run.linked_layout().cloned();
	let result = entity.update(cx, |state, cx| {
		let result = state.timer.write().unwrap().replace_run(run, true).map(drop).map_err(drop);
		if result.is_ok() {
			state.timer.write().unwrap().mark_as_unmodified();
			state.splits_path = path;
			state.remember_splits();
			state.image_cache.collect();
			state.save_config();
		}
		cx.notify();
		result
	});
	if result.is_err() {
		dialogs::error("Error", "The splits could not be opened because they contain no segments.", cx);
		return;
	}
	match linked_layout {
		Some(LinkedLayout::Path(path)) => open_layout_path(PathBuf::from(path), cx),
		Some(LinkedLayout::Default) => open_default_layout(cx),
		None => {}
	}
}

/// Opens the splits at `path`, asking to save the current splits first.
pub fn open_splits_path(path: PathBuf, cx: &mut App) {
	cx.spawn(async move |cx| {
		if !confirm_close_splits(cx).await {
			return;
		}
		cx.update(|cx| match load_run(&path) {
			Ok(run) => replace_run(run, Some(path), cx),
			Err(error) => {
				app(cx).update(cx, |state, _| {
					state.config.recent_splits.retain(|recent| recent.path != path);
					state.config.save();
				});
				dialogs::error("Error", error, cx);
			}
		});
	})
	.detach();
}

pub fn open_splits_dialog(cx: &mut App) {
	cx.spawn(async move |cx| {
		if let Some(path) = ask_open_path(cx, "Open Splits").await {
			cx.update(|cx| open_splits_path(path, cx));
		}
	})
	.detach();
}

/// LiveSplit's "Close Splits": go back to an empty run.
pub fn close_splits(cx: &mut App) {
	cx.spawn(async move |cx| {
		if !confirm_close_splits(cx).await {
			return;
		}
		cx.update(|cx| replace_run(default_run(), None, cx));
	})
	.detach();
}

pub fn open_layout_path(path: PathBuf, cx: &mut App) {
	cx.spawn(async move |cx| {
		if !confirm_close_layout(cx).await {
			return;
		}
		cx.update(|cx| match load_layout(&path) {
			Ok(layout) => app(cx).update(cx, |state, cx| {
				state.set_layout(layout, Some(path));
				state.remember_splits();
				state.save_config();
				cx.notify();
			}),
			Err(error) => {
				app(cx).update(cx, |state, _| {
					state.config.recent_layouts.retain(|recent| recent != &path);
					state.config.save();
				});
				dialogs::error("Error", error, cx);
			}
		});
	})
	.detach();
}

pub fn open_layout_dialog(cx: &mut App) {
	cx.spawn(async move |cx| {
		if let Some(path) = ask_open_path(cx, "Open Layout").await {
			cx.update(|cx| open_layout_path(path, cx));
		}
	})
	.detach();
}

pub fn open_default_layout(cx: &mut App) {
	cx.spawn(async move |cx| {
		if !confirm_close_layout(cx).await {
			return;
		}
		cx.update(|cx| {
			app(cx).update(cx, |state, cx| {
				let layout = Layout::default_layout(state.lang);
				state.set_layout(layout, None);
				cx.notify();
			})
		});
	})
	.detach();
}

pub fn save_splits_command(save_as: bool, cx: &mut App) {
	cx.spawn(async move |cx| {
		save_splits(save_as, cx).await;
	})
	.detach();
}

pub fn save_layout_command(save_as: bool, cx: &mut App) {
	cx.spawn(async move |cx| {
		save_layout(save_as, cx).await;
	})
	.detach();
}

pub fn set_timing_method(method: TimingMethod, cx: &mut App) {
	handle_command(Command::SetTimingMethod(method), Source::Ui, cx);
}

/// Exits the application, asking to save unsaved splits and layout first.
pub fn quit(cx: &mut App) {
	cx.spawn(async move |cx| {
		if !confirm_close_splits(cx).await || !confirm_close_layout(cx).await {
			return;
		}
		cx.update(|cx| {
			app(cx).update(cx, |state, _| {
				state.remember_splits();
				state.save_config();
			});
			cx.quit();
		});
	})
	.detach();
}
