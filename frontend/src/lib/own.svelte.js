// What the user has said about the machine (/api/machine). `installed` is true in the program one downloads, which
// knows nothing until the start guide has asked.
import { baseGeometry } from "$web/setupgeo.mjs";
import { api } from "./api.js";

class Own {
  setup = $state.raw(null);
  installed = $state(null); // null until the server has answered
  // Above the table. The workshop's own copy has it measured, in web/setup-geometry.json.
  plateHeight = $derived(this.setup ? this.setup.plate_height_mm : this.installed === false ? baseGeometry.plate.height : null);
  async load() {
    const { setup, installed } = await api("machine");
    this.setup = setup;
    this.installed = installed;
  }
}
export const own = new Own();
