"""Small closed models for the model loop, written as binary STL without numpy."""
import math
import struct


def write_stl(path, points, faces):
    out = bytearray(80) + struct.pack("<I", len(faces))
    for face in faces:
        out += struct.pack("<12fH", 0, 0, 0, *(v for i in face for v in points[i]), 0)
    path.write_bytes(out)


def bar(radius, x0=5, x1=25, sides=24):
    """A round bar along X."""
    ring = [(radius * math.sin(math.tau * i / sides), radius * math.cos(math.tau * i / sides)) for i in range(sides)]
    points = [(x, *p) for x in (x0, x1) for p in ring] + [(x0, 0, 0), (x1, 0, 0)]
    faces = []
    for i in range(sides):
        j = (i + 1) % sides
        faces += [(i, sides + i, sides + j), (i, sides + j, j), (2 * sides, i, j), (2 * sides + 1, sides + j, sides + i)]
    return points, faces


def slab(x1, y1, z0, z1):
    points = [(x, y, z) for z in (z0, z1) for y in (0, y1) for x in (0, x1)]
    quads = [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (2, 6, 7, 3), (0, 4, 6, 2), (1, 3, 7, 5)]
    return points, [t for a, b, c, d in quads for t in ((a, b, c), (a, c, d))]
