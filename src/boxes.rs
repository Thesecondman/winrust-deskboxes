use crate::*;
use std::{
    collections::HashSet,
    ffi::OsString,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    sync::mpsc::{self, Receiver, Sender},
};

pub struct IconBitmap {
    pub size: i32,
    pub pixels: Vec<u32>,
}
struct Scratch {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
}
impl Scratch {
    unsafe fn new(size: i32, fill: u32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = size;
            bi.bmiHeader.biHeight = -size;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            std::slice::from_raw_parts_mut(bits as *mut u32, size as usize * size as usize)
                .fill(fill);
            Some(Self {
                dc,
                bmp,
                old,
                bits: bits as *mut u32,
            })
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
impl IconBitmap {
    pub fn capture(hicon: HICON, size: i32) -> Option<Self> {
        unsafe {
            let size = size.clamp(16, 128);
            let black = Scratch::new(size, 0)?;
            let white = Scratch::new(size, 0x00FF_FFFF)?;
            DrawIconEx(black.dc, 0, 0, hicon, size, size, 0, null_mut(), DI_NORMAL);
            DrawIconEx(white.dc, 0, 0, hicon, size, size, 0, null_mut(), DI_NORMAL);
            GdiFlush();
            let n = size as usize * size as usize;
            let b = std::slice::from_raw_parts(black.bits, n);
            let w = std::slice::from_raw_parts(white.bits, n);
            let mut pixels = Vec::with_capacity(n);
            for i in 0..n {
                let wv = w[i];
                let bv = b[i];
                let wr = (wv >> 16) & 255;
                let wg = (wv >> 8) & 255;
                let wb = wv & 255;
                let br = (bv >> 16) & 255;
                let bg = (bv >> 8) & 255;
                let bb = bv & 255;
                let diff =
                    (wr.saturating_sub(br) + wg.saturating_sub(bg) + wb.saturating_sub(bb)) / 3;
                let a = 255u32.saturating_sub(diff.min(255));
                let r = br.min(a);
                let g = bg.min(a);
                let bl = bb.min(a);
                pixels.push((a << 24) | (r << 16) | (g << 8) | bl);
            }
            if pixels.iter().all(|p| (p >> 24) == 0) {
                return None;
            }
            Some(Self { size, pixels })
        }
    }
}

unsafe fn extra_large_icon(path: &Path) -> Option<HICON> {
    unsafe {
        let mut info = SHFILEINFOW::default();
        let sys = SHGetFileInfoW(
            wide(path).as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as _,
            SHGFI_SYSICONINDEX,
        );
        if sys == 0 || info.iIcon < 0 {
            return None;
        }
        let mut list: *mut core::ffi::c_void = null_mut();
        let iid = windows_sys::core::GUID::from_u128(0x46EB5926_582E_4017_9FDF_E8998DAA0950);
        if SHGetImageList(SHIL_EXTRALARGE as i32, &iid, &mut list) < 0 || list.is_null() {
            return None;
        }
        let table = *(list as *const *const usize);
        if table.is_null() {
            return None;
        }
        let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 =
            std::mem::transmute(*table.add(2));
        let get_icon: unsafe extern "system" fn(
            *mut core::ffi::c_void,
            i32,
            u32,
            *mut HICON,
        ) -> i32 = std::mem::transmute(*table.add(10));
        let mut hicon: HICON = null_mut();
        let hr = get_icon(list, info.iIcon, 1, &mut hicon);
        release(list);
        if hr >= 0 && !hicon.is_null() {
            Some(hicon)
        } else {
            None
        }
    }
}
unsafe fn load_icon(path: &Path) -> Option<HICON> {
    unsafe {
        if let Some(hicon) = extra_large_icon(path) {
            return Some(hicon);
        }
        let mut file = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            wide(path).as_ptr(),
            0,
            &mut file,
            size_of::<SHFILEINFOW>() as _,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok != 0 && !file.hIcon.is_null() {
            Some(file.hIcon)
        } else {
            None
        }
    }
}

pub struct Item {
    pub path: PathBuf,
    pub key: String,
    pub name: String,
    pub ext: String,
    pub dir: bool,
    pub stamp: u64,
    icon: Option<IconBitmap>,
}
pub fn folder(id: u32) -> Option<PathBuf> {
    unsafe {
        let mut b = [0u16; 260];
        if SHGetFolderPathW(null_mut(), id as _, null_mut(), 0, b.as_mut_ptr()) != 0 {
            return None;
        }
        Some(OsString::from_wide(&b[..b.iter().position(|v| *v == 0)?]).into())
    }
}
fn scan(public: bool) -> Vec<Item> {
    let mut items = vec![];
    let mut seen = HashSet::new();
    for (kind, id) in [
        ("U", CSIDL_DESKTOPDIRECTORY),
        ("P", CSIDL_COMMON_DESKTOPDIRECTORY),
    ] {
        if kind == "P" && !public {
            continue;
        }
        let Some(entries) = folder(id).and_then(|p| fs::read_dir(p).ok()) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let low = name.to_lowercase();
            let Ok(meta) = e.metadata() else {
                continue;
            };
            if matches!(low.as_str(), "desktop.ini" | "thumbs.db")
                || meta.file_attributes() & 6 == 6
                || !seen.insert(low)
            {
                continue;
            }
            let dir = meta.is_dir();
            let ext = if dir {
                String::new()
            } else {
                path.extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
            };
            let key = format!("{kind}:{name}");
            let name = if matches!(ext.as_str(), "lnk" | "url") {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                name
            };
            items.push(Item {
                path,
                key,
                name,
                ext,
                dir,
                stamp: meta.last_write_time(),
                icon: None,
            });
        }
    }
    items
}
pub struct Scanner {
    pub refresh: Sender<bool>,
    pub results: Receiver<Vec<Item>>,
}
impl Scanner {
    pub fn start(host: HWND) -> Self {
        let (refresh, requests) = mpsc::channel();
        let (tx, results) = mpsc::channel();
        let dest = host as usize;
        std::thread::spawn(move || unsafe {
            CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
            while let Ok(mut public) = requests.recv() {
                for flag in requests.try_iter() {
                    public = flag;
                }
                let mut list = scan(public);
                for it in &mut list {
                    if let Some(hicon) = load_icon(&it.path) {
                        it.icon = IconBitmap::capture(hicon, 48);
                        DestroyIcon(hicon);
                    }
                }
                if tx.send(list).is_err() {
                    break;
                }
                PostMessageW(dest as HWND, SCANNED, 0, 0);
            }
            CoUninitialize();
        });
        Self { refresh, results }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HoverTarget {
    Icon(usize),
    Search,
    Collapse,
    Resize,
}
#[derive(Default)]
pub struct Boxes {
    pub handles: Vec<HWND>,
    pub items: Vec<Item>,
    pub groups: Vec<Vec<usize>>,
    pub scroll: Vec<i32>,
    pub hidden: bool,
    pub filter: Vec<String>,
    drag: Option<Drag>,
    pub icons: Icons,
    pub dirs: [Option<std::time::SystemTime>; 2],
    surfaces: Vec<Option<Surface>>,
    pub hover: Option<(usize, HoverTarget)>,
}
struct Drag {
    idx: usize,
    start: POINT,
    orig: Area,
    item: Option<usize>,
    resize: bool,
}
impl Boxes {
    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}
const TITLE_H: i32 = 38;
struct BoxTheme {
    light: bool,
    bg: u32,
    bar: u32,
    fg: u32,
    border_rgb: u32,
    border_a: u8,
    hover_rgb: u32,
}
fn box_theme(name: &str) -> BoxTheme {
    match name {
        "frost" => BoxTheme {
            light: true,
            bg: 0xF3F7FF,
            bar: 0xE2EAF7,
            fg: 0x152538,
            border_rgb: 0x152538,
            border_a: 46,
            hover_rgb: 0x152538,
        },
        "obsidian" => BoxTheme {
            light: false,
            bg: 0x090C11,
            bar: 0x151922,
            fg: 0xFFFFFF,
            border_rgb: 0xFFFFFF,
            border_a: 41,
            hover_rgb: 0xFFFFFF,
        },
        "clear" => BoxTheme {
            light: false,
            bg: 0x324A58,
            bar: 0x3E5966,
            fg: 0xFFFFFF,
            border_rgb: 0xFFFFFF,
            border_a: 41,
            hover_rgb: 0xFFFFFF,
        },
        _ => BoxTheme {
            light: false,
            bg: 0x141B26,
            bar: 0x22314A,
            fg: 0xF1F6FF,
            border_rgb: 0xFFFFFF,
            border_a: 41,
            hover_rgb: 0xFFFFFF,
        },
    }
}
fn geometry(b: &Group) -> Area {
    [
        b.x as i32,
        b.y as i32,
        b.width as i32,
        if b.is_collapsed { 38 } else { b.height as i32 },
    ]
}
impl App {
    pub fn refresh(&self) {
        let _ = self.scanner.refresh.send(self.cfg.show_public_desktop);
    }
    pub fn check_folder(&mut self) {
        let times = [CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY]
            .map(|id| folder(id).and_then(|p| p.metadata().ok()?.modified().ok()));
        if times != self.boxes.dirs {
            self.boxes.dirs = times;
            self.refresh();
        }
    }
    pub fn layout(&mut self) {
        unsafe {
            let n = self.cfg.boxes.len();
            let b = &mut self.boxes;
            while b.handles.len() > n {
                DestroyWindow(b.handles.pop().unwrap());
                b.surfaces.pop();
            }
            while b.handles.len() < n {
                let h = window(
                    "DeskBoxes · 分区",
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                    WS_POPUP,
                );
                if h.is_null() {
                    warn("无法创建桌面分区");
                    PostQuitMessage(1);
                    return;
                }
                DragAcceptFiles(h, 1);
                b.handles.push(h);
                b.surfaces.push(None);
            }
            b.surfaces.truncate(n);
            b.surfaces.resize_with(n, || None);
            b.hover = None;
            b.scroll.resize(n, 0);
            b.filter.resize(n, String::new());
            for (i, g) in self.cfg.boxes.iter_mut().enumerate() {
                let h = b.handles[i];
                let [x, y, cw, ch] = geometry(g);
                let top = rect([x, y, cw, 36]);
                if MonitorFromRect(&top, MONITOR_DEFAULTTONULL).is_null() {
                    let [x, y, _, _] = monitor(null_mut());
                    g.x = (x + 24 + (i % 7) as i32 * 36) as f64;
                    g.y = (y + 24 + (i % 7) as i32 * 36) as f64;
                }
                SetWindowPos(
                    h,
                    HWND_BOTTOM,
                    g.x as i32,
                    g.y as i32,
                    cw,
                    ch,
                    SWP_NOACTIVATE
                        | if b.hidden {
                            SWP_HIDEWINDOW
                        } else {
                            SWP_SHOWWINDOW
                        },
                );
            }
            layer(&b.handles);
            self.regroup();
        }
    }
    pub fn regroup(&mut self) {
        let b = &mut self.boxes;
        b.groups = vec![Vec::new(); self.cfg.boxes.len()];
        for (i, item) in b.items.iter().enumerate() {
            let g = self.cfg.classify(&item.key, item.dir, &item.ext);
            if item
                .name
                .to_lowercase()
                .contains(&b.filter[g].to_lowercase())
            {
                b.groups[g].push(i);
            }
        }
        for (i, group) in b.groups.iter_mut().enumerate() {
            let mode = &self.cfg.boxes[i].sort_mode;
            group.sort_by_cached_key(|&j| {
                let it = &b.items[j];
                (
                    if mode == "type" {
                        it.ext.clone()
                    } else {
                        String::new()
                    },
                    if mode == "date" {
                        u64::MAX - it.stamp
                    } else {
                        0
                    },
                    it.name.to_lowercase(),
                )
            });
        }
        b.hover = None;
        for i in 0..self.cfg.boxes.len() {
            self.box_scroll(i, 0);
        }
    }
    pub fn grid(&self, i: usize) -> (i32, i32, i32) {
        let g = &self.cfg.boxes[i];
        let usable = (g.width as i32 - 16).max(1);
        let cols = (usable / (self.cfg.icon_size + 48).max(1)).max(1);
        (
            cols,
            (usable / cols).max(1),
            self.cfg.icon_size + (self.cfg.font_size + 4) * 2 + 20,
        )
    }
    pub fn max_scroll(&self, i: usize) -> i32 {
        if i >= self.boxes.groups.len()
            || i >= self.cfg.boxes.len()
            || self.cfg.boxes[i].is_collapsed
        {
            return 0;
        }
        let (cols, _, height) = self.grid(i);
        let len = self.boxes.groups[i].len() as i32;
        let rows = (len + cols - 1) / cols;
        (rows * height + 44 - self.cfg.boxes[i].height as i32).max(0)
    }
    pub fn box_scroll(&mut self, i: usize, dy: i32) {
        if i >= self.boxes.scroll.len() || i >= self.cfg.boxes.len() {
            return;
        }
        let end = self.max_scroll(i);
        self.boxes.scroll[i] = (self.boxes.scroll[i] + dy).clamp(0, end);
        self.update_box_surface(i);
    }
    pub fn item_at(&self, i: usize, p: POINT) -> Option<usize> {
        let (cols, w, h) = self.grid(i);
        if p.y < 40 || p.x < 8 || p.x >= 8 + cols * w {
            return None;
        }
        let scroll = self.boxes.scroll.get(i).copied().unwrap_or(0);
        self.boxes
            .groups
            .get(i)?
            .get((((p.y - 40 + scroll) / h) * cols + (p.x - 8) / w) as usize)
            .copied()
    }
    fn hover_target(&self, i: usize, p: POINT) -> Option<HoverTarget> {
        if i >= self.cfg.boxes.len() || i >= self.boxes.handles.len() {
            return None;
        }
        let g = &self.cfg.boxes[i];
        let [_, _, w, hg] = geometry(g);
        if p.x < 0 || p.y < 0 || p.x >= w || p.y >= hg {
            return None;
        }
        if p.y < TITLE_H {
            if p.x >= w - 36 {
                Some(HoverTarget::Collapse)
            } else if p.x >= w - 70 {
                Some(HoverTarget::Search)
            } else {
                None
            }
        } else if !g.is_collapsed {
            if !self.cfg.lock_boxes && p.x >= w - 16 && p.y >= hg - 16 {
                Some(HoverTarget::Resize)
            } else {
                self.item_at(i, p).map(HoverTarget::Icon)
            }
        } else {
            None
        }
    }
    pub fn box_pointer_move(&mut self, i: usize, p: POINT) {
        let next = self.hover_target(i, p).map(|t| (i, t));
        if self.boxes.hover != next {
            self.boxes.hover = next;
            self.update_box_surface(i);
        }
    }
    pub fn clear_box_hover(&mut self, i: usize) {
        if self.boxes.hover.is_some_and(|(gi, _)| gi == i) {
            self.boxes.hover = None;
            self.update_box_surface(i);
        }
    }
    pub fn update_box_surface(&mut self, i: usize) {
        if i >= self.boxes.handles.len()
            || i >= self.cfg.boxes.len()
            || i >= self.boxes.groups.len()
        {
            return;
        }
        if self.boxes.surfaces.len() <= i {
            self.boxes.surfaces.resize_with(i + 1, || None);
        }
        let h = self.boxes.handles[i];
        if self.boxes.hidden {
            self.boxes.surfaces[i] = None;
            return;
        }
        let [_, _, w, hg] = client(h);
        if w <= 0 || hg <= 0 {
            return;
        }
        let existing = self.boxes.surfaces[i].take();
        let mut surf = match existing {
            Some(s) if s.width == w && s.height == hg => s,
            _ => Surface::new(w, hg),
        };
        self.draw_box(&mut surf, i);
        surf.present(h);
        self.boxes.surfaces[i] = Some(surf);
    }
    pub fn draw_box(&self, s: &mut Surface, i: usize) {
        let g = &self.cfg.boxes[i];
        let w = s.width;
        let h = s.height;
        if w <= 0 || h <= 0 {
            return;
        }
        let th = box_theme(&self.cfg.theme_preset);
        let opacity = self.cfg.box_opacity.clamp(0.1, 1.0);
        let body_a = (opacity * 255.0).round() as u8;
        let bar_a = ((opacity + 0.16).min(0.92) * 255.0).round() as u8;
        let accent = u32::from_str_radix(g.accent_color.trim().trim_start_matches('#'), 16)
            .ok()
            .filter(|v| *v <= 0xFFFFFF)
            .unwrap_or(0x67C8FF);
        s.clear();
        s.fill_round_rect_shaded([0, 0, w, h], 12.0, |_, y| {
            if y < TITLE_H {
                (th.bar, bar_a)
            } else {
                (th.bg, body_a)
            }
        });
        s.stroke_round_rect([0, 0, w, h], 12.0, 1.0, th.border_rgb, th.border_a);
        s.fill_round_rect(
            [10, TITLE_H - 1, w - 20, 1],
            0.0,
            th.border_rgb,
            th.border_a / 2,
        );
        let hover = self.boxes.hover;
        let hover_icon_a = if th.light { 26 } else { 36 };
        let hover_btn_a = if th.light { 30 } else { 41 };
        let (cols, cw, ch) = self.grid(i);
        let size = self.cfg.icon_size;
        let scroll = self.boxes.scroll.get(i).copied().unwrap_or(0);
        for (j, &id) in self.boxes.groups[i].iter().enumerate() {
            let j = j as i32;
            let x = 8 + (j % cols) * cw;
            let y = 40 + (j / cols) * ch - scroll;
            if y < TITLE_H || y >= h {
                continue;
            }
            if matches!(hover, Some((gi, HoverTarget::Icon(hid))) if gi == i && hid == id) {
                s.fill_round_rect(
                    [x + 3, y + 2, cw - 6, ch - 4],
                    10.0,
                    th.hover_rgb,
                    hover_icon_a,
                );
            }
            let item = &self.boxes.items[id];
            let ix = x + (cw - size) / 2;
            let iy = y + 5;
            if let Some(icon) = &item.icon {
                s.draw_argb(icon.size, icon.size, &icon.pixels, [ix, iy, size, size]);
            } else {
                s.fill_round_rect([ix + 5, iy + 5, size - 10, size - 10], 8.0, th.fg, 24);
            }
            let label_h = (self.cfg.font_size + 4) * 2;
            s.text_ex(
                &item.name,
                [x + 4, y + size + 7, cw - 8, label_h],
                (self.cfg.font_size + 1).max(10),
                th.fg,
                true,
                true,
                !th.light,
            );
        }
        let max_scroll = self.max_scroll(i);
        if !g.is_collapsed && max_scroll > 0 {
            let track_y = TITLE_H + 4;
            let track_h = (h - track_y - 6).max(16);
            let total = track_h + max_scroll;
            let thumb_h = ((track_h as f64 * track_h as f64 / total as f64).round() as i32)
                .clamp(20, track_h);
            let thumb_y = track_y
                + (((scroll as f64 / max_scroll as f64) * (track_h - thumb_h) as f64).round()
                    as i32);
            s.fill_round_rect(
                [w - 6, track_y, 4, track_h],
                2.0,
                th.hover_rgb,
                if th.light { 24 } else { 26 },
            );
            s.fill_round_rect(
                [w - 6, thumb_y, 4, thumb_h],
                2.0,
                th.hover_rgb,
                if th.light { 105 } else { 130 },
            );
        }
        s.fill_round_rect([12, 10, 4, 17], 2.0, accent, 255);
        let filter = &self.boxes.filter[i];
        let label = if filter.is_empty() {
            g.title.clone()
        } else {
            format!("{}  /  {filter}", g.title)
        };
        s.text_ex(
            &format!("{label}   {}", self.boxes.groups[i].len()),
            [24, 0, (w - 98).max(20), TITLE_H],
            16,
            th.fg,
            false,
            false,
            !th.light,
        );
        if matches!(hover, Some((gi, HoverTarget::Search)) if gi == i) {
            s.fill_round_rect([w - 70, 5, 34, 28], 8.0, th.hover_rgb, hover_btn_a);
        }
        s.text_ex(
            "⌕",
            [w - 70, 0, 34, TITLE_H],
            20,
            th.fg,
            true,
            false,
            !th.light,
        );
        if matches!(hover, Some((gi, HoverTarget::Collapse)) if gi == i) {
            s.fill_round_rect([w - 36, 4, 32, 30], 8.0, th.hover_rgb, hover_btn_a);
        }
        s.text_ex(
            if g.is_collapsed { "＋" } else { "－" },
            [w - 36, 0, 32, TITLE_H],
            18,
            th.fg,
            true,
            false,
            !th.light,
        );
        if !self.cfg.lock_boxes && !g.is_collapsed {
            if matches!(hover, Some((gi, HoverTarget::Resize)) if gi == i) {
                s.fill_round_rect([w - 20, h - 20, 16, 16], 5.0, th.hover_rgb, hover_btn_a);
            }
            s.fill_round_rect([w - 16, h - 6, 10, 2], 1.0, accent, 210);
            s.fill_round_rect([w - 6, h - 16, 2, 10], 1.0, accent, 170);
        }
    }
    pub fn box_event(&mut self, i: usize, msg: u32, p: POINT) {
        unsafe {
            let h = self.boxes.handles[i];
            let g = &self.cfg.boxes[i];
            let a = geometry(g);
            let item = self.item_at(i, p);
            match msg {
                WM_LBUTTONDBLCLK => {
                    if let Some(j) = item {
                        launch(&self.boxes.items[j].path, "open");
                    } else if p.y < 38 && p.x < a[2] - 70 {
                        self.cfg.boxes[i].is_collapsed = !g.is_collapsed;
                        self.apply();
                    }
                }
                WM_LBUTTONDOWN => {
                    if p.y < 38 && p.x >= a[2] - 36 {
                        self.cfg.boxes[i].is_collapsed = !g.is_collapsed;
                        self.apply();
                        return;
                    }
                    if p.y < 38 && p.x >= a[2] - 70 {
                        self.edit(Edit::Filter(i));
                        return;
                    }
                    let resize = p.x >= a[2] - 16 && p.y >= a[3] - 16 && !g.is_collapsed;
                    let item = if resize { None } else { item };
                    if item.is_some() || (!self.cfg.lock_boxes && (resize || p.y < 38)) {
                        SetCapture(h);
                        self.boxes.drag = Some(Drag {
                            idx: i,
                            start: mouse(null_mut()),
                            orig: a,
                            item,
                            resize,
                        });
                    }
                }
                WM_MOUSEMOVE => {
                    let drag = self
                        .boxes
                        .drag
                        .as_ref()
                        .filter(|d| d.idx == i && d.item.is_none())
                        .map(|d| (d.orig, d.resize));
                    if let Some((orig, resize)) = drag {
                        let pos = mouse(null_mut());
                        let start = self
                            .boxes
                            .drag
                            .as_ref()
                            .map(|d| d.start)
                            .unwrap_or_default();
                        let (mx, my) = (pos.x - start.x, pos.y - start.y);
                        let [x, y, w, hg] = orig;
                        let g = &mut self.cfg.boxes[i];
                        if resize {
                            g.width = (w + mx).clamp(162, 8192) as f64;
                            g.height = (hg + my).clamp(110, 8192) as f64;
                        } else {
                            g.x = (x + mx) as f64;
                            g.y = (y + my) as f64;
                        }
                        let [nx, ny, nw, nh] = geometry(g);
                        SetWindowPos(h, null_mut(), nx, ny, nw, nh, SWP_NOZORDER | SWP_NOACTIVATE);
                        if resize {
                            self.update_box_surface(i);
                        }
                    } else if self.boxes.drag.is_none() {
                        self.box_pointer_move(i, p);
                    }
                }
                WM_LBUTTONUP => {
                    if let Some(d) = self.boxes.drag.take() {
                        ReleaseCapture();
                        if let Some(j) = d.item {
                            let to = WindowFromPoint(mouse(null_mut()));
                            if let Some(k) = self.boxes.handles.iter().position(|&b| b == to)
                                && i != k
                                && let Some(it) = self.boxes.items.get(j)
                            {
                                self.cfg.assign(&it.key, Some(k));
                                self.save();
                                self.regroup();
                            }
                        } else {
                            self.apply();
                        }
                    }
                }
                WM_RBUTTONUP => self.box_menu(i, item),
                _ => {}
            }
        }
    }
    pub fn dropped(&mut self, i: usize, drop: HDROP) {
        unsafe {
            let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
            for n in 0..count {
                let mut buf = vec![0u16; DragQueryFileW(drop, n, null_mut(), 0) as usize + 1];
                let len = DragQueryFileW(drop, n, buf.as_mut_ptr(), buf.len() as _) as usize;
                let src = PathBuf::from(OsString::from_wide(&buf[..len]));
                let Some(name) = src.file_name() else {
                    continue;
                };
                let Some(user) = folder(CSIDL_DESKTOPDIRECTORY) else {
                    continue;
                };
                let public = folder(CSIDL_COMMON_DESKTOPDIRECTORY);
                let k = if src.parent() == public.as_deref() {
                    "P"
                } else {
                    if src.parent() != Some(user.as_path())
                        && (!src.is_file()
                            || windows_sys::Win32::Storage::FileSystem::CopyFileW(
                                wide(&src).as_ptr(),
                                wide(user.join(name)).as_ptr(),
                                1,
                            ) == 0)
                    {
                        continue;
                    }
                    "U"
                };
                self.cfg
                    .assign(&format!("{k}:{}", name.to_string_lossy()), Some(i));
            }
            DragFinish(drop);
            self.save();
            self.refresh();
        }
    }
}
