use crate::*;
pub struct Menu(HMENU);
impl Menu {
    pub fn new() -> Self {
        Self(unsafe { CreatePopupMenu() })
    }
    pub fn add(&self, id: usize, label: &str) {
        self.check(id, label, false);
    }
    fn check(&self, id: usize, label: &str, checked: bool) {
        unsafe {
            AppendMenuW(
                self.0,
                MF_STRING | if checked { MF_CHECKED } else { 0 },
                id,
                wide(label.replace('&', "&&")).as_ptr(),
            );
        }
    }
    fn sub(&self, label: &str, m: Menu) {
        unsafe {
            AppendMenuW(self.0, MF_POPUP, m.0 as usize, wide(label).as_ptr());
            std::mem::forget(m);
        }
    }
    fn sep(&self) {
        unsafe {
            AppendMenuW(self.0, MF_SEPARATOR, 0, null());
        }
    }
    pub fn show(&self, h: HWND) -> usize {
        unsafe {
            let p = mouse(null_mut());
            SetForegroundWindow(h);
            let id = TrackPopupMenu(
                self.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                h,
                null(),
            );
            PostMessageW(h, WM_NULL, 0, 0);
            id as usize
        }
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}
#[derive(Clone, Copy)]
pub enum Edit {
    Desk(usize),
    Title(usize),
    Filter(usize),
    Keywords(usize),
    Ext(usize),
    New(Option<usize>),
    File(usize),
}
pub struct Editor {
    pub frame: HWND,
    pub input: HWND,
    mode: Edit,
}
const THEMES: [&str; 4] = ["smoky", "obsidian", "frost", "clear"];
fn list(text: &str) -> Vec<String> {
    text.split([',', '，', ';', '；'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}
impl App {
    pub fn edit(&mut self, mode: Edit) {
        unsafe {
            self.finish_edit(false);
            let (label, text) = match mode {
                Edit::Desk(i) => ("桌面名称", self.cfg.virtual_desktops[i].name.clone()),
                Edit::Title(i) => ("分区名称", self.cfg.boxes[i].title.clone()),
                Edit::Filter(i) => ("搜索分区，留空恢复", self.boxes.filter[i].clone()),
                Edit::Keywords(i) => (
                    "关键词，用逗号分隔",
                    self.cfg.boxes[i].rule.keywords.join(", "),
                ),
                Edit::Ext(i) => (
                    "扩展名，用逗号分隔",
                    self.cfg.boxes[i].rule.extensions.join(", "),
                ),
                Edit::New(_) => ("新建分区", String::new()),
                Edit::File(i) => (
                    "重命名文件",
                    self.boxes.items[i]
                        .path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                ),
            };
            let h = window(
                &format!("{label}    ·    Enter 保存    Esc 取消"),
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                WS_CAPTION | WS_SYSMENU | WS_POPUP,
            );
            let input = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                w!("EDIT"),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                12,
                14,
                494,
                31,
                h,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            let [x, y, w, hh] = monitor(GetForegroundWindow());
            SetWindowPos(
                h,
                HWND_TOPMOST,
                x + (w - 524) / 2,
                y + (hh - 98) / 2,
                524,
                98,
                SWP_SHOWWINDOW,
            );
            SetForegroundWindow(h);
            SetFocus(input);
            SendMessageW(input, 0xb1, 0, -1);
            self.editor = Some(Editor {
                frame: h,
                input,
                mode,
            });
        }
    }
    pub fn finish_edit(&mut self, ok: bool) {
        unsafe {
            let Some(e) = self.editor.take() else {
                return;
            };
            let s = caption(e.input).trim().to_owned();
            DestroyWindow(e.frame);
            if self.overview.open {
                SetForegroundWindow(self.view);
                SetFocus(self.view);
            }
            if !ok {
                return;
            }
            match e.mode {
                Edit::Filter(i) => {
                    self.boxes.filter[i] = s;
                    self.regroup();
                    return;
                }
                Edit::Keywords(i) => self.cfg.boxes[i].rule.keywords = list(&s),
                Edit::Ext(i) => self.cfg.boxes[i].rule.extensions = list(&s),
                _ if s.is_empty() => return,
                Edit::Desk(i) => self.cfg.virtual_desktops[i].name = s,
                Edit::Title(i) => self.cfg.boxes[i].title = s,
                Edit::New(item) => {
                    let [x, y, _, _] = monitor(GetForegroundWindow());
                    let idx = self.cfg.boxes.len();
                    let d = (idx % 7) as i32 * 32 + 40;
                    self.cfg.boxes.push(Group {
                        id: format!(
                            "box_{}",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis()
                        ),
                        title: s,
                        accent_color: "#7DD3FC".into(),
                        x: (x + d) as f64,
                        y: (y + d) as f64,
                        width: 370.,
                        height: 310.,
                        ..Default::default()
                    });
                    if let Some(j) = item
                        && let Some(it) = self.boxes.items.get(j)
                    {
                        self.cfg.assign(&it.key, Some(idx));
                    }
                }
                Edit::File(i) => {
                    let Some(it) = self.boxes.items.get(i) else {
                        return;
                    };
                    if s.contains(['\\', '/', ':']) || s == "." || s == ".." {
                        warn("请输入文件名。");
                        return;
                    }
                    let dest = it.path.with_file_name(&s);
                    if windows_sys::Win32::Storage::FileSystem::MoveFileW(
                        wide(&it.path).as_ptr(),
                        wide(&dest).as_ptr(),
                    ) == 0
                    {
                        warn(&io::Error::last_os_error().to_string());
                        return;
                    }
                    if let Some(target) = self.cfg.manual_assignments.remove(&it.key) {
                        self.cfg
                            .manual_assignments
                            .insert(format!("{}{s}", &it.key[..2]), target);
                    }
                    self.refresh();
                }
            }
            self.apply();
            if self.overview.open {
                self.redraw_view();
            }
        }
    }
    pub fn settings(&mut self) {
        let m = Menu::new();
        let c = &self.cfg;
        m.add(1, "显示 / 隐藏分区     Alt+Shift+D");
        m.check(9, "锁定布局", c.lock_boxes);
        m.add(8, "刷新图标");
        m.add(20, "新建分区…");
        let screens = monitors();
        let s = Menu::new();
        for (j, [_, _, w, h]) in screens.iter().enumerate() {
            s.add(1000 + j, &format!("显示器 {}    {w} × {h}", j + 1));
        }
        m.sub("重新排列所有分区", s);
        let a = Menu::new();
        for (j, name) in ["烟灰", "黑曜石", "霜白", "青灰"].iter().enumerate() {
            a.check(30 + j, name, c.theme_preset == THEMES[j]);
        }
        m.sub("外观主题", a);
        let alpha = Menu::new();
        for pct in [25, 40, 52, 65, 80, 92, 100] {
            alpha.check(
                100 + pct,
                &format!("{pct}%"),
                (c.box_opacity * 100.).round() as usize == pct,
            );
        }
        m.sub("不透明度", alpha);
        let size = Menu::new();
        for px in [24, 32, 36, 40, 48, 56, 64] {
            size.check(300 + px, &format!("{px} px"), c.icon_size == px as i32);
        }
        m.sub("图标大小", size);
        let font = Menu::new();
        for px in 9..=16 {
            font.check(400 + px, &format!("{px}"), c.font_size == px as i32);
        }
        m.sub("文字大小", font);
        m.check(21, "包含公共桌面", c.show_public_desktop);
        m.check(22, "隐藏 WinRust 原桌面图标", c.hide_win_rust_desktop_icons);
        m.check(23, "自动刷新新增项目", c.auto_classify_new_items);
        m.sep();
        m.check(24, "启用虚拟桌面", c.enable_virtual_desktops);
        m.check(25, "在顶栏显示当前桌面", c.show_topbar_desktop_widget);
        m.check(26, "切换时显示提示", c.show_desktop_switch_hud);
        if c.enable_virtual_desktops {
            m.add(2, "窗口总览     Win+Tab");
            m.add(5, "新建桌面");
            m.add(6, "关闭当前桌面");
            m.add(10, "将所有窗口移到当前桌面");
        }
        m.sep();
        m.add(11, "退出 DeskBoxes");
        let cmd = m.show(self.host);
        let c = &mut self.cfg;
        match cmd {
            1..=11 => {
                self.command(cmd);
                return;
            }
            20 => {
                self.edit(Edit::New(None));
                return;
            }
            21 => {
                c.show_public_desktop = !c.show_public_desktop;
                let _ = self.scanner.refresh.send(c.show_public_desktop);
            }
            22 => c.hide_win_rust_desktop_icons = !c.hide_win_rust_desktop_icons,
            23 => c.auto_classify_new_items = !c.auto_classify_new_items,
            24 => {
                c.enable_virtual_desktops = !c.enable_virtual_desktops;
                keys::enable(c.enable_virtual_desktops);
                if !c.enable_virtual_desktops {
                    self.desks.gather();
                    self.hide_view();
                }
            }
            25 => c.show_topbar_desktop_widget = !c.show_topbar_desktop_widget,
            26 => c.show_desktop_switch_hud = !c.show_desktop_switch_hud,
            30..=33 => c.theme_preset = THEMES[cmd - 30].into(),
            125..=200 => c.box_opacity = (cmd - 100) as f64 / 100.,
            324..=364 => c.icon_size = (cmd - 300) as i32,
            409..=416 => c.font_size = (cmd - 400) as i32,
            1000.. => c.tile(screens[cmd - 1000]),
            _ => return,
        }
        self.apply();
    }
    pub fn box_menu(&mut self, i: usize, item: Option<usize>) {
        let m = Menu::new();
        let screens = monitors();
        let g = &self.cfg.boxes[i];
        if let Some(j) = item {
            m.add(1, "打开");
            m.add(2, "打开所在文件夹");
            m.add(3, "以管理员身份运行…");
            m.add(4, "重命名文件…");
            m.add(5, "属性");
            m.add(6, "移到回收站…");
            let groups = Menu::new();
            for (k, b) in self.cfg.boxes.iter().enumerate() {
                groups.check(k + 1000, &b.title, k == i);
            }
            groups.sep();
            groups.add(7, "新建分区并移入…");
            groups.add(8, "恢复自动分类");
            m.sub("移动到分区", groups);
            m.sep();
            match m.show(self.host) {
                1 => launch(&self.boxes.items[j].path, "open"),
                2 => launch(self.boxes.items[j].path.parent().unwrap(), "open"),
                3 => launch(&self.boxes.items[j].path, "runas"),
                4 => self.edit(Edit::File(j)),
                5 => unsafe {
                    let p = wide(&self.boxes.items[j].path);
                    let mut info = SHELLEXECUTEINFOW {
                        cbSize: size_of::<SHELLEXECUTEINFOW>() as _,
                        lpFile: p.as_ptr(),
                        lpVerb: w!("properties"),
                        fMask: SEE_MASK_INVOKEIDLIST,
                        nShow: SW_SHOW,
                        ..Default::default()
                    };
                    ShellExecuteExW(&mut info);
                },
                6 => unsafe {
                    let mut p = wide(&self.boxes.items[j].path);
                    p.push(0);
                    let mut op = SHFILEOPSTRUCTW {
                        wFunc: FO_DELETE,
                        pFrom: p.as_ptr(),
                        fFlags: FOF_ALLOWUNDO as _,
                        ..Default::default()
                    };
                    if MessageBoxW(
                        null_mut(),
                        w!("将所选桌面项目移到回收站？"),
                        w!("DeskBoxes"),
                        MB_YESNO | MB_DEFBUTTON2,
                    ) == IDYES
                    {
                        SHFileOperationW(&mut op);
                        self.refresh();
                    }
                },
                7 => self.edit(Edit::New(Some(j))),
                k @ (8 | 1000..) => {
                    self.cfg
                        .assign(&self.boxes.items[j].key, k.checked_sub(1000));
                    self.save();
                    self.regroup();
                }
                _ => {}
            }
            return;
        }
        m.add(1, "重命名分区…");
        m.add(2, "搜索分区…");
        m.add(3, "新建分区…");
        let rules = Menu::new();
        rules.add(4, "关键词…");
        rules.add(5, "扩展名…");
        rules.check(6, "接收文件夹", g.rule.match_folders);
        rules.check(7, "接收未分类项目", g.is_default_fallback);
        m.sub("分类规则", rules);
        for (j, label) in ["按名称排序", "按类型排序", "按修改日期排序"]
            .iter()
            .enumerate()
        {
            m.check(j + 10, label, ["name", "type", "date"][j] == g.sort_mode);
        }
        let mm = Menu::new();
        for (j, [_, _, w, h]) in screens.iter().enumerate() {
            mm.add(j + 100, &format!("显示器 {}   {w} × {h}", j + 1));
        }
        m.sub("移动分区到", mm);
        m.add(13, "自适应高度");
        if self.cfg.boxes.len() > 1 {
            m.add(14, "移除分区，保留文件");
        }
        m.sep();
        m.add(15, "DeskBoxes 设置…");
        let k = m.show(self.host);
        match k {
            1..=5 => {
                self.edit(match k {
                    1 => Edit::Title(i),
                    2 => Edit::Filter(i),
                    3 => Edit::New(None),
                    4 => Edit::Keywords(i),
                    _ => Edit::Ext(i),
                });
                return;
            }
            6 => self.cfg.boxes[i].rule.match_folders = !g.rule.match_folders,
            7 => {
                for (j, b) in self.cfg.boxes.iter_mut().enumerate() {
                    b.is_default_fallback = j == i;
                }
            }
            10..=12 => self.cfg.boxes[i].sort_mode = ["name", "type", "date"][k - 10].into(),
            13 => {
                let (cols, _, h) = self.grid(i);
                self.cfg.boxes[i].height =
                    (44 + (self.boxes.groups[i].len() as i32 + cols - 1) / cols * h)
                        .clamp(110, monitor(self.boxes.handles[i])[3]) as f64;
            }
            14 => {
                let b = self.cfg.boxes.remove(i);
                self.cfg.manual_assignments.retain(|_, v| *v != b.id);
                self.boxes.filter.remove(i);
                self.boxes.scroll.remove(i);
            }
            15 => {
                self.settings();
                return;
            }
            100.. => {
                let [x, y, _, _] = screens[k - 100];
                let b = &mut self.cfg.boxes[i];
                b.x = (x + 30) as f64;
                b.y = (y + 30) as f64;
            }
            _ => return,
        }
        self.apply();
    }
}
