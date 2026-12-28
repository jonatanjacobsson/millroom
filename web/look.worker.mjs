// Builds crease normals and feature edges off the main thread for large meshes.
import { creaseArrays, featureEdges, stairSteps } from "./look.mjs";

self.onmessage = ({ data }) => {
  const { id, positions, indices, angle, edgeAngle, maxRatio, stairs, mode, lines = true } = data;
  try {
    if (mode === "edges") {
      const edges = featureEdges(positions, indices, edgeAngle ?? angle, maxRatio ?? Infinity);
      self.postMessage({ id, edges }, [edges.buffer]);
      return;
    }
    const crease = creaseArrays(positions, indices, angle, stairs ? stairSteps(positions, indices) : null);
    const edges = lines ? featureEdges(positions, indices, edgeAngle ?? angle, maxRatio ?? Infinity) : null;
    self.postMessage({ id, positions: crease.positions, normals: crease.normals, edges },
      [crease.positions.buffer, crease.normals.buffer, ...(edges ? [edges.buffer] : [])]);
  } catch (error) {
    self.postMessage({ id, error: error.message });
  }
};
