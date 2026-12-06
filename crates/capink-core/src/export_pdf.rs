use crate::filter::pressure_radius_dip;
use crate::model::{BoardDocument, BoardMode, ColorRgba, ShapeKind};
use std::fmt::Write as _;

fn escape_pdf_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push('?'),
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

/// Exports a `BoardDocument` to a valid, self-contained vector PDF 1.4 byte buffer.
pub fn export_board_to_pdf(
    doc: &BoardDocument,
    page_width_pt: f32,
    page_height_pt: f32,
) -> Vec<u8> {
    let w = page_width_pt.max(72.0);
    let h = page_height_pt.max(72.0);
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
        BoardMode::Transparent | BoardMode::FrozenScreen => {}
    }

    stream.push_str("1 J 1 j\n");

    // Vector strokes
    for stroke in &doc.strokes {
        if stroke.points.is_empty() {
            continue;
        }
        push_rgb_stroke(&mut stream, stroke.color);
        if stroke.points.len() == 1 {
            let p = &stroke.points[0];
            let x = p.x * w;
            let y = h - (p.y * h);
            let width = (pressure_radius_dip(stroke.base_width_dip, p) * 2.0).max(0.5);
            let _ = writeln!(stream, "{width:.2} w {x:.2} {y:.2} m {x:.2} {y:.2} l S");
            continue;
        }
        for pair in stroke.points.windows(2) {
            let p0 = &pair[0];
            let p1 = &pair[1];
            let x0 = p0.x * w;
            let y0 = h - (p0.y * h);
            let x1 = p1.x * w;
            let y1 = h - (p1.y * h);
            let width = (pressure_radius_dip(stroke.base_width_dip, p1) * 2.0).max(0.5);
            let _ = writeln!(stream, "{width:.2} w {x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S");
        }
    }

    // Vector shapes
    for shape in &doc.shapes {
        push_rgb_stroke(&mut stream, shape.color);
        let _ = writeln!(stream, "{:.2} w", shape.width_dip.max(1.0));
        let x0 = shape.start.0 * w;
        let y0 = h - (shape.start.1 * h);
        let x1 = shape.end.0 * w;
        let y1 = h - (shape.end.1 * h);

        match shape.kind {
            ShapeKind::Line => {
                let _ = writeln!(stream, "{x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S");
            }
            ShapeKind::Arrow => {
                let _ = writeln!(stream, "{x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S");
                let dx = x1 - x0;
                let dy = y1 - y0;
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                let ux = dx / len;
                let uy = dy / len;
                let head = (shape.width_dip * 3.5).max(10.0);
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
                let _ = writeln!(stream, "{rx:.2} {ry:.2} {rw:.2} {rh:.2} re S");
            }
            ShapeKind::Ellipse => {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                let rx = (x1 - x0).abs() * 0.5;
                let ry = (y1 - y0).abs() * 0.5;
                let k = 0.552_284_8_f32;
                let kx = rx * k;
                let ky = ry * k;
                let _ = writeln!(
                    stream,
                    "{:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c S",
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
        }
    }

    // Text blocks
    for text in &doc.texts {
        push_rgb_fill(&mut stream, text.color);
        let base_x = text.pos.0 * w;
        let mut base_y = h - (text.pos.1 * h);
        let size = text.font_size_dip.max(8.0);
        for line in text.markdown.lines() {
            let escaped = escape_pdf_text(line);
            let _ = writeln!(
                stream,
                "BT /F1 {size:.1} Tf {base_x:.2} {base_y:.2} Td ({escaped}) Tj ET"
            );
            base_y -= size * 1.35;
        }
    }

    let content_bytes = stream.as_bytes();
    let mut pdf = Vec::with_capacity(content_bytes.len() + 1024);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(6);
    offsets.push(0); // obj 0 free

    // 1: Catalog
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // 2: Pages
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");

    // 3: Page
    offsets.push(pdf.len());
    let page_obj = format!(
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n"
    );
    pdf.extend_from_slice(page_obj.as_bytes());

    // 4: Font
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    // 5: Content stream
    offsets.push(pdf.len());
    let stream_header = format!("5 0 obj\n<< /Length {} >>\nstream\n", content_bytes.len());
    pdf.extend_from_slice(stream_header.as_bytes());
    pdf.extend_from_slice(content_bytes);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");

    // xref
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
        MonitorId, MonitorRect, PointSample, ShapeItem, Stroke, TextItem, ToolKind,
    };

    #[test]
    fn pdf_export_produces_valid_vector_pdf14() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.mode = BoardMode::Blackboard;
        doc.strokes.push(Stroke {
            id: 1,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: 4.0,
            points: vec![
                PointSample::new(0.1, 0.2, 0.6, 0),
                PointSample::new(0.8, 0.7, 0.9, 10_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
        });
        doc.shapes.push(ShapeItem {
            id: 2,
            kind: ShapeKind::Arrow,
            color: ColorRgba::CORAL_RED,
            width_dip: 3.0,
            start: (0.2, 0.8),
            end: (0.7, 0.3),
            filled: false,
        });
        doc.texts.push(TextItem {
            id: 3,
            color: ColorRgba::CHALK_WHITE,
            pos: (0.1, 0.1),
            font_size_dip: 16.0,
            markdown: "O(log n) lookup".to_owned(),
        });

        let pdf = export_board_to_pdf(&doc, 960.0, 540.0);
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Type /Catalog"));
        assert!(text.contains("xref\n0 6"));
        assert!(text.contains("O\\(log n\\) lookup"));
        assert!(text.trim_end().ends_with("%%EOF"));
    }
}
