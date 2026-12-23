//! Several TVs, one bridge: which Room a session belongs to, and which Room
//! has the lights. The bridge streams to one Area at a time, so Rooms take turns.

use crate::config::{TurnMode, TurnsConfig};
use crate::jellyfin::NowPlaying;
use crate::player::PAUSE_TIMEOUT;
use std::time::{Duration, Instant};

/// The Room a session belongs to, given each Room's `devices` filter in lower
/// case: the one naming the device exactly, else one naming a part of it or of
/// its client, else one that follows any device.
pub fn room_of(device: &str, client: &str, devices: &[Option<String>]) -> Option<usize> {
    let (device, client) = (device.to_lowercase(), client.to_lowercase());
    let named = |test: &dyn Fn(&str) -> bool| devices.iter().position(|d| d.as_deref().is_some_and(test));
    named(&|d| d == device)
        .or_else(|| named(&|d| device.contains(d) || client.contains(d)))
        .or_else(|| devices.iter().position(Option::is_none))
}

/// Whose turn it is: the Room that started playing first keeps the lights
/// until it stops, then the one that started next; or, by priority, the first
/// one in order that plays. Paused for long, its lights are back to normal
/// already: another Room may take them. A Room given the lights by hand keeps
/// them the same way, whatever the mode.
pub struct Turn {
    mode: TurnMode,
    /// How long the holder keeps the lights once stopped.
    keep: Duration,
    holder: Option<usize>,
    /// The holder got the lights by hand.
    given: bool,
    /// Since when the holder is paused or stopped.
    quiet_since: Option<Instant>,
    /// The Rooms that play, in the order they started.
    started: Vec<usize>,
}

impl Turn {
    pub fn new(cfg: &TurnsConfig) -> Self {
        let keep = Duration::from_secs(cfg.keep_seconds.into());
        Self { mode: cfg.mode, keep, holder: None, given: false, quiet_since: None, started: Vec::new() }
    }

    /// Gives the lights to a Room, until it stops.
    pub fn give(&mut self, room: usize) {
        (self.holder, self.quiet_since, self.given) = (Some(room), None, true);
    }

    /// The Room to follow at `now`, from what each one plays.
    pub fn next(&mut self, playing: &[Option<NowPlaying>], now: Instant) -> Option<usize> {
        let session = |i: usize| playing.get(i).and_then(Option::as_ref);
        let runs = |i: usize| session(i).is_some_and(|np| !np.paused);
        self.started.retain(|&i| runs(i));
        for i in (0..playing.len()).filter(|&i| runs(i)) {
            if !self.started.contains(&i) {
                self.started.push(i);
            }
        }
        let quiet = self.holder.filter(|&h| !runs(h)).map(|_| self.quiet_since.unwrap_or(now));
        let kept = self.holder.filter(|&h| {
            let patience = if session(h).is_some() { PAUSE_TIMEOUT } else { self.keep };
            quiet.is_none_or(|since| now - since < patience)
        });
        let due = match self.mode {
            _ if self.given && kept.is_some() => kept,
            TurnMode::First => kept.or(self.started.first().copied()),
            // The Rooms come in order.
            TurnMode::Priority => self.started.iter().copied().chain(kept).min(),
        };
        let next = due
            .or(self.holder.filter(|&h| session(h).is_some()))
            .or_else(|| (0..playing.len()).find(|&i| session(i).is_some()));
        self.quiet_since = if next == self.holder {
            quiet
        } else {
            // First seen paused (a session left behind): it makes nobody wait.
            next.filter(|&i| !runs(i)).map(|_| now.checked_sub(PAUSE_TIMEOUT).unwrap_or(now))
        };
        self.given &= kept.is_some() && next == self.holder;
        self.holder = next;
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const BETWEEN_EPISODES: Duration = Duration::from_secs(10);

    fn turn_in(mode: TurnMode) -> Turn {
        Turn::new(&TurnsConfig { mode, keep_seconds: 10, ..Default::default() })
    }

    fn np(paused: bool) -> Option<NowPlaying> {
        Some(NowPlaying {
            item_id: "film".into(),
            name: "Film".into(),
            path: None,
            device: "TV".into(),
            ticks: 0,
            paused,
            checkin_age: None,
            at: Instant::now(),
        })
    }

    fn devices(names: &[&str]) -> Vec<Option<String>> {
        names.iter().map(|n| (!n.is_empty()).then(|| n.to_lowercase())).collect()
    }

    #[test]
    fn a_session_goes_to_the_room_that_names_it_best() {
        let rooms = devices(&["", "TV", "Bedroom TV"]);
        assert_eq!(room_of("Bedroom TV", "Roku", &rooms), Some(2), "exact, before a part of the name");
        assert_eq!(room_of("Kitchen TV", "Roku", &rooms), Some(1), "a part of the name, before any device");
        assert_eq!(room_of("Phone", "Jellyfin Mobile", &rooms), Some(0), "any device");
        assert_eq!(room_of("Phone", "Jellyfin Roku", &devices(&["TV", "roku"])), Some(1), "by client");
        assert_eq!(room_of("Phone", "Jellyfin Mobile", &devices(&["TV"])), None);
    }

    #[test]
    fn the_first_room_keeps_the_lights_until_it_stops() {
        let now = Instant::now();
        let mut turn = turn_in(TurnMode::First);
        assert_eq!(turn.next(&[None, np(false)], now), Some(1));
        assert_eq!(turn.next(&[np(false), np(false)], now), Some(1));
        assert_eq!(turn.next(&[np(false), None], now), Some(1), "maybe between two episodes");
        assert_eq!(turn.next(&[np(false), None], now + BETWEEN_EPISODES), Some(0));
        assert_eq!(turn.next(&[], now + BETWEEN_EPISODES), Some(0));
        assert_eq!(turn.next(&[], now + BETWEEN_EPISODES * 2), None);
    }

    #[test]
    fn the_next_episode_keeps_the_lights_from_another_room() {
        let now = Instant::now();
        let mut turn = turn_in(TurnMode::First);
        turn.next(&[None, np(false)], now);
        turn.next(&[np(false), None], now);
        let later = now + BETWEEN_EPISODES / 2;
        assert_eq!(turn.next(&[np(false), np(false)], later), Some(1));
        assert_eq!(turn.next(&[np(false), None], later + BETWEEN_EPISODES / 2), Some(1), "a new gap, counted anew");
    }

    #[test]
    fn by_priority_a_higher_room_takes_the_lights_and_gives_them_back() {
        let now = Instant::now();
        let mut turn = turn_in(TurnMode::Priority);
        assert_eq!(turn.next(&[None, np(false)], now), Some(1));
        assert_eq!(turn.next(&[np(false), np(false)], now), Some(0), "even mid-film");
        assert_eq!(turn.next(&[np(true), np(false)], now), Some(0), "a short pause keeps them");
        assert_eq!(turn.next(&[np(true), np(false)], now + PAUSE_TIMEOUT), Some(1));
        assert_eq!(turn.next(&[np(false), np(false)], now + PAUSE_TIMEOUT), Some(0), "back as soon as it resumes");
    }

    #[test]
    fn a_room_given_the_lights_keeps_them_until_it_stops() {
        for mode in [TurnMode::First, TurnMode::Priority] {
            let now = Instant::now();
            let mut turn = turn_in(mode);
            turn.next(&[np(false), np(false)], now);
            turn.give(1);
            assert_eq!(turn.next(&[np(false), np(false)], now), Some(1));
            assert_eq!(turn.next(&[np(false), np(true)], now), Some(1), "a short pause keeps them");
            assert_eq!(turn.next(&[np(false), np(false)], now + PAUSE_TIMEOUT), Some(1));
            assert_eq!(turn.next(&[np(false), None], now + PAUSE_TIMEOUT), Some(1), "maybe between two episodes");
            let stopped = now + PAUSE_TIMEOUT + BETWEEN_EPISODES;
            assert_eq!(turn.next(&[np(false), None], stopped), Some(0));
            // Only that once: the mode decides again.
            assert_eq!(turn.next(&[np(false), np(false)], stopped), Some(0));
        }
    }

    #[test]
    fn the_room_that_started_next_comes_next() {
        let now = Instant::now();
        let mut turn = turn_in(TurnMode::First);
        turn.next(&[None, np(false), None], now);
        turn.next(&[None, np(false), np(false)], now);
        turn.next(&[np(false), np(false), np(false)], now);
        turn.next(&[np(false), None, np(false)], now);
        assert_eq!(turn.next(&[np(false), None, np(false)], now + BETWEEN_EPISODES), Some(2));
    }

    #[test]
    fn a_long_pause_gives_the_lights_to_a_room_that_plays() {
        let now = Instant::now() + Duration::from_secs(100);
        let mut turn = turn_in(TurnMode::First);
        turn.next(&[np(false), np(false)], now);
        assert_eq!(turn.next(&[np(true), np(false)], now), Some(0));
        assert_eq!(turn.next(&[np(true), np(false)], now + PAUSE_TIMEOUT / 2), Some(0), "a short pause keeps them");
        assert_eq!(turn.next(&[np(true), np(false)], now + PAUSE_TIMEOUT), Some(1));
        assert_eq!(turn.next(&[np(false), np(false)], now + PAUSE_TIMEOUT), Some(1), "resumed too late");
    }

    #[test]
    fn a_session_left_paused_never_makes_another_room_wait() {
        let now = Instant::now() + Duration::from_secs(100);
        let mut turn = turn_in(TurnMode::First);
        assert_eq!(turn.next(&[np(true), None], now), Some(0));
        assert_eq!(turn.next(&[np(true), np(false)], now), Some(1));
    }

    proptest! {
        /// Invariant: the lights follow a Room whenever one has a session, only
        /// stay without one on the Room they were on, and never leave a Room that still plays.
        #[test]
        fn a_room_that_plays_is_never_left(
            steps in prop::collection::vec((0u64..60, prop::collection::vec(prop::option::of(any::<bool>()), 3)), 1..40),
        ) {
            let (mut turn, mut now, mut last) = (turn_in(TurnMode::First), Instant::now() + Duration::from_secs(100), None);
            for (dt, rooms) in steps {
                now += Duration::from_secs(dt);
                let playing: Vec<_> = rooms.iter().map(|p| p.and_then(np)).collect();
                let next = turn.next(&playing, now);
                prop_assert!(next.is_some() || rooms.iter().all(Option::is_none));
                prop_assert!(next.is_none_or(|i: usize| rooms[i].is_some()) || next == last);
                if let Some(l) = last.filter(|&l: &usize| rooms[l] == Some(false)) {
                    prop_assert_eq!(next, Some(l));
                }
                last = next;
            }
        }
    }
}
