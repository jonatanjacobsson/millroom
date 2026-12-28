// Dark unless light was chosen in this browser. The colours are the variables in app.css.
const KEY = "millroom.theme";
class Theme {
  light = $state(false);
  constructor() {
    try {
      this.#show(localStorage.getItem(KEY) === "light");
    } catch {
      /* No storage: dark. */
    }
  }
  #show(light) {
    this.light = light;
    if (light) document.documentElement.dataset.theme = "light";
    else delete document.documentElement.dataset.theme;
  }
  set(light) {
    this.#show(light);
    try {
      localStorage.setItem(KEY, light ? "light" : "dark");
    } catch {
      /* The choice lasts until the page is closed. */
    }
  }
}
export const theme = new Theme();
