// In short: the AudioWorklet that plays the engine's ring (WEB-7; the web engine note, decision 1).
// It runs no engine: on its thread, which flushes subnormals, it only copies each block of frames
// the engine's Worker wrote into the ring to its output, with `TypedArray.prototype.set`
// (ring.mjs). A block the ring doesn't hold, once it has first filled, is an underrun: silence,
// counted in the ring. A page that isn't cross-origin isolated gives it a MessagePort for its ring
// instead (WEB-10), through the node's own port, before it plays.
//
//   await context.audioWorklet.addModule(new URL("./worklet.mjs", import.meta.url));
//   new AudioWorkletNode(context, "m2-ring", { numberOfInputs: 0, outputChannelCount: [2],
//                                             processorOptions: { ring: sab } });
//   new AudioWorkletNode(context, "m2-ring", { …, processorOptions: { frames } })
//     then node.port.postMessage({ port }, [port]): the Worker's end of a MessageChannel
import { PortReader, Ring } from "./ring.mjs";

class Copy extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const { ring, frames } = options.processorOptions;
    this.ring = ring ? new Ring(ring) : null;
    if (!ring) this.port.onmessage = ({ data }) => (this.ring = new PortReader(data.port, frames));
  }

  process(_inputs, [out]) {
    if (!this.ring) {
      out[0].fill(0);
      out[1].fill(0);
      return true;
    }
    return this.ring.read(out[0], out[1]);
  }
}

registerProcessor("m2-ring", Copy);
