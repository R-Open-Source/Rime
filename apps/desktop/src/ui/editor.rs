use super::*;
use crate::search::LineGeometry;

impl Reader {
    pub(super) fn note_input(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let field = &self.tools.draft;
        let text = field.value.clone();
        let cursor = field.cursor;
        let selected = field.selection();
        let composing = field.composition.clone();
        let geometry = field.lines.clone();
        let offset = field.offset.clone();
        let focus = self.focus.clone();
        let owner = cx.entity();
        let height = (self.viewport.height * 0.22).clamp(px(82.), px(166.));
        div()
            .id("annotation-editor")
            .relative()
            .h(height)
            .w_full()
            .flex_none()
            .p_2()
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(p.accent))
            .bg(rgb(p.paper))
            .cursor(CursorStyle::IBeam)
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    let f = &mut s.tools.draft;
                    if !f.composing() {
                        f.note_select(e.position, e.modifiers.shift);
                        f.dragging = true;
                    }
                    w.focus(&s.focus, cx);
                    w.notify_text_selection_changed(&s.focus);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if e.dragging() && s.tools.draft.dragging {
                    s.tools.draft.note_select(e.position, true);
                    w.notify_text_selection_changed(&s.focus);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.tools.draft.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.tools.draft.dragging = false),
            )
            .when(text.is_empty(), |d| {
                d.child(label("写下想法…", 14., p.faint))
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(bounds, owner), cx);
                        let line_height = px(21.);
                        let visible = (bounds.size.height / line_height).floor().max(1.) as usize;
                        let mut wrap = cx
                            .text_system()
                            .line_wrapper(w.text_style().font(), px(14.));
                        let mut spans = Vec::new();
                        let mut base = 0;
                        for part in text.split('\n') {
                            let fragments = [LineFragment::text(part)];
                            let mut start = 0;
                            for i in wrap
                                .wrap_line(
                                    &fragments,
                                    bounds.size.width - px(2.),
                                    IndentAdjustment::NoIndent,
                                )
                                .map(|b| b.ix)
                                .chain(std::iter::once(part.len()))
                            {
                                spans.push(base + start..base + i);
                                start = i;
                            }
                            base += part.len() + 1;
                        }
                        let at = spans
                            .partition_point(|range| range.start <= cursor)
                            .saturating_sub(1);
                        let first = offset
                            .get()
                            .min(at)
                            .max((at + 1).saturating_sub(visible))
                            .min(spans.len().saturating_sub(visible));
                        offset.set(first);
                        let mut lines = geometry.borrow_mut();
                        lines.clear();
                        for (i, range) in spans.iter().enumerate().skip(first).take(visible) {
                            let value = &text[range.clone()];
                            let mut run = w.text_style().to_run(value.len());
                            run.color = rgb(p.ink).into();
                            let line = w.text_system().shape_line(
                                value.to_owned().into(),
                                px(14.),
                                &[run],
                                None,
                            );
                            let origin =
                                bounds.origin + point(px(0.), line_height * (i - first) as f32);
                            let x = |ix: usize| {
                                origin.x
                                    + line.x_for_index(
                                        ix.saturating_sub(range.start).min(value.len()),
                                    )
                            };
                            let a = x(selected.start);
                            let b = x(selected.end);
                            if a < b {
                                w.paint_quad(fill(
                                    Bounds::new(point(a, origin.y), size(b - a, line_height)),
                                    rgb(p.active),
                                ));
                            }
                            let _ = line.paint(origin, line_height, TextAlign::Left, None, w, cx);
                            if let Some(span) = &composing
                                && x(span.start) < x(span.end)
                            {
                                w.paint_quad(fill(
                                    Bounds::new(
                                        point(x(span.start), origin.y + line_height - px(1.)),
                                        size(x(span.end) - x(span.start), px(1.)),
                                    ),
                                    rgb(p.accent),
                                ));
                            }
                            if i == at && selected.is_empty() {
                                w.paint_quad(fill(
                                    Bounds::new(
                                        point(x(cursor), origin.y),
                                        size(px(1.5), line_height),
                                    ),
                                    rgb(p.accent),
                                ));
                            }
                            lines.push((
                                range.start,
                                LineGeometry {
                                    bounds: Bounds::new(
                                        origin,
                                        size(bounds.size.width, line_height),
                                    ),
                                    origin,
                                    line,
                                },
                            ));
                        }
                    },
                )
                .absolute()
                .inset(px(9.)),
            )
    }
}
