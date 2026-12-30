use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum Turn {
    #[default]
    Scroll,
    Vertical,
    Horizontal,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum Face {
    #[default]
    Serif,
    Sans,
    Kai,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Appearance {
    pub sidebar: bool,
    pub list: bool,
    pub reverse: bool,
    pub spacing: f32,
    pub font: i32,
    pub face: Face,
    pub turn: Turn,
    pub margin: Option<u16>,
    pub indent: bool,
    pub paragraph_gap: bool,
    pub night: bool,
    pub fit_width: bool,
    pub rtl: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            sidebar: true,
            list: false,
            reverse: false,
            spacing: 1.85,
            font: 21,
            face: Face::Serif,
            turn: Turn::Scroll,
            margin: None,
            indent: false,
            paragraph_gap: false,
            night: false,
            fit_width: false,
            rtl: false,
        }
    }
}

impl Appearance {
    pub fn load(root: &Path) -> Self {
        let path = root.join("appearance.json");
        let mut prefs: Self = std::fs::metadata(&path)
            .ok()
            .filter(|info| info.is_file() && info.len() <= 4096)
            .and_then(|_| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        prefs.font = prefs.font.clamp(10, 42);
        prefs.spacing = prefs.spacing.clamp(1.25, 2.5);
        prefs
    }

    /// Only the gutters are bounded. All remaining width belongs to the text.
    pub fn auto_margin(available: f32) -> f32 {
        (available * 0.06).round().clamp(14., 56.)
    }

    pub fn margin_for(&self, available: f32) -> f32 {
        self.margin
            .map_or_else(|| Self::auto_margin(available), f32::from)
            .clamp(6., Self::max_margin(available))
    }

    pub fn text_width(&self, available: f32) -> f32 {
        (available - 2. * self.margin_for(available)).max(120.)
    }

    pub fn max_margin(available: f32) -> f32 {
        // Leave room for the text when a manually configured window shrinks.
        (available * 0.5 - 84.).floor().max(6.)
    }

    pub fn font_family(&self) -> &'static str {
        match (self.face, std::env::consts::OS) {
            (Face::Serif, "macos") => "Songti SC",
            (Face::Serif, "windows") => "SimSun",
            (Face::Serif, _) => "Noto Serif CJK SC",
            (Face::Sans, "macos") => "PingFang SC",
            (Face::Sans, "windows") => "Microsoft YaHei",
            (Face::Sans, _) => "Noto Sans CJK SC",
            (Face::Kai, "macos") => "Kaiti SC",
            (Face::Kai, "windows") => "KaiTi",
            (Face::Kai, _) => "AR PL UKai CN",
        }
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.persist(root.join("appearance.json"))?;
        Ok(())
    }
}

#[test]
fn keeps_settings_local_and_loads_old_or_damaged_files_safely() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("appearance.json");
    std::fs::write(&path, r#"{"night":true,"font":-73}"#)?;
    let mut prefs = Appearance::load(dir.path());
    assert!(prefs.night && prefs.sidebar);
    assert_eq!(prefs.font, 10);
    prefs.spacing = 2.1;
    prefs.save(dir.path())?;
    assert_eq!(Appearance::load(dir.path()), prefs);
    std::fs::write(&path, "incomplete")?;
    assert_eq!(Appearance::load(dir.path()), Appearance::default());
    Ok(())
}

#[test]
fn text_follows_available_width_and_respects_manual_gutters() {
    let mut prefs = Appearance::default();
    for (available, margin) in [
        (320., 19.),
        (720., 43.),
        (1204., 56.),
        (1444., 56.),
        (2560., 56.),
    ] {
        assert_eq!(prefs.margin_for(available), margin);
        assert!(available - margin * 2. >= available * 0.875);
    }
    prefs.margin = Some(112);
    assert_eq!(prefs.margin_for(1444.), 112.);
    assert_eq!(prefs.margin_for(320.), 76.);
    assert_eq!(prefs.margin_for(1444.), 112.);
    prefs.margin = None;
    assert_eq!(prefs.margin_for(1444.), 56.);
}
