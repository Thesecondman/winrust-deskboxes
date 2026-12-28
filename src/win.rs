use crate::*;
use std::{
    os::windows::ffi::OsStrExt,
    sync::atomic::{AtomicUsize, Ordering},
};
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
pub fn track_leave(h: HWND) {
    unsafe {
        let mut t = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: h,
            dwHoverTime: 0,
        };
        TrackMouseEvent(&mut t);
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

pub fn focus_window(h: HWND) {
    unsafe {
        if h.is_null() || IsWindow(h) == 0 {
            return;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        let me = GetCurrentThreadId();
        let fg_tid = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, null_mut())
        };
        let target_tid = GetWindowThreadProcessId(h, null_mut());
        let attached_fg = fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, 1) != 0;
        let attached_target = target_tid != 0
            && target_tid != me
            && target_tid != fg_tid
            && AttachThreadInput(me, target_tid, 1) != 0;
        AllowSetForegroundWindow(u32::MAX);
        BringWindowToTop(h);
        SetForegroundWindow(h);
        SetFocus(h);
        if attached_target {
            AttachThreadInput(me, target_tid, 0);
        }
        if attached_fg {
            AttachThreadInput(me, fg_tid, 0);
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

#[inline]
fn blend_rgba(dst: &mut u32, r: u8, g: u8, b: u8, a: u32) {
    let sa = a.min(255);
    if sa == 0 {
        return;
    }
    let ia = 255 - sa;
    let dr = (*dst >> 16) & 255;
    let dg = (*dst >> 8) & 255;
    let db = *dst & 255;
    let da = (*dst >> 24) & 255;
    let sr = (r as u32 * sa + 127) / 255;
    let sg = (g as u32 * sa + 127) / 255;
    let sb = (b as u32 * sa + 127) / 255;
    let nr = (sr + (dr * ia + 127) / 255).min(255);
    let ng = (sg + (dg * ia + 127) / 255).min(255);
    let nb = (sb + (db * ia + 127) / 255).min(255);
    let na = (sa + (da * ia + 127) / 255).min(255);
    *dst = (na << 24) | (nr << 16) | (ng << 8) | nb;
}

#[inline]
fn blend_argb(dst: &mut u32, src: u32) {
    let sa = (src >> 24) & 255;
    if sa == 0 {
        return;
    }
    let sr = (src >> 16) & 255;
    let sg = (src >> 8) & 255;
    let sb = src & 255;
    let ia = 255 - sa;
    let dr = ((*dst >> 16) & 255) * ia;
    let dg = ((*dst >> 8) & 255) * ia;
    let db = (*dst & 255) * ia;
    let da = ((*dst >> 24) & 255) * ia;
    let nr = (sr + (dr + 127) / 255).min(255);
    let ng = (sg + (dg + 127) / 255).min(255);
    let nb = (sb + (db + 127) / 255).min(255);
    let na = (sa + (da + 127) / 255).min(255);
    *dst = (na << 24) | (nr << 16) | (ng << 8) | nb;
}

fn round_rect_coverage(px: i32, py: i32, [x, y, w, h]: Area, radius: f32) -> f32 {
    if w <= 0 || h <= 0 {
        return 0.0;
    }
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.clamp(0.0, hx.min(hy));
    let cx = x as f32 + hx;
    let cy = y as f32 + hy;
    let qx = (px as f32 + 0.5 - cx).abs() - (hx - r);
    let qy = (py as f32 + 0.5 - cy).abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    let d = (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

pub struct Surface {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
}
impl Surface {
    pub fn new(w: i32, h: i32) -> Self {
        unsafe {
            let w = w.max(1);
            let h = h.max(1);
            let dc = CreateCompatibleDC(null_mut());
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = SelectObject(dc, bmp);
            Self {
                width: w,
                height: h,
                pixels: vec![0u32; w as usize * h as usize],
                dc,
                bmp,
                old,
                bits: bits as *mut u32,
            }
        }
    }
    pub fn clear(&mut self) {
        self.pixels.fill(0);
    }
    #[inline]
    fn blend_at(&mut self, x: i32, y: i32, r: u8, g: u8, b: u8, a: u32) {
        if a == 0 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        blend_rgba(&mut self.pixels[(y * self.width + x) as usize], r, g, b, a);
    }
    pub fn fill_round_rect_shaded<F>(&mut self, a: Area, radius: f32, shade: F)
    where
        F: Fn(i32, i32) -> (u32, u8),
    {
        let [ax, ay, aw, ah] = a;
        if aw <= 0 || ah <= 0 {
            return;
        }
        let x0 = ax.max(0);
        let y0 = ay.max(0);
        let x1 = (ax + aw).min(self.width);
        let y1 = (ay + ah).min(self.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let cov = round_rect_coverage(px, py, a, radius);
                if cov <= 0.0 {
                    continue;
                }
                let (rgb, alpha) = shade(px, py);
                if alpha == 0 {
                    continue;
                }
                let a = (alpha as f32 * cov + 0.5) as u32;
                if a == 0 {
                    continue;
                }
                let r = ((rgb >> 16) & 255) as u8;
                let g = ((rgb >> 8) & 255) as u8;
                let b = (rgb & 255) as u8;
                blend_rgba(
                    &mut self.pixels[(py * self.width + px) as usize],
                    r,
                    g,
                    b,
                    a,
                );
            }
        }
    }
    pub fn fill_round_rect(&mut self, a: Area, radius: f32, rgb: u32, alpha: u8) {
        let rgb = rgb & 0xFFFFFF;
        self.fill_round_rect_shaded(a, radius, |_, _| (rgb, alpha));
    }
    pub fn stroke_round_rect(&mut self, a: Area, radius: f32, thickness: f32, rgb: u32, alpha: u8) {
        let [ax, ay, aw, ah] = a;
        if aw <= 0 || ah <= 0 || alpha == 0 || thickness <= 0.0 {
            return;
        }
        let t = thickness.round().max(1.0) as i32;
        let inner = [ax + t, ay + t, aw - t * 2, ah - t * 2];
        let r = ((rgb >> 16) & 255) as u8;
        let g = ((rgb >> 8) & 255) as u8;
        let b = (rgb & 255) as u8;
        let x0 = ax.max(0);
        let y0 = ay.max(0);
        let x1 = (ax + aw).min(self.width);
        let y1 = (ay + ah).min(self.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let outer = round_rect_coverage(px, py, a, radius);
                if outer <= 0.0 {
                    continue;
                }
                let inner_cov = if inner[2] > 0 && inner[3] > 0 {
                    round_rect_coverage(px, py, inner, (radius - t as f32).max(0.0))
                } else {
                    0.0
                };
                let band = (outer - inner_cov).max(0.0);
                if band <= 0.0 {
                    continue;
                }
                let a = (alpha as f32 * band + 0.5) as u32;
                if a != 0 {
                    blend_rgba(
                        &mut self.pixels[(py * self.width + px) as usize],
                        r,
                        g,
                        b,
                        a,
                    );
                }
            }
        }
    }
    pub fn draw_argb(&mut self, sw: i32, sh: i32, src: &[u32], [dx, dy, dw, dh]: Area) {
        if sw <= 0 || sh <= 0 || dw <= 0 || dh <= 0 {
            return;
        }
        if src.len() < (sw as usize).saturating_mul(sh as usize) {
            return;
        }
        let x0 = dx.max(0);
        let y0 = dy.max(0);
        let x1 = (dx + dw).min(self.width);
        let y1 = (dy + dh).min(self.height);
        for py in y0..y1 {
            let sy = (((py - dy) as f32 + 0.5) * sh as f32 / dh as f32 - 0.5)
                .clamp(0.0, (sh - 1) as f32);
            let iy0 = sy.floor() as i32;
            let iy1 = (iy0 + 1).min(sh - 1);
            let fy = sy - iy0 as f32;
            for px in x0..x1 {
                let sx = (((px - dx) as f32 + 0.5) * sw as f32 / dw as f32 - 0.5)
                    .clamp(0.0, (sw - 1) as f32);
                let ix0 = sx.floor() as i32;
                let ix1 = (ix0 + 1).min(sw - 1);
                let fx = sx - ix0 as f32;
                let p00 = src[(iy0 * sw + ix0) as usize];
                let p10 = src[(iy0 * sw + ix1) as usize];
                let p01 = src[(iy1 * sw + ix0) as usize];
                let p11 = src[(iy1 * sw + ix1) as usize];
                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;
                let sample = |shift: u32| -> u32 {
                    (((p00 >> shift) & 255) as f32 * w00
                        + ((p10 >> shift) & 255) as f32 * w10
                        + ((p01 >> shift) & 255) as f32 * w01
                        + ((p11 >> shift) & 255) as f32 * w11)
                        .round()
                        .clamp(0.0, 255.0) as u32
                };
                let sa = sample(24);
                if sa == 0 {
                    continue;
                }
                let sr = sample(16);
                let sg = sample(8);
                let sb = sample(0);
                let argb = (sa << 24) | (sr << 16) | (sg << 8) | sb;
                blend_argb(&mut self.pixels[(py * self.width + px) as usize], argb);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn text_ex(
        &mut self,
        text: &str,
        a: Area,
        size: i32,
        rgb: u32,
        center: bool,
        multiline: bool,
        shadow: bool,
    ) {
        let [ax, ay, aw, ah] = a;
        if text.is_empty() || aw <= 0 || ah <= 0 {
            return;
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return;
            }
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = aw;
            bi.bmiHeader.biHeight = -ah;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return;
            }
            let old = SelectObject(dc, bmp);
            std::ptr::write_bytes(bits as *mut u8, 0, (aw as usize) * (ah as usize) * 4);
            SetBkMode(dc, OPAQUE as _);
            SetBkColor(dc, 0);
            SetTextColor(dc, 0x00FF_FFFF);
            let font = CreateFontW(
                -size.max(1),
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
                ANTIALIASED_QUALITY as _,
                0,
                w!("Microsoft YaHei UI"),
            );
            let prev_font = if font.is_null() {
                null_mut()
            } else {
                SelectObject(dc, font)
            };
            let mut r = RECT {
                left: 0,
                top: 0,
                right: aw,
                bottom: ah,
            };
            let mut flags = DT_END_ELLIPSIS | DT_NOPREFIX;
            if multiline {
                flags |= DT_WORDBREAK | DT_EDITCONTROL | DT_CENTER;
            } else {
                flags |= DT_SINGLELINE | DT_VCENTER;
                flags |= if center { DT_CENTER } else { DT_LEFT };
            }
            let wt = wide(text);
            DrawTextW(dc, wt.as_ptr(), -1, &mut r, flags);
            GdiFlush();
            let mask = std::slice::from_raw_parts(bits as *const u32, (aw * ah) as usize);
            let r8 = ((rgb >> 16) & 255) as u8;
            let g8 = ((rgb >> 8) & 255) as u8;
            let b8 = (rgb & 255) as u8;
            if shadow {
                for my in 0..ah {
                    for mx in 0..aw {
                        let cov = ((mask[(my * aw + mx) as usize] >> 8) & 255) as u32;
                        if cov == 0 {
                            continue;
                        }
                        let sa = (cov * 78 + 50) / 100;
                        self.blend_at(ax + mx, ay + my + 1, 0, 0, 0, sa);
                    }
                }
            }
            for my in 0..ah {
                for mx in 0..aw {
                    let cov = ((mask[(my * aw + mx) as usize] >> 8) & 255) as u32;
                    if cov != 0 {
                        self.blend_at(ax + mx, ay + my, r8, g8, b8, cov);
                    }
                }
            }
            if !prev_font.is_null() {
                SelectObject(dc, prev_font);
            }
            if !font.is_null() {
                DeleteObject(font);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }
    pub fn present(&mut self, h: HWND) {
        if h.is_null() || self.pixels.len() < self.width as usize * self.height as usize {
            return;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(self.pixels.as_ptr(), self.bits, self.pixels.len());
            GdiFlush();
            let mut wr = RECT::default();
            if GetWindowRect(h, &mut wr) == 0 {
                return;
            }
            let dst = POINT {
                x: wr.left,
                y: wr.top,
            };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                h,
                null_mut(),
                &dst,
                &size,
                self.dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
}
impl Drop for Surface {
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
                if !h.is_null() {
                    self.owned = h;
                    if IsWindowVisible(h) != 0 {
                        ShowWindowAsync(h, SW_HIDE);
                    }
                }
                let marker = roaming().join("WinRust/desktop-icons-hidden.txt");
                if fs::read(&marker).ok().as_deref() == Some(b"1")
                    || (!marker.exists() && fs::write(&marker, b"1").is_ok())
                {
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

static TRAY_ICON: AtomicUsize = AtomicUsize::new(0);
fn make_tray_icon() -> HICON {
    unsafe {
        let mut s = Surface::new(32, 32);
        s.clear();
        s.fill_round_rect([1, 1, 30, 30], 7.0, 0x235FC4, 255);
        s.fill_round_rect([5, 5, 10, 10], 2.6, 0xF8FBFF, 255);
        s.fill_round_rect([17, 5, 10, 10], 2.6, 0x9CCBFF, 255);
        s.fill_round_rect([5, 17, 10, 10], 2.6, 0x9CCBFF, 255);
        s.fill_round_rect([17, 17, 10, 10], 2.6, 0xF8FBFF, 255);
        s.stroke_round_rect([1, 1, 30, 30], 7.0, 1.0, 0xC7E2FF, 170);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = 32;
        bi.bmiHeader.biHeight = -32;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let dc = CreateCompatibleDC(null_mut());
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() {
            if !dc.is_null() {
                DeleteDC(dc);
            }
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(s.pixels.as_ptr(), bits as *mut u32, 32 * 32);
        let mut mask = [0u8; 128];
        for y in 0..32usize {
            for x in 0..32usize {
                if (s.pixels[y * 32 + x] >> 24) == 0 {
                    mask[y * 4 + x / 8] |= 0x80 >> (x % 8);
                }
            }
        }
        let hbm_mask = CreateBitmap(32, 32, 1, 1, mask.as_ptr() as *const _);
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        icon
    }
}
fn tray_icon() -> HICON {
    let cached = TRAY_ICON.load(Ordering::Relaxed);
    if cached != 0 {
        return cached as HICON;
    }
    let icon = make_tray_icon();
    if !icon.is_null() {
        TRAY_ICON.store(icon as usize, Ordering::Relaxed);
    }
    icon
}
pub fn tray(host: HWND, add: bool) {
    unsafe {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: host,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: tray_icon(),
            ..Default::default()
        };
        for (i, c) in "DeskBoxes · 桌面分区与虚拟桌面".encode_utf16().enumerate() {
            n.szTip[i] = c;
        }
        Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &n);
    }
}
