// In short: the types of @music2/web (index.mjs), written by hand (WEB-9 to WEB-13). A music2 song
// in a web page: open a song's web bundle, play, stop, seek, loop, set a knob, render, and hear
// what happened. Feeds (`song.feed`, `song.feeds`) are track `web-feeds`'.

/**
 * Open the song whose web bundle (what `m2 export <song> --web <folder>` writes) is at `url`, a
 * folder: https://, or http:// to this computer for testing. Rejects in words: a browser without
 * WebAssembly, Worker or AudioWorklet; an address, a manifest or a file the bundle check refuses.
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
   * reach it: it is the song as the bundle has it. */
  render(range?: { from?: number; seconds?: number }): Promise<Rendered>;
  on(event: "state", f: (s: State) => void): () => void;
  on(event: "fault", f: (f: Fault) => void): () => void;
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
