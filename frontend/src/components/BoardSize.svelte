<script>
  // The board as width, depth, thickness and zero. The draft keeps it as six numbers, "x0,y0,z0,x1,y1,z1".
  // Nothing is assumed: until every answer is given the board is not known.
  import { CORNERS, readBar, readBoard, writeBar, writeBoard, zeroPlace } from "../lib/words.js";
  import Field from "./Field.svelte";

  let { value = $bindable(), fromFile = false, turns = false } = $props();
  let own = value;
  // A program with A moves turns a round bar. A box that is given and is no bar stays a board.
  let bar = $state(readBar(value) ?? { length: "", across: "", end: "" });
  let round = $derived(turns && (!value || !!readBar(value)?.end));
  let form = $state(readBoard(value));
  $effect.pre(() => {
    if (value === own) return;
    own = value;
    form = readBoard(value);
    bar = readBar(value) ?? bar;
  });
  function typedBar() {
    own = value = writeBar(bar);
    form = readBoard(value);
  }
  function typed() {
    own = value = writeBoard(form);
    form.odd = false;
  }
</script>

{#if round}
  <div oninput={typedBar} onchange={typedBar}>
    <p>This program turns the wood with the rotary axis. Zero is the middle of the bar in Y and Z.</p>
    <div class="grid">
      <Field number min="0" label="Length of the bar (mm)" bind:value={bar.length} />
      <Field number min="0" label="Across the round bar (mm)" bind:value={bar.across} />
    </div>
    <label>
      Where is X zero in the program?
      <select bind:value={bar.end}>
        <option value="">Choose</option>
        <option value="left">At the left end, in the chuck</option>
        <option value="right">At the right end</option>
      </select>
    </label>
  </div>
{:else if form.odd}
  <p>{form.w ? form.w + " × " + form.d + " × " + form.t + " mm. Zero: " + zeroPlace(value.split(",").map(Number)) : "The six numbers below are not complete."}</p>
{:else}
  <div oninput={typed} onchange={typed}>
    <div class="grid">
      <Field number min="0" label="Width, left to right (mm)" bind:value={form.w} />
      <Field number min="0" label="Depth, front to back (mm)" bind:value={form.d} />
      <Field number min="0" label="Thickness (mm)" bind:value={form.t} />
    </div>
    <div class="grid">
      <label>
        Where is zero{fromFile ? " in the program" : ""}?
        <select bind:value={form.zero}>
          <option value="">Choose</option>
          {#each Object.entries(CORNERS) as [id, name] (id)}<option value={id}>{name}</option>{/each}
        </select>
      </label>
      <label>
        Height of zero
        <select bind:value={form.top}>
          <option value="">Choose</option>
          <option value="board">On top of the board</option>
          {#if fromFile || form.top === "table"}<option value="table">On the table under it</option>{/if}
        </select>
      </label>
    </div>
  </div>
{/if}
<details open={form.odd && !round}>
  <summary>Zero is somewhere else</summary>
  <Field label="Left, front, bottom, right, back and top of the board, measured from zero (mm)" placeholder="0,0,-18,300,180,0" bind:value={() => value, (v) => { own = value = v; form = { ...readBoard(v), odd: !!v.trim() }; }} />
</details>
