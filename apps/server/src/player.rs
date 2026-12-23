//! Main loop: follows Jellyfin, loads the track of the current film and
//! streams colors to the lights at 50 or 60 frames per second.

use crate::clock::{Correction, PlaybackClock};
use crate::color::{Look, Rgb, linear_to_srgb, luminance};
use crate::config::{Config, Room};
use crate::diagnostics::{Diagnostics, Frame, Step, Summary};
use crate::hue::{self, Area, Bridge, Channel};
use crate::jellyfin::{Jellyfin, NowPlaying};
use crate::lights::{AnySink, HueSink, Lights};
use crate::queue::Queue;
use crate::render::Renderer;
use crate::rooms::Turn;
use crate::track::{self, Track};
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, watch};
use tracing::{debug, info, warn};

/// Time between two frames: 60 per second for a WLED Strip, which shows each
/// one; 50 for the bridge, which keeps about 25 and smooths on its own.
fn frame(cfg: &Config) -> Duration {
    if cfg.wled.host.is_empty() { Duration::from_millis(20) } else { Duration::from_micros(16_667) }
}
pub const PAUSE_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY_TRACK: Duration = Duration::from_secs(5);
/// A frame this late is logged: the lights froze, then caught up at once.
const STALL_LOGGED: f32 = 0.25;

/// What the player is doing, for the UI.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    /// Why the player is not running (not paired, bridge unreachable…).
    pub error: Option<String>,
    pub jellyfin_error: Option<String>,
    /// The Room whose lights these are, by id, and its Area.
    pub room: Option<String>,
    pub area: Option<String>,
    pub playing: Option<Playing>,
    pub streaming: bool,
    /// Area channels with the color they show right now.
    pub channels: Vec<LiveChannel>,
    /// Every Room, lit or not.
    pub rooms: Vec<RoomStatus>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoomStatus {
    pub id: String,
    pub area: Option<String>,
    /// Always black here.
    pub channels: Vec<LiveChannel>,
    /// The film it plays, with or without the lights.
    pub playing: Option<String>,
    /// Why this Room has no lights (Area deleted…); the others still work.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Playing {
    pub title: String,
    /// The video, as lueur sees it (for frames in the UI).
    pub path: Option<PathBuf>,
    pub device: String,
    pub position: f64,
    pub duration: Option<f64>,
    pub paused: bool,
    pub has_track: bool,
    /// How late the app's check-in runs, as learned (seconds).
    pub report_delay: Option<f64>,
    /// Brightness gain applied to this film (auto exposure).
    pub exposure: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveChannel {
    pub id: u8,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// sRGB, black when not streaming.
    pub color: [u8; 3],
}

/// State shared between the player and the API: the Look can change while
/// a film plays, the status is read by the UI, and the UI can ask for a
/// still frame or the test pattern, which the player shows when no film does.
#[derive(Default)]
pub struct Live {
    /// Each Room's Look, by id.
    pub looks: Mutex<BTreeMap<String, Look>>,
    pub status: Mutex<Status>,
    pub hold: Mutex<Option<Hold>>,
    pub test: Mutex<Option<TestPattern>>,
    /// The Room the user gives the lights to, by id, until the player sees it.
    pub give: Mutex<Option<String>>,
    /// The user switched the lights off: films leave them alone.
    pub off: std::sync::atomic::AtomicBool,
}

/// A moment of a video held on the lights, to tune the Look in front of them.
#[derive(Debug, Clone, Serialize)]
pub struct Hold {
    pub room: Option<String>,
    pub path: PathBuf,
    pub t: f64,
    #[serde(skip)]
    pub until: Instant,
}

/// The rainbow, or one channel blinking (to find a light), for a few seconds.
#[derive(Debug, Clone)]
pub struct TestPattern {
    pub room: Option<String>,
    pub only: Option<u8>,
    pub start: Instant,
    pub until: Instant,
}

impl TestPattern {
    fn colors(&self, channels: &[Channel], now: Instant) -> Vec<(u8, Rgb)> {
        let t = (now - self.start).as_secs_f32();
        let n = channels.len().max(1) as f32;
        channels
            .iter()
            .enumerate()
            .map(|(i, ch)| match self.only {
                Some(id) if id == ch.channel_id && t.fract() < 0.6 => (id, [1.0; 3]),
                Some(_) => (ch.channel_id, [0.0; 3]),
                None => (ch.channel_id, hue_to_rgb(t * 0.25 + i as f32 / n)),
            })
            .collect()
    }
}

impl Live {
    fn status(&self) -> std::sync::MutexGuard<'_, Status> {
        self.status.lock().unwrap()
    }

    /// The Look of a Room.
    fn look(&self, room: &str) -> Look {
        self.looks.lock().unwrap().get(room).cloned().unwrap_or_default()
    }

    /// Publishes what the lights show (black when `colors` misses a channel).
    pub fn set_streaming(&self, on: bool, colors: &[(u8, Rgb)]) {
        let mut st = self.status.lock().unwrap();
        st.streaming = on;
        for ch in st.channels.iter_mut() {
            let c = colors.iter().find(|c| c.0 == ch.id).map(|c| c.1).unwrap_or_default();
            ch.color = c.map(|v| (linear_to_srgb(v) * 255.0).round() as u8);
        }
    }
}

pub struct Player {
    cfg: Config,
    rooms: Vec<RoomLights>,
    /// The Room whose lights are in use: always one with an output.
    active: usize,
    live: Arc<Live>,
    queue: Arc<Queue>,
}

/// A Room and where its colors go, unless its Area can't be found.
struct RoomLights {
    id: String,
    output: Option<Output>,
}

struct Output {
    area: String,
    channels: Vec<Channel>,
    lights: Lights<AnySink>,
    renderer: Renderer,
    still_renderer: Renderer,
}

/// The bridge's Areas (none needed for a WLED Strip).
async fn areas(cfg: &Config) -> Result<Vec<Area>> {
    if cfg.wled.host.is_empty() { Bridge::new(&cfg.hue).areas().await } else { Ok(Vec::new()) }
}

/// Where a Room's colors go, with its name and Channels: the WLED Strip when
/// one is configured, the Room's Hue Area otherwise.
fn output(cfg: &Config, room: &Room, areas: &[Area]) -> Result<(String, Vec<Channel>, AnySink)> {
    if !cfg.wled.host.is_empty() {
        let sink = AnySink::Wled(crate::wled::WledSink::new(&cfg.wled));
        return Ok((format!("WLED strip ({})", cfg.wled.host), crate::wled::channels(&cfg.wled)?, sink));
    }
    let area = hue::find_area(areas, room.area.as_deref())?;
    let sink = AnySink::Hue(HueSink::new(Bridge::new(&cfg.hue), &area.id));
    Ok((area.metadata.name.clone(), area.channels.clone(), sink))
}

/// The Channels for the UI, all black.
fn unlit(channels: &[Channel]) -> Vec<LiveChannel> {
    let live = |c: &Channel| LiveChannel {
        id: c.channel_id,
        x: c.position.x,
        y: c.position.y,
        z: c.position.z,
        color: [0; 3],
    };
    channels.iter().map(live).collect()
}

impl Player {
    pub async fn new(cfg: Config, live: Arc<Live>, queue: Arc<Queue>) -> Result<Self> {
        let areas = areas(&cfg).await?;
        let new_renderer = |channels: &[Channel]| {
            if cfg.wled.host.is_empty() { Renderer::for_area(channels) } else { Renderer::for_strip(channels) }
        };
        let (mut rooms, mut statuses, mut first_error) = (Vec::new(), Vec::new(), None);
        for (id, room) in cfg.rooms() {
            let mut status =
                RoomStatus { id: id.clone(), area: None, channels: Vec::new(), playing: None, error: None };
            let output = match output(&cfg, &room, &areas) {
                Ok((area, channels, sink)) => {
                    info!("{}\"{area}\": {} channel(s)", label(&room.name), channels.len());
                    (status.area, status.channels) = (Some(area.clone()), unlit(&channels));
                    let lights = Lights::new(sink, live.clone());
                    let (renderer, still_renderer) = (new_renderer(&channels), new_renderer(&channels));
                    Some(Output { area, channels, lights, renderer, still_renderer })
                }
                Err(e) => {
                    warn!("{}{e:#}", label(&room.name));
                    status.error = Some(format!("{e:#}"));
                    first_error.get_or_insert(e);
                    None
                }
            };
            rooms.push(RoomLights { id, output });
            statuses.push(status);
        }
        // One Room without its Area leaves the others working; none at all is an error.
        let Some(active) = rooms.iter().position(|r| r.output.is_some()) else {
            return Err(first_error.context("no room")?);
        };
        *live.status() = Status { rooms: statuses, ..Default::default() };
        let player = Self { cfg, rooms, active, live, queue };
        player.show_active();
        Ok(player)
    }

    /// Tells the UI which lights are in use.
    fn show_active(&self) {
        let RoomLights { id, output: Some(o) } = &self.rooms[self.active] else { return };
        let mut st = self.live.status();
        (st.room, st.area, st.channels) = (Some(id.clone()), Some(o.area.clone()), unlit(&o.channels));
    }

    /// Uses the lights of `room` from now on, giving the others back first:
    /// the bridge streams to one Area at a time.
    async fn activate(&mut self, room: usize) {
        if room == self.active || self.rooms[room].output.is_none() {
            return;
        }
        if let Some(o) = &mut self.rooms[self.active].output {
            o.lights.close().await;
        }
        self.active = room;
        self.show_active();
    }

    /// The Room asked for by the UI, if it has lights; the one in use when it didn't say.
    fn asked(&self, room: Option<&str>) -> Option<usize> {
        match room {
            Some(id) => self.rooms.iter().position(|r| r.id == id && r.output.is_some()),
            None => Some(self.active),
        }
    }

    /// Runs until `stop` completes, then gives the lights back.
    pub async fn run(mut self, stop: impl Future<Output = ()>) -> Result<()> {
        let jf = Arc::new(Jellyfin::new(
            &self.cfg.jellyfin.url,
            &self.cfg.jellyfin.api_key,
            self.cfg.rooms().into_iter().map(|(_, r)| r.device).collect(),
        ));
        let (tx, mut rx) = watch::channel::<Vec<Option<NowPlaying>>>(Vec::new());
        let poller = {
            let jf = jf.clone();
            let live = self.live.clone();
            tokio::spawn(async move {
                let mut errors = 0u32;
                loop {
                    // Pushed by Jellyfin's WebSocket; polled for 30 s whenever it is down.
                    let pushed = jf
                        .follow(|np| {
                            live.status.lock().unwrap().jellyfin_error = None;
                            tx.send_replace(np);
                        })
                        .await;
                    if let Err(e) = pushed {
                        info!("Jellyfin WebSocket: {e:#}, polling every 0.5 s for 30 s");
                    }
                    let mut tick = tokio::time::interval(Duration::from_millis(500));
                    let until = Instant::now() + Duration::from_secs(30);
                    while Instant::now() < until {
                        tick.tick().await;
                        match jf.now_playing().await {
                            Ok(np) => {
                                errors = 0;
                                live.status.lock().unwrap().jellyfin_error = None;
                                tx.send_replace(np);
                            }
                            Err(e) => {
                                errors += 1;
                                live.status.lock().unwrap().jellyfin_error = Some(format!("{e:#}"));
                                if errors == 1 || errors.is_multiple_of(20) {
                                    warn!("{e:#}");
                                }
                                if errors >= 4 {
                                    tx.send_replace(Vec::new());
                                }
                            }
                        }
                    }
                }
            })
        };

        let mut clock = PlaybackClock::new(&self.cfg.sync);
        let mut diagnostics = Diagnostics::default();
        // The Look last written to the logs, to log it again when it changes.
        let mut logged_look: Option<Look> = None;
        let mut current: Option<(String, Option<Arc<Track>>)> = None;
        let mut loading: Option<Loading> = None;
        let mut paused_since: Option<Instant> = None;
        let mut retry_track_at = Instant::now();
        let mut turn = Turn::new(&self.cfg.turns);
        // The Room of the film in `current`.
        let mut film_room: Option<usize> = None;
        let mut still: Option<(PathBuf, Track)> = None;
        let mut tick = tokio::time::interval(frame(&self.cfg));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last = Instant::now();
        tokio::pin!(stop);

        info!("waiting for playback on Jellyfin…");
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = &mut stop => break,
            }
            let now = Instant::now();
            let dt = (now - last).as_secs_f32();
            last = now;

            if rx.has_changed().unwrap_or(false) {
                let mut playing = rx.borrow_and_update().clone();
                for (np, room) in playing.iter_mut().zip(&self.rooms) {
                    np.take_if(|_| room.output.is_none());
                }
                for (i, status) in self.live.status().rooms.iter_mut().enumerate() {
                    status.playing = playing.get(i).and_then(Option::as_ref).map(|np| np.name.clone());
                }
                let given = self.live.give.lock().unwrap().take();
                let given = given.and_then(|id| self.rooms.iter().position(|r| r.id == id));
                if let Some(i) = given.filter(|&i| playing.get(i).is_some_and(Option::is_some)) {
                    turn.give(i);
                }
                let room = turn.next(&playing, now);
                if room != film_room {
                    // Another TV, so another clock, even for the same film.
                    current = None;
                    loading = None;
                    clock.reset();
                    paused_since = None;
                    film_room = room;
                    if let Some(room) = room {
                        self.activate(room).await;
                    }
                }
                let np = room.and_then(|r| playing.get_mut(r)?.take());
                match &np {
                    Some(np) => {
                        let new = current.as_ref().map(|c| &c.0) != Some(&np.item_id);
                        if new {
                            info!("playing: \"{}\" on {}", np.name, np.device);
                            current = Some((np.item_id.clone(), None));
                            let (cfg, queue) = (self.cfg.clone(), self.queue.clone());
                            loading = Some(Loading::spawn(np, move |np| load_track(&cfg, &queue, np)));
                            retry_track_at = now + RETRY_TRACK;
                            diagnostics.reset();
                            logged_look = None;
                        }
                        let correction = clock.report(np);
                        log_correction(&correction, &clock, np);
                        diagnostics.on_report(np.at, np.ticks, &correction);
                        paused_since = paused_from(paused_since, np.paused, new, now);
                    }
                    None => {
                        current = None;
                        loading = None;
                        clock.reset();
                        diagnostics.reset();
                        paused_since = None;
                    }
                }
                let mut st = self.live.status();
                st.playing = np.map(|np| Playing {
                    path: np.path.as_deref().map(|p| self.cfg.local_path(p)),
                    title: np.name,
                    device: np.device,
                    position: clock.position(np.at).unwrap_or_default(),
                    duration: current.as_ref().and_then(|c| c.1.as_ref()).map(|t| t.duration()),
                    paused: np.paused,
                    has_track: current.as_ref().is_some_and(|c| c.1.is_some()),
                    report_delay: clock.report_delay(),
                    exposure: None,
                });
            }

            // The Track read in the background, for the film still playing.
            if let Some(l) = loading.as_mut() {
                match l.done.try_recv() {
                    Err(oneshot::error::TryRecvError::Empty) => {}
                    result => {
                        let id = loading.take().map(|l| l.item_id);
                        if let Some(c) = current.as_mut().filter(|c| Some(&c.0) == id.as_ref())
                            && let Ok(Some(t)) = result
                        {
                            if let Some(p) = self.live.status().playing.as_mut() {
                                p.has_track = true;
                                p.duration = Some(t.duration());
                            }
                            c.1 = Some(t);
                        }
                    }
                }
            }

            // Played before its Track was ready: pick it up as soon as the Analysis ends.
            if let Some(c) = current.as_ref().filter(|c| c.1.is_none())
                && loading.is_none()
                && now >= retry_track_at
            {
                retry_track_at = now + RETRY_TRACK;
                let np = film_room.and_then(|r| rx.borrow().get(r).cloned().flatten());
                if let Some(np) = np.filter(|np| np.item_id == c.0) {
                    let cfg = self.cfg.clone();
                    loading = Some(Loading::spawn(&np, move |np| find_track(&cfg, np)));
                }
            }

            // What the lights show, by priority: the film, a still frame, the test pattern.
            let film = current
                .as_ref()
                .and_then(|(_, t)| t.clone())
                .filter(|_| paused_since.is_none_or(|p| now - p < PAUSE_TIMEOUT))
                .filter(|_| !self.live.off.load(std::sync::atomic::Ordering::Relaxed));
            let colors = if let Some(track) = film
                && let Some(pos) = clock.position(now)
            {
                // A film takes the lights back from a still frame or a test.
                self.live.hold.lock().unwrap().take();
                self.live.test.lock().unwrap().take();
                self.activate(film_room.unwrap_or(self.active)).await;
                let room = &mut self.rooms[self.active];
                let look = self.live.look(&room.id);
                if let Some(p) = self.live.status().playing.as_mut() {
                    p.position = pos;
                    p.exposure = look.auto_exposure.then_some(track.exposure);
                }
                let film_position = pos + look.offset_ms / 1000.0;
                let colors = room
                    .output
                    .as_mut()
                    .map(|o| o.renderer.colors(&track, film_position, &look, dt).to_vec())
                    .unwrap_or_default();
                if logged_look.as_ref() != Some(&look) {
                    info!("look: {look:?}, measured exposure ×{:.2}", track.exposure);
                    logged_look = Some(look.clone());
                }
                if dt > STALL_LOGGED {
                    warn!(
                        "frame loop stalled {dt:.2} s at {}: the lights froze, then caught up",
                        timecode(film_position)
                    );
                }
                let lights = colors.iter().map(|c| linear_to_srgb(luminance(c.1))).fold(0.0, f32::max);
                let frame = Frame { at: now, film: film_position, lights, picture: track.brightness(film_position) };
                if let Some(step) = diagnostics.on_frame(frame, dt) {
                    log_step(&step);
                }
                if let Some(summary) = diagnostics.summary(now) {
                    log_summary(&summary);
                }
                Some(colors)
            } else if let Some((h, room)) =
                self.live_hold(now).and_then(|h| Some((h.clone(), self.asked(h.room.as_deref())?)))
            {
                self.activate(room).await;
                let room = &mut self.rooms[self.active];
                let look = self.live.look(&room.id);
                if still.as_ref().is_none_or(|s| s.0 != h.path) {
                    // ponytail: loads on the frame loop (~50 ms once per film), spawn_blocking if it stutters.
                    still = Track::load(&track::track_path(&self.cfg.store, &h.path)).ok().map(|t| (h.path.clone(), t));
                }
                // Same rendering as a film: moving the slider fades like a cut does.
                let renderer = room.output.as_mut().map(|o| &mut o.still_renderer);
                still.as_ref().zip(renderer).map(|((_, t), r)| r.colors(t, h.t, &look, dt).to_vec())
            } else if let Some((t, room)) =
                self.live_test(now).and_then(|t| Some((t.clone(), self.asked(t.room.as_deref())?)))
            {
                self.activate(room).await;
                self.rooms[self.active].output.as_ref().map(|o| t.colors(&o.channels, now))
            } else {
                None
            };
            if let Some(o) = &mut self.rooms[self.active].output {
                o.lights.show(now, colors.as_deref()).await;
            }
        }

        poller.abort();
        if let Some(o) = &mut self.rooms[self.active].output {
            o.lights.close().await;
        }
        Ok(())
    }

    /// The still frame asked for, unless it expired.
    fn live_hold(&self, now: Instant) -> Option<Hold> {
        let mut h = self.live.hold.lock().unwrap();
        if h.as_ref().is_some_and(|h| now >= h.until) {
            *h = None;
        }
        h.clone()
    }

    /// The test pattern asked for, unless it is over.
    fn live_test(&self, now: Instant) -> Option<TestPattern> {
        let mut t = self.live.test.lock().unwrap();
        if t.as_ref().is_some_and(|t| now >= t.until) {
            *t = None;
        }
        t.clone()
    }
}

/// Since when the film is paused, after a report. First seen paused (a
/// session lingering after the app quit, ~20 s later): as if paused for long
/// already, so the lights wait for it to play.
fn paused_from(since: Option<Instant>, paused: bool, new: bool, now: Instant) -> Option<Instant> {
    let from = if new { now.checked_sub(PAUSE_TIMEOUT).unwrap_or(now) } else { now };
    if paused { since.or(Some(from)) } else { None }
}

/// A Room's name in the logs, when it has one.
fn label(room: &str) -> String {
    if room.is_empty() { String::new() } else { format!("{room}: ") }
}

/// The Track of what is playing, if it exists already.
fn find_track(cfg: &Config, np: &NowPlaying) -> Option<Arc<Track>> {
    let video = cfg.local_path(np.path.as_ref()?);
    let t = Track::load(&track::track_path(&cfg.store, &video)).ok()?;
    info!("track loaded for \"{}\" ({:.0} min)", np.name, t.duration() / 60.0);
    Some(Arc::new(t))
}

/// The Track of what starts playing, queuing its Analysis when it has none or an older one.
fn load_track(cfg: &Config, queue: &Arc<Queue>, np: &NowPlaying) -> Option<Arc<Track>> {
    let Some(jpath) = &np.path else {
        warn!("\"{}\": unknown path (API key without admin rights?)", np.name);
        return None;
    };
    let video = cfg.local_path(jpath);
    if let Some(t) = find_track(cfg, np) {
        // An older Track plays meanwhile; this film's new one comes before the rest of the Library.
        if !track::is_fresh(&cfg.store, &video)
            && !crate::queue::excluded(&video, &cfg.exclude)
            && queue.push_front(video)
        {
            info!("\"{}\" has an older track: analyzing it again first, it plays as it is meanwhile", np.name);
        }
        return Some(t);
    }
    warn!("no track for \"{}\" (Jellyfin path: {jpath}, local path: {})", np.name, video.display());
    if !video.exists() {
        warn!("lueur can't see {}: check the Library folders", video.display());
    } else if cfg.auto_analyze && !crate::queue::excluded(&video, &cfg.exclude) && queue.push_front(video) {
        info!("analysis queued, the lights will follow as soon as it is done");
    }
    None
}

/// A Track being read from disk, away from the frame loop: decompressing a
/// film's Track takes most of a second, during which the lights would freeze.
struct Loading {
    item_id: String,
    done: oneshot::Receiver<Option<Arc<Track>>>,
}

impl Loading {
    fn spawn(np: &NowPlaying, load: impl FnOnce(&NowPlaying) -> Option<Arc<Track>> + Send + 'static) -> Self {
        let (tx, done) = oneshot::channel();
        let np2 = np.clone();
        tokio::task::spawn_blocking(move || tx.send(load(&np2)).ok());
        Self { item_id: np.item_id.clone(), done }
    }
}

/// `lueur test`: the test pattern, without the player.
pub async fn test_pattern(cfg: &Config, seconds: f32, only: Option<u8>) -> Result<()> {
    let room = cfg.rooms().into_iter().next().map(|(_, r)| r).unwrap_or_default();
    let (_, channels, sink) = output(cfg, &room, &areas(cfg).await?)?;
    let mut lights = Lights::new(sink, Arc::new(Live::default()));
    let start = Instant::now();
    let pattern = TestPattern { room: None, only, start, until: start + Duration::from_secs_f32(seconds) };
    let mut tick = tokio::time::interval(frame(cfg));
    while Instant::now() < pattern.until {
        tick.tick().await;
        let now = Instant::now();
        lights.show(now, Some(&pattern.colors(&channels, now))).await;
    }
    lights.close().await;
    Ok(())
}

/// Says how a playback report moved the clock. A jump or a nudge moves the
/// lights in the film at once, so they are worth an info line.
fn log_correction(correction: &Correction, clock: &PlaybackClock, np: &NowPlaying) {
    let at = timecode(clock.position(np.at).unwrap_or_default());
    let delay = match clock.report_delay() {
        Some(delay) => format!("{delay:.2} s"),
        None => "not learned yet".to_string(),
    };
    match correction {
        Correction::Restarted => info!("clock started at {at} from {}'s report (report delay {delay})", np.device),
        Correction::Jumped { error } => {
            info!("clock jumped {error:+.2} s to {at}: {}'s report disagreed (report delay {delay})", np.device)
        }
        Correction::Nudged { error } => {
            info!("clock off by {error:+.2} s at {at}, corrected gently (report delay {delay})")
        }
        Correction::Steady { error } => debug!("clock within {error:+.2} s of the report at {at}"),
    }
}

fn log_step(step: &Step) {
    let cause = match step.after_jump {
        Some((error, ago)) => format!("{ago:.2} s after a clock jump of {error:+.2} s"),
        None => "no clock jump".to_string(),
    };
    info!(
        "lights step {:.2} → {:.2} in {:.2} s at {}; picture {:.2} → {:.2}; {cause}",
        step.lights_from,
        step.lights_to,
        step.seconds,
        timecode_tenths(step.film),
        step.picture_from,
        step.picture_to,
    );
}

fn log_summary(summary: &Summary) {
    info!(
        "minute {}–{}: lights {:.2} on average ({:.2}–{:.2}), {} step(s); \
         {} position update(s) (longest gap {:.1} s), {} jump(s), {} nudge(s) (largest {:+.2} s); \
         {} frames, {} stall(s) (longest {:.2} s)",
        timecode(summary.film_from),
        timecode(summary.film_to),
        summary.lights_mean,
        summary.lights_min,
        summary.lights_max,
        summary.steps,
        summary.updates,
        summary.longest_between_updates,
        summary.jumps,
        summary.nudges,
        summary.largest_error,
        summary.frames,
        summary.stalls,
        summary.longest_frame,
    );
}

/// A film position with tenths, to find a step in the film: 12:34.5.
fn timecode_tenths(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}.{}", timecode((tenths / 10) as f64), tenths % 10)
}

/// A film position as the players show it: 12:34, or 1:02:03.
fn timecode(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (hours, minutes, secs) = (total / 3600, total / 60 % 60, total % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{secs:02}") } else { format!("{minutes}:{secs:02}") }
}

fn hue_to_rgb(h: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    // sRGB → linear values, to stay consistent with the rest of the pipeline.
    [r, g, b].map(|v: f32| v.powf(2.2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn timecodes_read_like_a_player() {
        assert_eq!(timecode(0.0), "0:00");
        assert_eq!(timecode(754.4), "12:34");
        assert_eq!(timecode(3723.0), "1:02:03");
        assert_eq!(timecode(-3.0), "0:00");
        assert_eq!(timecode_tenths(754.46), "12:34.5");
        assert_eq!(timecode_tenths(59.96), "1:00.0");
    }

    proptest! {
        /// 247473a: a session first seen paused is past the pause timeout at
        /// once, so the lights stay off; a pause seen starting counts from then.
        #[test]
        fn a_session_first_seen_paused_leaves_the_lights_off(
            paused: bool, new: bool, since in prop::option::of(0u64..200_000),
        ) {
            let now = Instant::now() + Duration::from_secs(200);
            let since = since.map(|ms| now - Duration::from_millis(ms));
            let lit = |from: Option<Instant>| from.is_none_or(|p| now - p < PAUSE_TIMEOUT);
            let from = paused_from(since, paused, new, now);
            match (paused, since) {
                (false, _) => prop_assert_eq!(from, None),
                (true, Some(_)) => prop_assert_eq!(from, since),
                (true, None) => prop_assert_eq!(lit(from), !new),
            }
        }
    }
}
