//! A feed stepped by its caller (FEED-1): the beat and the time are the test's, so each event comes
//! where the server's tick gives it, with no clock, thread or engine. The server's own tests
//! (`crates/server/src/graph/feeds_tests.rs`) play the same feeds through a driven player.

use std::time::Duration;

use super::*;

/// 120 bpm in 4/4: two beats a second, four beats a bar.
fn now(playing: bool, beat: f64, looping: Option<(f64, f64)>) -> Now {
    Now {
        playing,
        beat,
        looping,
        margin: Now::margin(0.0),
        tempo: TempoMap::constant(120.0),
        arrangement: Arc::new(Arrangement::default()),
    }
}

fn put(from: f64, to: f64, notes: &[(f64, f64, f64)]) -> Put {
    let notes = notes.iter().map(|&(pitch, start, length)| Note { pitch, start, length, velocity: 0.8 }).collect();
    Put { feed: "bass".into(), from, to, notes }
}

/// Plan and take `p` at `now`, as a caller whose send went: the answer.
fn write(f: &mut Feed, p: &Put, now: &Now) -> Result<Value> {
    let planned = f.plan(p, now, &now.tempo, 48_000.0)?;
    let (taken, late) = (planned.taken, planned.late);
    f.sent(true, None);
    f.take(p, planned);
    Ok(f.answer(now, taken, late))
}

/// The server's tick, every 16 blocks of 128 frames at 48 kHz: its time, and its beats at 120 bpm.
const TICK_SECONDS: f64 = 16.0 * 128.0 / 48_000.0;

/// A caller stepping one feed: the transport's beat and its own clock.
struct Caller {
    beat: f64,
    at: Duration,
    looping: Option<(f64, f64)>,
    /// Every event told: the beat and the time it was told at, and its `why`.
    told: Vec<(f64, Duration, Option<&'static str>)>,
}

impl Caller {
    fn new() -> Caller {
        Caller { beat: 0.0, at: Duration::ZERO, looping: None, told: vec![] }
    }

    fn now(&self) -> Now {
        now(true, self.beat, self.looping)
    }

    /// Play on a tick, wrapping round the loop, and look.
    fn tick(&mut self, f: &mut Feed) {
        self.beat += TICK_SECONDS * 2.0;
        if let Some((s, e)) = self.looping.filter(|&(_, e)| self.beat >= e) {
            self.beat = s + (self.beat - e);
        }
        self.at += Duration::from_secs_f64(TICK_SECONDS);
        let (whys, _) = f.look(&self.now(), self.at);
        self.told.extend(whys.into_iter().map(|w| (self.beat, self.at, w)));
    }

    /// Play on, a tick at a time, until the playhead passes `beat`.
    fn until(&mut self, f: &mut Feed, beat: f64) {
        while self.beat < beat {
            self.tick(f);
            assert!(self.at < Duration::from_secs(3600), "the playhead never reached beat {beat}");
        }
    }

    /// Play on round the loop's wrap, until the playhead is past `beat` after it.
    fn wrap(&mut self, f: &mut Feed, beat: f64) {
        let before = self.beat;
        while self.beat >= before {
            self.tick(f);
            assert!(self.at < Duration::from_secs(3600), "the loop never wrapped");
        }
        self.until(f, beat);
    }

    /// The `why`s told since the last call, those with one.
    fn whys(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.told).into_iter().filter_map(|(_, _, w)| w).collect()
    }
}

// FEED-7: what played keeps the newest 65,536 notes, the oldest going first.
#[test]
fn what_played_keeps_the_newest_65536() {
    let mut f = Feed::new("notes".into(), None, LOW_BARS);
    let at = Duration::ZERO;
    for lap in 0..20 {
        f.notes = (0..4096).map(|k| Note { pitch: 40.0, start: (lap * 4096 + k) as f64, length: 0.5, velocity: 0.8 }).collect();
        f.passed((lap * 4096) as f64, ((lap + 1) * 4096) as f64, at);
    }
    let played = f.played_notes();
    assert_eq!(played.len(), MAX_PLAYED);
    assert_eq!(played.first().map(|n| n.start), Some((20 * 4096 - MAX_PLAYED) as f64), "the oldest went");
}

// FEED-7: what played more than 30 minutes ago on the caller's clock goes, whatever its origin.
#[test]
fn what_played_goes_after_30_minutes_of_the_callers_clock() {
    let mut f = Feed::new("notes".into(), None, LOW_BARS);
    let origin = Duration::from_secs(7 * 24 * 3600);
    f.notes =
        vec![Note { pitch: 40.0, start: 1.0, length: 0.5, velocity: 0.8 }, Note { pitch: 41.0, start: 2.0, length: 0.5, velocity: 0.8 }];
    f.passed(0.0, 1.5, origin);
    f.passed(1.5, 3.0, origin + Duration::from_secs(60));
    f.played.trim(origin + KEPT_FOR);
    assert_eq!(f.played_notes().len(), 2, "30 minutes: kept");
    f.played.trim(origin + KEPT_FOR + Duration::from_secs(1));
    assert_eq!(f.played_notes().iter().map(|n| n.pitch).collect::<Vec<_>>(), [41.0], "the older went first");
}

// FEED-5: stepped by its caller as the server's tick steps it, a feed tells low, empty and jump
// each once, where the server's `low_empty_and_jump_are_each_told_once` hears them: low as the
// buffer crosses the low mark, empty when the playhead reaches written to (counted), jump at a
// seek and a stop; and the state with no `why` a quarter second apart, by the caller's clock.
#[test]
fn a_feed_stepped_by_its_caller_tells_low_empty_and_jump_once() {
    let mut f = Feed::new("notes".into(), Some("Claude".into()), 1.0);
    write(&mut f, &put(0.0, 8.0, &[(36.0, 0.0, 1.0)]), &now(false, 0.0, None)).unwrap();
    let mut c = Caller::new();
    f.play(&c.now());
    c.until(&mut f, 3.9);
    assert!(c.whys().is_empty(), "the buffer is over a bar");
    c.until(&mut f, 4.1);
    let low: Vec<_> = c.told.iter().filter(|t| t.2 == Some("low")).cloned().collect();
    assert_eq!(low.len(), 1, "{:?}", c.told);
    let shown = f.shown("bass", &c.now(), Some("low"));
    let b = 8.0 - low[0].0;
    assert!(b < 4.0 && b > 3.8, "told as it crossed: {b}");
    assert_eq!(shown["low_mark"]["beats"], 4.0);
    c.whys();
    c.until(&mut f, 7.9);
    assert!(c.whys().is_empty(), "low once");
    c.until(&mut f, 8.1);
    assert_eq!(c.told.iter().filter(|t| t.2 == Some("empty")).count(), 1, "{:?}", c.told);
    let shown = f.shown("bass", &c.now(), None);
    assert_eq!((&shown["empties"], &shown["buffer"]["beats"]), (&json!(1), &json!(0.0)), "{shown}");
    // While playing, the state comes with no why, at most every quarter second of the caller's
    // clock, and no later than a tick after.
    c.whys();
    c.until(&mut f, 12.0);
    let plain: Vec<Duration> = c.told.iter().filter(|t| t.2.is_none()).map(|t| t.1).collect();
    assert!(plain.len() >= 7, "{plain:?}");
    for w in plain.windows(2) {
        let gap = w[1] - w[0];
        assert!(gap >= EVERY && gap < EVERY + Duration::from_secs_f64(TICK_SECONDS), "{gap:?}");
    }
    assert!(c.whys().is_empty(), "empty once");
    // A seek back: written to is 8 again, above the low mark: jump alone.
    f.jump(&c.now(), Some(0.0), c.at);
    c.beat = 0.0;
    c.until(&mut f, 0.01);
    assert_eq!(c.whys(), ["jump"]);
    // A stop: jump, and nothing more while stopped.
    f.jump(&c.now(), None, c.at);
    let (whys, _) = f.look(&now(false, c.beat, None), c.at + Duration::from_secs(1));
    assert_eq!(whys, [Some("jump")]);
    let (whys, _) = f.look(&now(false, c.beat, None), c.at + Duration::from_secs(2));
    assert!(whys.is_empty(), "stopped: {whys:?}");
}

// FEED-5, FEED-7: a loop's wrap, seen by the caller's look as the playhead going back, is a jump;
// what played keeps both ends of the lap, and the next lap replaces it. A loop shorter than the low
// mark, all written, is never low.
#[test]
fn a_loops_wrap_is_a_jump_and_keeps_both_ends() {
    let mut f = Feed::new("notes".into(), None, 4.0);
    write(&mut f, &put(0.0, 8.0, &[(36.0, 0.5, 1.0), (38.0, 7.9, 0.05)]), &now(false, 0.0, None)).unwrap();
    let mut c = Caller::new();
    c.looping = Some((0.0, 8.0));
    f.play(&c.now());
    c.until(&mut f, 7.8);
    let state = f.shown("bass", &c.now(), None);
    assert_eq!(state["low_mark"]["beats"], 8.0, "the loop's length, not 16 beats: {state}");
    c.whys();
    // On past the loop's end: the caller's playhead wraps.
    c.wrap(&mut f, 1.0);
    let whys = c.whys();
    assert_eq!(whys, ["jump"], "the wrap, never low: {whys:?}");
    assert_eq!(f.played_notes().iter().map(|n| n.pitch).collect::<Vec<_>>(), [36.0, 38.0], "both ends of the lap");
    c.until(&mut f, 7.8);
    c.wrap(&mut f, 1.0);
    assert_eq!(f.played_notes().len(), 2, "the next lap replaced the last");
    assert_eq!(c.whys(), ["jump"], "never low");
}

// FEED-4: a plan changes nothing until it is taken; the answer says what was taken and late, the
// lock 50 ms on (0.1 beats at 120 bpm) while playing, the playhead itself while stopped; the
// refusals are `feed/1`'s words (`crates/server/tests/fixtures/feed-protocol.json`).
#[test]
fn a_put_is_planned_then_taken_and_refused_in_feed_1s_words() {
    let mut f = Feed::new("notes".into(), None, LOW_BARS);
    let stopped = now(false, 0.0, None);
    let planned = f.plan(&put(0.0, 4.0, &[(36.0, 1.0, 0.5)]), &stopped, &stopped.tempo, 48_000.0).unwrap();
    assert_eq!((planned.taken, planned.late, planned.notes().len()), (1, 0, 1));
    assert!(f.notes().is_empty(), "a plan changes nothing");
    let playing = now(true, 2.0, None);
    let answer = write(&mut f, &put(0.0, 8.0, &[(38.0, 1.0, 0.5), (40.0, 2.05, 0.5), (43.0, 5.0, 0.5)]), &playing).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["taken"], &answer["late"], &answer["written_to"], &answer["playhead"], &answer["heard"]),
        (&json!(true), &json!(1), &json!(2), &json!(8.0), &json!(2.0), &json!(true)),
        "{answer}"
    );
    assert!((answer["lock"].as_f64().unwrap() - 2.1).abs() < 1e-9, "{answer}");
    assert_eq!(answer.as_object().unwrap().len(), 7, "feed/1's put answer: {answer}");
    assert_eq!(stopped.lock(), 0.0);
    assert_eq!(Now::margin(0.04), 0.08, "two of the device's buffers when that is more");
    let words = |p: Put, now: &Now| f.plan(&p, now, &now.tempo, 48_000.0).err().map(|e| e.to_string()).unwrap();
    assert_eq!(words(put(8.0, 4.0, &[]), &stopped), "A put's `from` and `to` are beats, `from` 0 or more and `to` after it: not 8 to 4.");
    assert_eq!(
        words(put(0.0, 300.0, &[]), &stopped),
        "A feed holds at most 64 bars past the playhead (beat 0.00): `to` is beat 300, 75.0 bars past it. A feed is a buffer, not a song: write the next few bars, and more as they play."
    );
    assert_eq!(
        words(put(0.0, 4.0, &[(36.0, 4.0, 1.0)]), &stopped),
        "Each note starts inside the put's range, from beat 0 to before 4: a note starts at 4."
    );
    let many: Vec<(f64, f64, f64)> = (0..4097).map(|k| (36.0 + (k % 24) as f64, k as f64 * 0.0624, 0.05)).collect();
    assert_eq!(
        words(put(0.0, 256.0, &many), &stopped),
        "A feed holds at most 4,096 notes: this put would make it 4097. Write fewer, or let the bars behind play out first."
    );
    assert_eq!(low_bars(Some(65.0)).unwrap_err().to_string(), "The low mark is a number of bars above 0, at most 64: not 65.");
    assert_eq!(low_bars(None).unwrap(), LOW_BARS);
    assert_eq!(
        lane_of("bass", Some("cutoff"), &["notes".into()]).unwrap_err().to_string(),
        "bass has no notes lane `cutoff`: it has notes."
    );
    assert_eq!(lane_of("bass", None, &["notes".into()]).unwrap(), "notes");
}

// FEED-2: notes too dense for the tempo they are timed in are sent empty, with the words why.
#[test]
fn notes_too_dense_for_the_tempo_are_sent_empty_and_say_so() {
    let dense: Vec<Note> =
        (0..100).map(|k| Note { pitch: 30.0 + (k % 40) as f64, start: 2.0 + k as f64 * 0.00016, length: 0.0005, velocity: 0.8 }).collect();
    let (data, silent) = engine_data(&dense, &TempoMap::constant(120.0), 48_000.0, None);
    assert_eq!((data.len(), silent), (100, None));
    let (data, silent) = engine_data(&dense, &TempoMap::constant(240.0), 48_000.0, None);
    assert!(data.is_empty());
    assert!(silent.is_some_and(|w| w.contains("at once")));
}
