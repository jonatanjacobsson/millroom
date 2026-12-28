<script module>
  // A program that cannot be drawn, one for the rotary axis for example, has no picture.
  const hide = (e) => (e.currentTarget.style.display = "none");
</script>

<script>
  import { projectsOf, stem, TURNED } from "$web/series.mjs";
  import { api } from "../lib/api.js";
  import { session } from "../lib/session.svelte.js";

  let { onopen } = $props();
  let groups = $state([]);
  let problem = $state("");

  const last = (b) => `/api/series/${b.number}/${b.steps.at(-1).step}.png`;
  const count = (n, one) => n + " " + one + (n === 1 ? "" : "s");

  async function load() {
    const [jobs, series, archive] = await Promise.allSettled([api("jobs"), api("series"), api("archive")]);
    problem = [jobs, series, archive].filter((r) => r.status === "rejected").map((r) => r.reason.message).join(" · ");
    const plain = (id, title, rows) => ({ id, title, note: String(rows.length), boards: [{ rows }] });
    groups = [
      ...projectsOf(series.value?.series ?? []).map((p) => ({
        id: p.id,
        title: p.name,
        // Without a picture of the finished thing the last program shows most of it.
        picture: p.picture || last(p.boards.at(-1)),
        finished: !!p.picture,
        note: [p.boards.length > 1 && count(p.boards.length, "board"), count(p.boards.reduce((n, b) => n + b.steps.length, 0), "program")].filter(Boolean).join(", "),
        boards: p.boards.map((b) => ({
          name: b.name || "Board",
          picture: b.picture !== p.picture ? b.picture : "",
          note: [String(b.number).padStart(3, "0"), b.size].filter(Boolean).join(" · "),
          rows: b.steps.map((s) => ({
            key: "series/" + b.number + "/" + s.step,
            step: s.step,
            picture: `/api/series/${b.number}/${s.step}.png`,
            name: s.short,
            note: [s.tool.split(" - ")[0], s.turned && TURNED[s.turned]].filter(Boolean).join(" · "),
          })),
        })),
      })),
      plain("saved", "Parts you saved", (jobs.value ?? []).map((r) => ({ key: "job/" + r.id, name: r.data.job.brief || "Part " + r.id, note: "Number " + r.id }))),
      plain("archive", "Earlier programs, only to look at", (archive.value ?? []).map((r, i) => ({ key: "archive/" + i, name: stem(r.file), note: "" }))),
    ].filter((g) => g.boards.some((b) => b.rows.length));
  }
  load();
</script>

{#if problem}<p class="warn">Some saved programs could not be read: {problem} <button type="button" onclick={load}>Try again</button></p>{/if}
{#each groups as group (group.id)}
  <details open={group.boards.some((b) => b.rows.some((r) => r.key === session.key))}>
    <summary>
      {#if group.picture}<img class="cover" src={group.picture} alt="" loading="lazy" onerror={hide} />{/if}
      <span>{group.title} <small>{group.note}</small></span>
    </summary>
    {#if group.finished}<img class="product" src={group.picture} alt="{group.title}, finished" loading="lazy" onerror={hide} />{/if}
    {#each group.boards as board, k (k)}
      {#if board.name}<h3>{board.name} <small>{board.note}</small></h3>{/if}
      {#if board.picture}<img class="product" src={board.picture} alt="{board.name}, finished" loading="lazy" onerror={hide} />{/if}
      <div class="jobs">
        {#each board.rows as row (row.key)}
          <button type="button" aria-current={session.key === row.key} onclick={() => onopen(row.key)}>
            {#if row.picture}<img src={row.picture} alt="What program {row.step} cuts" loading="lazy" onerror={hide} />{/if}
            {#if row.step}<b>{row.step}</b>{/if}
            <span>{row.name}{#if row.note}<small>{row.note}</small>{/if}</span>
          </button>
        {/each}
      </div>
    {/each}
  </details>
{/each}

<style>
  h3 { margin: 14px 0 6px; font-size: 1rem; }
  h3 small { font-weight: 400; margin-left: 6px; }
  summary small { display: block; font-weight: 400; margin: 0; }
  summary { display: flex; align-items: center; gap: 12px; }
  summary::before { content: "▸"; color: var(--main); font-size: 1.2em; }
  details[open] > summary::before { transform: rotate(90deg); }
  summary::-webkit-details-marker { display: none; }
  img { display: block; object-fit: contain; }
  .cover { width: 96px; height: 64px; border-radius: 6px; object-fit: cover; flex: none; }
  .product { width: 100%; max-width: 420px; border-radius: 10px; margin: 6px 0 12px; }
  .jobs img { width: 104px; height: 78px; flex: none; }
  .jobs { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr)); gap: 8px; margin-bottom: 14px; }
  .jobs button { display: flex; gap: 12px; align-items: center; text-align: left; overflow-wrap: anywhere; }
  .jobs b { color: var(--main); font-size: 1.15em; min-width: 1em; }
  .jobs span { min-width: 0; }
  .jobs small { display: block; font-weight: 400; }
</style>
