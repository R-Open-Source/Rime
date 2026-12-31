use super::*;
use crate::{
    manage::{Choice, Panel, Popup, suggestion},
    search::{LineGeometry, Search},
};

fn danger(p: Palette) -> u32 {
    if p.window == NIGHT.window {
        0xff9397
    } else {
        0xbc303c
    }
}

impl Reader {
    pub(super) fn book_target(
        &self,
        target: Stateful<Div>,
        book: &Book,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = book.id.clone();
        let hovered = id.clone();
        target
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    s.show_menu(&id, e.position, w, cx);
                }),
            )
            .on_hover(cx.listener(move |s, over: &bool, _, _| {
                if *over {
                    s.hovered = Some(hovered.clone());
                } else if s.hovered.as_ref() == Some(&hovered) {
                    s.hovered = None;
                }
            }))
    }

    pub(super) fn more(
        &self,
        b: &Book,
        tag: impl Into<ElementId>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = b.id.clone();
        let open = self.popup.as_ref().is_some_and(|m| m.book.id == id);
        row()
            .id(tag)
            .size(px(27.))
            .justify_center()
            .flex_none()
            .cursor_pointer()
            .rounded(px(8.))
            .when(open, |d| d.bg(rgb(p.active)))
            .hover(move |d| d.bg(rgb(p.hover)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                cx.stop_propagation();
                s.show_menu(&id, e.position(), w, cx);
            }))
            .child(glyph("more", 18., if open { p.accent } else { p.muted }))
    }

    /// Clip to the field and follow the caret, including while composing Chinese.
    pub(super) fn edit_line(
        &self,
        field: &Search,
        size_px: f32,
        hint: &'static str,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let display =
            |r: std::ops::Range<usize>| field.displayed_byte(r.start)..field.displayed_byte(r.end);
        let selection = display(field.selection());
        let cursor = field.displayed_byte(field.cursor);
        let composing = field.composition.clone().map(display);
        let value = field.display();
        #[cfg(feature = "online")]
        let login = field.login;
        let active = field.editing || !self.account_open();
        let geometry = field.geometry.clone();
        let focus = self.focus.clone();
        let entity = cx.entity();
        let id = if self.account_open() {
            hint
        } else if self.renaming() {
            "rename-input"
        } else {
            "search-input"
        };
        row()
            .id(id)
            .relative()
            .h_full()
            .min_w_0()
            .flex_1()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                    #[cfg(feature = "online")]
                    if let Some(field) = login {
                        s.sync.focus(field);
                    }
                    let field = s.field_mut();
                    if !field.composing() {
                        if e.click_count >= 2 {
                            field.select_all();
                        } else {
                            field.select_at(e.position.x, e.modifiers.shift);
                        }
                        field.dragging = true;
                        window.notify_text_selection_changed(&s.focus);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                let field = s.field_mut();
                if field.dragging && e.dragging() {
                    field.select_at(e.position.x, true);
                    w.notify_text_selection_changed(&s.focus);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.field_mut().dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.field_mut().dragging = false),
            )
            .when(value.is_empty(), |d| {
                d.child(label(hint, size_px, p.faint).pl_1().truncate())
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        if active {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, entity),
                                cx,
                            );
                        }
                        let run = TextRun {
                            len: value.len(),
                            font: window.text_style().font(),
                            color: rgb(p.ink).into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(
                            value.into(),
                            px(size_px),
                            &[run],
                            None,
                        );
                        let x = line.x_for_index(cursor);
                        let height = px(size_px + 7.);
                        let mut track = geometry.borrow_mut();
                        let old = track
                            .as_ref()
                            .map_or(px(0.), |g| g.bounds.left() - g.origin.x);
                        let available = (bounds.size.width - px(3.)).max(px(1.));
                        let left = if !selection.is_empty() && selection.start == 0 {
                            px(0.)
                        } else {
                            (x - available)
                                .max(old.min(x))
                                .min((line.width - available).max(px(0.)))
                                .max(px(0.))
                        };
                        let origin = point(bounds.left() - left, bounds.center().y - height * 0.5);
                        if active && !selection.is_empty() {
                            let first = origin.x + line.x_for_index(selection.start);
                            let last = origin.x + line.x_for_index(selection.end);
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(first.min(last), origin.y),
                                    size((last - first).abs(), height),
                                ),
                                rgb(p.active),
                            ));
                        }
                        let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
                        if let Some(range) = composing {
                            let start = line.x_for_index(range.start);
                            let end = line.x_for_index(range.end);
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(origin.x + start, origin.y + height),
                                    size((end - start).abs(), px(1.)),
                                ),
                                rgb(p.accent),
                            ));
                        }
                        if active && selection.is_empty() && focus.is_focused(window) {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(origin.x + x, origin.y + px(1.)),
                                    size(px(1.5), height - px(2.)),
                                ),
                                rgb(p.accent),
                            ));
                        }
                        *track = Some(LineGeometry {
                            bounds,
                            origin,
                            line,
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }

    pub(super) fn book_popup(
        &self,
        popup: &Popup,
        p: Palette,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let book = &popup.book;
        let backdrop = div()
            .id("book-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    cx.stop_propagation();
                    s.choose_action(Choice::Cancel, w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, _, w, cx| {
                    cx.stop_propagation();
                    s.choose_action(Choice::Cancel, w, cx);
                }),
            );
        let shell = col()
            .occlude()
            .rounded(px(15.))
            .shadow_lg()
            .bg(rgb(p.window))
            .border_1()
            .border_color(rgb(p.rule));
        if let Panel::Menu { at, cursor } = popup.panel {
            let window = w.viewport_size();
            let left = at.x.clamp(px(10.), window.width - px(236.));
            let top = if at.y + px(190.) > window.height {
                at.y - px(185.)
            } else {
                at.y + px(4.)
            };
            let mut card = shell
                .absolute()
                .top(top.max(px(8.)))
                .left(left)
                .w(px(224.))
                .p(px(6.))
                .child(
                    col()
                        .px_2()
                        .py(px(7.))
                        .gap_1()
                        .child(title(book.title.clone(), 13., p.ink).truncate())
                        .child(label(
                            format!(
                                "{}    ·    {} 个书签",
                                book.format.to_uppercase(),
                                book.mark_count
                            ),
                            11.,
                            p.faint,
                        )),
                )
                .child(div().h(px(1.)).bg(rgb(p.rule)).mx_2().mb_1());
            for (i, (icon, text, action, key)) in [
                ("edit", "重命名…", Choice::Rename, "F2"),
                ("copy", "复制书名", Choice::Copy, ""),
                (
                    "trash",
                    "删除…",
                    Choice::Remove,
                    if cfg!(target_os = "macos") {
                        "⌘ ⌫"
                    } else {
                        "Del"
                    },
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let color = if i == 2 { danger(p) } else { p.ink };
                card = card.child(
                    afford(("book-action", i), Action::Book(action), cx)
                        .rounded(px(8.))
                        .px(px(10.))
                        .w_full()
                        .h(px(34.))
                        .gap(px(10.))
                        .on_hover(cx.listener(move |s, over: &bool, _, cx| {
                            if *over
                                && let Some(Popup {
                                    panel: Panel::Menu { cursor, .. },
                                    ..
                                }) = s.popup.as_mut()
                                && *cursor != i
                            {
                                *cursor = i;
                                cx.notify();
                            }
                        }))
                        .when(cursor == i, |d| d.bg(rgb(p.field)))
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(glyph(icon, 16., color))
                        .child(label(text, 14., color))
                        .child(div().flex_1())
                        .child(label(key, 12., p.faint)),
                );
            }
            return backdrop.child(card);
        }
        let rename = matches!(popup.panel, Panel::Rename);
        let mut card = shell
            .w((w.viewport_size().width - px(24.)).min(px(456.)))
            .p(px(if self.compact() { 14. } else { 24. }))
            .gap(px(if self.compact() { 11. } else { 16. }))
            .child(
                row().gap(px(15.)).child(self.cover(book, 40.)).child(
                    col()
                        .min_w_0()
                        .flex_1()
                        .gap(px(4.))
                        .child(title(
                            if rename {
                                "修改书名"
                            } else {
                                "移至最近删除？"
                            },
                            19.,
                            p.ink,
                        ))
                        .child(
                            label(
                                if rename {
                                    if cfg!(feature = "online") {
                                        "开启同步后，书名会同步到其他设备"
                                    } else {
                                        "只修改书架显示的书名，原文件名不变"
                                    }
                                    .into()
                                } else {
                                    book.title.clone()
                                },
                                13.,
                                p.muted,
                            )
                            .truncate(),
                        ),
                ),
            );
        if rename {
            let short = suggestion(&book.title);
            let valid = self.rename_valid();
            let count = self.name.value.trim().chars().count();
            let hint = if count == 0 {
                "请输入书名"
            } else if count > 250 {
                "书名不能超过 250 个字符"
            } else {
                "回车保存，Esc 取消"
            };
            let error = (!valid && !self.name.composing()).then_some(hint);
            card = card.child(
                col()
                    .gap_2()
                    .child(
                        row()
                            .w_full()
                            .h(px(44.))
                            .px(px(12.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(rgb(if error.is_some() { danger(p) } else { p.accent }))
                            .bg(rgb(p.field))
                            .child(self.edit_line(&self.name, 16., "输入新的书名", p, cx))
                            .when(count > 0, |d| {
                                d.child(
                                    afford("clear-title", Action::Book(Choice::Clear), cx)
                                        .size(px(24.))
                                        .justify_center()
                                        .child(glyph("close", 14., p.faint)),
                                )
                            }),
                    )
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .gap_3()
                            .when_some(
                                short.filter(|t| valid && t != self.name.value.trim()),
                                |d, t| {
                                    d.child(
                                        afford("short-title", Action::Book(Choice::Suggest), cx)
                                            .min_w_0()
                                            .flex_1()
                                            .child(
                                                label(format!("提取书名「{t}」"), 13., p.accent)
                                                    .truncate(),
                                            ),
                                    )
                                },
                            )
                            .when(
                                error.is_some()
                                    || suggestion(&book.title)
                                        .is_none_or(|t| t == self.name.value.trim()),
                                |d| {
                                    d.child(label(
                                        hint,
                                        12.,
                                        if error.is_some() { danger(p) } else { p.faint },
                                    ))
                                },
                            )
                            .child(label(format!("{count} / 250"), 12., p.faint).flex_none()),
                    ),
            );
        } else {
            let message = if cfg!(feature = "online") {
                "开启同步后，其他设备也会将这本书移至「最近删除」。可随时恢复，书签、进度和原文件都会保留。"
            } else {
                "可在「最近删除」中恢复这本书。书签、阅读进度和原文件都会保留。"
            };
            card = card.child(label(message, 14., p.muted).line_height(px(23.)));
        }
        let enabled = !rename || self.rename_valid();
        let (bg, fg) = if rename {
            (p.accent, p.window)
        } else {
            (0xc43643, 0xffffff)
        };
        let confirm = row()
            .h(px(36.))
            .rounded(px(9.))
            .px(px(17.))
            .justify_center()
            .bg(rgb(if enabled { bg } else { p.field }))
            .child(title(
                if rename {
                    "保存"
                } else {
                    "移至最近删除"
                },
                14.,
                if enabled { fg } else { p.faint },
            ));
        card = card.child(
            row()
                .justify_end()
                .gap(px(10.))
                .child(btn("取消", "", Action::Book(Choice::Cancel), false, p, cx))
                .child(
                    afford("confirm-book", Action::Book(Choice::Confirm), cx)
                        .when(enabled, |d| d.hover(|h| h.opacity(0.85)))
                        .when(!enabled, |d| d.cursor_not_allowed())
                        .child(confirm),
                ),
        );
        backdrop
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x09132764))
            .child(card)
    }
}
