use crate::*;
use std::os::windows::ffi::OsStrExt;
pub type Area = [i32; 4];
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
pub fn caption(h: HWND) -> String {
    unsafe {
        let mut buf = vec![0u16; (GetWindowTextLengthW(h) + 1).clamp(1, 8192) as usize];
        let len = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..len as usize])
    }
}
pub fn warn(s: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(s).as_ptr(),
            w!("DeskBoxes"),
            MB_ICONWARNING | MB_OK,
        );
    }
}
pub fn rect([x, y, w, h]: Area) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
pub fn area(r: RECT) -> Area {
    [r.left, r.top, r.right - r.left, r.bottom - r.top]
}
pub fn client(h: HWND) -> Area {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        area(r)
    }
}
pub fn hit([x, y, w, h]: Area, p: POINT) -> bool {
    p.x >= x && p.y >= y && p.x < x + w && p.y < y + h
}
pub fn mouse(h: HWND) -> POINT {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        if !h.is_null() {
            ScreenToClient(h, &mut p);
        }
        p
    }
}
pub fn repaint(h: HWND) {
    unsafe {
        if !h.is_null() {
            InvalidateRect(h, null(), 0);
        }
    }
}
fn work(m: HMONITOR) -> Area {
    unsafe {
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        GetMonitorInfoW(m, &mut mi);
        area(mi.rcWork)
    }
}
pub fn monitor(h: HWND) -> Area {
    unsafe { work(MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY)) }
}
pub fn monitors() -> Vec<Area> {
    unsafe {
        unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, p: LPARAM) -> i32 {
            unsafe {
                (*(p as *mut Vec<Area>)).push(work(m));
            }
            1
        }
        let mut v = vec![];
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(add),
            (&mut v as *mut Vec<Area>) as _,
        );
        v
    }
}
pub fn window(title: &str, ex: u32, style: u32) -> HWND {
    unsafe {
        CreateWindowExW(
            ex,
            w!("DeskBoxes.Rust"),
            wide(title).as_ptr(),
            style,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    }
}
pub fn launch(path: &Path, verb: &str) {
    unsafe {
        if ShellExecuteW(
            null_mut(),
            wide(verb).as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as usize
            <= 32
        {
            warn("Windows 无法打开所选项目。");
        }
    }
}
pub struct Canvas {
    pub dc: HDC,
    old: HGDIOBJ,
    bmp: HBITMAP,
    pub width: i32,
    pub height: i32,
}
impl Canvas {
    pub fn new(dc: HDC, w: i32, h: i32) -> Self {
        unsafe {
            let buf = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(buf, bmp);
            SetBkMode(buf, TRANSPARENT as _);
            Self {
                dc: buf,
                bmp,
                old,
                width: w,
                height: h,
            }
        }
    }
    pub fn show(&self, dc: HDC) {
        unsafe {
            BitBlt(dc, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY);
        }
    }
    pub fn fill(&self, a: Area, rgb: u32) {
        unsafe {
            let b = CreateSolidBrush(rgb.swap_bytes() >> 8);
            FillRect(self.dc, &rect(a), b);
            DeleteObject(b);
        }
    }
    pub fn text(&self, s: &str, a: Area, size: i32, rgb: u32, center: bool) {
        unsafe {
            let f = CreateFontW(
                -size,
                0,
                0,
                0,
                if size >= 18 { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                w!("Microsoft YaHei UI"),
            );
            let prev = SelectObject(self.dc, f);
            SetTextColor(self.dc, rgb.swap_bytes() >> 8);
            DrawTextW(
                self.dc,
                wide(s).as_ptr(),
                -1,
                &mut rect(a),
                DT_SINGLELINE
                    | DT_VCENTER
                    | DT_END_ELLIPSIS
                    | DT_NOPREFIX
                    | if center { DT_CENTER } else { DT_LEFT },
            );
            SelectObject(self.dc, prev);
            DeleteObject(f);
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

// The shell owns the desktop. Touch only its icon list, never the user's shell process or registry.
fn desktop() -> HWND {
    unsafe { FindWindowW(w!("Progman"), w!("rs-desktop")) }
}
#[derive(Default)]
pub struct Icons {
    owned: HWND,
    marker: Option<PathBuf>,
}
impl Icons {
    pub fn apply(&mut self, hide: bool) {
        unsafe {
            let host = desktop();
            if hide && !host.is_null() {
                let h = FindWindowExW(host, null_mut(), w!("SysListView32"), null());
                if !h.is_null() && IsWindowVisible(h) != 0 {
                    self.owned = h;
                    ShowWindowAsync(h, SW_HIDE);
                }
                let marker = roaming().join("WinRust/desktop-icons-hidden.txt");
                if !marker.exists() && fs::write(&marker, b"1").is_ok() {
                    self.marker = Some(marker);
                }
            } else if !hide {
                if let Some(path) = self.marker.take()
                    && fs::read(&path).ok().as_deref() == Some(b"1")
                {
                    let _ = fs::remove_file(path);
                }
                if !self.owned.is_null() && !host.is_null() && IsChild(host, self.owned) != 0 {
                    ShowWindowAsync(self.owned, SW_SHOWNA);
                }
                self.owned = null_mut();
            }
        }
    }
}
pub fn layer(boxes: &[HWND]) {
    unsafe {
        let host = desktop();
        let mut after = HWND_BOTTOM;
        if !host.is_null() {
            after = GetWindow(host, GW_HWNDPREV);
            let mut count = 0;
            while !after.is_null() && (boxes.contains(&after) || IsWindowVisible(after) == 0) {
                if boxes.contains(&after) {
                    count += 1;
                }
                after = GetWindow(after, GW_HWNDPREV);
            }
            if count == boxes.len() {
                return;
            }
        }
        for &h in boxes {
            SetWindowPos(
                h,
                after,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }
}
pub fn tray(host: HWND, add: bool) {
    unsafe {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: host,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            ..Default::default()
        };
        for (i, c) in "DeskBoxes · 桌面分区与虚拟桌面".encode_utf16().enumerate() {
            n.szTip[i] = c;
        }
        Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &n);
    }
}
