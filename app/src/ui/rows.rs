//! Text that goes on over several rows, for the fields that hold more than one line.
use std::ops::Range;

use gpui::{App, Pixels, Point, TextAlign, Window, WrappedLine, point, px};
use unicode_segmentation::*;

struct Row {
    /// What the row shows, counted from the start of the text.
    range: Range<usize>,
    line: usize,
    /// Where its line starts in the text, and how far into that line the row begins.
    line_at: usize,
    from: Pixels,
    /// It only ends because the field does. The text goes on in the next row.
    wraps: bool,
}

pub(super) struct Rows {
    lines: Vec<WrappedLine>,
    rows: Vec<Row>,
    high: Pixels,
}

impl Rows {
    pub fn new(lines: Vec<WrappedLine>, high: Pixels) -> Self {
        let (mut rows, mut line_at) = (Vec::new(), 0);
        for (n, line) in lines.iter().enumerate() {
            let mut start = (0, Pixels::ZERO);
            for turn in line.wrap_boundaries() {
                let glyph = &line.runs()[turn.run_ix].glyphs[turn.glyph_ix];
                rows.push(Row { range: line_at + start.0..line_at + glyph.index, line: n, line_at, from: start.1, wraps: true });
                start = (glyph.index, glyph.position.x);
            }
            rows.push(Row { range: line_at + start.0..line_at + line.len(), line: n, line_at, from: start.1, wraps: false });
            line_at += line.len() + 1;
        }
        Self { lines, rows, high }
    }

    pub fn height(&self) -> Pixels {
        self.high * self.rows.len().max(1) as f32
    }

    pub fn row_height(&self) -> Pixels {
        self.high
    }

    fn x(&self, row: &Row, index: usize) -> Pixels {
        self.lines[row.line].unwrapped_layout.x_for_index(index.clamp(row.range.start, row.range.end) - row.line_at) - row.from
    }

    /// The top left corner of the letter at `index`.
    pub fn place(&self, index: usize) -> Point<Pixels> {
        let n = self.rows.partition_point(|r| r.range.start <= index).saturating_sub(1);
        self.rows.get(n).map_or(Point::default(), |row| point(self.x(row, index), self.high * n as f32))
    }

    /// The letter closest to a place.
    pub fn index_at(&self, at: Point<Pixels>) -> usize {
        let n = (at.y / self.high).floor().max(0.) as usize;
        let Some(row) = self.rows.get(n.min(self.rows.len().saturating_sub(1))) else { return 0 };
        let line = &self.lines[row.line];
        let index = row.line_at + line.unwrapped_layout.closest_index_for_x(at.x.max(Pixels::ZERO) + row.from);
        if row.wraps && index >= row.range.end {
            // The place after the last letter of this row is the start of the next one.
            let last = line.text[..row.range.end - row.line_at].grapheme_indices(true).next_back();
            return last.map_or(row.range.start, |(i, _)| row.line_at + i).max(row.range.start);
        }
        index.clamp(row.range.start, row.range.end)
    }

    /// The part of each row that a selection covers: where it starts, and how wide it is.
    pub fn covered(&self, range: &Range<usize>) -> Vec<(Point<Pixels>, Pixels)> {
        let touched = self.rows.iter().enumerate().filter(|(_, r)| range.start <= r.range.end && range.end > r.range.start);
        let part = |(n, row): (usize, &Row)| {
            let (from, to) = (self.x(row, range.start), self.x(row, range.end));
            // A line break has no width of its own.
            let break_w = if range.end > row.range.end && !row.wraps { px(5.) } else { Pixels::ZERO };
            (point(from, self.high * n as f32), to - from + break_w)
        };
        touched.map(part).filter(|(_, w)| *w > Pixels::ZERO).collect()
    }

    pub fn paint(&self, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let mut seen = None;
        for (n, row) in self.rows.iter().enumerate() {
            if seen.replace(row.line) != Some(row.line) {
                let _ = self.lines[row.line].paint(at + point(Pixels::ZERO, self.high * n as f32), self.high, TextAlign::Left, None, window, cx);
            }
        }
    }
}
