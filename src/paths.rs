//! Where BoardBrowser keeps its files: %LocalAppData%\BoardBrowser, or the
//! folder in the BB_DATA_DIR environment variable (used by the tests).

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Paths {
    pub root: PathBuf,
    pub workspace: PathBuf,
    pub snapshots: PathBuf,
    pub fonts: PathBuf,
    pub webview: PathBuf,
}

impl Paths {
    pub fn resolve() -> std::io::Result<Paths> {
        let root = match std::env::var_os("BB_DATA_DIR") {
            Some(d) if !d.is_empty() => PathBuf::from(d),
            _ => std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("BoardBrowser"),
        };
        let p = Paths {
            workspace: root.join("workspace.json"),
            snapshots: root.join("snapshots"),
            fonts: root.join("fonts"),
            webview: root.join("WebView2"),
            root,
        };
        for d in [&p.root, &p.snapshots, &p.fonts, &p.webview] {
            std::fs::create_dir_all(d)?;
        }
        Ok(p)
    }

    pub fn snapshot(&self, id: &str) -> Option<PathBuf> {
        bb_core::workspace::is_valid_id(id).then(|| self.snapshots.join(format!("{id}.png")))
    }

    pub fn font(&self, file: &str) -> Option<PathBuf> {
        bb_core::workspace::is_valid_font_file(file).then(|| self.fonts.join(file))
    }
}
