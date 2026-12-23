use crate::color::Look;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    /// Folder holding the `.lueur` tracks.
    pub store: PathBuf,
    pub hue: HueConfig,
    pub wled: WledConfig,
    pub jellyfin: JellyfinConfig,
    pub login: LoginConfig,
    /// Jellyfin libraries lueur follows, with the folder where lueur sees them.
    pub libraries: Vec<Library>,
    /// Paths as seen by Jellyfin → paths as seen by lueur (on top of `libraries`).
    pub path_map: Vec<PathMap>,
    pub look: Look,
    /// Automatically analyze a film that is played without a track yet.
    pub auto_analyze: bool,
    /// Parallel analyses in the background queue (0 = 1).
    pub jobs: usize,
    /// Minutes between two automatic Scans (0 = off).
    pub auto_scan_minutes: u32,
    /// Videos whose path contains one of these (case-insensitive) are never analyzed.
    pub exclude: Vec<String>,
    pub sync: SyncConfig,
    pub analysis: AnalysisConfig,
    /// Off: the lights stay as they are, films don't take them over.
    pub lights_on: bool,
}

/// Signing in to the web UI with a Jellyfin account.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LoginConfig {
    /// Off: no sign-in, whoever reaches lueur can do everything.
    pub enabled: bool,
    /// What Jellyfin users who aren't admins may do.
    pub users: UserAccess,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UserAccess {
    /// They can't sign in.
    #[default]
    None,
    /// The Now and Look pages: tune the lights, switch them off.
    Restricted,
    /// Everything but the sign-in settings and Jellyfin's address and key.
    Full,
}

/// How hard background analyses may work.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct AnalysisConfig {
    /// Fastest decoding, in times real time (0 = no limit).
    pub max_speed: f32,
    /// Analyze only during this window; a film you ask for or play starts anyway.
    pub window: Option<Window>,
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self { max_speed: 10.0, window: None }
    }
}

/// A daily time window, in UTC minutes since midnight (the UI shows local
/// time). `start > end` wraps around midnight.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Window {
    pub start: u32,
    pub end: u32,
}

impl Window {
    pub fn contains(&self, minute: u32) -> bool {
        if self.start <= self.end {
            (self.start..self.end).contains(&minute)
        } else {
            minute >= self.start || minute < self.end
        }
    }
}

/// How the playback clock follows Jellyfin.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct SyncConfig {
    /// Learn how late each app's check-in time is, to start right after a play or seek.
    pub learn_report_delay: bool,
    /// Errors above this re-sync the clock at once (ms).
    pub jump_ms: f64,
    /// Errors above this are corrected gently (ms).
    pub drift_ms: f64,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self { learn_report_delay: true, jump_ms: 750.0, drift_ms: 100.0 }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            store: PathBuf::new(),
            hue: Default::default(),
            wled: Default::default(),
            jellyfin: Default::default(),
            login: Default::default(),
            libraries: Vec::new(),
            path_map: Vec::new(),
            look: Look::default(),
            auto_analyze: true,
            jobs: 1,
            auto_scan_minutes: 15,
            // Jellyfin and Radarr/Sonarr conventions for extras.
            exclude: ["-trailer", "/trailers/", "-sample", "/extras/", "/featurettes/", "/behind the scenes/"]
                .map(String::from)
                .to_vec(),
            sync: SyncConfig::default(),
            analysis: AnalysisConfig::default(),
            lights_on: true,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct HueConfig {
    pub bridge: String,
    pub username: String,
    pub clientkey: String,
    /// Entertainment area name or id.
    pub area: Option<String>,
    /// DTLS port (2100 on a real bridge).
    pub dtls_port: Option<u16>,
    /// Replacement REST URL (tests).
    pub base_url: Option<String>,
}

/// A WLED Strip around the TV and its Layout, seen from the couch.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct WledConfig {
    /// Controller IP or host (`:port` optional, DDP's 4048 otherwise). Set: the Strip replaces the Hue Area.
    pub host: String,
    /// The corner where the strip starts (LED 0).
    pub start: Corner,
    /// The way the strip runs from there.
    pub clockwise: bool,
    /// LEDs behind each side of the screen (0 = none).
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
    /// Gamma lueur encodes with. 1 = linear light, right for WLED's default
    /// (no gamma correction on real-time input); set WLED's own gamma (2.8)
    /// here if you turn its real-time correction on, for finer dark shades.
    pub gamma: f32,
}

impl Default for WledConfig {
    fn default() -> Self {
        Self {
            host: String::new(),
            start: Corner::BottomLeft,
            clockwise: true,
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
            gamma: 1.0,
        }
    }
}

/// A screen corner, clockwise from the bottom left.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    BottomLeft,
    TopLeft,
    TopRight,
    BottomRight,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct JellyfinConfig {
    pub url: String,
    pub api_key: String,
    /// Only follow one device or client (substring, e.g. "Apple TV").
    pub device: Option<String>,
}

/// One folder of a Jellyfin library: Jellyfin's path and lueur's path.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Library {
    pub name: String,
    pub jellyfin: String,
    pub path: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PathMap {
    pub from: String,
    pub to: String,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let mut c = if path.exists() {
            let s = std::fs::read_to_string(path)?;
            serde_json::from_str(&s).with_context(|| format!("reading {}", path.display()))?
        } else {
            Config::default()
        };
        if c.store.as_os_str().is_empty() {
            // Next to the config file, so a Docker volume holding the config keeps the tracks too.
            c.store = path.parent().unwrap_or(Path::new("")).join("tracks");
        }
        Ok(c)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        std::fs::write(path, serde_json::to_string_pretty(self)? + "\n")?;
        Ok(())
    }

    pub fn local_path(&self, jellyfin_path: &str) -> PathBuf {
        let libs = self.libraries.iter().map(|l| (&l.jellyfin, &l.path));
        for (from, to) in libs.chain(self.path_map.iter().map(|m| (&m.from, &m.to))) {
            // A whole folder name: `/media/movies` is not the start of `/media/movies-4k/…`.
            let whole = |rest: &str| rest.is_empty() || rest.starts_with(['/', '\\']) || from.ends_with(['/', '\\']);
            if let Some(rest) = jellyfin_path.strip_prefix(from.as_str()).filter(|r| !from.is_empty() && whole(r)) {
                return PathBuf::from(format!("{to}{rest}"));
            }
        }
        PathBuf::from(jellyfin_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_wraps_around_midnight() {
        let night = Window { start: 23 * 60, end: 7 * 60 };
        assert!(night.contains(0) && night.contains(23 * 60) && !night.contains(12 * 60) && !night.contains(7 * 60));
        let day = Window { start: 9 * 60, end: 17 * 60 };
        assert!(day.contains(9 * 60) && !day.contains(17 * 60) && !day.contains(0));
    }

    #[test]
    fn path_mapping() {
        let c = Config {
            path_map: vec![PathMap { from: "/media/movies".into(), to: "/downloads/movies".into() }],
            ..Default::default()
        };
        assert_eq!(
            c.local_path("/media/movies/Dune (2021)/Dune.mkv"),
            PathBuf::from("/downloads/movies/Dune (2021)/Dune.mkv")
        );
        assert_eq!(c.local_path("/other/x.mkv"), PathBuf::from("/other/x.mkv"));
        let c = Config {
            libraries: vec![Library { name: "Shows".into(), jellyfin: "/media/tv".into(), path: "/data/tv".into() }],
            ..c
        };
        assert_eq!(c.local_path("/media/tv/Lost/s01e01.mkv"), PathBuf::from("/data/tv/Lost/s01e01.mkv"));
    }

    use proptest::prelude::*;

    proptest! {
        /// Invariant (a counterexample fixed: `/media/movies` used to claim
        /// `/media/movies-4k/…` too): a Library maps the paths inside its folder, and only those.
        #[test]
        fn a_library_maps_only_its_own_folder(
            folder in "/[a-z]{1,6}(/[a-z]{1,6}){0,2}", sibling in "[a-z0-9-]{1,5}", rest in "(/[a-z]{1,6}){1,3}\\.mkv",
        ) {
            let libraries = vec![Library { name: String::new(), jellyfin: folder.clone(), path: "/data".into() }];
            let c = Config { libraries, ..Default::default() };
            prop_assert_eq!(c.local_path(&format!("{folder}{rest}")), PathBuf::from(format!("/data{rest}")));
            let other = format!("{folder}{sibling}{rest}");
            prop_assert_eq!(c.local_path(&other), PathBuf::from(&other));
        }

        /// Invariant: a window and the same one turned around share no minute of the day, and miss none.
        #[test]
        fn a_window_and_its_reverse_split_the_day(start in 0u32..1440, end in 0u32..1440, minute in 0u32..1440) {
            prop_assume!(start != end);
            prop_assert_ne!(Window { start, end }.contains(minute), Window { start: end, end: start }.contains(minute));
        }
    }
}
