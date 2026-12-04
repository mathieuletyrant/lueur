//! Where the film is, from Jellyfin's playback reports.
//!
//! Apps report their position every few seconds, each on its own schedule.
//! The clock times the reports itself, learns how late each app's check-in
//! runs, and once locked only re-syncs on a seek, a pause or a new film.
//! Between those, single reports are noisy (an Apple TV's swing ±0.4 s
//! around the truth every few seconds): the clock follows the mean of the
//! last reports' errors, gently, so it stays put instead of chasing each one.

use crate::config::SyncConfig;
use crate::jellyfin::NowPlaying;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// What a playback report did to the clock.
#[derive(Debug, PartialEq)]
pub enum Correction {
    /// Started again from the report: a new film, a pause or a resume.
    Restarted,
    /// The report disagreed by more than `jump`: the clock jumped by `error`
    /// seconds (positive: the app was ahead of the clock).
    Jumped { error: f64 },
    /// The recent reports, together, disagree by more than `drift`: part of
    /// `error` corrected.
    Nudged { error: f64 },
    /// Close enough: nothing changed.
    Steady { error: f64 },
}

pub struct PlaybackClock {
    /// Learn each app's report delay.
    learn: bool,
    /// Errors above this re-sync at once (seconds).
    jump: f64,
    /// Errors above this, in the mean of recent reports, are corrected gently (seconds).
    drift: f64,
    /// The last report whose position changed, when we saw it, and whether it was paused.
    seen: Option<(String, i64, Instant, bool)>,
    /// Learned check-in delay of each device's app (seconds).
    delays: HashMap<String, f64>,
    device: String,
    item: Option<String>,
    paused: bool,
    /// Film position at an instant; the clock runs from there.
    anchor: Option<(Instant, f64)>,
    /// Gentle corrections since the anchor (seconds), added to it.
    offset: f64,
    /// The last reports' errors against the anchor alone (without `offset`).
    errors: VecDeque<f64>,
}

/// How many reports the mean looks at: about 40 s of an Apple TV's, longer
/// than its swings, so they cancel out.
const WINDOW: usize = 30;
/// Reports needed before the mean may correct anything.
const MIN_REPORTS: usize = 3;
/// The part of the mean's error corrected at each report.
const GAIN: f64 = 0.3;

impl PlaybackClock {
    pub fn new(cfg: &SyncConfig) -> Self {
        Self {
            learn: cfg.learn_report_delay,
            jump: cfg.jump_ms / 1000.0,
            drift: cfg.drift_ms / 1000.0,
            seen: None,
            delays: HashMap::new(),
            device: String::new(),
            item: None,
            paused: false,
            anchor: None,
            offset: 0.0,
            errors: VecDeque::new(),
        }
    }

    /// Takes a report seen at `np.at` and says what it changed.
    pub fn report(&mut self, np: &NowPlaying) -> Correction {
        let reported = self.estimate(np);
        let expected = self.position(np.at);
        let changed = self.item.as_deref() != Some(&np.item_id) || self.paused != np.paused;
        self.item = Some(np.item_id.clone());
        self.paused = np.paused;
        let (Some(expected), false) = (expected, changed) else {
            self.restart(np.at, reported);
            return Correction::Restarted;
        };
        let error = reported - expected;
        if error.abs() > self.jump {
            self.restart(np.at, reported);
            return Correction::Jumped { error };
        }
        if self.paused {
            // Not moving: nothing to average.
            return Correction::Steady { error };
        }
        if self.errors.len() == WINDOW {
            self.errors.pop_front();
        }
        self.errors.push_back(error + self.offset);
        let off = self.errors.iter().sum::<f64>() / self.errors.len() as f64 - self.offset;
        if self.errors.len() >= MIN_REPORTS && off.abs() > self.drift {
            self.offset += off * GAIN;
            Correction::Nudged { error: off }
        } else {
            Correction::Steady { error }
        }
    }

    /// Runs from `position` at `at`, forgetting past errors.
    fn restart(&mut self, at: Instant, position: f64) {
        self.anchor = Some((at, position));
        self.offset = 0.0;
        self.errors.clear();
    }

    /// Where the film is at `when`, once a report came in.
    pub fn position(&self, when: Instant) -> Option<f64> {
        let (i, p) = self.anchor?;
        let p = p + self.offset;
        Some(if self.paused { p } else { p + when.saturating_duration_since(i).as_secs_f64() })
    }

    /// How late the current app's check-in runs, as learned (seconds).
    pub fn report_delay(&self) -> Option<f64> {
        self.delays.get(&self.device).copied()
    }

    /// Nothing plays any more.
    pub fn reset(&mut self) {
        (self.seen, self.item, self.anchor, self.paused) = (None, None, None, false);
        (self.offset, self.errors) = (0.0, VecDeque::new());
    }

    /// The position this report stands for at `np.at`. We extrapolate from
    /// the moment *we* saw the reported position change (one poll late at
    /// most); `LastPlaybackCheckIn` is only used the first time, minus the
    /// app's delay. When a new report arrives, the check-in's age at that
    /// moment *is* that delay, which is how it is learned.
    fn estimate(&mut self, np: &NowPlaying) -> f64 {
        let position = np.ticks as f64 / 1e7;
        self.device.clone_from(&np.device);
        let delay = self.delays.get(&np.device).copied();
        match &mut self.seen {
            // Paused, or just resumed: the position hasn't moved; run from here.
            Some((item, ticks, at, was_paused)) if *item == np.item_id && (np.paused || *was_paused) => {
                (*ticks, *at, *was_paused) = (np.ticks, np.at, np.paused);
                position
            }
            Some((item, ticks, at, _)) if *item == np.item_id && *ticks == np.ticks => {
                position + np.at.saturating_duration_since(*at).as_secs_f64()
            }
            Some((item, ticks, at, _)) if *item == np.item_id => {
                (*ticks, *at) = (np.ticks, np.at);
                if let Some(a) = np.checkin_age.filter(|a| self.learn && (-30.0..30.0).contains(a)) {
                    self.delays.insert(np.device.clone(), delay.map_or(a, |d| d * 0.7 + a * 0.3));
                }
                position
            }
            _ => {
                let age = np.checkin_age.filter(|a| !np.paused && (0.0..6.0 * 3600.0).contains(a)).unwrap_or(0.0);
                let age = (age - if self.learn { delay.unwrap_or(0.0) } else { 0.0 }).max(0.0);
                let at = np.at.checked_sub(Duration::from_secs_f64(age)).unwrap_or(np.at);
                self.seen = Some((np.item_id.clone(), np.ticks, at, np.paused));
                position + age
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sync(learn: bool, jump: f64, drift: f64) -> SyncConfig {
        SyncConfig { learn_report_delay: learn, jump_ms: jump * 1000.0, drift_ms: drift * 1000.0 }
    }

    /// A report of `item` at `pos` seconds, seen `dt` seconds after `t0`.
    fn np(t0: Instant, item: &str, pos: f64, dt: f64, paused: bool, checkin_age: Option<f64>) -> NowPlaying {
        NowPlaying {
            item_id: item.into(),
            name: String::new(),
            path: None,
            device: "Apple TV".into(),
            ticks: (pos * 1e7) as i64,
            paused,
            checkin_age,
            at: t0 + Duration::from_secs_f64(dt),
        }
    }

    #[test]
    fn extrapolates_from_when_the_report_changed() {
        let t0 = Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut c = PlaybackClock::new(&sync(false, 0.75, 0.1));
        // First sight: trust the check-in age once.
        assert_eq!(c.report(&np(t0, "a", 100.0, 0.0, false, Some(2.0))), Correction::Restarted);
        assert_eq!(c.position(at(0.0)), Some(102.0));
        // The same report again 3 s later: the clock just runs.
        assert!(matches!(c.report(&np(t0, "a", 100.0, 3.0, false, Some(2.0))), Correction::Steady { .. }));
        assert_eq!(c.position(at(3.0)), Some(105.0));
        // A new report is the position now, whatever the check-in says.
        c.report(&np(t0, "a", 106.0, 6.0, false, Some(9.0)));
        assert!((c.position(at(6.0)).unwrap() - 106.0).abs() < 0.25);
        // Paused for a minute, then resumed with the same report (no report in
        // between): no jump forward.
        c.report(&np(t0, "a", 107.0, 8.0, true, None));
        assert_eq!(c.position(at(68.0)), Some(107.0));
        assert_eq!(c.report(&np(t0, "a", 107.0, 69.0, false, None)), Correction::Restarted);
        assert_eq!(c.position(at(70.0)), Some(108.0));
    }

    #[test]
    fn learns_the_app_report_delay_and_corrects_the_first_sight() {
        let t0 = Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut c = PlaybackClock::new(&sync(true, 0.75, 0.1));
        // An app whose check-in is 4 s older than its reports.
        c.report(&np(t0, "a", 100.0, 0.0, false, Some(4.0)));
        c.report(&np(t0, "a", 110.0, 10.0, false, Some(4.0)));
        assert_eq!(c.report_delay(), Some(4.0));
        // Next film, first sight 2 s after a report: 6 s of check-in age, 2 s really.
        c.report(&np(t0, "b", 50.0, 20.0, false, Some(6.0)));
        assert_eq!(c.position(at(20.0)), Some(52.0));
        // Learning off: the check-in is taken as is.
        let mut c = PlaybackClock::new(&sync(false, 0.75, 0.1));
        c.report(&np(t0, "c", 50.0, 20.0, false, Some(6.0)));
        assert_eq!(c.position(at(20.0)), Some(56.0));
    }

    #[test]
    fn pause_seek_while_paused_then_resume() {
        let t0 = Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut c = PlaybackClock::new(&sync(true, 0.75, 0.1));
        c.report(&np(t0, "a", 600.0, 0.0, false, None));
        // Pause at 10:00: frozen.
        c.report(&np(t0, "a", 600.0, 1.0, true, None));
        assert_eq!(c.position(at(20.0)), Some(600.0));
        // Seek to 25:00 while paused: the still moves there at once.
        assert_eq!(c.report(&np(t0, "a", 1500.0, 20.0, true, None)), Correction::Jumped { error: 900.0 });
        assert_eq!(c.position(at(40.0)), Some(1500.0));
        // Resume a minute later: runs from 25:00, not 25:00 plus the pause.
        assert_eq!(c.report(&np(t0, "a", 1500.0, 80.0, false, None)), Correction::Restarted);
        assert_eq!(c.position(at(82.0)), Some(1502.0));
        // The app reports the seek only on resume: same result.
        let mut c = PlaybackClock::new(&sync(true, 0.75, 0.1));
        c.report(&np(t0, "a", 600.0, 0.0, false, None));
        c.report(&np(t0, "a", 600.0, 1.0, true, None));
        c.report(&np(t0, "a", 1500.0, 80.0, false, None));
        assert_eq!(c.position(at(82.0)), Some(1502.0));
    }

    #[test]
    fn locks_ignores_noise_and_jumps_on_a_seek() {
        let t0 = Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut c = PlaybackClock::new(&sync(false, 1.5, 0.25));
        assert_eq!(c.report(&np(t0, "a", 100.0, 0.0, false, None)), Correction::Restarted);
        // A slightly noisy report: ignored.
        assert!(matches!(c.report(&np(t0, "a", 110.1, 10.0, false, None)), Correction::Steady { .. }));
        assert!((c.position(at(10.0)).unwrap() - 110.0).abs() < 1e-9);
        // One report off by 0.5 s: not enough to move.
        assert!(matches!(c.report(&np(t0, "a", 120.5, 20.0, false, None)), Correction::Steady { .. }));
        // The app keeps saying so: the clock moves part of the way, then the rest.
        let Correction::Nudged { error } = c.report(&np(t0, "a", 121.5, 21.0, false, None)) else { panic!() };
        assert!(error > 0.3 && error < 0.5, "{error}");
        assert!(c.position(at(21.0)).unwrap() > 121.05);
        for s in 22..60 {
            c.report(&np(t0, "a", s as f64 + 100.5, s as f64, false, None));
        }
        assert!((c.position(at(59.0)).unwrap() - 159.5).abs() < 0.25, "{:?}", c.position(at(59.0)));
        // The app 2 s ahead: the clock jumps there, and says by how much.
        let ahead = c.position(at(60.0)).unwrap() + 2.0;
        let Correction::Jumped { error } = c.report(&np(t0, "a", ahead, 60.0, false, None)) else { panic!() };
        assert!((error - 2.0).abs() < 1e-6, "{error}");
        assert!((c.position(at(60.0)).unwrap() - ahead).abs() < 1e-9);
        // A seek: immediate re-sync.
        assert!(matches!(c.report(&np(t0, "a", 300.0, 61.0, false, None)), Correction::Jumped { .. }));
        // Pause: the clock stops.
        c.report(&np(t0, "a", 301.0, 62.0, true, None));
        assert_eq!(c.position(at(90.0)), Some(301.0));
        c.reset();
        assert_eq!(c.position(at(90.0)), None);
    }

    #[test]
    fn stays_put_while_reports_swing_around_the_truth() {
        let t0 = Instant::now();
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut c = PlaybackClock::new(&sync(false, 0.75, 0.1));
        c.report(&np(t0, "a", 300.0, 0.0, false, None));
        // As an Apple TV does: about +0.4 s for a while, then about -0.4 s, around the truth.
        let mut nudges = 0;
        let mut worst: f64 = 0.0;
        for k in 1..60 {
            let s = k as f64 * 1.4;
            let swing = if (k / 7) % 2 == 0 { 0.4 } else { -0.4 } * (1.0 - (k % 7) as f64 / 10.0);
            if matches!(c.report(&np(t0, "a", 300.0 + s + swing, s, false, None)), Correction::Nudged { .. }) {
                nudges += 1;
            }
            worst = worst.max((c.position(at(s)).unwrap() - (300.0 + s)).abs());
        }
        assert!(worst < 0.2, "the clock strayed {worst:.2} s from the truth");
        assert!(nudges < 10, "{nudges} nudges");
    }

    proptest! {
        /// 7a855d3: resuming never adds the pause, however long it lasted and
        /// whether or not the app reported during it.
        #[test]
        fn resuming_never_adds_the_pause(
            pos in 0f64..7200.0, played in 1f64..100.0, pause in 0.1f64..100_000.0,
            reports in 0usize..5, after in 0f64..60.0, learn: bool,
        ) {
            let t0 = Instant::now();
            let at = |s: f64| t0 + Duration::from_secs_f64(s);
            let mut c = PlaybackClock::new(&sync(learn, 0.75, 0.1));
            c.report(&np(t0, "a", pos, 0.0, false, None));
            let stopped = pos + played;
            for k in 0..=reports {
                let s = played + pause * k as f64 / (reports + 1) as f64;
                c.report(&np(t0, "a", stopped, s, true, None));
                prop_assert!((c.position(at(s + 1.0)).unwrap() - stopped).abs() < 1e-6);
            }
            prop_assert_eq!(c.report(&np(t0, "a", stopped, played + pause, false, None)), Correction::Restarted);
            let got = c.position(at(played + pause + after)).unwrap();
            prop_assert!((got - (stopped + after)).abs() < 1e-6, "{got} for {}", stopped + after);
        }

        /// 88ed7c6: the position is extrapolated from when the report changed.
        /// The same report seen again and again, whatever its check-in says, moves nothing.
        #[test]
        fn the_same_report_seen_again_moves_nothing(
            pos in 0f64..7200.0, gaps in prop::collection::vec(0.01f64..5.0, 1..40), checkin in prop::option::of(0f64..30.0),
        ) {
            let t0 = Instant::now();
            let mut c = PlaybackClock::new(&sync(false, 0.75, 0.1));
            c.report(&np(t0, "a", pos, 0.0, false, checkin));
            let start = c.position(t0).unwrap();
            let mut s = 0.0;
            for gap in gaps {
                s += gap;
                let correction = c.report(&np(t0, "a", pos, s, false, checkin.map(|age| age + s)));
                prop_assert!(matches!(correction, Correction::Steady { error } if error.abs() < 1e-6), "{correction:?}");
                let now = c.position(t0 + Duration::from_secs_f64(s)).unwrap();
                prop_assert!((now - (start + s)).abs() < 1e-6, "{now} for {}", start + s);
            }
        }

        /// 825089d: reports swinging around the truth never make the clock
        /// jump, and it stays within their swing instead of chasing each one.
        #[test]
        fn noisy_reports_never_make_the_clock_jump(
            noise in prop::collection::vec(-0.3f64..0.3, 2..80), every in 0.5f64..3.0,
        ) {
            let t0 = Instant::now();
            let mut c = PlaybackClock::new(&sync(false, 0.75, 0.1));
            for (k, n) in noise.iter().enumerate() {
                let s = k as f64 * every;
                let correction = c.report(&np(t0, "a", 300.0 + s + n, s, false, None));
                prop_assert_eq!(matches!(correction, Correction::Restarted | Correction::Jumped { .. }), k == 0, "{:?}", correction);
                let off = c.position(t0 + Duration::from_secs_f64(s)).unwrap() - (300.0 + s);
                prop_assert!(off.abs() <= 0.3 + 1e-6, "{off} s from the truth");
            }
        }

        /// Invariant: between two reports the clock runs at the film's speed; paused, it holds still.
        #[test]
        fn between_reports_the_clock_runs_at_film_speed(pos in 0f64..7200.0, a in 0f64..1000.0, b in 0f64..1000.0, paused: bool) {
            let t0 = Instant::now();
            let mut c = PlaybackClock::new(&sync(true, 0.75, 0.1));
            c.report(&np(t0, "a", pos, 0.0, paused, None));
            let at = |s: f64| c.position(t0 + Duration::from_secs_f64(s)).unwrap();
            let ran = if paused { 0.0 } else { b - a };
            prop_assert!((at(b) - at(a) - ran).abs() < 1e-6);
        }
    }
}
