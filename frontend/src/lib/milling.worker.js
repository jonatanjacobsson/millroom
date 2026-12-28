import { run } from "./millingart.js";

let running = null;
onmessage = ({ data: { canvas, ...job } }) => {
  if (canvas) running = run(canvas, job);
  else running?.job(job);
};
