//! Skyjet's button in the taskbar while its Home is closed. It belongs to a window that always stays minimized and has no page, so it costs next to no memory.
use crate::win;
use anyhow::Result;
use std::{cell::RefCell, sync::mpsc::channel};
use windows::{Win32::{Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM}, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*}, core::{PCWSTR, w}};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press { Open, Close }

type Listener = Box<dyn Fn(Press)>;
thread_local! { static ON: RefCell<Option<Listener>> = const { RefCell::new(None) }; }

pub struct Button(i64);
impl Button {
    /// Does not wait for the window's thread, which may be waiting for the caller.
    pub fn show(&self, on: bool) { let _ = unsafe { ShowWindowAsync(win::hwnd(self.0), if on { SW_SHOWMINNOACTIVE } else { SW_HIDE }) }; }
}

/// Hidden at first. `on` runs on the window's own thread.
pub fn button(title: &str, on: impl Fn(Press) + Send + 'static) -> Result<Button> {
    let (tx, rx) = channel();
    let title = windows::core::HSTRING::from(title);
    std::thread::Builder::new().name("taskbar".into()).spawn(move || unsafe {
        ON.set(Some(Box::new(on)));
        let made = (|| {
            let me = HINSTANCE(GetModuleHandleW(None)?.0);
            // 32512 is the program's own icon. Tests have none.
            let class = WNDCLASSW { lpfnWndProc: Some(answer), hInstance: me, lpszClassName: w!("SkyjetTaskbar"), hIcon: LoadIconW(Some(me), PCWSTR(32512 as _)).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&class);
            CreateWindowExW(WS_EX_APPWINDOW, class.lpszClassName, &title, WS_OVERLAPPEDWINDOW | WS_MINIMIZE, CW_USEDEFAULT, 0, 300, 200, None, None, Some(me), None)
        })();
        let ok = made.is_ok();
        let _ = tx.send(made.map(win::id));
        let mut m = MSG::default();
        while ok && GetMessageW(&mut m, None, 0, 0).0 > 0 { DispatchMessageW(&m); }
    })?;
    Ok(Button(rx.recv()??))
}

unsafe extern "system" fn answer(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let press = match msg {
        // Windows asks whether the window may open: it may not, Home opens instead.
        WM_QUERYOPEN => Press::Open,
        WM_CLOSE => Press::Close,
        _ => return unsafe { DefWindowProcW(h, msg, w, l) },
    };
    ON.with_borrow(|on| if let Some(on) = on { on(press) });
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_press_is_told_and_the_window_stays_minimized() {
        let (tx, rx) = channel();
        let b = button("Skyjet test", move |p| tx.send(p).unwrap()).unwrap();
        let h = win::hwnd(b.0);
        for (msg, what) in [(WM_QUERYOPEN, Press::Open), (WM_CLOSE, Press::Close)] {
            unsafe { SendMessageW(h, msg, None, None) };
            assert_eq!(rx.try_recv(), Ok(what));
            assert!(win::minimized(h), "{what:?}");
        }
    }
}
