//! A feed's logic (FEED-1 to FEED-8): one track's notes written by an agent ahead of the playhead,
//! as a video player buffers ahead.
//!
//! In short:
//! - [`Feed`] is one feed: its notes, in song beats, the stretches of beats puts wrote, what played
//!   ([`History`]), and what it said (low, empty). Nothing of it is a file, a revision or an undo
//!   step (FEED-3).
//! - [`Now`] is the transport as the caller read it at one moment: playing, the beat, the loop, the
//!   lock's margin, the tempo and the meter. The crate reads no clock, starts no thread and takes
//!   no lock of its own: every time it needs is a [`Duration`] on the caller's own clock, from any
//!   origin, so the app's server and a web page run the same code (FEED-1).
//! - A put is two steps: [`Feed::plan`] says what it would make of the feed, with the notes to send
//!   to the engine (`NotesData`, the scheduler's feed half, FEED-2), and changes nothing;
//!   [`Feed::take`] makes it so once the caller sent them (FEED-4).
//! - [`Feed::look`], every 50 ms or so while the song is open, keeps what played since the last
//!   look and says `low`, `empty` and `jump` (FEED-5); [`Feed::shown`] is the state as the event and
//!   the status say it (`feed/1`, FEED-8).
//! - The refusals' words are here too, so every player of `feed/1` says the same.
//!
//! What stays with the caller: finding the track and its notes lane, sending the notes to the
//! engine, the lock that guards the feeds, the thread that looks, Keep (the app's, FEED-7) and
//! telling the events.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use m2_runtime::{FEED, NotesData};
use m2_song::{Arrangement, Note, TempoMap};
use serde::Deserialize;
use serde_json::{Value, json};

/// The low mark a feed opens with, in bars.
pub const LOW_BARS: f64 = 4.0;
/// How far past the playhead a put may write, in bars (FEED-4).
pub const AHEAD_BARS: f64 = 64.0;
/// Notes that end this many bars behind the playhead leave the feed (FEED-4).
pub const BEHIND_BARS: f64 = 16.0;
/// The lock's least margin past the playhead, in seconds; else two of the device's buffers.
pub const MARGIN: f64 = 0.050;
/// How long what played is kept for Keep (FEED-7).
pub const KEPT_FOR: Duration = Duration::from_secs(30 * 60);
/// How often the state is told while playing, with no `why` (FEED-5).
pub const EVERY: Duration = Duration::from_millis(250);
/// How often a player looks at its feeds.
pub const TICK: Duration = Duration::from_millis(50);
/// The most notes a feed holds (FEED-4): a put that would make it more is refused.
pub const MAX_NOTES: usize = 4096;
/// The most notes what played keeps, the newest (FEED-7).
pub const MAX_PLAYED: usize = 65_536;
/// Notes behind leave the feed in steps of this many bars, so it isn't sent again at every look.
const DROP_STEP_BARS: f64 = 4.0;
/// Beats closer than this are one.
pub const EPS: f64 = 1e-9;

/// `open`: a feed on `track`'s notes lane (`lane` when it has several), with its low mark in bars.
#[derive(Clone, Debug, Deserialize)]
pub struct Open {
    pub track: String,
    #[serde(default)]
    pub lane: Option<String>,
    #[serde(default)]
    pub low_bars: Option<f64>,
}

/// `put`: the notes of `feed` from beat `from` to beat `to` are these, each a lane file's note with
/// `start` in song beats (FEED-4).
#[derive(Clone, Debug, Deserialize)]
pub struct Put {
    pub feed: String,
    pub from: f64,
    pub to: f64,
    #[serde(default)]
    pub notes: Vec<Note>,
}

/// The low mark an open asks for, `LOW_BARS` when it asks none: refused in words when it isn't a
/// number of bars above 0, at most [`AHEAD_BARS`].
pub fn low_bars(asked: Option<f64>) -> Result<f64> {
    let low_bars = asked.unwrap_or(LOW_BARS);
    if !(low_bars.is_finite() && low_bars > 0.0 && low_bars <= AHEAD_BARS) {
        bail!("The low mark is a number of bars above 0, at most {AHEAD_BARS}: not {low_bars}.");
    }
    Ok(low_bars)
}

/// The notes lane a feed on `track` opens on: the one `asked` names, else its only one, of `notes`
/// (the track's notes lanes); else refused in words.
pub fn lane_of(track: &str, asked: Option<&str>, notes: &[String]) -> Result<String> {
    Ok(match (asked, notes) {
        (_, []) => bail!("{track} plays no notes lane: a feed plays a track's notes."),
        (Some(l), _) if notes.iter().any(|n| n == l) => l.to_string(),
        (Some(l), _) => bail!("{track} has no notes lane `{l}`: it has {}.", notes.join(", ")),
        (None, [one]) => one.clone(),
        (None, _) => bail!("{track} has more than one notes lane: say which, as `lane` ({}).", notes.join(", ")),
    })
}

/// The refusals of `feed/1` that a player says from what it knows of the song and its feeds.
pub mod refuse {
    use anyhow::{Error, anyhow};

    /// An open on something that isn't a track with a header (the song itself).
    pub fn not_a_track(track: &str) -> Error {
        anyhow!("{track} isn't a track: a feed plays a track's notes, which shows Live on its header.")
    }

    /// An open on a track the song hasn't got.
    pub fn no_track(track: &str) -> Error {
        anyhow!("The song has no track `{track}`: `m2 check` lists its tracks and their lanes.")
    }

    /// An open on a track that has a feed open.
    pub fn already_open(track: &str) -> Error {
        anyhow!("{track} already has a feed open: close it first, or write to it.")
    }

    /// A put to a feed that isn't open.
    pub fn put_not_open(feed: &str) -> Error {
        anyhow!("{feed} has no feed open: open one first (`m2 feed open`).")
    }

    /// A close of a feed that isn't open.
    pub fn close_not_open(feed: &str) -> Error {
        anyhow!("{feed} has no feed open.")
    }

    /// A body that doesn't read as its act's: `why` is the reader's innermost cause.
    pub fn unreadable(why: &dyn std::fmt::Display) -> Error {
        anyhow!("The body doesn't read: {why}.")
    }
}

/// A note that played, when (on the caller's clock), and its place in the order notes came (what
/// goes first past the cap).
#[derive(Clone, Debug)]
struct Played {
    note: Note,
    at: Duration,
    n: u64,
}

/// What played on a feed (FEED-7): by start (bits of a beat 0 or more, which order as the beats
/// do), so a stretch the playhead passes again replaces what played there in a range, never a scan;
/// and in the order it came, so the oldest go first past [`MAX_PLAYED`] or [`KEPT_FOR`].
#[derive(Default)]
pub struct History {
    by_start: BTreeMap<u64, Vec<Played>>,
    /// Each note's `n` and start, in the order they came: an entry already replaced is passed over.
    order: VecDeque<(u64, u64)>,
    len: usize,
    next: u64,
}

impl History {
    /// What played from `[from, to)` before goes; `notes` (by start) that start there played now,
    /// at `at` on the caller's clock.
    pub fn passed(&mut self, notes: &[Note], from: f64, to: f64, at: Duration) {
        // A stretch of no beats, or one that isn't a number, passed nothing.
        if to.partial_cmp(&from) != Some(std::cmp::Ordering::Greater) {
            return;
        }
        let (a, b) = (from.max(0.0).to_bits(), to.max(0.0).to_bits());
        let mut mid = self.by_start.split_off(&a);
        let mut after = mid.split_off(&b);
        self.len -= mid.values().map(Vec::len).sum::<usize>();
        self.by_start.append(&mut after);
        let lo = notes.partition_point(|n| n.start < from);
        for note in notes[lo..].iter().take_while(|n| n.start < to) {
            self.next += 1;
            let key = note.start.max(0.0).to_bits();
            self.by_start.entry(key).or_default().push(Played { note: note.clone(), at, n: self.next });
            self.order.push_back((self.next, key));
            self.len += 1;
        }
        self.trim(at);
    }

    /// The oldest go while more than [`MAX_PLAYED`] are kept, or they played more than
    /// [`KEPT_FOR`] before `now`.
    pub fn trim(&mut self, now: Duration) {
        while let Some(&(n, key)) = self.order.front() {
            let found = self.by_start.get(&key).and_then(|v| v.iter().position(|p| p.n == n));
            let Some(i) = found else {
                self.order.pop_front();
                continue;
            };
            let old = now.saturating_sub(self.by_start[&key][i].at) > KEPT_FOR;
            if !old && self.len <= MAX_PLAYED {
                break;
            }
            self.remove_at(key, i);
            self.order.pop_front();
        }
        // Entries replaced since are passed over at the front; past twice what is kept, the order
        // is made again from what is.
        if self.order.len() > 2 * MAX_PLAYED.max(self.len) {
            let mut all: Vec<(u64, u64)> = self.by_start.iter().flat_map(|(k, v)| v.iter().map(move |p| (p.n, *k))).collect();
            all.sort_unstable();
            self.order = all.into();
        }
    }

    fn remove_at(&mut self, key: u64, i: usize) {
        if let Some(v) = self.by_start.get_mut(&key) {
            v.remove(i);
            self.len -= 1;
            if v.is_empty() {
                self.by_start.remove(&key);
            }
        }
    }

    /// What played, by start, each with its `n`.
    pub fn all(&self) -> Vec<(Note, u64)> {
        self.by_start.values().flatten().map(|p| (p.note.clone(), p.n)).collect()
    }

    /// Take out the notes `ns` names (Keep kept them).
    pub fn take_out(&mut self, ns: &[u64]) {
        let keys: Vec<(u64, usize)> = self
            .by_start
            .iter()
            .flat_map(|(k, v)| v.iter().enumerate().filter(|(_, p)| ns.contains(&p.n)).map(move |(i, _)| (*k, i)))
            .collect();
        for (k, i) in keys.into_iter().rev() {
            self.remove_at(k, i);
        }
    }

    /// Each note sounding at `beat` ends there: a close cut it.
    pub fn cut_at(&mut self, beat: f64) {
        for p in self.by_start.values_mut().flatten() {
            if p.note.start <= beat && p.note.start + p.note.length > beat {
                p.note.length = beat - p.note.start;
            }
        }
        let empty: Vec<(u64, usize)> = self
            .by_start
            .iter()
            .flat_map(|(k, v)| v.iter().enumerate().filter(|(_, p)| p.note.length <= 0.0).map(move |(i, _)| (*k, i)))
            .collect();
        for (k, i) in empty.into_iter().rev() {
            self.remove_at(k, i);
        }
    }

    /// `other`'s notes too (a feed closed, then opened again).
    pub fn join(&mut self, other: History) {
        for p in other.by_start.into_values().flatten() {
            self.next += 1;
            let key = p.note.start.max(0.0).to_bits();
            self.order.push_back((self.next, key));
            self.by_start.entry(key).or_default().push(Played { n: self.next, ..p });
            self.len += 1;
        }
    }
}

/// What a put makes of a feed, before anything changes (FEED-4): its notes, what it took and left
/// out, and what to send to the engine.
pub struct Planned {
    notes: Vec<Note>,
    /// The put's notes it took.
    pub taken: usize,
    /// The put's notes it left out, too late.
    pub late: usize,
    /// The feed's notes as the engine plays them, to send as the lane's feed half (FEED-2).
    pub data: NotesData,
}

impl Planned {
    /// The feed's notes once it is taken, by start, then pitch.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
}

/// The transport as a feed reads it at one moment, read by the caller.
#[derive(Clone, Debug)]
pub struct Now {
    pub playing: bool,
    /// The playhead, in song beats.
    pub beat: f64,
    /// The loop's range, while it is on.
    pub looping: Option<(f64, f64)>,
    /// The lock's margin, in seconds ([`Now::margin`]).
    pub margin: f64,
    /// The tempo the transport counts in.
    pub tempo: TempoMap,
    /// The song's meter (its bars).
    pub arrangement: Arc<Arrangement>,
}

impl Now {
    /// The lock's margin for a device whose buffer lasts `buffer` seconds (0 when there is none):
    /// two of its buffers, and at least [`MARGIN`].
    pub fn margin(buffer: f64) -> f64 {
        (2.0 * buffer).max(MARGIN)
    }

    /// The beats of a bar at `beat`.
    pub fn bar(&self, beat: f64) -> f64 {
        self.arrangement.meter_at(beat.max(0.0)).bar()
    }

    /// The first beat a put can still change: the playhead plus the margin, while playing.
    pub fn lock(&self) -> f64 {
        match self.playing {
            true => self.tempo.beat_at(self.tempo.seconds_at(self.beat) + self.margin),
            false => self.beat,
        }
    }

    /// The loop's range, when the playhead is inside it.
    fn lap(&self) -> Option<(f64, f64)> {
        self.looping.filter(|&(s, e)| self.beat >= s && self.beat < e)
    }

    /// Whether a note starting at `x` is too late to take: before the lock while playing; inside a
    /// loop only what the lock covers, across its wrap, as the rest plays next time round.
    pub fn late(&self, x: f64) -> bool {
        if !self.playing {
            return false;
        }
        let lock = self.lock();
        match self.lap() {
            Some((s, e)) => (x >= self.beat - EPS && x < lock.min(e)) || (lock > e && x >= s && x < s + (lock - e)),
            None => x < lock,
        }
    }

    /// Whether note `n` sounds now.
    fn sounding(&self, n: &Note) -> bool {
        self.playing && n.start <= self.beat && n.start + n.length > self.beat
    }

    /// Whether note `n` ended more than [`BEHIND_BARS`] behind the playhead, and isn't inside the
    /// loop, which plays it again.
    fn behind(&self, n: &Note) -> bool {
        let inside = self.looping.is_some_and(|(s, e)| n.start >= s && n.start < e);
        !inside && n.start + n.length < self.beat - BEHIND_BARS * self.bar(self.beat)
    }
}

/// `notes` as the engine plays a feed's, at `rate` in `tempo` (FEED-2), or `data`, built from them
/// already: sent empty, with the words why, when they no longer fit a feed's room at that tempo.
pub fn engine_data(notes: &[Note], tempo: &TempoMap, rate: f64, data: Option<NotesData>) -> (NotesData, Option<String>) {
    let data = data.unwrap_or_else(|| NotesData::feed(notes, tempo, rate));
    if FEED.fits(data.needs()) {
        return (data, None);
    }
    let silent = format!(
        "too many notes at once at this tempo: a feed plays at most {} sounding together and {} starting within 128 samples. Write them again, fewer.",
        FEED.sounding, FEED.ons
    );
    (NotesData::empty(), Some(silent))
}

/// One feed: a track's notes lane opened for live writing.
pub struct Feed {
    lane: String,
    /// The agent that opened it or wrote to it last; none while the musician opened it and no
    /// agent wrote yet.
    writer: Option<String>,
    low_bars: f64,
    /// Its notes, by start, then pitch.
    notes: Vec<Note>,
    /// The stretches of beats puts wrote, apart and in order.
    written: Vec<(f64, f64)>,
    played: History,
    empties: u64,
    late: u64,
    /// Said: under the low mark, empty.
    low: bool,
    empty: bool,
    /// Where what played is kept to: the playhead at the last look, while playing.
    cursor: Option<f64>,
    /// The transport jumped since the last look: said at the next.
    jumped: bool,
    /// When the state was last told, on the caller's clock.
    told: Option<Duration>,
    /// Whether its notes were last sent to an engine where its lane plays.
    sent: bool,
    /// Why it plays nothing though it was sent: too dense for the tempo it was timed in (FEED-2).
    silent: Option<String>,
}

impl Feed {
    pub fn new(lane: String, writer: Option<String>, low_bars: f64) -> Feed {
        Feed {
            lane,
            writer,
            low_bars,
            notes: vec![],
            written: vec![],
            played: History::default(),
            empties: 0,
            late: 0,
            low: false,
            empty: false,
            cursor: None,
            jumped: false,
            told: None,
            sent: false,
            silent: None,
        }
    }

    /// The notes lane it plays.
    pub fn lane(&self) -> &str {
        &self.lane
    }

    /// The agent that opened it or wrote to it last.
    pub fn writer(&self) -> Option<&str> {
        self.writer.as_deref()
    }

    /// `writer` wrote to it: it names them from now on. None (the musician) changes nothing.
    pub fn wrote(&mut self, writer: Option<String>) {
        if writer.is_some() {
            self.writer = writer;
        }
    }

    pub fn low_bars(&self) -> f64 {
        self.low_bars
    }

    /// Its notes, by start, then pitch.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// What played on it, for Keep.
    pub fn played(&self) -> &History {
        &self.played
    }

    pub fn played_mut(&mut self) -> &mut History {
        &mut self.played
    }

    /// Where its notes went last: `sent` when to an engine where its lane plays, and `silent` the
    /// words why it plays nothing there ([`engine_data`]).
    pub fn sent(&mut self, sent: bool, silent: Option<String>) {
        (self.sent, self.silent) = (sent, silent);
    }

    /// Whether what it holds is heard: sent, and not too dense to play.
    pub fn heard(&self) -> bool {
        self.sent && self.silent.is_none()
    }

    /// The end of the written stretch `x` is in, or `x` when it is in none.
    fn stretch_end(&self, x: f64) -> f64 {
        self.written.iter().find(|&&(a, b)| a <= x + EPS && x < b - EPS).map_or(x, |&(_, b)| b)
    }

    /// Written to, the buffer in beats, and the low mark in beats, at `now`. Inside a loop the
    /// buffer goes round it: past its end, what is written from its start counts, up to a lap, and
    /// a loop shorter than the low mark is low only when it isn't all written.
    pub fn ahead(&self, now: &Now) -> (f64, f64, f64) {
        let low = self.low_bars * now.bar(now.beat);
        let w = self.stretch_end(now.beat);
        match now.lap() {
            Some((s, e)) if w >= e - EPS => (w, (e - now.beat) + (self.stretch_end(s).min(now.beat) - s).max(0.0), low.min(e - s)),
            Some((s, e)) => (w, w - now.beat, low.min(e - s)),
            None => (w, w - now.beat, low),
        }
    }

    /// What `p` would make of the feed at `now`, its notes timed at `rate` in `tempo` (the tempo
    /// of what plays, FEED-2). Changes nothing: [`Feed::take`] makes it so once its notes reached
    /// the engine (FEED-4).
    pub fn plan(&self, p: &Put, now: &Now, tempo: &TempoMap, rate: f64) -> Result<Planned> {
        if !(p.from.is_finite() && p.to.is_finite()) || p.from < 0.0 || p.to <= p.from {
            bail!("A put's `from` and `to` are beats, `from` 0 or more and `to` after it: not {} to {}.", p.from, p.to);
        }
        let bar = now.bar(now.beat);
        let far = now.beat + AHEAD_BARS * bar;
        if p.to > far + EPS {
            bail!(
                "A feed holds at most {AHEAD_BARS} bars past the playhead (beat {:.2}): `to` is beat {}, {:.1} bars past it. A feed is a buffer, not a song: write the next few bars, and more as they play.",
                now.beat,
                p.to,
                (p.to - now.beat) / bar
            );
        }
        for n in &p.notes {
            if !(n.start.is_finite() && n.length.is_finite()) || n.start < p.from || n.start >= p.to {
                bail!("Each note starts inside the put's range, from beat {} to before {}: a note starts at {}.", p.from, p.to, n.start);
            }
            if n.length <= 0.0 {
                bail!("A note's length is above 0 beats: the note at {} is {} long.", n.start, n.length);
            }
            if !(0.0..=127.0).contains(&n.pitch) {
                bail!("A note's pitch is 0 to 127: the note at {} is {}.", n.start, n.pitch);
            }
            if !(0.0..=1.0).contains(&n.velocity) {
                bail!("A note's velocity is 0 to 1: the note at {} is {}.", n.start, n.velocity);
            }
        }
        // What stays: notes outside the range, those it can no longer change, and those sounding.
        let mut notes: Vec<Note> =
            self.notes.iter().filter(|n| n.start < p.from || n.start >= p.to || now.late(n.start) || now.sounding(n)).cloned().collect();
        let (mut taken, mut late) = (0, 0);
        for n in &p.notes {
            // A note sounding that the put would replace stays, and the put's note there with it.
            let held = notes.iter().any(|k| now.sounding(k) && k.pitch == n.pitch && k.start == n.start);
            if now.late(n.start) || held {
                late += 1;
            } else {
                notes.push(n.clone());
                taken += 1;
            }
        }
        notes.retain(|n| !now.behind(n));
        if notes.len() > MAX_NOTES {
            bail!(
                "A feed holds at most 4,096 notes: this put would make it {}. Write fewer, or let the bars behind play out first.",
                notes.len()
            );
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.total_cmp(&b.pitch)));
        let data = NotesData::feed(&notes, tempo, rate);
        if !FEED.fits(data.needs()) {
            bail!(
                "That's more notes at once than a feed plays: at most {} sounding together, and {} starting within 128 samples. Write fewer.",
                FEED.sounding,
                FEED.ons
            );
        }
        Ok(Planned { notes, taken, late, data })
    }

    /// Make `p`'s plan so: its notes reached the engine (or its lane plays nowhere).
    pub fn take(&mut self, p: &Put, planned: Planned) {
        self.notes = planned.notes;
        self.write(p.from, p.to);
        self.late += planned.late as u64;
    }

    /// A put's answer (FEED-4, `feed/1`): what it took and left out late, and where the feed stands
    /// at `now`.
    pub fn answer(&self, now: &Now, taken: usize, late: usize) -> Value {
        let (written_to, ..) = self.ahead(now);
        json!({"ok": true, "taken": taken, "late": late, "lock": now.lock(), "written_to": written_to, "playhead": now.beat, "heard": self.heard()})
    }

    /// Add the stretch `[from, to)` to what is written, joined with those it touches.
    fn write(&mut self, from: f64, to: f64) {
        let (mut a, mut b) = (from, to);
        self.written.retain(|&(x, y)| {
            let touches = x <= b + EPS && a <= y + EPS;
            if touches {
                (a, b) = (a.min(x), b.max(y));
            }
            !touches
        });
        self.written.push((a, b));
        self.written.sort_by(|x, y| x.0.total_cmp(&y.0));
    }

    /// The notes whose start the playhead passed in `[from, to)`, kept as what played: what played
    /// there before (an earlier time round a loop) goes.
    fn passed(&mut self, from: f64, to: f64, at: Duration) {
        self.played.passed(&self.notes, from, to, at);
    }

    /// What played, by start (tests).
    #[cfg(test)]
    fn played_notes(&self) -> Vec<Note> {
        self.played.all().into_iter().map(|(n, _)| n).collect()
    }

    /// Look at the feed at `now`, `at` on the caller's clock: what played since the last look, and
    /// what to say (FEED-5). Returns each `why` to tell (None: the state, every quarter second
    /// while playing), and whether notes left it, so it must be sent again.
    pub fn look(&mut self, now: &Now, at: Duration) -> (Vec<Option<&'static str>>, bool) {
        match (now.playing, self.cursor) {
            (true, None) => self.cursor = Some(now.beat),
            (true, Some(c)) if now.beat >= c - EPS => {
                self.passed(c, now.beat, at);
                self.cursor = Some(now.beat);
            }
            (true, Some(c)) => {
                // Back: a loop's wrap (or a seek this didn't hear of).
                if let Some((s, e)) = now.looping.filter(|&(s, e)| c < e + EPS && now.beat >= s) {
                    self.passed(c, e, at);
                    self.passed(s, now.beat, at);
                }
                self.cursor = Some(now.beat);
                self.jumped = true;
            }
            (false, _) => self.cursor = None,
        }
        let mut whys = vec![];
        if std::mem::take(&mut self.jumped) {
            whys.push(Some("jump"));
        }
        if now.playing {
            let (_, buffer, low) = self.ahead(now);
            match buffer < low - EPS {
                true if !self.low => {
                    self.low = true;
                    whys.push(Some("low"));
                }
                true => {}
                false => self.low = false,
            }
            match buffer <= EPS {
                true if !self.empty => {
                    self.empty = true;
                    self.empties += 1;
                    whys.push(Some("empty"));
                }
                true => {}
                false => self.empty = false,
            }
            if whys.is_empty() && self.told.is_none_or(|t| at.saturating_sub(t) >= EVERY) {
                whys.push(None);
            }
            if !whys.is_empty() {
                self.told = Some(at);
            }
        }
        self.played.trim(at);
        // Behind in steps: once the oldest is DROP_STEP_BARS past the line, every note past it goes.
        let before = self.notes.len();
        let step = DROP_STEP_BARS * now.bar(now.beat);
        if self.notes.iter().any(|n| now.behind(&Note { length: n.length + step, ..n.clone() })) {
            self.notes.retain(|n| !now.behind(n));
        }
        // Stretches wholly behind go too.
        let gone = now.beat - BEHIND_BARS * now.bar(now.beat);
        self.written.retain(|&(_, b)| b >= gone || now.looping.is_some());
        (whys, self.notes.len() != before)
    }

    /// The transport jumps: to `to` (a seek), or stopping (None), `now` read just before it. What
    /// played up to here is kept first; the next look says `jump`.
    pub fn jump(&mut self, now: &Now, to: Option<f64>, at: Duration) {
        if let Some(c) = self.cursor.filter(|_| now.playing) {
            self.passed(c, now.beat, at);
        }
        self.cursor = to.filter(|_| now.playing);
        self.jumped = true;
    }

    /// Play was pressed: what plays from `now` on is kept.
    pub fn play(&mut self, now: &Now) {
        self.cursor = Some(now.beat);
    }

    /// The feed closes at `now` (FEED-1): what played up to here is kept, the notes sounding cut
    /// where they ended, and it holds no notes. Gives what played, for Keep.
    pub fn close(&mut self, now: &Now, at: Duration) -> History {
        if let Some(c) = self.cursor.filter(|_| now.playing) {
            self.passed(c, now.beat, at);
        }
        if now.playing {
            self.played.cut_at(now.beat);
        }
        self.notes.clear();
        std::mem::take(&mut self.played)
    }

    /// Keep took `kept` into the song as a clip (FEED-7): each leaves the feed, only as it was kept
    /// (one written since at its beat and pitch stays), so nothing sounds twice. Whether any left,
    /// so it must be sent again.
    pub fn leave_out(&mut self, kept: &[&Note]) -> bool {
        let same = |a: &Note, b: &Note| a.start == b.start && a.pitch == b.pitch && a.length == b.length && a.velocity == b.velocity;
        if !self.notes.iter().any(|n| kept.iter().any(|k| same(n, k))) {
            return false;
        }
        self.notes.retain(|n| !kept.iter().any(|k| same(n, k)));
        true
    }

    /// The feed's state as the event and the status say it (FEED-5, `feed/1`), as feed `key` at
    /// `now`, with `why` when it says one. The caller's envelope (the app's `session`) is its own.
    pub fn shown(&self, key: &str, now: &Now, why: Option<&str>) -> Value {
        let (written_to, beats, low) = self.ahead(now);
        let bar = now.bar(now.beat);
        let seconds = now.tempo.seconds_at(now.beat + beats) - now.tempo.seconds_at(now.beat);
        let mut v = json!({
            "t": "feed", "feed": key, "track": key, "lane": self.lane, "writer": self.writer,
            "playing": now.playing, "playhead": now.beat, "lock": now.lock(), "written_to": written_to,
            "buffer": {"beats": beats, "bars": beats / bar, "seconds": seconds},
            "low_bars": self.low_bars, "low_mark": {"beats": low, "bars": low / bar},
            "notes": self.notes.len(), "empties": self.empties, "late": self.late,
            "heard": self.heard(),
        });
        if let Some(w) = &self.silent {
            v["silent"] = json!(w);
        }
        if let Some(w) = why {
            v["why"] = json!(w);
        }
        v
    }
}

#[cfg(test)]
mod tests;
