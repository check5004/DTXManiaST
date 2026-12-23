"""並べ替えのアイコンのうち、あとから足した 3 つ（フォルダ・BOX・お気に入り）を作る。

    python3 tools/skin/build_sort_icons.py assets/skin/Graphics

ほかのアイコン（`build_stage3.py`）と並べても浮かないように、`Sorting/title.png` の輪とスプレーを写し、
輪の中の絵と名前だけを描き替える。画像生成は使わない。文字は Inter の SemiBold（fontconfig で探す）。
"""

import math
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

# 輪の真ん中と、絵を描く倍率（描いてから縮める）
CX, CY = 45.0, 27.0
K = 8
WHITE = (240, 240, 240, 255)
INK = (20, 16, 24, 255)
LABEL = (255, 226, 40)


def font(size: int) -> ImageFont.FreeTypeFont:
    path = subprocess.run(
        ["fc-match", "-f", "%{file}", "Inter:style=SemiBold"], capture_output=True, text=True, check=True
    ).stdout
    return ImageFont.truetype(path, size)


def disc(size: tuple[int, int], r: float, value: int) -> Image.Image:
    m = Image.new("L", (size[0] * K, size[1] * K), 0)
    box = [(CX - r) * K, (CY + 0.3 - r) * K, (CX + r) * K, (CY + 0.3 + r) * K]
    ImageDraw.Draw(m).ellipse(box, fill=value)
    return m.resize(size, Image.LANCZOS)


def ring(title: Image.Image) -> Image.Image:
    """「Title」の絵から、輪の中の字を消したもの"""
    im = title.crop((0, 0, 90, 53))
    inside = disc(im.size, 16.5, 255)
    im.putalpha(Image.composite(Image.new("L", im.size, 0), im.getchannel("A"), inside))
    ground = Image.new("RGBA", im.size, (16, 14, 20, 255))
    ground.putalpha(disc(im.size, 18.0, 150))
    ground.alpha_composite(im)
    return ground


def poly(d: ImageDraw.ImageDraw, pts: list[tuple[float, float]]) -> None:
    d.polygon([(x * K, y * K) for x, y in pts], fill=WHITE)


def folder(d: ImageDraw.ImageDraw) -> None:
    poly(d, [(33.5, 19), (41, 19), (44, 22), (56.5, 22), (56.5, 36.5), (33.5, 36.5)])
    d.line([(33.5 * K, 25.4 * K), (56.5 * K, 25.4 * K)], fill=INK, width=int(1.3 * K))


def box(d: ImageDraw.ImageDraw) -> None:
    # ふたの開いた箱
    poly(d, [(34, 26), (56, 26), (54.5, 38), (35.5, 38)])
    poly(d, [(34, 24.6), (30.6, 19.5), (41, 17.8), (44.2, 24.6)])
    poly(d, [(56, 24.6), (59.4, 19.5), (49, 17.8), (45.8, 24.6)])


def heart(d: ImageDraw.ImageDraw) -> None:
    s = 12.5 / 16
    pts = []
    for i in range(200):
        t = 2 * math.pi * i / 200
        x = 16 * math.sin(t) ** 3
        y = -(13 * math.cos(t) - 5 * math.cos(2 * t) - 2 * math.cos(3 * t) - math.cos(4 * t))
        pts.append((CX + x * s, CY - 0.5 + y * s))
    poly(d, pts)


def main() -> None:
    out = Path(sys.argv[1]) / "Sorting"
    base = ring(Image.open(out / "title.png").convert("RGBA"))
    for name, label, draw in [("folder", "Folders", folder), ("box", "BOX", box), ("favorite", "Favorites", heart)]:
        im = Image.new("RGBA", (90, 70), (0, 0, 0, 0))
        im.alpha_composite(base)
        big = Image.new("RGBA", (90 * K, 70 * K), (0, 0, 0, 0))
        draw(ImageDraw.Draw(big))
        im.alpha_composite(big.resize(im.size, Image.LANCZOS))
        ImageDraw.Draw(im).text(
            (45, 60), label, font=font(12), fill=LABEL, stroke_width=2, stroke_fill=INK[:3], anchor="mm"
        )
        im.save(out / f"{name}.png")
        print(f"Sorting/{name}.png")


if __name__ == "__main__":
    main()
