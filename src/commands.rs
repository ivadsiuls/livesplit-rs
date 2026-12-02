//! Timer commands coming from hotkeys, the TCP server and the menus.
//!
//! Everything that changes the timer goes through one queue that the UI thread
//! drains, so features like "Warn On Reset If Better Times" can show a dialog no
//! matter where the command came from.

use std::borrow::Cow;

use livesplit_core::{
	StoredAutoSplitterSettings, TimeSpan, TimingMethod,
	event::{self, CommandSink, Event},
};

#[derive(Clone, Debug)]
pub enum Command {
	Start,
	Split,
	SplitOrStart,
	Reset,
	UndoSplit,
	SkipSplit,
	TogglePauseOrStart,
	Pause,
	Resume,
	UndoAllPauses,
	PreviousComparison,
	NextComparison,
	SetComparison(String),
	ToggleTimingMethod,
	SetTimingMethod(TimingMethod),
	InitializeGameTime,
	SetGameTime(TimeSpan),
	PauseGameTime,
	ResumeGameTime,
	SetLoadingTimes(TimeSpan),
	SetCustomVariable(String, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
	Hotkey,
	Server,
	Ui,
}

pub type Sender = flume::Sender<(Command, Source)>;

/// The command sink handed to livesplit-core's hotkey system. It forwards every
/// hotkey press into the command queue instead of touching the timer directly.
#[derive(Clone)]
pub struct HotkeySink(pub Sender);

impl HotkeySink {
	fn send(&self, command: Command) -> impl Future<Output = event::Result> + 'static {
		let _ = self.0.send((command, Source::Hotkey));
		std::future::ready(Ok(Event::Unknown))
	}
}

impl CommandSink for HotkeySink {
	fn start(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::Start)
	}

	fn split(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::Split)
	}

	fn split_or_start(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::SplitOrStart)
	}

	fn reset(&self, _save_attempt: Option<bool>) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::Reset)
	}

	fn undo_split(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::UndoSplit)
	}

	fn skip_split(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::SkipSplit)
	}

	fn toggle_pause_or_start(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::TogglePauseOrStart)
	}

	fn pause(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::Pause)
	}

	fn resume(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::Resume)
	}

	fn undo_all_pauses(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::UndoAllPauses)
	}

	fn switch_to_previous_comparison(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::PreviousComparison)
	}

	fn switch_to_next_comparison(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::NextComparison)
	}

	fn set_current_comparison(&self, comparison: Cow<str>) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::SetComparison(comparison.into_owned()))
	}

	fn toggle_timing_method(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::ToggleTimingMethod)
	}

	fn set_current_timing_method(&self, method: TimingMethod) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::SetTimingMethod(method))
	}

	fn initialize_game_time(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::InitializeGameTime)
	}

	fn set_game_time(&self, time: TimeSpan) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::SetGameTime(time))
	}

	fn pause_game_time(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::PauseGameTime)
	}

	fn resume_game_time(&self) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::ResumeGameTime)
	}

	fn set_loading_times(&self, time: TimeSpan) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::SetLoadingTimes(time))
	}

	fn set_custom_variable(&self, name: Cow<str>, value: Cow<str>) -> impl Future<Output = event::Result> + 'static {
		self.send(Command::SetCustomVariable(name.into_owned(), value.into_owned()))
	}

	fn set_auto_splitter_settings(
		&self,
		_settings: StoredAutoSplitterSettings,
	) -> impl Future<Output = event::Result> + 'static {
		std::future::ready(Ok(Event::Unknown))
	}
}
