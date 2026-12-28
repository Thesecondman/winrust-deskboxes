//! Win+Tab and several Win+Ctrl combinations are reserved by the shell and WinRust topbar.
//! Keep the hook on a dedicated highest-priority message loop and atomically re-hook every
//! 2.5 seconds so DeskBoxes stays ahead of topbar's periodic WH_KEYBOARD_LL re-hook.
use crate::*;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};

const OWN_INJECT_TAG: usize = 0x4442_5831;
const WM_HOOK_SYNC: u32 = WM_APP + 10;

static ENABLED: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_HOOK: AtomicUsize = AtomicUsize::new(0);
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static TRACKED_WIN_DOWN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static EAT: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

pub fn enable(on: bool) {
    ENABLED.store(on, Relaxed);
    let tid = HOOK_THREAD_ID.load(Relaxed);
    if tid != 0 {
        unsafe {
            PostThreadMessageW(tid, WM_HOOK_SYNC, 0, 0);
        }
    }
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

fn suppress_start_menu_async() {
    std::thread::spawn(|| unsafe {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0xE8,
                        wScan: 0,
                        dwFlags: 0,
                        time: 0,
                        dwExtraInfo: OWN_INJECT_TAG,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0xE8,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: OWN_INJECT_TAG,
                    },
                },
            },
        ];
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        );
    });
}

unsafe extern "system" fn hook(code: i32, msg: WPARAM, data: LPARAM) -> LRESULT {
    unsafe {
        let current_hook = ACTIVE_HOOK.load(Relaxed) as HHOOK;
        if code == HC_ACTION as i32 && ENABLED.load(Relaxed) {
            let kb = &*(data as *const KBDLLHOOKSTRUCT);
            let key = kb.vkCode as u16;
            if key == 0xE8 && kb.dwExtraInfo == OWN_INJECT_TAG {
                return CallNextHookEx(current_hook, code, msg, data);
            }
            let is_down = matches!(msg as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let is_up = matches!(msg as u32, WM_KEYUP | WM_SYSKEYUP);
            if matches!(key, VK_LWIN | VK_RWIN) {
                if is_down {
                    TRACKED_WIN_DOWN.store(true, Relaxed);
                } else if is_up {
                    TRACKED_WIN_DOWN.store(false, Relaxed);
                    EAT.set(0);
                }
                return CallNextHookEx(current_hook, code, msg, data);
            }
            if is_up {
                if EAT.get() == key {
                    EAT.set(0);
                    return 1;
                }
            } else if is_down
                && matches!(
                    key,
                    VK_TAB | VK_RIGHT | VK_LEFT | VK_D | VK_F4 | VK_OEM_3 | VK_1..=VK_9
                )
            {
                let down = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
                let win_held = TRACKED_WIN_DOWN.load(Relaxed) || down(VK_LWIN) || down(VK_RWIN);
                if win_held
                    && !down(VK_MENU)
                    && let Some(cmd) = shortcut(key, down(VK_CONTROL), down(VK_SHIFT))
                {
                    if EAT.replace(key) != key {
                        suppress_start_menu_async();
                        PostMessageW(TARGET.load(Relaxed) as HWND, COMMAND, cmd, 0);
                    }
                    return 1;
                }
            }
        }
        CallNextHookEx(current_hook, code, msg, data)
    }
}

pub fn start(host: HWND, on: bool) {
    unsafe {
        TARGET.store(host as usize, Relaxed);
        ENABLED.store(on, Relaxed);
        RegisterHotKey(host, 1, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_D as u32);
        std::thread::spawn(|| {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let mut msg = MSG::default();
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            HOOK_THREAD_ID.store(GetCurrentThreadId(), Relaxed);

            let module = GetModuleHandleW(null());
            let mut local_hook: HHOOK = null_mut();
            let timer = SetTimer(null_mut(), 0, 2500, None);

            if ENABLED.load(Relaxed) {
                local_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0);
                ACTIVE_HOOK.store(local_hook as usize, Relaxed);
                if local_hook.is_null() {
                    warn("无法注册虚拟桌面快捷键，请使用 WinRust 命令菜单。");
                }
            }

            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.message == WM_TIMER || msg.message == WM_HOOK_SYNC {
                    if ENABLED.load(Relaxed) {
                        let next = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0);
                        if !next.is_null() {
                            let old = local_hook;
                            local_hook = next;
                            ACTIVE_HOOK.store(next as usize, Relaxed);
                            if !old.is_null() {
                                UnhookWindowsHookEx(old);
                            }
                        }
                    } else if !local_hook.is_null() {
                        UnhookWindowsHookEx(local_hook);
                        local_hook = null_mut();
                        ACTIVE_HOOK.store(0, Relaxed);
                        TRACKED_WIN_DOWN.store(false, Relaxed);
                        EAT.set(0);
                    }
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if timer != 0 {
                KillTimer(null_mut(), timer);
            }
            if !local_hook.is_null() {
                UnhookWindowsHookEx(local_hook);
                ACTIVE_HOOK.store(0, Relaxed);
            }
            HOOK_THREAD_ID.store(0, Relaxed);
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
