#!/usr/bin/env python3
"""アプリのアイコンの PNG（256 角、32 角の絵を点のまま 8 倍にしたもの）から、exe に入れる ICO を作る。

使い方: python3 tools/icon/write_ico.py assets/icon/dtxmaniast.png assets/icon/dtxmaniast.ico

- 大きさは 16・20・24・32・40・48・64・96・128・256 の 10 個。256 から BOX で縮める（32 の整数倍は点のまま）
- 64 未満は 32 ビットの BMP、64 以上は PNG で入れる
- 絵は DTXManiaNX の dtx.ico の帯の文字を描き換えたもの（出どころは assets/README.md）。
  2026-12-01 にアプリ名の変更にあわせて文字を「NXT」から「ST」にした
"""
import io
import struct
import sys

from PIL import Image

src, out = sys.argv[1:3]
big = Image.open(src).convert("RGBA")
assert big.size == (256, 256), big.size
sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
blobs = []
for s in sizes:
    im = big.resize((s, s), Image.BOX)
    if s >= 64:
        b = io.BytesIO()
        im.save(b, "PNG", optimize=True)
        blobs.append(b.getvalue())
        continue
    # BITMAPINFOHEADER（高さは色と透明のマスクの 2 つぶん）。行は下から
    hdr = struct.pack("<IiiHHIIiiII", 40, s, s * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    px = im.load()
    color = bytearray()
    for y in range(s - 1, -1, -1):
        for x in range(s):
            r, g, b, a = px[x, y]
            color += bytes((b, g, r, a))
    row = ((s + 31) // 32) * 4
    mask = bytearray()
    for y in range(s - 1, -1, -1):
        bits = bytearray(row)
        for x in range(s):
            if px[x, y][3] == 0:
                bits[x // 8] |= 0x80 >> (x % 8)
        mask += bits
    blobs.append(hdr + bytes(color) + bytes(mask))

head = struct.pack("<HHH", 0, 1, len(sizes))
off = 6 + 16 * len(sizes)
entries = b""
for s, blob in zip(sizes, blobs):
    entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(blob), off)
    off += len(blob)
with open(out, "wb") as f:
    f.write(head + entries + b"".join(blobs))
