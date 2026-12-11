//! Two small terminal exchanges crossterm does not do on Windows: asking for the
//! cell size in pixels, and setting the terminal's own background color.

use std::io::Write;
use std::time::{Duration, Instant};

use ratatui::style::Color;
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Console::{
    CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_INPUT, GetConsoleMode, GetStdHandle, INPUT_RECORD, KEY_EVENT,
    ReadConsoleInputW, STD_INPUT_HANDLE, SetConsoleMode,
};
use windows::Win32::System::Threading::WaitForSingleObject;

/// Cell height / width used when the terminal does not say. Most fonts are near it.
pub const DEFAULT_RATIO: f32 = 2.0;

/// Asks the terminal for its cell size (`CSI 16 t`) and returns height / width.
/// Call it in raw mode, before anything reads input. None when there is no answer in time.
pub fn cell_ratio(timeout: Duration) -> Option<f32> {
    // SAFETY: plain console calls on this process's own stdin handle.
    unsafe {
        let input = GetStdHandle(STD_INPUT_HANDLE).ok()?;
        let mut mode = CONSOLE_MODE::default();
        GetConsoleMode(input, &mut mode).ok()?;
        // the answer arrives as input; with VT input on, ConPTY passes it through
        SetConsoleMode(input, mode | ENABLE_VIRTUAL_TERMINAL_INPUT).ok()?;
        let mut answer = String::new();
        let mut out = std::io::stdout();
        if out.write_all(b"\x1b[16t").and_then(|_| out.flush()).is_ok() {
            let end = Instant::now() + timeout;
            let mut records = [INPUT_RECORD::default(); 32];
            while parse_cell_size(&answer).is_none() {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() || WaitForSingleObject(input, left.as_millis() as u32) != WAIT_OBJECT_0 {
                    break;
                }
                let mut n = 0u32;
                if ReadConsoleInputW(input, &mut records, &mut n).is_err() {
                    break;
                }
                for r in &records[..n as usize] {
                    if r.EventType == KEY_EVENT as u16 && r.Event.KeyEvent.bKeyDown.as_bool() {
                        answer.extend(char::from_u32(r.Event.KeyEvent.uChar.UnicodeChar as u32));
                    }
                }
            }
        }
        let _ = SetConsoleMode(input, mode);
        let (h, w) = parse_cell_size(&answer)?;
        Some((h as f32 / w as f32).clamp(1.0, 4.0))
    }
}

/// (height, width) in pixels from an answer like "\x1b[6;22;9t".
pub fn parse_cell_size(s: &str) -> Option<(u16, u16)> {
    let rest = &s[s.find("\x1b[6;")? + 4..];
    let body = &rest[..rest.find('t')?];
    let (h, w) = body.split_once(';')?;
    let (h, w) = (h.parse::<u16>().ok()?, w.parse::<u16>().ok()?);
    (h > 0 && w > 0).then_some((h, w))
}

/// OSC 11 sets the terminal's own background, so the strip the terminal leaves past
/// the last full cell has the theme color too. Any other color resets it (OSC 111).
pub fn background_osc(c: Color) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("\x1b]11;#{r:02x}{g:02x}{b:02x}\x1b\\"),
        _ => "\x1b]111\x1b\\".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cell_size_answer() {
        assert_eq!(parse_cell_size("\x1b[6;22;9t"), Some((22, 9)));
        // other input around it, e.g. a focus event
        assert_eq!(parse_cell_size("\x1b[I\x1b[6;16;8t"), Some((16, 8)));
        assert_eq!(parse_cell_size("\x1b[6;22;9"), None);
        assert_eq!(parse_cell_size("\x1b[6;0;9t"), None);
        assert_eq!(parse_cell_size(""), None);
    }

    #[test]
    fn background_sequences() {
        assert_eq!(background_osc(Color::Rgb(0x17, 0x18, 0x1b)), "\x1b]11;#17181b\x1b\\");
        assert_eq!(background_osc(Color::Reset), "\x1b]111\x1b\\");
    }
}
