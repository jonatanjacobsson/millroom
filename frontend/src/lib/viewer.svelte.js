// The 3D viewer as reactive state. Drawing and playback stay in web/machine.mjs, which both apps share.
import { connect, LAYERS } from "$web/viewhost.mjs";

class Viewer {
  ready = $state(false);
  loaded = $state(false); // a program is in the scene
  playing = $state(false);
  following = $state(false); // the machine sets the place, so the own playback is off
  time = $state(0);
  length = $state(0);
  view = $state("overview");
  layers = $state({ ...LAYERS });
  rate = $state(1);
  asked = $state(0); // times a place in the picture was asked for
  status = $state("");
  pose = $state("");
  footprint = $state("");
  tool = $state("");
  rotaryNote = $state.raw(null);
  motion = $state.raw(null);
  simulation = $state.raw(null);
  carving = $state(false); // the picture shows the wood at every place in the program
  bare = $state(false); // only the path is known, see web/machine.mjs
  #turned = false; // a part on the rotary unit, whose wood is cut along with the playback
  #path = false; // the path is shown in place of the wood, see #picture
  #own = false; // the user chose what to show for this program
  #seen = false; // from then on the view is the user's own choice
  #scene = null;
  #starting = null;

  // The canvas belongs to the viewer for the life of the page.
  start(canvas) {
    return (this.#starting ??= this.#start(canvas));
  }
  async #start(canvas) {
    connect({
      canvas,
      layers: { ...this.layers },
      emit: (name, value) => {
        this[name] = value;
        // Playback has left the start, or stopped by itself at the end.
        if (name === "carving" || (name === "time" && this.playing && value > 0 && !this.#path) || (name === "playing" && !value)) queueMicrotask(() => this.#picture());
      },
      lookWorker: () => new Worker(new URL("../../../web/look.worker.mjs", import.meta.url), { type: "module" }),
      finishWorker: () => new Worker(new URL("../../../web/finish.worker.mjs", import.meta.url), { type: "module" }),
    });
    this.#scene = await import("$web/machine.mjs");
    // Collisions of the program come from the backend check, as in the old app.
    this.#scene.useBackendCollisions(true);
    this.ready = true;
  }
  async show(result, motion, current) {
    await this.#starting;
    if (!current()) return;
    this.simulation = null;
    this.#wood();
    this.#own = false;
    this.#turned = !!result.report?.rotary;
    this.bare = !!result.bare;
    const chosen = this.view;
    this.#scene.preview(result, motion);
    this.loaded = true;
    // The part, not the whole machine. A turned part is only understood on its rotary unit.
    // The next program keeps the view: a new scene starts on the whole machine.
    if (result.bare) return this.#scene.setView("pathView");
    if (!result.report?.rotary) this.#scene.setView(this.#seen && chosen !== "compare" ? chosen : "pathView");
    this.#seen = true;
  }
  clear() {
    this.stop();
    this.#scene?.showMarker(null);
    this.loaded = false;
    this.simulation = this.motion = this.rotaryNote = null;
    this.status = this.pose = this.footprint = this.tool = "";
  }
  #act(run) {
    if (this.loaded) return run(this.#scene);
  }
  // The wood is cut along with the slider (web/cutting.mjs). Where that cannot be done, or not yet, it is known
  // only before and after the program, and would look uncut in between: there the path cut so far is shown in a
  // clear board instead.
  #picture() {
    if (!this.loaded || this.bare || this.following || this.#own || this.#turned) return;
    if (this.carving || !(this.time > 0 && this.time < this.length)) return this.#wood();
    if (this.#path) return;
    this.#path = true;
    // Wood that earlier programs took away is only in the model of what is left, so that stays.
    if (!this.simulation?.stock?.before?.length) this.#layer("showRemaining", false);
    this.#layer("showPath", true);
    this.#layer("showFuture", true);
  }
  #layer(id, on) {
    this.#scene.setLayer(id, on);
    this.layers = { ...this.layers, [id]: on };
  }
  #wood() {
    if (!this.#path) return;
    this.#path = false;
    this.#layer("showRemaining", true);
    this.#layer("showPath", false);
  }
  // Playback works on the machine and path views, not on the reference model.
  #leaveReference(scene) {
    if (this.view === "compare") scene.setView("overview");
  }
  play() {
    if (this.following) return;
    this.#act((scene) => {
      this.#leaveReference(scene);
      scene.play();
    });
  }
  stop() {
    this.#scene?.stop();
  }
  seek(n) {
    if (this.following) return;
    this.#act((scene) => {
      this.#leaveReference(scene);
      scene.seek(n);
      this.#picture();
    });
  }
  // The colour of a cutter's path. numbers: the cutters of the program in the order they come.
  cutterColor(numbers, n) {
    return "#" + (this.#scene?.cutterColor(numbers, n) ?? 0).toString(16).padStart(6, "0");
  }
  finished() {
    if (this.following || this.bare) return;
    this.#act((scene) => scene.finishedPart());
  }
  setFollowing(on) {
    this.stop();
    this.#wood();
    this.following = on;
    if (this.loaded || !on) this.#scene?.followLayers(on);
  }
  // Again for every program that comes on screen while following.
  followLayers() {
    this.#act((scene) => scene.followLayers(true, true));
  }
  follow(n) {
    this.#act((scene) => scene.follow(n));
  }
  setView(id) {
    this.#act((scene) => scene.setView(id));
  }
  setLayer(id, on) {
    this.#own = true;
    this.layers[id] = on;
    this.#scene?.setLayer(id, on);
  }
  setRate(value) {
    this.rate = value;
    this.#scene?.setRate(value);
  }
  mark(point, label) {
    this.#act((scene) => scene.showMarker(point, label));
  }
}
export const viewer = new Viewer();
