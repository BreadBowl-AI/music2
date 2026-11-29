// In short: the types of @music2/web (index.mjs), written by hand (WEB-9 to WEB-15). A music2 song
// in a web page: open a song's web bundle, play, stop, seek, loop, set a knob, render, and hear
// what happened; and feeds, an agent playing a track live (`song.feed`, `song.feeds`).

/**
 * Open the song whose web bundle (what `m2 export <song> --web <folder>` writes) is at `url`, a
 * folder: https://, or http:// to this computer for testing. Rejects in words: a browser without
 * WebAssembly, Worker or AudioWorklet; an address, a manifest or a file the bundle check refuses;
 * a stranger's pack (not std's or music2's own) on a page that isn't cross-origin isolated, which
 * can't stop its code (WEB-4); a stranger's sound too slow to get ready (WEB-15).
 */
export function open(url: string, options?: OpenOptions): Promise<Song>;

export interface OpenOptions {
  /** "sha256-…" of m2web.json, as `m2 export --web` prints it. */
  integrity?: string;
  /** The most bytes the whole bundle may be, as decoded: 256,000,000 unless given. */
  maxBytes?: number;
  /** Keep the files in Cache Storage, by hash: true unless given. */
  cache?: boolean;
  /** The page's own AudioContext, at the song's rate. Without it, play() makes one. */
  context?: AudioContext;
  /** Stops the downloads: open rejects with "Opening the song was stopped." */
  signal?: AbortSignal;
  /** The bytes fetched so far, of all the bundle's. */
  progress?: (done: number, total: number) => void;
}

export interface Song {
  readonly name: string;
  /** Hz: an AudioContext given to open must run at this rate. */
  readonly sampleRate: number;
  /** To the last clip's end, as `m2 render` counts it. */
  readonly seconds: number;
  readonly tracks: Track[];
  /** What `set` takes. A control's `value` is the one set last. */
  readonly controls: Control[];
  /** Start playing, from where the song is (from beat 0 after it ended). Call it from a click or a
   * key press: the browser starts sound only then, and play() refuses in words otherwise. */
  play(): Promise<void>;
  stop(): void;
  /** Go to `beat` (quarter notes from the start), playing or not. */
  seek(beat: number): void;
  /** Loop from `start` to `end`, in beats; null for none. */
  loop(range: { start: number; end: number } | null): void;
  /** Change a control (a number the song plays, in its unit), heard at the next block. Throws in
   * words for a setting, an id the song hasn't, or a value that isn't a number. */
  set(control: string, value: number): void;
  /** The file `m2 render` writes: the whole song, or `seconds` from `from` seconds. A set doesn't
   * reach it: it is the song as the bundle has it. Rejects in ABI-7's words when a stranger's sound
   * takes too long (5 s), and the song plays on (WEB-15). */
  render(range?: { from?: number; seconds?: number }): Promise<Rendered>;
  on(event: "state", f: (s: State) => void): () => void;
  /** Each sound that stopped while the song plays; and each sound of a stranger's pack the page
   * stopped as it took too long (WEB-15: the song goes on from where it was, without that sound,
   * in a new engine Worker), once, "sound.too-slow". */
  on(event: "fault", f: (f: Fault) => void): () => void;
  /** Open a feed on `track`'s notes lane (WEB-14): notes written ahead of the playhead, played as
   * the app plays a feed. `lowBars` is its low mark (4 unless given); `writer` the name its state
   * gives, sent as `as` with each put. Rejects in feed/1's words. */
  feed(track: string, options?: { lowBars?: number; writer?: string }): Promise<Feed>;
  /** feed/1 for a relay (WEB-14): the page passes its agent's messages in, and the events out. */
  readonly feeds: Relay;
  /** Stop, and let the engine go. Each call after it is refused: "This song is closed." */
  close(): Promise<void>;
}

export interface Track {
  key: string;
  label: string;
  lanes: { key: string; kind: string }[];
  /** The notes lane a feed opens on, when it isn't told one; null for none. */
  feed: string | null;
}

export interface Control {
  /** "tracks/bass.ts#3/0": the file, the call, the argument. */
  id: string;
  label: string | null;
  unit: string | null;
  value: number;
  /** What a knob shows: a hint, not a limit. */
  range: [number, number] | null;
  log: boolean;
  default: number | null;
}

export interface State {
  /** What it tells: a command the engine applied, the song's end, or where it is heard (every
   * 100 ms of song while it plays). */
  why: "play" | "stop" | "seek" | "loop" | "ended" | "time";
  playing: boolean;
  /** The song's beat (quarter notes from the start), its bar (1 the first) and its seconds. */
  beat: number;
  bar: number;
  seconds: number;
  loop: { start: number; end: number } | null;
  /** Blocks the speakers wanted and the engine hadn't made yet, since the first play(). */
  underruns: number;
  /** Cross-origin isolated (a SharedArrayBuffer ring), or a MessagePort. */
  isolated: boolean;
}

export interface Fault {
  /** A code of music2's diagnostics table: "sound.stopped", "sound.too-slow", "asset.unreadable"… */
  code: string;
  words: string;
}

export interface Rendered {
  /** The file's samples, from -1 to 1, a channel each. */
  left: Float32Array;
  right: Float32Array;
  /** The file: a 24-bit stereo WAV. */
  wav(): Blob;
}

/** A note of a feed, as a lane file writes it: `start` in song beats. */
export interface Note {
  /** 0 to 127 (60 is middle C), or a name: "A1", "C#4". played() gives numbers. */
  pitch: number | string;
  start: number;
  /** In beats, above 0. */
  length: number;
  /** 0 to 1: 0.8 unless given. */
  velocity?: number;
}

/** A feed's state, as feed/1 says it (docs/guide/feed-protocol.md): the app's fields. */
export interface FeedState {
  t: "feed";
  feed: string;
  track: string;
  lane: string;
  writer: string | null;
  /** open, closed, low, empty or jump; absent from status() and the state told every quarter
   * second while playing. */
  why?: "open" | "closed" | "low" | "empty" | "jump";
  playing: boolean;
  playhead: number;
  lock: number;
  written_to: number;
  buffer: { beats: number; bars: number; seconds: number };
  low_bars: number;
  low_mark: { beats: number; bars: number };
  notes: number;
  empties: number;
  late: number;
  heard: boolean;
  silent?: string;
}

/** A put's answer, as feed/1 says it. */
export interface PutAnswer {
  ok: true;
  taken: number;
  late: number;
  lock: number;
  written_to: number;
  playhead: number;
  heard: boolean;
}

/** One feed, opened by the page (WEB-14). Each call refuses as the relay does, rejecting with
 * feed/1's words. */
export interface Feed {
  readonly track: string;
  /** The notes from beat `from` to before `to` are these (FEED-4). */
  put(from: number, to: number, notes?: Note[]): Promise<PutAnswer>;
  /** Its state now; once closed, the state it closed with. */
  status(): FeedState;
  /** `f` hears each state told with that `why`, or every state told ("state"). */
  on(why: "low" | "empty" | "jump" | "closed" | "state", f: (s: FeedState) => void): () => void;
  /** What played on it, as Keep would keep it in the app (FEED-7), for the page to keep. */
  played(): Note[];
  close(): Promise<FeedState>;
}

/** feed/1 for a relay (WEB-14): a message in, the answer the app would give out. */
export interface Relay {
  /** `act` with feed/1's body, without the app's `session`: feed/1's answer, a refusal as
   * `{ error }` in feed/1's words. Never rejects. */
  handle(act: "open" | "put" | "status" | "close", body: object): Promise<object>;
  /** `f` hears each feed's state as it is told, `{ "t": "feed", … }`. */
  on(f: (event: FeedState) => void): () => void;
}
