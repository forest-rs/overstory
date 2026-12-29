// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Host queries against the focused editor's already shaped document.

use core::ops::Range;

use kurbo::{Point, Rect, Vec2};
use parley::{Affinity, Cluster, Cursor, LineMetrics};

use super::SLOT_TEXT_INPUT_TEXT;
use super::editor::rect_from_bounding_box;
use crate::text::parley_scalar;
use crate::{ElementId, Ui};

impl Ui {
    /// Returns the covered UTF-8 byte range and the first contiguous rectangle
    /// for that range in logical UI coordinates.
    ///
    /// Use the focused [document](Self::text_input_document_snapshot), including
    /// preedit. The rectangle follows horizontal scrolling and is unclipped.
    /// An empty range asks for an insertion point. Otherwise coverage stops at
    /// a direction change, a visual discontinuity or an incomplete cluster.
    /// Returns `None` without an editable layout, for invalid ranges, or when
    /// the range starts inside a cluster or covers no complete cluster.
    #[must_use]
    pub fn text_input_first_rect(&self, range: Range<usize>) -> Option<(Range<usize>, Rect)> {
        let (input, widget) = self.focused_editable_text_input()?;
        let editor = &widget.edit.editor;
        editor.raw_text().get(range.clone())?;
        let layout = editor.try_layout()?;
        if range.is_empty() && editor.raw_selection().text_range() == range {
            return Some((range, self.text_input_status().cursor_area?));
        }
        let origin = self.text_input_origin(input)?;
        if range.is_empty() {
            let cursor = Cursor::from_byte_index(layout, range.start, Affinity::Downstream);
            (cursor.index() == range.start).then_some(())?;
            let rect = rect_from_bounding_box(cursor.geometry(layout, 0.));
            return Some((range, rect + origin));
        }

        let mut cluster = Cluster::from_byte_index(layout, range.start)?;
        let mut actual = cluster.text_range();
        if actual.start != range.start || actual.end > range.end {
            return None;
        }
        let rtl = cluster.is_rtl();
        let mut left = cluster.visual_offset()?;
        let mut right = left + cluster.advance();
        // Walk visual neighbors in logical order. Font fallback can split one
        // span into several runs. Never bridge an unselected bidi interval.
        while actual.end < range.end {
            let Some(next) = (if rtl {
                cluster.previous_visual()
            } else {
                cluster.next_visual()
            }) else {
                break;
            };
            let bytes = next.text_range();
            if next.path().line_index() != cluster.path().line_index()
                || next.is_rtl() != rtl
                || bytes.start != actual.end
                || bytes.end > range.end
            {
                break;
            }
            if rtl {
                left -= next.advance();
            } else {
                right += next.advance();
            }
            actual.end = bytes.end;
            cluster = next;
        }
        let (top, bottom) = line_bounds(cluster.line().metrics());
        let rect = Rect::new(left.into(), top, right.into(), bottom);
        Some((actual, rect + origin))
    }

    /// Returns the UTF-8 byte offset of the cluster under a logical UI point
    /// in the focused editable document, including preedit. Returns `None`
    /// outside the field or line, over a placeholder or beyond the text. Unlike
    /// pointer selection, this never snaps to a nearby insertion point.
    #[must_use]
    pub fn text_input_offset_at_point(&self, point: Point) -> Option<usize> {
        let (input, widget) = self.focused_editable_text_input()?;
        if !self.effective_bounds(input).contains(point) {
            return None;
        }
        let local = point - self.text_input_origin(input)?;
        let layout = widget.edit.editor.try_layout()?;
        let (cluster, _) =
            Cluster::from_point_exact(layout, parley_scalar(local.x), parley_scalar(local.y))?;
        // Parley clamps out-of-line y coordinates even for exact hits.
        let (top, bottom) = line_bounds(cluster.line().metrics());
        (local.y >= top && local.y < bottom && cluster.advance() > 0.)
            .then(|| cluster.text_range().start)
    }

    fn text_input_origin(&self, input: ElementId) -> Option<Vec2> {
        let part = self.slot(input, SLOT_TEXT_INPUT_TEXT)?;
        Some(self.effective_bounds(part).origin().to_vec2() + self.content_offset(part))
    }
}

// Use the same vertical extent as Parley's cursor and selection geometry.
fn line_bounds(metrics: &LineMetrics) -> (f64, f64) {
    (
        metrics
            .block_min_coord
            .min(metrics.content_block_min_coord)
            .into(),
        metrics
            .block_max_coord
            .max(metrics.content_block_max_coord)
            .into(),
    )
}
