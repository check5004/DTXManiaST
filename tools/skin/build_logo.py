"""タイトルのロゴの絵 1 枚から、ロゴが入るスキンのファイル 3 つを組み直す（生成の費用はかからない）。

使い方: python3 tools/skin/build_logo.py <ロゴ.png> <bg_a.png> assets/skin/Graphics

- 2_background.png: タイトルの画面のロゴ（透明の上に重ねる 1 枚）
- 5_preimage default.png: 選曲でジャケットが無い曲の代わり（背景の右下を切り抜いてロゴを重ねる）
- logo_small.png: シャッターに出る小さいロゴ（1588×275 を 412×71 に縮めて描かれる）

組み方は build_stage1.py と build_stage3.py の同じ所と同じ。ロゴを描き直したら（アプリ名を変えたときなど）これだけ回す。
<ロゴ.png> は prompts.json の logo_st（今のロゴ）、<bg_a.png> は bg_a で作った背景。
"""
import os
import sys

from PIL import Image, ImageEnhance, ImageFilter

LOGO, BG, OUT = sys.argv[1:4]


def fit(im, w, h):
    r = min(w / im.width, h / im.height)
    return im.resize((max(1, round(im.width * r)), max(1, round(im.height * r))), Image.LANCZOS)


def save(im, rel, **kw):
    p = os.path.join(OUT, rel)
    if rel.endswith(".jpg"):
        im.convert("RGB").save(p, quality=90, optimize=True)
    else:
        im.save(p, optimize=True)


logo = Image.open(LOGO).convert("RGBA")
logo = logo.crop(logo.getchannel("A").point(lambda a: 255 if a > 8 else 0).getbbox())

# タイトル（build_stage1.py）
t = Image.new("RGBA", (1280, 720), (0, 0, 0, 0))
L = fit(logo, 1040, 400)
t.alpha_composite(L, (640 - L.width // 2, 250 - L.height // 2))
save(t, "2_background.png")

# ジャケットの代わり（build_stage1.py、400 角）
bg = Image.open(BG).convert("RGB").crop((0, 80, 1536, 944)).resize((1280, 720), Image.LANCZOS)
sq = bg.crop((850, 290, 1280, 720)).resize((400, 400), Image.LANCZOS).filter(ImageFilter.GaussianBlur(1.5))
sq = ImageEnhance.Brightness(sq).enhance(0.8).convert("RGBA")
L = fit(logo, 370, 300)
sq.alpha_composite(L, (200 - L.width // 2, 200 - L.height // 2))
save(sq.convert("RGB"), "5_preimage default.png")

# シャッターの小さいロゴ（build_stage3.py）
ls = Image.new("RGBA", (1588, 275), (0, 0, 0, 0))
L = fit(logo, 1560, 268)
ls.alpha_composite(L, (round(794 - L.width / 2), round(137 - L.height / 2)))
save(ls, "logo_small.png")
