//! Feeds (FEED-1 to FEED-8, the live note's Part 1): a track's notes written by an agent ahead of
//! the playhead, as a video player buffers ahead. The feed's logic is `m2-feed` (`core/feed`), the
//! same code a web page runs (FEED-1); this is the app's glue around it.
//!
//! - **What it holds:** each open feed ([`m2_feed::Feed`]), on the control plane, in memory only,
//!   with where its notes were last sent. Nothing of it is a file, a revision or an undo step
//!   (FEED-3).
//! - **The way in:** a put is planned by the feed ([`m2_feed::Feed::plan`]); its notes are sent to
//!   the lane's scheduler as its feed half (`LaneSwap::Feed`, FEED-2), under the control plane's
//!   lock, so a put queues behind the plan its slot names, and never waits for the session
//!   (RENDER-29); then the feed takes it. Each settle sends them again to a new plan, or when the
//!   tempo they were timed in changed.
//! - **The clock and the transport:** read here ([`Graph::feed_now`], [`at`]) and given to the
//!   feed, which reads neither itself.
//! - **What it says:** each feed's look ([`m2_feed::Feed::look`]) on the server's `music2-feeds`
//!   thread, every 50 ms ([`Graph::feeds_tick`]), told to every window and agent.
//! - **Keep** writes what played as one Tx, through the session: a clip, or a version of the clip
//!   under it (FEED-7).

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use m2_editor::clips::{Act, ClipRef, Gesture, How, NewVersion, Taken};
use m2_feed::{EPS, Feed, History, Now, refuse};
pub use m2_feed::{Open, Put, TICK};
use m2_runtime::{LaneSwap, NotesData};
use m2_song::{LaneAddr, LaneData, LaneKind, Note, TempoMap};
use serde::Deserialize;
use serde_json::{Value, json};

use super::lease::PlaysView;
use super::{ControlPlane, Device, Graph};

/// How Keep writes what played (FEED-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum As {
    Clip,
    Version,
}

/// The open song's feeds, on the control plane.
#[derive(Default)]
pub(super) struct Feeds {
    open: BTreeMap<String, Fed>,
    /// What played on each feed closed since the song opened, for Keep.
    closed: BTreeMap<String, History>,
}

/// One open feed, and where its notes were last sent.
struct Fed {
    feed: Feed,
    sent: Sent,
}

impl Fed {
    /// Its notes went as `delivered` says ([`deliver`]).
    fn sent(&mut self, (sent, silent): (Sent, Option<String>)) {
        self.feed.sent(sent.is_some(), silent);
        self.sent = sent;
    }
}

/// Where a feed's notes were sent: the player, the plan, the tempo they were timed in and the
/// message; None when its lane plays nowhere.
type Sent = Option<(u64, u64, TempoMap, u64)>;

/// The feeds' clock: the time since the server first looked at one. The feed reads none itself.
fn at() -> Duration {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed()
}

/// What plays in `device`, if it is the player `plays` was sent to.
fn playing<'a>(plays: Option<&'a PlaysView>, device: Option<&'a Device>) -> Option<(&'a PlaysView, &'a Device)> {
    let (p, d) = (plays?, device?);
    (p.epoch == d.epoch).then_some((p, d))
}

/// Lane `(module, lane)`'s slot in what plays, if it is a notes lane there.
fn slot_of(plays: &PlaysView, module: &str, lane: &str) -> Option<u32> {
    let at = plays.info.lanes.iter().position(|l| l.lane.module == module && l.lane.lane == lane && l.caps.is_some())?;
    Some(at as u32)
}

/// Send `notes` (or `data`, built from them) as feed `key`'s, on lane `lane`, to what plays, timed
/// in the tempo of what plays (FEED-2): where it went, and why it plays nothing when the notes are
/// too dense for that tempo (they are sent empty then). Changes no feed: the caller does, once this
/// went (FEED-4).
fn deliver(
    engine: &super::EngineView,
    device: Option<&Device>,
    key: &str,
    lane: &str,
    notes: &[Note],
    data: Option<NotesData>,
) -> Result<(Sent, Option<String>)> {
    let Some((p, d)) = playing(engine.plays.as_ref(), device) else { return Ok((None, None)) };
    let Some(slot) = slot_of(p, key, lane) else { return Ok((None, None)) };
    let tempo = (*p.timing).clone();
    let (data, silent) = m2_feed::engine_data(notes, &tempo, engine.accepted.project.sample_rate() as f64, data);
    let seq = d.player.swap_lane(p.generation, slot, LaneSwap::Feed(Arc::new(data)))?;
    Ok((Some((p.epoch, p.generation, tempo, seq)), silent))
}

/// Send feed `key`'s notes again, as it holds them.
fn resend(cp: &mut ControlPlane, key: &str, device: Option<&Device>) -> Result<()> {
    let Some(engine) = cp.open.as_ref().map(|p| p.engine.clone()) else { return Ok(()) };
    let Some(f) = cp.feeds.open.get_mut(key) else { return Ok(()) };
    let delivered = deliver(&engine, device, key, f.feed.lane(), f.feed.notes(), None)?;
    f.sent(delivered);
    Ok(())
}

/// Carry every feed to what a settle just published (its first phase, under the control plane's
/// lock, after its own sends): a new plan, or a new tempo, gets the feed's notes again, so they
/// play from its first block or the one after (the queue is FIFO). Until then the scheduler that
/// moved into it plays them as they were (FEED-2).
pub(super) fn settled(cp: &mut ControlPlane, token: u64, device: Option<&Device>) {
    let Some(engine) = cp.open.as_ref().filter(|p| p.engine.token == token).map(|p| p.engine.clone()) else { return };
    let keys: Vec<String> = cp.feeds.open.keys().cloned().collect();
    for key in keys {
        let fresh = match (playing(engine.plays.as_ref(), device), &cp.feeds.open[&key].sent) {
            (Some((p, _)), Some((epoch, generation, tempo, _))) => (p.epoch, p.generation) != (*epoch, *generation) || *p.timing != *tempo,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if fresh && let Err(e) = resend(cp, &key, device) {
            eprintln!("music2: couldn't carry the {key} feed to the new plan: {e:#}");
        }
    }
}

/// The song closes, or another opens: its feeds go, and what played on them.
pub(super) fn end_all(cp: &mut ControlPlane) {
    cp.feeds = Feeds::default();
}

/// The feeds, for the graph state (the page's Live marks, FEED-1).
pub(super) fn listed(cp: &ControlPlane) -> Value {
    let feeds: Vec<Value> = cp
        .feeds
        .open
        .iter()
        .map(|(k, f)| json!({"feed": k, "track": k, "lane": f.feed.lane(), "writer": f.feed.writer(), "low_bars": f.feed.low_bars()}))
        .collect();
    json!(feeds)
}

/// Feed `key`'s state at `now` (FEED-5), as `feed/1` says it, in the app's envelope: the open
/// song's `session`.
fn shown(f: &Feed, key: &str, now: &Now, why: Option<&str>, token: u64) -> Value {
    let mut v = f.shown(key, now, why);
    v["session"] = json!(token);
    v
}

impl Graph {
    /// The transport as feeds read it now, with the open song's token. Never waits for the session.
    fn feed_now(&self, cp: &ControlPlane) -> Option<(Now, u64)> {
        let open = cp.open.as_ref()?;
        let status = self.inner.status();
        let device = self.inner.current_device();
        let buffer = device.as_ref().and_then(|d| Some(d.player.frames()? as f64 / d.player.device_rate().max(1) as f64)).unwrap_or(0.0);
        let tempo = self.inner.timing.lock().as_ref().map(|t| t.tempo.clone()).unwrap_or_else(|| open.engine.accepted.tempo());
        let looping = status.looping.filter(|l| l.on).map(|l| (l.start, l.end));
        let now = Now {
            playing: status.playing,
            beat: status.beat,
            looping,
            margin: Now::margin(buffer),
            tempo,
            arrangement: open.engine.accepted.compiled.data.arrangement.clone(),
        };
        Some((now, open.engine.token))
    }

    /// Who asks: an agent's name, none for the page.
    fn asker() -> Option<String> {
        match crate::caller::now() {
            crate::caller::Caller::Agent { name, .. } => Some(name),
            crate::caller::Caller::Page => None,
        }
    }

    /// Open a feed on `o.track` (FEED-1): its notes lane, the one `o.lane` names when it has more.
    /// Answers its state. Never waits for the session.
    pub fn feed_open(&self, o: Open) -> Result<Value> {
        let low_bars = m2_feed::low_bars(o.low_bars)?;
        let writer = Graph::asker();
        let mut cp = self.inner.control.lock();
        let open = cp.open.as_ref().context("no project is open")?;
        // A track with a header, where the page shows its Live mark (FEED-1).
        let headed =
            open.shown.timeline.tracks.iter().any(|t| t.module == o.track && t.head.get("track").and_then(Value::as_bool) == Some(true));
        if o.track == "song" || (!headed && open.shown.timeline.tracks.iter().any(|t| t.module == o.track)) {
            return Err(refuse::not_a_track(&o.track));
        }
        let rev = open.engine.accepted.clone();
        let module = rev.compiled.ir.modules.iter().find(|m| m.key == o.track.as_str()).ok_or_else(|| refuse::no_track(&o.track))?;
        let notes: Vec<String> =
            module.lanes.iter().filter(|l| m2_runtime::lane_kind(l.kind) == LaneKind::Notes).map(|l| l.key.as_str().to_string()).collect();
        let lane = m2_feed::lane_of(&o.track, o.lane.as_deref(), &notes)?;
        if cp.feeds.open.contains_key(&o.track) {
            return Err(refuse::already_open(&o.track));
        }
        let mut f = Fed { feed: Feed::new(lane, writer, low_bars), sent: None };
        // Sent first: a feed that can't be sent isn't opened (FEED-4).
        let device = self.inner.current_device();
        let engine = cp.open.as_ref().context("no project is open")?.engine.clone();
        f.sent(deliver(&engine, device.as_ref(), &o.track, f.feed.lane(), f.feed.notes(), None)?);
        // What played before it closed is kept for Keep still.
        *f.feed.played_mut() = cp.feeds.closed.remove(&o.track).unwrap_or_default();
        cp.feeds.open.insert(o.track.clone(), f);
        let (now, token) = self.feed_now(&cp).context("no project is open")?;
        let shown = shown(&cp.feeds.open[&o.track].feed, &o.track, &now, Some("open"), token);
        drop(cp);
        self.inner.tell(shown.clone());
        Ok(shown)
    }

    /// Put notes on a feed (FEED-4): answers what it took, what was late, and where the feed
    /// stands. Never waits for the session.
    pub fn feed_put(&self, p: Put) -> Result<Value> {
        let writer = Graph::asker();
        let device = self.inner.current_device();
        let mut cp = self.inner.control.lock();
        let (now, _) = self.feed_now(&cp).context("no project is open")?;
        let engine = cp.open.as_ref().context("no project is open")?.engine.clone();
        // Timed as what plays plays (FEED-2).
        let tempo = playing(engine.plays.as_ref(), device.as_ref())
            .map(|(p, _)| (*p.timing).clone())
            .unwrap_or_else(|| engine.accepted.compiled.data.tempo().clone());
        let rate = engine.accepted.project.sample_rate() as f64;
        let f = cp.feeds.open.get_mut(&p.feed).ok_or_else(|| refuse::put_not_open(&p.feed))?;
        let mut planned = f.feed.plan(&p, &now, &tempo, rate)?;
        let (taken, late) = (planned.taken, planned.late);
        // Sent first: a put that can't be sent changes nothing (FEED-4).
        let data = std::mem::replace(&mut planned.data, NotesData::empty());
        f.sent(deliver(&engine, device.as_ref(), &p.feed, f.feed.lane(), planned.notes(), Some(data))?);
        f.feed.take(&p, planned);
        f.feed.wrote(writer);
        Ok(f.feed.answer(&now, taken, late))
    }

    /// Close feed `key` (FEED-1): its notes end at once; what played stays for Keep until the song
    /// closes. Never waits for the session.
    pub fn feed_close(&self, key: &str) -> Result<Value> {
        let device = self.inner.current_device();
        let mut cp = self.inner.control.lock();
        let (now, token) = self.feed_now(&cp).context("no project is open")?;
        if !cp.feeds.open.contains_key(key) {
            return Err(refuse::close_not_open(key));
        }
        // An empty feed, sent first: its scheduler ends every note of it at the swap (FEED-2); a
        // close that can't be sent changes nothing (FEED-4).
        let engine = cp.open.as_ref().context("no project is open")?.engine.clone();
        let lane = cp.feeds.open[key].feed.lane().to_string();
        deliver(&engine, device.as_ref(), key, &lane, &[], None)?;
        let mut f = cp.feeds.open.remove(key).expect("open").feed;
        // What played up to now, the notes sounding cut where they ended.
        let played = f.close(&now, at());
        let shown = shown(&f, key, &now, Some("closed"), token);
        cp.feeds.closed.entry(key.to_string()).or_default().join(played);
        drop(cp);
        self.inner.tell(shown.clone());
        Ok(shown)
    }

    /// Every open feed's state, as the event says it (`GET /api/feed`).
    pub fn feeds(&self) -> Value {
        let cp = self.inner.control.lock();
        let Some((now, token)) = self.feed_now(&cp) else { return json!({"feeds": []}) };
        let feeds: Vec<Value> = cp.feeds.open.iter().map(|(k, f)| shown(&f.feed, k, &now, None, token)).collect();
        json!({"session": token, "feeds": feeds})
    }

    /// Look at every feed (the `music2-feeds` thread, every [`TICK`]): keep what played, tell what
    /// changed (FEED-5), and send again a feed whose old notes left it.
    pub fn feeds_tick(&self) {
        let device = self.inner.current_device();
        let mut told = vec![];
        {
            let mut cp = self.inner.control.lock();
            if cp.feeds.open.is_empty() {
                return;
            }
            let Some((now, token)) = self.feed_now(&cp) else { return };
            let at = at();
            let keys: Vec<String> = cp.feeds.open.keys().cloned().collect();
            for key in keys {
                let f = &mut cp.feeds.open.get_mut(&key).expect("open").feed;
                let (whys, dropped) = f.look(&now, at);
                told.extend(whys.into_iter().map(|w| shown(f, &key, &now, w, token)));
                if dropped && let Err(e) = resend(&mut cp, &key, device.as_ref()) {
                    eprintln!("music2: couldn't send the {key} feed: {e:#}");
                }
            }
        }
        for v in told {
            self.inner.tell(v);
        }
    }

    /// The transport jumps (FEED-5): to `to` (a seek), or stopping (None). What played up to here
    /// is kept first; the next look says `jump`.
    pub(super) fn feeds_jump(&self, to: Option<f64>) {
        let mut cp = self.inner.control.lock();
        if cp.feeds.open.is_empty() {
            return;
        }
        let Some((now, _)) = self.feed_now(&cp) else { return };
        if to.is_none() && !now.playing {
            return;
        }
        let at = at();
        for f in cp.feeds.open.values_mut() {
            f.feed.jump(&now, to, at);
        }
    }

    /// Play was pressed: what plays from here on is kept.
    pub(super) fn feeds_play(&self) {
        let mut cp = self.inner.control.lock();
        if cp.feeds.open.is_empty() {
            return;
        }
        let Some((now, _)) = self.feed_now(&cp) else { return };
        for f in cp.feeds.open.values_mut() {
            f.feed.play(&now);
        }
    }

    /// Keep what played on feed `key` (FEED-7): one Tx, one undo step. Waits for the session, as
    /// every write does.
    pub fn feed_keep(&self, key: &str, how: Option<As>) -> Result<Value> {
        // What played, as it stands now.
        let (token, lane, writer, label, notes, rev) = {
            let cp = self.inner.control.lock();
            let open = cp.open.as_ref().context("no project is open")?;
            let (token, rev) = (open.engine.token, open.engine.accepted.clone());
            let label = super::record::label_of(&cp, key);
            // Each with where it is kept: (0, n) on the open feed, (1, n) on the closed one.
            let (lane, writer, mut played) = match cp.feeds.open.get(key) {
                Some(f) => (
                    f.feed.lane().to_string(),
                    f.feed.writer().map(String::from),
                    f.feed.played().all().into_iter().map(|(note, n)| (note, (0u8, n))).collect::<Vec<_>>(),
                ),
                None => {
                    let lane = rev
                        .compiled
                        .ir
                        .modules
                        .iter()
                        .find(|m| m.key == key)
                        .and_then(|m| m.lanes.iter().find(|l| m2_runtime::lane_kind(l.kind) == LaneKind::Notes))
                        .map(|l| l.key.as_str().to_string());
                    (lane.unwrap_or_default(), None, vec![])
                }
            };
            played.extend(cp.feeds.closed.get(key).into_iter().flat_map(|h| h.all()).map(|(note, n)| (note, (1u8, n))));
            played.sort_by(|(a, _), (b, _)| a.start.total_cmp(&b.start).then(a.pitch.total_cmp(&b.pitch)));
            played.dedup_by(|(a, _), (b, _)| a.start == b.start && a.pitch == b.pitch);
            (token, lane, writer, label, played, rev)
        };
        let (notes, ids): (Vec<Note>, Vec<(u8, u64)>) = notes.into_iter().unzip();
        if notes.is_empty() {
            bail!("Nothing has played on the {key} feed yet: Keep keeps what played.");
        }
        let addr = LaneAddr::new(key, &lane).map_err(|e| anyhow!("{e}"))?;
        let arrangement = &rev.compiled.data.arrangement;
        // The notes clip under the first note, with its versions.
        let first = notes[0].start;
        let under = match rev.compiled.data.lane(key, &lane).map(|d| &**d) {
            Some(LaneData::Notes(clips)) => clips.iter().find(|c| c.start <= first + EPS && first < c.start + c.length - EPS).cloned(),
            _ => None,
        };
        let version = match (how, &under) {
            (Some(As::Version), None) => bail!("No notes clip lies under what played (beat {first}): keep it as a clip."),
            (Some(As::Version), Some(c)) if c.id.is_none() => bail!("The clip under what played has no id: keep it as a clip."),
            (Some(As::Version), Some(c)) => Some(c.clone()),
            (None, Some(c)) if !c.versions.is_empty() && c.id.is_some() => Some(c.clone()),
            _ => None,
        };
        // Which of what played it kept.
        let kept: Vec<usize>;
        let answer = match version {
            Some(clip) => {
                let within: Vec<usize> = (0..notes.len())
                    .filter(|&i| notes[i].start >= clip.start - EPS && notes[i].start < clip.start + clip.length - EPS)
                    .collect();
                let inside: Vec<Note> = within
                    .iter()
                    .map(|&i| &notes[i])
                    .map(|n| Note { start: n.start - clip.start, length: n.length.min(clip.start + clip.length - n.start), ..n.clone() })
                    .collect();
                let left_out = notes.len() - inside.len();
                let names: Vec<&str> = clip.versions.iter().map(|v| v.name.as_str()).collect();
                let name = (1..)
                    .map(|n| if n == 1 { "live".to_string() } else { format!("live {n}") })
                    .find(|n| !names.contains(&n.as_str()))
                    .expect("a name");
                let cref = ClipRef { lane: addr.clone(), id: clip.id.clone(), at: None, sha: None };
                let g = Gesture::Versions {
                    clip: cref,
                    act: Act::Add { versions: vec![NewVersion { name: name.clone(), notes: inside.clone() }], play: false },
                    by: None,
                };
                let v = match self.clips_since(token, g, None)? {
                    super::clips::Answer::Done(v) => v,
                    super::clips::Answer::Changed(why) => bail!("{why}"),
                };
                kept = within;
                {
                    // The change's own answer first, as every change's (AGENT-2): revision, step, moved.
                    let mut a = v.clone();
                    for (k, x) in [
                        ("kept", json!(inside.len())),
                        ("as", json!("version")),
                        ("version", json!(name)),
                        ("clip", json!(clip.id)),
                        ("left_out", json!(left_out)),
                    ] {
                        a[k] = x;
                    }
                    a
                }
            }
            None => {
                let start = super::record::bar_before(arrangement, first);
                let last = notes.iter().map(|n| n.start + n.length).fold(first, f64::max);
                let end = super::record::bar_after(arrangement, last).max(start + arrangement.meter_at(start).bar());
                let placed: Vec<Value> = notes
                    .iter()
                    .map(|n| json!({"pitch": n.pitch, "start": n.start - start, "length": n.length, "velocity": n.velocity}))
                    .collect();
                let clip = json!({"start": start, "length": end - start, "notes": placed});
                let v = match self.place_takes(token, vec![], vec![Taken { lane: addr.clone(), clip, how: How::New }]) {
                    (Ok(v), _) => v,
                    (Err(e), _) => return Err(e),
                };
                let revision = v["revision"].as_u64().unwrap_or(0);
                let who = writer.as_deref().unwrap_or("the feed");
                let named = self.name_step(token, revision, format!("what {who} played on {label}"), false);
                if let Err(e) = &named {
                    eprintln!("music2: couldn't name Keep's undo step: {e:#}");
                }
                kept = (0..notes.len()).collect();
                let made = v["made"].get(0).and_then(|m| m["id"].as_str()).map(String::from);
                {
                    let mut a = v.clone();
                    for (k, x) in [
                        ("kept", json!(notes.len())),
                        ("as", json!("clip")),
                        ("clip", json!(made)),
                        ("start", json!(start)),
                        ("length", json!(end - start)),
                    ] {
                        a[k] = x;
                    }
                    a
                }
            }
        };
        // What it kept leaves what played; as a clip, it leaves the feed too, as the clip plays it.
        let clip = answer["as"] == "clip";
        let device = self.inner.current_device();
        let mut cp = self.inner.control.lock();
        let of = |src: u8| -> Vec<u64> { kept.iter().filter(|&&i| ids[i].0 == src).map(|&i| ids[i].1).collect() };
        if let Some(c) = cp.feeds.closed.get_mut(key) {
            c.take_out(&of(1));
        }
        if let Some(f) = cp.feeds.open.get_mut(key) {
            f.feed.played_mut().take_out(&of(0));
            // Only each note as it was kept: one written since at its beat and pitch stays (FEED-7).
            let left: Vec<&Note> = kept.iter().map(|&i| &notes[i]).collect();
            if clip
                && f.feed.leave_out(&left)
                && let Err(e) = resend(&mut cp, key, device.as_ref())
            {
                eprintln!("music2: couldn't send the {key} feed: {e:#}");
            }
        }
        Ok(answer)
    }

    /// The message that last sent feed `key`'s notes (tests).
    #[cfg(test)]
    pub(super) fn feed_seq(&self, key: &str) -> Option<u64> {
        self.inner.control.lock().feeds.open.get(key)?.sent.as_ref().map(|s| s.3)
    }

    /// The notes feed `key` holds (tests).
    #[cfg(test)]
    pub(super) fn feed_notes(&self, key: &str) -> Vec<Note> {
        self.inner.control.lock().feeds.open.get(key).map(|f| f.feed.notes().to_vec()).unwrap_or_default()
    }

    /// The agent that wrote to feed `key` last, while it is open: what the page's Live mark names.
    pub fn feed_writer(&self, key: &str) -> Option<Option<String>> {
        Some(self.inner.control.lock().feeds.open.get(key)?.feed.writer().map(String::from))
    }
}

#[cfg(test)]
#[path = "feeds_tests.rs"]
mod tests;
