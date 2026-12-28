use gpui::{App, Pixels, Point};

#[derive(Copy, Clone)]
#[repr(i32)]
pub(crate) enum Service {
    Dictionary = 1,
    Translate = 2,
    Share = 3,
}

pub(crate) fn present(service: Service, text: &str, at: Point<Pixels>, cx: &App) -> bool {
    if text.is_empty() || cx.is_test() {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn rime_present_text(action: i32, text: *const u8, len: usize, x: f64, y: f64) -> i32;
        }
        // GPUI dispatches on AppKit's main thread. Swift copies these bytes
        // before it schedules the system popover and does not retain the pointer.
        unsafe {
            rime_present_text(
                service as i32,
                text.as_ptr(),
                text.len(),
                at.x.to_f64(),
                at.y.to_f64(),
            ) == 1
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, at);
        false
    }
}
