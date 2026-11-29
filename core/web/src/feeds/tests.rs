//! The page's feeds without an engine: the Worker's answers are the test's.

use super::*;

/// A song at 120 bpm in 4/4: a bass with a notes lane and a control lane, and a bus that isn't a
/// track; the ring 4,096 frames at 48 kHz.
fn feeds() -> Feeds {
    Feeds::new(&json!({
        "arrangement": {"tempo": [{"beat": 0, "bpm": 120}], "meter": []},
        "sample_rate": 48000,
        "parts": ["bus"],
        "tracks": [{"key": "bass", "lanes": [{"key": "notes", "kind": "notes"}, {"key": "cutoff", "kind": "control"}]}],
        "ring": 4096.0 / 48000.0,
    }))
    .unwrap()
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Act `act` with `body` at `at`, the Worker taking its notes when it asks: the answer.
fn act(f: &mut Feeds, act: &str, body: Value, at: Duration) -> Value {
    let v = f.ask(&json!({"op": "act", "act": act, "body": body.to_string()}), at).unwrap();
    if v.get("send").is_none() {
        return v["answer"].clone();
    }
    f.ask(&json!({"op": "done", "ok": true, "heard": true}), at).unwrap()["answer"].clone()
}

fn whys(f: &mut Feeds, at: Duration) -> Vec<Value> {
    f.ask(&json!({"op": "look"}), at).unwrap()["events"].as_array().unwrap().iter().map(|e| e["why"].clone()).collect()
}

// WEB-14, FEED-1: the open's checks are the app's, in its words, from the manifest's tracks.
#[test]
fn an_open_is_checked_as_the_apps_is() {
    let mut f = feeds();
    let error = |f: &mut Feeds, body: Value| act(f, "open", body, ms(0))["error"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        error(&mut f, json!({"track": "song"})),
        "song isn't a track: a feed plays a track's notes, which shows Live on its header."
    );
    assert_eq!(error(&mut f, json!({"track": "bus"})), "bus isn't a track: a feed plays a track's notes, which shows Live on its header.");
    assert_eq!(error(&mut f, json!({"track": "drums"})), "The song has no track `drums`: `m2 check` lists its tracks and their lanes.");
    assert_eq!(error(&mut f, json!({"track": "bass", "lane": "cutoff"})), "bass has no notes lane `cutoff`: it has notes.");
    assert!(error(&mut f, json!({"low_bars": 4})).starts_with("The body doesn't read: missing field `track` at line 1 column"));
    assert!(error(&mut f, json!({"track": "bass", "as": 7})).starts_with("The body doesn't read: "));
    let open = act(&mut f, "open", json!({"track": "bass", "as": "Claude"}), ms(0));
    assert_eq!((open["why"].as_str(), open["writer"].as_str(), open["lane"].as_str()), (Some("open"), Some("Claude"), Some("notes")));
    assert_eq!(error(&mut f, json!({"track": "bass"})), "bass already has a feed open: close it first, or write to it.");
    assert_eq!(
        act(&mut f, "keep", json!({"feed": "bass"}), ms(0))["error"],
        "Keep is the app's, not feed/1's: a page keeps what played with feed.played()."
    );
}

// WEB-14, FEED-4: a put the Worker didn't take changes nothing, and says the Worker's words.
#[test]
fn a_put_the_worker_didnt_take_changes_nothing() {
    let mut f = feeds();
    act(&mut f, "open", json!({"track": "bass"}), ms(0));
    let body = json!({"feed": "bass", "from": 0, "to": 8, "notes": [{"pitch": "A1", "start": 1, "length": 0.5}]});
    let asked = f.ask(&json!({"op": "act", "act": "put", "body": body.to_string()}), ms(0)).unwrap();
    assert_eq!(asked["send"], json!({"feed": "bass", "lane": "notes", "notes": 1}));
    assert_eq!(f.sending(), &[33.0, 1.0, 0.5, 0.8]);
    let done = f.ask(&json!({"op": "done", "ok": false, "error": "The engine's Worker stopped"}), ms(0)).unwrap();
    assert_eq!(done["answer"], json!({"error": "The engine's Worker stopped"}));
    let status = act(&mut f, "status", json!({}), ms(0));
    assert_eq!((status["feeds"][0]["notes"].as_u64(), status["feeds"][0]["written_to"].as_f64()), (Some(0), Some(0.0)));
    // Taken, it is the feed's.
    let put = act(&mut f, "put", body, ms(0));
    assert_eq!((put["taken"].as_u64(), put["written_to"].as_f64()), (Some(1), Some(8.0)));
}

// WEB-14: between two of the Worker's tellings the playhead goes on at the song's tempo, for
// 100 ms at most, and round the loop it is in.
#[test]
fn the_playhead_goes_on_for_100_ms_at_most_and_round_the_loop() {
    let mut f = feeds();
    f.ask(&json!({"op": "heard", "playing": true, "beat": 2.0, "loop": null}), ms(1000)).unwrap();
    // 120 bpm: a beat is 500 ms.
    assert!((f.now(ms(1050)).beat - 2.1).abs() < 1e-9);
    assert!((f.now(ms(5000)).beat - 2.2).abs() < 1e-9);
    f.ask(&json!({"op": "heard", "playing": true, "beat": 3.95, "loop": [2.0, 4.0]}), ms(1000)).unwrap();
    assert!((f.now(ms(1100)).beat - 2.15).abs() < 1e-9);
    f.ask(&json!({"op": "heard", "playing": false, "beat": 3.0, "loop": null}), ms(1000)).unwrap();
    assert_eq!(f.now(ms(1100)).beat, 3.0);
    // The lock's margin: two of the ring's lengths.
    assert!((f.now(ms(0)).margin - 2.0 * 4096.0 / 48000.0).abs() < 1e-12);
}

// WEB-14, FEED-5: a seek and a Stop the page sends are each one jump; low and empty come once.
#[test]
fn a_seek_and_a_stop_are_each_one_jump() {
    let mut f = feeds();
    act(&mut f, "open", json!({"track": "bass", "low_bars": 1}), ms(0));
    act(&mut f, "put", json!({"feed": "bass", "from": 0, "to": 8}), ms(0));
    f.ask(&json!({"op": "moved", "cmd": "play"}), ms(0)).unwrap();
    let mut said = vec![];
    for t in (50..=4400).step_by(50) {
        f.ask(&json!({"op": "heard", "playing": true, "beat": t as f64 / 500.0, "loop": null}), ms(t)).unwrap();
        said.extend(whys(&mut f, ms(t)).into_iter().filter(|w| !w.is_null()));
    }
    assert_eq!(said, [json!("low"), json!("empty")]);
    f.ask(&json!({"op": "moved", "cmd": "seek", "beat": 0.0}), ms(4400)).unwrap();
    assert_eq!(whys(&mut f, ms(4410)), [json!("jump")]);
    // The Worker's telling from before the seek isn't the page's to look at; from after it, none.
    f.ask(&json!({"op": "heard", "playing": true, "beat": 0.1, "loop": null}), ms(4450)).unwrap();
    assert!(whys(&mut f, ms(4450)).iter().all(Value::is_null));
    f.ask(&json!({"op": "moved", "cmd": "stop"}), ms(4500)).unwrap();
    assert_eq!(whys(&mut f, ms(4510)), [json!("jump")]);
    assert!(whys(&mut f, ms(4560)).is_empty());
    // What played is what the playhead passed, as a lane file's notes.
    assert_eq!(f.ask(&json!({"op": "played", "feed": "bass"}), ms(4600)).unwrap()["played"], json!([]));
}
