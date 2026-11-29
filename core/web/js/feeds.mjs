// In short: a song's feeds in a page (WEB-14; the web player note, section 6), on the page's thread.
// An agent plays a track live through `feed/1`, the app's feed messages: the page's relay passes
// them in (`song.feeds.handle`) and the events out (`song.feeds.on`), or the page opens a feed itself
// (`song.feed`). The feed logic is m2-feed's, in Rust: the engine module, a second instance of it
// on this thread, made at the first feed act (engine.mjs's `feeds`). The engine plays in its Worker,
// as the app splits them (the server holds the feeds, the engine plays):
//   - an open, a put and a close plan in Rust, changing nothing; the feed's notes go to the Worker
//     (`p.feed`), which swaps them into the lane's feed half at its next block line; then the act
//     is done. One the Worker didn't take changes nothing (FEED-4). One act or look at a time;
//   - the Worker tells where it is heard every 50 ms of song (`heard`); each telling is a look
//     (FEED-5): what played, `low`, `empty` and `jump`; a feed whose old notes left it is sent again;
//   - a seek or a Stop the page sends is a jump at once (`moved`), and a telling from before it,
//     which counts fewer commands than the page sent, is passed over.
//
//   const f = feedsOf({ player, engine, tracks, ring })   the player, the engine module's URL,
//                                    the manifest's tracks, the ring's length in seconds
//   f.relay                          the Song's `feeds`: { handle(act, body), on(f) }
//   await f.feed(track, { lowBars, writer })  the Song's `feed`: a Feed
//   f.moved(cmd, { beat, loop, count })  a transport command the page sends (`play`, `stop`,
//                                    `seek`, `loop`; `count` of the Worker's commands it is),
//                                    or the song's end (`ended`)
//   f.heard(heard)                   the Worker's { beat, playing, loop, cmds }
//   f.restarted(count)               a new Worker took the song on (WEB-15), `count` commands sent
//                                    to it so far: the page's count starts there
//   await f.resend()                 each open feed's notes sent to the new Worker, as the app sends
//                                    a feed to each new plan (WEB-15)
//   f.close()                        the song closed: every act refused from now on
import { load } from "./engine.mjs";

const CLOSED = "This song is closed.";
const WHYS = ["low", "empty", "jump", "closed", "state"];
const words = (e) => String(e?.message ?? e);

export function feedsOf({ player: p, engine, tracks, ring }) {
  /** The feeds in Rust, once made: { ask(req, at), sending() }. */
  let rust = null;
  let making = null;
  let closed = false;
  /** The acts and looks, one at a time. */
  let chain = Promise.resolve();
  const relayed = new Set();
  /** Each Feed's listeners, by its track. */
  const feeds = new Map();
  /** The transport as the page knows it, for the feeds made later; and the Worker's commands the
   * page has sent, the song's end among them. */
  let transport = { playing: false, beat: 0, loop: null };
  let sent = 0;

  const ask = (req) => rust.ask(req, performance.now());
  const run = (f) => {
    const done = chain.then(f);
    chain = done.catch(() => {});
    return done;
  };
  const tell = (events) => {
    for (const e of events) {
      for (const f of relayed) f(e);
      for (const fed of feeds.get(e.feed) ?? []) for (const { why, f } of fed.listeners) if (why === "state" || why === e.why) f(e);
      if (e.why === "closed") feeds.delete(e.feed);
    }
  };
  const loop = (l) => (l ? [l.start, l.end] : null);

  /** The feeds in Rust: the engine module instantiated here, with what they need of the song. */
  function ready() {
    making ??= (async () => {
      const [bytes, song] = await Promise.all([
        fetch(engine).then((a) => {
          if (!a.ok) throw new Error(`Couldn't fetch the engine, ${engine}: ${a.status} ${a.statusText}`);
          return a.arrayBuffer();
        }),
        p.feedSong(),
      ]);
      const made = (await load(bytes)).feeds({ ...song, tracks, ring });
      made.ask({ op: "heard", ...transport, loop: loop(transport.loop) }, performance.now());
      rust = made;
    })();
    return making;
  }

  /** The feed's notes to the Worker, as the last request said them: what it answered. */
  const send = (s) => p.feed(s.feed, s.lane, rust.sending());

  /** Act `act` with feed/1's `body`: feed/1's answer, a refusal as { error }. */
  async function act(act, body) {
    if (closed) return { error: CLOSED };
    let text;
    try {
      text = JSON.stringify(body ?? {});
    } catch (e) {
      return { error: `The body doesn't read: ${words(e)}.` };
    }
    try {
      await ready();
    } catch (e) {
      return { error: words(e) };
    }
    return run(async () => {
      if (closed) return { error: CLOSED };
      const begun = ask({ op: "act", act: String(act), body: text });
      if (!begun.send) return begun.answer;
      let done;
      try {
        const got = await send(begun.send);
        done = ask({ op: "done", ok: true, heard: got.heard, silent: got.silent });
      } catch (e) {
        // The Worker didn't take the notes: the act changes nothing (FEED-4).
        done = ask({ op: "done", ok: false, error: words(e) });
      }
      tell(done.events);
      return done.answer;
    });
  }

  /** A look at every feed (FEED-5), and each feed whose old notes left it sent again. */
  const look = () =>
    run(async () => {
      if (closed || !rust) return;
      const looked = ask({ op: "look" });
      tell(looked.events);
      for (const key of looked.resend) {
        const s = ask({ op: "sending", feed: key }).send;
        if (!s) continue;
        try {
          const got = await send(s);
          ask({ op: "sent", feed: key, heard: got.heard, silent: got.silent });
        } catch {
          // The Worker stopped: what it had plays on, and the feed says so at its next send.
        }
      }
    });

  /** The Feed of `track`, opened with `writer`'s name, its first state `state`. */
  function feedOf(track, writer, state) {
    let last = state;
    const listeners = new Set();
    const fed = { listeners };
    if (!feeds.has(track)) feeds.set(track, new Set());
    feeds.get(track).add(fed);
    const named = writer === undefined ? {} : { as: writer };
    const refused = (a) => {
      if (a.error !== undefined) throw new Error(a.error);
      return a;
    };
    return {
      track,
      async put(from, to, notes = []) {
        return refused(await act("put", { feed: track, from, to, notes, ...named }));
      },
      status() {
        if (closed || !feeds.get(track)?.has(fed)) return last;
        last = ask({ op: "shown", feed: track }).state ?? last;
        return last;
      },
      on(why, f) {
        if (!WHYS.includes(why)) throw new Error(`A feed tells "low", "empty", "jump", "closed" and "state", not "${why}".`);
        const l = { why, f };
        listeners.add(l);
        return () => listeners.delete(l);
      },
      played() {
        return rust ? ask({ op: "played", feed: track }).played : [];
      },
      async close() {
        last = refused(await act("close", { feed: track }));
        return last;
      },
    };
  }

  return {
    relay: {
      handle: act,
      on(f) {
        if (closed) throw new Error(CLOSED);
        relayed.add(f);
        return () => relayed.delete(f);
      },
    },
    async feed(track, { lowBars, writer } = {}) {
      const body = { track, ...(lowBars === undefined ? {} : { low_bars: lowBars }), ...(writer === undefined ? {} : { as: writer }) };
      const state = await act("open", body);
      if (state.error !== undefined) throw new Error(state.error);
      return feedOf(track, writer, state);
    },
    moved(cmd, { beat, loop: range, count = 1 } = {}) {
      sent += count;
      if (cmd === "play") transport.playing = true;
      else if (cmd === "stop" || cmd === "ended") transport.playing = false;
      else if (cmd === "seek") transport.beat = beat;
      else if (cmd === "loop") transport.loop = range ?? null;
      if (rust && !closed) ask({ op: "moved", cmd, beat, loop: loop(range) });
    },
    heard({ beat, playing, loop: range, cmds }) {
      // Told from before the page's last command: the feeds have moved on already.
      if (cmds < sent) return;
      transport = { playing, beat, loop: range };
      if (!rust || closed) return;
      ask({ op: "heard", playing, beat, loop: loop(range) });
      look();
    },
    restarted(count) {
      sent = count;
    },
    resend: () =>
      run(async () => {
        if (closed || !rust) return;
        for (const key of ask({ op: "opened" }).open) {
          const s = ask({ op: "sending", feed: key }).send;
          if (!s) continue;
          try {
            const got = await send(s);
            ask({ op: "sent", feed: key, heard: got.heard, silent: got.silent });
          } catch {
            // That Worker stopped too: the next one is sent them.
          }
        }
      }),
    close() {
      closed = true;
      relayed.clear();
      feeds.clear();
    },
  };
}
