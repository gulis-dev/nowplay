# AGENTS.md

Instructions for AI coding agents (Claude Code, Codex and similar) that install or configure nowplay for a user. Read the whole file before you act.

nowplay is a full-screen terminal program for Windows. It shows what is playing (cover, title, artist, progress) using the Windows media API. One exe, one TOML style file, and `nowplay check` for status as JSON.

## Rules

- Windows 10 1809 or newer, or Windows 11. Nothing else is supported.
- Do not run `nowplay` with no arguments in your own shell. It is a TUI, it needs a real terminal and exits with `needs a terminal` otherwise. Use `nowplay check` to see the state. Ask the user to look at the screen when something visual matters.
- Do not run `nowplay style edit` and do not tell nowplay to open an editor. Edit the file directly.
- Never overwrite, regenerate, reorder or reformat the user's style file. Change only the lines you need.
- Uncomment only the keys you change. Every key set in style.toml wins over the theme.
- Run `nowplay check` after every install and every style edit. Fix `style.error` before you finish.
- Run `nowplay style reset` only when the user asks for a reset. It copies the current file to `style.toml.bak` (replacing any older .bak) and writes the default template.
- The user may be in Windows PowerShell 5.1: no `&&`, `||`, `??` or `?:`. From Git Bash, call PowerShell scripts with `powershell.exe -NoProfile -ExecutionPolicy Bypass -File ...`.

## Install

Pick one. All of them end with `nowplay check`.

### A. install.ps1 (preferred)

From a clone of the repo:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
```

Without a clone:

```powershell
$s = Join-Path $env:TEMP 'nowplay-install.ps1'
Invoke-WebRequest https://raw.githubusercontent.com/gulis-dev/nowplay/main/install.ps1 -OutFile $s -UseBasicParsing
powershell -NoProfile -ExecutionPolicy Bypass -File $s -Repo gulis-dev/nowplay
```

What it does:

- With `-FromSource`, or when it sits next to nowplay's `Cargo.toml` and `cargo` is on PATH: `cargo install --path <repo> --locked --force` (from GitHub when there is no clone).
- Otherwise: downloads the `nowplay.exe` asset of the latest release into `%LOCALAPPDATA%\Programs\nowplay\`, adds that folder to the user PATH if it is missing, and updates PATH for its own session.
- Runs `nowplay check` and prints the JSON.
- Exit code 0 on success. Exit code 1 if the install failed or if `nowplay check` reported a problem. The last red or yellow line says which.

### B. Release exe by hand

1. Read `https://api.github.com/repos/gulis-dev/nowplay/releases/latest` and take the asset named `nowplay.exe`.
2. Save it as `%LOCALAPPDATA%\Programs\nowplay\nowplay.exe`. Create the folder if needed.
3. Add `%LOCALAPPDATA%\Programs\nowplay` to the user PATH (`HKCU\Environment`, value `Path`), not the machine PATH. Skip it if it is already there.
4. Your current shell does not see the new PATH. Call the exe by its full path, or add the folder to `$env:Path` for this session.

### C. Cargo

```
cargo install --git https://github.com/gulis-dev/nowplay --locked
```

Needs Rust 1.85 or newer. The exe lands in `%USERPROFILE%\.cargo\bin`, which rustup puts on PATH.

### Updating

Run the same install again. The release path renames a running `nowplay.exe` aside, so open nowplay windows keep working. `cargo install` fails while nowplay runs: ask the user to close it first.

## Verify: `nowplay check`

`nowplay check` loads the style the same way the UI does, asks Windows for media sessions once, prints JSON and exits. It needs no terminal and changes nothing. `nowplay --style PATH check` checks another style file.

```json
{
  "media": {
    "artist": "Some Artist",
    "error": null,
    "has_cover": true,
    "ok": true,
    "playing": true,
    "selected": "Spotify.exe",
    "sessions": ["Spotify.exe"],
    "source": "auto",
    "title": "Some Track"
  },
  "ok": true,
  "style": {
    "error": null,
    "exists": true,
    "ok": true,
    "path": "C:\\Users\\you\\AppData\\Roaming\\nowplay\\style.toml",
    "theme": "moss",
    "themes": ["moss", "amber", "mono", "gruvbox", "catppuccin", "terminal"]
  },
  "terminal": "WezTerm",
  "version": "0.1.0"
}
```

| Field | Meaning |
| --- | --- |
| `ok` | `style.ok` and `media.ok` are both true. Exit code is 0 when true, 1 when false. |
| `version` | nowplay version. |
| `style.path` | Style file in use: `%APPDATA%\nowplay\style.toml`, or the `--style` path. |
| `style.exists` | False until the first `nowplay` run, `nowplay theme NAME` or `nowplay style edit`. A missing file means the moss theme with no overrides. That is fine. |
| `style.ok`, `style.error` | Whether the style loads. The error names the file, the line and the key. |
| `style.theme` | Theme in use. Null when the style does not load. |
| `style.themes` | Built-in themes, then the user's own. |
| `media.ok`, `media.error` | Whether the Windows media API could be read. |
| `media.source` | The `source` setting used. `"auto"` when the style does not load. |
| `media.sessions` | App ids of every player Windows knows about right now. |
| `media.selected` | App id of the session nowplay picked. Null when none matches. |
| `media.title`, `media.artist`, `media.playing` | Current track. Null when `selected` is null. |
| `media.has_cover` | Whether the player sent a cover image. |
| `terminal` | `TERM_PROGRAM`, `"Windows Terminal"` when `WT_SESSION` is set, otherwise `"unknown"`. Information only. |

`ok` does not cover "nothing is playing". Check the media fields as well.

### What to do for each failure

**`style.ok` is false.** Read `style.error`. It looks like `style.toml line 12: colors.titel is not a known setting (typo?)`. Open the file at that line and fix what the message says:

- unknown key: a typo, or a key under the wrong `[section]`. A top-level key (`theme`, `source`) written below a section header counts as part of that section.
- wrong type: `must be an integer like 1, not string` means remove the quotes, and so on. See the type column in the reference below.
- bad value: the message lists the allowed values.
- TOML syntax: a missing quote, bracket or `=`. The line number points at it.
- a message that starts with `theme "NAME":` is about the user's own theme file, `themes\NAME.toml` next to style.toml. Those messages carry no line number.

Run `nowplay check` again until `style.ok` is true. A running nowplay keeps its last good style meanwhile and shows the error on its bottom line.

**`media.ok` is false.** `media.error` says why. `Windows media controls unavailable: ...` means the API is missing or not reachable: Windows older than 10 1809, or nowplay runs outside the user's desktop session (SSH, a service, a container or sandbox). Config cannot fix this. Tell the user, and have them run `nowplay check` in a normal terminal on their desktop. Any other error: run `nowplay check` once more, it can be a one-off.

**`media.sessions` is empty.** No player has a media session. This is not an install problem. Ask the user to start playback in Spotify or another player that shows up in the Windows media flyout, then run `nowplay check` again.

**`media.selected` is null but `media.sessions` is not empty.** The `source` setting matches no session. `source` is matched case-insensitively as a substring of the app id. Set it to `"auto"`, or to a distinctive part of one of the ids in `media.sessions` (for `"Spotify.exe"`, `"spotify"` works). Then check again.

**`media.has_cover` is false.** The player did not send a cover yet, or never does. nowplay shows an empty square in `colors.cover_empty`. Not an error.

## Changing the style

1. `nowplay style` prints the path of the style file. Read the file before you change it.
2. If `style.exists` is false, create it with `nowplay theme moss` (or the theme the user wants). That writes the commented template. Do not write the file from scratch.
3. To switch theme: `nowplay theme NAME`. It only rewrites the top-level `theme = ...` line. `nowplay themes` lists the names, `*` marks the current one.
4. To change one setting: find its line under its `[section]`. In the template every key is there, commented out, for example `# title          = "#a6d492"`. Remove the `# `, set the value, keep the line in its section.
5. If the line is not there, add `key = value` under the right `[section]` header. Add the header if it is missing. Never write the same header twice, TOML rejects it.
6. Run `nowplay check`. If `style.ok` is false, fix `style.error` and check again.
7. A running nowplay applies the saved file within half a second. Nothing to restart.

Leave every other key commented. Settings come in layers: the built-in moss theme (has every key), then the chosen theme, then the uncommented lines of style.toml. A default you uncomment "just to be explicit" overrides every theme the user picks later, and theme switching looks broken.

Example: the user wants the gruvbox theme without a border and with elapsed and total time.

```toml
theme = "gruvbox"
source = "auto"

[layout]
border = "none"

[bar]
time = "both"
```

### Style reference

Top-level keys must come before the first `[section]` header. Every value must have the TOML type of its default: strings in quotes, integers without quotes or decimals, `true` or `false`, and `padding` as an array of 4 integers.

| Key | Type | Allowed values | Default (moss) |
| --- | --- | --- | --- |
| `theme` | string | a name from `nowplay themes` | `"moss"` |
| `source` | string | `"auto"`: Spotify when it has a session, otherwise the session Windows calls current. `"spotify"`: only Spotify. Any other text: the first session whose app id contains it, case-insensitive. | `"auto"` |
| `colors.background` | color | color, `"terminal"` keeps the terminal background. A hex color is also set as the terminal's own background while nowplay runs | `"#17181b"` |
| `colors.title` | color | color | `"#a6d492"` |
| `colors.artist` | color | color, also the time label | `"#8a9578"` |
| `colors.dim` | color | color for text and bar when paused or idle, and for short messages | `"#6a7562"` |
| `colors.bar_done` | color | color | `"#8ec07c"` |
| `colors.bar_left` | color | color | `"#2e332c"` |
| `colors.cover_empty` | color | color of the square shown before a cover arrives | `"#202226"` |
| `colors.border` | color | border when the terminal window is not focused | `"#3a403b"` |
| `colors.border_focused` | color | border when the terminal window is focused | `"#7fb35f"` |
| `layout.mode` | string | `"auto"` (whichever gives the bigger cover), `"vertical"` (cover above text), `"horizontal"` (cover left of text) | `"auto"` |
| `layout.border` | string | `"none"`, `"plain"`, `"rounded"`, `"double"`, `"thick"` | `"plain"` |
| `layout.padding` | array of 4 integers | `[top, right, bottom, left]` in cells, each 0 to 20 | `[0, 1, 0, 1]` |
| `layout.gap` | integer | 0 to 10. Rows between cover and text, or 2 x gap columns in horizontal mode | `1` |
| `cover.show` | boolean | `true`, `false` | `true` |
| `cover.max_pixels` | integer | 4 to 512. Cap on cover width in pixels. Lower is blockier | `64` |
| `cover.dim_paused` | boolean | grey the cover out while paused | `true` |
| `cover.grayscale` | boolean | black and white cover | `false` |
| `bar.done` | string | exactly one character, one column wide | `"━"` |
| `bar.left` | string | exactly one character, one column wide | `"─"` |
| `bar.time` | string | `"remaining"`, `"elapsed"`, `"both"`, `"none"` | `"remaining"` |
| `symbols.playing` | string | any text, shown before the title while playing | `"▶ "` |
| `symbols.paused` | string | any text, shown before the title while paused | `"‖ "` |

A color is one of:

- `"#rrggbb"` or `"#rgb"`
- an ANSI name that follows the terminal palette: `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, `bright-black` (also `gray`, `grey`), `bright-red`, `bright-green`, `bright-yellow`, `bright-blue`, `bright-magenta`, `bright-cyan`, `bright-white`
- `"terminal"` (also `"default"`, `"none"`) for the terminal's own color

Case does not matter and `_` works like `-`.

The cover needs at least 6 free columns, otherwise only text is shown.

### Built-in themes

| Theme | Look |
| --- | --- |
| `moss` | default, dark grey with soft greens |
| `amber` | old amber CRT, block bar, 40 pixel cover |
| `mono` | black and white, grayscale cover |
| `gruvbox` | gruvbox dark, rounded border |
| `catppuccin` | catppuccin mocha, rounded border |
| `terminal` | ANSI names only, follows the terminal's palette |

### Own themes

A theme is a TOML file in the `themes` folder next to the style file: `%APPDATA%\nowplay\themes\NAME.toml`. It has the same sections as style.toml, sets only the keys it changes, and has no `theme` key. A file named like a built-in theme replaces it. Switch to it with `nowplay theme NAME`, then run `nowplay check`.

```toml
# themes\ocean.toml
[colors]
title = "#7fdbff"
bar_done = "#39cccc"
border_focused = "#7fdbff"

[layout]
border = "rounded"
```

### More than one style

`--style PATH` makes any command use another style file, for example one per pane: `nowplay --style C:\Users\you\nowplay-small.toml`. Own themes for that file live in the `themes` folder next to it. Check it with `nowplay --style PATH check`.

## Opening nowplay from a window manager or terminal

nowplay sets its window title to `nowplay`. Window rules can match on that title.

### GlazeWM (3.x)

Config: `%USERPROFILE%\.glzr\glazewm\config.yaml`.

1. Read the file. Search it for the binding you plan to use and pick one that is free.
2. Add one entry to the existing `keybindings:` list. Do not add a second `keybindings:` key.
3. If the user wants it floating, add one entry to the existing `window_rules:` list.
4. Reload: `glazewm command wm-reload-config`, or the user's reload binding (`alt+shift+r` in the default config).

```yaml
keybindings:
  - commands: ['shell-exec wezterm-gui start nowplay']
    bindings: ['alt+shift+n']

window_rules:
  - commands: ['set-floating --centered --width 480px --height 300px']
    match:
      - window_title: { equals: 'nowplay' }
```

For Windows Terminal use `shell-exec wt -w new --size 48,22 --title nowplay nowplay`. GlazeWM rules run on window creation and on title changes, so the title rule catches the window once nowplay sets its title. It also catches any other terminal window where the user runs nowplay. If that is a problem, use a window class: `shell-exec wezterm-gui start --always-new-process --class nowplay nowplay` and match `window_class: { equals: 'nowplay' }`.

### komorebi

Float it by title in `komorebi.json`: `"floating_applications": [{ "kind": "Title", "id": "nowplay", "matching_strategy": "Equals" }]`.

### WezTerm

From inside WezTerm: `wezterm cli split-pane --right --percent 30 -- nowplay`.

As a key in the WezTerm config (`%USERPROFILE%\.wezterm.lua` or `%USERPROFILE%\.config\wezterm\wezterm.lua`), inside `config.keys`. WezTerm reloads its config on save.

```lua
{ key = 'N', mods = 'ALT|SHIFT', action = wezterm.action.SplitPane {
    direction = 'Right', size = { Percent = 30 }, command = { args = { 'nowplay' } } } },
```

### Windows Terminal

New window: `wt -w new --size 48,22 --title nowplay nowplay`. Split of the current window: `wt -w 0 split-pane -V --size 0.3 nowplay`.

## Keys (to tell the user)

`n` / `p` or Right / Left: next / previous. Space: play / pause. `t`: next theme. `e`: edit style. `r`: reload style. `?` or `h`: help. `q`, Esc or Ctrl+C: quit.

## Uninstall

1. Release install: delete `%LOCALAPPDATA%\Programs\nowplay` and remove it from the user PATH:

```powershell
$dir = Join-Path $env:LOCALAPPDATA 'Programs\nowplay'
Remove-Item -Recurse -Force $dir
$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
$old = [string]$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
$new = ($old -split ';' | Where-Object { $_ -and ([Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') -ne $dir) }) -join ';'
$key.SetValue('Path', $new, $key.GetValueKind('Path'))
$key.Close()
```

2. Cargo install: `cargo uninstall nowplay`.
3. Remove the GlazeWM, komorebi or WezTerm entries you added.
4. The style folder `%APPDATA%\nowplay` (style.toml, style.toml.bak, themes) holds the user's settings. Delete it only when the user asks.
