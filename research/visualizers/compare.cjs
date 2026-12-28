const Toolpath = require("gcode-toolpath"),
  fs = require("fs");
(async () => {
  for (const name of fs
    .readdirSync("private/masso-20261220")
    .filter((x) => x.endsWith(".nc"))) {
    let lines = 0,
      arcs = 0,
      rotations = 0,
      peak = 0;
    const t = new Toolpath({
      addLine(m, a, b) {
        lines++;
        if (a.a !== b.a) rotations++;
        peak = Math.max(peak, Math.abs(b.a || 0));
      },
      addArcCurve() {
        arcs++;
      },
    });
    await new Promise((ok, fail) =>
      t.loadFromString(
        fs.readFileSync("private/masso-20261220/" + name, "utf8"),
        (err) => (err ? fail(err) : ok()),
      ),
    );
    console.log(name, lines, arcs, rotations, peak);
  }
})();
