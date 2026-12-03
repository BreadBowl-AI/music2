// The writer (the camera note's §4, C6): the camera keeps fractions of a pixel, a scroll box keeps
// whole ones (WebKit's `scrollLeft` is a `long`). So the writer rounds, remembers what it wrote, and
// compares the box only with that: a slow swipe never loses its fractions, and a move the browser
// made to the box itself (more than 1 px from what was written) is told apart and taken in. Where the
// view has room before its content (`beyond`, a canvas), the box is scrolled that much further on
// than the camera says: the writer adds it as it writes, and takes it off as it reads.

import type { Camera } from "./math";

/** What the writer needs of a scroll box: an element, or the `camera` suite's box that keeps whole pixels. */
export interface ScrollBox {
  scrollLeft: number;
  scrollTop: number;
  readonly scrollWidth: number;
  readonly scrollHeight: number;
  readonly clientWidth: number;
  readonly clientHeight: number;
}

/** How far the box may be from what was written before the move is the browser's. */
const SLACK = 1;

const NONE = { x: 0, y: 0 };

export class Writer {
  /** What the box held after the last write, as the camera says it. */
  written: { x: number; y: number };
  /** The room before the content as it was then: one changed since moves the box under the camera. */
  private wroteBeyond: { x: number; y: number };

  constructor(
    readonly box: ScrollBox,
    /** The view's room before its content, in whole px. */
    readonly beyond: () => { x: number; y: number } = () => NONE,
  ) {
    this.written = this.at();
    this.wroteBeyond = this.beyond();
  }

  /** Where the box is scrolled, as the camera says it. */
  at(): { x: number; y: number } {
    const b = this.beyond();
    return { x: this.box.scrollLeft - b.x, y: this.box.scrollTop - b.y };
  }

  /** How far the box can go each way, as the camera says it: from `least` to `most`. */
  edges(): { least: { x: number; y: number }; most: { x: number; y: number } } {
    const b = this.beyond(), box = this.box;
    return { least: { x: -b.x, y: -b.y }, most: { x: Math.max(0, box.scrollWidth - box.clientWidth) - b.x, y: Math.max(0, box.scrollHeight - box.clientHeight) - b.y } };
  }

  /** The box's position if the browser moved it since the last write (Tab, a key, a scrollbar, a click), else null. */
  theirs(): { x: number; y: number } | null {
    const { x, y } = this.at();
    if (Math.abs(x - this.written.x) <= SLACK && Math.abs(y - this.written.y) <= SLACK) return null;
    this.written = { x, y };
    return { x, y };
  }

  /** Take the box as it is now as written: its move was no one's (a zoom's drawing clamped it). */
  settle() {
    this.written = this.at();
    this.wroteBeyond = this.beyond();
  }

  /**
   * Write `c` in whole pixels, if it moved from what was written; what the box held is remembered.
   * Returns the camera as the box can show it: stopped at the box's edges (VIEW-6), its fractions
   * kept wherever it wasn't.
   */
  write(c: Camera): Camera {
    const b = this.box, by = this.beyond(), e = this.edges();
    const x = Math.min(Math.max(e.least.x, c.x), e.most.x);
    const y = Math.min(Math.max(e.least.y, c.y), e.most.y);
    const rx = Math.round(x), ry = Math.round(y);
    // A room before the content that changed moved the box's content: written again whatever it held.
    const moved = { x: by.x !== this.wroteBeyond.x, y: by.y !== this.wroteBeyond.y };
    if (moved.x || rx !== Math.round(this.written.x)) b.scrollLeft = rx + by.x;
    if (moved.y || ry !== Math.round(this.written.y)) b.scrollTop = ry + by.y;
    this.written = this.at();
    this.wroteBeyond = by;
    return x === c.x && y === c.y ? c : { ...c, x, y };
  }
}
