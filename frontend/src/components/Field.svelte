<script>
  // A labelled input whose value is always text, as the draft model keeps it.
  // `code` is the standard code of a size, shown beside its plain name.
  let { label, code = "", value = $bindable(), number = false, ...rest } = $props();
</script>

<label>
  <span>{label}{#if code} <abbr>{code}</abbr>{/if}</span>
  <input
    type={number ? "number" : "text"}
    step={number ? "any" : undefined}
    inputmode={number ? "decimal" : undefined}
    autocomplete="off"
    {...rest}
    bind:value={() => value ?? "", (v) => (value = v == null ? "" : String(v))}
  />
</label>
