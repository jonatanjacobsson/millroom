// Cuts the finished part off the main thread. One worker for one program: it is stopped when another is opened.
import { boardBefore, finishPart } from "./finish.mjs";

self.onmessage = ({ data }) => {
  try {
    if (data.earlier?.length) {
      const before = boardBefore(data);
      if (!before) return self.postMessage({ part: null });
      self.postMessage({ before }, [before.top.buffer, before.under.buffer]);
    }
    const part = finishPart(data);
    self.postMessage({ part }, part ? [part.positions.buffer, part.normals.buffer, part.indices.buffer] : []);
  } catch (error) {
    self.postMessage({ error: error.message });
  }
};
