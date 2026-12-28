// Decode FreeCAD's fixed-topology mesh and sparse vertex updates.
function unpack(data, Type) {
  const bytes = Uint8Array.fromBase64
    ? Uint8Array.fromBase64(data)
    : Uint8Array.from(atob(data), c => c.charCodeAt(0));
  return new Type(bytes.buffer, bytes.byteOffset, bytes.byteLength / Type.BYTES_PER_ELEMENT);
}

export function rotaryPlayback(animation) {
  const initial = unpack(animation.positions, Float32Array);
  const positions = initial.slice();
  const indices = unpack(animation.indices, Uint32Array);
  const frames = animation.frames.map(f => ({
    t: f.t,
    ids: unpack(f.ids, Uint32Array),
    yz: unpack(f.yz, Float32Array),
  }));
  let cursor = 0;
  function seek(t) {
    const previous = cursor;
    if (cursor && frames[cursor - 1].t > t) {
      positions.set(initial);
      cursor = 0;
    }
    while (cursor < frames.length && frames[cursor].t <= t) {
      const { ids, yz } = frames[cursor++];
      for (let i = 0; i < ids.length; i++) {
        const offset = ids[i] * 3;
        positions[offset + 1] = yz[2*i];
        positions[offset + 2] = yz[2*i+1];
      }
    }
    return previous !== cursor;
  }
  return { mesh: { positions, indices }, seek, count: frames.length };
}
