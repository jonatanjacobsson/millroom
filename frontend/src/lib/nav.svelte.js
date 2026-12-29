// The address holds the page and the open program: #series/87/3, #guide/series/87/3, #playbook/draft.
// #do/ready.zero/series/87/3 is the guide leading through the tasks of a flow, at one of them.
import { session } from "./session.svelte.js";

export const PAGES = [["", "Program"], ["guide", "Help"], ["playbook", "Checklist for this program"], ["agents", "Make a part with Claude"]];

// Links from the old app, #f1 to #f8.
const OLD = { f5: "agents", f7: "guide", f8: "playbook" };

// The tasks to go through in order, the screen to go back to and the one after the last task.
export const FLOWS = {
  ready: { tasks: ["on", "bit", "zero"], back: ["ready", "Gör maskinen klar", "Get the machine ready"], end: ["send", "Gå vidare och skicka", "Go on to send"] },
  start: { tasks: ["cut"], back: ["send", "Skicka", "Send"], end: ["follow", "Följ fräsningen", "Follow the cut"] },
  change: { tasks: ["bit", "zero"], back: ["follow", "Följ fräsningen", "Follow the cut"], end: ["follow", "Tillbaka till fräsningen", "Back to the cut"] },
  alarm: { tasks: ["alarm"], back: ["follow", "Följ fräsningen", "Follow the cut"], end: ["follow", "Tillbaka till fräsningen", "Back to the cut"] },
};

class Nav {
  page = $state(""); // "" is the program with its steps
  flow = $state(""); // one of FLOWS while the guide leads through it, "" for the list of all tasks
  task = $state(""); // the task it is at
  help(flow, task = FLOWS[flow].tasks[0]) {
    location.hash = this.href("do/" + flow + "." + task);
  }
  // The guide went on to another task: a reload comes back to it.
  moved(task) {
    this.task = task;
    history.replaceState(null, "", this.href("do/" + this.flow + "." + task));
  }
  // Returns the program key in the address, if any.
  read() {
    const hash = location.hash.slice(1), key = /^f[1-8]$/i.test(hash) ? (OLD[hash.toLowerCase()] ?? "") : hash, [first, ...rest] = key.split("/");
    const [flow, task] = first === "do" ? (rest.shift() ?? "").split(".") : [];
    this.flow = FLOWS[flow]?.tasks.includes(task) ? flow : "";
    this.task = this.flow && task;
    const page = first === "do" ? "guide" : PAGES.some(([id]) => id && id === first) ? first : "";
    this.page = page;
    return page ? rest.join("/") : key;
  }
  href(page, key = session.key) {
    return "#" + [page, key].filter(Boolean).join("/");
  }
}
export const nav = new Nav();
