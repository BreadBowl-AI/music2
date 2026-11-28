// In short: the AudioWorklet that plays the engine's ring (WEB-7; the web engine note, decision 1).
// It runs no engine: on its thread, which flushes subnormals, it only copies each block of frames
// the engine's Worker wrote into the ring to its output, with `TypedArray.prototype.set`
// (ring.mjs). A block the ring doesn't hold, once it has first filled, is an underrun: silence,
// counted in the ring.
//
//   await context.audioWorklet.addModule(new URL("./worklet.mjs", import.meta.url));
//   new AudioWorkletNode(context, "m2-ring", { numberOfInputs: 0, outputChannelCount: [2],
//                                             processorOptions: { ring: sab } });
import { Ring } from "./ring.mjs";

class Copy extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.ring = new Ring(options.processorOptions.ring);
  }

  process(_inputs, [out]) {
    return this.ring.read(out[0], out[1]);
  }
}

registerProcessor("m2-ring", Copy);
