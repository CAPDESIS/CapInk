//! Privacy Redact semantics shared by the PDF exporter and the renderers: a Redact hides what was
//! created before it and stays underneath what was created after it.
//!
//! "Before" is decided by item ids, which are allocated in creation order and survive save/load.
//! `created_at_us` comes from a per-boot clock, so it cannot order items across sessions; it is
//! only read to treat boards saved without it (`0`) as older than every Redact.
//!
//! Painting a Redact on top is enough on screen and in raster exports. A vector export keeps the
//! bytes of whatever is underneath, so [`censor`] also takes the covered content out.

use std::borrow::Cow;

use crate::filter::pressure_radius_dip;
use crate::model::{
    BoardDocument, FontGenericCategory, MarkdownLine, PointSample, ShapeItem, ShapeKind,
    StrokeStyleKind, TextItem, ToolKind, classify_font_family, parse_markdown_lines,
};

/// Creation-order key of an item.
#[inline]
pub fn paint_key(id: u64, created_at_us: u64) -> u64 {
    if created_at_us == 0 { 0 } else { id }
}

/// Whether `shape` is a Redact block that actually paints.
pub fn is_active_redact(shape: &ShapeItem) -> bool {
    shape.kind == ShapeKind::Redact
        && shape.opacity.is_finite()
        && shape.opacity > 0.01
        && shape.width_dip.is_finite()
        && shape.start.0.is_finite()
        && shape.start.1.is_finite()
        && shape.end.0.is_finite()
        && shape.end.1.is_finite()
}

/// One slice of the paint order: the items created after the previous Redact and before
/// [`Self::redact`].
#[derive(Debug, Clone, Copy)]
pub struct PaintLayer<'a> {
    after: Option<(u64, usize)>,
    index: usize,
    /// Redact to paint over this slice; `None` for the newest slice.
    pub redact: Option<&'a ShapeItem>,
}

impl PaintLayer<'_> {
    /// Whether the item belongs to this slice.
    #[inline]
    pub fn holds(&self, id: u64, created_at_us: u64) -> bool {
        let key = paint_key(id, created_at_us);
        self.after.is_none_or(|(prev, _)| key > prev) && self.redact.is_none_or(|r| key <= r.id)
    }

    /// Whether nothing was redacted after this slice (live previews belong here).
    #[inline]
    pub fn is_newest(&self) -> bool {
        self.redact.is_none()
    }
}

fn layer_after(shapes: &[ShapeItem], after: Option<(u64, usize)>) -> PaintLayer<'_> {
    let next = shapes
        .iter()
        .enumerate()
        .filter(|(i, s)| is_active_redact(s) && after.is_none_or(|prev| (s.id, *i) > prev))
        .min_by_key(|(i, s)| (s.id, *i));
    PaintLayer {
        after,
        index: next.map_or(0, |(i, _)| i),
        redact: next.map(|(_, s)| s),
    }
}

/// Slices of the paint order from oldest to newest. Without Redacts there is a single slice that
/// holds everything. Allocation free, so renderers can call it for every tile.
pub fn paint_layers(shapes: &[ShapeItem]) -> impl Iterator<Item = PaintLayer<'_>> {
    std::iter::successors(Some(layer_after(shapes, None)), move |layer| {
        layer
            .redact
            .map(|r| layer_after(shapes, Some((r.id, layer.index))))
    })
}

/// Whether some fading annotation is older than a Redact, and therefore must be painted under it.
pub fn redact_hides_fading(doc: &BoardDocument) -> bool {
    let Some(newest) = doc
        .shapes
        .iter()
        .filter(|s| is_active_redact(s))
        .map(|s| s.id)
        .max()
    else {
        return false;
    };
    let older = |id, at| paint_key(id, at) <= newest;
    doc.strokes
        .iter()
        .any(|s| s.fading && older(s.id, s.created_at_us))
        || doc
            .shapes
            .iter()
            .any(|s| s.fading && s.kind != ShapeKind::Redact && older(s.id, s.created_at_us))
        || doc
            .texts
            .iter()
            .any(|t| t.fading && older(t.id, t.created_at_us))
        || doc
            .steps
            .iter()
            .any(|s| s.fading && older(s.id, s.created_at_us))
}

/// Axis-aligned area in normalized monitor coordinates.
#[derive(Debug, Clone, Copy)]
struct Zone {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl Zone {
    fn spanning(a: (f32, f32), b: (f32, f32)) -> Self {
        Self {
            x0: a.0.min(b.0),
            y0: a.1.min(b.1),
            x1: a.0.max(b.0),
            y1: a.1.max(b.1),
        }
    }

    fn grown(self, (px, py): (f32, f32)) -> Self {
        Self {
            x0: self.x0 - px,
            y0: self.y0 - py,
            x1: self.x1 + px,
            y1: self.y1 + py,
        }
    }

    fn has_area(&self) -> bool {
        self.x1 > self.x0 && self.y1 > self.y0
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }

    fn overlaps(&self, o: &Zone) -> bool {
        self.x0 < o.x1 && self.x1 > o.x0 && self.y0 < o.y1 && self.y1 > o.y0
    }

    /// Whether this area reaches the ellipse centered at `c` with radii `r`.
    fn reaches_ellipse(&self, c: (f32, f32), r: (f32, f32)) -> bool {
        let dx = (c.0.clamp(self.x0, self.x1) - c.0) / r.0;
        let dy = (c.1.clamp(self.y0, self.y1) - c.1) / r.1;
        dx * dx + dy * dy <= 1.0
    }

    /// Parameter range of the segment `a..b` that lies inside (Liang-Barsky).
    fn segment(&self, a: &PointSample, b: &PointSample) -> Option<(f32, f32)> {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
        for (p, q) in [
            (-dx, a.x - self.x0),
            (dx, self.x1 - a.x),
            (-dy, a.y - self.y0),
            (dy, self.y1 - a.y),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
            } else if p < 0.0 {
                t0 = t0.max(q / p);
            } else {
                t1 = t1.min(q / p);
            }
        }
        (t0 <= t1).then_some((t0, t1))
    }

    /// What is left of this area once `hole` is taken out (up to four pieces).
    fn minus(self, hole: &Zone) -> Vec<Zone> {
        if !self.overlaps(hole) {
            return vec![self];
        }
        let (mid_x0, mid_x1) = (self.x0.max(hole.x0), self.x1.min(hole.x1));
        [
            Zone {
                x1: hole.x0,
                ..self
            },
            Zone {
                x0: hole.x1,
                ..self
            },
            Zone {
                x0: mid_x0,
                x1: mid_x1,
                y1: hole.y0,
                ..self
            },
            Zone {
                x0: mid_x0,
                x1: mid_x1,
                y0: hole.y1,
                ..self
            },
        ]
        .into_iter()
        .filter(Zone::has_area)
        .collect()
    }
}

/// Parts of the polyline outside `zone`, or `None` when it never enters it.
fn outside(points: &[PointSample], zone: &Zone) -> Option<Vec<Vec<PointSample>>> {
    if let [only] = points {
        return zone.contains(only.x, only.y).then(Vec::new);
    }
    let mut hit = false;
    let mut parts = Vec::new();
    let mut current: Vec<PointSample> = Vec::new();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let Some((t0, t1)) = zone.segment(&a, &b) else {
            if current.is_empty() {
                current.push(a);
            }
            current.push(b);
            continue;
        };
        hit = true;
        let at = |t: f32| PointSample {
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
            ..b
        };
        if t0 > 0.0 {
            if current.is_empty() {
                current.push(a);
            }
            current.push(at(t0));
        }
        if !current.is_empty() {
            parts.push(std::mem::take(&mut current));
        }
        if t1 < 1.0 {
            current.extend([at(t1), b]);
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    hit.then_some(parts)
}

/// Applies every zone to the polyline; `None` when none of them touches it.
fn cut(points: &[PointSample], zones: &[Zone]) -> Option<Vec<Vec<PointSample>>> {
    let mut parts = vec![points.to_vec()];
    let mut touched = false;
    for zone in zones {
        parts = parts
            .into_iter()
            .flat_map(|part| match outside(&part, zone) {
                Some(left) => {
                    touched = true;
                    left
                }
                None => vec![part],
            })
            .collect();
    }
    touched.then_some(parts)
}

/// Page and monitor sizes. Widths and font sizes are DIPs on screen and points on the page, so a
/// length is largest, in normalized units, over the smaller of the two.
#[derive(Debug, Clone, Copy)]
struct View {
    page: (f32, f32),
    monitor: (f32, f32),
    /// Physical pixels per DIP on each axis.
    px_per_dip: (f32, f32),
    /// Scale the CPU renderer applies to font sizes.
    dpi: f32,
}

impl View {
    fn pad(&self, len: f32) -> (f32, f32) {
        (
            len / self.page.0.min(self.monitor.0),
            len / self.page.1.min(self.monitor.1),
        )
    }
}

fn grown(zones: &[Zone], pad: (f32, f32)) -> Vec<Zone> {
    zones.iter().map(|z| z.grown(pad)).collect()
}

fn censor_stroke(
    view: View,
    stroke: &crate::model::Stroke,
    zones: &[Zone],
) -> Vec<crate::model::Stroke> {
    if !stroke.base_width_dip.is_finite()
        || stroke
            .points
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return vec![stroke.clone()]; // the exporter never draws it
    }
    let base = stroke.base_width_dip.clamp(0.5, 1024.0);
    let half = if stroke.tool == ToolKind::Highlighter || stroke.style != StrokeStyleKind::Solid {
        base * 0.5
    } else {
        stroke
            .points
            .iter()
            .map(|p| pressure_radius_dip(base, p))
            .fold(0.25, f32::max)
    };
    let Some(parts) = cut(&stroke.points, &grown(zones, view.pad(half))) else {
        return vec![stroke.clone()];
    };
    let mut empty = stroke.clone();
    empty.points = Vec::new();
    empty.chunks = Vec::new();
    parts
        .into_iter()
        .map(|points| {
            let mut piece = empty.clone();
            piece.points = points;
            piece.recompute_bounds();
            piece
        })
        .collect()
}

fn piece(shape: &ShapeItem, kind: ShapeKind, start: (f32, f32), end: (f32, f32)) -> ShapeItem {
    let mut out = shape.clone();
    out.kind = kind;
    out.start = start;
    out.end = end;
    out.recompute_bounds();
    out
}

fn censor_shape(view: View, shape: &ShapeItem, zones: &[Zone]) -> Vec<ShapeItem> {
    let (a, b) = (shape.start, shape.end);
    if zones.is_empty()
        || shape.kind == ShapeKind::Redact
        || !shape.width_dip.is_finite()
        || ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite())
    {
        return vec![shape.clone()];
    }
    let width = shape.width_dip.clamp(1.0, 1024.0);
    let pad = view.pad(width * 0.5);
    let inked = grown(zones, pad);
    let point = |p: (f32, f32)| PointSample::new(p.0, p.1, 0.5, 0);
    let line = |part: &[PointSample], kind| {
        let (first, last) = (part[0], part[part.len() - 1]);
        piece(shape, kind, (first.x, first.y), (last.x, last.y))
    };
    match shape.kind {
        ShapeKind::Line | ShapeKind::Arrow => {
            let head = view.pad((width * 3.5).max(12.0) + width * 0.5);
            let head_covered = shape.kind == ShapeKind::Arrow
                && zones.iter().any(|z| z.grown(head).contains(b.0, b.1));
            let shaft = [point(a), point(b)];
            let parts = cut(&shaft, &inked);
            if parts.is_none() && !head_covered {
                return vec![shape.clone()];
            }
            parts
                .unwrap_or_else(|| vec![shaft.to_vec()])
                .iter()
                .map(|part| {
                    let tip = part[part.len() - 1];
                    let keeps_head =
                        shape.kind == ShapeKind::Arrow && !head_covered && (tip.x, tip.y) == b;
                    line(
                        part,
                        if keeps_head {
                            ShapeKind::Arrow
                        } else {
                            ShapeKind::Line
                        },
                    )
                })
                .collect()
        }
        ShapeKind::Rect if shape.filled => {
            let mut left = vec![Zone::spanning(a, b)];
            for hole in &inked {
                left = left.into_iter().flat_map(|z| z.minus(hole)).collect();
            }
            left.iter()
                .map(|z| piece(shape, ShapeKind::Rect, (z.x0, z.y0), (z.x1, z.y1)))
                .collect()
        }
        ShapeKind::Rect => {
            let z = Zone::spanning(a, b);
            let corners = [(z.x0, z.y0), (z.x1, z.y0), (z.x1, z.y1), (z.x0, z.y1)];
            let mut touched = false;
            let mut lines = Vec::new();
            for i in 0..4 {
                let edge = [point(corners[i]), point(corners[(i + 1) % 4])];
                let parts = cut(&edge, &inked);
                touched |= parts.is_some();
                lines.extend(
                    parts
                        .unwrap_or_else(|| vec![edge.to_vec()])
                        .iter()
                        .map(|part| line(part, ShapeKind::Line)),
                );
            }
            if touched { lines } else { vec![shape.clone()] }
        }
        ShapeKind::Ellipse => {
            let c = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
            let r = ((b.0 - a.0).abs() * 0.5, (b.1 - a.1).abs() * 0.5);
            let outer = (r.0 + pad.0, r.1 + pad.1);
            let inner = (r.0 - pad.0, r.1 - pad.1);
            let inside_ring = |x: f32, y: f32| {
                let (dx, dy) = ((x - c.0) / inner.0, (y - c.1) / inner.1);
                dx * dx + dy * dy < 1.0
            };
            let covered = zones.iter().any(|z| {
                let clear_of_ring = !shape.filled
                    && inner.0 > 0.0
                    && inner.1 > 0.0
                    && inside_ring(z.x0, z.y0)
                    && inside_ring(z.x1, z.y0)
                    && inside_ring(z.x0, z.y1)
                    && inside_ring(z.x1, z.y1);
                z.reaches_ellipse(c, outer) && !clear_of_ring
            });
            if covered {
                Vec::new()
            } else {
                vec![shape.clone()]
            }
        }
        ShapeKind::Redact => vec![shape.clone()],
    }
}

/// Upper bound of a glyph advance in em, for the PDF base-14 fonts and the usual screen fonts.
fn advance_em(ch: char, mono: bool) -> f32 {
    let latin = ch.is_ascii() || ('\u{C0}'..='\u{FF}').contains(&ch);
    match ch {
        _ if !latin => 1.1,
        _ if mono => 0.66,
        'i' | 'j' | 'l' | 'I' | ' ' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.45,
        'f' | 't' | 'r' | '(' | ')' | '[' | ']' => 0.5,
        'M' | 'W' | 'm' | 'w' | '@' | '%' => 1.1,
        c if c.is_lowercase() || c.is_ascii_digit() => 0.68,
        _ => 0.88,
    }
}

/// Blanks every Markdown line whose area, on screen or on the page, reaches a Redact. The line
/// keeps its kind so the rest of the block does not move.
fn censor_text(view: View, text: &TextItem, zones: &[Zone]) -> TextItem {
    let mut out = text.clone();
    let (x, y) = text.pos;
    if zones.is_empty() || !x.is_finite() || !y.is_finite() || !text.font_size_dip.is_finite() {
        return out;
    }
    let size = text.font_size_dip.clamp(8.0, 1024.0);
    let category = classify_font_family(&text.font_family);
    let mono = category == FontGenericCategory::Monospace;
    let spread = if category == FontGenericCategory::Handwritten {
        1.25
    } else {
        1.0
    };
    let (page_w, page_h) = view.page;
    let (mon_w, mon_h) = view.monitor;
    // The CPU renderer draws a 5x7 bitmap font and never wraps: each glyph advances 6 cells and
    // each line 9, a cell being a whole number of physical pixels.
    let cell_px = |dip: f32| (dip * view.dpi / 7.0).round().clamp(1.0, 64.0);
    let bold_px = if text.bold {
        (cell_px(size) * 0.5).floor()
    } else {
        0.0
    };
    let wrap_at = (mon_w - x * mon_w).max(200.0);

    // Baseline on the page (top-down), as the PDF exporter lays it out.
    let mut baseline = page_h - (page_h - y * page_h - size * 0.8).max(size * 0.5);
    // Earliest and latest screen position of the next line: renderers differ in line height and
    // Direct2D wraps long lines.
    let (mut early, mut late) = (y * mon_h, y * mon_h);
    let mut in_code = false;

    let parsed = parse_markdown_lines(&text.markdown);
    let mut lines = parsed.lines.iter();
    let mut kept = Vec::new();
    for raw in text.markdown.lines() {
        if raw.trim_start().starts_with("```") {
            kept.push(raw.to_owned());
            continue;
        }
        let Some(line) = lines.next() else {
            break;
        };
        // `cpu_size` follows the CPU renderer: smaller heading scales than the page, and code at
        // the body size.
        let (content, bullet, line_size, cpu_size, code, blank) = match line {
            MarkdownLine::Heading { level, text } => {
                let scale = match level {
                    1 => 1.45,
                    2 => 1.25,
                    _ => 1.12,
                };
                let cpu_scale = match level {
                    1 => 1.35,
                    2 => 1.2,
                    _ => 1.1,
                };
                let marks = "#".repeat(usize::from(*level));
                (
                    text,
                    "",
                    (size * scale).max(10.0),
                    size * cpu_scale,
                    false,
                    format!("{marks} "),
                )
            }
            MarkdownLine::Bullet { text } => {
                (text, "\u{2022} ", size, size, false, "- ".to_owned())
            }
            MarkdownLine::CodeLine { text } => {
                (text, "", (size * 0.92).max(8.0), size, true, String::new())
            }
            MarkdownLine::Paragraph { text } => (text, "", size, size, false, String::new()),
        };
        if code && !in_code {
            late += 18.0; // card padding and gap on screen
        }
        in_code = code;

        let em: f32 = bullet
            .chars()
            .chain(content.chars())
            .map(|c| advance_em(c, mono || code))
            .sum();
        let width = em * spread * line_size;
        let cell = cell_px(cpu_size);
        let indent = if bullet.is_empty() { 0.0 } else { 10.0 };
        let cpu_cells = content.chars().count() as f32 * 6.0 + indent;
        let cpu_width = (cpu_cells * cell + if code { 0.0 } else { bold_px }) / view.px_per_dip.0;
        let cpu_step = 9.0 * cell / view.px_per_dip.1;
        let rows = (width / wrap_at).ceil().clamp(1.0, 1024.0);
        let tall = rows * line_size * 1.5;
        let area = Zone {
            x0: x,
            y0: ((baseline - line_size * 0.95) / page_h).min(early / mon_h),
            x1: x + (width / page_w).max((width + 10.0).max(cpu_width) / mon_w),
            y1: ((baseline + line_size * 0.35) / page_h).max((late + tall) / mon_h),
        };
        let covered = !content.is_empty() && zones.iter().any(|z| z.overlaps(&area));
        kept.push(if covered { blank } else { raw.to_owned() });

        baseline += line_size * 1.35;
        early += cpu_step.min(if content.is_empty() {
            size * 0.9
        } else {
            line_size * 1.1
        });
        late += cpu_step.max(tall + 2.0);
    }
    out.markdown = kept.join("\n");
    out
}

/// Copy of `doc` without the content each Redact covers, for exports whose bytes must not keep it.
/// `page_w`/`page_h` are the export page size in points.
pub(crate) fn censor(doc: &BoardDocument, page_w: f32, page_h: f32) -> Cow<'_, BoardDocument> {
    let redacts: Vec<(u64, Zone)> = doc
        .shapes
        .iter()
        .filter(|s| is_active_redact(s))
        .map(|s| (s.id, Zone::spanning(s.start, s.end)))
        .filter(|(_, zone)| zone.has_area())
        .collect();
    if redacts.is_empty() {
        return Cow::Borrowed(doc);
    }
    let mon = doc.monitor;
    let monitor = ((mon.width as f32).max(1.0), (mon.height as f32).max(1.0));
    let view = View {
        page: (page_w, page_h),
        monitor,
        px_per_dip: (
            mon.physical_width() as f32 / monitor.0,
            mon.physical_height() as f32 / monitor.1,
        ),
        dpi: if mon.dpi_scale.is_finite() {
            mon.dpi_scale.clamp(0.5, 8.0)
        } else {
            1.0
        },
    };
    // Redacts created after the item, the only ones that apply to it.
    let over = |id: u64, at: u64| -> Vec<Zone> {
        let key = paint_key(id, at);
        redacts
            .iter()
            .filter(|(redact_id, _)| key <= *redact_id)
            .map(|(_, zone)| *zone)
            .collect()
    };

    let mut out = doc.clone();
    out.strokes = doc
        .strokes
        .iter()
        .flat_map(|s| censor_stroke(view, s, &over(s.id, s.created_at_us)))
        .collect();
    out.shapes = doc
        .shapes
        .iter()
        .flat_map(|s| censor_shape(view, s, &over(s.id, s.created_at_us)))
        .collect();
    out.texts = doc
        .texts
        .iter()
        .map(|t| censor_text(view, t, &over(t.id, t.created_at_us)))
        .collect();
    out.steps.retain(|s| {
        if !s.radius_dip.is_finite() {
            return true;
        }
        let r = view.pad(s.radius_dip.clamp(6.0, 1024.0));
        !over(s.id, s.created_at_us)
            .iter()
            .any(|z| z.reaches_ellipse(s.pos, r))
    });
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MonitorId, MonitorRect, Stroke};

    #[test]
    fn redact_reports_only_fading_ink_older_than_it() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 100, 100, 1.0).unwrap();
        let mut doc = BoardDocument::new(mon);
        doc.strokes.push(Stroke {
            id: 3,
            fading: true,
            created_at_us: 3_000,
            ..Default::default()
        });
        assert!(!redact_hides_fading(&doc), "no Redact");
        doc.shapes.push(ShapeItem {
            id: 2,
            kind: ShapeKind::Redact,
            ..Default::default()
        });
        assert!(!redact_hides_fading(&doc), "fading ink is newer");
        doc.shapes[0].id = 4;
        assert!(redact_hides_fading(&doc));
    }

    #[test]
    fn redact_layers_visit_blocks_in_creation_order_even_with_equal_ids() {
        let block = |id| ShapeItem {
            id,
            kind: ShapeKind::Redact,
            ..Default::default()
        };
        let shapes = [block(7), block(2), block(7)];
        let order: Vec<Option<u64>> = paint_layers(&shapes)
            .map(|layer| layer.redact.map(|r| r.id))
            .collect();
        assert_eq!(order, [Some(2), Some(7), Some(7), None]);
    }
}
