use super::*;
use crate::flow::{Flow, Line, Selection};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct PageStyle {
    palette: Palette,
    width: Pixels,
    height: Pixels,
    font: Font,
    size: i32,
    selection: Option<Selection>,
    marks: Arc<Vec<SavedAnnotation>>,
    hits: Arc<Vec<Passage>>,
}

impl PageStyle {
    fn line(&self, row_data: Option<&Line>) -> Div {
        let mut row = row().w_full().h(self.height).flex_none().justify_center();
        let Some(line) = row_data else { return row };
        let p = self.palette;
        let mut text = StyledText::new(line.text.clone());
        let selection = self.selection.and_then(|s| s.in_line(line));
        let mut spans = Vec::new();
        for a in self
            .marks
            .iter()
            .take_while(|a| a.entry.range.start.part <= line.at.part)
        {
            if let Some(bytes) = Selection::from_span(a.entry.range).in_line(line) {
                spans.push((
                    bytes,
                    if a.entry.note.is_empty() {
                        1
                    } else if a.entry.underline {
                        3
                    } else {
                        2
                    },
                ));
            }
        }
        for hit in self
            .hits
            .iter()
            .take_while(|h| h.range.start.part <= line.at.part)
        {
            if let Some(bytes) = Selection::from_span(hit.range).in_line(line) {
                spans.push((bytes, 4));
            }
        }
        if let Some(range) = selection {
            spans.push((range, 8));
        }
        if !spans.is_empty() {
            // Ranges may overlap. GPUI expects ordered, non-overlapping byte runs.
            let mut edges: Vec<_> = spans.iter().flat_map(|(r, _)| [r.start, r.end]).collect();
            edges.sort_unstable();
            edges.dedup();
            let runs = edges.windows(2).filter_map(|edge| {
                let bits = spans
                    .iter()
                    .filter(|(r, _)| r.contains(&edge[0]))
                    .fold(0, |v, (_, flag)| v | flag);
                if bits == 0 {
                    return None;
                }
                let dark = p.window == NIGHT.window;
                let bg = if bits & 8 != 0 {
                    Some(p.active)
                } else if bits & 4 != 0 {
                    Some(if dark { 0x6a5125 } else { 0xffe498 })
                } else if bits & 2 != 0 {
                    Some(if dark { 0x283e50 } else { 0xdceefa })
                } else {
                    None
                };
                Some((
                    edge[0]..edge[1],
                    HighlightStyle {
                        background_color: bg.map(|c| rgb(c).into()),
                        underline: (bits & 1 != 0).then_some(UnderlineStyle {
                            thickness: px(1.6),
                            color: Some(rgb(if dark { 0xf6c26b } else { 0xc88418 }).into()),
                            wavy: false,
                        }),
                        ..Default::default()
                    },
                ))
            });
            text = text.with_highlights(runs);
        }
        row = row.child(
            div()
                .w(self.width)
                .pl(line.indent)
                .font(self.font.clone())
                .text_color(rgb(if line.heading { p.ink } else { p.body }))
                .whitespace_nowrap()
                .text_size(line.font_size(self.size))
                .when(line.heading, |d| d.font_weight(FontWeight::SEMIBOLD))
                .line_height(self.height)
                .cursor(CursorStyle::IBeam)
                .child(text),
        );
        row
    }
}

impl Reader {
    pub(super) fn text_pages(
        &self,
        flow: &Flow,
        r: &Reading,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let style = PageStyle {
            palette: p,
            width: flow.width,
            height: flow.line_height,
            font: flow.font.clone(),
            size: self.appearance.font,
            selection: flow.selected(),
            marks: r.annotations.clone(),
            hits: if self.panel_visible() && self.tools.pane == Pane::Find {
                self.tools.hits.clone()
            } else {
                Arc::default()
            },
        };
        let lines = flow.rows.clone();
        let current = style.clone();
        let paged = self.appearance.turn != Turn::Scroll;
        let list = uniform_list("reading-lines", flow.row_count(), move |visible, _, _| {
            visible.map(|i| current.line(lines.get(i))).collect()
        })
        .size_full()
        .track_scroll(&flow.handle)
        .when(paged, |d| {
            d.overflow_y_hidden()
                .on_scroll(cx.listener(Self::wheel_page))
        });
        let mut pages = div().relative().size_full().overflow_hidden();
        let t = self.motion.shift;
        if t != 0.
            && let Some((old, offset)) = &flow.outgoing
        {
            let rect = flow.scroll().bounds();
            let vertical = self.appearance.turn == Turn::Vertical;
            let width = if vertical { px(0.) } else { rect.size.width };
            let height = if vertical { rect.size.height } else { px(0.) };
            let first = (-*offset / flow.line_height).floor() as usize;
            let visible = (rect.size.height / flow.line_height).ceil() as usize;
            let prior = t - t.signum();
            pages = pages
                .child(
                    col()
                        .absolute()
                        .size_full()
                        .left(width * prior)
                        .top(height * prior)
                        .children(
                            old.iter()
                                .skip(first)
                                .take(visible)
                                .map(|l| style.line(Some(l))),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .top(height * t)
                        .left(width * t)
                        .bg(rgb(p.paper))
                        .child(list),
                );
        } else {
            pages = pages.child(list);
        }
        pages
    }

    fn wheel_page(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        if e.modifiers.control || e.modifiers.platform || self.busy {
            return;
        }
        cx.stop_propagation();
        let now = Instant::now();
        let delta = e.delta.pixel_delta(px(36.));
        let n = if delta.x.abs() > delta.y.abs() {
            delta.x
        } else {
            delta.y
        };
        if n == px(0.) {
            return;
        }
        let t = &mut self.tools;
        let new_gesture = t
            .last_gesture
            .is_none_or(|last| now.duration_since(last) > Duration::from_millis(160))
            || matches!(e.touch_phase, TouchPhase::Started);
        t.last_gesture = Some(now);
        if new_gesture || t.wheel.signum() != f32::from(n).signum() {
            t.wheel = 0.;
        }
        if !new_gesture
            && t.last_turn
                .is_some_and(|last| now.duration_since(last) < Duration::from_millis(340))
        {
            return;
        }
        t.wheel += f32::from(n);
        if t.wheel.abs() >= 48. || matches!(e.delta, ScrollDelta::Lines(_)) {
            t.last_turn = Some(now);
            t.wheel = 0.;
            self.perform(
                if n < px(0.) {
                    Action::Next
                } else {
                    Action::Prev
                },
                w,
                cx,
            );
        }
    }
}
