use crate::*;
use std::{
    collections::HashSet,
    ffi::OsString,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    sync::mpsc::{self, Receiver, Sender},
};

pub struct Item {
    pub path: PathBuf,
    pub key: String,
    pub name: String,
    pub ext: String,
    pub dir: bool,
    pub stamp: u64,
    icon: usize,
}
impl Drop for Item {
    fn drop(&mut self) {
        if self.icon != 0 {
            unsafe {
                DestroyIcon(self.icon as HICON);
            }
        }
    }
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
                icon: 0,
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
                    let mut file = SHFILEINFOW::default();
                    SHGetFileInfoW(
                        wide(&it.path).as_ptr(),
                        0,
                        &mut file,
                        size_of::<SHFILEINFOW>() as _,
                        SHGFI_ICON | SHGFI_LARGEICON,
                    );
                    it.icon = file.hIcon as usize;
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
            }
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
                SetLayeredWindowAttributes(h, 0, (self.cfg.box_opacity * 255.) as u8, LWA_ALPHA);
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
                let region = CreateRoundRectRgn(0, 0, cw + 1, ch + 1, 18, 18);
                if SetWindowRgn(h, region, 1) == 0 {
                    DeleteObject(region);
                }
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
            repaint(b.handles[i]);
        }
        for i in 0..b.groups.len() {
            self.box_scroll(i, 0);
        }
    }
    pub fn grid(&self, i: usize) -> (i32, i32, i32) {
        let g = &self.cfg.boxes[i];
        let usable = g.width as i32 - 16;
        let cols = (usable / (self.cfg.icon_size + 48)).max(1);
        (
            cols,
            usable / cols,
            self.cfg.icon_size + self.cfg.font_size + 23,
        )
    }
    pub fn box_scroll(&mut self, i: usize, dy: i32) {
        let (cols, _, height) = self.grid(i);
        let len = self.boxes.groups[i].len() as i32;
        let end = ((len + cols - 1) / cols * height + 44 - self.cfg.boxes[i].height as i32).max(0);
        self.boxes.scroll[i] = (self.boxes.scroll[i] + dy).clamp(0, end);
        repaint(self.boxes.handles[i]);
    }
    pub fn item_at(&self, i: usize, p: POINT) -> Option<usize> {
        let (cols, w, h) = self.grid(i);
        if p.y < 40 || p.x < 8 || p.x >= 8 + cols * w {
            return None;
        }
        self.boxes.groups[i]
            .get((((p.y - 40 + self.boxes.scroll[i]) / h) * cols + (p.x - 8) / w) as usize)
            .copied()
    }
    pub fn draw_box(&self, c: &Canvas, i: usize) {
        unsafe {
            let g = &self.cfg.boxes[i];
            let (bg, bar, fg) = match self.cfg.theme_preset.as_str() {
                "frost" => (0xf3f7ff, 0xe2eaf7, 0x152538),
                "obsidian" => (0x090c11, 0x151922, 0xffffff),
                "clear" => (0x324a58, 0x3e5966, 0xffffff),
                _ => (0x182230, 0x243247, 0xf1f6ff),
            };
            let accent =
                u32::from_str_radix(g.accent_color.trim_start_matches('#'), 16).unwrap_or(0x67c8ff);
            c.fill([0, 0, c.width, c.height], bg);
            let (cols, w, h) = self.grid(i);
            let size = self.cfg.icon_size;
            for (j, &id) in self.boxes.groups[i].iter().enumerate() {
                let item = &self.boxes.items[id];
                let j = j as i32;
                let x = 8 + j % cols * w;
                let y = 40 + j / cols * h - self.boxes.scroll[i];
                if y + h <= 38 || y >= c.height {
                    continue;
                }
                if item.icon != 0 {
                    DrawIconEx(
                        c.dc,
                        x + (w - size) / 2,
                        y + 5,
                        item.icon as HICON,
                        size,
                        size,
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                }
                c.text(
                    &item.name,
                    [x + 1, y + size + 6, w - 2, h - size - 6],
                    self.cfg.font_size + 3,
                    fg,
                    true,
                );
            }
            c.fill([0, 0, c.width, 37], bar);
            c.fill([12, 10, 4, 17], accent);
            let filter = &self.boxes.filter[i];
            let label = if filter.is_empty() {
                g.title.clone()
            } else {
                format!("{}  /  {filter}", g.title)
            };
            c.text(
                &format!("{label}   {}", self.boxes.groups[i].len()),
                [24, 0, c.width - 98, 37],
                16,
                fg,
                false,
            );
            c.text("⌕", [c.width - 70, 0, 34, 37], 21, fg, true);
            c.text(
                if g.is_collapsed { "＋" } else { "－" },
                [c.width - 36, 0, 36, 37],
                18,
                fg,
                true,
            );
            if !self.cfg.lock_boxes && !g.is_collapsed {
                c.fill([c.width - 16, c.height - 6, 10, 2], accent);
            }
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
                    if let Some(d) = &self.boxes.drag
                        && d.idx == i
                        && d.item.is_none()
                    {
                        let pos = mouse(null_mut());
                        let (dx, dy) = (pos.x - d.start.x, pos.y - d.start.y);
                        let [x, y, w, hg] = d.orig;
                        let g = &mut self.cfg.boxes[i];
                        if d.resize {
                            g.width = (w + dx).clamp(162, 8192) as f64;
                            g.height = (hg + dy).clamp(110, 8192) as f64;
                        } else {
                            g.x = (x + dx) as f64;
                            g.y = (y + dy) as f64;
                        }
                        let [x, y, w, hg] = geometry(g);
                        SetWindowPos(h, null_mut(), x, y, w, hg, SWP_NOZORDER | SWP_NOACTIVATE);
                        if d.resize {
                            SetWindowRgn(h, null_mut(), 1);
                            repaint(h);
                        }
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
