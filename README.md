# nowplay

Spotify now playing in your Windows terminal: album cover in half-block pixels, title, artist and a progress bar. Also works with YouTube in the browser, Apple Music, foobar2000 and any other player that shows up in the Windows media flyout.

A small TUI for WezTerm, Windows Terminal and tiling window managers like GlazeWM and komorebi. No Spotify API key, no login.

![nowplay](docs/screenshot.png)

## Features

- Reads the current track from Windows (Global System Media Transport Controls). No Spotify API, no login, no tokens.
- Works with any player that shows up in the Windows media flyout: Spotify, browsers, foobar2000 and others. `source = "auto"` prefers Spotify when it runs.
- Album cover drawn with `▀` half blocks, two pixels per cell. Any truecolor terminal works, no sixel or kitty graphics needed.
- Layout follows the pane: cover on top in a tall pane, cover on the left in a wide one, text only when the pane is tiny.
- Next, previous and play/pause from the keyboard.
- Six built-in themes (moss, amber, mono, gruvbox, catppuccin, terminal) and your own. One TOML file, reloaded on save. Mistakes show up in the UI with the line number.
- `nowplay check` prints the status as JSON, for scripts and AI agents.
- One exe, about 1.3 MB. No runtime, nothing to install next to it.

## Install

Needs Windows 10 1809 or newer, or Windows 11.

### Download the exe

1. Download `nowplay.exe` from the [latest release](https://github.com/gulis-dev/nowplay/releases/latest).
2. Put it in a folder on your PATH. For example, in PowerShell:

```powershell
$dir = "$env:LOCALAPPDATA\Programs\nowplay"
New-Item -ItemType Directory -Force $dir | Out-Null
Move-Item .\nowplay.exe $dir -Force
[Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";$dir", "User")
```

Open a new terminal and run `nowplay`.

### Cargo

```
cargo install --git https://github.com/gulis-dev/nowplay
```

Needs Rust 1.85 or newer. Both the MSVC and the GNU toolchain work.

### install.ps1

From a clone of this repo:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
```

With Rust installed it builds from the clone with `cargo install`. Without Rust it downloads `nowplay.exe` from the latest release into `%LOCALAPPDATA%\Programs\nowplay` and adds that folder to your user PATH. It ends with `nowplay check`. Add `-FromSource` to force a cargo build.

Without a clone:

```powershell
irm https://raw.githubusercontent.com/gulis-dev/nowplay/main/install.ps1 | iex
```

### Install with an AI agent

Paste this into Claude Code, Codex or a similar agent:

> Install nowplay from https://github.com/gulis-dev/nowplay: follow AGENTS.md and finish with `nowplay check`.

[AGENTS.md](AGENTS.md) tells the agent how to install, verify, change the style without breaking your file, and hook nowplay up to GlazeWM or WezTerm.

## Usage

```
nowplay                 show it in this terminal
nowplay check           status as JSON, for scripts and AI agents (exit code 1 = problem)
nowplay themes          list themes
nowplay theme NAME      switch theme (writes style.toml)
nowplay style           print the style file path
nowplay style edit      open the style file in an editor
nowplay style reset     put back the default style file (old one kept as style.toml.bak)

--style PATH            use another style file (one per pane, for example)
-h, --help              help
-V, --version           version
```

| Key | Action |
| --- | --- |
| `n` or Right | next track |
| `p` or Left | previous track |
| Space | play / pause |
| `t` | next theme (saved to style.toml) |
| `e` | open style.toml in an editor |
| `r` | reload the style |
| `?` or `h` | help |
| `q`, Esc, Ctrl+C | quit (`q` and Esc close the help first) |

`e` and `nowplay style edit` open Notepad. Set `NOWPLAY_EDITOR` to another editor command, for example `code`.

## Styling

The style lives in `%APPDATA%\nowplay\style.toml`. It is created on the first run with every setting listed and commented out. Pick a theme, then uncomment only the lines you want to change:

```toml
theme = "gruvbox"

[layout]
border = "none"
padding = [1, 2, 1, 2]

[bar]
time = "both"        # remaining, elapsed, both, none
```

Save the file and a running nowplay picks up the change. If something is wrong, the bottom line shows it, for example `style.toml line 5: layout.border: "fat" must be none, plain, rounded, double or thick`, and nowplay keeps the last good style. `nowplay check` reports the same error.

Colors are `"#rrggbb"`, ANSI names that follow your terminal palette (`green`, `bright-black`, ...) or `"terminal"` for the terminal's own color. The `terminal` theme uses only those, so it matches whatever colors your terminal has.

Own themes go in `%APPDATA%\nowplay\themes\<name>.toml`, with the same sections as style.toml. They show up in `nowplay themes` and in the `t` rotation.

To run two panes with different looks, give each one its own file: `nowplay --style C:\path\small.toml`.

The full list of settings, with types and allowed values, is in [AGENTS.md](AGENTS.md#style-reference).

## Tiling window managers and terminals

nowplay is a normal terminal program. It sets the window title to `nowplay`, so window rules can match on the title.

### GlazeWM

In `%USERPROFILE%\.glzr\glazewm\config.yaml`, add a binding to the existing `keybindings:` list. Optionally add a window rule to float the window instead of tiling it.

```yaml
keybindings:
  # Open nowplay in its own WezTerm window.
  - commands: ['shell-exec wezterm-gui start nowplay']
    bindings: ['alt+shift+n']

window_rules:
  # Optional: float it, centered, at a fixed size.
  - commands: ['set-floating --centered --width 480px --height 300px']
    match:
      - window_title: { equals: 'nowplay' }
```

With Windows Terminal, use `shell-exec wt -w new --size 48,22 --title nowplay nowplay` instead. Window rules run again when the title changes, so the rule also catches the window after nowplay sets its title. Syntax checked against GlazeWM 3.10.

The title rule also fires when you run nowplay inside your main terminal window. To float only the window from the binding, give WezTerm its own window class and match on that: `shell-exec wezterm-gui start --always-new-process --class nowplay nowplay` with `window_class: { equals: 'nowplay' }`.

### komorebi

Match on the title, for example in `komorebi.json`: `"floating_applications": [{ "kind": "Title", "id": "nowplay", "matching_strategy": "Equals" }]`.

### WezTerm

Split the current pane and run nowplay on the right, 30% wide:

```
wezterm cli split-pane --right --percent 30 -- nowplay
```

Or bind it in `.wezterm.lua`, inside `config.keys`:

```lua
{ key = 'N', mods = 'ALT|SHIFT', action = wezterm.action.SplitPane {
    direction = 'Right', size = { Percent = 30 }, command = { args = { 'nowplay' } } } },
```

### Windows Terminal

A small window of its own, 48 columns by 22 rows:

```
wt -w new --size 48,22 --title nowplay nowplay
```

A split pane in the current window:

```
wt -w 0 split-pane -V --size 0.3 nowplay
```

## How it works

A background thread asks Windows for the media sessions twice a second, picks one by `source`, and reads the title, artist, play state, timeline and cover thumbnail. Between reads, the position moves on by the clock, so the bar stays smooth. The cover is cropped to a square, scaled down to one pixel per cell column, and drawn as `▀` characters with the top pixel as the text color and the bottom pixel as the background. At start nowplay asks the terminal for its cell size, so the cover stays square in any font (it assumes 1:2 cells when the terminal does not answer). The UI is [ratatui](https://ratatui.rs), and the style file is checked for changes every 0.4 s.

More in [docs/design.md](docs/design.md).

## Limitations

- Windows 10 1809+ and Windows 11 only. The media API it reads is a Windows API.
- Needs a truecolor terminal. WezTerm, Windows Terminal, Alacritty and the Windows 10+ console work.
- The cover resolution is the number of cells: a cover 40 columns wide is 40 pixels across. Make the pane bigger for a sharper cover. `cover.max_pixels` caps it.
- Some players do not report track length or position (some browser players, live streams). Then the progress bar is hidden.
- nowplay shows what the player hands to Windows. A player that sends no cover gets an empty square, a player that blocks skip ignores `n` and `p`.
- One player at a time.

Made quickly with Claude Code as a side project. Maybe someone finds it useful.

## License

MIT. See [LICENSE](LICENSE).
