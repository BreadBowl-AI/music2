// In short: the ring between the engine's Worker and the AudioWorklet (WEB-7; the web engine
// note, decision 1 and track `web-chrome`). One SharedArrayBuffer: four counts, then the frames,
// planar (every left, then every right). The Worker writes the song's frames in; the worklet
// copies them out to the speakers, a block at a time. Frames move only by
// `TypedArray.prototype.set`, never a sample at a time: on the worklet's thread, which flushes
// subnormals, a JavaScript read of one is 0. The counts move by `Atomics`.
//
//   const sab = ring(frames)        a ring of `frames` frames (a power of two, 256 or more)
//   const r = new Ring(sab)         the same ring, on either side
//   r.room()                        frames the writer may write now
//   r.write(left, right)            the writer: Float32Arrays of the same length, at most room()
//   r.read(left, right) → boolean   the reader: fills a block (each array's length) from the ring,
//                                   or silence; false once the ring is stopped
//   r.stop()                        either side: the reader plays silence, the writer stops
//   r.counts()                      { written, read, underruns, filled, stopped }
//
// The ring fills before it plays: until it has first held `frames` frames, the reader plays
// silence and counts nothing. After, a block it needs and the ring doesn't hold is an underrun:
// silence, counted.

/** The frames of a block of the Web Audio API (a render quantum). */
export const BLOCK = 128;
/** The counts, as Int32Array indices: frames written, frames read (each wrapping at 2^32),
 * underruns, and the ring's state. */
export const WRITTEN = 0;
export const READ = 1;
export const UNDERRUNS = 2;
export const STATE = 3;
const FILLING = 0;
const PLAYING = 1;
const STOPPED = 2;
const HEAD = 16;

/** A new ring of `frames` frames. */
export function ring(frames) {
  if (!(frames >= 256 && (frames & (frames - 1)) === 0)) throw new Error(`a ring holds a power of two frames, 256 or more, not ${frames}`);
  return new SharedArrayBuffer(HEAD + 8 * frames);
}

export class Ring {
  constructor(sab) {
    this.counts32 = new Int32Array(sab, 0, 4);
    this.frames = (sab.byteLength - HEAD) / 8;
    this.left = new Float32Array(sab, HEAD, this.frames);
    this.right = new Float32Array(sab, HEAD + 4 * this.frames, this.frames);
  }

  /** Frames the ring holds now. */
  held() {
    return (Atomics.load(this.counts32, WRITTEN) - Atomics.load(this.counts32, READ)) >>> 0;
  }

  room() {
    return this.frames - this.held();
  }

  write(left, right) {
    const c = this.counts32;
    const n = left.length;
    const w = Atomics.load(c, WRITTEN);
    put(this.left, left, w >>> 0, this.frames);
    put(this.right, right, w >>> 0, this.frames);
    Atomics.store(c, WRITTEN, (w + n) | 0);
    if (Atomics.load(c, STATE) === FILLING && this.room() === 0) Atomics.compareExchange(c, STATE, FILLING, PLAYING);
  }

  read(left, right) {
    const c = this.counts32;
    const state = Atomics.load(c, STATE);
    const n = left.length;
    if (state !== PLAYING || this.held() < n) {
      left.fill(0);
      right.fill(0);
      if (state === PLAYING) Atomics.add(c, UNDERRUNS, 1);
      return state !== STOPPED;
    }
    const r = Atomics.load(c, READ);
    take(left, this.left, r >>> 0, this.frames);
    take(right, this.right, r >>> 0, this.frames);
    Atomics.store(c, READ, (r + n) | 0);
    Atomics.notify(c, READ);
    return true;
  }

  stop() {
    Atomics.store(this.counts32, STATE, STOPPED);
    Atomics.notify(this.counts32, READ);
  }

  counts() {
    const c = this.counts32;
    const state = Atomics.load(c, STATE);
    return {
      written: Atomics.load(c, WRITTEN) >>> 0,
      read: Atomics.load(c, READ) >>> 0,
      underruns: Atomics.load(c, UNDERRUNS),
      filled: state !== FILLING,
      stopped: state === STOPPED,
    };
  }
}

/** `from` into the ring `to` at count `at`: one or two copies, as it wraps. */
function put(to, from, at, frames) {
  const i = at % frames;
  const first = Math.min(from.length, frames - i);
  to.set(first === from.length ? from : from.subarray(0, first), i);
  if (first < from.length) to.set(from.subarray(first), 0);
}

/** The ring `from`'s frames at count `at` into `to`: one or two copies, as it wraps. */
function take(to, from, at, frames) {
  const i = at % frames;
  const first = Math.min(to.length, frames - i);
  to.set(from.subarray(i, i + first), 0);
  if (first < to.length) to.set(from.subarray(0, to.length - first), first);
}
