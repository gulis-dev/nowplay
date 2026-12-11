//! Album cover drawn with half blocks: each terminal cell is "▀" with the top
//! pixel as text color and the bottom pixel as background, so one cell holds two
//! pixels. Works in every truecolor terminal, no image protocol needed.
//! Cells are rarely exactly twice as tall as wide, so the number of rows comes
//! from the real cell shape (see `ui::cover_rows`) and the picture is resampled to it.

use image::imageops::{self, FilterType};
use image::RgbImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

/// Fits a cover into `avail` cells of width.
/// Returns (size, pixels): the cover is `size` cells wide, made of `pixels`
/// columns of blocks, each block `size / pixels` cells wide.
/// `size` is always even and a multiple of the block, so blocks are equal.
pub fn fit(avail: u16, max_pixels: u16) -> (u16, u16) {
    let avail = avail & !1;
    if avail < 2 {
        return (0, 0);
    }
    let max_pixels = max_pixels.max(2);
    let block = avail.div_ceil(max_pixels).max(1);
    let mut pixels = avail / block;
    if (pixels * block) % 2 == 1 {
        pixels -= 1;
    }
    (pixels * block, pixels)
}

/// Rendered cells, row-major: size columns x rows of (top, bottom).
#[derive(Debug, Clone, PartialEq)]
pub struct Cells {
    pub size: u16,
    pub rows: u16,
    pub cells: Vec<(Color, Color)>,
}

/// A cover `size` cells wide and `rows` rows tall, `pixels` blocks across.
/// Rows of blocks get the whole number of half cells that keeps them closest to
/// square on screen (with 1:2 cells that is exactly `pixels` rows of blocks).
pub fn render(img: &RgbImage, size: u16, rows: u16, pixels: u16, dim: bool, gray: bool) -> Cells {
    if size == 0 || rows == 0 || pixels == 0 {
        return Cells { size: 0, rows: 0, cells: vec![] };
    }
    let square = center_square(img);
    let block = (size / pixels).max(1) as u32;
    let halves = rows as u32 * 2;
    // the cover is square on screen, so `halves` half cells are as tall as `size` cells
    // are wide, and a block `block` cells wide is as tall as block * halves / size of them
    let block_v = ((block * halves) as f32 / size as f32).round().max(1.0) as u32;
    let tall = halves.div_ceil(block_v);
    let small = imageops::resize(&square, pixels as u32, tall, FilterType::Triangle);
    let px = |x: u32, y: u32| -> Color {
        let p = small.get_pixel((x / block).min(pixels as u32 - 1), (y / block_v).min(tall - 1));
        let [r, g, b] = adjust(p.0, dim, gray);
        Color::Rgb(r, g, b)
    };
    let mut cells = Vec::with_capacity(size as usize * rows as usize);
    for row in 0..rows as u32 {
        for x in 0..size as u32 {
            cells.push((px(x, row * 2), px(x, row * 2 + 1)));
        }
    }
    Cells { size, rows, cells }
}

/// Paused covers are greyed out: half the color, a bit under half the light.
fn adjust([r, g, b]: [u8; 3], dim: bool, gray: bool) -> [u8; 3] {
    let l = (299 * r as u32 + 587 * g as u32 + 114 * b as u32) as f32 / 1000.0;
    let mut c = [r as f32, g as f32, b as f32];
    if gray {
        c = [l, l, l];
    }
    if dim {
        for v in &mut c {
            *v = (l + (*v - l) * 0.5) * 0.45;
        }
    }
    c.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

fn center_square(img: &RgbImage) -> RgbImage {
    let (w, h) = img.dimensions();
    if w == h {
        return img.clone();
    }
    let s = w.min(h);
    imageops::crop_imm(img, (w - s) / 2, (h - s) / 2, s, s).to_image()
}

pub fn draw(buf: &mut Buffer, area: Rect, cells: &Cells) {
    for row in 0..cells.rows.min(area.height) {
        for x in 0..cells.size.min(area.width) {
            let (top, bottom) = cells.cells[(row * cells.size + x) as usize];
            if let Some(c) = buf.cell_mut((area.x + x, area.y + row)) {
                c.set_symbol("▀").set_fg(top).set_bg(bottom);
            }
        }
    }
}

pub fn draw_empty(buf: &mut Buffer, area: Rect, color: Color) {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_symbol(" ").set_bg(color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn fit_keeps_equal_blocks() {
        assert_eq!(fit(40, 64), (40, 40));
        assert_eq!(fit(41, 64), (40, 40));
        assert_eq!(fit(100, 64), (100, 50)); // 2-cell blocks
        assert_eq!(fit(30, 8), (28, 7)); // 4-cell blocks
        assert_eq!(fit(1, 64), (0, 0));
        for avail in 2..300 {
            for max in [4, 8, 16, 40, 64, 128] {
                let (s, p) = fit(avail, max);
                assert!(s <= avail && s % 2 == 0 && p <= max.max(2), "{avail} {max} -> {s} {p}");
                assert_eq!(s % p, 0, "{avail} {max}");
            }
        }
    }

    #[test]
    fn half_blocks_take_top_and_bottom_pixel() {
        // left half red, right half blue; top half bright, bottom half dark
        let img = RgbImage::from_fn(4, 4, |x, y| match (x < 2, y < 2) {
            (true, true) => Rgb([255, 0, 0]),
            (true, false) => Rgb([100, 0, 0]),
            (false, true) => Rgb([0, 0, 255]),
            (false, false) => Rgb([0, 0, 100]),
        });
        let c = render(&img, 4, 2, 4, false, false);
        assert_eq!(c.cells.len(), 4 * 2);
        // first row, first cell: top pixel y=0, bottom y=1, both bright red
        assert_eq!(c.cells[0], (Color::Rgb(255, 0, 0), Color::Rgb(255, 0, 0)));
        // second row, last cell: dark blue
        assert_eq!(c.cells[7], (Color::Rgb(0, 0, 100), Color::Rgb(0, 0, 100)));
    }

    #[test]
    fn dim_and_gray() {
        assert_eq!(adjust([200, 200, 200], false, false), [200, 200, 200]);
        let [r, g, b] = adjust([255, 0, 0], false, true);
        assert!(r == g && g == b);
        let [r, ..] = adjust([255, 255, 255], true, false);
        assert_eq!(r, 115);
    }

    #[test]
    fn wide_image_is_cropped_to_square() {
        let img = RgbImage::from_fn(30, 10, |x, _| if (10..20).contains(&x) { Rgb([0, 255, 0]) } else { Rgb([0, 0, 0]) });
        let c = render(&img, 2, 1, 2, false, false);
        assert!(c.cells.iter().all(|&(t, b)| t == Color::Rgb(0, 255, 0) && b == t));
    }

    #[test]
    fn tall_cells_get_fewer_rows_and_keep_the_picture() {
        // 9x22 px cells: a 30-cell cover is 12 rows, 24 half cells for 30 image rows
        let img = RgbImage::from_fn(30, 30, |_, y| if y < 15 { Rgb([255, 0, 0]) } else { Rgb([0, 0, 255]) });
        let c = render(&img, 30, 12, 30, false, false);
        assert_eq!((c.size, c.rows, c.cells.len()), (30, 12, 30 * 12));
        // top half of the rows red, bottom half blue: the picture is squeezed, not cut
        assert_eq!(c.cells[0].0, Color::Rgb(255, 0, 0));
        assert_eq!(c.cells[4 * 30].1, Color::Rgb(255, 0, 0));
        assert_eq!(c.cells[7 * 30].0, Color::Rgb(0, 0, 255));
        assert_eq!(c.cells[11 * 30].1, Color::Rgb(0, 0, 255));
    }

    #[test]
    fn blocky_cover_keeps_even_block_rows() {
        // 2-cell blocks with tall cells: every block row is 2 half cells, none 1 or 3
        let img = RgbImage::from_fn(40, 40, |x, y| Rgb([(x * 6) as u8, (y * 6) as u8, 0]));
        let c = render(&img, 80, 33, 40, false, false);
        for row in 0..33usize {
            let (t, b) = c.cells[row * 80];
            assert_eq!(t, b, "row {row}");
        }
    }
}
