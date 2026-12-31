use super::*;
use icons::glyph;
#[cfg(feature = "online")]
mod account;
mod editor;
mod icons;
mod manage_book;
mod pages;
mod panels;
mod reading;
mod shelf;
mod update;

pub(super) const READER_HEADER_HEIGHT: f32 = 56.;
pub(super) const FOOTER_HEIGHT: f32 = 90.;
const SIDE: f32 = 214.;
const MAC: f32 = if cfg!(target_os = "macos") { 88. } else { 0. };
#[derive(Copy, Clone)]
struct Palette {
    window: u32,
    paper: u32,
    body: u32,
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
    body: 0x202433,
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
    paper: 0x111214,
    body: 0xc8c9ce,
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
// Place this behind the title and padding. Controls above it occlude the
// drag region, so editing search text and pressing buttons stay local.
fn drag_region() -> Div {
    let region = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .occlude()
        .window_control_area(WindowControlArea::Drag);

    // Windows takes over via the native caption hit test. macOS and Linux
    // need the move request while the original button press is current.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let region = region.on_mouse_down(MouseButton::Left, |event, window, cx| {
        cx.stop_propagation();
        if window.is_fullscreen() || cx.is_test() {
            return;
        }
        if event.click_count == 2 {
            #[cfg(target_os = "macos")]
            window.titlebar_double_click();
            #[cfg(target_os = "linux")]
            window.zoom_window();
        } else {
            window.start_window_move();
        }
    });
    region
}

fn titlebar() -> Div {
    row().relative().child(drag_region().bottom_0())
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
        .occlude()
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
        .occlude()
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
        let p = match (self.appearance.night, self.reading.is_some()) {
            (true, true) => Palette {
                ink: 0xe9e9ec,
                muted: 0xb9bcc5,
                rule: 0x303135,
                ..NIGHT
            },
            (true, false) => NIGHT,
            (false, _) => DAY,
        };
        if self.reading.is_none() {
            self.set_immersive(false, w);
        }
        self.advance_motion(w, cx);
        self.prepare_flow(w, cx);
        let content = if let Some(r) = self.reading.as_ref() {
            self.reader_ui(r, p, cx)
        } else {
            self.shelf(f32::from(w.viewport_size().width), p, cx)
        };
        // A successful local change may still need to sync. Keep the Undo
        // button and local result visible alongside the network failure.
        #[cfg(not(feature = "online"))]
        let status = self.notice.clone();
        #[cfg(feature = "online")]
        let status = if self.sync.status.starts_with("待同步") {
            if self.notice.is_empty() {
                self.sync.status.clone()
            } else {
                format!("{} · {}", self.notice, self.sync.status)
            }
        } else {
            self.notice.clone()
        };
        let show_status =
            !self.account_open() && !self.immersive && !status.is_empty() && self.popup.is_none();
        let view = div()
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
                if !s.account_open() && s.popup.is_none() && !s.editing_note() && !s.updates.shown {
                    s.library(paths.paths().to_vec(), cx)
                }
            }))
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                let key = event.keystroke.key.as_str();
                let cmd = event.keystroke.modifiers.platform || event.keystroke.modifiers.control;
                if cmd && key == "q" {
                    if !s.updates.installing() {
                        cx.quit();
                    }
                    return;
                }
                #[cfg(feature = "online")]
                if s.sync.shown {
                    if s.sync.input().composing() {
                        return;
                    }
                    if key == "escape" {
                        s.account_command(sync::Command::Close, cx);
                    } else if s.sync.account.is_none() && !s.sync.connecting && !s.sync.saving {
                        if s.sync.review.is_some() {
                            // Avoid auto-approval on a held Enter, or edits to invisible fields.
                            if key == "enter" && !event.is_held {
                                s.account_command(sync::Command::Login, cx);
                            }
                        } else if key == "tab" {
                            s.sync.tab(event.keystroke.modifiers.shift);
                            w.notify_text_selection_changed(&s.focus);
                            cx.notify();
                        } else if key == "enter" {
                            let cmd = if s.sync.login.is_some() {
                                sync::Command::Submit
                            } else if s.sync.entry == sync::Field::Server
                                && s.sync.paired().is_none()
                                && s.sync.field(sync::Field::Pin).value.is_empty()
                            {
                                sync::Command::Probe
                            } else {
                                sync::Command::Login
                            };
                            s.account_command(cmd, cx);
                        } else if s.sync.input().editing
                            && !s.sync.input().key(event, w, &s.focus, cx)
                        {
                            return;
                        }
                    }
                    cx.stop_propagation();
                    return;
                }
                if s.updates.shown {
                    if key == "escape" {
                        s.update_action(updates::Command::Close, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if cmd && event.keystroke.modifiers.shift && key == "u" && !cfg!(rime_sparkle) {
                    s.update_action(updates::Command::Open, cx);
                    cx.stop_propagation();
                    return;
                }
                if s.tools.scrub.is_some() {
                    if key == "escape" {
                        s.tools.scrub = None;
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                if s.tools.overlay.is_some() {
                    if s.editing_note() && s.tools.draft.composing() {
                        return;
                    }
                    if key == "escape" {
                        s.perform(Action::Tool(Tool::Close), w, cx);
                    } else if s.editing_note() {
                        if key == "enter" && cmd {
                            s.perform(Action::Tool(Tool::SaveNote), w, cx);
                        } else if !s.tools.draft.key(event, w, &s.focus, cx) {
                            return;
                        }
                    }
                    cx.stop_propagation();
                    return;
                }
                if s.editing_query() && !(cmd && key == "f") {
                    if s.tools.query.composing() {
                        return;
                    }
                    if key == "escape" {
                        s.perform(Action::Tool(Tool::ClosePanel), w, cx);
                    } else if key == "enter" {
                        if !s.tools.hits.is_empty() {
                            let n = s.tools.hits.len();
                            let next = if event.keystroke.modifiers.shift {
                                s.tools.current.map_or(n - 1, |i| (i + n - 1) % n)
                            } else {
                                s.tools.current.map_or(0, |i| (i + 1) % n)
                            };
                            s.perform(Action::Tool(Tool::Hit(next)), w, cx);
                        }
                    } else {
                        let old = s.tools.query.value.clone();
                        if !s.tools.query.key(event, w, &s.focus, cx) {
                            return;
                        }
                        if s.tools.query.value != old {
                            s.find_in_book(cx);
                        }
                    }
                    cx.stop_propagation();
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
                    "f" if cmd && s.flow.is_some() => Action::Tool(Tool::Tab(Pane::Find)),
                    "f" if cmd && s.reading.is_none() => Action::Search,
                    "g" if cmd && !s.tools.hits.is_empty() => {
                        let n = s.tools.hits.len();
                        Action::Tool(Tool::Hit(if event.keystroke.modifiers.shift {
                            s.tools.current.map_or(n - 1, |i| (i + n - 1) % n)
                        } else {
                            s.tools.current.map_or(0, |i| (i + 1) % n)
                        }))
                    }
                    "escape" if s.compact_nav => Action::Sidebar,
                    "o" if cmd => Action::Pick,
                    "c" if cmd && s.flow.is_some() => Action::CopyText,
                    "a" if cmd && s.flow.is_some() => Action::SelectChapter,
                    "tab" if s.reading.is_some() && !cmd && !event.is_held => Action::FocusMode,
                    "escape" if s.flow.as_ref().is_some_and(|f| f.copy_menu.is_some()) => {
                        Action::DismissCopyMenu
                    }
                    "escape" if s.immersive => Action::FocusMode,
                    "escape" if s.flow.as_ref().is_some_and(|f| f.selected().is_some()) => {
                        Action::ClearSelection
                    }
                    "escape" if !s.notice.is_empty() => Action::Dismiss,
                    "escape" if s.panel => Action::Tool(Tool::ClosePanel),
                    "escape" if s.reading.is_none() => Action::Clear,
                    "escape" => Action::Home,
                    "left" if rtl => Action::Next,
                    "right" if rtl => Action::Prev,
                    "up" if s.flow.is_some() && s.appearance.turn == Turn::Scroll => {
                        Action::Line(-1)
                    }
                    "down" if s.flow.is_some() && s.appearance.turn == Turn::Scroll => {
                        Action::Line(1)
                    }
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
                cx.stop_propagation();
            }))
            .when(self.reading.is_some(), |d| {
                d.on_mouse_move(cx.listener(Self::reader_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::reader_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::reader_up))
            })
            .child(content)
            .when(show_status, |root| {
                root.child(
                    row()
                        .absolute()
                        .bottom(px(if self.reading.is_some() {
                            FOOTER_HEIGHT + 8.
                        } else {
                            18.
                        }))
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
            .when_some(
                self.flow.as_ref().and_then(|flow| flow.copy_menu),
                |d, at| d.child(self.text_menu(at, p, cx)),
            )
            .when_some(self.tools.overlay.as_ref(), |d, layer| {
                d.child(self.reader_overlay(layer, p, cx))
            })
            .when_some(self.popup.as_ref(), |d, popup| {
                d.child(self.book_popup(popup, p, w, cx))
            })
            .when(
                self.updates.banner
                    && !self.updates.shown
                    && self.reading.is_none()
                    && self.popup.is_none()
                    && !show_status
                    && !self.compact_nav
                    && !self.account_open(),
                |d| d.child(self.update_notice(p, cx)),
            )
            .when(self.updates.shown, |d| d.child(self.update_dialog(p, cx)));
        #[cfg(feature = "online")]
        let view = view.when(self.sync.shown, |v| v.child(self.account_dialog(p, cx)));
        view
    }
}
