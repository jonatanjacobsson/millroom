import { simulateStock } from "./stock.mjs";

self.onmessage = async (event) => {
  try {
    const result = await simulateStock({
      ...event.data,
      onProgress: (progress) => self.postMessage({ type: "progress", progress }),
    });
    const checkpoints = result.checkpoints.map(({ t, volume, mesh }) => ({
      t,
      volume,
      mesh,
    }));
    const transfer = [result.mesh.positions.buffer, result.mesh.indices.buffer];
    for (const item of checkpoints) {
      transfer.push(item.mesh.positions.buffer, item.mesh.indices.buffer);
    }
    self.postMessage(
      {
        type: "done",
        result: {
          fieldKind: result.fieldKind,
          kernel: result.kernel,
          resolution: result.resolution,
          stock: result.stock,
          rotary: result.rotary,
          initialVolume: result.initialVolume,
          initialFieldVolume: result.initialFieldVolume,
          remainingVolume: result.remainingVolume,
          removedVolume: result.removedVolume,
          mesh: result.mesh,
          checkpoints,
          limitations: result.limitations,
        },
      },
      transfer,
    );
  } catch (error) {
    self.postMessage({ type: "error", error: String(error?.message || error) });
  }
};
