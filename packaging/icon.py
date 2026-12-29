#!/usr/bin/env python3
"""Draws the application icon, without any other tool.

    icon.py out.png [size]     a PNG picture (256 by default)
    icon.py out.icns           the icon of the macOS application

Same artwork as `app_icon` (src/main.rs) and `draw` (build.rs): keep them
in step.
"""

import struct
import sys
import zlib

# Rounded rectangles on a 64 x 64 grid: x0, y0, x1, y1, radius, color. The
# shapes of one group are drawn as a single one.
SHAPES = [
    ([(2, 2, 62, 62, 14)], (0x0B, 0x57, 0xD0)),
    ([(12, 16, 32, 28, 3), (12, 20, 52, 48, 4)], (0xD9, 0x9A, 0x00)),
    ([(12, 25, 52, 48, 4)], (0xFF, 0xC8, 0x3D)),
]


def distance(x, y, rect):
    """Distance to the border of a rounded rectangle, negative inside."""
    x0, y0, x1, y1, r = rect
    dx = max(x0 + r - x, x - (x1 - r))
    dy = max(y0 + r - y, y - (y1 - r))
    if dx > 0 and dy > 0:
        return (dx * dx + dy * dy) ** 0.5 - r
    return max(dx, dy) - r


def draw(size, margin=0.0):
    """RGBA rows; `margin` is an empty border, as a part of the size."""
    unit = 64 / (size * (1 - 2 * margin))  # grid units in a pixel
    offset = size * margin
    rows = []
    for py in range(size):
        row = bytearray()
        y = (py + 0.5 - offset) * unit
        for px in range(size):
            x = (px + 0.5 - offset) * unit
            color, alpha = (0.0, 0.0, 0.0), 0.0
            for rects, rgb in SHAPES:
                d = min(distance(x, y, r) for r in rects)
                cover = min(max(0.5 - d / unit, 0.0), 1.0)
                if cover > 0:
                    out = cover + alpha * (1 - cover)
                    color = tuple((c * cover + b * alpha * (1 - cover)) / out for c, b in zip(rgb, color))
                    alpha = out
            row += bytes(round(c) for c in color) + bytes([round(alpha * 255)])
        rows.append(bytes(row))
    return rows


def png(size, margin=0.0):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    raw = b"".join(b"\0" + row for row in draw(size, margin))
    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def icns():
    # The other icons of the Dock fill 824 pixels out of 1024; the artwork
    # already has a border of 2 / 64.
    margin = (1 - 824 / 1024 / (60 / 64)) / 2
    kinds = [(b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256), (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024)]
    pictures = {size: png(size, margin) for size in {size for _, size in kinds}}
    body = b"".join(kind + struct.pack(">I", len(pictures[size]) + 8) + pictures[size] for kind, size in kinds)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    path = sys.argv[1]
    data = icns() if path.endswith(".icns") else png(int(sys.argv[2]) if len(sys.argv) > 2 else 256)
    with open(path, "wb") as f:
        f.write(data)


main()
