use crate::*;
#[derive(Default)]
pub struct Overview {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    first: usize,
    drag: Option<usize>,
    thumbs: Vec<isize>,
}
impl Overview {
    fn clear(&mut self) {
        for t in self.thumbs.drain(..) {
            unsafe {
                DwmUnregisterThumbnail(t);
            }
        }
    }
    fn thumbnail(&mut self, dest: HWND, src: HWND, [x, y, w, h]: Area) {
        unsafe {
            let mut id = 0;
            if DwmRegisterThumbnail(dest, src, &mut id) != 0 {
                return;
            }
            self.thumbs.push(id);
            let mut sz = SIZE::default();
            if DwmQueryThumbnailSourceSize(id, &mut sz) != 0 || sz.cx < 1 || sz.cy < 1 {
                return;
            }
            let factor = (w as f64 / sz.cx as f64).min(h as f64 / sz.cy as f64);
            let (sw, sh) = (
                (sz.cx as f64 * factor) as i32,
                (sz.cy as f64 * factor) as i32,
            );
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: rect([x + (w - sw) / 2, y + (h - sh) / 2, sw, sh]),
                opacity: 255,
                fVisible: 1,
                ..Default::default()
            };
            DwmUpdateThumbnailProperties(id, &props);
        }
    }
}
impl Drop for Overview {
    fn drop(&mut self) {
        self.clear();
    }
}
const ACTIONS: [&str; 6] = ["固定", "左半屏", "右半屏", "最大化", "最小化", "关闭"];
const M: i32 = 28;
impl App {
    pub fn toggle_view(&mut self) {
        unsafe {
            if self.overview.open {
                self.hide_view();
                return;
            }
            self.desks.scan();
            self.overview = Overview::default();
            self.overview.open = true;
            let [x, y, w, h] = monitor(GetForegroundWindow());
            ShowWindow(self.hud, SW_HIDE);
            SetWindowPos(self.view, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
            SetForegroundWindow(self.view);
            SetFocus(self.view);
            self.redraw_view();
        }
    }
    pub fn hide_view(&mut self) {
        self.overview = Overview::default();
        unsafe {
            ShowWindow(self.view, SW_HIDE);
        }
    }
    fn matches(&self) -> Vec<usize> {
        let q = self.overview.query.to_lowercase();
        self.desks
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                if q.is_empty() {
                    t.pinned || t.desk == self.desks.current
                } else {
                    t.title.to_lowercase().contains(&q) || t.exe.to_lowercase().contains(&q)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn tabs(&self) -> Vec<(usize, Area)> {
        let w = client(self.view)[2];
        let n = self.cfg.virtual_desktops.len();
        let count = n.min(((w - 2 * M - 120) / 138).max(1) as usize);
        let start = self.desks.current.saturating_sub(count / 2).min(n - count);
        let tw = ((w - 2 * M - 120) / count as i32).min(228);
        let mut tabs: Vec<_> = (0..count)
            .map(|j| (j + start, [M + j as i32 * tw, 22, tw - 9, 54]))
            .collect();
        tabs.push((n, [M + count as i32 * tw, 22, 118, 54]));
        tabs
    }
    fn cards(&self) -> (Vec<(usize, Area)>, usize) {
        let [_, _, w, h] = client(self.view);
        let hits = self.matches();
        let cols = ((w - 2 * M) / 316)
            .max(1)
            .min(hits.len().max(1) as i32)
            .min(5);
        let rows = ((h - 162) / 215).clamp(1, 4);
        let cw = (w - 2 * M) / cols;
        let ch = ((h - 162) / rows).max(120);
        let cap = (cols * rows) as usize;
        let cards = hits
            .into_iter()
            .skip(self.overview.first)
            .take(cap)
            .enumerate()
            .map(|(j, i)| {
                let j = j as i32;
                (
                    i,
                    [M + j % cols * cw, 136 + j / cols * ch, cw - 12, ch - 12],
                )
            })
            .collect();
        (cards, cap)
    }
    pub fn redraw_view(&mut self) {
        self.overview.clear();
        let n = self.matches().len();
        let cap = self.cards().1;
        let v = &mut self.overview;
        v.selected = v.selected.min(n.saturating_sub(1));
        v.first = v.selected / cap * cap;
        repaint(self.view);
    }
    pub fn draw_view(&mut self, c: &Canvas) {
        unsafe {
            c.fill([0, 0, c.width, c.height], 0x101621);
            let count = self.cfg.virtual_desktops.len();
            for (i, a) in self.tabs() {
                let active = i == self.desks.current;
                c.fill(a, if active { 0x235587 } else { 0x202d40 });
                if active {
                    c.fill([a[0], a[1] + a[3] - 3, a[2], 3], 0x70dbf7);
                }
                let name = if i == count {
                    "＋ 新桌面".into()
                } else {
                    format!(
                        "{}   ·   {}",
                        self.cfg.virtual_desktops[i].name,
                        self.desks
                            .tasks
                            .iter()
                            .filter(|t| t.desk == i || t.pinned)
                            .count()
                    )
                };
                c.text(&name, [a[0] + 6, a[1], a[2] - 12, a[3]], 16, 0xf7faff, true);
            }
            let hits = self.matches().len();
            let q = &self.overview.query;
            let title = if q.is_empty() {
                format!("{} 个窗口    输入标题或程序名搜索所有桌面", hits)
            } else {
                format!("搜索   {q}     ·     {hits} 个结果")
            };
            c.text(
                &title,
                [M, 80, c.width - 2 * M - 300, 50],
                17,
                0xc9def7,
                false,
            );
            c.text(
                "拖至桌面移动   ·   右键管理   ·   Esc 返回",
                [c.width - 330, 80, 305, 50],
                14,
                0x99abc5,
                true,
            );
            let (cards, cap) = self.cards();
            let first = self.overview.first;
            if hits == 0 {
                c.text(
                    if q.is_empty() {
                        "当前桌面没有打开的窗口"
                    } else {
                        "未找到匹配的窗口"
                    },
                    [0, c.height / 2 - 24, c.width, 48],
                    22,
                    0x9fb6ca,
                    true,
                );
            }
            let refresh = self.overview.thumbs.is_empty();
            for (j, (i, a)) in cards.iter().enumerate() {
                let [x, y, w, h] = *a;
                let t = &self.desks.tasks[*i];
                let sel = first + j == self.overview.selected;
                c.fill(*a, if sel { 0x71d4f5 } else { 0x344158 });
                c.fill([x + 2, y + 2, w - 4, h - 4], 0x1d2737);
                c.text(&t.title, [x + 12, y + 2, w - 24, 32], 16, 0xe7f0fa, false);
                let body = [x + 9, y + 36, w - 18, h - 75];
                c.fill(body, 0x111924);
                if t.valid() && IsWindowVisible(t.h) != 0 && IsIconic(t.h) == 0 {
                    if refresh {
                        self.overview.thumbnail(self.view, t.h, body);
                    }
                } else {
                    c.text(
                        &format!("{}   ·   {}", t.exe, self.cfg.virtual_desktops[t.desk].name),
                        body,
                        16,
                        0x98b2cf,
                        true,
                    );
                }
                for (k, label) in ACTIONS.iter().enumerate() {
                    let label = if k == 0 && t.pinned {
                        "取消固定"
                    } else if k == 3 && IsZoomed(t.h) != 0 {
                        "还原"
                    } else {
                        label
                    };
                    c.text(
                        label,
                        [x + k as i32 * w / 6, y + h - 36, w / 6, 34],
                        13,
                        if k == 5 { 0xf9a6ae } else { 0xb1d0e8 },
                        true,
                    );
                }
            }
            if hits > cap {
                c.text(
                    &format!(
                        "{} – {} / {}   ·   滚轮翻页",
                        first + 1,
                        (first + cap).min(hits),
                        hits
                    ),
                    [0, c.height - 35, c.width, 30],
                    14,
                    0xafc0d2,
                    true,
                );
            }
        }
    }
    pub fn view_action(&mut self, i: usize, action: usize) {
        unsafe {
            let Some(t) = self.desks.tasks.get(i).cloned() else {
                return;
            };
            if !t.valid() {
                self.desks.scan();
                self.redraw_view();
                return;
            }
            if action == 0 {
                self.desks.tasks[i].pinned = !t.pinned;
                self.desks.tasks[i].desk = self.desks.current;
                self.jump(self.desks.current, None);
                return;
            }
            if action == 5 {
                PostMessageW(t.h, WM_CLOSE, 0, 0);
                SetTimer(self.host, 3, 350, None);
                return;
            }
            self.hide_view();
            let desk = if t.pinned { self.desks.current } else { t.desk };
            self.jump(desk, Some(t.h));
            match action {
                1 | 2 => {
                    let [x, y, w, h] = monitor(t.h);
                    ShowWindowAsync(t.h, SW_RESTORE);
                    SetWindowPos(
                        t.h,
                        null_mut(),
                        x + if action == 2 { w / 2 } else { 0 },
                        y,
                        w / 2,
                        h,
                        SWP_ASYNCWINDOWPOS | SWP_NOZORDER,
                    );
                }
                3 => {
                    ShowWindowAsync(
                        t.h,
                        if IsZoomed(t.h) != 0 {
                            SW_RESTORE
                        } else {
                            SW_MAXIMIZE
                        },
                    );
                }
                4 => {
                    ShowWindowAsync(t.h, SW_MINIMIZE);
                }
                _ => {}
            }
        }
    }
    pub fn view_key(&mut self, key: u16) {
        let hits = self.matches();
        let n = hits.len();
        let s = self.overview.selected;
        match key {
            VK_ESCAPE => {
                self.hide_view();
                return;
            }
            VK_LEFT | VK_UP => {
                self.overview.selected = s.checked_sub(1).unwrap_or(n.saturating_sub(1))
            }
            VK_RIGHT | VK_DOWN | VK_TAB => self.overview.selected = (s + 1) % n.max(1),
            VK_BACK => {
                self.overview.query.pop();
                self.overview.selected = 0;
            }
            VK_DELETE | VK_RETURN => {
                if let Some(&i) = hits.get(s) {
                    self.view_action(i, if key == VK_DELETE { 5 } else { 6 });
                }
                return;
            }
            _ => return,
        }
        self.redraw_view();
    }
    pub fn view_event(&mut self, msg: u32, p: POINT, delta: i32) {
        unsafe {
            let tab = self
                .tabs()
                .into_iter()
                .find(|(_, a)| hit(*a, p))
                .map(|(i, _)| i);
            let (cards, cap) = self.cards();
            let card = cards.into_iter().enumerate().find(|(_, (_, a))| hit(*a, p));
            let n = self.cfg.virtual_desktops.len();
            match msg {
                WM_MOUSEWHEEL => {
                    if p.y < 82 {
                        self.jump(self.step(delta as isize), None);
                    } else {
                        self.overview.selected = self
                            .overview
                            .selected
                            .saturating_add_signed(delta as isize * cap as isize);
                        self.redraw_view();
                    }
                }
                WM_LBUTTONDBLCLK => {
                    if let Some(i) = tab
                        && i < n
                    {
                        self.edit(Edit::Desk(i));
                    }
                }
                WM_RBUTTONUP => {
                    if let Some(i) = tab
                        && i < n
                    {
                        let menu = Menu::new();
                        menu.add(1, "重命名桌面");
                        if n > 1 {
                            menu.add(2, "关闭桌面并保留窗口");
                        }
                        match menu.show(self.view) {
                            1 => self.edit(Edit::Desk(i)),
                            2 => self.close_desktop(i),
                            _ => {}
                        }
                    } else if let Some((_, (i, _))) = card {
                        let m = Menu::new();
                        for (k, d) in self.cfg.virtual_desktops.iter().enumerate() {
                            m.add(k + 1, &format!("移到 {}", d.name));
                        }
                        let k = m.show(self.view);
                        if k > 0 {
                            self.move_card(i, k - 1);
                        }
                    }
                }
                WM_LBUTTONDOWN => {
                    if let Some((j, (i, _))) = card {
                        self.overview.drag = Some(i);
                        self.overview.selected = self.overview.first + j;
                        SetCapture(self.view);
                        repaint(self.view);
                    }
                }
                WM_MBUTTONUP => {
                    if let Some((_, (i, _))) = card {
                        self.view_action(i, 5);
                    }
                }
                WM_LBUTTONUP => {
                    let from = self.overview.drag.take();
                    ReleaseCapture();
                    if let Some(k) = tab {
                        let to = if k == n {
                            let id = self.cfg.add_desktop();
                            self.save();
                            id
                        } else {
                            k
                        };
                        if let Some(i) = from {
                            self.move_card(i, to);
                        } else {
                            self.overview.selected = 0;
                            self.jump(to, None);
                        }
                    } else if let Some((_, (i, [x, y, w, h]))) = card
                        && from == Some(i)
                    {
                        let action = if p.y >= y + h - 36 {
                            ((p.x - x) * 6 / w) as usize
                        } else {
                            6
                        };
                        self.view_action(i, action);
                    }
                }
                _ => {}
            }
        }
    }
    fn move_card(&mut self, i: usize, to: usize) {
        if let Some(t) = self.desks.tasks.get_mut(i) {
            t.pinned = false;
            t.desk = to;
            self.jump(self.desks.current, None);
        }
    }
}
