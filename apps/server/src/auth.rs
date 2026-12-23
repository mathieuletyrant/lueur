//! Signing in with a Jellyfin account (see docs/adr/0002-sign-in-with-jellyfin.md):
//! who is signed in, how often a password may be tried, and what a user who
//! isn't a Jellyfin admin may do.

use crate::config::{LoginConfig, UserAccess};
use crate::jellyfin::User;
use anyhow::Result;
use axum::http::{HeaderMap, Method, header};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const COOKIE: &str = "lueur_session";
const LASTS: Duration = Duration::from_secs(30 * 24 * 3600);
/// A user is looked up in Jellyfin again this often: deleted, disabled or no
/// longer an admin there, it is the same here.
const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);
/// Passwords tried for one name before it has to wait.
const TRIES: u32 = 5;
const TRIES_WINDOW: Duration = Duration::from_secs(60);

/// What a request may do, set by the guard on every API call.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    Admin,
    Full,
    Restricted,
}

impl Access {
    /// The access of `user`, or of anyone when there is no sign-in; `None` when it must sign in.
    pub fn of(cfg: &LoginConfig, user: Option<&User>) -> Option<Self> {
        match (user, cfg.users) {
            _ if !cfg.enabled => Some(Self::Admin),
            (None, _) => None,
            (Some(u), _) if u.admin => Some(Self::Admin),
            (_, UserAccess::None) => None,
            (_, UserAccess::Restricted) => Some(Self::Restricted),
            (_, UserAccess::Full) => Some(Self::Full),
        }
    }

    /// Whether it may call this route. What is not listed for `Restricted` is
    /// refused, so a new route stays closed to it until it is added here.
    /// `config` (patches), `frame` and `status` look further at what they are asked.
    pub fn may_call(self, method: &Method, route: &str) -> bool {
        self != Self::Restricted
            || matches!(
                (method.as_str(), route),
                ("GET", "/api/config" | "/api/status" | "/api/frame" | "/api/calibration.mp4")
                    | ("PATCH", "/api/config")
                    | ("POST", "/api/test")
            )
    }

    /// Whether it may change these settings.
    pub fn may_patch(self, patch: &Value) -> bool {
        let only =
            |v: &Value, keys: &[&str]| v.as_object().is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())));
        match self {
            Self::Admin => true,
            // Who signs in, and where lueur sends its Jellyfin key, are for admins.
            Self::Full => patch
                .as_object()
                .is_some_and(|o| !o.contains_key("login") && o.get("jellyfin").is_none_or(|j| only(j, &["device"]))),
            Self::Restricted => only(patch, &["look", "lights_on"]),
        }
    }
}

#[derive(Clone)]
struct Session {
    user: User,
    until: Instant,
    checked: Instant,
}

/// Who is signed in, in memory only: a restart signs everyone out.
#[derive(Default)]
pub struct Logins {
    sessions: Mutex<HashMap<String, Session>>,
    /// Passwords tried lately by name: how many, since when.
    tries: Mutex<HashMap<String, (u32, Instant)>>,
}

impl Logins {
    /// Counts one password tried for `name`; false when it has to wait.
    pub fn may_try(&self, name: &str, now: Instant) -> bool {
        let mut tries = self.tries.lock().unwrap();
        tries.retain(|_, (_, since)| now - *since < TRIES_WINDOW);
        let (n, _) = tries.entry(name.to_lowercase()).or_insert((0, now));
        *n += 1;
        *n <= TRIES
    }

    /// Signs `user` in and returns the session's secret.
    pub fn open(&self, user: User, now: Instant) -> Result<String> {
        let mut secret = [0; 32];
        openssl::rand::rand_bytes(&mut secret)?;
        let secret = hex::encode(secret);
        self.tries.lock().unwrap().remove(&user.name.to_lowercase());
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|_, s| now < s.until);
        sessions.insert(secret.clone(), Session { user, until: now + LASTS, checked: now });
        Ok(secret)
    }

    /// The user of a session, and whether to look it up in Jellyfin again.
    pub fn user(&self, secret: &str, now: Instant) -> Option<(User, bool)> {
        let sessions = self.sessions.lock().unwrap();
        let s = sessions.get(secret).filter(|s| now < s.until)?;
        Some((s.user.clone(), now - s.checked >= CHECK_EVERY))
    }

    /// What Jellyfin says of the session's user now: `None` signs it out.
    pub fn checked(&self, secret: &str, user: Option<User>, now: Instant) {
        let mut sessions = self.sessions.lock().unwrap();
        match user {
            Some(user) => {
                if let Some(s) = sessions.get_mut(secret) {
                    (s.user, s.checked) = (user, now);
                }
            }
            None => drop(sessions.remove(secret)),
        }
    }

    pub fn close(&self, secret: &str) {
        self.sessions.lock().unwrap().remove(secret);
    }
}

/// The session's secret in the request's cookies.
pub fn secret(headers: &HeaderMap) -> Option<&str> {
    let cookies = headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok());
    cookies.flat_map(|v| v.split(';')).find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

/// The cookie that signs in with `secret`, or out without one. Scripts can't
/// read it, other sites can't use it, and over HTTPS it stays on HTTPS.
pub fn cookie(secret: Option<&str>, headers: &HeaderMap) -> String {
    let https = headers.get("x-forwarded-proto").is_some_and(|p| p == "https");
    let (value, age) = secret.map_or(("", 0), |s| (s, LASTS.as_secs()));
    let secure = if https { "; Secure" } else { "" };
    format!("{COOKIE}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Strict{secure}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user(admin: bool) -> User {
        User { id: "1".into(), name: "Ana".into(), admin }
    }

    #[test]
    fn a_session_lasts_until_it_ends_or_jellyfin_refuses_its_user() {
        let (l, now) = (Logins::default(), Instant::now());
        let (a, b) = (l.open(user(true), now).unwrap(), l.open(user(true), now).unwrap());
        assert!(a != b && a.len() == 64);
        assert_eq!(l.user(&a, now), Some((user(true), false)));
        assert_eq!(l.user("", now), None);
        assert_eq!(l.user(&a, now + CHECK_EVERY), Some((user(true), true)));
        l.checked(&a, Some(user(false)), now + CHECK_EVERY);
        assert_eq!(l.user(&a, now + CHECK_EVERY), Some((user(false), false)), "no longer an admin");
        l.checked(&a, None, now);
        assert_eq!(l.user(&a, now), None);
        // Checked again after it closed: stays closed.
        l.close(&b);
        l.checked(&b, Some(user(true)), now);
        assert_eq!(l.user(&b, now), None);
        let c = l.open(user(true), now).unwrap();
        assert_eq!(l.user(&c, now + LASTS), None);
    }

    #[test]
    fn passwords_are_tried_a_few_times_a_minute() {
        let (l, now) = (Logins::default(), Instant::now());
        assert!((0..TRIES).all(|_| l.may_try("ana", now)));
        assert!(!l.may_try("ANA", now), "whatever the case");
        assert!(l.may_try("bob", now));
        assert!(l.may_try("ana", now + TRIES_WINDOW));
        // Signing in starts the count again.
        for _ in 0..TRIES {
            l.may_try("ana", now);
        }
        l.open(user(false), now).unwrap();
        assert!(l.may_try("ana", now));
    }

    #[test]
    fn the_cookie_is_read_among_others() {
        let mut h = HeaderMap::new();
        assert_eq!(secret(&h), None);
        h.insert(header::COOKIE, "a=1; xlueur_session=no; lueur_session=yes; lueur_session2=no".parse().unwrap());
        assert_eq!(secret(&h), Some("yes"));
        assert!(!cookie(Some("s"), &h).contains("Secure"));
        h.insert("x-forwarded-proto", "https".parse().unwrap());
        assert!(cookie(Some("s"), &h).ends_with("HttpOnly; SameSite=Strict; Secure"));
        assert!(cookie(None, &h).starts_with("lueur_session=; Path=/; Max-Age=0;"));
    }

    #[test]
    fn access_follows_the_settings() {
        let of = |enabled, users, user: Option<User>| Access::of(&LoginConfig { enabled, users }, user.as_ref());
        for users in [UserAccess::None, UserAccess::Restricted, UserAccess::Full] {
            assert_eq!(of(false, users, None), Some(Access::Admin), "no sign-in");
            assert_eq!(of(true, users, None), None);
            assert_eq!(of(true, users, Some(user(true))), Some(Access::Admin));
        }
        assert_eq!(of(true, UserAccess::None, Some(user(false))), None);
        assert_eq!(of(true, UserAccess::Restricted, Some(user(false))), Some(Access::Restricted));
        assert_eq!(of(true, UserAccess::Full, Some(user(false))), Some(Access::Full));
    }

    #[test]
    fn restricted_users_tune_the_lights_and_nothing_else() {
        let may = |method: Method, route| Access::Restricted.may_call(&method, route);
        assert!(may(Method::GET, "/api/status"));
        for (method, route) in [
            (Method::GET, "/api/fs"),
            (Method::GET, "/api/videos"),
            (Method::POST, "/api/bridge/pair"),
            (Method::PUT, "/api/hold"),
            (Method::GET, "/api/anything-new"),
            (Method::GET, ""),
        ] {
            assert!(!may(method, route), "{route}");
        }
        let may = |patch| Access::Restricted.may_patch(&patch);
        assert!(may(json!({ "look": { "brightness": 1 }, "lights_on": true })));
        assert!(!may(json!({ "look": {}, "jobs": 2 })));
        assert!(!may(json!("look")));
    }

    #[test]
    fn only_admins_change_who_signs_in_and_where_the_key_goes() {
        for patch in [
            json!({ "login": { "enabled": false } }),
            json!({ "login": null }),
            json!({ "jellyfin": { "url": "http://elsewhere", "device": "TV" } }),
            json!({ "jellyfin": { "api_key": "x" } }),
            json!({ "jellyfin": null }),
            json!([]),
        ] {
            assert!(Access::Admin.may_patch(&patch) && !Access::Full.may_patch(&patch), "{patch}");
        }
        assert!(Access::Full.may_patch(&json!({ "jellyfin": { "device": "TV" }, "hue": { "area": "TV" }, "jobs": 2 })));
        assert!(Access::Full.may_call(&Method::POST, "/api/scan"));
    }
}
