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
    /// Put cards nobody used for this long to sleep; 0 turns it off.
    pub auto_sleep_minutes: u32,
    /// Most cards awake at once; 0 means no limit.
    pub max_awake: u32,
    /// Below this board zoom, cards show a picture instead of the live page.
    pub snapshot_zoom: f64,
    pub show_minimap: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: "en".into(),
            dir: "auto".into(),
            search_engine: "google".into(),
            custom_search: String::new(),
            font: String::new(),
            fonts: Vec::new(),
            auto_sleep_minutes: 15,
            max_awake: 6,
            snapshot_zoom: 0.35,
            show_minimap: true,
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
        s.auto_sleep_minutes = s.auto_sleep_minutes.min(24 * 60);
        s.max_awake = s.max_awake.min(100);
        s.snapshot_zoom = finite_or(s.snapshot_zoom, 0.35).clamp(0.0, 1.0);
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
