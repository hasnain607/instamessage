const BADGE_RED: [u8; 4] = [220, 38, 38, 255];
const BADGE_WHITE: [u8; 4] = [255, 255, 255, 255];

pub fn badge_label(count: u32) -> Option<String> {
    match count {
        0 => None,
        1..=99 => Some(count.to_string()),
        _ => Some("99+".to_string()),
    }
}

pub fn tooltip_text(count: u32) -> String {
    match count {
        0 => String::new(),
        1 => "1 unread conversation".to_string(),
        n if n <= 99 => format!("{n} unread conversations"),
        _ => "99+ unread conversations".to_string(),
    }
}

fn glyph(c: char) -> [&'static str; 5] {
    match c {
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => [".#.", "##.", ".#.", ".#.", "###"],
        '2' => ["###", "..#", "###", "#..", "###"],
        '3' => ["###", "..#", "###", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "###", "..#", "###"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", "..#", "..#", "..#"],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        '+' => ["...", ".#.", "###", ".#.", "..."],
        _ => ["...", "...", "...", "...", "..."],
    }
}

fn blend_pixel(dst: &mut [u8], src: [u8; 4], coverage: f32) {
    let a = coverage.clamp(0.0, 1.0) * (src[3] as f32 / 255.0);
    if a <= 0.0 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = a + da * (1.0 - a);
    if out_a <= 0.0 {
        return;
    }
    for c in 0..3 {
        let sc = src[c] as f32;
        let dc = dst[c] as f32;
        let out = (sc * a + dc * da * (1.0 - a)) / out_a;
        dst[c] = out.round().clamp(0.0, 255.0) as u8;
    }
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn rounded_rect_coverage(px: f64, py: f64, left: f64, top: f64, right: f64, bottom: f64) -> f32 {
    let r = ((bottom - top) / 2.0).min((right - left) / 2.0);
    let cx = (left + right) / 2.0;
    let cy = (top + bottom) / 2.0;
    let hx = (right - left) / 2.0 - r;
    let hy = (bottom - top) / 2.0 - r;
    let qx = (px - cx).abs() - hx;
    let qy = (py - cy).abs() - hy;
    let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
    (0.5 - dist).clamp(0.0, 1.0) as f32
}

pub fn draw_badge(base_rgba: &[u8], width: u32, height: u32, count: u32) -> Vec<u8> {
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if count == 0 || width == 0 || height == 0 || base_rgba.len() != expected {
        return base_rgba.to_vec();
    }
    let Some(label) = badge_label(count) else {
        return base_rgba.to_vec();
    };
    let chars: Vec<char> = label.chars().collect();
    let min_dim = width.min(height);
    let margin = if min_dim >= 12 { 1 } else { 0 };
    let max_w = width.saturating_sub(margin * 2).max(1);
    let badge_h = ((min_dim * 9) / 16)
        .max(10)
        .min(height.saturating_sub(margin * 2).max(1));
    let mut scale = (badge_h / 9).max(1);
    let glyph_cells = (chars.len() as u32 * 4).saturating_sub(1);
    let pill_width_for = |scale: u32| {
        let pad = scale.max(2);
        badge_h.max(glyph_cells.saturating_mul(scale) + pad * 2)
    };
    while scale > 1 && pill_width_for(scale) > max_w {
        scale -= 1;
    }
    let pill_w = pill_width_for(scale).min(max_w);
    let text_w = glyph_cells.saturating_mul(scale);
    let text_h = 5 * scale;

    let top = margin;
    let bottom = top + badge_h;
    let right = width - margin;
    let left = right.saturating_sub(pill_w);

    let mut out = base_rgba.to_vec();
    for y in top..bottom {
        for x in left..right {
            let coverage = rounded_rect_coverage(
                x as f64 + 0.5,
                y as f64 + 0.5,
                left as f64,
                top as f64,
                right as f64,
                bottom as f64,
            );
            if coverage > 0.0 {
                let idx = ((y * width + x) * 4) as usize;
                blend_pixel(&mut out[idx..idx + 4], BADGE_RED, coverage);
            }
        }
    }

    let text_x = left + pill_w.saturating_sub(text_w) / 2;
    let text_y = top + badge_h.saturating_sub(text_h) / 2;
    for (i, ch) in chars.iter().enumerate() {
        let rows = glyph(*ch);
        let char_x = text_x + (i as u32 * 4 * scale);
        for (row, cells) in rows.iter().enumerate() {
            for (col, cell) in cells.chars().enumerate() {
                if cell != '#' {
                    continue;
                }
                let bx = char_x + col as u32 * scale;
                let by = text_y + row as u32 * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = bx + dx;
                        let y = by + dy;
                        if x >= width || y >= height {
                            continue;
                        }
                        let idx = ((y * width + x) * 4) as usize;
                        blend_pixel(&mut out[idx..idx + 4], BADGE_WHITE, 1.0);
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray_icon(width: u32, height: u32) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            rgba.extend_from_slice(&[80, 80, 80, 255]);
        }
        rgba
    }

    #[test]
    fn labels_and_tooltips() {
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(1).as_deref(), Some("1"));
        assert_eq!(badge_label(99).as_deref(), Some("99"));
        assert_eq!(badge_label(100).as_deref(), Some("99+"));
        assert_eq!(tooltip_text(0), "");
        assert_eq!(tooltip_text(1), "1 unread conversation");
        assert_eq!(tooltip_text(2), "2 unread conversations");
        assert_eq!(tooltip_text(150), "99+ unread conversations");
    }

    #[test]
    fn zero_count_leaves_icon_unchanged() {
        let base = gray_icon(32, 32);
        assert_eq!(draw_badge(&base, 32, 32, 0), base);
    }

    #[test]
    fn mismatched_or_empty_input_is_returned_unchanged() {
        let short = vec![1, 2, 3, 4];
        assert_eq!(draw_badge(&short, 32, 32, 3), short);
        assert_eq!(draw_badge(&[], 0, 0, 3), Vec::<u8>::new());
    }

    #[test]
    fn badge_draws_red_pill_and_white_digits_in_corner() {
        let width = 32;
        let height = 32;
        let base = gray_icon(width, height);
        let out = draw_badge(&base, width, height, 1);
        assert_eq!(out.len(), base.len());
        assert_eq!(&out[0..4], &base[0..4]);
        let mut red = 0;
        let mut white = 0;
        for y in 0..height {
            for x in 0..width {
                let idx = ((y * width + x) * 4) as usize;
                let pixel = &out[idx..idx + 4];
                if pixel[0] > 150 && pixel[1] < 100 && pixel[2] < 100 {
                    red += 1;
                }
                if pixel[0] > 200 && pixel[1] > 200 && pixel[2] > 200 {
                    white += 1;
                }
            }
        }
        assert!(red > 0, "expected red badge pixels");
        assert!(white > 0, "expected white digit pixels");
    }

    #[test]
    fn multi_digit_and_capped_labels_fit_inside_icon() {
        for (count, width, height) in [(12, 32, 32), (100, 32, 32), (100, 128, 128)] {
            let base = gray_icon(width, height);
            let out = draw_badge(&base, width, height, count);
            assert_eq!(out.len(), base.len());
            let mut white = 0;
            for chunk in out.chunks_exact(4) {
                if chunk[0] > 200 && chunk[1] > 200 && chunk[2] > 200 {
                    white += 1;
                }
            }
            assert!(white > 0, "expected digits for count {count}");
        }
    }
}
