// SPDX-License-Identifier: LGPL-3.0-or-later
//! Voice bridge: lets voice overlays (WMDiscord, or anything else that speaks Discord's local
//! RPC voice commands) show the voice channel you are in **inside Rustcord**.
//!
//! The Discord page reports a [`Snapshot`] of the selected voice channel through the
//! loopback bridge websocket (see `page/voice.js`). Rustcord's `discord-ipc-N` socket then
//! answers the read-only voice commands (`GET_SELECTED_VOICE_CHANNEL`, `GET_VOICE_SETTINGS`,
//! `SUBSCRIBE` …) from that snapshot, and [`diff`] turns two snapshots into the `DISPATCH`
//! events the real client would send. Pure logic, no I/O except the token.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// More members than this are dropped (a stage channel can have thousands).
pub const MAX_MEMBERS: usize = 200;
const MAX_TEXT: usize = 128;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct User {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
    pub discriminator: Option<String>,
    pub bot: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub user: User,
    pub nick: Option<String>,
    pub mute: bool,
    pub deaf: bool,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub suppress: bool,
    pub speaking: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub guild_id: Option<String>,
    pub members: Vec<Member>,
}

/// What the page reports: who you are, the voice channel you are in (if any) and your own
/// mute / deafen state.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub user: Option<User>,
    pub channel: Option<Channel>,
    pub self_mute: bool,
    pub self_deaf: bool,
}

fn snowflake(s: &str) -> bool {
    (1..=24).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

fn clip(s: &mut String) {
    if s.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
}

fn clip_opt(s: &mut Option<String>) {
    if let Some(v) = s {
        clip(v);
    }
}

fn clean_user(u: &mut User) -> bool {
    clip(&mut u.username);
    clip_opt(&mut u.global_name);
    clip_opt(&mut u.discriminator);
    // Avatar hashes are hex, optionally `a_`-prefixed; anything else is dropped so the
    // value can never steer the CDN URL a consumer builds from it.
    if u.avatar
        .as_deref()
        .is_some_and(|a| a.len() > 64 || !a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    {
        u.avatar = None;
    }
    snowflake(&u.id)
}

impl Snapshot {
    /// Parse what the page sent, dropping anything malformed instead of failing.
    pub fn from_page(v: &Value) -> Option<Self> {
        let mut s: Snapshot = serde_json::from_value(v.clone()).ok()?;
        if let Some(u) = &mut s.user {
            if !clean_user(u) {
                s.user = None;
            }
        }
        if let Some(c) = &mut s.channel {
            if !snowflake(&c.id) || c.guild_id.as_deref().is_some_and(|g| !snowflake(g)) {
                s.channel = None;
            } else {
                clip(&mut c.name);
                c.members.retain_mut(|m| {
                    clip_opt(&mut m.nick);
                    clean_user(&mut m.user)
                });
                let mut seen = HashSet::new();
                c.members.retain(|m| seen.insert(m.user.id.clone()));
                c.members.truncate(MAX_MEMBERS);
            }
        }
        Some(s)
    }

    fn member(&self, id: &str) -> Option<&Member> {
        self.channel
            .as_ref()?
            .members
            .iter()
            .find(|m| m.user.id == id)
    }
}

/// A user object as RPC clients expect it.
pub fn user_json(u: &User) -> Value {
    json!({
        "id": u.id,
        "username": u.username,
        "discriminator": u.discriminator.clone().unwrap_or_else(|| "0".into()),
        "global_name": u.global_name,
        "avatar": u.avatar,
        "bot": u.bot,
    })
}

/// One entry of `voice_states` / the payload of `VOICE_STATE_*` events.
pub fn voice_state_json(m: &Member) -> Value {
    let nick = m
        .nick
        .clone()
        .or_else(|| m.user.global_name.clone())
        .unwrap_or_else(|| m.user.username.clone());
    json!({
        "nick": nick,
        "mute": false,
        "volume": 100,
        "pan": {"left": 1.0, "right": 1.0},
        "voice_state": {
            "mute": m.mute, "deaf": m.deaf,
            "self_mute": m.self_mute, "self_deaf": m.self_deaf,
            "suppress": m.suppress,
        },
        "user": user_json(&m.user),
    })
}

/// Reply data of `GET_SELECTED_VOICE_CHANNEL` (`null` when not in voice).
pub fn selected_channel_json(s: &Snapshot) -> Value {
    match &s.channel {
        None => Value::Null,
        Some(c) => json!({
            "id": c.id,
            "name": c.name,
            "type": 2,
            "guild_id": c.guild_id,
            "bitrate": 64000,
            "user_limit": 0,
            "position": 0,
            "voice_states": c.members.iter().map(voice_state_json).collect::<Vec<_>>(),
        }),
    }
}

/// Reply data of `GET_VOICE_SETTINGS`.
pub fn voice_settings_json(s: &Snapshot) -> Value {
    json!({"mute": s.self_mute, "deaf": s.self_deaf})
}

/// A `DISPATCH` event and the channel its subscription must name (if any).
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub evt: &'static str,
    pub channel_id: Option<String>,
    pub data: Value,
}

impl Event {
    pub fn to_message(&self) -> Value {
        json!({"cmd": "DISPATCH", "evt": self.evt, "data": self.data, "nonce": null})
    }
}

fn speaking(evt: &'static str, channel: &str, user: &str) -> Event {
    Event {
        evt,
        channel_id: Some(channel.to_string()),
        data: json!({"user_id": user, "channel_id": channel}),
    }
}

/// The events that turn `old` into `new`, in the order the real client sends them.
pub fn diff(old: &Snapshot, new: &Snapshot) -> Vec<Event> {
    let mut out = Vec::new();
    if (old.self_mute, old.self_deaf) != (new.self_mute, new.self_deaf) {
        out.push(Event {
            evt: "VOICE_SETTINGS_UPDATE",
            channel_id: None,
            data: voice_settings_json(new),
        });
    }
    let old_id = old.channel.as_ref().map(|c| c.id.as_str());
    let new_id = new.channel.as_ref().map(|c| c.id.as_str());
    if old_id != new_id {
        out.push(Event {
            evt: "VOICE_CHANNEL_SELECT",
            channel_id: None,
            data: json!({
                "channel_id": new_id,
                "guild_id": new.channel.as_ref().and_then(|c| c.guild_id.clone()),
            }),
        });
        // Clients refresh the roster on VOICE_CHANNEL_SELECT; speaking is not part of it.
        if let Some(c) = &new.channel {
            for m in c.members.iter().filter(|m| m.speaking) {
                out.push(speaking("SPEAKING_START", &c.id, &m.user.id));
            }
        }
        return out;
    }
    let Some(c) = &new.channel else { return out };
    for m in &c.members {
        let state = |m: &Member| {
            (
                m.nick.clone(),
                m.user.clone(),
                m.mute,
                m.deaf,
                m.self_mute,
                m.self_deaf,
                m.suppress,
            )
        };
        match old.member(&m.user.id) {
            None => out.push(Event {
                evt: "VOICE_STATE_CREATE",
                channel_id: Some(c.id.clone()),
                data: voice_state_json(m),
            }),
            Some(before) if state(before) != state(m) => out.push(Event {
                evt: "VOICE_STATE_UPDATE",
                channel_id: Some(c.id.clone()),
                data: voice_state_json(m),
            }),
            _ => {}
        }
        let was = old.member(&m.user.id).is_some_and(|b| b.speaking);
        if m.speaking != was {
            let evt = if m.speaking {
                "SPEAKING_START"
            } else {
                "SPEAKING_STOP"
            };
            out.push(speaking(evt, &c.id, &m.user.id));
        }
    }
    if let Some(oc) = &old.channel {
        for m in oc
            .members
            .iter()
            .filter(|m| new.member(&m.user.id).is_none())
        {
            if m.speaking {
                out.push(speaking("SPEAKING_STOP", &c.id, &m.user.id));
            }
            out.push(Event {
                evt: "VOICE_STATE_DELETE",
                channel_id: Some(c.id.clone()),
                data: voice_state_json(m),
            });
        }
    }
    out
}

/// Latest snapshot plus fan-out of the events each update produces.
#[derive(Default)]
pub struct Hub {
    inner: Mutex<HubInner>,
}

#[derive(Default)]
struct HubInner {
    snapshot: Snapshot,
    listeners: Vec<Sender<Vec<Event>>>,
}

impl Hub {
    pub fn snapshot(&self) -> Snapshot {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .clone()
    }

    /// Store a new snapshot and send the resulting events to every listener.
    pub fn update(&self, new: Snapshot) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let events = diff(&g.snapshot, &new);
        g.snapshot = new;
        if !events.is_empty() {
            g.listeners.retain(|l| l.send(events.clone()).is_ok());
        }
    }

    pub fn listen(&self) -> Receiver<Vec<Event>> {
        let (tx, rx) = mpsc::channel();
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .listeners
            .push(tx);
        rx
    }
}

/// What one RPC connection subscribed to: `(event, channel_id)`.
#[derive(Default)]
pub struct Subscriptions(Mutex<HashSet<(String, Option<String>)>>);

impl Subscriptions {
    pub fn set(&self, evt: &str, channel: Option<String>, on: bool) {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let key = (evt.to_string(), channel);
        if on {
            g.insert(key);
        } else {
            g.remove(&key);
        }
    }
    pub fn wants(&self, e: &Event) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&(e.evt.to_string(), e.channel_id.clone()))
    }
}

/// The voice events a client may subscribe to here (all read-only).
pub fn is_voice_event(evt: &str) -> bool {
    matches!(
        evt,
        "VOICE_CHANNEL_SELECT"
            | "VOICE_SETTINGS_UPDATE"
            | "VOICE_CONNECTION_STATUS"
            | "VOICE_STATE_CREATE"
            | "VOICE_STATE_UPDATE"
            | "VOICE_STATE_DELETE"
            | "SPEAKING_START"
            | "SPEAKING_STOP"
    )
}

/// The events that are scoped to a channel (their SUBSCRIBE carries `channel_id`).
pub fn is_channel_event(evt: &str) -> bool {
    evt.starts_with("VOICE_STATE_") || evt.starts_with("SPEAKING_")
}

/// A random 128-bit hex token from the OS, so only Rustcord's own page can report voice
/// state over the loopback bridge.
pub fn new_token() -> String {
    use std::io::Read;
    let mut b = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .is_err()
    {
        // Not reached on Linux; still never a constant.
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        b = (t ^ ((std::process::id() as u128) << 64)).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, name: &str) -> Member {
        Member {
            user: User {
                id: id.into(),
                username: name.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn in_channel(members: Vec<Member>) -> Snapshot {
        Snapshot {
            user: Some(member("1", "me").user),
            channel: Some(Channel {
                id: "100".into(),
                name: "Squad".into(),
                guild_id: Some("9".into()),
                members,
            }),
            ..Default::default()
        }
    }

    fn evts(v: &[Event]) -> Vec<&str> {
        v.iter().map(|e| e.evt).collect()
    }

    #[test]
    fn page_input_is_sanitized() {
        let v = json!({
            "user": {"id": "1", "username": "me"},
            "channel": {"id": "100", "name": "x".repeat(500), "guild_id": "9", "members": [
                {"user": {"id": "2", "username": "a", "avatar": "../../evil"}},
                {"user": {"id": "nope", "username": "b"}},
                {"user": {"id": "2", "username": "dup"}},
                {"user": {"id": "3", "username": "c", "avatar": "a_0123abcd"}, "speaking": true}
            ]},
            "self_mute": true
        });
        let s = Snapshot::from_page(&v).unwrap();
        let c = s.channel.as_ref().unwrap();
        assert_eq!(c.name.len(), MAX_TEXT);
        assert_eq!(c.members.len(), 2);
        assert_eq!(c.members[0].user.avatar, None);
        assert_eq!(c.members[1].user.avatar.as_deref(), Some("a_0123abcd"));
        assert!(s.self_mute);
        let bad = json!({"channel": {"id": "abc", "name": "n"}});
        assert_eq!(Snapshot::from_page(&bad).unwrap().channel, None);
        assert!(Snapshot::from_page(&json!("text")).is_none());
    }

    #[test]
    fn multibyte_names_clip_on_char_boundary() {
        let mut s = "é".repeat(100);
        clip(&mut s);
        assert!(s.len() <= MAX_TEXT && s.chars().all(|c| c == 'é'));
    }

    #[test]
    fn joining_and_leaving() {
        let empty = Snapshot::default();
        let joined = in_channel(vec![member("1", "me"), {
            let mut m = member("2", "pal");
            m.speaking = true;
            m
        }]);
        let e = diff(&empty, &joined);
        assert_eq!(evts(&e), ["VOICE_CHANNEL_SELECT", "SPEAKING_START"]);
        assert_eq!(e[0].data["channel_id"], "100");
        assert_eq!(e[0].channel_id, None);
        assert_eq!(e[1].channel_id.as_deref(), Some("100"));
        let e = diff(&joined, &empty);
        assert_eq!(evts(&e), ["VOICE_CHANNEL_SELECT"]);
        assert_eq!(e[0].data["channel_id"], Value::Null);
    }

    #[test]
    fn roster_changes_in_one_channel() {
        let a = in_channel(vec![member("1", "me"), member("2", "pal")]);
        let mut b = in_channel(vec![member("1", "me"), member("3", "new")]);
        b.channel.as_mut().unwrap().members[0].self_mute = true;
        b.channel.as_mut().unwrap().members[1].speaking = true;
        let e = diff(&a, &b);
        assert_eq!(
            evts(&e),
            [
                "VOICE_STATE_UPDATE",
                "VOICE_STATE_CREATE",
                "SPEAKING_START",
                "VOICE_STATE_DELETE"
            ]
        );
        assert_eq!(e[0].data["voice_state"]["self_mute"], true);
        assert_eq!(e[3].data["user"]["id"], "2");
    }

    #[test]
    fn speaking_only_and_self_settings() {
        let a = in_channel(vec![member("2", "pal")]);
        let mut b = a.clone();
        b.channel.as_mut().unwrap().members[0].speaking = true;
        assert_eq!(evts(&diff(&a, &b)), ["SPEAKING_START"]);
        assert_eq!(evts(&diff(&b, &a)), ["SPEAKING_STOP"]);
        let mut c = a.clone();
        c.self_deaf = true;
        let e = diff(&a, &c);
        assert_eq!(evts(&e), ["VOICE_SETTINGS_UPDATE"]);
        assert_eq!(e[0].data, json!({"mute": false, "deaf": true}));
        assert!(diff(&a, &a).is_empty());
    }

    #[test]
    fn leaving_speaker_stops_speaking() {
        let mut a = in_channel(vec![member("2", "pal")]);
        a.channel.as_mut().unwrap().members[0].speaking = true;
        let b = in_channel(vec![]);
        assert_eq!(evts(&diff(&a, &b)), ["SPEAKING_STOP", "VOICE_STATE_DELETE"]);
    }

    #[test]
    fn json_shapes() {
        let mut m = member("2", "pal");
        m.user.global_name = Some("Pal".into());
        let v = voice_state_json(&m);
        assert_eq!(v["nick"], "Pal");
        assert_eq!(v["user"]["discriminator"], "0");
        m.nick = Some("Server Nick".into());
        assert_eq!(voice_state_json(&m)["nick"], "Server Nick");
        let s = in_channel(vec![m]);
        let c = selected_channel_json(&s);
        assert_eq!(c["guild_id"], "9");
        assert_eq!(c["voice_states"].as_array().unwrap().len(), 1);
        assert_eq!(selected_channel_json(&Snapshot::default()), Value::Null);
    }

    #[test]
    fn hub_fans_out_and_subscriptions_filter() {
        let hub = Hub::default();
        let rx = hub.listen();
        hub.update(in_channel(vec![]));
        let e = rx.try_recv().unwrap();
        assert_eq!(evts(&e), ["VOICE_CHANNEL_SELECT"]);
        hub.update(in_channel(vec![]));
        assert!(
            rx.try_recv().is_err(),
            "no events for an identical snapshot"
        );
        let subs = Subscriptions::default();
        assert!(!subs.wants(&e[0]));
        subs.set("VOICE_CHANNEL_SELECT", None, true);
        assert!(subs.wants(&e[0]));
        subs.set("VOICE_CHANNEL_SELECT", None, false);
        assert!(!subs.wants(&e[0]));
        let sp = speaking("SPEAKING_START", "100", "2");
        subs.set("SPEAKING_START", Some("200".into()), true);
        assert!(!subs.wants(&sp));
        subs.set("SPEAKING_START", Some("100".into()), true);
        assert!(subs.wants(&sp));
    }

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
