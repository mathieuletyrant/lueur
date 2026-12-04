//! What the lights show for a moment of a film: the Track sampled at that
//! moment, each light's part of the screen, the Look. The player and the
//! still frame both go through here, so they render the same way.

use crate::color::{Look, Rgb};
use crate::hue::Channel;
use crate::track::Track;

/// Renders a Track on an Area's lights or a Strip's LEDs, frame after frame.
pub struct Renderer {
    channels: Vec<Channel>,
    /// The Channels are a Strip's LEDs: they read the Edges, when the Track has them.
    strip: bool,
    /// The Track being rendered (its address): a new one restarts the smoothing.
    track: usize,
    mapping: Option<Mapping>,
    smoother: Smoother,
    grid: Vec<Rgb>,
    colors: Vec<(u8, Rgb)>,
}

impl Renderer {
    /// For a Hue Area: each light reads the grid.
    pub fn for_area(channels: &[Channel]) -> Self {
        Self::new(channels, false)
    }

    /// For a WLED Strip: each LED reads the Edge cells in front of it.
    pub fn for_strip(channels: &[Channel]) -> Self {
        Self::new(channels, true)
    }

    fn new(channels: &[Channel], strip: bool) -> Self {
        Self {
            channels: channels.to_vec(),
            strip,
            track: 0,
            mapping: None,
            smoother: Smoother { state: Vec::new() },
            grid: Vec::new(),
            colors: Vec::new(),
        }
    }

    /// Each light's color (linear light) at `t` seconds of `track`, `dt`
    /// seconds after the previous call (for the smoothing).
    pub fn colors(&mut self, track: &Track, t: f64, look: &Look, dt: f32) -> &[(u8, Rgb)] {
        let id = track as *const Track as usize;
        if id != self.track {
            self.track = id;
            self.mapping = None;
            self.smoother.state.clear();
        }
        let look = &look.with_exposure(track.exposure);
        // A version 1 Track has no Edges: a Strip reads its grid, like an Area.
        let edges = self.strip && track.has_edges();
        // Built once per Track, again when the Look's spread or fit_area change.
        if !self.mapping.as_ref().is_some_and(|m| m.made_for(track, look, edges)) {
            self.mapping = Some(if edges {
                Mapping::along_edges(&self.channels, track.edge_cols, track.edge_rows, look)
            } else {
                Mapping::new(&self.channels, track.cols, track.rows, look)
            });
        }
        let half = look.centered_smoothing.then(|| smoothing_at(track, t, look));
        track.sample_for_lights(t, half, edges, look.flash_guard, &mut self.grid);
        self.mapping.as_ref().unwrap().colors(&self.grid, &mut self.colors);
        for c in self.colors.iter_mut() {
            c.1 = look.apply(c.1);
        }
        if !look.centered_smoothing {
            self.smoother.apply(&mut self.colors, look, dt);
        }
        &self.colors
    }
}

/// How far around `t` centered smoothing averages (seconds): the Look's
/// smoothing, or its cut fade near a cut. The window widens as soon as the cut
/// is within reach, when the cut's far side still weighs nothing in it, so
/// the switch shows no jump.
fn smoothing_at(track: &Track, t: f64, look: &Look) -> f64 {
    let (half, cut) = (look.smoothing_ms as f64 / 1000.0, look.cut_fade_ms as f64 / 1000.0);
    if cut > half && track.to_nearest_cut(t).is_some_and(|d| d < cut) { cut } else { half }
}

/// For each channel, the grid cells (or Edge cells) that light it and their weights.
struct Mapping {
    channels: Vec<(u8, Vec<(usize, f32)>)>,
    /// What it was built for: Edges or grid, their size, and the Look's spread and fit_area.
    made_for: (bool, u8, u8, f32, bool),
}

impl Mapping {
    /// Hue position: x from -1 (left) to 1 (right), z from -1 (floor) to 1 (ceiling).
    /// Positions are stretched to the area's extent: lights (or the segments
    /// of a gradient strip) grouped around the TV still reach the screen's
    /// edges. Each channel takes a Gaussian average of the screen near its edge.
    fn new(channels: &[Channel], cols: u8, rows: u8, look: &Look) -> Self {
        let (cols, rows) = (cols as usize, rows as usize);
        let (spread, fit_area) = (look.spread.clamp(0.2, 5.0), look.fit_area);
        let fit = |vals: Vec<f32>| {
            let (lo, hi) = vals.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            // All on one line (a single row of lights): keep Hue's own scale.
            move |v: f32| {
                if fit_area && hi - lo > 0.2 { (v - lo) / (hi - lo) } else { ((v + 1.0) / 2.0).clamp(0.0, 1.0) }
            }
        };
        let fx = fit(channels.iter().map(|c| c.position.x).collect());
        let fz = fit(channels.iter().map(|c| c.position.z).collect());
        let channels = channels
            .iter()
            .map(|ch| {
                let u = fx(ch.position.x);
                let v = 1.0 - fz(ch.position.z);
                let cells = (0..rows * cols).map(|i| {
                    let cu = ((i % cols) as f32 + 0.5) / cols as f32;
                    let cv = ((i / cols) as f32 + 0.5) / rows as f32;
                    ((cu - u) / (0.15 * spread)).powi(2) + ((cv - v) / (0.18 * spread)).powi(2)
                });
                (ch.channel_id, weights(cells))
            })
            .collect();
        Self { channels, made_for: (false, cols as u8, rows as u8, look.spread, look.fit_area) }
    }

    /// Strip LEDs, placed on the screen's edges (x and z from -1 to 1, as
    /// `wled::channels` puts them). Each LED takes a Gaussian average of the
    /// Edge cells next to it, along the edge and around the corners; distances
    /// are measured on a 16:9 screen, so a cell is as wide on the sides as on top.
    fn along_edges(channels: &[Channel], cols: u8, rows: u8, look: &Look) -> Self {
        let (cols_n, rows_n) = (cols as usize, rows as usize);
        // Where each Edge cell touches the screen's border, in the order of the Track.
        let mut cells = Vec::with_capacity(2 * (cols_n + rows_n));
        for v in [0.0, 1.0] {
            cells.extend((0..cols_n).map(|c| ((c as f32 + 0.5) / cols_n as f32, v)));
        }
        for u in [0.0, 1.0] {
            cells.extend((0..rows_n).map(|r| (u, (r as f32 + 0.5) / rows_n as f32)));
        }
        // The Look's spread widens it, for a calmer Strip.
        let sigma = EDGE_SPREAD * look.spread.clamp(0.2, 5.0);
        let channels = channels
            .iter()
            .map(|ch| {
                let u = (ch.position.x + 1.0) / 2.0;
                let v = (1.0 - ch.position.z) / 2.0;
                let cells =
                    cells.iter().map(|(cu, cv)| (((cu - u) * 16.0).powi(2) + ((cv - v) * 9.0).powi(2)) / sigma.powi(2));
                (ch.channel_id, weights(cells))
            })
            .collect();
        Self { channels, made_for: (true, cols, rows, look.spread, look.fit_area) }
    }

    fn made_for(&self, track: &Track, look: &Look, edges: bool) -> bool {
        let size = if edges { (track.edge_cols, track.edge_rows) } else { (track.cols, track.rows) };
        self.made_for == (edges, size.0, size.1, look.spread, look.fit_area)
    }

    fn colors(&self, grid: &[Rgb], out: &mut Vec<(u8, Rgb)>) {
        out.clear();
        for (id, weights) in &self.channels {
            let mut c = [0f32; 3];
            for (i, k) in weights {
                for ch in 0..3 {
                    c[ch] += grid[*i][ch] * k;
                }
            }
            out.push((*id, c));
        }
    }
}

/// A channel's Gaussian weights, adding up to 1, from each cell's squared
/// distance to it (in widths of the Gaussian). Cells weighing under 1 % are
/// left out; a channel too far from every cell reads the nearest one, so no
/// light stays black whatever the spread.
fn weights(distances: impl Iterator<Item = f32>) -> Vec<(usize, f32)> {
    let all: Vec<(usize, f32)> = distances.enumerate().collect();
    let mut w: Vec<(usize, f32)> = all.iter().map(|(i, d)| (*i, (-0.5 * d).exp())).filter(|(_, k)| *k > 0.01).collect();
    if w.is_empty() {
        w.extend(all.iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| (*i, 1.0)));
    }
    let total: f32 = w.iter().map(|(_, k)| k).sum();
    w.iter_mut().for_each(|(_, k)| *k /= total);
    w
}

/// How far along the edge a Strip LED reads (the Gaussian's width), in
/// sixteenths of the screen's width: 0.15 is about half an Edge cell (64
/// along the top), so a LED mostly sees the cells right in front of it.
const EDGE_SPREAD: f32 = 0.15;

/// Per-channel exponential smoothing (the bridge smooths too, but at 25 Hz).
struct Smoother {
    state: Vec<Rgb>,
}

impl Smoother {
    fn apply(&mut self, colors: &mut [(u8, Rgb)], look: &Look, dt: f32) {
        if self.state.len() != colors.len() || look.smoothing_ms <= 0.0 {
            self.state = colors.iter().map(|c| c.1).collect();
            return;
        }
        let a = 1.0 - (-dt * 1000.0 / look.smoothing_ms).exp();
        for (s, (_, c)) in self.state.iter_mut().zip(colors.iter_mut()) {
            for ch in 0..3 {
                s[ch] += (c[ch] - s[ch]) * a;
            }
            *c = *s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::srgb_to_linear;
    use crate::hue::Position;

    fn track(frames: Vec<u8>) -> Track {
        Track {
            fps: 10.0,
            cols: 1,
            rows: 1,
            frames,
            ..Track::default()
        }
    }

    #[test]
    fn smooths_within_a_track_and_restarts_on_a_new_one() {
        let ch = [Channel { channel_id: 3, position: Position { x: 0.0, y: 0.0, z: 0.0 } }];
        let look = Look { centered_smoothing: false, smoothing_ms: 500.0, warm_greys: 0.0, ..Look::default() };
        let mut r = Renderer::for_area(&ch);
        // A film that goes from black to white at 1.5 s.
        let cut = track([[0; 45], [255; 45]].concat());
        assert_eq!(r.colors(&cut, 1.0, &look, 0.02), [(3, [0.0; 3])]);
        let after = r.colors(&cut, 2.0, &look, 0.02)[0].1;
        assert!(after[0] > 0.0 && after[0] < 0.2, "smoothed toward white: {after:?}");
        // Another film: its first frame isn't held back by the previous one.
        let white = track(vec![255; 90]);
        let first = r.colors(&white, 1.0, &look, 0.02)[0].1;
        assert!(first[0] > 0.99, "{first:?}");
    }

    #[test]
    fn centered_smoothing_fades_around_the_cut() {
        let ch = [Channel { channel_id: 0, position: Position { x: 0.0, y: 0.0, z: 0.0 } }];
        let look = Look { smoothing_ms: 300.0, warm_greys: 0.0, saturation: 1.0, ..Look::default() };
        let cut = track([[0; 45], [255; 45]].concat());
        let mut r = Renderer::for_area(&ch);
        // Already lighter just before the cut, halfway on it: no delay.
        let before = r.colors(&cut, 1.4, &look, 0.02)[0].1[0];
        let on = r.colors(&cut, 1.45, &look, 0.02)[0].1[0];
        assert!(before > 0.0 && before < on, "{before} {on}");
    }

    #[test]
    fn cuts_fade_longer_than_the_rest() {
        let ch = [Channel { channel_id: 0, position: Position { x: 0.0, y: 0.0, z: 0.0 } }];
        let look =
            Look { smoothing_ms: 100.0, cut_fade_ms: 500.0, warm_greys: 0.0, saturation: 1.0, ..Look::default() };
        // A cut from black to white at 1.45 s, then a slow ramp from 3 s on.
        let mut levels = [[0u8; 15], [255u8; 15]].concat();
        levels.extend((0..30).map(|i| 255 - i * 4));
        let cut = Track { cuts: vec![1.45], ..track(levels.iter().flat_map(|v| [*v; 3]).collect()) };
        let mut r = Renderer::for_area(&ch);
        let at = |r: &mut Renderer, t| r.colors(&cut, t, &look, 0.02)[0].1[0];
        // 0.3 s before the cut: already lighter (the cut fades over ±0.5 s), not with smoothing alone.
        assert!(at(&mut r, 1.15) > 0.01, "{}", at(&mut r, 1.15));
        let plain = Look { cut_fade_ms: 0.0, ..look.clone() };
        assert_eq!(Renderer::for_area(&ch).colors(&cut, 1.15, &plain, 0.02)[0].1[0], 0.0);
        // No jump when the window widens, 0.5 s before the cut.
        let (a, b) = (at(&mut r, 0.949), at(&mut r, 0.951));
        assert!((a - b).abs() < 0.01, "{a} {b}");
        // Far from any cut, the short smoothing: the ramp is followed closely.
        let expected = srgb_to_linear(255 - 15 * 4);
        assert!((at(&mut r, 4.5) - expected).abs() < 0.02, "{} {expected}", at(&mut r, 4.5));
    }

    #[test]
    fn strip_segments_around_the_tv_see_their_own_edge() {
        // A gradient strip's segments, as the Hue app places them: close to the center.
        let ch = |id, x, z| Channel { channel_id: id, position: Position { x, y: 0.0, z } };
        let m = Mapping::new(
            &[ch(0, -0.37, -0.47), ch(1, -0.37, -0.1), ch(2, -0.37, 0.27), ch(3, 0.0, 0.27), ch(6, 0.37, -0.47)],
            16,
            9,
            &Look::default(),
        );
        // Screen: top third red, the rest blue on the left half and green on the right half.
        let grid: Vec<Rgb> = (0..16 * 9)
            .map(|i| match (i / 16, i % 16) {
                (0..3, _) => [1.0, 0.0, 0.0],
                (_, 0..8) => [0.0, 0.0, 1.0],
                _ => [0.0, 1.0, 0.0],
            })
            .collect();
        let mut out = Vec::new();
        m.colors(&grid, &mut out);
        let c = |id: u8| out.iter().find(|c| c.0 == id).unwrap().1;
        assert!(c(0)[2] > 0.9, "bottom left is blue: {:?}", c(0));
        assert!(c(2)[0] > 0.6, "top left is mostly red: {:?}", c(2));
        assert!(c(3)[0] > 0.8, "top center is red: {:?}", c(3));
        assert!(c(6)[1] > 0.9, "bottom right is green: {:?}", c(6));

        // Without fit_area, the same segments read close to the center: much less contrast.
        let look = Look { fit_area: false, ..Look::default() };
        let m = Mapping::new(&[ch(0, -0.37, -0.47)], 16, 9, &look);
        m.colors(&grid, &mut out);
        assert!(out[0].1[2] < 0.9, "{:?}", out[0]);
    }

    #[test]
    fn strip_leds_see_the_edge_just_in_front_of_them() {
        let cfg = crate::config::WledConfig { top: 65, left: 35, right: 35, ..Default::default() };
        let leds = crate::wled::channels(&cfg).unwrap();
        let (cols, rows) = (64usize, 36usize);
        // Edges all blue, but a thin green band in the middle of the top, cells 31
        // and 32, and the left side red.
        let mut edges = vec![[0.0, 0.0, 1.0]; 2 * (cols + rows)];
        edges[31] = [0.0, 1.0, 0.0];
        edges[32] = [0.0, 1.0, 0.0];
        for cell in &mut edges[2 * cols..2 * cols + rows] {
            *cell = [1.0, 0.0, 0.0];
        }
        let m = Mapping::along_edges(&leds, cols as u8, rows as u8, &Look::default());
        let mut out = Vec::new();
        m.colors(&edges, &mut out);
        // Clockwise from the bottom left: the left side first (35 LEDs), then the top.
        let top_middle = out[35 + 32].1;
        assert!(top_middle[1] > 0.8, "the LED in front of the green band is green: {top_middle:?}");
        let top_quarter = out[35 + 16].1;
        assert!(top_quarter[2] > 0.99, "a quarter along, the top is blue: {top_quarter:?}");
        let left = out[17].1;
        assert!(left[0] > 0.99, "the left side is red: {left:?}");
        // On the grid, the same band is a tenth of a cell: lost in the blue around it.
        let grid: Vec<Rgb> = (0..16 * 9).map(|_| [0.0, 0.0, 1.0]).collect();
        let on_grid = Mapping::new(&leds, 16, 9, &Look::default());
        on_grid.colors(&grid, &mut out);
        assert!(out[35 + 32].1[1] < 0.01);
    }

    #[test]
    fn a_strip_reads_the_grid_of_a_track_without_edges() {
        let cfg = crate::config::WledConfig { top: 10, ..Default::default() };
        let leds = crate::wled::channels(&cfg).unwrap();
        let look = Look { warm_greys: 0.0, saturation: 1.0, ..Look::default() };
        let mut r = Renderer::for_strip(&leds);
        let red = Track { cols: 16, rows: 9, ..track([255, 0, 0].repeat(16 * 9 * 2)) };
        let colors = r.colors(&red, 0.0, &look, 0.02);
        assert_eq!(colors.len(), 10);
        assert!(colors.iter().all(|c| c.1[0] > 0.99), "{colors:?}");
    }

    #[test]
    fn left_light_sees_left_of_screen() {
        let ch = |id, x| Channel { channel_id: id, position: Position { x, y: 0.8, z: 0.0 } };
        let m = Mapping::new(&[ch(0, -1.0), ch(1, 1.0)], 16, 9, &Look::default());
        // Grid: left half red, right half blue.
        let grid: Vec<Rgb> = (0..16 * 9).map(|i| if i % 16 < 8 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }).collect();
        let mut out = Vec::new();
        m.colors(&grid, &mut out);
        assert!(out[0].1[0] > 0.95 && out[0].1[2] < 0.05, "{:?}", out[0]);
        assert!(out[1].1[2] > 0.95 && out[1].1[0] < 0.05, "{:?}", out[1]);
    }

    use proptest::prelude::*;

    fn lights_at(positions: &[(f32, f32)]) -> Vec<Channel> {
        let at = |(i, (x, z)): (usize, &(f32, f32))| Channel { channel_id: i as u8, position: Position { x: *x, y: 0.0, z: *z } };
        positions.iter().enumerate().map(at).collect()
    }

    /// Every channel reads cells of the screen, with weights adding up to 1.
    fn reads_the_screen(m: &Mapping, cells: usize) -> Result<(), TestCaseError> {
        for (id, w) in &m.channels {
            let total: f32 = w.iter().map(|(_, k)| k).sum();
            prop_assert!((total - 1.0).abs() < 1e-3, "channel {id} weighs {total}");
            prop_assert!(w.iter().all(|(i, k)| *i < cells && *k > 0.0), "channel {id}: {w:?}");
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Invariant: every light reads some of the screen, wherever it sits and whatever the spread.
        #[test]
        fn every_light_reads_some_of_the_screen(
            positions in prop::collection::vec((-1f32..=1.0, -1f32..=1.0), 1..10), spread in 0f32..6.0, fit_area: bool,
        ) {
            let m = Mapping::new(&lights_at(&positions), 16, 9, &Look { spread, fit_area, ..Look::default() });
            reads_the_screen(&m, 16 * 9)?;
        }

        /// 388efed (stretch positions to the area): however close to the
        /// center Hue places them, the leftmost light reads the left edge of
        /// the screen and the rightmost its right edge.
        #[test]
        fn lights_grouped_around_the_tv_still_reach_the_edges(
            xs in prop::collection::vec(-1f32..=1.0, 2..8), z in -1f32..=1.0,
        ) {
            let (lo, hi) = xs.iter().fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
            prop_assume!(hi - lo > 0.2);
            let m = Mapping::new(&lights_at(&xs.iter().map(|x| (*x, z)).collect::<Vec<_>>()), 16, 9, &Look::default());
            // Where on the screen's width a light reads, on average: 0 is the left edge, 1 the right.
            let reads = |x: f32| {
                let w = &m.channels[xs.iter().position(|v| *v == x).unwrap()].1;
                w.iter().map(|(i, k)| ((i % 16) as f32 + 0.5) / 16.0 * k).sum::<f32>()
            };
            prop_assert!(reads(lo) < 0.2 && reads(hi) > 0.8, "{} {}", reads(lo), reads(hi));
        }

        /// Invariant (a counterexample fixed: under 28 % of spread, a LED
        /// between two Edge cells read none and stayed black): every LED of a
        /// Strip reads some of the Edges.
        #[test]
        fn every_led_reads_some_of_the_edges(sides in [0u16..60, 0u16..60, 0u16..60, 0u16..60], spread in 0f32..6.0) {
            prop_assume!(sides.iter().sum::<u16>() > 0);
            let [left, top, right, bottom] = sides;
            let cfg = crate::config::WledConfig { left, top, right, bottom, ..Default::default() };
            let leds = crate::wled::channels(&cfg).unwrap();
            let m = Mapping::along_edges(&leds, 64, 36, &Look { spread, ..Look::default() });
            reads_the_screen(&m, 2 * (64 + 36))?;
        }
    }
}
