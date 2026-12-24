#!/usr/bin/env python3
"""最初から入っている曲（assets/demo/Neon Skyline）を作る。

もとは DTX Web Editor（https://github.com/check5004/dtx-mania-web-editor）のデモ曲。エディタのリポジトリを
手元に置いて、ffmpeg のある所で次のように動かす。

    python3 tools/demo/build.py ../dtx-mania-web-editor

エディタの ZIP（public/demo/neon-skyline.zip）から、ゲームに合わせて次の所だけ変える。

- 曲の音（bgm.ogg）は、ベース・コード・メロディのステムだけを混ぜる。エディタの bgm.ogg にはドラムも入っていて、
  叩いた音と二重に聞こえるため。1 小節目の前のカウント（スティック 4 つ）だけは入れる
- ドラムの音は CC0 のキット（public/kits/vintage。出どころは public/kits/CREDITS.txt）にする
- 譜面は、頭のコメントと #COMMENT だけを書き換える

中身を変えたら、crates/app/src/demo_song.rs の VERSION を上げる（前に書き出したファイルを新しくする印）。
"""

import re
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

NAME = "Neon Skyline"
KIT = "vintage"
CHARTS = ["bsc.dtx", "adv.dtx", "ext.dtx", "mstr.dtx"]
KEEP = ["set.def", "preview.ogg", "jacket.png"]
STEMS = ["bass", "other", "vocals"]
DRUMS = ["bd", "sd", "hhc", "hho", "lp", "ht", "lt", "ft", "cy", "lc", "rd"]
COUNT = "rim"  # カウントのスティックの音（クロススティック）
BEAT_MS = 60_000 / 172
# 曲の音の大きさ。ドラム（#VOLUME 100）より 3.5 dB ほど小さく、-12 LUFS くらいになる
GAIN = 1.5
OUT = Path(__file__).resolve().parents[2] / "assets" / "demo" / NAME


def chart(text: str) -> str:
    """譜面の頭の 2 行を、このゲームのものにする（ASCII だけなので、どの文字コードでも同じに読める）"""
    text, a = re.subn(
        r"\A;[^\r\n]*",
        f"; {NAME} - the original demo song of DTX Web Editor, arranged for DTXManiaST",
        text,
    )
    text, b = re.subn(
        r"(?m)^#COMMENT:.*?(\r?)$",
        r"#COMMENT: The demo song that comes with DTXManiaST\1",
        text,
    )
    assert (a, b) == (1, 1), "譜面の頭の形が変わっている"
    return text


def bgm(stems: list[Path], count: Path, out: Path) -> None:
    """ドラムを抜いた曲と、4 つのカウントを混ぜる"""
    inputs = [arg for f in [*stems, count] for arg in ("-i", str(f))]
    n = len(stems)
    ticks = [f"[c{k}]adelay={round(k * BEAT_MS)}:all=1[t{k}]" for k in range(4)]
    graph = ";".join(
        [
            f"[{n}]aformat=channel_layouts=stereo,volume=0.6,asplit=4[c0][c1][c2][c3]",
            *ticks,
            "".join(f"[{i}]" for i in range(n))
            + "[t0][t1][t2][t3]"
            + f"amix=inputs={n + 4}:normalize=0:duration=first,volume={GAIN}[out]",
        ]
    )
    cmd = ["ffmpeg", "-v", "error", "-y", *inputs, "-filter_complex", graph]
    cmd += ["-map", "[out]", "-map_metadata", "-1", "-c:a", "libvorbis", "-q:a", "5", str(out)]
    subprocess.run(cmd, check=True)


def main() -> None:
    editor = Path(sys.argv[1]) / "public"
    OUT.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(editor / "demo" / "neon-skyline.zip") as z, tempfile.TemporaryDirectory() as tmp:

        def read(name: str) -> bytes:
            return z.read(f"{NAME}/{name}")

        for name in KEEP:
            (OUT / name).write_bytes(read(name))
        for name in CHARTS:
            (OUT / name).write_bytes(chart(read(name).decode("ascii")).encode("ascii"))
        stems = []
        for name in STEMS:
            stems.append(Path(tmp) / f"{name}.ogg")
            stems[-1].write_bytes(read(f"stems/{name}.ogg"))
        kit = editor / "kits" / KIT
        bgm(stems, kit / f"{COUNT}.ogg", OUT / "bgm.ogg")
        for name in DRUMS:
            (OUT / f"{name}.ogg").write_bytes((kit / f"{name}.ogg").read_bytes())
    files = sorted(OUT.iterdir())
    total = sum(f.stat().st_size for f in files)
    print(f"{OUT}: {len(files)} 個、{total / 1e6:.2f} MB")


if __name__ == "__main__":
    main()
