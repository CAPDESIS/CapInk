use crate::filter::pressure_radius_dip;
use crate::model::{
    BoardDocument, BoardMode, ColorRgba, FontGenericCategory, GridStyle, MarkdownLine, ShapeItem,
    ShapeKind, StrokeStyleKind, ToolKind, classify_font_family, contrast_text_color,
    is_bright_color, parse_markdown_lines,
};
use crate::redact::{PaintLayer, censor, paint_layers};

#[inline]
fn pdf_font_key(category: FontGenericCategory, bold: bool, italic: bool) -> &'static str {
    match (category, bold, italic) {
        (FontGenericCategory::Monospace, false, false) => "/F2",
        (FontGenericCategory::Monospace, true, false) => "/F2B",
        (FontGenericCategory::Monospace, false, true) => "/F2I",
        (FontGenericCategory::Monospace, true, true) => "/F2BI",
        (FontGenericCategory::Serif, false, false) => "/F3",
        (FontGenericCategory::Serif, true, false) => "/F3B",
        (FontGenericCategory::Serif, false, true) => "/F3I",
        (FontGenericCategory::Serif, true, true) => "/F3BI",
        (FontGenericCategory::Sans | FontGenericCategory::Handwritten, false, false) => "/F1",
        (FontGenericCategory::Sans | FontGenericCategory::Handwritten, true, false) => "/F1B",
        (FontGenericCategory::Sans | FontGenericCategory::Handwritten, false, true) => "/F1I",
        (FontGenericCategory::Sans | FontGenericCategory::Handwritten, true, true) => "/F1BI",
    }
}
use std::fmt::Write as _;

/// Formats a deterministic UTC filename `capink-YYYYMMDD-HHMMSS.pdf` from Unix epoch seconds.
pub fn format_export_pdf_filename(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil-from-days algorithm (UTC calendar date)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("capink-{year:04}{month:02}{day:02}-{hour:02}{min:02}{sec:02}.pdf")
}

fn unicode_to_winansi(ch: char) -> Option<u8> {
    let cp = ch as u32;
    if (0x20..=0x7E).contains(&cp) {
        return Some(cp as u8);
    }
    if (0xA0..=0xFF).contains(&cp) {
        return Some(cp as u8);
    }
    match ch {
        '\u{20AC}' => Some(0x80), // €
        '\u{201A}' => Some(0x82), // ‚
        '\u{0192}' => Some(0x83), // ƒ
        '\u{201E}' => Some(0x84), // „
        '\u{2026}' => Some(0x85), // …
        '\u{2020}' => Some(0x86), // †
        '\u{2021}' => Some(0x87), // ‡
        '\u{02C6}' => Some(0x88), // ˆ
        '\u{2030}' => Some(0x89), // ‰
        '\u{0160}' => Some(0x8A), // Š
        '\u{2039}' => Some(0x8B), // ‹
        '\u{0152}' => Some(0x8C), // Œ
        '\u{017D}' => Some(0x8E), // Ž
        '\u{2018}' => Some(0x91), // ‘
        '\u{2019}' => Some(0x92), // ’
        '\u{201C}' => Some(0x93), // “
        '\u{201D}' => Some(0x94), // ”
        '\u{2022}' => Some(0x95), // •
        '\u{2013}' => Some(0x96), // –
        '\u{2014}' => Some(0x97), // —
        '\u{02DC}' => Some(0x98), // ˜
        '\u{2122}' => Some(0x99), // ™
        '\u{0161}' => Some(0x9A), // š
        '\u{203A}' => Some(0x9B), // ›
        '\u{0153}' => Some(0x9C), // œ
        '\u{017E}' => Some(0x9E), // ž
        '\u{0178}' => Some(0x9F), // Ÿ
        _ => None,
    }
}

fn escape_pdf_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => {
                if let Some(byte) = unicode_to_winansi(c) {
                    let _ = write!(&mut out, "\\{byte:03o}");
                } else {
                    out.push('?');
                }
            }
        }
    }
    out
}

fn push_rgb_stroke(stream: &mut String, color: ColorRgba) {
    let [r, g, b, _] = color.to_f32_rgba();
    let _ = writeln!(stream, "{r:.3} {g:.3} {b:.3} RG");
}

fn push_rgb_fill(stream: &mut String, color: ColorRgba) {
    let [r, g, b, _] = color.to_f32_rgba();
    let _ = writeln!(stream, "{r:.3} {g:.3} {b:.3} rg");
}

fn push_alpha_state(
    stream: &mut String,
    color: ColorRgba,
    opacity: f32,
    alpha_levels: &mut Vec<u8>,
    last_alpha: &mut u8,
) -> Option<u8> {
    let base_a = f32::from(color.a) / 255.0;
    let eff = (base_a * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let q = (eff * 255.0).round() as u8;
    if q == 0 {
        return None;
    }
    if !alpha_levels.contains(&q) {
        alpha_levels.push(q);
    }
    if *last_alpha != q {
        let _ = writeln!(stream, "/GA{q:02X} gs");
        *last_alpha = q;
    }
    Some(q)
}

fn push_dash_style(stream: &mut String, style: StrokeStyleKind, width_pt: f32) {
    let w = width_pt.max(1.0);
    match style {
        StrokeStyleKind::Solid => stream.push_str("[] 0 d\n"),
        StrokeStyleKind::Dashed => {
            let dash = (w * 3.0).max(6.0);
            let gap = (w * 2.0).max(4.0);
            let _ = writeln!(stream, "[{dash:.2} {gap:.2}] 0 d");
        }
        StrokeStyleKind::Dotted => {
            let gap = (w * 2.2).max(4.0);
            let _ = writeln!(stream, "[0.10 {gap:.2}] 0 d");
        }
    }
}

fn push_circle_path(stream: &mut String, cx: f32, cy: f32, rx: f32, ry: f32) {
    let k = 0.552_284_8_f32;
    let kx = rx * k;
    let ky = ry * k;
    let _ = write!(
        stream,
        "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
        cx + rx,
        cy,
        cx + rx,
        cy + ky,
        cx + kx,
        cy + ry,
        cx,
        cy + ry,
        cx - kx,
        cy + ry,
        cx - rx,
        cy + ky,
        cx - rx,
        cy,
        cx - rx,
        cy - ky,
        cx - kx,
        cy - ry,
        cx,
        cy - ry,
        cx + kx,
        cy - ry,
        cx + rx,
        cy - ky,
        cx + rx,
        cy,
    );
}

#[inline]
fn is_dark_grid_background(mode: BoardMode, custom_board_color: ColorRgba) -> bool {
    match mode {
        BoardMode::Blackboard => true,
        BoardMode::CustomColor => {
            u32::from(custom_board_color.r) * 299
                + u32::from(custom_board_color.g) * 587
                + u32::from(custom_board_color.b) * 114
                < 128_000
        }
        BoardMode::Whiteboard | BoardMode::Transparent | BoardMode::FrozenScreen => false,
    }
}

fn render_grid(
    stream: &mut String,
    mode: BoardMode,
    custom_board_color: ColorRgba,
    grid: GridStyle,
    w: f32,
    h: f32,
) {
    if grid == GridStyle::Blank {
        return;
    }
    let spacing = 24.0_f32;
    let is_dark = is_dark_grid_background(mode, custom_board_color);
    if is_dark {
        stream.push_str("0.220 0.260 0.340 RG 0.220 0.260 0.340 rg\n");
    } else {
        stream.push_str("0.820 0.850 0.900 RG 0.780 0.810 0.860 rg\n");
    }
    stream.push_str("0.60 w [] 0 d\n");

    match grid {
        GridStyle::Blank => {}
        GridStyle::Dots => {
            let mut y = spacing;
            while y < h {
                let mut x = spacing;
                while x < w {
                    let _ = writeln!(stream, "{:.2} {:.2} 1.40 1.40 re f", x - 0.7, y - 0.7);
                    x += spacing;
                }
                y += spacing;
            }
        }
        GridStyle::Ruled => {
            let mut y = spacing;
            while y < h {
                let _ = writeln!(stream, "0 {y:.2} m {w:.2} {y:.2} l S");
                y += spacing;
            }
        }
        GridStyle::Grid => {
            let mut y = spacing;
            while y < h {
                let _ = writeln!(stream, "0 {y:.2} m {w:.2} {y:.2} l S");
                y += spacing;
            }
            let mut x = spacing;
            while x < w {
                let _ = writeln!(stream, "{x:.2} 0 m {x:.2} {h:.2} l S");
                x += spacing;
            }
        }
    }
}

fn render_page_content(doc: &BoardDocument, w: f32, h: f32) -> (String, Vec<u8>) {
    // What a Redact covers must not reach the file: painting over it leaves it recoverable.
    let censored = censor(doc, w, h);
    let doc = censored.as_ref();
    let mut stream = String::with_capacity(4096);

    // Optional solid background for Whiteboard / Blackboard exports
    match doc.mode {
        BoardMode::Whiteboard => {
            stream.push_str("0.980 0.985 0.995 rg\n");
            let _ = writeln!(stream, "0 0 {w:.2} {h:.2} re f");
        }
        BoardMode::Blackboard => {
            stream.push_str("0.070 0.085 0.115 rg\n");
            let _ = writeln!(stream, "0 0 {w:.2} {h:.2} re f");
        }
        BoardMode::CustomColor => {
            push_rgb_fill(&mut stream, doc.custom_board_color);
            let _ = writeln!(stream, "0 0 {w:.2} {h:.2} re f");
        }
        BoardMode::Transparent | BoardMode::FrozenScreen => {}
    }

    render_grid(
        &mut stream,
        doc.mode,
        doc.custom_board_color,
        doc.grid,
        w,
        h,
    );
    stream.push_str("1 J 1 j [] 0 d\n");

    let mut alpha_levels: Vec<u8> = vec![255];
    let mut last_alpha: u8 = 255;

    for layer in paint_layers(&doc.shapes) {
        render_layer(
            &mut stream,
            doc,
            layer,
            w,
            h,
            &mut alpha_levels,
            &mut last_alpha,
        );
        if let Some(redact) = layer.redact {
            render_redact(&mut stream, redact, w, h, &mut last_alpha);
        }
    }

    if last_alpha != 255 {
        stream.push_str("/GAFF gs\n");
    }
    (stream, alpha_levels)
}

fn render_redact(stream: &mut String, shape: &ShapeItem, w: f32, h: f32, last_alpha: &mut u8) {
    let x0 = shape.start.0 * w;
    let y0 = h - (shape.start.1 * h);
    let x1 = shape.end.0 * w;
    let y1 = h - (shape.end.1 * h);
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return;
    }
    if *last_alpha != 255 {
        stream.push_str("/GAFF gs\n");
        *last_alpha = 255;
    }
    let rx = x0.min(x1);
    let ry = y0.min(y1);
    let rw = (x1 - x0).abs();
    let rh = (y1 - y0).abs();
    stream.push_str("[] 0 d\n0.12 0.16 0.23 rg\n");
    let _ = writeln!(stream, "{rx:.2} {ry:.2} {rw:.2} {rh:.2} re f");
}

/// Draws the items of one paint layer; its Redact is drawn afterwards by the caller.
fn render_layer(
    stream: &mut String,
    doc: &BoardDocument,
    layer: PaintLayer<'_>,
    w: f32,
    h: f32,
    alpha_levels: &mut Vec<u8>,
    last_alpha: &mut u8,
) {
    // Vector strokes
    for stroke in doc
        .strokes
        .iter()
        .filter(|s| layer.holds(s.id, s.created_at_us))
    {
        if stroke.points.is_empty()
            || !stroke.base_width_dip.is_finite()
            || !stroke.opacity.is_finite()
            || stroke.opacity <= 0.0
            || stroke.color.a == 0
            || stroke.points.iter().any(|p| {
                !p.x.is_finite()
                    || !p.y.is_finite()
                    || !(p.x * w).is_finite()
                    || !(h - (p.y * h)).is_finite()
            })
        {
            continue;
        }
        if push_alpha_state(
            stream,
            stroke.color,
            stroke.opacity,
            alpha_levels,
            last_alpha,
        )
        .is_none()
        {
            continue;
        }
        let base_width = stroke.base_width_dip.clamp(0.5, 1024.0);
        let is_highlighter = matches!(stroke.tool, ToolKind::Highlighter);
        push_rgb_stroke(stream, stroke.color);
        push_dash_style(stream, stroke.style, base_width);
        if stroke.points.len() == 1 {
            let p = &stroke.points[0];
            let x = p.x * w;
            let y = h - (p.y * h);
            let width = if is_highlighter {
                base_width
            } else {
                (pressure_radius_dip(base_width, p) * 2.0).max(0.5)
            };
            let _ = writeln!(stream, "{width:.2} w {x:.2} {y:.2} m {x:.2} {y:.2} l S");
            continue;
        }
        match stroke.style {
            StrokeStyleKind::Dashed | StrokeStyleKind::Dotted => {
                let first = &stroke.points[0];
                let x0 = first.x * w;
                let y0 = h - (first.y * h);
                let _ = write!(stream, "{base_width:.2} w {x0:.2} {y0:.2} m");
                for p in &stroke.points[1..] {
                    let xi = p.x * w;
                    let yi = h - (p.y * h);
                    let _ = write!(stream, " {xi:.2} {yi:.2} l");
                }
                stream.push_str(" S\n");
            }
            StrokeStyleKind::Solid => {
                let mut cur_w: Option<f32> = None;
                let mut prev_end: Option<(f32, f32)> = None;
                for pair in stroke.points.windows(2) {
                    let p0 = &pair[0];
                    let p1 = &pair[1];
                    let x0 = p0.x * w;
                    let y0 = h - (p0.y * h);
                    let x1 = p1.x * w;
                    let y1 = h - (p1.y * h);
                    let width = if is_highlighter {
                        base_width
                    } else {
                        (pressure_radius_dip(base_width, p1) * 2.0).max(0.5)
                    };
                    let start_new_batch = match (cur_w, prev_end) {
                        (Some(cw), Some((px, py))) => {
                            (width - cw).abs() > 0.15
                                || (x0 - px).abs() > 0.01
                                || (y0 - py).abs() > 0.01
                        }
                        _ => true,
                    };
                    if start_new_batch {
                        if cur_w.is_some() {
                            stream.push_str(" S\n");
                        }
                        cur_w = Some(width);
                        let _ = write!(stream, "{width:.2} w {x0:.2} {y0:.2} m {x1:.2} {y1:.2} l");
                    } else {
                        let _ = write!(stream, " {x1:.2} {y1:.2} l");
                    }
                    prev_end = Some((x1, y1));
                }
                if cur_w.is_some() {
                    stream.push_str(" S\n");
                }
            }
        }
    }

    // Vector shapes
    for shape in doc
        .shapes
        .iter()
        .filter(|s| s.kind != ShapeKind::Redact && layer.holds(s.id, s.created_at_us))
    {
        if !shape.opacity.is_finite() || shape.opacity <= 0.01 {
            continue;
        }
        if !shape.width_dip.is_finite()
            || !shape.start.0.is_finite()
            || !shape.start.1.is_finite()
            || !shape.end.0.is_finite()
            || !shape.end.1.is_finite()
        {
            continue;
        }
        if push_alpha_state(stream, shape.color, shape.opacity, alpha_levels, last_alpha).is_none()
        {
            continue;
        }
        let x0 = shape.start.0 * w;
        let y0 = h - (shape.start.1 * h);
        let x1 = shape.end.0 * w;
        let y1 = h - (shape.end.1 * h);
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            continue;
        }

        push_rgb_stroke(stream, shape.color);
        if shape.filled {
            push_rgb_fill(stream, shape.color);
        }
        let width = shape.width_dip.clamp(1.0, 1024.0);
        let _ = writeln!(stream, "{width:.2} w");
        push_dash_style(stream, shape.style, width);

        match shape.kind {
            ShapeKind::Line => {
                let _ = writeln!(stream, "{x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S");
            }
            ShapeKind::Arrow => {
                let _ = writeln!(stream, "{x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S");
                stream.push_str("[] 0 d\n");
                let dx = x1 - x0;
                let dy = y1 - y0;
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                let ux = dx / len;
                let uy = dy / len;
                let head = (width * 3.5).max(10.0);
                let px = -uy;
                let py = ux;
                let ax = x1 - ux * head + px * (head * 0.45);
                let ay = y1 - uy * head + py * (head * 0.45);
                let bx = x1 - ux * head - px * (head * 0.45);
                let by = y1 - uy * head - py * (head * 0.45);
                let _ = writeln!(
                    stream,
                    "{ax:.2} {ay:.2} m {x1:.2} {y1:.2} l {bx:.2} {by:.2} l S"
                );
            }
            ShapeKind::Rect => {
                let rx = x0.min(x1);
                let ry = y0.min(y1);
                let rw = (x1 - x0).abs();
                let rh = (y1 - y0).abs();
                let op = if shape.filled { "B" } else { "S" };
                let _ = writeln!(stream, "{rx:.2} {ry:.2} {rw:.2} {rh:.2} re {op}");
            }
            ShapeKind::Ellipse => {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                let rx = (x1 - x0).abs() * 0.5;
                let ry = (y1 - y0).abs() * 0.5;
                push_circle_path(stream, cx, cy, rx, ry);
                let op = if shape.filled { "B" } else { "S" };
                let _ = writeln!(stream, "{op}");
            }
            ShapeKind::Redact => {} // drawn by `render_redact`, on top of its layer
        }
    }

    if *last_alpha != 255 {
        stream.push_str("/GAFF gs\n");
        *last_alpha = 255;
    }
    stream.push_str("[] 0 d\n");

    // Step badges (numbered filled circles)
    for step in doc
        .steps
        .iter()
        .filter(|s| layer.holds(s.id, s.created_at_us))
    {
        if step.color.a == 0
            || !step.pos.0.is_finite()
            || !step.pos.1.is_finite()
            || !step.radius_dip.is_finite()
            || !step.opacity.is_finite()
            || step.opacity <= 0.01
        {
            continue;
        }
        let cx = step.pos.0 * w;
        let cy = h - (step.pos.1 * h);
        if !cx.is_finite() || !cy.is_finite() {
            continue;
        }
        if push_alpha_state(stream, step.color, step.opacity, alpha_levels, last_alpha).is_none() {
            continue;
        }
        let r = step.radius_dip.clamp(6.0, 1024.0);
        push_rgb_fill(stream, step.color);
        push_circle_path(stream, cx, cy, r, r);
        stream.push_str("f\n");

        push_rgb_fill(stream, contrast_text_color(step.color));
        let label = step.number.to_string();
        let font_size = (r * 1.15).max(8.0);
        let approx_w = (label.len() as f32) * font_size * 0.52;
        let tx = cx - approx_w * 0.5;
        let ty = cy - font_size * 0.35;
        let _ = writeln!(
            stream,
            "BT /F1 {font_size:.1} Tf {tx:.2} {ty:.2} Td ({label}) Tj ET"
        );
    }

    // Text blocks (Markdown headings, bullets, fenced code blocks, and paragraphs)
    for text in doc
        .texts
        .iter()
        .filter(|t| layer.holds(t.id, t.created_at_us))
    {
        if !text.pos.0.is_finite()
            || !text.pos.1.is_finite()
            || !text.font_size_dip.is_finite()
            || !text.opacity.is_finite()
            || text.opacity <= 0.01
        {
            continue;
        }
        let size = text.font_size_dip.clamp(8.0, 1024.0);
        let base_x = text.pos.0 * w;
        let mut base_y = (h - (text.pos.1 * h) - size * 0.8).max(size * 0.5);
        if !base_x.is_finite() || !base_y.is_finite() {
            continue;
        }
        if push_alpha_state(stream, text.color, text.opacity, alpha_levels, last_alpha).is_none() {
            continue;
        }
        let parsed = parse_markdown_lines(&text.markdown);
        let category = classify_font_family(&text.font_family);
        let base_font = pdf_font_key(category, text.bold, text.italic);
        if text.background_pill && !parsed.lines.is_empty() {
            let max_chars = parsed
                .lines
                .iter()
                .map(|l| match l {
                    MarkdownLine::Heading { text, .. }
                    | MarkdownLine::Bullet { text }
                    | MarkdownLine::CodeLine { text }
                    | MarkdownLine::Paragraph { text } => text.chars().count(),
                })
                .max()
                .unwrap_or(1)
                .max(1);
            let pad_x = size * 0.45;
            let pad_y = size * 0.35;
            let card_w = (max_chars as f32 * size * 0.62 + pad_x * 2.0).max(size * 4.0);
            let card_h = (parsed.lines.len() as f32 * size * 1.35 + pad_y * 2.0).max(size * 1.4);
            // Bright text (canonical luma > 160) gets a dark backdrop card; darker text gets a light one.
            if is_bright_color(text.color) {
                stream.push_str("0.043 0.067 0.125 rg\n");
            } else {
                stream.push_str("0.973 0.980 0.988 rg\n");
            }
            let top_y = base_y + size * 0.95 + pad_y;
            let card_y = top_y - card_h;
            let card_x = base_x - pad_x;
            let _ = writeln!(
                stream,
                "{card_x:.2} {card_y:.2} {card_w:.2} {card_h:.2} re f"
            );
        }
        for md_line in parsed.lines {
            match md_line {
                MarkdownLine::Heading {
                    level,
                    text: line_text,
                } => {
                    let scale = match level {
                        1 => 1.45,
                        2 => 1.25,
                        _ => 1.12,
                    };
                    let h_size = (size * scale).max(10.0);
                    push_rgb_fill(stream, text.color);
                    let escaped = escape_pdf_text(&line_text);
                    let _ = writeln!(
                        stream,
                        "BT {base_font} {h_size:.1} Tf {base_x:.2} {base_y:.2} Td ({escaped}) Tj ET"
                    );
                    base_y -= h_size * 1.35;
                }
                MarkdownLine::Bullet { text: line_text } => {
                    push_rgb_fill(stream, text.color);
                    let bullet_line = format!("\u{2022} {line_text}");
                    let escaped = escape_pdf_text(&bullet_line);
                    let _ = writeln!(
                        stream,
                        "BT {base_font} {size:.1} Tf {base_x:.2} {base_y:.2} Td ({escaped}) Tj ET"
                    );
                    base_y -= size * 1.35;
                }
                MarkdownLine::CodeLine { text: line_text } => {
                    let code_size = (size * 0.90).max(8.0);
                    let line_h = code_size * 1.35;
                    let box_w = ((line_text.chars().count().max(1) as f32) * code_size * 0.62
                        + code_size * 0.8)
                        .max(code_size * 4.0);
                    let rect_x = base_x - code_size * 0.25;
                    let rect_y = base_y - code_size * 0.30;
                    stream.push_str("0.118 0.161 0.231 rg\n");
                    let _ = writeln!(
                        stream,
                        "{rect_x:.2} {rect_y:.2} {box_w:.2} {line_h:.2} re f"
                    );
                    stream.push_str("0.886 0.910 0.941 rg\n");
                    let escaped = escape_pdf_text(&line_text);
                    let _ = writeln!(
                        stream,
                        "BT /F2 {code_size:.1} Tf {base_x:.2} {base_y:.2} Td ({escaped}) Tj ET"
                    );
                    base_y -= line_h;
                }
                MarkdownLine::Paragraph { text: line_text } => {
                    push_rgb_fill(stream, text.color);
                    let escaped = escape_pdf_text(&line_text);
                    let _ = writeln!(
                        stream,
                        "BT {base_font} {size:.1} Tf {base_x:.2} {base_y:.2} Td ({escaped}) Tj ET"
                    );
                    base_y -= size * 1.35;
                }
            }
        }
    }
}

/// Exports a single `BoardDocument` to a valid, self-contained vector PDF 1.4 byte buffer.
pub fn export_board_to_pdf(
    doc: &BoardDocument,
    page_width_pt: f32,
    page_height_pt: f32,
) -> Vec<u8> {
    export_deck_to_pdf(std::slice::from_ref(doc), page_width_pt, page_height_pt)
}

/// Exports a multi-page deck of `BoardDocument`s to a valid vector PDF 1.4 byte buffer.
pub fn export_deck_to_pdf(
    pages: &[BoardDocument],
    page_width_pt: f32,
    page_height_pt: f32,
) -> Vec<u8> {
    let w = if page_width_pt.is_finite() {
        page_width_pt.clamp(72.0, 14_400.0)
    } else {
        960.0
    };
    let h = if page_height_pt.is_finite() {
        page_height_pt.clamp(72.0, 14_400.0)
    } else {
        540.0
    };
    let rendered_pages: Vec<(String, Vec<u8>)> = if pages.is_empty() {
        vec![(String::new(), vec![255])]
    } else {
        pages.iter().map(|d| render_page_content(d, w, h)).collect()
    };

    let page_count = rendered_pages.len();
    let total_objs = 3 + page_count * 2;
    let estimated_bytes: usize = rendered_pages.iter().map(|(s, _)| s.len() + 256).sum();
    let mut pdf = Vec::with_capacity(estimated_bytes + 512);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(total_objs + 1);
    offsets.push(0); // obj 0 free

    // 1: Catalog
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // 2: Pages
    offsets.push(pdf.len());
    let mut kids = String::new();
    for i in 0..page_count {
        let page_obj_id = 4 + i * 2;
        if i > 0 {
            kids.push(' ');
        }
        let _ = write!(&mut kids, "{page_obj_id} 0 R");
    }
    let pages_obj =
        format!("2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {page_count} >>\nendobj\n");
    pdf.extend_from_slice(pages_obj.as_bytes());

    // 3: Shared Helvetica Font with WinAnsiEncoding
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n",
    );

    // 4.. : Page + Content pairs
    for (i, (stream, alpha_levels)) in rendered_pages.iter().enumerate() {
        let page_obj_id = 4 + i * 2;
        let content_obj_id = 5 + i * 2;

        let mut ext_gs = String::from("/ExtGState <<");
        for &a in alpha_levels {
            let alpha_f = f32::from(a) / 255.0;
            let _ = write!(
                &mut ext_gs,
                " /GA{a:02X} << /Type /ExtGState /ca {alpha_f:.3} /CA {alpha_f:.3} >>"
            );
        }
        ext_gs.push_str(" >>");

        offsets.push(pdf.len());
        let page_obj = format!(
            "{page_obj_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Resources << {ext_gs} /Font << /F1 3 0 R /F1B << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >> /F1I << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique /Encoding /WinAnsiEncoding >> /F1BI << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-BoldOblique /Encoding /WinAnsiEncoding >> /F2 << /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >> /F2B << /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >> /F2I << /Type /Font /Subtype /Type1 /BaseFont /Courier-Oblique /Encoding /WinAnsiEncoding >> /F2BI << /Type /Font /Subtype /Type1 /BaseFont /Courier-BoldOblique /Encoding /WinAnsiEncoding >> /F3 << /Type /Font /Subtype /Type1 /BaseFont /Times-Roman /Encoding /WinAnsiEncoding >> /F3B << /Type /Font /Subtype /Type1 /BaseFont /Times-Bold /Encoding /WinAnsiEncoding >> /F3I << /Type /Font /Subtype /Type1 /BaseFont /Times-Italic /Encoding /WinAnsiEncoding >> /F3BI << /Type /Font /Subtype /Type1 /BaseFont /Times-BoldItalic /Encoding /WinAnsiEncoding >> >> >> /Contents {content_obj_id} 0 R >>\nendobj\n"
        );
        pdf.extend_from_slice(page_obj.as_bytes());

        offsets.push(pdf.len());
        let content_bytes = stream.as_bytes();
        let stream_header = format!(
            "{content_obj_id} 0 obj\n<< /Length {} >>\nstream\n",
            content_bytes.len()
        );
        pdf.extend_from_slice(stream_header.as_bytes());
        pdf.extend_from_slice(content_bytes);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    let xref_offset = pdf.len();
    let _ = write_pdf_xref(&mut pdf, &offsets, xref_offset);
    pdf
}

fn write_pdf_xref(pdf: &mut Vec<u8>, offsets: &[usize], xref_offset: usize) -> std::fmt::Result {
    let mut table = String::new();
    writeln!(&mut table, "xref\n0 {}", offsets.len())?;
    writeln!(&mut table, "0000000000 65535 f ")?;
    for &off in &offsets[1..] {
        writeln!(&mut table, "{off:010} 00000 n ")?;
    }
    writeln!(
        &mut table,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF",
        offsets.len()
    )?;
    pdf.extend_from_slice(table.as_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Aabb2D, MonitorId, MonitorRect, PointSample, ShapeItem, StepBadgeItem, Stroke, TextItem,
        ToolKind,
    };

    #[test]
    fn pdf_export_produces_valid_vector_pdf14() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.mode = BoardMode::Blackboard;
        doc.grid = GridStyle::Grid;
        doc.strokes.push(Stroke {
            id: 1,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: 4.0,
            points: vec![
                PointSample::new(0.1, 0.2, 0.6, 0),
                PointSample::new(0.8, 0.7, 0.9, 10_000),
            ],
            style: StrokeStyleKind::Dashed,
            ..Default::default()
        });
        doc.shapes.push(ShapeItem {
            id: 2,
            kind: ShapeKind::Arrow,
            color: ColorRgba::CORAL_RED,
            width_dip: 3.0,
            start: (0.2, 0.8),
            end: (0.7, 0.3),
            filled: false,
            style: StrokeStyleKind::Solid,
            ..Default::default()
        });
        doc.shapes.push(ShapeItem {
            id: 3,
            kind: ShapeKind::Rect,
            color: ColorRgba::EMERALD,
            width_dip: 2.0,
            start: (0.1, 0.1),
            end: (0.2, 0.2),
            filled: true,
            style: StrokeStyleKind::Dotted,
            ..Default::default()
        });
        doc.steps.push(StepBadgeItem {
            id: 4,
            number: 1,
            pos: (0.5, 0.5),
            color: ColorRgba::AMBER,
            radius_dip: 14.0,
            ..Default::default()
        });
        doc.texts.push(TextItem {
            id: 5,
            color: ColorRgba::CHALK_WHITE,
            pos: (0.1, 0.1),
            font_size_dip: 16.0,
            markdown: "O(log n) lookup — áéíóúÁÉÍÓÚñÑ¿¡".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });

        let pdf = export_board_to_pdf(&doc, 960.0, 540.0);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Type /Catalog"));
        assert!(text.contains("/Encoding /WinAnsiEncoding"));
        assert!(text.contains("xref\n0 6"));
        assert!(text.contains("O\\(log n\\) lookup"));
        assert!(text.contains("\\341\\351\\355\\363\\372"));
        assert!(text.contains("\\361\\321\\277\\241"));
        assert!(text.contains("re B"));
        assert!(text.trim_end().ends_with("%%EOF"));
    }

    #[test]
    fn pdf_deck_export_renders_multiple_pages() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut p1 = BoardDocument::new(mon);
        p1.mode = BoardMode::Whiteboard;
        p1.grid = GridStyle::Dots;
        let mut p2 = BoardDocument::new(mon);
        p2.grid = GridStyle::Ruled;

        let pdf = export_deck_to_pdf(&[p1, p2], 960.0, 540.0);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Kids [4 0 R 6 0 R] /Count 2"));
        assert!(text.contains("xref\n0 8"));
        assert!(text.trim_end().ends_with("%%EOF"));
    }

    #[test]
    fn pdf_structural_xref_offsets_and_stream_lengths_are_exact() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut p1 = BoardDocument::new(mon);
        p1.mode = BoardMode::Whiteboard;
        p1.strokes.push(Stroke {
            id: 1,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: 4.0,
            points: vec![
                PointSample::new(0.1, 0.1, 0.5, 0),
                PointSample::new(0.5, 0.5, 0.8, 1_000),
            ],
            ..Default::default()
        });
        let mut p2 = BoardDocument::new(mon);
        p2.texts.push(TextItem {
            id: 2,
            color: ColorRgba::INK_BLACK,
            pos: (0.2, 0.2),
            font_size_dip: 16.0,
            markdown: "Page 2 (€)".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });

        let pdf = export_deck_to_pdf(&[p1, p2], 960.0, 540.0);

        fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
            haystack.windows(needle.len()).position(|w| w == needle)
        }
        fn rfind_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
            haystack.windows(needle.len()).rposition(|w| w == needle)
        }

        // Parse startxref offset and locate xref table using raw byte offsets
        let startxref_pos = rfind_bytes(&pdf, b"startxref\n").expect("missing startxref");
        let after_startxref = std::str::from_utf8(&pdf[startxref_pos + b"startxref\n".len()..])
            .expect("xref trailer must be valid ASCII/UTF-8");
        let xref_offset: usize = after_startxref
            .lines()
            .next()
            .unwrap()
            .trim()
            .parse()
            .expect("invalid startxref offset");
        assert!(pdf[xref_offset..].starts_with(b"xref\n"));

        // Parse every xref entry and verify exact byte offsets
        let xref_tail =
            std::str::from_utf8(&pdf[xref_offset..]).expect("xref table must be valid ASCII");
        let mut xref_lines = xref_tail.lines();
        assert_eq!(xref_lines.next().unwrap(), "xref");
        let header_parts: Vec<&str> = xref_lines.next().unwrap().split_whitespace().collect();
        assert_eq!(header_parts[0], "0");
        let obj_count: usize = header_parts[1].parse().unwrap();
        assert_eq!(obj_count, 8);

        let obj0 = xref_lines.next().unwrap();
        assert_eq!(obj0, "0000000000 65535 f ");

        for id in 1..obj_count {
            let entry = xref_lines.next().unwrap();
            let parts: Vec<&str> = entry.split_whitespace().collect();
            assert_eq!(parts[1], "00000");
            assert_eq!(parts[2], "n");
            let off: usize = parts[0].parse().unwrap();
            let expected_prefix = format!("{id} 0 obj");
            assert!(
                pdf[off..].starts_with(expected_prefix.as_bytes()),
                "xref id {id} at offset {off} did not start with {expected_prefix:?}"
            );
        }

        // Verify every /Length N matches exact byte count between "stream\n" and "\nendstream"
        let mut search_from = 0usize;
        let mut stream_count = 0usize;
        while let Some(rel) = find_bytes(&pdf[search_from..], b"<< /Length ") {
            let len_start = search_from + rel + b"<< /Length ".len();
            let len_end_rel =
                find_bytes(&pdf[len_start..], b" >>\nstream\n").expect("missing stream header");
            let declared_len: usize = std::str::from_utf8(&pdf[len_start..len_start + len_end_rel])
                .unwrap()
                .parse()
                .unwrap();
            let stream_data_start = len_start + len_end_rel + b" >>\nstream\n".len();
            let endstream_rel =
                find_bytes(&pdf[stream_data_start..], b"\nendstream").expect("missing endstream");
            assert_eq!(
                endstream_rel, declared_len,
                "stream #{stream_count} length mismatch: declared {declared_len}, actual {endstream_rel}"
            );
            stream_count += 1;
            search_from = stream_data_start + endstream_rel + b"\nendstream".len();
        }
        assert_eq!(stream_count, 2);
    }

    #[test]
    fn pdf_all_shapes_steps_contrast_escaping_and_empty_deck() {
        // Empty deck clamps page size to minimum 72.00 pt and emits 1 blank page
        let empty_pdf = export_deck_to_pdf(&[], 10.0, 20.0);
        let empty_text = String::from_utf8_lossy(&empty_pdf);
        assert!(empty_text.contains("/Count 1"));
        assert!(empty_text.contains("/MediaBox [0 0 72.00 72.00]"));

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);

        // 0-point stroke (skipped) & 1-point stroke
        doc.strokes.push(Stroke {
            id: 1,
            ..Default::default()
        });
        doc.strokes.push(Stroke {
            id: 2,
            color: ColorRgba::CORAL_RED,
            base_width_dip: 6.0,
            points: vec![PointSample::new(0.25, 0.5, 0.8, 1_000)],
            ..Default::default()
        });

        // Line, unfilled Rect, filled Ellipse, unfilled Ellipse
        doc.shapes.push(ShapeItem {
            id: 3,
            kind: ShapeKind::Line,
            color: ColorRgba::EMERALD,
            width_dip: 2.0,
            start: (0.1, 0.1),
            end: (0.4, 0.2),
            ..Default::default()
        });
        doc.shapes.push(ShapeItem {
            id: 4,
            kind: ShapeKind::Rect,
            color: ColorRgba::BLUE_ACCENT,
            width_dip: 2.0,
            start: (0.2, 0.2),
            end: (0.5, 0.4),
            ..Default::default()
        });
        doc.shapes.push(ShapeItem {
            id: 5,
            kind: ShapeKind::Ellipse,
            color: ColorRgba::EMERALD,
            width_dip: 2.0,
            start: (0.3, 0.3),
            end: (0.5, 0.5),
            filled: true,
            ..Default::default()
        });
        doc.shapes.push(ShapeItem {
            id: 6,
            kind: ShapeKind::Ellipse,
            color: ColorRgba::CORAL_RED,
            width_dip: 2.0,
            start: (0.6, 0.6),
            end: (0.8, 0.8),
            style: StrokeStyleKind::Dashed,
            ..Default::default()
        });

        // Dark step badge (luma <= 160 -> CHALK_WHITE text) vs Light step badge (luma > 160 -> INK_BLACK text)
        doc.steps.push(StepBadgeItem {
            id: 7,
            number: 1,
            pos: (0.1, 0.8),
            color: ColorRgba::INK_BLACK,
            ..Default::default()
        });
        doc.steps.push(StepBadgeItem {
            id: 8,
            number: 2,
            pos: (0.2, 0.8),
            color: ColorRgba::AMBER,
            ..Default::default()
        });

        // Escaping + multiline Y decrement
        doc.texts.push(TextItem {
            id: 9,
            color: ColorRgba::INK_BLACK,
            pos: (0.1, 0.2),
            font_size_dip: 20.0,
            markdown: "\\ ( ) € ™ — 🚀\nSecond".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });

        let pdf = export_board_to_pdf(&doc, 960.0, 540.0);
        let text = String::from_utf8_lossy(&pdf);

        // 1-point stroke dot: x = 0.25*960 = 240.00, y = 540 - 0.5*540 = 270.00
        assert!(text.contains("240.00 270.00 m 240.00 270.00 l S"));
        // Line
        assert!(text.contains("96.00 486.00 m 384.00 432.00 l S"));
        // Unfilled Rect -> re S
        assert!(text.contains("re S"));
        // Filled & unfilled Ellipse -> c B and c S
        assert!(text.contains("c B"));
        assert!(text.contains("c S"));

        // Step badge contrast text colors
        assert!(text.contains("0.973 0.980 0.988 rg\nBT /F1 16.1 Tf"));
        assert!(text.contains("0.067 0.094 0.153 rg\nBT /F1 16.1 Tf"));

        // Escaping: \ ( ) € ™ — 🚀 -> \\ \( \) \200 \231 \227 ?
        assert!(text.contains("(\\\\ \\( \\) \\200 \\231 \\227 ?) Tj"));

        // Multiline Y decrement from ascent-aligned top: 540 - 0.2*540 - 20*0.8 = 416.00, next = 416.00 - 20.0*1.35 = 389.00
        assert!(
            text.contains(
                "BT /F1 20.0 Tf 96.00 416.00 Td (\\\\ \\( \\) \\200 \\231 \\227 ?) Tj ET"
            )
        );
        assert!(text.contains("BT /F1 20.0 Tf 96.00 389.00 Td (Second) Tj ET"));
    }

    #[test]
    fn pdf_renders_markdown_headings_bullets_code_and_formats_filename() {
        assert_eq!(
            format_export_pdf_filename(1_700_000_000),
            "capink-20231114-221320.pdf"
        );
        assert_eq!(format_export_pdf_filename(0), "capink-19700101-000000.pdf");

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.texts.push(TextItem {
            id: 1,
            color: ColorRgba::INK_BLACK,
            pos: (0.1, 0.2),
            font_size_dip: 16.0,
            markdown: "# Title\n- Bullet item\n```\nlet x = 1;\n```\nPlain".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });

        let pdf = export_board_to_pdf(&doc, 960.0, 540.0);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/BaseFont /Courier"));
        // Heading larger (16 * 1.45 = 23.2)
        assert!(text.contains("/F1 23.2 Tf"));
        assert!(text.contains("(Title) Tj"));
        // Bullet with WinAnsi bullet (\225)
        assert!(text.contains("(\\225 Bullet item) Tj"));
        // Code line on dark rect with /F2 Courier
        assert!(text.contains("0.118 0.161 0.231 rg"));
        assert!(text.contains("/F2 14.4 Tf"));
        assert!(text.contains("(let x = 1;) Tj"));
        // Subsequent paragraph restores text color & /F1 16.0
        assert!(text.contains("0.067 0.094 0.153 rg\nBT /F1 16.0 Tf"));
    }

    #[test]
    fn pdf_clamps_page_size_skips_non_finite_items_and_joins_dashed_subpath() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.grid = GridStyle::Grid;

        // Non-finite page dimensions default to 960x540 (no infinite grid loop)
        let pdf_inf = export_board_to_pdf(&doc, f32::INFINITY, f32::NAN);
        let text_inf = String::from_utf8_lossy(&pdf_inf);
        assert!(text_inf.contains("/MediaBox [0 0 960.00 540.00]"));

        // Oversized page dimensions clamp to PDF 1.4 14_400 pt max
        let mut blank_doc = BoardDocument::new(mon);
        let pdf_huge = export_board_to_pdf(&blank_doc, 50_000.0, 20_000.0);
        let text_huge = String::from_utf8_lossy(&pdf_huge);
        assert!(text_huge.contains("/MediaBox [0 0 14400.00 14400.00]"));

        // Non-finite stroke, shape, step, and text items are skipped without emitting inf/NaN
        blank_doc.strokes.push(Stroke {
            id: 1,
            base_width_dip: f32::NAN,
            points: vec![
                PointSample::new(0.1, 0.1, 0.5, 0),
                PointSample::new(0.2, 0.2, 0.5, 1_000),
            ],
            ..Default::default()
        });
        blank_doc.strokes.push(Stroke {
            id: 2,
            points: vec![PointSample {
                x: f32::INFINITY,
                y: 0.5,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_us: 0,
            }],
            ..Default::default()
        });
        blank_doc.shapes.push(ShapeItem {
            id: 3,
            kind: ShapeKind::Line,
            color: ColorRgba::CORAL_RED,
            width_dip: 2.0,
            start: (f32::NAN, 0.1),
            end: (0.5, 0.5),
            ..Default::default()
        });
        blank_doc.steps.push(StepBadgeItem {
            id: 4,
            number: 9,
            pos: (0.5, 0.5),
            color: ColorRgba::AMBER,
            radius_dip: f32::INFINITY,
            ..Default::default()
        });
        blank_doc.texts.push(TextItem {
            id: 5,
            color: ColorRgba::INK_BLACK,
            pos: (0.2, f32::NEG_INFINITY),
            font_size_dip: 16.0,
            markdown: "SkippedText".to_owned(),
            ..Default::default()
        });

        // 3-vertex Dashed & Dotted strokes emit continuous multi-vertex subpaths
        blank_doc.strokes.push(Stroke {
            id: 6,
            points: vec![
                PointSample::new(0.1, 0.5, 0.5, 0),
                PointSample::new(0.3, 0.5, 0.5, 1_000),
                PointSample::new(0.5, 0.5, 0.5, 2_000),
            ],
            style: StrokeStyleKind::Dashed,
            ..Default::default()
        });
        blank_doc.strokes.push(Stroke {
            id: 7,
            color: ColorRgba::EMERALD,
            base_width_dip: 3.0,
            points: vec![
                PointSample::new(0.2, 0.2, 0.5, 0),
                PointSample::new(0.4, 0.2, 0.5, 1_000),
                PointSample::new(0.6, 0.2, 0.5, 2_000),
            ],
            style: StrokeStyleKind::Dotted,
            ..Default::default()
        });

        let pdf_clean = export_board_to_pdf(&blank_doc, 1000.0, 500.0);
        let clean_text = String::from_utf8_lossy(&pdf_clean);
        assert!(!clean_text.contains("NaN"));
        assert!(!clean_text.contains("inf"));
        assert!(!clean_text.contains("SkippedText"));
        assert!(clean_text.contains("4.00 w 100.00 250.00 m 300.00 250.00 l 500.00 250.00 l S"));
        assert!(clean_text.contains("3.00 w 200.00 400.00 m 400.00 400.00 l 600.00 400.00 l S"));

        // Translucent highlighter emits /ExtGState + flat width, and faded opacity=0 stroke is omitted
        let mut alpha_doc = BoardDocument::new(mon);
        alpha_doc.strokes.push(Stroke {
            id: 10,
            tool: ToolKind::Highlighter,
            color: ColorRgba::new(0xFF, 0xD7, 0x00, 0x80),
            base_width_dip: 18.0,
            points: vec![
                PointSample::new(0.1, 0.2, 0.1, 0),
                PointSample::new(0.8, 0.2, 0.1, 1000),
            ],
            ..Default::default()
        });
        alpha_doc.strokes.push(Stroke {
            id: 11,
            color: ColorRgba::INK_BLACK,
            base_width_dip: 5.0,
            points: vec![
                PointSample::new(0.1, 0.9, 0.9, 0),
                PointSample::new(0.9, 0.9, 0.9, 1000),
            ],
            fading: true,
            opacity: 0.0,
            ..Default::default()
        });
        let alpha_pdf = export_board_to_pdf(&alpha_doc, 1000.0, 500.0);
        let alpha_text = String::from_utf8_lossy(&alpha_pdf);
        assert!(alpha_text.contains("/GA80 << /Type /ExtGState"));
        assert!(alpha_text.contains("/GA80 gs"));
        assert!(alpha_text.contains("18.00 w 100.00 400.00 m 800.00 400.00 l S"));
        assert!(!alpha_text.contains("100.00 50.00 m 900.00 50.00 l"));
    }

    #[test]
    fn redact_resets_alpha_to_opaque_and_translucent_arrow_preserves_head_alpha() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.shapes.push(ShapeItem {
            id: 1,
            kind: ShapeKind::Arrow,
            color: ColorRgba::new(0xEF, 0x44, 0x44, 0x80),
            width_dip: 4.0,
            start: (0.1, 0.2),
            end: (0.4, 0.2),
            ..Default::default()
        });
        doc.shapes.push(ShapeItem {
            id: 2,
            kind: ShapeKind::Redact,
            color: ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF),
            width_dip: 12.0,
            start: (0.5, 0.3),
            end: (0.8, 0.6),
            filled: true,
            ..Default::default()
        });
        let pdf = export_board_to_pdf(&doc, 1000.0, 500.0);
        let text = String::from_utf8_lossy(&pdf);
        let arrow_pos = text
            .find("/GA80 gs")
            .expect("arrow alpha extgstate present");
        let redact_pos = text.find("0.12 0.16 0.23 rg").expect("redact fill present");
        let slice_between = &text[arrow_pos..redact_pos];
        assert!(
            slice_between.contains("/GAFF gs"),
            "redact must restore opaque alpha before filling"
        );
        // Arrow shaft + arrowhead must precede the alpha reset to /GAFF
        let shaft_and_head = text[arrow_pos..].find("/GAFF gs").unwrap();
        let arrow_cmds_end = text[arrow_pos..].find("0.12 0.16 0.23 rg").unwrap();
        assert!(
            text[arrow_pos..arrow_pos + arrow_cmds_end]
                .matches(" l ")
                .count()
                >= 3,
            "arrow shaft and both head segments must stay under translucent /GA80"
        );
        let _ = shaft_and_head;
    }

    fn extract_pdf_content_stream(pdf: &[u8]) -> String {
        let text = String::from_utf8_lossy(pdf);
        let marker = ">>\nstream\n";
        let start = text.find(marker).expect("missing pdf content stream") + marker.len();
        let end = text[start..]
            .find("\nendstream")
            .expect("missing endstream")
            + start;
        text[start..end].to_owned()
    }

    #[test]
    fn pdf_shapes_apply_opacity_and_skip_transparent_shapes() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);

        // Opaque baseline shape
        doc.shapes.push(ShapeItem {
            id: 1,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(0x11, 0x22, 0x33, 0xFF),
            width_dip: 2.0,
            start: (0.10, 0.10),
            end: (0.20, 0.20),
            filled: true,
            opacity: 1.0,
            ..Default::default()
        });
        // Translucent shape: 255 * 0.5 = 128 (0x80)
        doc.shapes.push(ShapeItem {
            id: 2,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(0xEF, 0x44, 0x44, 0xFF),
            width_dip: 2.0,
            start: (0.30, 0.30),
            end: (0.40, 0.40),
            filled: true,
            opacity: 0.5,
            ..Default::default()
        });
        // Fading shape: 255 * 0.25 = 64 (0x40)
        doc.shapes.push(ShapeItem {
            id: 3,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(0x22, 0xC5, 0x5E, 0xFF),
            width_dip: 2.0,
            start: (0.50, 0.50),
            end: (0.60, 0.60),
            filled: true,
            fading: true,
            opacity: 0.25,
            ..Default::default()
        });
        // Opaque shape after translucent ones must restore full opacity
        doc.shapes.push(ShapeItem {
            id: 4,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(0x11, 0x22, 0x33, 0xFF),
            width_dip: 2.0,
            start: (0.80, 0.10),
            end: (0.90, 0.20),
            filled: true,
            opacity: 1.0,
            ..Default::default()
        });
        // Fully transparent color (color.a == 0) is omitted
        doc.shapes.push(ShapeItem {
            id: 5,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(0x11, 0x22, 0x33, 0x00),
            width_dip: 2.0,
            start: (0.10, 0.70),
            end: (0.20, 0.80),
            filled: true,
            opacity: 1.0,
            ..Default::default()
        });
        // Quantizes to alpha 0 (color.a == 1, opacity == 0.1) and is omitted
        doc.shapes.push(ShapeItem {
            id: 6,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(0x11, 0x22, 0x33, 0x01),
            width_dip: 2.0,
            start: (0.30, 0.70),
            end: (0.40, 0.80),
            filled: true,
            opacity: 0.1,
            ..Default::default()
        });
        // Existing opacity <= 0.01 skip is preserved
        doc.shapes.push(ShapeItem {
            id: 7,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(0x11, 0x22, 0x33, 0xFF),
            width_dip: 2.0,
            start: (0.50, 0.70),
            end: (0.60, 0.80),
            filled: true,
            opacity: 0.005,
            ..Default::default()
        });

        let pdf = export_board_to_pdf(&doc, 1000.0, 500.0);
        let pdf_text = String::from_utf8_lossy(&pdf);
        let content = extract_pdf_content_stream(&pdf);

        assert!(pdf_text.contains("/GAFF << /Type /ExtGState /ca 1.000 /CA 1.000 >>"));
        assert!(pdf_text.contains("/GA80 << /Type /ExtGState /ca 0.502 /CA 0.502 >>"));
        assert!(pdf_text.contains("/GA40 << /Type /ExtGState /ca 0.251 /CA 0.251 >>"));
        assert!(!pdf_text.contains("/GA00"));

        let opaque_first = content
            .find("100.00 400.00 100.00 50.00 re B")
            .expect("opaque shape");
        let ga80 = content.find("/GA80 gs").expect("translucent shape alpha");
        let translucent = content
            .find("300.00 300.00 100.00 50.00 re B")
            .expect("translucent shape");
        let ga40 = content.find("/GA40 gs").expect("fading shape alpha");
        let fading = content
            .find("500.00 200.00 100.00 50.00 re B")
            .expect("fading shape");
        let restore = content.find("/GAFF gs").expect("opaque restore");
        let opaque_last = content
            .find("800.00 400.00 100.00 50.00 re B")
            .expect("opaque shape after translucent");
        assert!(opaque_first < ga80);
        assert!(ga80 < translucent && translucent < ga40);
        assert!(ga40 < fading && fading < restore);
        assert!(restore < opaque_last);

        // Transparent, quantized-zero, and <= 0.01 shapes emit no drawing
        assert!(!content.contains("100.00 100.00 100.00 50.00 re B"));
        assert!(!content.contains("300.00 100.00 100.00 50.00 re B"));
        assert!(!content.contains("500.00 100.00 100.00 50.00 re B"));
    }

    #[test]
    fn pdf_step_badges_apply_opacity_and_skip_transparent_color() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);

        // Badge 7 translucent: 255 * 0.4 = 102 (0x66)
        doc.steps.push(StepBadgeItem {
            id: 1,
            number: 7,
            pos: (0.5, 0.5),
            color: ColorRgba::new(0x4F, 0x7C, 0xFF, 0xFF),
            radius_dip: 14.0,
            opacity: 0.4,
            ..Default::default()
        });
        // Badge 8 fully transparent color (color.a == 0) is omitted
        doc.steps.push(StepBadgeItem {
            id: 2,
            number: 8,
            pos: (0.2, 0.2),
            color: ColorRgba::new(0x4F, 0x7C, 0xFF, 0x00),
            radius_dip: 14.0,
            opacity: 1.0,
            ..Default::default()
        });
        // Badge 9 quantizes to alpha 0 (color.a == 1, opacity == 0.1) and is omitted
        doc.steps.push(StepBadgeItem {
            id: 3,
            number: 9,
            pos: (0.35, 0.35),
            color: ColorRgba::new(0x4F, 0x7C, 0xFF, 0x01),
            radius_dip: 14.0,
            opacity: 0.1,
            ..Default::default()
        });
        // Badge 10 opacity <= 0.01 is omitted
        doc.steps.push(StepBadgeItem {
            id: 4,
            number: 10,
            pos: (0.65, 0.65),
            color: ColorRgba::new(0x4F, 0x7C, 0xFF, 0xFF),
            radius_dip: 14.0,
            opacity: 0.005,
            ..Default::default()
        });
        // Opaque text after badge requires alpha restore to /GAFF
        doc.texts.push(TextItem {
            id: 5,
            color: ColorRgba::INK_BLACK,
            pos: (0.1, 0.1),
            font_size_dip: 16.0,
            markdown: "After".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });

        let pdf = export_board_to_pdf(&doc, 1000.0, 500.0);
        let pdf_text = String::from_utf8_lossy(&pdf);
        let content = extract_pdf_content_stream(&pdf);

        assert!(pdf_text.contains("/GA66 << /Type /ExtGState /ca 0.400 /CA 0.400 >>"));
        assert!(!pdf_text.contains("/GA00"));
        assert!(!pdf_text.contains("/GA01"));

        let ga66 = content.find("/GA66 gs").expect("badge alpha state");
        let badge_circle = content.find("514.00 250.00 m").expect("badge circle path");
        let badge_label = content.find("(7) Tj").expect("badge label");
        let restore = content
            .find("/GAFF gs")
            .expect("opaque restore after badge");
        let after = content.find("(After) Tj").expect("following text");
        assert!(ga66 < badge_circle);
        assert!(badge_circle < badge_label);
        assert!(badge_label < restore && restore < after);
        assert!(
            !content[ga66..badge_label].contains("/GAFF gs"),
            "badge number must share the translucent alpha state with the circle"
        );

        // Skipped badges emit neither label nor circle path
        assert!(!content.contains("(8) Tj"));
        assert!(!content.contains("(9) Tj"));
        assert!(!content.contains("(10) Tj"));
        assert!(!content.contains("214.00 400.00 m"));
        assert!(!content.contains("364.00 325.00 m"));
        assert!(!content.contains("664.00 175.00 m"));
    }

    #[test]
    fn pdf_step_badge_restores_opaque_alpha_at_end_of_stream() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.steps.push(StepBadgeItem {
            id: 1,
            number: 3,
            pos: (0.5, 0.5),
            color: ColorRgba::AMBER,
            radius_dip: 14.0,
            opacity: 0.4,
            ..Default::default()
        });

        let pdf = export_board_to_pdf(&doc, 1000.0, 500.0);
        let content = extract_pdf_content_stream(&pdf);
        let ga66 = content.find("/GA66 gs").expect("badge alpha state");
        let label_end = content.find("(3) Tj ET").expect("badge label");
        assert!(ga66 < label_end);
        assert!(!content[..label_end].contains("/GAFF gs"));
        assert!(content[label_end..].contains("/GAFF gs"));
        assert!(content.trim_end().ends_with("/GAFF gs"));
    }

    #[test]
    fn pdf_maps_font_families_bold_italic_and_backdrop_cards() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.texts.push(TextItem {
            id: 1,
            color: ColorRgba::CHALK_WHITE,
            pos: (0.1, 0.2),
            font_size_dip: 18.0,
            font_family: "Georgia".to_owned(),
            bold: true,
            italic: true,
            background_pill: true,
            markdown: "Serif Bold Italic".to_owned(),
            ..Default::default()
        });
        doc.texts.push(TextItem {
            id: 2,
            color: ColorRgba::INK_BLACK,
            pos: (0.1, 0.4),
            font_size_dip: 16.0,
            font_family: "Consolas".to_owned(),
            bold: false,
            italic: true,
            background_pill: false,
            markdown: "Mono Italic".to_owned(),
            ..Default::default()
        });
        let pdf = export_board_to_pdf(&doc, 960.0, 540.0);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/BaseFont /Times-BoldItalic"));
        assert!(text.contains("/BaseFont /Courier-Oblique"));
        assert!(text.contains("BT /F3BI 18.0 Tf"));
        assert!(text.contains("BT /F2I 16.0 Tf"));
        assert!(text.contains("0.043 0.067 0.125 rg\n"));
    }

    const DARK_GRID: &str = "0.220 0.260 0.340 RG 0.220 0.260 0.340 rg\n";
    const LIGHT_GRID: &str = "0.820 0.850 0.900 RG 0.780 0.810 0.860 rg\n";

    fn grid_pdf_for(mode: BoardMode, custom_board_color: ColorRgba) -> String {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 480, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.mode = mode;
        doc.custom_board_color = custom_board_color;
        doc.grid = GridStyle::Ruled;
        String::from_utf8_lossy(&export_board_to_pdf(&doc, 640.0, 480.0)).into_owned()
    }

    #[test]
    fn pdf_grid_uses_dark_color_for_dark_custom_board() {
        let pdf = grid_pdf_for(BoardMode::CustomColor, ColorRgba::new(20, 30, 40, 255));
        assert!(
            pdf.contains(DARK_GRID),
            "dark custom board should emit dark grid"
        );
        assert!(!pdf.contains(LIGHT_GRID));

        // Default custom board color (22, 48, 38, 255) is dark per renderer luminance threshold.
        let default_pdf = grid_pdf_for(BoardMode::CustomColor, ColorRgba::new(22, 48, 38, 255));
        assert!(default_pdf.contains(DARK_GRID));
        assert!(!default_pdf.contains(LIGHT_GRID));
    }

    #[test]
    fn pdf_grid_uses_light_color_for_light_custom_board() {
        let pdf = grid_pdf_for(BoardMode::CustomColor, ColorRgba::new(245, 240, 220, 255));
        assert!(
            pdf.contains(LIGHT_GRID),
            "light custom board should emit light grid"
        );
        assert!(!pdf.contains(DARK_GRID));
    }

    #[test]
    fn pdf_grid_preserves_blackboard_and_whiteboard_colors() {
        let blackboard = grid_pdf_for(BoardMode::Blackboard, ColorRgba::new(245, 240, 220, 255));
        assert!(blackboard.contains(DARK_GRID));
        assert!(!blackboard.contains(LIGHT_GRID));

        let whiteboard = grid_pdf_for(BoardMode::Whiteboard, ColorRgba::new(20, 30, 40, 255));
        assert!(whiteboard.contains(LIGHT_GRID));
        assert!(!whiteboard.contains(DARK_GRID));
    }

    #[test]
    fn pdf_step_badge_and_text_card_use_canonical_perceived_luma_threshold() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 480, 1.0).unwrap();
        let gray160 = ColorRgba::new(160, 160, 160, 255);
        let gray163 = ColorRgba::new(163, 163, 163, 255);

        let badge_pdf = |color: ColorRgba| -> String {
            let mut doc = BoardDocument::new(mon);
            doc.steps.push(StepBadgeItem {
                id: 1,
                number: 1,
                pos: (0.5, 0.5),
                color,
                ..Default::default()
            });
            String::from_utf8_lossy(&export_board_to_pdf(&doc, 640.0, 480.0)).into_owned()
        };
        // Gray 163 (>160) gets INK_BLACK digits; gray 160 (<=160) keeps CHALK_WHITE digits.
        let bright_step = badge_pdf(gray163);
        assert!(bright_step.contains("0.067 0.094 0.153 rg\nBT /F1 16.1 Tf"));
        assert!(!bright_step.contains("0.973 0.980 0.988 rg\nBT /F1 16.1 Tf"));
        let dark_step = badge_pdf(gray160);
        assert!(dark_step.contains("0.973 0.980 0.988 rg\nBT /F1 16.1 Tf"));
        assert!(!dark_step.contains("0.067 0.094 0.153 rg\nBT /F1 16.1 Tf"));

        let card_pdf = |color: ColorRgba| -> String {
            let mut doc = BoardDocument::new(mon);
            doc.texts.push(TextItem {
                id: 1,
                color,
                pos: (0.1, 0.2),
                font_size_dip: 18.0,
                background_pill: true,
                markdown: "Card".to_owned(),
                ..Default::default()
            });
            String::from_utf8_lossy(&export_board_to_pdf(&doc, 640.0, 480.0)).into_owned()
        };
        // Bright text (gray 163) gets the dark backdrop card; gray 160 gets the light one.
        let bright_card = card_pdf(gray163);
        assert!(bright_card.contains("0.043 0.067 0.125 rg\n"));
        assert!(!bright_card.contains("0.973 0.980 0.988 rg\n"));
        let dark_card = card_pdf(gray160);
        assert!(dark_card.contains("0.973 0.980 0.988 rg\n"));
        assert!(!dark_card.contains("0.043 0.067 0.125 rg\n"));
    }
}
