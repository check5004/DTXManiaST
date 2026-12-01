#!/usr/bin/env python3
"""アプリのアイコンの元の絵（画像生成の出力、透明の地）から、assets/icon の 2 つを作る（費用はかからない）。

使い方: python3 tools/icon/build_icon.py <元の絵.png> assets/icon

- 絵の入っている所を切り出し、まわりに少し余白を付けた正方形にする
- dtxmaniast.png: 256×256（Windows 以外の窓のアイコン）
- dtxmaniast.ico: 16・20・24・32・40・48・64・96・128・256 の 10 個（exe・窓・タスクバー・ショートカット・Setup.exe）。
  正方形の絵から面積で平均して縮め、64 未満は 32 ビットの BMP、64 以上は PNG で入れる
- 元の絵の作り方と指示文は tools/icon/prompt.json（2026-12-01、DTXManiaNX の dtx.ico を下敷きに描き直した）
"""
import io
import os
import struct
import sys

from PIL import Image

SRC, OUT = sys.argv[1:3]
PAD = 0.03
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]

im = Image.open(SRC).convert("RGBA")
im = im.crop(im.getchannel("A").point(lambda a: 255 if a > 8 else 0).getbbox())
side = round(max(im.size) * (1 + 2 * PAD))
square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
square.alpha_composite(im, ((side - im.width) // 2, (side - im.height) // 2))
square = square.resize((1024, 1024), Image.LANCZOS)

frames = {s: square.resize((s, s), Image.BOX) for s in SIZES}
frames[256].save(os.path.join(OUT, "dtxmaniast.png"), optimize=True)

blobs = []
for s in SIZES:
    f = frames[s]
    if s >= 64:
        b = io.BytesIO()
        f.save(b, "PNG", optimize=True)
        blobs.append(b.getvalue())
        continue
    # BITMAPINFOHEADER（高さは色と透明のマスクの 2 つぶん）。行は下から
    hdr = struct.pack("<IiiHHIIiiII", 40, s, s * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    px = f.load()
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

head = struct.pack("<HHH", 0, 1, len(SIZES))
off = 6 + 16 * len(SIZES)
entries = b""
for s, blob in zip(SIZES, blobs):
    entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(blob), off)
    off += len(blob)
with open(os.path.join(OUT, "dtxmaniast.ico"), "wb") as f:
    f.write(head + entries + b"".join(blobs))
