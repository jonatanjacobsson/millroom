<script>
  import { blankState } from "$web/draft.mjs";
  import { draft } from "../lib/draft.svelte.js";
  import { nav } from "../lib/nav.svelte.js";
  import { session } from "../lib/session.svelte.js";
  import JobList from "./JobList.svelte";

  let { show } = $props();
  let problem = $state("");

  async function openFile(e) {
    const input = e.currentTarget, file = input.files[0];
    if (!file) return;
    problem = "";
    try {
      const text = await file.text();
      if (!text.trim()) throw Error("it is empty");
      // A new program never takes over the board and cutter of the last part unseen.
      if (draft.replace(blankState())) {
        draft.setSource(text, file.name);
        session.go("draft");
      }
    } catch (error) {
      problem = "Could not read the file: " + error.message;
    }
    input.value = "";
  }
  function make() {
    if (draft.replace(blankState())) show("make");
  }
</script>

<h2 tabindex="-1">What do you want to cut?</h2>
<div class="choices">
  <label class="button pick">
    <span><b>Open a program</b><small>A .nc file from your CAM program</small></span>
    <input type="file" accept=".nc,.txt,.tap,.cnc,.gcode" onchange={openFile} />
  </label>
  <a class="button" href={nav.href("agents")}><b>Make a part with Claude</b><small>Describe it in words. Claude writes the program and Millroom checks it</small></a>
  <button type="button" onclick={make}><b>Make a simple part</b><small>Pockets, holes, letters, shaped edges or a cut out shape</small></button>
  {#if !draft.empty}
    <button type="button" onclick={() => (draft.gaps.length && draft.state.program !== "nc" ? show("make") : session.go("draft"))}><b>Continue</b><small>{draft.state.brief || "The part you began"}</small></button>
  {/if}
  <button type="button" onclick={() => session.go("series/0/1")}><b>Try an example</b><small>Look around. Nothing is sent to the machine.</small></button>
</div>
{#if problem}<p class="warn" role="alert">{problem}</p>{/if}
<JobList onopen={(key) => session.go(key)} />

<style>
  .choices { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 260px), 1fr)); gap: 12px; margin: 18px 0; }
  .choices > * { display: block; padding: 18px; border-radius: 12px; text-align: left; }
  .choices > :first-child { background: var(--go); border-color: var(--go); color: var(--on-go); }
  .choices > :first-child small { color: inherit; }
  b, small { display: block; overflow-wrap: anywhere; }
  b { font-size: 18px; }
  small { font-weight: 400; }
</style>
