use super::*;
use icons::glyph;
mod icons;
mod manage_book;
mod reading;
mod shelf;

const SIDE: f32 = 214.;
const MAC: f32 = if cfg!(target_os = "macos") { 88. } else { 0. };
#[derive(Copy, Clone)]
struct Palette {
    window: u32,
    paper: u32,
    nav_top: u32,
    nav_bottom: u32,
    ink: u32,
    muted: u32,
    faint: u32,
    accent: u32,
    active: u32,
    hover: u32,
    rule: u32,
    field: u32,
    soft: u32,
}
const DAY: Palette = Palette {
    window: 0xfcfdff,
    paper: 0xfbfaf7,
    nav_top: 0xdceafb,
    nav_bottom: 0xebe5f9,
    ink: 0x202433,
    muted: 0x636d80,
    faint: 0x68748a,
    accent: 0x3859bd,
    active: 0xcddcf9,
    hover: 0xe4e8f0,
    rule: 0xe4e8f0,
    field: 0xf0f2f7,
    soft: 0xeff3fc,
};
const NIGHT: Palette = Palette {
    window: 0x1c1e25,
    paper: 0x1d2025,
    nav_top: 0x1b2a42,
    nav_bottom: 0x292137,
    ink: 0xf1f2fa,
    muted: 0xa5adc0,
    faint: 0x929cb4,
    accent: 0xa5baff,
    active: 0x2e3a57,
    hover: 0x343742,
    rule: 0x323641,
    field: 0x282b35,
    soft: 0x262f45,
};
// Vertical color drift and a horizontal fade are separate paint layers.
// The outermost pixels always match the adjacent surface, even in dark mode.
fn side_surface(p: Palette, surface: u32) -> Div {
    let wash = linear_gradient(
        180.,
        linear_color_stop(rgb(p.nav_top), 0.),
        linear_color_stop(rgb(p.nav_bottom), 1.),
    );
    let blend = linear_gradient(
        90.,
        linear_color_stop(rgba(surface << 8), 0.07),
        linear_color_stop(rgb(surface), 1.),
    );
    div()
        .absolute()
        .inset_0()
        .bg(wash)
        .child(div().size_full().bg(blend))
}
fn row() -> Div {
    div().flex().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn label(t: impl Into<SharedString>, sz: f32, c: u32) -> Div {
    div()
        .text_size(px(sz))
        .line_height(px(sz * 1.5))
        .text_color(rgb(c))
        .child(t.into())
}
fn title(t: impl Into<SharedString>, sz: f32, c: u32) -> Div {
    label(t, sz, c).font_weight(FontWeight::SEMIBOLD)
}
fn gap() -> Div {
    div()
        .flex_1()
        .h_full()
        .window_control_area(WindowControlArea::Drag)
}
fn afford(id: impl Into<ElementId>, a: Action, cx: &mut Context<Reader>) -> Stateful<Div> {
    row()
        .id(id)
        .cursor_pointer()
        .on_click(cx.listener(move |s, _, w, cx| s.perform(a.clone(), w, cx)))
}
fn tool(
    key: &'static str,
    action: Action,
    selected: bool,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Stateful<Div> {
    afford(key, action, cx)
        .flex_none()
        .size(px(32.))
        .rounded(px(8.))
        .justify_center()
        .when(selected, |d| d.bg(rgb(p.active)))
        .hover(move |s| s.bg(rgb(p.hover)))
        .child(glyph(key, 18., if selected { p.accent } else { p.muted }))
}
fn btn(
    text: &'static str,
    key: &str,
    act: Action,
    filled: bool,
    p: Palette,
    cx: &mut Context<Reader>,
) -> Stateful<Div> {
    let fg = if filled { p.window } else { p.ink };
    afford(text, act, cx)
        .flex_none()
        .px(px(13.))
        .h(px(34.))
        .rounded(px(9.))
        .gap(px(6.))
        .when(filled, |d| d.bg(rgb(p.accent)))
        .hover(move |s| s.bg(rgb(if filled { p.ink } else { p.hover })))
        .when(!key.is_empty(), |d| d.child(glyph(key, 16., fg)))
        .child(title(text, 13., fg))
}
fn theme(dark: bool, p: Palette, cx: &mut Context<Reader>) -> Stateful<Div> {
    if dark {
        tool("sun", Action::Night, false, p, cx)
    } else {
        tool("moon", Action::Night, false, p, cx)
    }
}
fn sheet(p: Palette) -> Div {
    row()
        .flex_none()
        .justify_between()
        .px(px(18.))
        .py(px(12.))
        .gap_2()
        .rounded(px(12.))
        .bg(rgb(p.soft))
}
impl Render for Reader {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.stale.drain(..) {
            let _ = w.drop_image(image);
        }
        let p = if self.appearance.night { NIGHT } else { DAY };
        self.prepare_flow(w, cx);
        let content = if let Some(r) = self.reading.as_ref() {
            self.reader_ui(r, p, cx)
        } else {
            self.shelf(f32::from(w.viewport_size().width), p, cx)
        };
        // A successful local change may still need to sync. Keep the Undo
        // button and local result visible alongside the network failure.
        let status = if self.sync.status.starts_with("待同步") {
            if self.notice.is_empty() {
                self.sync.status.clone()
            } else {
                format!("{} · {}", self.notice, self.sync.status)
            }
        } else {
            self.notice.clone()
        };
        div()
            .id("reader")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(rgb(p.window))
            .text_color(rgb(p.ink))
            .when(!cfg!(target_os = "linux"), |d| {
                d.font_family(".SystemUIFont")
            })
            .on_drop(cx.listener(|s, paths: &ExternalPaths, _, cx| {
                if s.popup.is_none() {
                    s.library(paths.paths().to_vec(), cx)
                }
            }))
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                let key = event.keystroke.key.as_str();
                let cmd = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if cmd && key == "q" {
                    cx.quit();
                    return;
                }
                if s.popup.is_some() {
                    s.panel_key(event, w, cx);
                    return;
                }
                if s.search.editing && s.reading.is_none() && !(cmd && matches!(key, "o" | "f")) {
                    if !s.search.composing() && key == "escape" {
                        s.perform(Action::Clear, w, cx);
                    } else if !s.search.composing() && key == "enter" {
                        s.search.blur();
                        cx.notify();
                    } else if s.search.key(event, w, &s.focus, cx) {
                        s.shelf_page = 0;
                        cx.stop_propagation();
                    }
                    return;
                }
                if s.reading.is_none()
                    && let Some(id) = s.hovered.clone()
                    && (key == "f2" || key == "delete" || (cmd && key == "backspace"))
                    && !event.is_held
                {
                    s.show_menu(&id, w.mouse_position(), w, cx);
                    if s.popup.is_some() {
                        s.choose_action(
                            if key == "f2" {
                                manage::Choice::Rename
                            } else {
                                manage::Choice::Remove
                            },
                            w,
                            cx,
                        );
                    }
                    return;
                }
                let rtl = s.appearance.rtl && s.reading.as_ref().is_some_and(|r| r.book.comic());
                let action = match key {
                    "f" if cmd && s.reading.is_none() => Action::Search,
                    "o" if cmd => Action::Pick,
                    "escape" if !s.notice.is_empty() => Action::Dismiss,
                    "escape" if s.panel => Action::Panel,
                    "escape" if s.reading.is_none() => Action::Clear,
                    "escape" => Action::Home,
                    "left" if rtl => Action::Next,
                    "right" if rtl => Action::Prev,
                    "up" if s.flow.is_some() => Action::Line(-1),
                    "down" if s.flow.is_some() => Action::Line(1),
                    "up" if s.reading.is_some() => Action::Prev,
                    "down" if s.reading.is_some() => Action::Next,
                    "left" | "pageup" => Action::Prev,
                    "right" | "pagedown" | "space" => Action::Next,
                    "b" if s.reading.is_some() => Action::Mark,
                    "n" => Action::Night,
                    "t" if s.reading.is_some() => Action::Panel,
                    _ => return,
                };
                s.perform(action, w, cx);
            }))
            .child(content)
            .when(!status.is_empty() && self.popup.is_none(), |root| {
                root.child(
                    row()
                        .absolute()
                        .bottom(px(18.))
                        .left(px(22.))
                        .right(px(22.))
                        .justify_center()
                        .child(
                            row()
                                .bg(rgb(p.ink))
                                .rounded(px(12.))
                                .p_2()
                                .pl_4()
                                .gap_3()
                                .shadow_md()
                                .child(label(status, 13., p.window).max_w(px(460.)).truncate())
                                .when_some(self.undo.as_ref(), |d, id| {
                                    d.child(
                                        afford(
                                            "undo",
                                            Action::Book(manage::Choice::Restore(id.clone())),
                                            cx,
                                        )
                                        .p_1()
                                        .child(title(
                                            "撤销",
                                            13.,
                                            if self.appearance.night {
                                                0x264aa5
                                            } else {
                                                0xb7cbff
                                            },
                                        )),
                                    )
                                })
                                .child(
                                    afford("dismiss", Action::Dismiss, cx)
                                        .p_1()
                                        .child(glyph("close", 16., p.window)),
                                ),
                        ),
                )
            })
            .when_some(self.popup.as_ref(), |d, popup| {
                d.child(self.book_popup(popup, p, w, cx))
            })
    }
}
