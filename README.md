<img src="assets/icon.svg" width="64" height="64" alt="">

# livesplit-rs

A port of [LiveSplit](https://github.com/LiveSplit/LiveSplit), the speedrun timer, to Linux, macOS and Windows, written in Rust with [GPUI](https://www.gpui.rs) and [GPUI Kit](https://gpui-kit.com).

The timing, splits, comparisons and layout rendering come from [livesplit-core](https://github.com/LiveSplit/livesplit-core), the Rust engine behind LiveSplit One. Because of that, splits and layouts behave the same way they do in LiveSplit, and layouts look the same. This project supplies the desktop application around it: the windows, menus, editors, hotkeys and settings.

## Features

- **Timer window**: borderless, like LiveSplit. Drag it anywhere to move it, drag its edges to resize it, and scroll to move through the splits.
- **Right-click menu** with LiveSplit's entries:
  - Edit Splits, Open Splits (recent files and From File), Save Splits, Save Splits As, Close Splits
  - Control: Start/Split, Reset, Undo Split, Skip Split, Pause, Undo All Pauses, Global Hotkeys, start or stop the TCP server
  - Compare Against: every comparison, plus Real Time and Game Time
  - Edit Layout, Open Layout (recent, From File, Default), Save Layout, Save Layout As
  - Settings, About, Exit
- **Splits Editor**: game and category, game and segment icons, offset, attempts, Real Time and Game Time, segment times, best segments, custom comparisons (add, rename, remove), insert, remove and reorder segments, clear history, clear times, and goal comparisons.
- **Layout Editor**: all of livesplit-core's components (Title, Splits, Timer, Detailed Timer, Previous Segment, Sum of Best, Graph, Delta, PB Chance, Possible Time Save, Text, Separator, Blank Space and more). It shows every component and layout setting, including colors, gradients, fonts and background images, and previews changes live in the timer window.
- **Settings**: hotkeys, global hotkeys, double tap prevention, hotkey delay, "Warn On Reset If Better Times", refresh rate and the TCP server.
- **Asks before throwing work away**: you get LiveSplit's prompts for unsaved splits and layouts, and for keeping new best times on reset.
- **Opens other timers' files**: LiveSplit `.lss` splits and splits from other timers (WSplit, SplitterZ, Llanfair, Urn, and more). Layouts open as LiveSplit `.lsl` and livesplit-core `.ls1l`. Layouts are saved as `.ls1l`, because livesplit-core cannot write `.lsl`.
- **LiveSplit Server**: the same line-based TCP protocol on port 16834, so tools written for LiveSplit Server work with it.

This is an unofficial port and isn't affiliated with the LiveSplit project.

## Download

Get the latest build from [Releases](https://github.com/ivadsiuls/livesplit-rs/releases):

| Platform | File |
| --- | --- |
| Linux (x86_64) | `livesplit-rs_<version>_x86_64.AppImage`: make it executable (`chmod +x`) and run it |
| Windows (x86_64) | `livesplit-rs_<version>_x64_en-US.msi` |
| macOS (Apple Silicon and Intel) | `livesplit-rs_<version>_aarch64.dmg` or `..._x64.dmg` |

The builds aren't code signed. On Windows, SmartScreen may warn the first time: choose "More info", then "Run anyway". On macOS, right-click the app and choose Open the first time, or run `xattr -dr com.apple.quarantine /Applications/livesplit-rs.app`. Global hotkeys on macOS need permission under System Settings > Privacy & Security > Accessibility (and Input Monitoring).

## Build from source

You need a recent stable Rust toolchain (1.100 or newer). On Linux:

```sh
./install.sh
```

This builds a release binary, installs it to `~/.cargo/bin/livesplit-rs`, and adds a "LiveSplit" entry to your application launcher. Settings are stored in `~/.config/livesplit-rs/settings.json`.

On Linux you also need the usual GPUI dependencies: Vulkan drivers, `libxkbcommon`, Wayland or X11, and `xdg-desktop-portal` for the file pickers.

## Hotkeys on Wayland

Global hotkeys use livesplit-core's hotkey hook. On X11 they work out of the box. On Wayland, an app can only see keys pressed in other windows by reading `/dev/input`, which requires the `input` group:

```sh
sudo usermod -aG input $USER   # then log out and back in
```

If you would rather not do that, bind keys in your compositor to `livesplit-rs --send`, which talks to the running timer over the TCP server. Hyprland example:

```
bind = , KP_End,  exec, livesplit-rs --send startorsplit
bind = , KP_Next, exec, livesplit-rs --send reset
bind = , KP_Up,   exec, livesplit-rs --send unsplit
bind = , KP_Down, exec, livesplit-rs --send skipsplit
bind = , KP_Begin, exec, livesplit-rs --send togglepause
```

When the timer window has focus, its hotkeys always work, global or not.

## Window management

The timer window uses the app id `livesplit-rs`. Tiling compositors should float it. On Hyprland:

```
windowrule = float, class:^(livesplit-rs)$
windowrule = pin, title:^(LiveSplit)$
```

With Hyprland's Lua configuration (0.56 and newer):

```lua
hl.window_rule({ name = "livesplit-rs", match = { class = "livesplit-rs" }, float = true })
```

`pin` keeps the timer visible on every workspace. It replaces LiveSplit's "Always on Top", which Wayland doesn't let applications set themselves.

## TCP server commands

`livesplit-rs --send <command>` sends one command and prints the reply. Other programs can connect to `127.0.0.1:16834` and send commands followed by a newline.

| Changes the timer | Queries |
| --- | --- |
| `starttimer`, `startorsplit`, `split`, `unsplit`, `skipsplit` | `getcurrenttime`, `getcurrentrealtime`, `getcurrentgametime` |
| `pause`, `resume`, `togglepause`, `reset`, `undoallpauses` | `getdelta [comparison]`, `getlastsplittime`, `getcomparisonsplittime` |
| `setcomparison <name>`, `switchto realtime\|gametime` | `getfinaltime`, `getpredictedtime`, `getbestpossibletime` |
| `nextcomparison`, `previouscomparison` | `getsplitindex`, `getcurrentsplitname`, `getprevioussplitname` |
| `initgametime`, `setgametime <time>`, `setloadingtimes <time>` | `getcurrenttimerphase`, `getattemptcount`, `getcompletedcount` |
| `pausegametime`, `unpausegametime`, `setcustomvariable <name> <value>` | `getcurrentcomparison`, `getcurrenttimingmethod`, `ping` |

## Not ported (yet)

- ASL auto splitters. They are C# scripts that read Windows process memory. livesplit-core's WebAssembly auto splitters could take their place.
- speedrun.com, racing and sharing integrations
- Always on Top on Wayland (use your compositor, see above)
- The macOS and Windows builds come from CI and haven't been tested on real machines yet.

## Development

```sh
cargo run --release -- path/to/splits.lss
```

`LIVESPLIT_RS_OPEN=splits-editor|layout-editor|settings|about` opens that window at startup, which makes testing quicker.

## Releasing

Push a version tag and the [Release workflow](.github/workflows/release.yml) builds the AppImage, MSI and DMGs with [cargo-packager](https://github.com/crabnebula-dev/cargo-packager) and publishes them:

```sh
git tag v0.1.0 && git push origin v0.1.0
```

To build a package locally, run `cargo build --release` and then `cargo packager --release --formats appimage` (or `wix` or `dmg` on those systems).

## License

MIT. LiveSplit and livesplit-core are MIT licensed by their authors. The app icon is LiveSplit's icon, from the LiveSplit repository.
