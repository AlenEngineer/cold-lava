#!/usr/bin/env python3
"""Draws icon.png beside this file: four tally strokes crossed by a fifth.

The same marks as the brand in ui/index.html. Run it again after changing either.
"""

import math
import struct
import zlib
from pathlib import Path

SIZE = 256
INK = (0x17, 0x22, 0x29)
CHALK = (0xE8, 0xEF, 0xE9)
BLUE = (0x8A, 0xA9, 0xFF)


def rounded_square(x, y, half=112, radius=52):
    qx = abs(x - SIZE / 2) - (half - radius)
    qy = abs(y - SIZE / 2) - (half - radius)
    return math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - radius


def capsule(ax, ay, bx, by, radius):
    def distance(x, y):
        px, py, vx, vy = x - ax, y - ay, bx - ax, by - ay
        t = max(0.0, min(1.0, (px * vx + py * vy) / (vx * vx + vy * vy)))
        return math.hypot(px - vx * t, py - vy * t) - radius

    return distance


SLASH = (58, 168, 198, 90)
LAYERS = [(capsule(x, 74, x, 182, 9), CHALK) for x in (80, 110, 140, 170)] + [
    (capsule(*SLASH, 17), INK),
    (capsule(*SLASH, 10), BLUE),
]


def coverage(distance):
    return max(0.0, min(1.0, 0.5 - distance))


def pixel(x, y):
    cx, cy = x + 0.5, y + 0.5
    color = INK
    for shape, paint in LAYERS:
        k = coverage(shape(cx, cy))
        color = tuple(round(old * (1 - k) + new * k) for old, new in zip(color, paint))
    return (*color, round(255 * coverage(rounded_square(cx, cy))))


def png(rows):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    raw = b"".join(b"\0" + bytes(value for px in row for value in px) for row in rows)
    header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


rows = [[pixel(x, y) for x in range(SIZE)] for y in range(SIZE)]
(Path(__file__).parent / "icon.png").write_bytes(png(rows))
