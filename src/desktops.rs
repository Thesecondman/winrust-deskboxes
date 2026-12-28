use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Hidden {
    handle: usize,
    pid: u32,
    minimized: bool,
}
const TAG: windows_sys::core::PCWSTR = w!("WinRust.DeskBoxes.Hidden.1");
impl Hidden {
    fn hwnd(self) -> HWND {
        self.handle as HWND
    }
    fn valid(self) -> bool {
        unsafe {
            pid(self.hwnd()) == self.pid && GetPropW(self.hwnd(), TAG) as usize == self.pid as usize
        }
    }
    fn restore(self) {
        unsafe {
            if !self.valid() {
                return;
            }
            let h = self.hwnd();
            if IsWindowVisible(h) == 0 {
                let cmd = if self.minimized {
                    SW_SHOWMINNOACTIVE
                } else {
                    SW_SHOWNA
                };
                if IsHungAppWindow(h) != 0 {
                    ShowWindowAsync(h, cmd);
                } else {
                    ShowWindow(h, cmd);
                    if !self.minimized {
                        ShowOwnedPopups(h, 1);
                    }
                }
            }
            RemovePropW(h, TAG);
        }
    }
}
#[derive(Clone)]
pub struct Task {
    pub h: HWND,
    pub pid: u32,
    pub title: String,
    pub exe: String,
    pub desk: usize,
    pub pinned: bool,
}
impl Task {
    pub fn valid(&self) -> bool {
        pid(self.h) == self.pid
    }
}
pub fn pid(h: HWND) -> u32 {
    let mut n = 0;
    unsafe { GetWindowThreadProcessId(h, &mut n) };
    n
}
pub fn exe_path(id: u32) -> String {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if p.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(p);
        if ok == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}
pub fn exe_name(id: u32) -> String {
    exe_path(id).rsplit('\\').next().unwrap_or_default().into()
}
unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> i32 {
    unsafe {
        let id = pid(h);
        if id == 0 || id == std::process::id() || IsWindowVisible(h) == 0 {
            return 1;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_APPWINDOW == 0
            && (ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) != 0
                || !GetWindow(h, GW_OWNER).is_null())
        {
            return 1;
        }
        let mut class = [0u16; 180];
        let n = GetClassNameW(h, class.as_mut_ptr(), 180);
        let cls = String::from_utf16_lossy(&class[..n as usize]);
        if matches!(
            cls.as_str(),
            "" | "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "topbar"
                | "Windows.UI.Core.CoreWindow"
                | "XamlExplorerHostIslandWindow"
                | "TApplication"
                | "Dwm"
                | "ApplicationManager_ImmersiveShellWindow"
        ) || cls.contains("TrayIconMessageWindow")
        {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, (&mut cloaked as *mut u32).cast(), 4);
        if cloaked != 0 || GetWindowTextLengthW(h) == 0 {
            return 1;
        }
        let mut rect = RECT::default();
        GetWindowRect(h, &mut rect);
        if IsIconic(h) == 0 && (rect.right - rect.left < 2 || rect.bottom - rect.top < 2) {
            return 1;
        }
        let exe = exe_name(id);
        if matches!(
            exe.to_lowercase().as_str(),
            "" | "topbar.exe"
                | "rs-shell.exe"
                | "rs-launcher.exe"
                | "reshell.exe"
                | "rusty-lyrics.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "textinputhost.exe"
                | "searchhost.exe"
                | "lockapp.exe"
        ) {
            return 1;
        }
        let title = caption(h);
        if title.is_empty() || title == "Windows 输入体验" {
            return 1;
        }
        (*(data as *mut Vec<Task>)).push(Task {
            h,
            pid: id,
            title,
            exe,
            desk: 0,
            pinned: false,
        });
        1
    }
}
#[derive(Default)]
pub struct Desktops {
    pub current: usize,
    pub last: usize,
    pub tasks: Vec<Task>,
    hidden: Vec<Hidden>,
    pub ledger: PathBuf,
}
impl Desktops {
    pub fn recover(&mut self) -> io::Result<()> {
        if self.ledger.exists() {
            let list: Vec<Hidden> = serde_json::from_slice(&fs::read(&self.ledger)?)?;
            for row in list {
                row.restore();
            }
            fs::remove_file(&self.ledger)?;
        }
        Ok(())
    }
    pub fn scan(&mut self) {
        unsafe {
            let mut visible = Vec::<Task>::new();
            EnumWindows(Some(collect), (&mut visible as *mut Vec<Task>) as _);
            let mut seen = HashSet::new();
            for t in &mut visible {
                seen.insert(t.h);
                t.desk = self.current;
                if let Some(prev) = self.tasks.iter().find(|p| p.h == t.h && p.pid == t.pid) {
                    t.pinned = prev.pinned;
                }
            }
            self.hidden
                .retain(|r| r.valid() && !seen.contains(&r.hwnd()));
            for t in self.tasks.drain(..) {
                if self
                    .hidden
                    .iter()
                    .any(|r| r.hwnd() == t.h && r.pid == t.pid)
                {
                    visible.push(t);
                }
            }
            self.tasks = visible;
        }
    }
    // Persist the union first. A window property dies with its HWND, so stale handles are never restored.
    pub fn switch(&mut self, target: usize) -> io::Result<()> {
        unsafe {
            let mut add = Vec::new();
            for t in &self.tasks {
                if t.valid()
                    && !t.pinned
                    && t.desk != target
                    && IsWindowVisible(t.h) != 0
                    && IsHungAppWindow(t.h) == 0
                {
                    add.push(Hidden {
                        pid: t.pid,
                        handle: t.h as usize,
                        minimized: IsIconic(t.h) != 0,
                    });
                }
            }
            if !add.is_empty() {
                let mut all = self.hidden.clone();
                all.extend_from_slice(&add);
                model::write(&self.ledger, &serde_json::to_vec(&all)?)?;
            }
            for r in add {
                let h = r.hwnd();
                if IsHungAppWindow(h) == 0
                    && pid(h) == r.pid
                    && SetPropW(h, TAG, r.pid as usize as HANDLE) != 0
                {
                    ShowOwnedPopups(h, 0);
                    ShowWindow(h, SW_HIDE);
                    self.hidden.push(r);
                }
            }
            let mut keep = Vec::new();
            let mut restore = Vec::new();
            for r in self.hidden.drain(..) {
                let stay = self
                    .tasks
                    .iter()
                    .any(|t| t.h == r.hwnd() && t.desk != target && !t.pinned);
                if stay {
                    keep.push(r);
                } else {
                    restore.push(r);
                }
            }
            for r in restore.into_iter().rev() {
                r.restore();
            }
            self.hidden = keep;
            if target != self.current {
                self.last = self.current;
                self.current = target;
            }
            if self.hidden.is_empty() {
                let _ = fs::remove_file(&self.ledger);
            }
            Ok(())
        }
    }
    pub fn gather(&mut self) {
        for r in self.hidden.drain(..) {
            r.restore();
        }
        for t in &mut self.tasks {
            t.desk = self.current;
        }
        let _ = fs::remove_file(&self.ledger);
    }
    pub fn remove(&mut self, i: usize) {
        let remap = |v: usize| if v >= i { v.saturating_sub(1) } else { v };
        for t in &mut self.tasks {
            t.desk = remap(t.desk);
        }
        self.current = remap(self.current);
        self.last = remap(self.last);
    }
}
impl App {
    pub fn step(&self, delta: isize) -> usize {
        (self.desks.current as isize + delta).rem_euclid(self.cfg.virtual_desktops.len() as isize)
            as usize
    }
    pub fn jump(&mut self, to: usize, focus: Option<HWND>) {
        unsafe {
            if to >= self.cfg.virtual_desktops.len() {
                return;
            }
            if let Err(e) = self.desks.switch(to) {
                self.desks.gather();
                warn(&format!("不能写入窗口恢复记录，已取消切换。{e}"));
                return;
            }
            self.sync_pill();
            if self.overview.open {
                self.redraw_view();
                return;
            }
            let chosen = focus.or_else(|| {
                let dedicated = self
                    .desks
                    .tasks
                    .iter()
                    .find(|t| t.desk == to && t.valid() && IsIconic(t.h) == 0)
                    .or_else(|| self.desks.tasks.iter().find(|t| t.desk == to && t.valid()));
                dedicated
                    .or_else(|| {
                        self.desks
                            .tasks
                            .iter()
                            .find(|t| t.pinned && t.valid() && IsIconic(t.h) == 0)
                    })
                    .or_else(|| self.desks.tasks.iter().find(|t| t.pinned && t.valid()))
                    .map(|t| t.h)
            });
            if let Some(h) = chosen {
                focus_window(h);
            }
            if self.cfg.show_desktop_switch_hud {
                let [x, y, w, h] = monitor(GetForegroundWindow());
                SetWindowPos(
                    self.hud,
                    HWND_TOPMOST,
                    x + (w - 300) / 2,
                    y + h - 98,
                    300,
                    48,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                repaint(self.hud);
                SetTimer(self.host, 2, 1250, None);
            }
        }
    }
    pub fn close_desktop(&mut self, i: usize) {
        if self.cfg.virtual_desktops.len() > 1 {
            self.cfg.virtual_desktops.remove(i);
            self.desks.remove(i);
            self.save();
            self.jump(self.desks.current, None);
        }
    }
    pub fn pill(&self) -> String {
        let i = self.desks.current;
        format!(
            "▣ {} ({}/{})",
            self.cfg.virtual_desktops[i].name,
            i + 1,
            self.cfg.virtual_desktops.len()
        )
        .replace(['\n', '\r'], " ")
    }
    pub fn sync_pill(&self) {
        let s = if self.cfg.enable_virtual_desktops && self.cfg.show_topbar_desktop_widget {
            self.pill()
        } else {
            String::new()
        };
        let _ = model::write(&self.pill_path, format!("pill = {s}\n").as_bytes());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closing_desk_preserves_windows() {
        let mut d = Desktops {
            current: 1,
            last: 2,
            ..Default::default()
        };
        d.tasks = (0..3)
            .map(|desk| Task {
                h: null_mut(),
                pid: 0,
                title: String::new(),
                exe: String::new(),
                desk,
                pinned: desk == 2,
            })
            .collect();
        d.remove(1);
        assert_eq!((d.current, d.last), (0, 1));
        assert_eq!(
            d.tasks.iter().map(|t| t.desk).collect::<Vec<_>>(),
            [0, 0, 1]
        );
        assert!(d.tasks[2].pinned);
    }
}
