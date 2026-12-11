//! The terminal screen: layout, drawing and keys.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Style as TStyle};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::cover::{self, Cells};
use crate::media::{Command, Media, Snapshot};
use crate::style::{self, Mode, Style, TimeMode};

const ERROR: Color = Color::Rgb(0xe0, 0x6c, 0x75);
const TOAST_FOR: Duration = Duration::from_millis(2500);

pub struct App {
    pub style_path: PathBuf,
    pub style: Style,
    pub style_error: Option<String>,
    style_mtime: Option<SystemTime>,
    style_checked: Instant,
    pub media: Media,
    pub snap: Snapshot,
    version: u64,
    pub focused: bool,
    pub help: bool,
    /// Cell height / width, asked from the terminal at start.
    pub cell_ratio: f32,
    toast: Option<(String, Instant)>,
    cover_key: Option<(u64, u16, u16, u16, bool, bool)>,
    cover_cells: Option<Cells>,
}

impl App {
    pub fn new(style_path: PathBuf) -> App {
        let _ = style::ensure_file(&style_path);
        let (st, err) = match style::load(&style_path) {
            Ok(s) => (s, None),
            Err(e) => (style::from_text("", &style_path).expect("default style"), Some(e)),
        };
        let media = Media::start(st.source.clone());
        App {
            style_mtime: mtime(&style_path),
            style_path,
            style: st,
            style_error: err,
            style_checked: Instant::now(),
            media,
            snap: Snapshot::default(),
            version: u64::MAX,
            focused: true,
            help: false,
            cell_ratio: crate::term::DEFAULT_RATIO,
            toast: None,
            cover_key: None,
            cover_cells: None,
        }
    }

    /// Picks up new media state and style file changes.
    pub fn tick(&mut self) {
        let (v, s) = self.media.snapshot();
        if v != self.version {
            self.version = v;
            self.snap = s;
        }
        if self.style_checked.elapsed() >= Duration::from_millis(400) {
            self.style_checked = Instant::now();
            let m = mtime(&self.style_path);
            if m != self.style_mtime {
                self.style_mtime = m;
                self.reload_style();
            }
        }
        if self.toast.as_ref().is_some_and(|(_, t)| t.elapsed() > TOAST_FOR) {
            self.toast = None;
        }
    }

    pub fn reload_style(&mut self) {
        match style::load(&self.style_path) {
            Ok(s) => {
                if s.source != self.style.source {
                    self.media.send(Command::Source(s.source.clone()));
                }
                self.style = s;
                self.style_error = None;
                self.cover_key = None;
            }
            // keep the last good style, show what is wrong
            Err(e) => self.style_error = Some(e),
        }
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn next_theme(&mut self) {
        let names = style::theme_names(&self.style_path);
        let i = names.iter().position(|n| *n == self.style.theme).map_or(0, |i| (i + 1) % names.len());
        match style::set_theme(&self.style_path, &names[i]) {
            Ok(()) => {
                self.style_mtime = mtime(&self.style_path);
                self.reload_style();
                self.say(format!("theme: {}", names[i]));
            }
            Err(e) => self.say(e),
        }
    }

    pub fn edit_style(&mut self) {
        match crate::open_editor(&self.style_path) {
            Ok(()) => self.say("editing style.toml, save to apply"),
            Err(e) => self.say(format!("cannot open editor: {e}")),
        }
    }

    fn cover_cells(&mut self, size: u16, rows: u16, pixels: u16) -> Option<&Cells> {
        let img = self.snap.cover.clone()?;
        let dim = self.style.dim_paused && !self.snap.playing;
        let key = (self.snap.cover_id, size, rows, pixels, dim, self.style.grayscale);
        if self.cover_key != Some(key) {
            self.cover_cells = Some(cover::render(&img, size, rows, pixels, dim, self.style.grayscale));
            self.cover_key = Some(key);
        }
        self.cover_cells.as_ref()
    }
}

fn mtime(p: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Where everything goes inside the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub cover: Option<Rect>,
    pub pixels: u16,
    pub title: Rect,
    pub artist: Rect,
    pub bar: Rect,
    pub centered: bool,
}

const TEXT_ROWS: u16 = 3;
const MIN_TEXT_COLS: u16 = 14;
/// Under a narrow cover the bar is this wide (or the pane width), not as narrow as the cover.
const MIN_BAR: u16 = 20;

/// Rows a cover `size` cells wide needs to be square, with cells `ratio` times taller than wide.
pub fn cover_rows(size: u16, ratio: f32) -> u16 {
    ((size as f32 / ratio).round() as u16).max(1)
}

/// The widest cover whose `cover_rows` fit in `rows`.
fn width_for_rows(rows: u16, ratio: f32) -> u16 {
    if rows == 0 {
        return 0;
    }
    ((rows as f32 + 0.5) * ratio - 0.01).floor().max(0.0) as u16
}

/// `ratio` is cell height / width (2.0 when the terminal did not say).
pub fn geometry(inner: Rect, st: &Style, ratio: f32) -> Geometry {
    let gap = st.gap;
    let (w, h) = (inner.width, inner.height);
    let s_v = w.min(width_for_rows(h.saturating_sub(TEXT_ROWS + gap), ratio));
    let s_h = width_for_rows(h, ratio).min(w.saturating_sub(gap * 2 + MIN_TEXT_COLS));
    let horizontal = match st.mode {
        Mode::Vertical => false,
        Mode::Horizontal => true,
        Mode::Auto => s_h > s_v,
    };
    let (size, pixels) = if st.cover_show {
        cover::fit(if horizontal { s_h } else { s_v }, st.max_pixels)
    } else {
        (0, 0)
    };
    let has_cover = size >= 6;

    // rows past the bottom get height 0 and are not drawn
    let clip = |y: u16| if y < inner.bottom() { 1 } else { 0 };

    if has_cover && horizontal {
        let rows = cover_rows(size, ratio);
        let ty = inner.y + h.saturating_sub(TEXT_ROWS) / 2;
        // a cover shorter than the text sits level with the title, not half a row lower
        let cy = if rows < TEXT_ROWS { ty } else { inner.y + (h - rows) / 2 };
        let tx = inner.x + size + gap * 2;
        let tw = w.saturating_sub(size + gap * 2);
        return Geometry {
            cover: Some(Rect::new(inner.x, cy, size, rows)),
            pixels,
            title: Rect::new(tx, ty, tw, clip(ty)),
            artist: Rect::new(tx, ty + 1, tw, clip(ty + 1)),
            bar: Rect::new(tx, ty + 2, tw, clip(ty + 2)),
            centered: false,
        };
    }

    let cover_h = cover_rows(size, ratio);
    let rows = if has_cover { cover_h + gap } else { 0 };
    let block = (rows + TEXT_ROWS).min(h);
    let y0 = inner.y + (h - block) / 2;
    let ty = y0 + rows;
    // the bar lines up with the cover, unless the cover is too narrow for a bar and time
    let bar_w = if has_cover { size.max(w.min(MIN_BAR)) } else { w.min(48) };
    let bar_x = inner.x + (w - bar_w) / 2;
    Geometry {
        cover: has_cover.then(|| Rect::new(inner.x + (w - size) / 2, y0, size, cover_h)),
        pixels,
        title: Rect::new(inner.x, ty, w, clip(ty)),
        artist: Rect::new(inner.x, ty + 1, w, clip(ty + 1)),
        bar: Rect::new(bar_x, ty + 2, bar_w, clip(ty + 2)),
        centered: true,
    }
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Cuts text to `width` columns, ending with "…" when something was cut.
pub fn fit_text(text: &str, width: u16) -> String {
    let width = width as usize;
    if text.width() <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if probe.width() + 1 > width {
            break;
        }
        out = probe;
    }
    out.truncate(out.trim_end().len());
    out + "…"
}

/// Title line, artist line, and whether it is actively playing.
pub fn texts(snap: &Snapshot, st: &Style) -> (String, String, bool) {
    if !snap.session {
        let src = st.source.trim();
        let t = if src.is_empty() || src.eq_ignore_ascii_case("auto") {
            "nothing playing".to_string()
        } else {
            format!("{src} is not running")
        };
        return (t, String::new(), false);
    }
    if snap.track.title.is_empty() {
        return ("nothing playing".into(), String::new(), false);
    }
    let sym = if snap.playing { &st.playing } else { &st.paused };
    (format!("{sym}{}", snap.track.title), snap.track.artist.clone(), snap.playing)
}

/// The progress bar as spans for a line `width` cells wide.
pub fn bar_spans(snap: &Snapshot, st: &Style, width: u16) -> Vec<Span<'static>> {
    if !snap.session || snap.track.title.is_empty() || snap.duration <= 0.0 || width < 6 {
        return vec![];
    }
    let pos = snap.position_now();
    let dur = snap.duration;
    let (label, longest) = match st.time {
        TimeMode::Remaining => (format!("-{}", fmt_time(dur - pos)), format!("-{}", fmt_time(dur))),
        TimeMode::Elapsed => (fmt_time(pos), fmt_time(dur)),
        TimeMode::Both => (format!("{}/{}", fmt_time(pos), fmt_time(dur)), format!("{0}/{0}", fmt_time(dur))),
        TimeMode::None => (String::new(), String::new()),
    };
    // room for the longest label, so the bar does not grow when -10:00 turns into -9:59
    let longest_w = longest.width().max(label.width());
    let label = format!("{label:>longest_w$}");
    let mut label_w = if label.trim().is_empty() { 0 } else { longest_w as u16 + 1 };
    // too narrow for the time and a usable bar: drop the time instead of running over
    let label = if width < label_w + 4 {
        label_w = 0;
        String::new()
    } else {
        label
    };
    let cells = width.saturating_sub(label_w) as usize;
    let done = ((cells as f64) * (pos / dur)).floor().clamp(0.0, cells as f64) as usize;
    let playing = snap.playing;
    let on = if playing { st.bar_done } else { st.dim };
    let text = if playing { st.artist } else { st.dim };
    let mut spans = vec![
        Span::styled(st.bar_done_char.repeat(done), TStyle::new().fg(on)),
        Span::styled(st.bar_left_char.repeat(cells - done), TStyle::new().fg(st.bar_left)),
    ];
    if label_w > 0 {
        spans.push(Span::styled(format!(" {label}"), TStyle::new().fg(text)));
    }
    spans
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let st = app.style.clone();
    if st.background != Color::Reset {
        f.render_widget(Block::new().style(TStyle::new().bg(st.background)), area);
    }
    let mut inner = area;
    if let Some(bt) = st.border_type {
        let color = if app.focused { st.border_focused } else { st.border };
        let b = Block::bordered().border_type(bt).border_style(TStyle::new().fg(color));
        inner = b.inner(area);
        f.render_widget(b, area);
    }
    let [top, right, bottom, left] = st.padding;
    inner = Rect::new(
        inner.x + left.min(inner.width),
        inner.y + top.min(inner.height),
        inner.width.saturating_sub(left + right),
        inner.height.saturating_sub(top + bottom),
    );
    if inner.width < 4 || inner.height < 1 {
        return;
    }

    if app.help {
        draw_help(f, inner, &st);
        return;
    }

    let g = geometry(inner, &st, app.cell_ratio);
    if let Some(r) = g.cover {
        match app.cover_cells(r.width, r.height, g.pixels).cloned() {
            Some(cells) => cover::draw(f.buffer_mut(), r, &cells),
            None => cover::draw_empty(f.buffer_mut(), r, st.cover_empty),
        }
    }

    let (title, artist, active) = texts(&app.snap, &st);
    let align = if g.centered { Alignment::Center } else { Alignment::Left };
    let tcol = if active { st.title } else { st.dim };
    let acol = if active { st.artist } else { st.dim };
    if g.title.height > 0 {
        // centered: pad the end as wide as the play symbol, so the title itself lines up with the artist
        let sym = if app.snap.playing { &st.playing } else { &st.paused };
        let has_sym = app.snap.session && !app.snap.track.title.is_empty();
        let pad = if g.centered && has_sym { (sym.width() as u16).min(g.title.width / 4) } else { 0 };
        let shown = fit_text(&title, g.title.width - pad) + &" ".repeat(pad as usize);
        f.render_widget(Paragraph::new(shown).style(TStyle::new().fg(tcol)).alignment(align), g.title);
    }
    if g.artist.height > 0 {
        f.render_widget(
            Paragraph::new(fit_text(&artist, g.artist.width)).style(TStyle::new().fg(acol)).alignment(align),
            g.artist,
        );
    }
    if g.bar.height > 0 {
        f.render_widget(Paragraph::new(Line::from(bar_spans(&app.snap, &st, g.bar.width))), g.bar);
    }

    // one status line at the bottom: style error first, then short messages
    let status = app
        .style_error
        .as_ref()
        .map(|e| (format!("! {}", short_error(e, &app.style_path)), ERROR))
        .or_else(|| app.toast.as_ref().map(|(m, _)| (m.clone(), st.dim)));
    if let Some((msg, color)) = status {
        // errors may take two rows so the setting name stays readable
        let msg = msg.lines().next().unwrap_or("").to_string();
        let rows = if color == ERROR && msg.width() as u16 > inner.width && inner.height >= 8 { 2 } else { 1 };
        let r = Rect::new(inner.x, inner.bottom() - rows, inner.width, rows);
        f.render_widget(Clear, r);
        let text = if rows == 1 { fit_text(&msg, r.width) } else { msg };
        let mut p = Paragraph::new(text).wrap(Wrap { trim: true }).style(TStyle::new().fg(color));
        if st.background != Color::Reset {
            p = p.style(TStyle::new().fg(color).bg(st.background));
        }
        f.render_widget(p, r);
    }
}

/// "style.toml line 3: ..." -> "line 3: ..." (the file is known, the setting name matters more).
fn short_error(e: &str, style_path: &std::path::Path) -> String {
    let file = style_path.file_name().and_then(|n| n.to_str()).unwrap_or("style.toml");
    e.strip_prefix(file).map(|r| r.trim_start_matches(':').trim_start().to_string()).unwrap_or_else(|| e.to_string())
}

fn draw_help(f: &mut Frame, inner: Rect, st: &Style) {
    let rows = [
        ("n / \u{2192}", "next"),
        ("p / \u{2190}", "previous"),
        ("space", "play / pause"),
        ("t", "next theme"),
        ("e", "edit style"),
        ("r", "reload style"),
        ("? / h", "help"),
        ("q / esc", "quit"),
    ];
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, v)| {
            Line::from(vec![
                Span::styled(format!("{k:>7}  "), TStyle::new().fg(st.title)),
                Span::styled(*v, TStyle::new().fg(st.artist)),
            ])
        })
        .collect();
    // center the block, not each line, so the keys stay in one column
    let w = (lines.iter().map(Line::width).max().unwrap_or(0) as u16).min(inner.width);
    let h = (lines.len() as u16).min(inner.height);
    let r = Rect::new(inner.x + (inner.width - w) / 2, inner.y + (inner.height - h) / 2, w, h);
    f.render_widget(Paragraph::new(lines), r);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Track;
    use std::path::Path;

    fn moss() -> Style {
        style::from_text("", Path::new("Z:/x/style.toml")).unwrap()
    }

    #[test]
    fn times() {
        assert_eq!(fmt_time(0.0), "0:00");
        assert_eq!(fmt_time(61.4), "1:01");
        assert_eq!(fmt_time(3725.0), "1:02:05");
    }

    #[test]
    fn cuts_text_with_ellipsis() {
        assert_eq!(fit_text("hello", 10), "hello");
        assert_eq!(fit_text("hello world", 8), "hello w…");
        assert_eq!(fit_text("hello world", 7), "hello…");
        assert!(fit_text("日本語のタイトル", 7).width() <= 7);
    }

    #[test]
    fn tall_pane_is_vertical_and_centered() {
        let g = geometry(Rect::new(0, 0, 30, 24), &moss(), 2.0);
        let c = g.cover.unwrap();
        assert_eq!(c.width, 30);
        assert_eq!(c.height, 15);
        assert!(g.centered);
        assert_eq!(g.title.y, c.bottom() + 1);
        assert_eq!(g.bar.y, g.title.y + 2);
        assert!(g.bar.bottom() <= 24);
    }

    #[test]
    fn wide_short_pane_is_horizontal() {
        let g = geometry(Rect::new(0, 0, 80, 8), &moss(), 2.0);
        let c = g.cover.unwrap();
        assert!(!g.centered);
        assert_eq!(c.height, 8);
        assert_eq!(c.width, 16);
        assert!(g.title.x >= c.right());
    }

    #[test]
    fn tiny_pane_has_no_cover() {
        let g = geometry(Rect::new(0, 0, 20, 3), &moss(), 2.0);
        assert!(g.cover.is_none());
        assert_eq!(g.title.y, 0);
        assert_eq!(g.bar.y, 2);
    }

    #[test]
    fn cover_is_square_with_tall_cells() {
        // 9x22 px cells, as in WezTerm with JetBrains Mono and line_height 1.05
        let ratio = 22.0 / 9.0;
        for (w, h) in [(33, 19), (76, 7), (23, 4), (60, 40), (33, 60)] {
            let g = geometry(Rect::new(0, 0, w, h), &moss(), ratio);
            let Some(c) = g.cover else { continue };
            let (px_w, px_h) = (c.width as f32 * 9.0, c.height as f32 * 22.0);
            assert!((px_w - px_h).abs() <= 11.0, "{w}x{h}: cover {}x{} cells = {px_w}x{px_h} px", c.width, c.height);
            assert!(c.bottom() <= h && c.right() <= w);
            assert!(g.bar.bottom() <= h);
        }
        // the tall pane from the screenshots: 32 cells wide, 13 rows, text right under it
        let g = geometry(Rect::new(0, 0, 33, 19), &moss(), ratio);
        let c = g.cover.unwrap();
        assert_eq!(c.height, cover_rows(c.width, ratio));
        assert_eq!(g.title.y, c.bottom() + 1);
    }

    #[test]
    fn short_cover_is_level_with_title_and_text_stays_inside() {
        let ratio = 22.0 / 9.0;
        // tiny pane: a 2-row cover next to 3 text rows starts on the title row
        let g = geometry(Rect::new(0, 0, 23, 4), &moss(), ratio);
        let c = g.cover.unwrap();
        assert_eq!(c.height, 2);
        assert_eq!(c.y, g.title.y);
        // 2 rows tall: there is a cover, and the bar row past the bottom is not drawn
        let g = geometry(Rect::new(0, 0, 40, 2), &moss(), ratio);
        assert!(g.cover.is_some());
        for r in [g.title, g.artist, g.bar] {
            assert!(r.height == 0 || r.bottom() <= 2, "{r:?}");
        }
        assert_eq!(g.bar.height, 0);
    }

    #[test]
    fn narrow_cover_gets_a_wider_bar() {
        // forced vertical in a wide short pane: the cover is tiny, the bar is not
        let mut st = moss();
        st.mode = Mode::Vertical;
        let g = geometry(Rect::new(0, 0, 76, 7), &st, 2.0);
        let c = g.cover.unwrap();
        assert!(c.width < MIN_BAR);
        assert_eq!(g.bar.width, MIN_BAR);
        assert_eq!(g.bar.x + g.bar.width / 2, c.x + c.width / 2);
    }

    #[test]
    fn narrow_bar_drops_time_instead_of_overflowing() {
        let st = moss();
        let snap = Snapshot {
            session: true,
            track: Track { title: "Song".into(), ..Default::default() },
            position: 30.0,
            at: Some(Instant::now()),
            duration: 120.0,
            ..Default::default()
        };
        for width in 6..12 {
            let w: usize = bar_spans(&snap, &st, width).iter().map(|s| s.content.width()).sum();
            assert_eq!(w, width as usize, "width {width}");
        }
        assert!(bar_spans(&snap, &st, 10).last().unwrap().content.contains("-1:30"));
        assert!(!bar_spans(&snap, &st, 9).iter().any(|s| s.content.contains(':')));
    }

    #[test]
    fn bar_fills_width() {
        let st = moss();
        let snap = Snapshot {
            session: true,
            track: Track { title: "Song".into(), ..Default::default() },
            playing: false,
            position: 30.0,
            at: Some(Instant::now()),
            duration: 120.0,
            ..Default::default()
        };
        let spans = bar_spans(&snap, &st, 30);
        let w: usize = spans.iter().map(|s| s.content.width()).sum();
        assert_eq!(w, 30);
        assert!(spans.last().unwrap().content.contains("-1:30"));
    }

    #[test]
    fn help_keys_line_up() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut t = Terminal::new(TestBackend::new(40, 12)).unwrap();
        t.draw(|f| draw_help(f, f.area(), &moss())).unwrap();
        let buf = t.backend().buffer();
        let mut starts = vec![];
        for y in 0..12 {
            let row: Vec<String> = (0..40).map(|x| buf[(x, y)].symbol().to_string()).collect();
            let Some(first) = row.iter().position(|c| c != " ") else { continue };
            // the description starts after the two spaces that follow the key
            let sep = (first..39).find(|&i| row[i] == " " && row[i + 1] == " ").unwrap();
            starts.push(sep + 2);
        }
        assert_eq!(starts.len(), 8);
        assert!(starts.iter().all(|&s| s == starts[0]), "{starts:?}");
    }

    #[test]
    fn bar_keeps_its_length_when_the_time_gets_shorter() {
        let st = moss();
        let mk = |pos: f64| Snapshot {
            session: true,
            track: Track { title: "Song".into(), ..Default::default() },
            playing: false,
            position: pos,
            at: Some(Instant::now()),
            duration: 700.0,
            ..Default::default()
        };
        let bar_len = |s: &Snapshot| bar_spans(s, &st, 30)[..2].iter().map(|x| x.content.width()).sum::<usize>();
        assert_eq!(bar_len(&mk(100.0)), bar_len(&mk(200.0))); // -10:00 vs -8:20
        let total: usize = bar_spans(&mk(200.0), &st, 30).iter().map(|x| x.content.width()).sum();
        assert_eq!(total, 30);
    }

    #[test]
    fn error_drops_file_name() {
        let p = Path::new("C:/x/style.toml");
        assert_eq!(short_error("style.toml line 3: colors.titel is bad", p), "line 3: colors.titel is bad");
        assert_eq!(short_error("theme \"x\" does not exist", p), "theme \"x\" does not exist");
    }

    #[test]
    fn idle_texts() {
        let st = moss();
        assert_eq!(texts(&Snapshot::default(), &st).0, "nothing playing");
        let mut sp = st.clone();
        sp.source = "spotify".into();
        assert_eq!(texts(&Snapshot::default(), &sp).0, "spotify is not running");
    }
}
