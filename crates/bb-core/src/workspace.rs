//! workspace.json: open cards, board pan/zoom and settings.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MIN_ZOOM: f64 = 0.1;
pub const MAX_ZOOM: f64 = 3.0;
pub const MIN_CARD_W: f64 = 320.0;
pub const MIN_CARD_H: f64 = 200.0;
pub const MAX_CARD_SIZE: f64 = 10000.0;
const MAX_COORD: f64 = 1.0e7;
const MAX_URL: usize = 8192;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    pub id: String,
    /// Empty: the card shows the start page and has no web view yet.
    pub url: String,
    pub title: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub z: i64,
    pub sleeping: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FontEntry {
    /// CSS font-family name.
    pub family: String,
    /// File name inside the fonts folder.
    pub file: String,
}

impl Default for FontEntry {
    fn default() -> Self {
        Self {
            family: String::new(),
            file: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "en" or "fa".
    pub lang: String,
    /// "auto" (from the language), "ltr" or "rtl".
    pub dir: String,
    pub search_engine: String,
    pub custom_search: String,
    /// UI font family; empty means the system font.
    pub font: String,
    /// Fonts the user loaded from files.
    pub fonts: Vec<FontEntry>,
    /// Put cards nobody used for `auto_sleep_minutes` to sleep. Off unless the
    /// user ticks it: pages stay live.
    pub auto_sleep: bool,
    pub auto_sleep_minutes: u32,
    /// Keep at most `max_awake` cards awake. Off unless ticked.
    pub limit_awake: bool,
    pub max_awake: u32,
    /// Below `snapshot_zoom`, cards show a still picture instead of the live
    /// page. Off unless ticked.
    pub low_zoom_pictures: bool,
    pub snapshot_zoom: f64,
    pub show_minimap: bool,
    /// Missing (0) in files written by v0.1, whose defaults slept and froze
    /// pages and showed the minimap.
    #[serde(default)]
    pub settings_version: u32,
}

/// Settings written by this version.
pub const SETTINGS_VERSION: u32 = 2;

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: "en".into(),
            dir: "auto".into(),
            search_engine: "google".into(),
            custom_search: String::new(),
            font: String::new(),
            fonts: Vec::new(),
            auto_sleep: false,
            auto_sleep_minutes: 15,
            limit_awake: false,
            max_awake: 6,
            low_zoom_pictures: false,
            snapshot_zoom: 0.35,
            show_minimap: false,
            settings_version: SETTINGS_VERSION,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Workspace {
    pub version: u32,
    pub view: View,
    pub cards: Vec<Card>,
    pub settings: Settings,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            version: 1,
            view: View::default(),
            cards: Vec::new(),
            settings: Settings::default(),
        }
    }
}

fn finite_or(v: f64, d: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        d
    }
}

fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// A safe id: letters, digits, '-' and '_' only.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Workspace {
    /// Repair anything a hand-edited or old file could get wrong.
    pub fn sanitize(&mut self) {
        self.version = 1;
        let v = &mut self.view;
        v.zoom = finite_or(v.zoom, 1.0).clamp(MIN_ZOOM, MAX_ZOOM);
        v.x = finite_or(v.x, 0.0).clamp(-MAX_COORD, MAX_COORD);
        v.y = finite_or(v.y, 0.0).clamp(-MAX_COORD, MAX_COORD);

        let mut seen = std::collections::HashSet::new();
        let mut n = 0u32;
        for c in &mut self.cards {
            if !is_valid_id(&c.id) || seen.contains(&c.id) {
                loop {
                    n += 1;
                    let id = format!("card-{n}");
                    if !seen.contains(&id) {
                        c.id = id;
                        break;
                    }
                }
            }
            seen.insert(c.id.clone());
            c.x = finite_or(c.x, 0.0).clamp(-MAX_COORD, MAX_COORD);
            c.y = finite_or(c.y, 0.0).clamp(-MAX_COORD, MAX_COORD);
            c.w = finite_or(c.w, 960.0).clamp(MIN_CARD_W, MAX_CARD_SIZE);
            c.h = finite_or(c.h, 640.0).clamp(MIN_CARD_H, MAX_CARD_SIZE);
            c.url = if c.url.len() > MAX_URL {
                String::new()
            } else {
                clean_text(&c.url, MAX_URL)
            };
            c.title = clean_text(&c.title, 300);
            if c.url.is_empty() {
                c.sleeping = false;
            }
        }
        // Keep the stacking order but make it 1..n.
        let mut order: Vec<usize> = (0..self.cards.len()).collect();
        order.sort_by_key(|&i| self.cards[i].z);
        for (rank, i) in order.into_iter().enumerate() {
            self.cards[i].z = rank as i64 + 1;
        }

        let s = &mut self.settings;
        if s.lang != "fa" {
            s.lang = "en".into();
        }
        if !matches!(s.dir.as_str(), "auto" | "ltr" | "rtl") {
            s.dir = "auto".into();
        }
        if s.search_engine.is_empty() {
            s.search_engine = "google".into();
        }
        s.custom_search = clean_text(&s.custom_search, 2048);
        s.font = clean_text(&s.font, 100);
        s.fonts
            .retain(|f| is_valid_font_file(&f.file) && !f.family.trim().is_empty());
        for f in &mut s.fonts {
            f.family = clean_text(&f.family, 100);
        }
        if s.settings_version < SETTINGS_VERSION {
            // v0.1 put pages to sleep and froze them by default, and showed
            // the minimap. Now pages stay live unless the user ticks a box.
            s.auto_sleep = false;
            s.limit_awake = false;
            s.low_zoom_pictures = false;
            s.show_minimap = false;
            s.settings_version = SETTINGS_VERSION;
        }
        if s.auto_sleep_minutes == 0 {
            s.auto_sleep_minutes = 15;
        }
        s.auto_sleep_minutes = s.auto_sleep_minutes.min(24 * 60);
        if s.max_awake == 0 {
            s.max_awake = 6;
        }
        s.max_awake = s.max_awake.min(100);
        let z = finite_or(s.snapshot_zoom, 0.35);
        s.snapshot_zoom = if z <= 0.0 { 0.35 } else { z.clamp(0.05, 1.0) };
    }

    /// Minutes before an unused card sleeps, or 0 when that is off.
    pub fn auto_sleep_minutes(&self) -> u32 {
        if self.settings.auto_sleep {
            self.settings.auto_sleep_minutes
        } else {
            0
        }
    }

    /// Most cards awake at once, or 0 for no limit.
    pub fn max_awake(&self) -> u32 {
        if self.settings.limit_awake {
            self.settings.max_awake
        } else {
            0
        }
    }

    /// Read a workspace. A missing file gives the default; a broken one is
    /// kept beside it as workspace.corrupt-<n>.json and the default is used.
    pub fn load(path: &Path) -> Workspace {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => return Workspace::default(),
        };
        match serde_json::from_str::<Workspace>(&text) {
            Ok(mut w) => {
                w.sanitize();
                w
            }
            Err(_) => {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let backup = path.with_file_name(format!("workspace.corrupt-{stamp}.json"));
                let _ = std::fs::rename(path, backup);
                Workspace::default()
            }
        }
    }

    /// Write atomically: a temporary file, then a rename over the old one.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp: PathBuf = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }
}

/// Font files the app accepts and stores.
pub fn is_valid_font_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let ok_ext = [".ttf", ".otf", ".woff", ".woff2"]
        .iter()
        .any(|e| lower.ends_with(e));
    ok_ext
        && name.len() <= 120
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
}

/// A safe file name for a font the user picked, keeping its extension.
pub fn safe_font_file_name(original: &str) -> Option<String> {
    let base = original.rsplit(['/', '\\']).next().unwrap_or(original);
    let lower = base.to_ascii_lowercase();
    let ext = [".woff2", ".woff", ".ttf", ".otf"]
        .into_iter()
        .find(|e| lower.ends_with(e))?;
    let stem = &base[..base.len() - ext.len()];
    let mut clean: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    clean = clean.trim_matches('_').chars().take(80).collect();
    if clean.is_empty() {
        clean = "font".into();
    }
    Some(format!("{clean}{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bb-core-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn round_trip() {
        let dir = tmp_dir("rt");
        let path = dir.join("workspace.json");
        let mut w = Workspace::default();
        w.view = View {
            x: 12.5,
            y: -3.0,
            zoom: 0.5,
        };
        w.cards.push(Card {
            id: "a1".into(),
            url: "https://github.com".into(),
            title: "GitHub".into(),
            x: 10.0,
            y: 20.0,
            w: 800.0,
            h: 600.0,
            z: 1,
            sleeping: true,
        });
        w.settings.lang = "fa".into();
        w.save(&path).unwrap();
        let back = Workspace::load(&path);
        assert_eq!(back, w);
        assert!(!dir.join("workspace.json.tmp").exists());
    }

    #[test]
    fn defaults_keep_pages_live() {
        let w = Workspace::default();
        assert_eq!(w.settings.search_engine, "google");
        assert!(!w.settings.show_minimap);
        assert!(!w.settings.low_zoom_pictures);
        assert_eq!(w.auto_sleep_minutes(), 0);
        assert_eq!(w.max_awake(), 0);
    }

    #[test]
    fn v01_settings_are_migrated() {
        // A v0.1 file: auto-sleep 15, cap 6, pictures below 35%, minimap on.
        let text = r#"{"version":1,"view":{"x":0,"y":0,"zoom":1},"cards":[],
            "settings":{"lang":"fa","searchEngine":"bing","autoSleepMinutes":15,
            "maxAwake":6,"snapshotZoom":0.35,"showMinimap":true}}"#;
        let mut w: Workspace = serde_json::from_str(text).unwrap();
        assert_eq!(w.settings.settings_version, 0);
        w.sanitize();
        let s = &w.settings;
        assert!(!s.show_minimap && !s.low_zoom_pictures && !s.auto_sleep && !s.limit_awake);
        assert_eq!(s.settings_version, SETTINGS_VERSION);
        assert_eq!((s.lang.as_str(), s.search_engine.as_str()), ("fa", "bing"));
        assert_eq!(w.auto_sleep_minutes(), 0);
        assert_eq!(w.max_awake(), 0);
    }

    #[test]
    fn ticked_options_survive_save_and_load() {
        let dir = tmp_dir("ticked");
        let path = dir.join("workspace.json");
        let mut w = Workspace::default();
        w.settings.auto_sleep = true;
        w.settings.auto_sleep_minutes = 8;
        w.settings.limit_awake = true;
        w.settings.max_awake = 2;
        w.settings.low_zoom_pictures = true;
        w.settings.show_minimap = true;
        w.save(&path).unwrap();
        let back = Workspace::load(&path);
        assert_eq!(back, w);
        assert_eq!(back.auto_sleep_minutes(), 8);
        assert_eq!(back.max_awake(), 2);
    }

    #[test]
    fn missing_file_gives_default() {
        let dir = tmp_dir("missing");
        assert_eq!(
            Workspace::load(&dir.join("nope.json")),
            Workspace::default()
        );
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let dir = tmp_dir("corrupt");
        let path = dir.join("workspace.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Workspace::load(&path), Workspace::default());
        assert!(!path.exists());
        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("workspace.corrupt-")
            })
            .collect();
        assert_eq!(backups.len(), 1);
    }

    #[test]
    fn sanitize_repairs_bad_values() {
        let json = r#"{
            "view": {"x": 1e300, "y": 0, "zoom": 50},
            "cards": [
              {"id": "x", "url": "https://a.com", "w": 5, "h": 99999, "z": 9},
              {"id": "x", "url": "", "sleeping": true, "z": 3},
              {"id": "../evil", "z": -1}
            ],
            "settings": {"lang": "de", "dir": "sideways", "snapshotZoom": 7,
                         "fonts": [{"family": "A", "file": "../a.ttf"}, {"family": "B", "file": "b.woff2"}]},
            "unknownField": true
        }"#;
        let mut w: Workspace = serde_json::from_str(json).unwrap();
        w.sanitize();
        assert_eq!(w.view.zoom, MAX_ZOOM);
        assert!(w.view.x <= MAX_COORD);
        assert_eq!(w.cards[0].w, MIN_CARD_W);
        assert_eq!(w.cards[0].h, MAX_CARD_SIZE);
        let ids: std::collections::HashSet<_> = w.cards.iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids.len(), 3);
        assert!(w.cards.iter().all(|c| is_valid_id(&c.id)));
        assert!(!w.cards[1].sleeping, "a card with no page cannot sleep");
        assert_eq!(
            w.cards.iter().map(|c| c.z).collect::<Vec<_>>(),
            vec![3, 2, 1]
        );
        assert_eq!(w.settings.lang, "en");
        assert_eq!(w.settings.dir, "auto");
        assert_eq!(w.settings.snapshot_zoom, 1.0);
        assert_eq!(w.settings.fonts.len(), 1);
        assert_eq!(w.settings.fonts[0].file, "b.woff2");
    }

    #[test]
    fn font_names() {
        assert_eq!(
            safe_font_file_name("C:\\Fonts\\Vazirmatn-Regular.ttf").unwrap(),
            "Vazirmatn-Regular.ttf"
        );
        assert_eq!(safe_font_file_name("وزیر متن.WOFF2").unwrap(), "font.woff2");
        assert_eq!(
            safe_font_file_name("my font (1).otf").unwrap(),
            "my_font__1.otf"
        );
        assert!(safe_font_file_name("evil.exe").is_none());
        assert!(is_valid_font_file("a.ttf"));
        assert!(!is_valid_font_file("../a.ttf"));
        assert!(!is_valid_font_file("a.ttf.exe"));
    }
}
