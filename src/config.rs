use crate::desktop::Screen;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Deserialize, Serialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub scene: usize,
    pub lyrics: String,
    pub background: bool,
    pub any: bool,
    pub desktop: bool,
    pub all: bool,
    pub automatic: bool,
    pub rest_covered: bool,
    pub screens: Vec<String>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            scene: 0,
            lyrics: "wall".into(),
            background: true,
            any: false,
            desktop: false,
            all: false,
            automatic: false,
            rest_covered: true,
            screens: vec![],
        }
    }
}
const MODES: [&str; 4] = ["wall", "sleeve", "subtitles", "off"];
impl Config {
    pub fn read(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        // The Windows PowerShell settings file may have a UTF-8 BOM.
        let mut c: Self =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
        if c.scene > 2 {
            c.scene = 0
        }
        if !MODES.contains(&c.lyrics.as_str()) {
            c.lyrics = "wall".into()
        }
        c
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(self)?)?;
        fs::rename(tmp, path)
    }
    pub fn selected(&self, s: &Screen, all: &[Screen]) -> bool {
        self.all
            || self.screens.contains(&s.id)
            || (s.primary && !all.iter().any(|d| self.screens.contains(&d.id)))
    }
    pub fn apply(&mut self, cmd: &str, screens: &[Screen]) -> bool {
        let (name, value) = cmd.split_once(':').unwrap_or((cmd, ""));
        let index = value.parse::<usize>().unwrap_or(usize::MAX);
        match name {
            "scene" if index < 3 => self.scene = index,
            "lyrics" if MODES.contains(&value) => self.lyrics = value.into(),
            "desktop" => self.desktop = !self.desktop,
            "automatic" => {
                self.automatic = !self.automatic;
                if self.automatic && self.lyrics == "off" {
                    self.lyrics = "wall".into()
                }
            }
            "background" => self.background = !self.background,
            "restCovered" => self.rest_covered = !self.rest_covered,
            "any" => self.any = !self.any,
            "all" => self.all = true,
            "screen" if index < screens.len() => {
                let id = &screens[index].id;
                let mut ids: Vec<_> = screens
                    .iter()
                    .filter(|s| !self.all && self.selected(s, screens))
                    .map(|s| s.id.clone())
                    .collect();
                if ids.contains(id) && ids.len() > 1 {
                    ids.retain(|s| s != id)
                } else if !ids.contains(id) {
                    ids.push(id.clone())
                }
                self.screens = ids;
                self.all = false;
            }
            _ => return false,
        }
        true
    }
}
#[test]
fn migrate() {
    let mut c: Config =
        serde_json::from_str(r#"{"scene":1,"automatic":true,"restCovered":false,"desktop":true}"#)
            .unwrap();
    assert!(c.automatic && c.desktop && !c.rest_covered && c.background);
    assert!(!c.apply("scene:3", &[]));
    assert!(c.apply("lyrics:sleeve", &[]));
    assert_eq!(c.lyrics, "sleeve");
}
