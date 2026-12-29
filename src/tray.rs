//! The small icon by the clock: pop-up alerts, and keeping OneLobby running when its window is
//! closed. Windows itself draws the alerts, and holds them back while someone plays full screen.

use crate::core::{APP, OLD_NAME, wide};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Show the window. Also sent by a second copy that someone started.
    Open,
    Quit,
    /// Someone clicked the last alert.
    Clicked,
}

const FROM_ICON: u32 = WM_APP + 1;
const FROM_OTHER: u32 = WM_APP + 2;
const OPEN: usize = 1;
const QUIT: usize = 2;

struct Inside {
    tell: Box<dyn Fn(Event)>,
    icon: HICON,
    /// Windows sends this when the taskbar was restarted and every icon is gone.
    again: u32,
}
thread_local! {
    static INSIDE: RefCell<Option<Inside>> = const { RefCell::new(None) };
}

pub struct Tray {
    window: Arc<AtomicIsize>,
}

/// Two copies with the same settings find each other by this name.
fn class(data: &Path) -> Vec<u16> {
    let place = data.to_string_lossy().to_lowercase();
    let mark = place.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    wide(&format!("OneLobby {mark:016x}"))
}

/// Asks the copy that is already running to show itself.
pub fn wake_other(data: &Path) -> bool {
    unsafe {
        let window = FindWindowW(class(data).as_ptr(), std::ptr::null());
        if window.is_null() {
            return false;
        }
        // Lets that copy come to the front, which Windows only allows with a nod from this one.
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        AllowSetForegroundWindow(pid);
        PostMessageW(window, FROM_OTHER, 0, 0) != 0
    }
}

fn basics(window: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = window;
    n.uID = 1;
    n
}

fn put<const N: usize>(to: &mut [u16; N], text: &str) {
    // Never half a letter at the end.
    let mut at = 0;
    for c in text.chars() {
        let mut pair = [0; 2];
        let units = c.encode_utf16(&mut pair);
        if at + units.len() >= N {
            break;
        }
        to[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
    to[at..].fill(0);
}

fn add_icon(window: HWND, icon: HICON) {
    let mut n = basics(window);
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = FROM_ICON;
    n.hIcon = icon;
    put(&mut n.szTip, APP);
    unsafe { Shell_NotifyIconW(NIM_ADD, &n) };
}

fn menu(window: HWND) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, OPEN, wide(&format!("Open {APP}")).as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, QUIT, wide("Quit").as_ptr());
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Without this the menu stays when someone clicks somewhere else.
        SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, window, std::ptr::null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        picked as usize
    }
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Never held while a menu is open, because that sends more messages here.
    let tell = |e: Event| INSIDE.with_borrow(|i| if let Some(i) = i { (i.tell)(e) });
    match message {
        FROM_OTHER => tell(Event::Open),
        // Programs that ask nicely to close it, such as an uninstaller.
        WM_CLOSE => tell(Event::Quit),
        FROM_ICON => match l as u32 & 0xffff {
            WM_LBUTTONUP => tell(Event::Open),
            NIN_BALLOONUSERCLICK => tell(Event::Clicked),
            WM_RBUTTONUP => match menu(window) {
                OPEN => tell(Event::Open),
                QUIT => tell(Event::Quit),
                _ => {}
            },
            _ => {}
        },
        m => {
            let lost = INSIDE.with_borrow(|i| i.as_ref().filter(|i| i.again != 0 && i.again == m).map(|i| i.icon));
            if let Some(icon) = lost {
                add_icon(window, icon);
                return 0;
            }
            return unsafe { DefWindowProcW(window, message, w, l) };
        }
    }
    0
}

pub fn start(data: &Path, tell: impl Fn(Event) + Send + 'static) -> Tray {
    let tray = Tray { window: Default::default() };
    let (spot, name) = (tray.window.clone(), class(data));
    std::thread::spawn(move || unsafe {
        let picture = crate::look::app_png(32);
        let icon = CreateIconFromResourceEx(picture.as_ptr(), picture.len() as u32, 1, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR);
        let kind = WNDCLASSW { lpfnWndProc: Some(handle), lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&kind);
        INSIDE.set(Some(Inside { tell: Box::new(tell), icon, again: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }));
        // Never shown. It only receives messages.
        let window = CreateWindowExW(0, name.as_ptr(), wide(APP).as_ptr(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
        if window.is_null() {
            return;
        }
        add_icon(window, icon);
        spot.store(window as isize, Ordering::Release);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    });
    tray
}

impl Tray {
    /// Shows a pop-up. A newer one takes the place of the last.
    pub fn alert(&self, title: &str, text: &str) {
        let window = self.window.load(Ordering::Acquire);
        if window == 0 {
            return;
        }
        let mut n = basics(window as HWND);
        n.uFlags = NIF_INFO;
        put(&mut n.szInfoTitle, title);
        // Windows shows nothing at all without words here.
        put(&mut n.szInfo, if text.is_empty() { " " } else { text });
        n.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let window = self.window.swap(0, Ordering::AcqRel);
        if window != 0 {
            unsafe { Shell_NotifyIconW(NIM_DELETE, &basics(window as HWND)) };
        }
    }
}

// ---------------------------------------------------------------- starting with Windows

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn entry() -> String {
    #[cfg(any(test, feature = "shots"))]
    if let Ok(name) = std::env::var("GAMEDOCK_ENTRY") {
        return name;
    }
    OLD_NAME.into()
}

pub fn starts_with_windows() -> bool {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN).and_then(|k| k.get_value::<String, _>(entry())).is_ok()
}

/// Starts this copy quietly by the clock when someone signs in to Windows, or stops that.
pub fn start_with_windows(on: bool) -> Result<(), String> {
    let say = |e: std::io::Error| format!("Windows didn't let me change that. {e}");
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN).map_err(say)?;
    if on {
        let me = std::env::current_exe().map_err(say)?;
        return key.set_value(entry(), &format!("\"{}\" --quiet", me.display())).map_err(say);
    }
    match key.delete_value(entry()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(say(e)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_cut_between_letters() {
        let mut b = [9u16; 6];
        put(&mut b, "ab🎮cd");
        assert_eq!(String::from_utf16_lossy(&b[..5]), "ab🎮c");
        put(&mut b, "abcd🎮");
        assert_eq!(b, [97, 98, 99, 100, 0, 0], "half an emoji is left out");
    }

    #[test]
    fn copies_with_other_settings_dont_meet() {
        assert_ne!(class(Path::new(r"C:\a")), class(Path::new(r"C:\b")));
        assert_eq!(class(Path::new(r"C:\A")), class(Path::new(r"c:\a")));
        assert!(!wake_other(Path::new(r"C:\nobody\runs\here")));
    }
}
