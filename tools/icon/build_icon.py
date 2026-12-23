#!/usr/bin/env python3
"""アプリのアイコンの元の絵（画像生成の出力、透明の地）から、assets/icon の 2 つと紹介サイトの 2 つを作る（費用はかからない）。

使い方: python3 tools/icon/build_icon.py <元の絵.png> assets/icon

- 絵の入っている所を切り出して正方形にし、白い角丸の四角の上に置く（暗いタスクバーやデスクトップでも見えるように。2026-12-04）。
  絵は四角の内側の窓に収め、窓からはみ出す所（ふちで切れたシンバルなど）は窓のふちで切る。左下の帯は切らない
- dtxmaniast.png: 256×256（Windows 以外の窓のアイコン）
- dtxmaniast.ico: 16・20・24・32・40・48・64・96・128・256 の 10 個（exe・窓・タスクバー・ショートカット・Setup.exe）。
  1024 で組み立ててから面積で平均して縮め、64 未満は 32 ビットの BMP、64 以上は PNG で入れる
- site/favicon.png: 64×64（紹介サイトのタブのアイコン）
- site/icon.png: 256×256（Discord のアクティビティに出す絵。Discord が紹介サイトから読む）
- 元の絵の作り方と指示文は tools/icon/prompt.json（2026-12-01、DTXManiaNX の dtx.ico を下敷きに描き直した）
"""
import io
import os
import struct
import sys

from PIL import Image, ImageChops, ImageDraw

SRC, OUT = sys.argv[1:3]
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
N = 1024  # 組み立てる大きさ
SS = 4  # 角の丸みをなめらかにするため、型はこの倍で描いて縮める

# 白い四角（1024 のときの点の数）
INSET = 16  # 四角のまわりの透明な余白
RADIUS = 170  # 四角の角の丸み（0 で角のある四角）
EDGE = 6  # 明るい背景でも四角の形が分かるよう、ふちに付ける薄い灰色の線の太さ
EDGE_COLOR = (214, 214, 218, 255)
FRAME = 44  # 四角のふちから絵の窓までの白い幅
WINDOW_RADIUS = 110  # 窓の角の丸み
# 窓で切らない所（元の絵を 1024 にしたときの範囲）。左下の「ST」の帯は絵のふちまであるので、窓の角で欠けないようにする
LABEL = (0, 715, 662, 1024)

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")


def rounded_mask(box, radius):
    big = Image.new("L", (N * SS, N * SS), 0)
    ImageDraw.Draw(big).rounded_rectangle([v * SS for v in box], radius * SS, fill=255)
    return big.resize((N, N), Image.LANCZOS)


art = Image.open(SRC).convert("RGBA")
art = art.crop(art.getchannel("A").point(lambda a: 255 if a > 8 else 0).getbbox())
side = max(art.size)
square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
square.alpha_composite(art, ((side - art.width) // 2, (side - art.height) // 2))

icon = Image.new("RGBA", (N, N), (0, 0, 0, 0))
outer = (INSET, INSET, N - INSET, N - INSET)
icon.paste(EDGE_COLOR, (0, 0), rounded_mask(outer, RADIUS))
inner = (INSET + EDGE, INSET + EDGE, N - INSET - EDGE, N - INSET - EDGE)
icon.paste((255, 255, 255, 255), (0, 0), rounded_mask(inner, max(0, RADIUS - EDGE)))

win = INSET + FRAME
size = N - 2 * win
k = size / N
layer = Image.new("RGBA", (N, N), (0, 0, 0, 0))
layer.alpha_composite(square.resize((size, size), Image.LANCZOS), (win, win))
clip = rounded_mask((win, win, N - win, N - win), WINDOW_RADIUS)
label = Image.new("L", (N, N), 0)
ImageDraw.Draw(label).rectangle([win + v * k for v in LABEL], fill=255)
clip = ImageChops.lighter(clip, label)
layer.putalpha(ImageChops.multiply(layer.getchannel("A"), clip))
icon.alpha_composite(layer)

frames = {s: icon.resize((s, s), Image.BOX) for s in SIZES}
frames[256].save(os.path.join(OUT, "dtxmaniast.png"), optimize=True)
frames[64].save(os.path.join(ROOT, "site", "favicon.png"), optimize=True)
# Discord のアクティビティに出す絵（crates/app/src/discord.rs の ICON_URL が紹介サイトから読む）
frames[256].save(os.path.join(ROOT, "site", "icon.png"), optimize=True)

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
