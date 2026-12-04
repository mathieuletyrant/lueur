//! Color track: for every moment of the film, a small grid of colors
//! (16×9) and the Edges of the picture in finer cells, computed once and for
//! all during analysis.
//!
//! `.lueur` file format, version 3 (same layout as 2; HDR videos tone-mapped):
//! `LUEUR` | version u8 | fps f32 | cols u8 | rows u8 | frames u32 |
//! source size u64 | edge cols u8 | edge rows u8 | len u16 | source path (UTF-8) |
//! zstd(grids, then Edges, each frame stored as its difference from the previous one)
//!
//! Version 1 has no edge sizes, no Edges, and frames stored as they are. It
//! still plays, but is no longer fresh: the next Scan analyzes the video again.

use crate::color::{Rgb, linear_to_srgb, luminance, srgb_to_linear};
use anyhow::{Context, Result, bail};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 5] = b"LUEUR";
/// 3: HDR videos are tone-mapped at Analysis (same layout as 2).
const VERSION: u8 = 3;
/// A frame that differs this much from the one before (mean over the grid, 0
/// to 1) may be a cut…
const CUT_CHANGE: f32 = 0.08;
/// …if it changes this many times more than the frames around it.
const CUT_CONTRAST: f32 = 2.5;
/// A Flash lasts at most this long (seconds)…
const FLASH_MAX: f64 = 0.15;
/// …and is at least this many times as bright as the frame before it…
const FLASH_RATIO: f32 = 2.0;
/// …and at least this much brighter (mean linear luminance, 0 to 1).
const FLASH_RISE: f32 = 0.05;

#[derive(Debug, Clone)]
pub struct Track {
    pub fps: f32,
    pub cols: u8,
    pub rows: u8,
    /// Size of the video file at analysis time (detects replaced files).
    pub source_size: u64,
    pub source: String,
    /// Concatenated grids, `cols * rows * 3` sRGB bytes per frame.
    pub frames: Vec<u8>,
    /// Cells along the top and along the bottom of the picture (0 on a version 1 Track).
    pub edge_cols: u8,
    /// Cells along the left and along the right side.
    pub edge_rows: u8,
    /// Concatenated Edges, `edge_cells() * 3` sRGB bytes per frame, in the
    /// order of `edge_cells`: top, bottom (left to right), left, right (top to bottom).
    pub edges: Vec<u8>,
    /// Brightness gain that lifts a dark film to a usual level (≥ 1), set by `load`.
    pub exposure: f32,
    /// Cuts between two shots, in seconds from the start, sorted; found by `load`.
    pub cuts: Vec<f64>,
    /// Per frame, the gain that brings a Flash back to the level around it
    /// (1 elsewhere); empty when the film has none. Found by `load`.
    pub flash_gains: Vec<f32>,
}

/// An empty film on a grid of one cell, as analyzed: no Edges, exposure untouched.
impl Default for Track {
    fn default() -> Self {
        Self {
            fps: 24.0,
            cols: 1,
            rows: 1,
            source_size: 0,
            source: String::new(),
            frames: Vec::new(),
            edge_cols: 0,
            edge_rows: 0,
            edges: Vec::new(),
            exposure: 1.0,
            cuts: Vec::new(),
            flash_gains: Vec::new(),
        }
    }
}

impl Track {
    pub fn cells(&self) -> usize {
        self.cols as usize * self.rows as usize
    }

    pub fn frame_len(&self) -> usize {
        self.cells() * 3
    }

    pub fn edge_cells(&self) -> usize {
        2 * (self.edge_cols as usize + self.edge_rows as usize)
    }

    pub fn has_edges(&self) -> bool {
        self.edge_cells() > 0 && !self.edges.is_empty()
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len() / self.frame_len()
    }

    pub fn duration(&self) -> f64 {
        self.frame_count() as f64 / self.fps as f64
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut buf = Vec::with_capacity(64 + self.source.len());
        buf.extend_from_slice(MAGIC);
        buf.push(VERSION);
        buf.extend_from_slice(&self.fps.to_le_bytes());
        buf.push(self.cols);
        buf.push(self.rows);
        buf.extend_from_slice(&(self.frame_count() as u32).to_le_bytes());
        buf.extend_from_slice(&self.source_size.to_le_bytes());
        buf.push(self.edge_cols);
        buf.push(self.edge_rows);
        let src = self.source.as_bytes();
        buf.extend_from_slice(&(src.len() as u16).to_le_bytes());
        buf.extend_from_slice(src);
        // Two frames in a row are almost the same: their difference is mostly
        // zeros, which zstd packs far better than the colors themselves.
        let mut body = differences(&self.frames, self.frame_len());
        body.extend(differences(&self.edges, self.edge_cells() * 3));
        buf.extend_from_slice(&zstd::encode_all(&body[..], 9)?);

        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Atomic write: the player never reads a half-written track.
        let tmp = path.with_extension("lueur.tmp");
        std::fs::File::create(&tmp)?.write_all(&buf)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Track> {
        let mut file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        // The header: 26 bytes, a source path of at most 64 KB. The rest is read as it is decoded.
        let mut data = vec![0u8; 26 + 2 + u16::MAX as usize];
        let mut have = 0;
        while have < data.len() {
            match file.read(&mut data[have..])? {
                0 => break,
                n => have += n,
            }
        }
        data.truncate(have);
        if data.len() < 26 || &data[..5] != MAGIC {
            bail!("{} is not a lueur track", path.display());
        }
        let version = data[5];
        if !(1..=VERSION).contains(&version) {
            bail!("unsupported track version {version}");
        }
        let fps = f32::from_le_bytes(data[6..10].try_into()?);
        let (cols, rows) = (data[10], data[11]);
        let count = u32::from_le_bytes(data[12..16].try_into()?) as usize;
        let source_size = u64::from_le_bytes(data[16..24].try_into()?);
        // Version 1 has no edge sizes: its source path comes right after the file size.
        let (edge_cols, edge_rows, at) = if version == 1 { (0, 0, 24) } else { (data[24], data[25], 26) };
        let src_len = u16::from_le_bytes(data.get(at..at + 2).context("truncated track")?.try_into()?) as usize;
        let source = String::from_utf8(data.get(at + 2..at + 2 + src_len).context("truncated track")?.to_vec())?;
        if cols == 0 || rows == 0 || !(fps.is_finite() && fps > 0.0) {
            bail!("{} has a broken header ({cols}×{rows} at {fps} fps)", path.display());
        }
        let mut t = Track {
            fps,
            cols,
            rows,
            source_size,
            source,
            edge_cols,
            edge_rows,
            ..Track::default()
        };
        // Decoded straight into the grids and the Edges: no copy of a film's 100+ MB.
        let mut body = zstd::Decoder::new(data[at + 2 + src_len..].chain(file))?;
        let truncated = || anyhow::anyhow!("truncated track (expected {count} frames)");
        let (grids, edges) = (count * t.frame_len(), count * t.edge_cells() * 3);
        for (into, len) in [(&mut t.frames, grids), (&mut t.edges, edges)] {
            // A damaged header may ask for terabytes: refused, not a crash.
            into.try_reserve_exact(len).map_err(|_| truncated())?;
            if body.by_ref().take(len as u64).read_to_end(into)? != len {
                return Err(truncated());
            }
        }
        if body.read(&mut [0])? != 0 {
            bail!("{} holds more than its {count} frames", path.display());
        }
        if version != 1 {
            let (grid_len, edge_len) = (t.frame_len(), t.edge_cells() * 3);
            undo_differences(&mut t.frames, grid_len);
            undo_differences(&mut t.edges, edge_len);
        }
        t.exposure = t.measure_exposure();
        t.cuts = t.find_cuts();
        t.flash_gains = t.find_flashes();
        Ok(t)
    }

    /// How much to brighten this film so its usual brightest area reaches a
    /// common level: the 75th percentile, over the film, of each moment's
    /// brightest cell. Only ever brightens, at most 3×.
    fn measure_exposure(&self) -> f32 {
        let n = self.frame_count();
        let lum = luminance_of_bytes();
        let mut levels: Vec<f32> =
            (0..n).step_by(6).map(|i| self.frame(i).as_chunks::<3>().0.iter().map(&lum).fold(0.0, f32::max)).collect();
        if levels.is_empty() {
            return 1.0;
        }
        let k = levels.len() * 3 / 4;
        let p75 = *levels.select_nth_unstable_by(k, f32::total_cmp).1;
        (0.6 / p75.max(1e-3)).clamp(1.0, 3.0)
    }

    /// Where the picture changes at once, from one frame to the next, and
    /// much more than around it: a cut between two shots, not a pan or a fade.
    /// A cut sits halfway between its two frames, where `sample` crosses it.
    fn find_cuts(&self) -> Vec<f64> {
        let n = self.frame_count();
        // How much each frame differs from the one before (0 to 1, mean over the grid).
        let change: Vec<f32> = (0..n)
            .map(|i| {
                if i == 0 {
                    return 0.0;
                }
                let (a, b) = (self.frame(i - 1), self.frame(i));
                let sum: u32 = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u32).sum();
                sum as f32 / (a.len().max(1) as f32 * 255.0)
            })
            .collect();
        (1..n)
            .filter(|&i| {
                let around = change[i - 1].max(change.get(i + 1).copied().unwrap_or(0.0));
                change[i] >= CUT_CHANGE && change[i] >= CUT_CONTRAST * around
            })
            .map(|i| (i as f64 - 0.5) / self.fps as f64)
            .collect()
    }

    /// Flashes (an explosion, lightning, a camera flash): a few frames much
    /// brighter than the frames before and after them. Each gets the gain that
    /// brings it back to the brighter of those two; a bright scene that lasts
    /// is no Flash. Empty when there is none.
    fn find_flashes(&self) -> Vec<f32> {
        let n = self.frame_count();
        let lum = luminance_of_bytes();
        let level: Vec<f32> = (0..n)
            .map(|i| {
                let cells = self.frame(i).as_chunks::<3>().0;
                cells.iter().map(&lum).sum::<f32>() / cells.len().max(1) as f32
            })
            .collect();
        let longest = ((FLASH_MAX * self.fps as f64).round() as usize).max(1);
        let mut gains = Vec::new();
        let mut i = 1;
        while i < n {
            let before = level[i - 1];
            let bright = |l: f32| l >= before * FLASH_RATIO && l - before >= FLASH_RISE;
            if !bright(level[i]) {
                i += 1;
                continue;
            }
            // The Flash's frames, up to the first one back near the level before.
            let end = (i..n).find(|&j| !bright(level[j])).unwrap_or(n);
            if end < n && end - i <= longest {
                if gains.is_empty() {
                    gains = vec![1.0; n];
                }
                let around = before.max(level[end]);
                for j in i..end {
                    gains[j] = (around / level[j]).min(1.0);
                }
            }
            i = end.max(i + 1);
        }
        gains
    }

    /// The cells the lights read at `t`, in linear light: the Edges or the
    /// grid, averaged over `t ± half` with triangular weights when `half` is
    /// set (a cut becomes a fade centered on it, with no delay), with Flashes toned
    /// down by `flash_guard` (0: as they are, 1: back to the level around them).
    pub fn sample_for_lights(&self, t: f64, half: Option<f64>, edges: bool, flash_guard: f32, out: &mut Vec<Rgb>) {
        let (data, cells) = if edges { (&self.edges, self.edge_cells()) } else { (&self.frames, self.cells()) };
        let gains = Gains { gains: &self.flash_gains, guard: flash_guard.clamp(0.0, 1.0) };
        match half {
            Some(half) => sample_cells_centered(data, cells, self.fps, t, half, &gains, out),
            None => sample_cells(data, cells, self.fps, t, &gains, out),
        }
    }

    /// How far `t` is from the nearest cut (seconds), if the film has any.
    pub fn to_nearest_cut(&self, t: f64) -> Option<f64> {
        let i = self.cuts.partition_point(|c| *c < t);
        let after = self.cuts.get(i).map(|c| c - t);
        let before = i.checked_sub(1).map(|j| t - self.cuts[j]);
        match (before, after) {
            (Some(b), Some(a)) => Some(b.min(a)),
            (b, a) => b.or(a),
        }
    }

    /// The film's colors from start to end: `n` stripes, each the average of
    /// its stretch of the film.
    pub fn barcode(&self, n: usize) -> Vec<[u8; 3]> {
        let frames = self.frame_count();
        (0..n)
            .map(|i| {
                let (a, b) = (i * frames / n, ((i + 1) * frames / n).max(i * frames / n + 1).min(frames));
                let mut acc = [0f32; 3];
                let mut count = 0f32;
                for f in (a..b).step_by(((b - a) / 8).max(1)) {
                    for c in self.frame(f).as_chunks::<3>().0 {
                        for ch in 0..3 {
                            acc[ch] += srgb_to_linear(c[ch]);
                        }
                        count += 1.0;
                    }
                }
                acc.map(|v| (linear_to_srgb(v / count.max(1.0)) * 255.0).round() as u8)
            })
            .collect()
    }

    /// How bright the whole picture is at `t` (perceptual, 0 to 1), as
    /// analyzed: no smoothing, no Look.
    pub fn brightness(&self, t: f64) -> f32 {
        let mut grid = Vec::new();
        self.sample(t, &mut grid);
        let total: f32 = grid.iter().map(|cell| luminance(*cell)).sum();
        linear_to_srgb(total / grid.len().max(1) as f32)
    }

    /// Grid in linear light at time `t` (seconds), interpolated between
    /// the two nearest analyzed frames.
    pub fn sample(&self, t: f64, out: &mut Vec<Rgb>) {
        sample_cells(&self.frames, self.cells(), self.fps, t, &Gains::NONE, out);
    }

    pub fn frame(&self, i: usize) -> &[u8] {
        let l = self.frame_len();
        &self.frames[i * l..(i + 1) * l]
    }
}

/// The luminance (linear light) of an sRGB cell, from one table per channel:
/// `load` asks for it 25 million times for a film.
fn luminance_of_bytes() -> impl Fn(&[u8; 3]) -> f32 {
    let mut t = [[0f32; 256]; 3];
    for v in 0..=255u8 {
        let mut c = [0.0; 3];
        for ch in 0..3 {
            c[ch] = srgb_to_linear(v);
            t[ch][v as usize] = luminance(c);
            c[ch] = 0.0;
        }
    }
    move |c| t[0][c[0] as usize] + t[1][c[1] as usize] + t[2][c[2] as usize]
}

/// Per-frame gains (the Flash guard), applied as strongly as `guard` says.
struct Gains<'a> {
    gains: &'a [f32],
    guard: f32,
}

impl Gains<'_> {
    const NONE: Gains<'static> = Gains { gains: &[], guard: 0.0 };

    fn at(&self, frame: usize) -> f32 {
        match self.gains.get(frame) {
            Some(g) if self.guard > 0.0 => 1.0 - self.guard * (1.0 - g),
            _ => 1.0,
        }
    }
}

/// The cells of `data` (frames of `cells` sRGB colors) at `t`, in linear
/// light, interpolated between the two nearest frames.
fn sample_cells(data: &[u8], cells: usize, fps: f32, t: f64, gains: &Gains, out: &mut Vec<Rgb>) {
    out.clear();
    let len = cells * 3;
    let n = data.len().checked_div(len).unwrap_or(0);
    if n == 0 {
        out.resize(cells, [0.0; 3]);
        return;
    }
    let f = (t.max(0.0) * fps as f64).min((n - 1) as f64);
    let i = f.floor() as usize;
    let j = (i + 1).min(n - 1);
    let k = (f - i as f64) as f32;
    let (a, b) = (&data[i * len..(i + 1) * len], &data[j * len..(j + 1) * len]);
    let (ga, gb) = (gains.at(i), gains.at(j));
    for c in 0..cells {
        let mut px = [0f32; 3];
        for ch in 0..3 {
            let va = srgb_to_linear(a[c * 3 + ch]) * ga;
            let vb = srgb_to_linear(b[c * 3 + ch]) * gb;
            px[ch] = va + (vb - va) * k;
        }
        out.push(px);
    }
}

/// `sample_cells` averaged over `t ± half` seconds with triangular weights,
/// down to zero at `± half`: the average changes smoothly with `half`, so a
/// wider window shows no jump.
fn sample_cells_centered(data: &[u8], cells: usize, fps: f32, t: f64, half: f64, gains: &Gains, out: &mut Vec<Rgb>) {
    let step = 1.0 / fps as f64;
    let m = (half / step).floor() as i32;
    let len = cells * 3;
    let n = data.len().checked_div(len).unwrap_or(0);
    if m < 1 || n == 0 {
        return sample_cells(data, cells, fps, t, gains, out);
    }
    // The samples are one frame apart, so they share their frames: each frame
    // is read once, with the weights of the samples it is part of.
    let mut frames: Vec<(usize, f32)> = Vec::with_capacity(2 * m as usize + 2);
    let mut add = |frame: usize, w: f32| match frames.iter_mut().find(|f| f.0 == frame) {
        Some(f) => f.1 += w,
        None => frames.push((frame, w)),
    };
    let mut total = 0.0;
    for i in -m..=m {
        let w = (1.0 - i.abs() as f64 * step / half) as f32;
        if w <= 0.0 {
            continue;
        }
        let f = ((t + i as f64 * step).max(0.0) * fps as f64).min((n - 1) as f64);
        let at = f.floor() as usize;
        let k = (f - at as f64) as f32;
        add(at, w * (1.0 - k));
        add((at + 1).min(n - 1), w * k);
        total += w;
    }
    out.clear();
    out.resize(cells, [0.0; 3]);
    for (frame, w) in frames {
        let w = w * gains.at(frame) / total;
        for (o, c) in out.iter_mut().zip(data[frame * len..][..len].as_chunks::<3>().0) {
            for ch in 0..3 {
                o[ch] += srgb_to_linear(c[ch]) * w;
            }
        }
    }
}

/// Each frame of `len` bytes minus the frame before it (the first one as it is).
fn differences(data: &[u8], len: usize) -> Vec<u8> {
    let mut out = data.to_vec();
    if len == 0 {
        return out;
    }
    // Frame by frame, so the compiler handles 16 bytes at a time.
    for (o, before) in out.chunks_mut(len).skip(1).zip(data.chunks(len)) {
        for (o, b) in o.iter_mut().zip(before) {
            *o = o.wrapping_sub(*b);
        }
    }
    out
}

/// Undoes `differences`, in place.
fn undo_differences(data: &mut [u8], len: usize) {
    if len == 0 {
        return;
    }
    for at in (len..data.len()).step_by(len) {
        let (before, frame) = data.split_at_mut(at);
        for (v, b) in frame.iter_mut().zip(&before[at - len..]) {
            *v = v.wrapping_add(*b);
        }
    }
}

/// Location of a video file's track in the track store.
pub fn track_path(store: &Path, video: &Path) -> PathBuf {
    // Absolute path: command-line analysis and the player must land on the same track.
    let canon = std::fs::canonicalize(video);
    let video = canon.as_deref().unwrap_or(video);
    // 64-bit FNV-1a: stable across versions, unlike std's hasher.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in video.to_string_lossy().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric()).take(40).collect::<String>())
        .unwrap_or_default();
    store.join(format!("{stem}-{h:016x}.lueur"))
}

/// A track exists, still matches the file (same size) and is of the current
/// version, or of version 2 for an SDR video (version 3 only changed HDR):
/// nothing to analyze again.
pub fn is_fresh(store: &Path, video: &Path) -> bool {
    fresh_duration(store, video).is_some()
}

/// Duration in seconds of the video's track, when it is fresh (header only).
pub fn fresh_duration(store: &Path, video: &Path) -> Option<f64> {
    let (version, duration) = header(store, video)?;
    (version == VERSION || (version == 2 && !crate::analyze::is_hdr(video))).then_some(duration)
}

/// A track exists and still matches the file, maybe of an older version: it plays.
pub fn is_playable(store: &Path, video: &Path) -> bool {
    header(store, video).is_some()
}

/// The version and duration of the video's track, when it matches the file.
fn header(store: &Path, video: &Path) -> Option<(u8, f64)> {
    let meta = std::fs::metadata(video).ok()?;
    let mut head = [0u8; 24];
    std::fs::File::open(track_path(store, video)).ok()?.read_exact(&mut head).ok()?;
    if &head[..5] != MAGIC || u64::from_le_bytes(head[16..24].try_into().ok()?) != meta.len() {
        return None;
    }
    let fps = f32::from_le_bytes(head[6..10].try_into().ok()?);
    let frames = u32::from_le_bytes(head[12..16].try_into().ok()?);
    (fps > 0.0).then(|| (head[5], frames as f64 / fps as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_sample() {
        let dir = std::env::temp_dir().join(format!("lueur-test-{}", std::process::id()));
        let mut frames = vec![0u8; 2 * 2 * 3 * 2];
        frames[..12].fill(0); // frame 0 black
        frames[12..].fill(255); // frame 1 white
        let t = Track {
            fps: 10.0,
            cols: 2,
            rows: 2,
            source_size: 42,
            source: "/x/film.mkv".into(),
            frames,
            ..Track::default()
        };
        let p = dir.join("t.lueur");
        t.save(&p).unwrap();
        let l = Track::load(&p).unwrap();
        assert_eq!(l.frame_count(), 2);
        assert_eq!(l.source, "/x/film.mkv");
        let mut g = Vec::new();
        l.sample(0.05, &mut g); // halfway between the two frames
        assert!((g[0][0] - 0.5).abs() < 1e-3);
        l.sample(99.0, &mut g); // past the end: last frame
        assert!((g[3][2] - 1.0).abs() < 1e-6);
        // Centered: halfway through the fade exactly on the cut, already moving before it.
        let cut = Track {
            fps: 10.0,
            cols: 1,
            rows: 1,
            frames: [[0; 30], [255; 30]].concat(),
            ..Track::default()
        };
        let mut g = Vec::new();
        cut.sample_for_lights(0.95, Some(0.3), false, 0.0, &mut g);
        assert!((g[0][0] - 0.5).abs() < 0.05, "{:?}", g[0]);
        cut.sample_for_lights(0.75, Some(0.3), false, 0.0, &mut g);
        assert!(g[0][0] > 0.0 && g[0][0] < 0.2, "{:?}", g[0]);
        // Barcode: black then white.
        assert_eq!(cut.barcode(2), vec![[0; 3], [255; 3]]);
        // Exposure: a dim film is lifted, a bright one left alone.
        let dim = Track { frames: vec![60; 3 * 100], ..cut.clone() };
        assert!(dim.measure_exposure() > 2.0, "{}", dim.measure_exposure());
        let bright = Track { frames: vec![230; 3 * 100], ..cut.clone() };
        assert_eq!(bright.measure_exposure(), 1.0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn edges_survive_saving_and_version_1_still_loads() {
        let dir = std::env::temp_dir().join(format!("lueur-test-edges-{}", std::process::id()));
        // 2 Edge cols and 1 Edge row: 6 cells; 3 frames, each brighter than the last.
        let edges: Vec<u8> = (0..3u8).flat_map(|f| (0..18u8).map(move |i| f * 50 + i)).collect();
        let t = Track {
            fps: 10.0,
            cols: 1,
            rows: 1,
            source_size: 7,
            source: "/x/film.mkv".into(),
            frames: vec![10, 20, 30, 200, 100, 0, 255, 255, 255],
            edge_cols: 2,
            edge_rows: 1,
            edges: edges.clone(),
            ..Track::default()
        };
        let p = dir.join("t.lueur");
        t.save(&p).unwrap();
        let l = Track::load(&p).unwrap();
        assert_eq!((l.edge_cols, l.edge_rows, l.edge_cells()), (2, 1, 6));
        assert_eq!(l.frames, t.frames);
        assert_eq!(l.edges, edges);
        let mut g = Vec::new();
        l.sample_for_lights(0.2, None, true, 0.0, &mut g);
        assert_eq!(g.len(), 6);
        assert!((g[0][0] - srgb_to_linear(100)).abs() < 1e-6, "{:?}", g[0]);

        // A version 1 file, as 0.19 wrote it: grids only, stored as they are.
        let mut v1 = b"LUEUR".to_vec();
        v1.push(1);
        v1.extend_from_slice(&10f32.to_le_bytes());
        v1.extend_from_slice(&[1, 1]);
        v1.extend_from_slice(&2u32.to_le_bytes());
        v1.extend_from_slice(&7u64.to_le_bytes());
        v1.extend_from_slice(&3u16.to_le_bytes());
        v1.extend_from_slice(b"/x/");
        v1.extend_from_slice(&zstd::encode_all(&[0u8, 0, 0, 255, 255, 255][..], 9).unwrap());
        std::fs::write(&p, &v1).unwrap();
        let old = Track::load(&p).unwrap();
        assert_eq!((old.frame_count(), old.has_edges(), old.source.as_str()), (2, false, "/x/"));
        assert_eq!(old.frame(1), [255, 255, 255]);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn finds_cuts_not_pans_or_fades() {
        // 10 fps, one cell: a slow fade up (0 → 90), a cut to white, a pan-like
        // drift, then a cut back to black.
        let mut frames: Vec<u8> = (0..10u8).map(|i| i * 10).collect();
        frames.extend([250, 248, 246, 244, 242, 240]);
        frames.extend([0, 0, 0, 0]);
        let t = Track {
            fps: 10.0,
            cols: 1,
            rows: 1,
            frames: frames.iter().flat_map(|v| [*v; 3]).collect(),
            ..Track::default()
        };
        let cuts = t.find_cuts();
        assert_eq!(cuts.len(), 2, "{cuts:?}");
        assert!((cuts[0] - 0.95).abs() < 1e-9 && (cuts[1] - 1.55).abs() < 1e-9, "{cuts:?}");
        let t = Track { cuts, ..t };
        assert!((t.to_nearest_cut(1.0).unwrap() - 0.05).abs() < 1e-9);
        assert!((t.to_nearest_cut(1.5).unwrap() - 0.05).abs() < 1e-9);
        assert!((t.to_nearest_cut(0.0).unwrap() - 0.95).abs() < 1e-9);
        assert_eq!(Track { cuts: Vec::new(), ..t }.to_nearest_cut(1.0), None);
    }

    #[test]
    fn a_short_flash_is_toned_down_a_lasting_bright_scene_is_not() {
        // 24 fps, one cell: dark, a 2-frame white flash, dark, then a white scene that lasts.
        let mut levels = vec![40u8; 24];
        levels.extend([255, 255]);
        levels.extend(vec![40u8; 22]);
        levels.extend(vec![255u8; 24]);
        let t = Track {
            fps: 24.0,
            cols: 1,
            rows: 1,
            frames: levels.iter().flat_map(|v| [*v; 3]).collect(),
            ..Track::default()
        };
        let gains = t.find_flashes();
        assert_eq!(gains.len(), levels.len());
        assert!(gains[24] < 0.1 && gains[25] < 0.1, "{:?}", &gains[22..28]);
        assert!(gains[..24].iter().chain(&gains[26..]).all(|g| *g == 1.0));
        let t = Track { flash_gains: gains, ..t };
        let mut g = Vec::new();
        let dark = srgb_to_linear(40);
        // Full guard: the flash is back to the level around it.
        t.sample_for_lights(24.5 / 24.0, None, false, 1.0, &mut g);
        assert!((g[0][0] - dark).abs() < 1e-3, "{:?}", g[0]);
        // Half: halfway; off: the flash as it is.
        t.sample_for_lights(24.5 / 24.0, None, false, 0.5, &mut g);
        assert!((g[0][0] - (dark + 1.0) / 2.0).abs() < 0.02, "{:?}", g[0]);
        t.sample_for_lights(24.5 / 24.0, None, false, 0.0, &mut g);
        assert!(g[0][0] > 0.99);
        // The lasting white scene stays white.
        t.sample_for_lights(3.5, None, false, 1.0, &mut g);
        assert!(g[0][0] > 0.99);
        // No Flash in a film without any.
        assert!(Track { frames: vec![40; 3 * 48], flash_gains: Vec::new(), ..t }.find_flashes().is_empty());
    }

    use proptest::prelude::*;

    fn tmp() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("lueur-prop-{}-{n}.lueur", std::process::id()))
    }

    prop_compose! {
        /// A small Track of any shape, with or without Edges, frames or Flash gains.
        fn tracks()(
            (cols, rows, edge_cols, edge_rows) in (1u8..4, 1u8..4, 0u8..3, 0u8..3),
            count in 0usize..8,
            fps in 1f32..120.0,
            source in "[a-zé/ .]{0,20}",
            source_size: u64,
            seed: u64,
            flashes: bool,
        ) -> Track {
            let mut s = seed;
            let mut bytes = |n: usize| -> Vec<u8> {
                (0..n)
                    .map(|_| {
                        s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                        (s >> 56) as u8
                    })
                    .collect()
            };
            let frames = bytes(count * cols as usize * rows as usize * 3);
            let edges = bytes(count * 2 * (edge_cols as usize + edge_rows as usize) * 3);
            let flash_gains = if flashes { bytes(count).iter().map(|b| (*b as f32 + 1.0) / 256.0).collect() } else { vec![] };
            Track { fps, cols, rows, source_size, source, frames, edge_cols, edge_rows, edges, flash_gains, ..Track::default() }
        }
    }

    /// Centered smoothing as it is defined: plain samples one frame apart,
    /// averaged with triangular weights. The slow way, to check the fast one.
    fn centered_by_definition(t: &Track, at: f64, half: f64, gains: &Gains) -> Vec<Rgb> {
        let step = 1.0 / t.fps as f64;
        let m = (half / step).floor() as i32;
        let (mut acc, mut total, mut g) = (vec![[0f32; 3]; t.cells()], 0.0, Vec::new());
        if m < 1 {
            sample_cells(&t.frames, t.cells(), t.fps, at, gains, &mut acc);
            return acc;
        }
        for i in -m..=m {
            let w = (1.0 - i.abs() as f64 * step / half) as f32;
            if w > 0.0 {
                sample_cells(&t.frames, t.cells(), t.fps, at + i as f64 * step, gains, &mut g);
                acc.iter_mut().zip(&g).for_each(|(a, c)| (0..3).for_each(|ch| a[ch] += c[ch] * w));
                total += w;
            }
        }
        acc.iter().map(|a| a.map(|v| v / total)).collect()
    }

    /// Counterexamples to "a damaged file is refused", fixed: a header cut
    /// after 25 bytes and an empty film on a grid without cells both crashed `load`.
    #[test]
    fn a_cut_header_and_an_empty_grid_are_refused() {
        let p = tmp();
        Track { fps: 24.0, cols: 2, rows: 2, frames: vec![9; 24], ..Track::default() }.save(&p).unwrap();
        let good = std::fs::read(&p).unwrap();
        // No cells and no frames: nothing to divide the film by.
        Track { fps: 24.0, cols: 2, rows: 2, ..Track::default() }.save(&p).unwrap();
        let mut no_cells = std::fs::read(&p).unwrap();
        no_cells[10] = 0;
        for bytes in [&good[..25], &no_cells[..]] {
            std::fs::write(&p, bytes).unwrap();
            assert!(Track::load(&p).is_err());
        }
        std::fs::remove_file(&p).ok();
    }

    proptest! {
        /// Invariant: a Track read back is the Track written (the differences
        /// between frames undo exactly), and what `load` measures is in range.
        #[test]
        fn a_saved_track_loads_as_it_was(t in tracks()) {
            let p = tmp();
            t.save(&p).unwrap();
            let l = Track::load(&p);
            std::fs::remove_file(&p).ok();
            let l = l.unwrap();
            prop_assert_eq!((l.fps, l.cols, l.rows, l.source_size, &l.source), (t.fps, t.cols, t.rows, t.source_size, &t.source));
            prop_assert_eq!((l.edge_cols, l.edge_rows, &l.frames, &l.edges), (t.edge_cols, t.edge_rows, &t.frames, &t.edges));
            prop_assert!((1.0..=3.0).contains(&l.exposure));
            prop_assert!(l.cuts.is_sorted() && l.cuts.iter().all(|c| (0.0..=l.duration()).contains(c)));
            prop_assert!(l.flash_gains.is_empty() || l.flash_gains.len() == l.frame_count());
            prop_assert!(l.flash_gains.iter().all(|g| *g > 0.0 && *g <= 1.0), "{:?}", l.flash_gains);
        }

        /// Invariant: a damaged file is refused, or plays; it never brings the player down.
        #[test]
        fn a_damaged_track_is_refused_or_plays(
            t in tracks(),
            keep in any::<prop::sample::Index>(),
            damage in prop::collection::vec((any::<prop::sample::Index>(), prop_oneof![Just(0u8), Just(255), any::<u8>()]), 0..4),
        ) {
            let p = tmp();
            t.save(&p).unwrap();
            let mut bytes = std::fs::read(&p).unwrap();
            for (at, v) in damage {
                let at = at.index(bytes.len().min(48));
                bytes[at] = v;
            }
            bytes.truncate(keep.index(bytes.len() + 1));
            std::fs::write(&p, &bytes).unwrap();
            let l = Track::load(&p);
            std::fs::remove_file(&p).ok();
            if let Ok(l) = l {
                let mut out = Vec::new();
                l.sample_for_lights(0.5, Some(0.25), l.has_edges(), 0.5, &mut out);
                l.barcode(4);
                l.brightness(1.0);
            }
        }

        /// Invariant: at any time, even a senseless one, each cell gets a color between the film's own.
        #[test]
        fn a_sample_is_a_color_per_cell_within_the_film(
            t in tracks(),
            at in prop_oneof![-10f64..100.0, Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)],
            half in prop::option::of(0f64..1.0),
            edges: bool,
        ) {
            let mut out = Vec::new();
            t.sample_for_lights(at, half, edges, 0.0, &mut out);
            let data = if edges { &t.edges } else { &t.frames };
            prop_assert_eq!(out.len(), if edges { t.edge_cells() } else { t.cells() });
            let lo = data.iter().min().map_or(0.0, |v| srgb_to_linear(*v));
            let hi = data.iter().max().map_or(0.0, |v| srgb_to_linear(*v));
            prop_assert!(out.iter().flatten().all(|v| *v >= lo - 1e-4 && *v <= hi + 1e-4), "{out:?} outside {lo}..{hi}");
        }

        /// Centered smoothing reads each frame once; it gives what its definition gives.
        #[test]
        fn centered_smoothing_is_the_triangle_average_of_plain_samples(
            t in tracks(), at in -1f64..10.0, half in 0f64..0.5, guard in 0f32..=1.0,
        ) {
            let mut out = Vec::new();
            t.sample_for_lights(at, Some(half), false, guard, &mut out);
            let slow = centered_by_definition(&t, at, half, &Gains { gains: &t.flash_gains, guard });
            prop_assert_eq!(out.len(), slow.len());
            for (a, b) in out.iter().flatten().zip(slow.iter().flatten()) {
                prop_assert!((a - b).abs() < 1e-4, "{out:?} {slow:?}");
            }
        }

        /// Invariant: the nearest cut is the nearest cut.
        #[test]
        fn the_nearest_cut_is_the_nearest(mut cuts in prop::collection::vec(0f64..1000.0, 0..20), t in -10f64..1100.0) {
            cuts.sort_by(f64::total_cmp);
            let nearest = cuts.iter().map(|c| (c - t).abs()).min_by(f64::total_cmp);
            prop_assert_eq!(Track { cuts, ..Track::default() }.to_nearest_cut(t), nearest);
        }
    }
}
