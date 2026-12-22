use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};

actions!(
    rread,
    [Updates, HideReader, HideOthers, ShowAll, QuitReader]
);

#[cfg(rread_sparkle)]
fn updates(_: &Updates, _: &mut App) {
    unsafe extern "C" {
        fn rread_check_updates();
    }
    // SAFETY: GPUI delivers this menu action on AppKit's main thread. The
    // shim accepts no pointers and owns its Sparkle controller for its lifetime.
    unsafe { rread_check_updates() }
}

#[cfg(not(rread_sparkle))]
fn updates(_: &Updates, cx: &mut App) {
    cx.open_url("https://github.com/Ran-Open-Source/rRead/releases");
}

pub(super) fn install(cx: &mut App) {
    cx.on_action(updates);
    cx.on_action(|_: &HideReader, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &QuitReader, cx| cx.quit());
    cx.bind_keys([
        KeyBinding::new("cmd-h", HideReader, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-q", QuitReader, None),
    ]);
    let update = if cfg!(rread_sparkle) {
        "检查更新…"
    } else {
        "在 GitHub 查看发布版本…"
    };
    cx.set_menus([Menu::new("rRead").items([
        MenuItem::action(update, Updates),
        MenuItem::separator(),
        MenuItem::os_submenu("服务", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action("隐藏 rRead", HideReader),
        MenuItem::action("隐藏其他", HideOthers),
        MenuItem::action("全部显示", ShowAll),
        MenuItem::separator(),
        MenuItem::action("退出 rRead", QuitReader),
    ])]);
}
