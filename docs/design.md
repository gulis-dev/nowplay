# nowplay design notes

## Goals

- Show what is playing in a terminal pane, readable at a glance, at any pane size from a 20 x 3 strip to a full screen.
- Work with any Windows media player, without accounts or network access.
- One small exe that starts at once, so a keybinding can open it in a fresh window.
- Style in one text file that a person and an AI agent edit the same way, with errors that say which line is wrong.
- Fit tiling setups: a normal terminal window with a fixed title (`nowplay`) that window rules can match.

## Non-goals

- Being a music client: no library, search, playlists, queue, lyrics, seeking or volume.
- The Spotify Web API. It needs an app registration, OAuth and the network, for data Windows already has.
- Linux and macOS. They would need separate backends (MPRIS, MediaRemote).
- Image protocols (sixel, kitty graphics, iTerm2 inline images).
- A settings screen. The file is the settings screen.
- A tray app or background service.

## Architecture

```
main.rs    CLI, terminal setup, event loop
term.rs    cell size query and terminal background (escape sequences crossterm lacks)
media.rs   background thread that reads Windows media sessions
style.rs   style file: layers, validation, error lines, theme switching
cover.rs   cover image to half-block cells
ui.rs      layout, text, progress bar, status line, help
```

**main.** Arguments are matched by hand, there are only a few commands. `nowplay` with no command sets up the terminal with ratatui, sets the title to `nowplay`, turns on focus events (for the focused border color), asks the terminal for its cell size, and loops: tick, draw, wait up to 100 ms for a key. While it runs, a hex `colors.background` is also sent to the terminal as its own background (OSC 11), so the strip past the last full cell matches the theme. It is reset on exit. `check` builds its JSON from the same style loader and a one-off media read.

**media thread.** Owns the Global System Media Transport Controls session manager. Every 500 ms, or right after a command, it picks a session by `source` and reads the app id, title, artist, play state, timeline and thumbnail. It publishes a snapshot and a version number behind a mutex. The UI copies the snapshot only when the version changed. Commands (next, previous, play/pause, new source) arrive over a channel. The snapshot stores the position together with the moment it was valid, from the session's last-updated time, and the UI moves it forward by the clock, so the bar runs smoothly between reads. After a track change the thumbnail is read again for 3 seconds, because players often hand over the previous cover first. Thumbnails are hashed so the same bytes are not decoded twice. After a WinRT error the manager is dropped and requested again on the next read.

**style layers.** Three TOML tables merged in order: the built-in `moss` theme, which has every key, then the chosen theme, then the user's style.toml. Before merging, every key of the theme and of the user file is checked against `moss`: an unknown key or a value of the wrong TOML type is an error with the file, the line and the key name. After merging, values are checked: enums, ranges, colors, one-column bar characters. The running UI polls the file's modification time every 400 ms, reloads on change, and keeps the last good style if the new one fails. `nowplay theme NAME` rewrites only the top-level `theme =` line.

**cover.** The image is cropped to a centered square and scaled down with a triangle filter. Each terminal cell is `▀` with the top pixel as foreground and the bottom pixel as background, so a cell holds two pixels stacked. Cells are rarely exactly twice as tall as wide, so the number of rows comes from the real cell shape: at start nowplay sends `CSI 16 t`, reads the cell size from the answer, and falls back to 1:2 when nothing comes back within 250 ms. The image is resampled to those rows, so the cover is square on screen. The cover width is always a whole multiple of the pixel count, so all blocks have the same width. When the pane is wider than `max_pixels`, each pixel becomes a block of several cells. Rendered cells are cached by cover, size and dim/gray state.

**ui.** In `auto` mode the layout picks vertical (cover above text) or horizontal (cover left of text), whichever gives the bigger cover. The cover is dropped below 6 columns. In horizontal mode the gap is doubled, because a cell is about twice as tall as it is wide. Text is cut to the display width with an ellipsis, so wide characters do not break the layout. The bottom line shows a style error in red, or a short message such as `theme: amber`.

## Decisions

### Rust and one exe, not Python

A Python script with WinRT bindings would do the same job. Shipping it is the problem: an interpreter, WinRT and imaging packages, or a PyInstaller bundle of tens of megabytes that starts slowly and gets flagged by antivirus. Rust with the `windows` crate calls WinRT directly. The release build (`opt-level = "s"`, LTO, strip) is about 1.3 MB, links only system DLLs, and starts at once. That matters when a keybinding opens nowplay in a new terminal window.

### Half blocks, not image protocols

On Windows every console program talks to the terminal through ConPTY, and ConPTY strips image protocol sequences in most setups. A cover that shows in one terminal and is blank in the next is worse than a lower-resolution cover that shows everywhere. Half blocks are plain text with 24-bit colors, so they pass through ConPTY untouched and work in every truecolor terminal. The cost is resolution: two pixels per cell. The pixel look suits a terminal tool, and `cover.max_pixels` makes it blockier on purpose.

### TOML with layered themes

The style file is the only interface for styling, and it has to work for a person in Notepad and for an agent with a text editing tool. The template lists every key, commented out with its default, so the file documents itself and every change is "uncomment one line and edit it". Layers keep the user's file small: it holds only differences, and those survive a theme switch. Themes use the same format, so a user theme is a few copied sections. Validation is strict. An unknown key or a wrong type is an error with a line number, never silently ignored, because a silently ignored setting makes people and agents believe a change worked. TOML over JSON for comments and less punctuation, over YAML for no indentation traps.

### `nowplay check` for agents

An agent cannot see a TUI. `nowplay check` prints the state as JSON: which style file, whether it loads and the exact error, which players Windows sees, which one nowplay picked, and what is playing. The exit code says pass or fail. It needs no terminal and changes nothing. It uses the same loader as the UI, so a passing check means the UI accepts the file. Each failure mode maps to one fix, listed in AGENTS.md.
