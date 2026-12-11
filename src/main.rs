//! nowplay: what is playing, drawn in your terminal.

mod cover;
mod media;
mod style;
mod term;
mod ui;

use std::io::{IsTerminal, Write, stdout};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use ratatui::crossterm::event::{
    self, DisableFocusChange, EnableFocusChange, Event, KeyCode, KeyEventKind, KeyModifiers,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::SetTitle;
use ratatui::style::Color;
use serde_json::json;

use media::Command;

const HELP: &str = "\
nowplay: what is playing, drawn in your terminal (Spotify and any Windows media player)

usage:
  nowplay                 show it in this terminal
  nowplay check           status as JSON, for scripts and AI agents (exit code 1 = problem)
  nowplay themes          list themes
  nowplay theme NAME      switch theme (writes style.toml)
  nowplay style           print the style file path
  nowplay style edit      open the style file in an editor
  nowplay style reset     put back the default style file (old one kept as style.toml.bak)

options:
  --style PATH            use another style file (one per pane, for example)
  -h, --help              this help
  -V, --version           version

keys: n or right / p or left next / previous, space play / pause, t next theme,
      e edit style, r reload style, ? or h help, q, esc or ctrl+c quit

style file: %APPDATA%\\nowplay\\style.toml (saved changes show up at once)
editor for `e` and `style edit`: NOWPLAY_EDITOR (e.g. code), otherwise notepad";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut style_path = style::default_path();
    if let Some(i) = args.iter().position(|a| a == "--style") {
        if i + 1 >= args.len() {
            eprintln!("--style needs a path");
            return ExitCode::from(2);
        }
        style_path = PathBuf::from(args.remove(i + 1));
        args.remove(i);
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] => run(style_path),
        ["-h" | "--help" | "help"] => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        ["-V" | "--version"] => {
            println!("nowplay {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["check"] => check(&style_path),
        ["themes"] => {
            let current = style::load(&style_path).map(|s| s.theme).unwrap_or_default();
            for n in style::theme_names(&style_path) {
                let mark = if n == current { "*" } else { " " };
                println!("{mark} {n}");
            }
            ExitCode::SUCCESS
        }
        ["theme", name] => match style::set_theme(&style_path, name) {
            Ok(()) => {
                println!("theme: {name}");
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        },
        ["style"] => {
            println!("{}", style_path.display());
            ExitCode::SUCCESS
        }
        ["style", "edit"] => {
            if let Err(e) = style::ensure_file(&style_path) {
                return fail(&format!("cannot create {}: {e}", style_path.display()));
            }
            match open_editor(&style_path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(&format!("cannot open editor: {e}")),
            }
        }
        ["style", "reset"] => reset_style(&style_path),
        _ => {
            eprintln!("unknown command: {}\n\n{HELP}", a.join(" "));
            ExitCode::from(2)
        }
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("nowplay: {msg}");
    ExitCode::FAILURE
}

fn reset_style(path: &Path) -> ExitCode {
    if path.exists() {
        let bak = path.with_extension("toml.bak");
        if let Err(e) = std::fs::copy(path, &bak) {
            return fail(&format!("cannot back up to {}: {e}", bak.display()));
        }
        println!("old style saved as {}", bak.display());
        let _ = std::fs::remove_file(path);
    }
    match style::ensure_file(path) {
        Ok(_) => {
            println!("default style written to {}", path.display());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&format!("cannot write {}: {e}", path.display())),
    }
}

/// Opens the style file without blocking: NOWPLAY_EDITOR, else notepad.
pub fn open_editor(path: &Path) -> std::io::Result<()> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let editor = std::env::var("NOWPLAY_EDITOR")
        .ok()
        .filter(|e| !e.trim().is_empty())
        .unwrap_or_else(|| "notepad".into());
    std::process::Command::new("cmd")
        .raw_arg(format!("/C start \"\" {editor} \"{}\"", path.display()))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
}

fn check(style_path: &Path) -> ExitCode {
    let exists = style_path.exists();
    let (style_ok, style_err, theme, source) = match style::load(style_path) {
        Ok(s) => (true, None, Some(s.theme), s.source),
        Err(e) => (false, Some(e), None, "auto".to_string()),
    };
    let p = media::probe(&source);
    let s = &p.snapshot;
    let terminal = if let Ok(t) = std::env::var("TERM_PROGRAM") {
        t
    } else if std::env::var_os("WT_SESSION").is_some() {
        "Windows Terminal".into()
    } else {
        "unknown".into()
    };
    let ok = style_ok && p.ok;
    let out = json!({
        "ok": ok,
        "version": env!("CARGO_PKG_VERSION"),
        "style": {
            "path": style_path.display().to_string(),
            "exists": exists,
            "ok": style_ok,
            "error": style_err,
            "theme": theme,
            "themes": style::theme_names(style_path),
        },
        "media": {
            "ok": p.ok,
            "error": p.error,
            "source": source,
            "sessions": p.sessions,
            "selected": p.selected,
            "title": s.session.then(|| s.track.title.clone()),
            "artist": s.session.then(|| s.track.artist.clone()),
            "playing": s.session.then_some(s.playing),
            "has_cover": s.cover.is_some(),
        },
        "terminal": terminal,
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn run(style_path: PathBuf) -> ExitCode {
    if !stdout().is_terminal() {
        return fail("needs a terminal; for a status report use `nowplay check`");
    }
    let mut app = ui::App::new(style_path);
    let mut terminal = ratatui::init();
    let _ = execute!(stdout(), EnableFocusChange, SetTitle("nowplay"));
    // raw mode is on and nothing reads input yet: ask how tall a cell is
    if let Some(r) = term::cell_ratio(Duration::from_millis(250)) {
        app.cell_ratio = r;
    }
    // the terminal's own background, set to the theme's while nowplay runs
    let mut term_bg = Color::Reset;
    let result = (|| -> std::io::Result<()> {
        loop {
            app.tick();
            if app.style.background != term_bg {
                term_bg = app.style.background;
                let mut out = stdout();
                out.write_all(term::background_osc(term_bg).as_bytes())?;
                out.flush()?;
            }
            terminal.draw(|f| ui::draw(f, &mut app))?;
            if !event::poll(Duration::from_millis(100))? {
                continue;
            }
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                    match k.code {
                        KeyCode::Char('c') if ctrl => return Ok(()),
                        KeyCode::Char('q') | KeyCode::Esc => {
                            if app.help {
                                app.help = false;
                            } else {
                                return Ok(());
                            }
                        }
                        KeyCode::Char('n') | KeyCode::Right => app.media.send(Command::Next),
                        KeyCode::Char('p') | KeyCode::Left => app.media.send(Command::Previous),
                        KeyCode::Char(' ') => app.media.send(Command::TogglePlay),
                        KeyCode::Char('t') => app.next_theme(),
                        KeyCode::Char('e') => app.edit_style(),
                        KeyCode::Char('r') => {
                            app.reload_style();
                            if app.style_error.is_none() {
                                app.say("style reloaded");
                            }
                        }
                        KeyCode::Char('?') | KeyCode::Char('h') => app.help = !app.help,
                        _ => {}
                    }
                }
                Event::FocusGained => app.focused = true,
                Event::FocusLost => app.focused = false,
                _ => {}
            }
        }
    })();
    if term_bg != Color::Reset {
        let _ = stdout().write_all(term::background_osc(Color::Reset).as_bytes());
    }
    let _ = execute!(stdout(), DisableFocusChange);
    ratatui::restore();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e.to_string()),
    }
}
