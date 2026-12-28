//! Win+Tab and several Win+Ctrl combinations are reserved by the shell.
//! Keep the hook on a dedicated message loop. Only dispatch the declared shortcuts.
use crate::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
static ENABLED: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicUsize = AtomicUsize::new(0);
thread_local! {static EAT:std::cell::Cell<u16>=const{std::cell::Cell::new(0)};}
pub fn enable(on: bool) {
    ENABLED.store(on, Relaxed);
}
fn shortcut(key: u16, ctrl: bool, shift: bool) -> Option<usize> {
    Some(match (key, ctrl, shift) {
        (VK_TAB, false, false) => 2,
        (VK_RIGHT, true, false) => 3,
        (VK_LEFT, true, false) => 4,
        (VK_D, true, false) => 5,
        (VK_F4, true, false) => 6,
        (VK_RIGHT, true, true) => 12,
        (VK_LEFT, true, true) => 13,
        (VK_OEM_3, false, false) => 14,
        (VK_1..=VK_9, true, false) => 101 + (key - VK_1) as usize,
        _ => return None,
    })
}
fn dummy_key() {
    unsafe {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0xFF,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(1, &input, size_of::<INPUT>() as i32);
    }
}
unsafe extern "system" fn hook(code: i32, msg: WPARAM, data: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && ENABLED.load(Relaxed) {
            let key = (*(data as *const KBDLLHOOKSTRUCT)).vkCode as u16;
            if matches!(msg as u32, WM_KEYUP | WM_SYSKEYUP) {
                if EAT.get() == key {
                    EAT.set(0);
                    return 1;
                }
            } else if matches!(
                key,
                VK_TAB | VK_RIGHT | VK_LEFT | VK_D | VK_F4 | VK_OEM_3 | VK_1..=VK_9
            ) {
                let down = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
                if (down(VK_LWIN) || down(VK_RWIN))
                    && !down(VK_MENU)
                    && let Some(cmd) = shortcut(key, down(VK_CONTROL), down(VK_SHIFT))
                {
                    if EAT.replace(key) != key {
                        dummy_key();
                        PostMessageW(TARGET.load(Relaxed) as HWND, COMMAND, cmd, 0);
                    }
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, msg, data)
    }
}
pub fn start(host: HWND, on: bool) {
    unsafe {
        TARGET.store(host as usize, Relaxed);
        enable(on);
        RegisterHotKey(host, 1, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_D as u32);
        std::thread::spawn(|| {
            let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), GetModuleHandleW(null()), 0);
            if h.is_null() {
                warn("无法注册虚拟桌面快捷键，请使用 WinRust 命令菜单。");
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(h);
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chords_are_specific() {
        assert_eq!(shortcut(VK_TAB, false, false), Some(2));
        assert_eq!(shortcut(VK_TAB, true, false), None);
        assert_eq!(shortcut(VK_LEFT, true, true), Some(13));
        assert_eq!(shortcut(VK_9, true, false), Some(109));
        assert_eq!(shortcut(VK_D, false, false), None);
    }
}
