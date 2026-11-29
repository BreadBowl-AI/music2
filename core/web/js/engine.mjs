// In short: the page's side of music2's web engine (the web engine note, decision 2: glue written
// by hand, no wasm-bindgen). It loads the engine module (`m2_web.wasm`, core/web), and is the
// kernel host the engine's runtime calls (`m2_runtime::host::web`): each kernel module is
// compiled and instantiated with this JavaScript engine's own `WebAssembly`, its exports called,
// and bytes copied between its memory and the engine's. No Node or DOM call: it runs in Node, a
// page or a Worker. Not on an AudioWorklet's thread, which flushes subnormals (decision 1).
//
//   const engine = await load(bytes, { mark })  the engine module's bytes; `mark`, a
//                                            SharedArrayBuffer of MARK.BYTES the page's watchdog
//                                            looks at (WEB-15), or none: then no stranger's module
//                                            runs (WEB-4)
//   engine.strangers()                       whether a stranger's module was instantiated: one
//                                            the watchdog must watch
//   engine.reads()                           { format, ir, abi }: the bundle format, IR version
//                                            and kernel ABI it reads (WEB-8)
//   engine.give(path, bytes)                 a file of a bundle, by its path ("/song/ir.json")
//   engine.forget()                          every file given, and the song
//   const song = engine.open(root)           the bundle whose files are under `root`
//   const wav = song.render({ from, seconds }) a WAV's bytes: from `from` s (0), for `seconds`
//                                            (the whole song, as `m2 render` ends it, without)
//   const stream = song.play({ from })       the song from `from` s (0), as a player plays it
//   const [left, right] = stream.next(frames) its next frames, Float32Arrays over the engine's
//                                            memory: copy them out before the engine's next call.
//                                            The offline render's bits (RENDER-33, WEB-7), the
//                                            song going on into silence past its end
//   const live = song.live(leftOut)          the song as the app plays it, by its live engine,
//                                            stopped at its start (WEB-11):
//     live.cmd(kind, a, b)                   a transport command at the next block line: 0 play,
//                                            1 stop, 2 seek to beat a, 3 loop from beat a to b,
//                                            4 no loop
//     live.set(origin, value)                a control's cells, by its IR origin (WEB-13)
//     live.step()                            the next block: { left, right } (128 frames each,
//                                            over the engine's memory: copy them out), line and
//                                            heard (transport frames), playing, ended, loop
//     live.at(frame)                         { beat, bar, seconds } of a song frame
//     live.latency()                         how late it plays, in frames (RENDER-19's L): a
//                                            block's frames are the song L frames before its line
//     live.faults()                          the sounds that stopped: [{ code, words }]
//     live.feed(feed, lane, notes)           a feed's notes (a Float64Array, four numbers a note:
//                                            pitch, start, length, velocity) as the lane's feed
//                                            half from the next block line: { heard, silent }
//                                            (each box, a node, of `leftOut` left out: WEB-15)
//   song.slow(node, doing)                   the words of a call the watchdog stopped (WEB-15)
//   song.forFeeds()                          what a page's feeds need of the song (WEB-14)
//   const feeds = engine.feeds(info)         the song's feeds, in an instance on the page's
//                                            thread (WEB-14; feeds.mjs): feeds.ask(req, at),
//                                            feeds.sending()
//
// A failure throws an Error in the engine's words. Bytes move only by TypedArray copies
// (`Uint8Array.prototype.set`), never a float at a time (decision 1's reason).
//
// The mark (WEB-15), an Int32Array over its SharedArrayBuffer, a Float64Array over its end: before
// each call into a stranger's module (and its instantiation, whose start function runs), CALLS is
// counted and BOX (the box's node + 1, or -1 for a call that is no box's) and LIMIT (ms) written;
// after it BOX is 0. std's and music2's own modules' calls write nothing. The Worker writes the
// rest: DOING (what it does: OPEN, RENDER, PLAY), and after each block PLAYING, TAKEN (the page's
// transport commands it has applied) and the BEAT the transport is at.

/** The mark's places: Int32 indices, and BEAT a Float64 one. */
export const MARK = { CALLS: 0, BOX: 1, LIMIT: 2, DOING: 3, PLAYING: 4, TAKEN: 5, BEAT: 3, BYTES: 32 };
/** What the Worker does, as DOING says it (and the engine's `m2_slow` reads it, less one). */
export const DOING = { IDLE: 0, OPEN: 1, RENDER: 2, PLAY: 3 };

const PAGE = 65536;
const utf8 = new TextEncoder();
const text = new TextDecoder();

/** The engine: its module instantiated, with the imports its kernel host needs. */
export async function load(bytes, { mark = null } = {}) {
  const marks = mark ? new Int32Array(mark, 0, 6) : null;
  let strangers = false;
  /** A stranger's call starts (WEB-15): its box and its limit, where the watchdog looks. */
  const enter = (node, limit) => {
    strangers = true;
    if (!marks) return;
    Atomics.store(marks, MARK.BOX, node < 0 ? -1 : node + 1);
    Atomics.store(marks, MARK.LIMIT, limit);
    Atomics.add(marks, MARK.CALLS, 1);
  };
  const leave = () => marks && Atomics.store(marks, MARK.BOX, 0);
  /** Compiled kernel modules and their instances, by the numbers the engine knows them by. */
  const modules = [];
  const kernels = [];
  /** The words of the last import that failed, for the engine's `error`. */
  let said = "";
  let engine;
  /** A view of the engine's memory, made again once its memory has grown. */
  let bytesView = new Uint8Array(0);
  let wordsView = new Uint32Array(0);
  const mine = () => {
    if (bytesView.buffer !== engine.memory.buffer) {
      bytesView = new Uint8Array(engine.memory.buffer);
      wordsView = new Uint32Array(engine.memory.buffer);
    }
    return bytesView;
  };
  /** A kernel's memory as bytes, made again once it has grown. */
  const theirs = (k) => {
    if (k.view.buffer !== k.memory.buffer) k.view = new Uint8Array(k.memory.buffer);
    return k.view;
  };
  const failed = (e) => {
    said = e instanceof Error ? e.message : String(e);
    return -1;
  };
  const free = (at) => {
    const i = at.indexOf(null);
    return i < 0 ? at.length : i;
  };

  const m2host = {
    compile(ptr, len) {
      try {
        const m = new WebAssembly.Module(mine().subarray(ptr, ptr + len));
        const i = free(modules);
        modules[i] = m;
        return i;
      } catch (e) {
        return failed(e);
      }
    },
    instantiate(module, node, limit) {
      if (limit > 0) enter(node, limit);
      try {
        const k = { instance: null, memory: null, view: new Uint8Array(0), exports: [] };
        // The one import a kernel may have (ABI-2): the engine reads the asset, into its scratch,
        // and that is copied to `dst` in the kernel's memory.
        const asset_read = (handle, channel, frame, dst, frames) => {
          const got = engine.m2_asset_read(handle, channel, frame, dst, frames, k.memory.buffer.byteLength / PAGE);
          if (got < 0) throw new Error("m2.asset_read failed");
          const at = engine.m2_scratch();
          theirs(k).set(mine().subarray(at, at + 4 * frames), dst);
          return got;
        };
        k.instance = new WebAssembly.Instance(modules[module], { m2: { asset_read } });
        k.memory = k.instance.exports.memory;
        const i = free(kernels);
        kernels[i] = k;
        return i;
      } catch (e) {
        // Each sandbox is a memory, and a browser holds only so many: Chrome 133 about 125 in a
        // tab, each reserving 8 GiB of address space (the web engine note, track `web-chrome`).
        // A plan holds one a package (RENDER-32, the note web-sandboxes.md), so this is rare.
        if (e instanceof RangeError && /out of memory/i.test(e.message)) {
          const held = kernels.filter(Boolean).length;
          return failed(new Error(`the browser makes no more WebAssembly memories, and each sandbox of kernels needs one: the page holds ${held} already, one for each package a song plays (a Chrome tab holds about 125)`));
        }
        return failed(e);
      } finally {
        if (limit > 0) leave();
      }
    },
    export(instance, ptr, len) {
      const k = kernels[instance];
      const name = text.decode(mine().subarray(ptr, ptr + len));
      const f = k.instance.exports[name];
      if (typeof f !== "function") return failed(new Error(`no export \`${name}\``));
      k.exports.push(f);
      return k.exports.length - 1;
    },
    call(instance, f, a, b, c, d, out, node, limit) {
      const k = kernels[instance];
      if (limit > 0) enter(node, limit);
      try {
        const got = k.exports[f](a, b, c, d);
        mine();
        wordsView[out >>> 2] = got ?? 0;
        wordsView[(out >>> 2) + 1] = k.memory.buffer.byteLength / PAGE;
        return 0;
      } catch (e) {
        return failed(e);
      } finally {
        if (limit > 0) leave();
      }
    },
    size(instance) {
      return kernels[instance].memory.buffer.byteLength / PAGE;
    },
    write(instance, at, ptr, len) {
      theirs(kernels[instance]).set(mine().subarray(ptr, ptr + len), at);
    },
    read(instance, at, ptr, len) {
      mine().set(theirs(kernels[instance]).subarray(at, at + len), ptr);
    },
    drop_module(module) {
      modules[module] = null;
    },
    drop_instance(instance) {
      kernels[instance] = null;
    },
    error(ptr, cap) {
      const b = utf8.encode(said);
      mine().set(b.subarray(0, Math.min(cap, b.length)), ptr);
      return b.length;
    },
    panic(ptr, len) {
      throw new Error(`the engine panicked: ${text.decode(mine().subarray(ptr, ptr + len))}`);
    },
  };

  ({ instance: { exports: engine } } = await WebAssembly.instantiate(bytes, { m2host }));

  /** A buffer of the engine's, holding `b`: its address. The engine takes it, or frees it. */
  const put = (b) => {
    const at = engine.m2_alloc(b.length);
    mine().set(b, at);
    return at;
  };
  /** What the engine's last open or render gave: a copy of its bytes. */
  const given = () => {
    const at = engine.m2_out();
    return mine().slice(at, at + engine.m2_out_len());
  };
  const check = (status) => {
    if (status !== 0) throw new Error(text.decode(given()));
  };

  engine.m2_watch(marks ? 1 : 0);

  return {
    strangers: () => strangers,
    reads() {
      const [format, ir, abi] = new Uint32Array(engine.memory.buffer, engine.m2_reads(), 3);
      return { format, ir, abi };
    },
    give(path, bytes) {
      const p = utf8.encode(path);
      const pAt = put(p);
      const bAt = put(bytes);
      engine.m2_give(pAt, p.length, bAt, bytes.length);
    },
    forget() {
      engine.m2_forget();
    },
    open(root) {
      const r = utf8.encode(root);
      check(engine.m2_open(put(r), r.length));
      return {
        render({ from = 0, seconds } = {}) {
          check(engine.m2_render(from, seconds ?? -1));
          return given();
        },
        /** The words of the call the watchdog stopped into box `node` (-1 for none) while the
         * Worker was `doing` it (DOING's), in ABI-7's words (WEB-15). */
        slow(node, doing) {
          check(engine.m2_slow(node, doing - 1));
          return text.decode(given());
        },
        forFeeds() {
          check(engine.m2_feed_song());
          return JSON.parse(text.decode(given()));
        },
        /** The song as the app plays it, each box (a node) of `leftOut` left out (WEB-15). */
        live(leftOut = []) {
          const nodes = new Uint32Array(leftOut);
          check(engine.m2_live(put(new Uint8Array(nodes.buffer)), nodes.length));
          return {
            cmd(kind, a = 0, b = 0) {
              check(engine.m2_cmd(kind, a, b));
            },
            set(origin, value) {
              const o = utf8.encode(JSON.stringify(origin));
              check(engine.m2_set(put(o), o.length, value));
            },
            step() {
              check(engine.m2_step());
              const memory = engine.memory.buffer;
              const at = engine.m2_played();
              const [line, heard, playing, ended, start, end] = new Float64Array(memory, engine.m2_stepped(), 6);
              return {
                left: new Float32Array(memory, at, 128),
                right: new Float32Array(memory, at + 4 * 128, 128),
                line,
                heard,
                playing: playing === 1,
                ended: ended === 1,
                loop: Number.isNaN(start) ? null : { start, end },
              };
            },
            at(frame) {
              const [beat, bar, seconds] = new Float64Array(engine.memory.buffer, engine.m2_at(frame), 3);
              return { beat, bar, seconds };
            },
            latency() {
              return engine.m2_latency();
            },
            faults() {
              return engine.m2_faults() ? JSON.parse(text.decode(given())) : [];
            },
            feed(feed, lane, notes) {
              const m = utf8.encode(JSON.stringify({ feed, lane }));
              const b = new Uint8Array(notes.buffer, notes.byteOffset, notes.byteLength);
              check(engine.m2_feed(put(m), m.length, put(b), b.length));
              return JSON.parse(text.decode(given()));
            },
          };
        },
        play({ from = 0 } = {}) {
          check(engine.m2_play(from));
          return {
            next(frames) {
              check(engine.m2_next(frames));
              const at = engine.m2_played();
              const memory = engine.memory.buffer;
              return [new Float32Array(memory, at, frames), new Float32Array(memory, at + 4 * frames, frames)];
            },
          };
        },
      };
    },
    /** The song's feeds, in this instance (WEB-14; on the page's thread): `info` is what they
     * need of the song. `ask(req, at)` one request, at `at` ms on the page's clock: its answer;
     * `sending()` the notes of the last send, four numbers a note. */
    feeds(info) {
      const ask = (req, at) => {
        const b = utf8.encode(JSON.stringify(req));
        check(engine.m2_feeds(put(b), b.length, at));
        return JSON.parse(text.decode(given()));
      };
      ask({ ...info, op: "new" }, 0);
      return {
        ask,
        sending() {
          mine();
          return new Float64Array(engine.memory.buffer, engine.m2_feeds_sending(), engine.m2_feeds_sending_len()).slice();
        },
      };
    },
    /** How many kernel modules and instances the page holds now (tests). */
    held() {
      return { modules: modules.filter(Boolean).length, kernels: kernels.filter(Boolean).length };
    },
  };
}
