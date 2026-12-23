//! Jellyfin: what is playing (REST polling or the WebSocket), libraries, devices.

use crate::rooms::room_of;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Session {
    #[serde(default)]
    device_name: String,
    #[serde(default)]
    client: String,
    #[serde(default)]
    now_playing_item: Option<Item>,
    #[serde(default)]
    play_state: Option<PlayState>,
    #[serde(default)]
    last_playback_check_in: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default, rename = "Type")]
    kind: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlayState {
    #[serde(default)]
    position_ticks: Option<i64>,
    #[serde(default)]
    is_paused: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub item_id: String,
    pub name: String,
    pub path: Option<String>,
    pub device: String,
    /// Reported position, in 100 ns ticks.
    pub ticks: i64,
    pub paused: bool,
    /// Seconds since the app last checked in with Jellyfin.
    pub checkin_age: Option<f64>,
    /// When we saw this report.
    pub at: Instant,
}

#[derive(Debug, Serialize)]
pub struct JellyfinLibrary {
    pub name: String,
    pub kind: String,
    pub locations: Vec<String>,
}

pub struct Jellyfin {
    url: String,
    key: String,
    /// Each Room's device filter, in lower case (`None` = any device).
    devices: Vec<Option<String>>,
    http: reqwest::Client,
    paths: Mutex<HashMap<String, Option<String>>>,
}

impl Jellyfin {
    pub fn new(url: &str, key: &str, devices: Vec<Option<String>>) -> Self {
        Self {
            url: url.trim_end_matches('/').into(),
            key: key.into(),
            devices: devices.into_iter().map(|d| d.map(|d| d.to_lowercase())).collect(),
            http: reqwest::Client::builder().timeout(Duration::from_secs(4)).build().unwrap(),
            paths: Mutex::new(HashMap::new()),
        }
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .get(format!("{}{path}", self.url))
            .header("Authorization", format!("MediaBrowser Token=\"{}\"", self.key))
    }

    /// What each Room plays.
    pub async fn now_playing(&self) -> Result<Vec<Option<NowPlaying>>> {
        let sessions: Vec<Session> = self
            .get("/Sessions?activeWithinSeconds=120")
            .send()
            .await
            .context("Jellyfin unreachable")?
            .error_for_status()?
            .json()
            .await?;
        Ok(self.pick(sessions).await)
    }

    /// Follows Jellyfin's WebSocket, which pushes the sessions on every
    /// playback report (pause, seek, progress) instead of us polling for
    /// them. Calls `on` for each update; returns when the socket closes.
    pub async fn follow(&self, mut on: impl FnMut(Vec<Option<NowPlaying>>)) -> Result<()> {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
        let url = format!("{}/socket?api_key={}&deviceId=lueur", self.url.replacen("http", "ws", 1), self.key);
        let mut req = url.into_client_request()?;
        req.headers_mut().insert("Authorization", format!("MediaBrowser Token=\"{}\"", self.key).parse()?);
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await.context("Jellyfin websocket")?;
        // Sessions right away, then at least every second.
        ws.send(Message::text(r#"{"MessageType":"SessionsStart","Data":"0,1000"}"#)).await?;
        let mut keepalive = tokio::time::interval(Duration::from_secs(30));
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Envelope {
            message_type: String,
            #[serde(default)]
            data: Value,
        }
        loop {
            tokio::select! {
                _ = keepalive.tick() => ws.send(Message::text(r#"{"MessageType":"KeepAlive"}"#)).await?,
                msg = ws.next() => match msg.context("Jellyfin websocket closed")?? {
                    Message::Text(t) => {
                        let e: Envelope = serde_json::from_str(&t)?;
                        if e.message_type == "Sessions" {
                            on(self.pick(serde_json::from_value(e.data)?).await);
                        }
                    }
                    Message::Close(_) => anyhow::bail!("Jellyfin websocket closed"),
                    _ => {}
                },
            }
        }
    }

    /// What each Room plays, among `sessions`: the first one that belongs to it.
    async fn pick(&self, sessions: Vec<Session>) -> Vec<Option<NowPlaying>> {
        let now_wall = unix_now();
        let at = Instant::now();
        let mut rooms = vec![None; self.devices.len()];
        for s in sessions {
            let (Some(item), Some(ps)) = (s.now_playing_item, s.play_state) else {
                continue;
            };
            if !matches!(item.kind.as_str(), "Movie" | "Episode" | "Video" | "MusicVideo") {
                continue;
            }
            let Some(room) = room_of(&s.device_name, &s.client, &self.devices).filter(|&r| rooms[r].is_none()) else {
                continue;
            };
            let checkin_age = s.last_playback_check_in.as_deref().and_then(parse_iso8601).map(|t| now_wall - t);
            let path = match item.path {
                Some(p) => Some(p),
                None => self.item_path(&item.id).await,
            };
            rooms[room] = Some(NowPlaying {
                item_id: item.id,
                name: item.name,
                path,
                device: s.device_name,
                ticks: ps.position_ticks.unwrap_or(0),
                paused: ps.is_paused,
                checkin_age,
                at,
            });
        }
        rooms
    }

    /// Server name and version: checks the URL and the key.
    pub async fn info(&self) -> Result<Value> {
        Ok(self.get("/System/Info").send().await.context("Jellyfin unreachable")?.error_for_status()?.json().await?)
    }

    /// Names of the devices known to Jellyfin, most recently used first, for the device filter.
    /// (`/Sessions` only lists clients connected right now.)
    pub async fn devices(&self) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Device {
            #[serde(default)]
            name: String,
            #[serde(default)]
            date_last_activity: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Devices {
            items: Vec<Device>,
        }
        let mut d: Devices = self.get("/Devices").send().await?.error_for_status()?.json().await?;
        // ISO 8601 dates sort as strings.
        d.items.sort_by(|a, b| b.date_last_activity.cmp(&a.date_last_activity));
        let mut names: Vec<String> = Vec::new();
        for n in d.items.into_iter().map(|d| d.name) {
            if !n.is_empty() && !names.contains(&n) {
                names.push(n);
            }
        }
        Ok(names)
    }

    /// Video libraries (movies, shows, mixed) and their folders.
    pub async fn libraries(&self) -> Result<Vec<JellyfinLibrary>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Folder {
            name: String,
            #[serde(default)]
            collection_type: Option<String>,
            #[serde(default)]
            locations: Vec<String>,
        }
        let folders: Vec<Folder> = self.get("/Library/VirtualFolders").send().await?.error_for_status()?.json().await?;
        Ok(folders
            .into_iter()
            .filter_map(|f| {
                let kind = f.collection_type.unwrap_or_else(|| "mixed".into());
                matches!(kind.as_str(), "movies" | "tvshows" | "mixed").then_some(JellyfinLibrary {
                    name: f.name,
                    kind,
                    locations: f.locations,
                })
            })
            .collect())
    }

    /// Some versions do not include the path in the session.
    async fn item_path(&self, id: &str) -> Option<String> {
        if let Some(p) = self.paths.lock().await.get(id) {
            return p.clone();
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Items {
            items: Vec<Item>,
        }
        let p = async {
            let r: Items = self.get(&format!("/Items?ids={id}&fields=Path")).send().await.ok()?.json().await.ok()?;
            r.items.into_iter().next()?.path
        }
        .await;
        self.paths.lock().await.insert(id.into(), p.clone());
        p
    }
}

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

/// `2026-11-02T20:15:30.1234567Z` → Unix seconds (UTC only, which is what Jellyfin returns).
pub fn parse_iso8601(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once('T')?;
    // Parsed as 32 bits, so no date overflows the 64 the seconds are counted in.
    let mut d = date.split('-').map(|x| x.parse::<i32>().map(i64::from));
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let time = time.split(['+']).next()?;
    let mut t = time.split(':');
    let (hh, mm) = (i64::from(t.next()?.parse::<i32>().ok()?), i64::from(t.next()?.parse::<i32>().ok()?));
    let ss: f64 = t.next()?.parse().ok()?;
    // Days since 1970 (Howard Hinnant's algorithm).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((days * 86_400 + hh * 3600 + mm * 60) as f64 + ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0.0));
        let t = parse_iso8601("2026-11-02T20:15:30.5000000Z").unwrap();
        assert!((t - 1_793_650_530.5).abs() < 1e-6, "{t}");
    }

    use proptest::prelude::*;

    proptest! {
        /// Invariant: a date is the seconds since 1970 the calendar says (the days counted one by one).
        #[test]
        fn a_date_is_its_seconds_since_1970(
            (y, m, d) in (1970i64..2400, 1i64..=12, 1i64..=28), (h, min, s) in (0i64..24, 0i64..60, 0i64..60),
        ) {
            let leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            let month = |m: i64| match m {
                2 => 28 + leap(y) as i64,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
            let days = (1970..y).map(|y| 365 + leap(y) as i64).sum::<i64>() + (1..m).map(month).sum::<i64>() + d - 1;
            let text = format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.0000000Z");
            prop_assert_eq!(parse_iso8601(&text), Some((days * 86_400 + h * 3600 + min * 60 + s) as f64));
        }

        /// Invariant (a counterexample fixed: a 19-digit year overflowed):
        /// whatever Jellyfin sends as a date is read or refused.
        #[test]
        fn any_date_is_read_or_refused(text in "[0-9]{1,19}-[0-9]{1,19}-[0-9]{1,19}T[0-9]{1,19}:[0-9]{1,19}:[0-9.]{1,10}Z?|\\PC*") {
            parse_iso8601(&text);
        }
    }
}
