#!/usr/bin/env python3
import struct
import sys
import zlib
from pathlib import Path

BACKGROUND = (14, 17, 24)
ACCENT = (64, 156, 255)


def png(width, height, rows):
    raw = b"".join(b"\x00" + row for row in rows)

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def play_mark(width, height, size_ratio):
    side = int(min(width, height) * size_ratio)
    cx, cy = width // 2, height // 2
    left = cx - side // 3
    right = left + int(side * 0.9)
    top = cy - side // 2
    bottom = cy + side // 2
    bg = bytes(BACKGROUND)
    fg = bytes(ACCENT)
    rows = []
    for y in range(height):
        if top <= y <= bottom:
            half = (bottom - top) / 2
            span = int((right - left) * (1 - abs(y - cy) / half))
            a = max(0, min(width, left))
            b = max(a, min(width, left + span))
            rows.append(bg * a + fg * (b - a) + bg * (width - b))
        else:
            rows.append(bg * width)
    return png(width, height, rows)


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    (out / "icon.png").write_bytes(play_mark(80, 80, 0.6))
    (out / "largeIcon.png").write_bytes(play_mark(130, 130, 0.6))
    (out / "splash.png").write_bytes(play_mark(1920, 1080, 0.3))


main()
