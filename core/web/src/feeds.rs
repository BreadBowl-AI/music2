//! A song's feeds in a web page (WEB-14; the web player note, section 6): `m2-feed`'s logic on the
//! page's thread, with this glue around it, as `crates/server/src/graph/feeds.rs` is the app's. The
//! engine plays in the page's Worker; this side holds the feeds and says `feed/1`'s answers and
//! events. Plain Rust: it runs on any platform, with no engine.
//!
//! - **The acts** (`open`, `put`, `status`, `close`) take `feed/1`'s bodies and give its answers,
//!   each refusal as `{"error": "<words>"}`. An open, a put or a close is two steps, as the app's
//!   is: [`Feeds::ask`]'s `act` checks and plans it, changing nothing, and says the notes to send
//!   to the Worker; `done` makes it so once the Worker took them, or drops it when it couldn't.
//!   The page runs one act at a time, so one waits at most.
//! - **The transport** is the page's to tell: where the Worker says it is heard (`heard`), and each
//!   command the page sends (`moved`): a seek and a Stop are jumps at once, as the app's transport
//!   calls them. Between two tellings the playhead goes on at the song's tempo, on the page's
//!   clock, for [`COAST`] at most.
//! - **The look** (`look`), each time the Worker tells where it is heard: what played, and `low`,
//!   `empty` and `jump` (FEED-5), with the feeds whose old notes left them, to send again.
//! - **What played** (`played`): the notes, as Keep would keep them (FEED-7), for the page.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use m2_feed::{Feed, History, Now, Open, Planned, Put, refuse};
use m2_song::{Arrangement, Note, TempoMap};
use serde_json::{Value, json};

/// How far the playhead goes on past the Worker's last telling, at most: two of its tellings.
pub const COAST: Duration = Duration::from_millis(100);

/// The song, as its feeds read it.
struct Song {
    tempo: TempoMap,
    arrangement: Arc<Arrangement>,
    /// Each track by key, with its notes lanes.
    tracks: BTreeMap<String, Vec<String>>,
    /// The graph's modules that aren't tracks: no feed opens on one.
    parts: BTreeSet<String>,
    /// The lock's margin, in seconds (FEED-1's on the web: two of the ring's lengths).
    margin: f64,
    /// The sample rate the feed's notes are timed at.
    rate: f64,
}

/// The transport as the page last told it, at `at` on its clock.
#[derive(Clone, Debug)]
struct Transport {
    playing: bool,
    beat: f64,
    looping: Option<(f64, f64)>,
    at: Duration,
}

/// An act planned, waiting for the Worker to take its notes.
enum Pending {
    Open { key: String, feed: Feed },
    Put { put: Put, planned: Planned, writer: Option<String>, now: Now },
    Close { key: String, now: Now },
}

/// The song's feeds on the page's thread.
pub struct Feeds {
    song: Song,
    transport: Transport,
    open: BTreeMap<String, Feed>,
    /// What played on each feed closed since the song opened.
    closed: BTreeMap<String, History>,
    pending: Option<Pending>,
    /// The notes of the last send, four numbers a note: pitch, start, length, velocity.
    sending: Vec<f64>,
}

/// The agent's name a body gives, as `as`: none without one.
fn writer(body: &Value) -> Result<Option<String>> {
    match body.get("as") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(refuse::unreadable(&format!("invalid type: {other}, expected a name as a string for `as`"))),
    }
}

/// An act's body as read (`serde_json::from_str`): refused in `feed/1`'s words when it doesn't.
fn read<T>(read: serde_json::Result<T>) -> Result<T> {
    read.map_err(|e| refuse::unreadable(&e))
}

fn num(v: &Value, k: &str) -> Result<f64> {
    v.get(k).and_then(Value::as_f64).with_context(|| format!("no number `{k}`"))
}

fn range(v: &Value) -> Option<(f64, f64)> {
    let l = v.as_array()?;
    Some((l.first()?.as_f64()?, l.get(1)?.as_f64()?))
}

impl Feeds {
    /// The feeds of a song, from what the page knows of it: `{"arrangement", "sample_rate",
    /// "parts"}` from the Worker's song ([`crate::Song::for_feeds`]), `"tracks"` the manifest's
    /// (WEB-2: each `key` and its `lanes` by `key` and `kind`), and `"ring"`, the ring's length in
    /// seconds. Stopped at beat 0 until told otherwise.
    pub fn new(info: &Value) -> Result<Feeds> {
        let arrangement: Arrangement = serde_json::from_value(info["arrangement"].clone()).context("the song's arrangement")?;
        let mut tracks = BTreeMap::new();
        for t in info["tracks"].as_array().context("the manifest's tracks")? {
            let key = t["key"].as_str().context("a track's key")?.to_string();
            let notes = t["lanes"].as_array().into_iter().flatten().filter(|l| l["kind"] == "notes");
            tracks.insert(key, notes.filter_map(|l| l["key"].as_str().map(String::from)).collect());
        }
        let parts = info["parts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let song = Song {
            tempo: arrangement.tempo_map(),
            arrangement: Arc::new(arrangement),
            tracks,
            parts,
            margin: Now::margin(info["ring"].as_f64().unwrap_or(0.0)),
            rate: num(info, "sample_rate")?,
        };
        let transport = Transport { playing: false, beat: 0.0, looping: None, at: Duration::ZERO };
        Ok(Feeds { song, transport, open: BTreeMap::new(), closed: BTreeMap::new(), pending: None, sending: vec![] })
    }

    /// The notes of the last send, four numbers a note (pitch, start, length, velocity).
    pub fn sending(&self) -> &[f64] {
        &self.sending
    }

    /// The transport at `at`: as last told, the playhead gone on at the song's tempo while it
    /// plays, for [`COAST`] at most, round the loop it is in.
    fn now(&self, at: Duration) -> Now {
        let t = &self.transport;
        let tempo = &self.song.tempo;
        let mut beat = t.beat;
        if t.playing {
            let ahead = at.saturating_sub(t.at).min(COAST).as_secs_f64();
            beat = tempo.beat_at(tempo.seconds_at(t.beat) + ahead);
            if let Some((s, e)) = t.looping.filter(|&(s, e)| t.beat >= s && t.beat < e && e > s)
                && beat >= e
            {
                beat = s + (beat - e) % (e - s);
            }
        }
        Now {
            playing: t.playing,
            beat,
            looping: t.looping,
            margin: self.song.margin,
            tempo: tempo.clone(),
            arrangement: self.song.arrangement.clone(),
        }
    }

    /// Notes to send to the Worker as feed `key`'s, on its lane.
    fn send(&mut self, key: &str, lane: &str, notes: &[Note]) -> Value {
        self.sending = notes.iter().flat_map(|n| [n.pitch, n.start, n.length, n.velocity]).collect();
        json!({"send": {"feed": key, "lane": lane, "notes": notes.len()}})
    }

    /// One request of the page's, `req["op"]` saying which, at `at` on its clock: its answer.
    pub fn ask(&mut self, req: &Value, at: Duration) -> Result<Value> {
        let feed = || req["feed"].as_str().context("no `feed`");
        match req["op"].as_str().unwrap_or_default() {
            "act" => {
                let (act, body) = (req["act"].as_str().unwrap_or_default(), req["body"].as_str().unwrap_or("{}"));
                Ok(match self.act(act, body, at) {
                    Ok(v) => v,
                    Err(e) => json!({"answer": {"error": format!("{e:#}")}}),
                })
            }
            "done" => self.done(req, at),
            "look" => Ok(self.look(at)),
            "sending" => {
                let key = feed()?;
                let Some(f) = self.open.get(key) else { return Ok(json!({"send": null})) };
                let (lane, notes) = (f.lane().to_string(), f.notes().to_vec());
                Ok(self.send(key, &lane, &notes))
            }
            "sent" => {
                if let Some(f) = self.open.get_mut(feed()?) {
                    f.sent(req["heard"] == true, req["silent"].as_str().map(String::from));
                }
                Ok(json!({}))
            }
            "heard" => {
                self.transport = Transport { playing: req["playing"] == true, beat: num(req, "beat")?, looping: range(&req["loop"]), at };
                Ok(json!({}))
            }
            "moved" => {
                self.moved(req["cmd"].as_str().unwrap_or_default(), req, at)?;
                Ok(json!({}))
            }
            "played" => Ok(json!({"played": self.played(feed()?)})),
            // Every feed open, by its key: what a new Worker is sent again (WEB-15).
            "opened" => Ok(json!({"open": self.open.keys().collect::<Vec<_>>()})),
            "shown" => {
                let now = self.now(at);
                Ok(json!({"state": self.open.get(feed()?).map(|f| f.shown(feed().unwrap_or_default(), &now, None))}))
            }
            other => bail!("no such feeds request: {other}"),
        }
    }

    /// Act `act` with `body` (`feed/1`'s, as text): its answer, `{"answer"}`, or `{"send"}`, the
    /// notes to send to the Worker before it is done ([`Feeds::sending`]). Changes nothing yet.
    fn act(&mut self, act: &str, body: &str, at: Duration) -> Result<Value> {
        if self.pending.is_some() {
            bail!("another feed act is under way: one at a time");
        }
        match act {
            "status" => {
                let now = self.now(at);
                let feeds: Vec<Value> = self.open.iter().map(|(k, f)| f.shown(k, &now, None)).collect();
                Ok(json!({"answer": {"feeds": feeds}}))
            }
            "open" => {
                let o: Open = read(serde_json::from_str(body))?;
                let by = writer(&read(serde_json::from_str(body))?)?;
                let low_bars = m2_feed::low_bars(o.low_bars)?;
                // A track with a header, as the manifest lists them (FEED-1, WEB-2).
                if o.track == "song" || (!self.song.tracks.contains_key(&o.track) && self.song.parts.contains(&o.track)) {
                    return Err(refuse::not_a_track(&o.track));
                }
                let notes = self.song.tracks.get(&o.track).ok_or_else(|| refuse::no_track(&o.track))?;
                let lane = m2_feed::lane_of(&o.track, o.lane.as_deref(), notes)?;
                if self.open.contains_key(&o.track) {
                    return Err(refuse::already_open(&o.track));
                }
                let feed = Feed::new(lane.clone(), by, low_bars);
                // Sent first: a feed that can't be sent isn't opened (FEED-4).
                let v = self.send(&o.track, &lane, &[]);
                self.pending = Some(Pending::Open { key: o.track, feed });
                Ok(v)
            }
            "put" => {
                let p: Put = read(serde_json::from_str(body))?;
                let by = writer(&read(serde_json::from_str(body))?)?;
                let now = self.now(at);
                let f = self.open.get(&p.feed).ok_or_else(|| refuse::put_not_open(&p.feed))?;
                // Timed as what plays: the song's own tempo, as a page changes none (FEED-2).
                let planned = f.plan(&p, &now, &self.song.tempo, self.song.rate)?;
                let (key, lane, notes) = (p.feed.clone(), f.lane().to_string(), planned.notes().to_vec());
                // Sent first: a put that can't be sent changes nothing (FEED-4).
                let v = self.send(&key, &lane, &notes);
                self.pending = Some(Pending::Put { put: p, planned, writer: by, now });
                Ok(v)
            }
            "close" => {
                let v: Value = read(serde_json::from_str(body))?;
                let key = match v.get("feed") {
                    Some(Value::String(k)) => k.clone(),
                    Some(other) => return Err(refuse::unreadable(&format!("invalid type: {other}, expected a string for `feed`"))),
                    None => return Err(refuse::unreadable(&"missing field `feed`")),
                };
                let now = self.now(at);
                let f = self.open.get(&key).ok_or_else(|| refuse::close_not_open(&key))?;
                // An empty feed, sent first: the scheduler ends every note of it at the swap (FEED-2).
                let lane = f.lane().to_string();
                let v = self.send(&key, &lane, &[]);
                self.pending = Some(Pending::Close { key, now });
                Ok(v)
            }
            "keep" => bail!("Keep is the app's, not feed/1's: a page keeps what played with feed.played()."),
            other => bail!("feed/1 has no act `{other}`: its acts are open, put, status and close."),
        }
    }

    /// The act under way is done, as the Worker answered `req`: `ok` when it took the notes, with
    /// `heard` (its lane plays there) and `silent`; else `error`, its words, and nothing changes.
    /// The act's answer, and the events to tell.
    fn done(&mut self, req: &Value, at: Duration) -> Result<Value> {
        let pending = self.pending.take().context("no feed act is under way")?;
        if req["ok"] != true {
            let words = req["error"].as_str().unwrap_or("the engine didn't answer");
            return Ok(json!({"answer": {"error": words}, "events": []}));
        }
        let (heard, silent) = (req["heard"] == true, req["silent"].as_str().map(String::from));
        Ok(match pending {
            Pending::Open { key, mut feed } => {
                feed.sent(heard, silent);
                // What played before it closed is kept still.
                *feed.played_mut() = self.closed.remove(&key).unwrap_or_default();
                let now = self.now(at);
                let state = feed.shown(&key, &now, Some("open"));
                self.open.insert(key, feed);
                json!({"answer": state, "events": [state]})
            }
            Pending::Put { put, planned, writer, now } => {
                let f = self.open.get_mut(&put.feed).ok_or_else(|| anyhow!("the feed closed meanwhile"))?;
                let (taken, late) = (planned.taken, planned.late);
                f.sent(heard, silent);
                f.take(&put, planned);
                f.wrote(writer);
                json!({"answer": f.answer(&now, taken, late), "events": []})
            }
            Pending::Close { key, now } => {
                let mut f = self.open.remove(&key).ok_or_else(|| anyhow!("the feed closed meanwhile"))?;
                // What played up to now, the notes sounding cut where they ended.
                let played = f.close(&now, at);
                let state = f.shown(&key, &now, Some("closed"));
                self.closed.entry(key).or_default().join(played);
                json!({"answer": state, "events": [state]})
            }
        })
    }

    /// Look at every feed (FEED-5): the states to tell, and the feeds whose old notes left them,
    /// to send again.
    fn look(&mut self, at: Duration) -> Value {
        let now = self.now(at);
        let (mut events, mut resend) = (vec![], vec![]);
        for (key, f) in &mut self.open {
            let (whys, dropped) = f.look(&now, at);
            events.extend(whys.into_iter().map(|w| f.shown(key, &now, w)));
            if dropped {
                resend.push(key.clone());
            }
        }
        json!({"events": events, "resend": resend})
    }

    /// The page sent the transport command `cmd` (`play`, `stop`, `seek` to `req["beat"]`, `loop`
    /// to `req["loop"]`), or the song ended (`ended`, a Stop of its own): a seek and a Stop are
    /// jumps (FEED-5), what played up to here kept first, as the app's transport calls them.
    fn moved(&mut self, cmd: &str, req: &Value, at: Duration) -> Result<()> {
        let now = self.now(at);
        match cmd {
            "play" => {
                for f in self.open.values_mut() {
                    f.play(&now);
                }
                self.transport = Transport { playing: true, beat: now.beat, at, ..self.transport.clone() };
            }
            "stop" | "ended" => {
                if now.playing {
                    for f in self.open.values_mut() {
                        f.jump(&now, None, at);
                    }
                }
                self.transport = Transport { playing: false, beat: now.beat, at, ..self.transport.clone() };
            }
            "seek" => {
                let to = num(req, "beat")?;
                for f in self.open.values_mut() {
                    f.jump(&now, Some(to), at);
                }
                self.transport = Transport { beat: to, at, ..self.transport.clone() };
            }
            "loop" => self.transport = Transport { beat: now.beat, at, looping: range(&req["loop"]), ..self.transport.clone() },
            other => bail!("no transport command `{other}`"),
        }
        Ok(())
    }

    /// What played on feed `key`, open or closed, as Keep would keep it (FEED-7): by start, then
    /// pitch, the newest at a beat and pitch, each a lane file's note with `start` in song beats.
    fn played(&self, key: &str) -> Vec<Note> {
        let open = self.open.get(key).map(|f| f.played().all()).unwrap_or_default();
        let closed = self.closed.get(key).map(History::all).unwrap_or_default();
        let mut notes: Vec<Note> = open.into_iter().chain(closed).map(|(n, _)| n).collect();
        // As Keep sorts and keeps them: the open feed's first at a beat and pitch.
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.total_cmp(&b.pitch)));
        notes.dedup_by(|a, b| a.start == b.start && a.pitch == b.pitch);
        notes
    }
}

#[cfg(test)]
mod tests;
