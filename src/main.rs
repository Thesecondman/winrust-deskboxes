#![windows_subsystem = "windows"]
mod boxes;
mod desktops;
mod install;
mod keys;
mod menu;
mod model;
mod overview;
#[cfg(test)]
mod smoke;
mod win;
use boxes::{Boxes, Scanner};
use desktops::{Desktops, Task};
use menu::{Edit, Editor, Menu};
use model::{Config, Group};
use overview::Overview;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use win::*;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const COMMAND: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
const SCANNED: u32 = WM_APP + 3;
const DISMISS: u32 = WM_APP + 4;
const WM_MOUSELEAVE: u32 = 0x02A3;
const READY: windows_sys::core::PCWSTR = w!("DeskBoxes.Rust.Ready");
fn roaming() -> PathBuf {
    env::var_os("APPDATA").expect("APPDATA required").into()
}
fn host() -> HWND {
    unsafe { FindWindowW(null(), w!("DeskBoxes:IPC_Host")) }
}
fn ipc() -> u32 {
    unsafe { RegisterWindowMessageW(w!("DeskBoxes_WinRust_IPC_v1")) }
}
fn parse(args: &[String]) -> Option<usize> {
    let Some(s) = args.first() else {
        return Some(0);
    };
    let s = s.to_ascii_lowercase();
    Some(match s.as_str() {
        "--toggle" => 1,
        "--taskview" | "--wintab" => 2,
        "--desktop-next" | "--next" => 3,
        "--desktop-prev" | "--prev" => 4,
        "--desktop-new" | "--new-desktop" => 5,
        "--desktop-close" | "--close-desktop" => 6,
        "--settings" => 7,
        "--refresh" => 8,
        "--toggle-lock" => 9,
        "--restore-windows" | "--gather" => 10,
        "--exit" | "--quit" | "--close" => 11,
        _ => {
            let num = if s == "--desktop" {
                args.get(1)?.as_str()
            } else {
                s.strip_prefix("--desktop-")?
            };
            let n = num.parse::<usize>().ok()?;
            if !(1..=9).contains(&n) {
                return None;
            }
            100 + n
        }
    })
}
struct App {
    cfg: Config,
    config_path: PathBuf,
    pill_path: PathBuf,
    host: HWND,
    view: HWND,
    hud: HWND,
    editor: Option<Editor>,
    boxes: Boxes,
    scanner: Scanner,
    desks: Desktops,
    overview: Overview,
}
impl App {
    fn save(&self) {
        if let Err(e) = self.cfg.save(&self.config_path) {
            warn(&format!("无法保存布局。{e}"));
        }
    }
    fn apply(&mut self) {
        self.save();
        self.sync_pill();
        self.layout();
        self.boxes
            .icons
            .apply(self.cfg.hide_win_rust_desktop_icons && !self.boxes.hidden);
    }
    fn command(&mut self, cmd: usize) {
        unsafe {
            match cmd {
                0 => {}
                1 => {
                    self.boxes.hidden = !self.boxes.hidden;
                    self.layout();
                    self.boxes
                        .icons
                        .apply(self.cfg.hide_win_rust_desktop_icons && !self.boxes.hidden);
                }
                7 => self.settings(),
                8 => self.refresh(),
                9 => {
                    self.cfg.lock_boxes = !self.cfg.lock_boxes;
                    self.apply();
                }
                10 => {
                    self.desks.gather();
                    if self.overview.open {
                        self.redraw_view();
                    }
                }
                11 => PostQuitMessage(0),
                _ if !self.cfg.enable_virtual_desktops => {}
                2 => self.toggle_view(),
                3..=6 | 12..=14 | 101..=109 => {
                    if !self.overview.open {
                        self.desks.scan();
                    }
                    if cmd == 6 {
                        self.close_desktop(self.desks.current);
                        return;
                    }
                    let to = match cmd {
                        3 | 12 => self.step(1),
                        4 | 13 => self.step(-1),
                        5 => {
                            let i = self.cfg.add_desktop();
                            self.save();
                            i
                        }
                        14 => self.desks.last,
                        _ => cmd - 101,
                    };
                    let mut focus = None;
                    if cmd == 12 || cmd == 13 {
                        let h = GetForegroundWindow();
                        if let Some(t) = self.desks.tasks.iter_mut().find(|t| t.h == h) {
                            t.desk = to;
                            t.pinned = false;
                            focus = Some(h);
                        } else {
                            return;
                        }
                    }
                    self.jump(to, focus);
                }
                _ => {}
            }
        }
    }
    fn paint(&mut self, h: HWND, idx: Option<usize>) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            if let Some(i) = idx {
                EndPaint(h, &ps);
                self.update_box_surface(i);
                return;
            }
            if h == self.hud {
                EndPaint(h, &ps);
                self.draw_hud();
                return;
            }
            let [_, _, w, hg] = client(h);
            if w > 0 && hg > 0 {
                let c = Canvas::new(dc, w, hg);
                if h == self.view {
                    self.draw_view(&c);
                } else {
                    c.fill([0, 0, w, hg], 0xeaeff6);
                }
                c.show(dc);
            }
            EndPaint(h, &ps);
        }
    }
    fn draw_hud(&self) {
        let [_, _, w, hg] = client(self.hud);
        if w <= 0 || hg <= 0 {
            return;
        }
        let mut s = Surface::new(w, hg);
        s.clear();
        s.fill_round_rect([0, 0, w, hg], 22.0, 0x111A29, 230);
        s.stroke_round_rect([0, 0, w, hg], 22.0, 1.0, 0xFFFFFF, 54);
        s.fill_round_rect([14, 10, 3, hg - 20], 1.5, 0x67C8FF, 235);
        s.text_ex(
            &self.pill(),
            [20, 0, w - 34, hg],
            17,
            0xF2F8FF,
            true,
            false,
            true,
        );
        s.present(self.hud);
    }
    // Consume queued input here. The window procedure can be reentered by Win32 and never borrows App.
    fn run(&mut self, cmd: usize) {
        unsafe {
            self.layout();
            self.check_folder();
            self.refresh();
            self.sync_pill();
            self.boxes.icons.apply(self.cfg.hide_win_rust_desktop_icons);
            tray(self.host, true);
            keys::start(self.host, self.cfg.enable_virtual_desktops);
            SetTimer(self.host, 1, 1800, None);
            SetPropW(self.host, READY, 1usize as HANDLE);
            let ipc = ipc();
            let tray_ready = RegisterWindowMessageW(w!("TaskbarCreated"));
            PostMessageW(self.host, COMMAND, cmd, 0);
            let mut m = MSG::default();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                let h = m.hwnd;
                let msg = m.message;
                let wp = m.wParam;
                let idx = self.boxes.handles.iter().position(|&v| v == h);
                if msg == WM_PAINT
                    && (idx.is_some()
                        || h == self.view
                        || h == self.hud
                        || self.editor.as_ref().is_some_and(|e| e.frame == h))
                {
                    self.paint(h, idx);
                    continue;
                }
                if h == self.host {
                    match msg {
                        COMMAND => {
                            self.command(wp);
                            continue;
                        }
                        WM_HOTKEY => {
                            self.command(1);
                            continue;
                        }
                        x if x == ipc => {
                            self.command(wp);
                            continue;
                        }
                        x if x == tray_ready => {
                            tray(h, true);
                            continue;
                        }
                        TRAY => {
                            match m.lParam as u32 {
                                WM_LBUTTONUP => self.command(2),
                                WM_RBUTTONUP => self.settings(),
                                _ => {}
                            }
                            continue;
                        }
                        WM_TIMER => {
                            match wp {
                                1 => {
                                    if GetCapture().is_null() {
                                        self.boxes.cancel_drag();
                                    }
                                    if self.cfg.auto_classify_new_items {
                                        self.check_folder();
                                    }
                                    if !self.boxes.hidden && GetCapture().is_null() {
                                        layer(&self.boxes.handles);
                                        self.boxes
                                            .icons
                                            .apply(self.cfg.hide_win_rust_desktop_icons);
                                    }
                                }
                                2 => {
                                    KillTimer(h, 2);
                                    ShowWindow(self.hud, SW_HIDE);
                                }
                                4 => {
                                    KillTimer(h, 4);
                                    PostMessageW(h, SCANNED, 0, 0);
                                }
                                3 => {
                                    KillTimer(h, 3);
                                    if self.overview.open {
                                        self.desks.scan();
                                        self.redraw_view();
                                    }
                                }
                                _ => {}
                            }
                            continue;
                        }
                        SCANNED => {
                            if self.boxes.dragging() || self.editor.is_some() {
                                SetTimer(self.host, 4, 450, None);
                            } else if let Some(items) = self.scanner.results.try_iter().last() {
                                self.boxes.items = items;
                                self.regroup();
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                if msg == DISMISS {
                    if h == self.view {
                        self.hide_view();
                    } else if self.editor.as_ref().is_some_and(|e| h == e.frame) {
                        self.finish_edit(false);
                    } else if h == self.host {
                        break;
                    }
                    continue;
                }
                if let Some(e) = &self.editor
                    && h == e.input
                    && msg == WM_KEYDOWN
                    && matches!(wp as u16, VK_RETURN | VK_ESCAPE)
                {
                    self.finish_edit(wp as u16 == VK_RETURN);
                    continue;
                }
                let delta = if (wp >> 16) as i16 > 0 { -1 } else { 1 };
                if h == self.view && self.overview.open {
                    match msg {
                        WM_KEYDOWN => {
                            TranslateMessage(&m);
                            self.view_key(wp as u16);
                            continue;
                        }
                        WM_CHAR => {
                            if let Some(ch) = char::from_u32(wp as u32)
                                && !ch.is_control()
                            {
                                self.overview.query.push(ch);
                                self.overview.selected = 0;
                                self.redraw_view();
                            }
                            continue;
                        }
                        WM_MOUSEMOVE => {
                            track_leave(h);
                            self.view_event(msg, mouse(h), 0);
                            continue;
                        }
                        WM_MOUSELEAVE => {
                            self.view_event(msg, POINT::default(), 0);
                            continue;
                        }
                        WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK
                        | WM_RBUTTONUP | WM_MBUTTONUP => {
                            self.view_event(msg, mouse(h), delta);
                            continue;
                        }
                        _ => {}
                    }
                }
                if let Some(i) = idx {
                    match msg {
                        WM_DROPFILES => {
                            self.dropped(i, wp as HDROP);
                            continue;
                        }
                        WM_MOUSEWHEEL => {
                            self.box_scroll(i, delta * 68);
                            let p = mouse(h);
                            self.box_pointer_move(i, p);
                            continue;
                        }
                        WM_MOUSEMOVE => {
                            track_leave(h);
                            self.box_event(i, msg, mouse(h));
                            continue;
                        }
                        WM_MOUSELEAVE => {
                            self.clear_box_hover(i);
                            continue;
                        }
                        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONUP => {
                            self.box_event(i, msg, mouse(h));
                            continue;
                        }
                        _ => {}
                    }
                }
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            keys::enable(false);
            self.hide_view();
            self.desks.gather();
            self.boxes.icons.apply(false);
            tray(self.host, false);
            let _ = model::write(&self.pill_path, b"pill = \n");
            for &h in &self.boxes.handles {
                DestroyWindow(h);
            }
            DestroyWindow(self.hud);
            DestroyWindow(self.view);
            RemovePropW(self.host, READY);
            DestroyWindow(self.host);
        }
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_CLOSE => {
                PostMessageW(h, DISMISS, 0, 0);
                0
            }
            WM_ERASEBKGND => 1,
            WM_ENDSESSION if w != 0 => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
fn start() -> io::Result<()> {
    unsafe {
        let args: Vec<_> = env::args().skip(1).collect();
        let opt = args.first().map(String::as_str);
        if matches!(opt, Some("--install" | "--uninstall")) {
            return install::deploy(opt == Some("--install"));
        }
        let path = roaming().join("DeskBoxes/config.json");
        if opt == Some("--check") {
            install::begin_cli_log("check");
            let result = Config::read(&path);
            match &result {
                Ok(cfg) => install::log_cli(&format!(
                    "result: ok boxes={} desktops={}",
                    cfg.boxes.len(),
                    cfg.virtual_desktops.len()
                )),
                Err(error) => install::log_cli(&format!("result: failed: {error}")),
            }
            result?;
            return Ok(());
        }
        let cmd = parse(&args).ok_or_else(|| io::Error::other("未知命令"))?;
        let lock = CreateMutexW(null(), 0, w!("Local\\DeskBoxes_WinRust_Organizer"));
        if lock.is_null() {
            return Err(io::Error::last_os_error());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if cmd == 0 {
                return Ok(());
            }
            for _ in 0..30 {
                let dest = host();
                if !dest.is_null() {
                    AllowSetForegroundWindow(desktops::pid(dest));
                    if PostMessageW(dest, ipc(), cmd, 0) != 0 {
                        return Ok(());
                    }
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
            return Err(io::Error::other("DeskBoxes 正忙，请稍后重试。"));
        }
        if cmd == 11 {
            return Ok(());
        }
        let cfg = Config::load(&path, monitor(null_mut()))?;
        let wc = WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: w!("DeskBoxes.Rust"),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(io::Error::last_os_error());
        }
        let h = window("DeskBoxes:IPC_Host", WS_EX_TOOLWINDOW, WS_POPUP);
        let view = window(
            "DeskBoxes · 窗口总览",
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            WS_POPUP,
        );
        let hud = window(
            "DeskBoxes · 当前桌面",
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            WS_POPUP,
        );
        if h.is_null() || view.is_null() || hud.is_null() {
            return Err(io::Error::last_os_error());
        }
        SetLayeredWindowAttributes(view, 0, 240, LWA_ALPHA);
        let mut desks = Desktops::default();
        desks.ledger = path.with_file_name("hidden-rust.json");
        desks.recover()?;
        let mut app = App {
            cfg,
            config_path: path,
            pill_path: roaming().join("WinRust/mods/settings/deskboxes-bar.ini"),
            host: h,
            view,
            hud,
            editor: None,
            boxes: Boxes::default(),
            scanner: Scanner::start(h),
            desks,
            overview: Overview::default(),
        };
        app.run(cmd);
        drop(app);
        CloseHandle(lock);
        Ok(())
    }
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _);
        if let Err(e) = start() {
            let cli = matches!(
                env::args().nth(1).as_deref(),
                Some("--check" | "--install" | "--uninstall")
            );
            if !cli {
                warn(&e.to_string());
            }
            std::process::exit(1);
        }
        CoUninitialize();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_mod_commands_are_recognized() {
        for line in include_str!("../mods/deskboxes.txt")
            .lines()
            .filter(|s| s.starts_with("command "))
        {
            assert!(
                parse(&[line.split_whitespace().last().unwrap().into()]).is_some(),
                "{line}"
            );
        }
        assert_eq!(parse(&["--desktop".into(), "9".into()]), Some(109));
        assert_eq!(parse(&["--desktop-0".into()]), None);
    }
}
