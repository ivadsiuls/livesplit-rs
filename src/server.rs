//! LiveSplit's TCP server. It speaks the same line-based protocol as LiveSplit
//! (`startorsplit`, `getcurrenttime`, ...), so existing tools keep working, and
//! `livesplit-rs --send <command>` uses it to drive the timer from compositor
//! keybindings on Wayland.

use std::{
	io::{BufRead, BufReader, Write},
	net::{Shutdown, TcpListener, TcpStream},
	sync::{
		Arc,
		atomic::{AtomicBool, Ordering},
	},
	thread,
};

use livesplit_core::{
	Lang, SharedTimer, TimeSpan, Timer, TimerPhase, TimingMethod,
	analysis::{state_helper, sum_of_segments::calculate_best},
	timing::formatter::{Complete, TimeFormatter},
};

use crate::commands::{Command, Sender, Source};

pub struct Server {
	port: u16,
	stop: Arc<AtomicBool>,
}

impl Server {
	pub fn start(port: u16, timer: SharedTimer, commands: Sender) -> std::io::Result<Self> {
		let listener = TcpListener::bind(("127.0.0.1", port))?;
		let stop = Arc::new(AtomicBool::new(false));
		let thread_stop = stop.clone();
		thread::Builder::new().name("livesplit-server".into()).spawn(move || {
			for stream in listener.incoming() {
				if thread_stop.load(Ordering::SeqCst) {
					break;
				}
				let Ok(stream) = stream else {
					continue;
				};
				let timer = timer.clone();
				let commands = commands.clone();
				let _ = thread::Builder::new()
					.name("livesplit-client".into())
					.spawn(move || handle_client(stream, timer, commands));
			}
		})?;
		Ok(Self { port, stop })
	}
}

impl Drop for Server {
	fn drop(&mut self) {
		self.stop.store(true, Ordering::SeqCst);
		// Wake the accept loop up so it notices the stop flag.
		if let Ok(stream) = TcpStream::connect(("127.0.0.1", self.port)) {
			let _ = stream.shutdown(Shutdown::Both);
		}
	}
}

fn handle_client(stream: TcpStream, timer: SharedTimer, commands: Sender) {
	let Ok(mut writer) = stream.try_clone() else {
		return;
	};
	let reader = BufReader::new(stream);
	for line in reader.lines() {
		let Ok(line) = line else {
			break;
		};
		let line = line.trim();
		if line.is_empty() {
			continue;
		}
		if let Some(response) = process(line, &timer, &commands)
			&& writer.write_all(format!("{response}\r\n").as_bytes()).is_err()
		{
			break;
		}
	}
}

fn format_time(time: Option<TimeSpan>) -> String {
	Complete.format(time, Lang::English).to_string()
}

fn parse_time(text: &str) -> Option<TimeSpan> {
	TimeSpan::parse(text.trim(), Lang::English).ok()
}

fn current_time(timer: &Timer, method: TimingMethod) -> Option<TimeSpan> {
	timer.snapshot().current_time()[method]
}

/// Handles one command line. Returns the response for queries.
pub fn process(line: &str, timer: &SharedTimer, commands: &Sender) -> Option<String> {
	let (name, argument) = match line.split_once(' ') {
		Some((name, argument)) => (name, argument.trim()),
		None => (line, ""),
	};
	let send = |command: Command| {
		let _ = commands.send((command, Source::Server));
		None
	};

	match name.to_ascii_lowercase().as_str() {
		"starttimer" => send(Command::Start),
		"startorsplit" => send(Command::SplitOrStart),
		"split" => send(Command::Split),
		"unsplit" => send(Command::UndoSplit),
		"skipsplit" => send(Command::SkipSplit),
		"pause" => send(Command::Pause),
		"resume" => send(Command::Resume),
		"togglepause" => send(Command::TogglePauseOrStart),
		"reset" => send(Command::Reset),
		"undoallpauses" => send(Command::UndoAllPauses),
		"switchcomparisonnext" | "nextcomparison" => send(Command::NextComparison),
		"switchcomparisonprevious" | "previouscomparison" => send(Command::PreviousComparison),
		"initgametime" => send(Command::InitializeGameTime),
		"setgametime" => parse_time(argument).and_then(|time| send(Command::SetGameTime(time))),
		"setloadingtimes" => parse_time(argument).and_then(|time| send(Command::SetLoadingTimes(time))),
		"pausegametime" => send(Command::PauseGameTime),
		"unpausegametime" | "resumegametime" => send(Command::ResumeGameTime),
		"setcomparison" => send(Command::SetComparison(argument.to_string())),
		"switchto" => match argument.to_ascii_lowercase().as_str() {
			"realtime" => send(Command::SetTimingMethod(TimingMethod::RealTime)),
			"gametime" => send(Command::SetTimingMethod(TimingMethod::GameTime)),
			_ => None,
		},
		"setcustomvariable" => {
			let (key, value) = argument.split_once(' ').unwrap_or((argument, ""));
			send(Command::SetCustomVariable(key.to_string(), value.to_string()))
		}
		"ping" => Some("pong".to_string()),
		query => {
			let timer = timer.read().unwrap();
			query_response(query, argument, &timer)
		}
	}
}

fn query_response(query: &str, argument: &str, timer: &Timer) -> Option<String> {
	let method = timer.current_timing_method();
	let comparison = if argument.is_empty() {
		timer.current_comparison().to_string()
	} else {
		argument.to_string()
	};
	let run = timer.run();
	let index = timer.current_split_index();

	let response = match query {
		"getcurrenttime" => {
			let method = if timer.is_game_time_initialized() {
				TimingMethod::GameTime
			} else {
				TimingMethod::RealTime
			};
			format_time(current_time(timer, method))
		}
		"getcurrentrealtime" => format_time(current_time(timer, TimingMethod::RealTime)),
		"getcurrentgametime" => format_time(current_time(timer, TimingMethod::GameTime)),
		"getfinaltime" => {
			let time = if timer.current_phase() == TimerPhase::Ended {
				current_time(timer, method)
			} else {
				run.segments().last().and_then(|segment| segment.comparison(&comparison)[method])
			};
			format_time(time)
		}
		"getdelta" => {
			let delta = state_helper::last_delta(run, index.unwrap_or(run.len().saturating_sub(1)), &comparison, method);
			match delta {
				Some(delta) if delta >= TimeSpan::zero() => format!("+{}", format_time(Some(delta))),
				delta => format_time(delta),
			}
		}
		"getlastsplittime" => {
			let time = index
				.filter(|&index| index > 0)
				.and_then(|index| run.segment(index - 1).split_time()[method]);
			format_time(time)
		}
		"getcomparisonsplittime" => {
			let time = index.and_then(|index| run.segments().get(index)).and_then(|segment| segment.comparison(&comparison)[method]);
			format_time(time)
		}
		"getpredictedtime" => {
			let time = run.segments().last().and_then(|segment| segment.comparison(&comparison)[method]);
			format_time(time)
		}
		"getbestpossibletime" => {
			let time = calculate_best(run.segments(), false, true, method);
			format_time(time)
		}
		"getsplitindex" => index.map_or(-1, |index| index as i64).to_string(),
		"getcurrentsplitname" => index
			.and_then(|index| run.segments().get(index))
			.map(|segment| segment.name().to_string())
			.unwrap_or_default(),
		"getprevioussplitname" => index
			.filter(|&index| index > 0)
			.and_then(|index| run.segments().get(index - 1))
			.map(|segment| segment.name().to_string())
			.unwrap_or_default(),
		"getcurrenttimerphase" => match timer.current_phase() {
			TimerPhase::NotRunning => "NotRunning",
			TimerPhase::Running => "Running",
			TimerPhase::Ended => "Ended",
			TimerPhase::Paused => "Paused",
		}
		.to_string(),
		"getattemptcount" => run.attempt_count().to_string(),
		"getcompletedcount" => run
			.attempt_history()
			.iter()
			.filter(|attempt| attempt.time().real_time.is_some())
			.count()
			.to_string(),
		"getcurrentcomparison" => timer.current_comparison().to_string(),
		"getcurrenttimingmethod" => match method {
			TimingMethod::RealTime => "RealTime",
			TimingMethod::GameTime => "GameTime",
		}
		.to_string(),
		_ => return None,
	};
	Some(response)
}

/// `livesplit-rs --send <command>`: sends one command to a running instance
/// and prints its response, if any.
pub fn send_command(port: u16, command: &str) -> std::io::Result<()> {
	let mut stream = TcpStream::connect(("127.0.0.1", port))?;
	stream.write_all(format!("{command}\r\n").as_bytes())?;
	let lowercase = command.to_ascii_lowercase();
	if lowercase.starts_with("get") || lowercase == "ping" {
		let mut reader = BufReader::new(stream);
		let mut line = String::new();
		reader.read_line(&mut line)?;
		println!("{}", line.trim_end());
	} else {
		stream.shutdown(Shutdown::Write)?;
	}
	Ok(())
}
