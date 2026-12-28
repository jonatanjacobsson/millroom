// The page around the 3D viewer. machine.mjs draws and plays; it never looks up page elements itself.
// A page calls connect() once, before machine.mjs is imported, with the canvas and an emit function.
//
// emit(name, value):
//   status, pose, footprint, tool   text to show
//   playing                         true or false
//   time, length                    playback position and end, in moves
//   view                            the current view id ("compare" is the reference machine)
//   layers                          a copy of all layer switches after a change
//   carving                         whether the wood is drawn as it is at every place, not only before and after
//   rotaryNote                      null, or {conflict, notice, jaws, inRange, grip, measure}
//   motion                          {point, m, t, playing, jog} for every drawn position
//   simulation                      {findings, limitations, stock} when stock and scan are done
export const LAYERS = Object.freeze({
  showMachine: true,
  showStock: true,
  showEdges: true,
  showRemaining: true,
  showFixtures: true,
  showPath: false,
  showRapids: true,
  showFuture: true,
});
export const VIEWS = ["overview", "detail", "pathView", "topView", "sideView"];
export const host = {
  canvas: null,
  layers: {},
  emit() {},
  // A bundled app replaces these with its own worker files.
  lookWorker: () => new Worker("/look.worker.mjs", { type: "module" }),
  finishWorker: () => new Worker("/finish.worker.mjs", { type: "module" }),
};
export function connect({ canvas, layers = {}, emit, lookWorker = host.lookWorker, finishWorker = host.finishWorker }) {
  if (host.canvas && host.canvas !== canvas) throw Error("The 3D viewer already has a canvas");
  Object.assign(host, { canvas, layers, emit, lookWorker, finishWorker });
}
