use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "PascalCase")]
pub struct Rule {
    pub match_folders: bool,
    pub extensions: Vec<String>,
    pub keywords: Vec<String>,
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "PascalCase")]
pub struct Group {
    pub id: String,
    pub title: String,
    pub accent_color: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub is_collapsed: bool,
    pub sort_mode: String,
    pub is_default_fallback: bool,
    pub rule: Rule,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct Desktop {
    pub id: String,
    pub name: String,
}
#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Config {
    pub theme_preset: String,
    pub box_opacity: f64,
    pub icon_size: i32,
    pub font_size: i32,
    pub lock_boxes: bool,
    pub auto_classify_new_items: bool,
    pub show_public_desktop: bool,
    pub hide_win_rust_desktop_icons: bool,
    pub restore_icons_on_exit: bool,
    pub use_physical_coords: bool,
    pub enable_virtual_desktops: bool,
    pub show_topbar_desktop_widget: bool,
    pub show_desktop_switch_hud: bool,
    pub virtual_desktops: Vec<Desktop>,
    pub boxes: Vec<Group>,
    pub manual_assignments: BTreeMap<String, String>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            theme_preset: "smoky".into(),
            box_opacity: 0.52,
            icon_size: 36,
            font_size: 11,
            lock_boxes: false,
            auto_classify_new_items: true,
            show_public_desktop: true,
            hide_win_rust_desktop_icons: true,
            restore_icons_on_exit: true,
            use_physical_coords: true,
            enable_virtual_desktops: true,
            show_topbar_desktop_widget: true,
            show_desktop_switch_hud: true,
            virtual_desktops: (1..=3)
                .map(|n| Desktop {
                    id: format!("desk_{n}"),
                    name: format!("桌面 {n}"),
                })
                .collect(),
            boxes: vec![],
            manual_assignments: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

// Replace only a fully written file. Preserve the old config if parsing or writing fails.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}
impl Config {
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text.trim_start_matches('\u{feff}'))
    }
    pub fn read(path: &Path) -> io::Result<Self> {
        Ok(Self::from_json(&fs::read_to_string(path)?)?)
    }
    pub fn load(path: &Path, screen: [i32; 4]) -> io::Result<Self> {
        let mut cfg: Self = match fs::read_to_string(path) {
            Ok(s) => Self::from_json(&s)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e),
        };
        cfg.box_opacity = cfg.box_opacity.clamp(0.1, 1.);
        cfg.icon_size = cfg.icon_size.clamp(24, 64);
        cfg.font_size = cfg.font_size.clamp(9, 16);
        if cfg.virtual_desktops.is_empty() {
            cfg.virtual_desktops = Self::default().virtual_desktops;
        }
        if cfg.boxes.is_empty() {
            cfg.boxes = serde_json::from_str(include_str!("defaults.json"))?;
            cfg.tile(screen);
            cfg.save(path)?;
        }
        for b in &mut cfg.boxes {
            b.width = b.width.clamp(162., 8192.);
            b.height = b.height.clamp(110., 8192.);
        }
        Ok(cfg)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        write(path, &serde_json::to_vec_pretty(self)?)
    }
    pub fn tile(&mut self, [x, y, w, h]: [i32; 4]) {
        let count = self.boxes.len() as i32;
        let cols = count
            .min(if w >= 2024 {
                4
            } else if w >= 1224 {
                3
            } else {
                2
            })
            .max(1);
        let rows = ((count + cols - 1) / cols).max(1);
        let cw = (w - 16) / cols;
        let ch = ((h - 16) / rows).min(368);
        for (i, b) in self.boxes.iter_mut().enumerate() {
            let i = i as i32;
            b.x = (x + 12 + i % cols * cw) as f64;
            b.y = (y + 12 + i / cols * ch) as f64;
            b.width = (cw - 8).max(162) as f64;
            b.height = (ch - 8).max(110) as f64;
            b.is_collapsed = false;
        }
        self.use_physical_coords = true;
    }
    pub fn assign(&mut self, key: &str, dest: Option<usize>) {
        self.manual_assignments
            .retain(|k, _| !k.eq_ignore_ascii_case(key));
        if let Some(i) = dest {
            self.manual_assignments
                .insert(key.into(), self.boxes[i].id.clone());
        }
    }
    pub fn classify(&self, key: &str, dir: bool, ext: &str) -> usize {
        let find = |p: &dyn Fn(&Group) -> bool| self.boxes.iter().position(p);
        let name = key.get(2..).unwrap_or(key).to_lowercase();
        let manual = self
            .manual_assignments
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key));
        manual
            .and_then(|(_, id)| find(&|b| b.id == *id))
            .or_else(|| find(&|b| dir && b.rule.match_folders))
            .or_else(|| {
                find(&|b| {
                    b.rule
                        .keywords
                        .iter()
                        .any(|k| !k.trim().is_empty() && name.contains(&k.trim().to_lowercase()))
                })
            })
            .or_else(|| {
                find(&|b| {
                    !dir && !ext.is_empty()
                        && b.rule
                            .extensions
                            .iter()
                            .any(|e| ext.eq_ignore_ascii_case(e.trim().trim_start_matches('.')))
                })
            })
            .or_else(|| find(&|b| b.is_default_fallback))
            .unwrap_or(0)
    }
    pub fn add_desktop(&mut self) -> usize {
        let i = self.virtual_desktops.len();
        let mut id = i + 1;
        while self
            .virtual_desktops
            .iter()
            .any(|d| d.id == format!("desk_{id}"))
        {
            id += 1;
        }
        self.virtual_desktops.push(Desktop {
            id: format!("desk_{id}"),
            name: format!("桌面 {}", i + 1),
        });
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_layout_and_rules() {
        let mut c:Config=serde_json::from_str(r##"{"HideWinRustDesktopIcons":false,"GuardReplaceExplorer":false,"Boxes":[{"Id":"one","X":-500.5,"Rule":{"Extensions":[".docx"]}},{"Id":"two","Rule":{"Keywords":["Lab"]}},{"Id":"three","IsDefaultFallback":true,"Rule":{"MatchFolders":true}}],"ManualAssignments":{"U:Lab.docx":"one"}}"##).unwrap();
        assert_eq!(c.classify("U:lab.docx", false, "docx"), 0);
        c.assign("U:lab.docx", None);
        assert_eq!(c.classify("U:lab.docx", false, "docx"), 1);
        assert_eq!(c.classify("P:lab.docx", true, ""), 2);
        assert_eq!(c.classify("U:other.docx", false, "DOCX"), 0);
        assert_eq!(c.classify("U:x", false, ""), 2);
        assert!(!c.hide_win_rust_desktop_icons);
        let v = serde_json::to_value(c).unwrap();
        assert_eq!(v["GuardReplaceExplorer"], false);
        assert_eq!(v["Boxes"][0]["X"], -500.5);
    }
    #[test]
    fn default_boxes_fit_secondary_monitor() {
        let mut c = Config {
            boxes: serde_json::from_str(include_str!("defaults.json")).unwrap(),
            ..Config::default()
        };
        c.tile([-1920, -400, 1920, 1040]);
        assert_eq!(c.boxes.len(), 7);
        for b in &c.boxes {
            assert!(b.x < 0. && b.x + b.width <= 0. && b.y + b.height <= 640.);
        }
    }
}
