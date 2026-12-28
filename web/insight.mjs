export function formatInsight(insight) {
  if (!insight) return ["No file insight"];
  const ext = insight.extents_mm || {};
  const axis = (name) =>
    ext[name] ? name + " " + ext[name][0] + " … " + ext[name][1] : name + " unknown";
  const unsupported = (insight.unsupported || [])
    .map((c) => c.code + " (" + c.class + ", L" + c.line + ")")
    .join(", ");
  return [
    "Extents · " + ["X", "Y", "Z"].map(axis).join(" · "),
    insight.extents_note,
    "Tools · " + ((insight.tools || []).join(", ") || "none"),
    (insight.units === "inch"
      ? "Feeds in/min · " + ((insight.feeds_native || []).join(", ") || "none")
        + " · mm/min · " + ((insight.feeds_mm_min || []).join(", ") || "none")
      : insight.units == null
        ? "Feeds native · " + ((insight.feeds_native || insight.feeds_mm_min || []).join(", ") || "none")
          + " · units unset"
        : "Feeds mm/min · " + ((insight.feeds_mm_min || []).join(", ") || "none")),
    "Spindle S · " + ((insight.spindle_s || []).join(", ") || "none"),
    "Unsupported · " + (unsupported || "none in this scan"),
    insight.rapid_note +
      (insight.rapid_blocks
        ? " Rapid blocks seen: " + insight.rapid_blocks + "."
        : ""),
    ...(insight.unparsed || []).slice(0, 8),
  ];
}
