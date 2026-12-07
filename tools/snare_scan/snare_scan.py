#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""曲のフォルダの譜面を読み、スネアのレーン（チャンネル 12）の音の響きを測る。曲のフォルダには何も書かない。

アプリ（engine::snare_tone::SnareTone::measure）と同じ計算を numpy で行う。比べ用に、前の見分けの胴鳴りの目安
（snare_body_db）も出す。

使い方: python snare_scan.py <曲のフォルダ> <出力 .json.gz>
"""
import gzip
import json
import math
import os
import re
import sys

import numpy as np

# 音を読むのは soundfile か PyAV（入っている方）
try:
    import soundfile as sf
except ImportError:
    sf = None
if sf is None:
    import av

MAX_SECONDS = 3.0


# ---- 譜面（dtx::parse と同じ読み方の、要る所だけ） ----

def decode_text(b):
    if b.startswith(b"\xef\xbb\xbf"):
        return b[3:].decode("utf-8", "replace")
    if b.startswith(b"\xff\xfe"):
        return b[2:].decode("utf-16-le", "replace")
    if b.startswith(b"\xfe\xff"):
        return b[2:].decode("utf-16-be", "replace")
    try:
        return b.decode("utf-8")
    except UnicodeDecodeError:
        return b.decode("cp932", "replace")


def split_command_line(line):
    s = line.lstrip(" \t")
    if not s.startswith("#"):
        return None
    s = s[1:].lstrip(" \t")
    m = re.search(r"[: \t;]", s)
    end = m.start() if m else len(s)
    cmd, rest = s[:end], s[end:]
    if rest.startswith(":"):
        rest = rest[1:]
    pe = rest.find(";")
    if pe < 0:
        pe = len(rest)
    param = rest[:pe].strip(" \t")
    comment = rest[pe + 1:].strip(" \t\r") if pe < len(rest) else ""
    return cmd, param, comment


def b36(s):
    try:
        return int(s, 36)
    except ValueError:
        return None


def parse_measure(s):
    if s.isdigit():
        return int(s)
    if s[0].isalpha() and s[1:].isdigit():
        return (ord(s[0].upper()) - ord("A") + 10) * 100 + int(s[1:])
    return None


def read_chart(path):
    text = decode_text(open(path, "rb").read())
    if text.startswith("﻿"):
        text = text[1:]
    wavs, comments, sd = {}, {}, {}
    if_depth = 0
    title = ""
    for line in text.splitlines():
        p = split_command_line(line)
        if not p:
            continue
        cmd, param, comment = p
        if not cmd:
            continue
        u = cmd.upper()
        if u.startswith("IF"):
            if_depth += 1
            continue
        if u.startswith("ENDIF"):
            if_depth = max(0, if_depth - 1)
            continue
        if if_depth > 0 or u.startswith("RANDOM"):
            continue
        if len(cmd) == 5 and cmd.isascii():
            measure = parse_measure(cmd[:3])
            try:
                channel = int(cmd[3:5], 16)
            except ValueError:
                channel = None
            if measure is not None and channel is not None:
                if channel == 0x12:
                    data = param.replace("_", "")
                    if data.isascii() and data.isalnum():
                        for i in range(len(data) // 2):
                            v = b36(data[2 * i:2 * i + 2])
                            if v:
                                sd[v] = sd.get(v, 0) + 1
                continue
        if u == "TITLE":
            title = param
        if re.fullmatch(r"WAV[0-9A-Z]{2}", u):
            wid = b36(u[3:])
            wavs[wid] = param
            if comment:
                comments[wid] = comment
            else:
                comments.pop(wid, None)
    return title, wavs, comments, sd


# ---- 音（app/src/audio.rs と xa.rs と同じく、左右を混ぜた 1 チャンネル） ----

XA_GAINS = [(0, 0), (240, 0), (460, -208), (392, -220), (488, -240)]


def decode_xa(b):
    if not b.startswith(b"KWD1") or len(b) < 32:
        raise ValueError("not xa")
    data_len = int.from_bytes(b[4:8], "little")
    frames = int.from_bytes(b[8:12], "little")
    rate = int.from_bytes(b[12:14], "little")
    bits, channels = b[14], b[15]
    if bits not in (4, 6, 8) or channels not in (1, 2) or rate == 0:
        raise ValueError("bad xa header")
    block_len = 1 + 32 * bits // 8
    data = b[32:32 + data_len]
    blocks = len(data) // block_len // channels
    frames = min(frames, blocks * 32)
    out = np.zeros((frames, channels), dtype=np.float32)
    prev = [[0, 0], [0, 0]]
    for blk in range(blocks):
        for ch in range(channels):
            at = (blk * channels + ch) * block_len
            block = data[at:at + block_len]
            shift = block[0] & 0x0F
            k0, k1 = XA_GAINS[block[0] >> 4]
            bitpos = 0
            body = block[1:]
            for i in range(32):
                v = 0
                for _ in range(bits):
                    byte = body[bitpos // 8] if bitpos // 8 < len(body) else 0
                    v = (v << 1) | ((byte >> (7 - bitpos % 8)) & 1)
                    bitpos += 1
                a = (v << (16 - bits)) & 0xFFFF
                if a >= 0x8000:
                    a -= 0x10000
                pr = prev[ch]
                p = (a >> shift) + ((pr[0] * k0 + pr[1] * k1) >> 8)
                p = max(-32768, min(32767, p))
                prev[ch] = [p, pr[0]]
                f = blk * 32 + i
                if f < frames:
                    out[f, ch] = p / 32768.0
    return out.mean(axis=1), rate


def load_mono(path):
    with open(path, "rb") as fh:
        head = fh.read(4)
    if head == b"KWD1":
        x, rate = decode_xa(open(path, "rb").read())
        return x[: int(rate * MAX_SECONDS)], rate
    if sf is not None:
        info = sf.info(path)
        x, rate = sf.read(path, frames=int(info.samplerate * MAX_SECONDS), dtype="float32", always_2d=True)
        return x.mean(axis=1), rate
    with av.open(path) as container:
        stream = container.streams.audio[0]
        rate = stream.codec_context.sample_rate
        resampler = av.AudioResampler(format="fltp", layout=stream.codec_context.layout, rate=rate)
        parts, total = [], 0
        for frame in container.decode(stream):
            for f in resampler.resample(frame):
                a = f.to_ndarray().astype(np.float32)
                parts.append(a.mean(axis=0))
                total += a.shape[1]
            if total >= rate * MAX_SECONDS:
                break
        for f in resampler.resample(None):
            parts.append(f.to_ndarray().astype(np.float32).mean(axis=0))
    x = np.concatenate(parts) if parts else np.zeros(0, dtype=np.float32)
    return x[: int(rate * MAX_SECONDS)], rate


# ---- 響き（engine::snare_tone と同じ） ----

def db(r):
    return 10.0 * math.log10(max(r, 1e-30))


def spectrum(part, rate, min_len):
    n = len(part)
    length = max(n, min_len)
    buf = np.zeros(length)
    if n > 1:
        i = np.arange(n)
        buf[:n] = part * (0.5 - 0.5 * np.cos(2 * np.pi * i / (n - 1)))
    p = np.abs(np.fft.fft(buf)[: length // 2 + 1]) ** 2
    return p, rate / length


def tonal_db(mono, rate, peak):
    ms = lambda m: int(rate * m / 1000.0)
    frm = min(peak + ms(3.0), len(mono))
    to = min(peak + ms(63.0), len(mono))
    part = mono[frm:to]
    if len(part) < 256:
        return float("-inf")
    power, bin_hz = spectrum(part, rate, 0)
    half = max(int(150.0 / bin_hz), 2)
    tonal = allp = 0.0
    for k in range(len(power)):
        hz = k * bin_hz
        if not (300.0 <= hz < 3000.0):
            continue
        near = power[max(0, k - half): min(k + half + 1, len(power))]
        med = float(np.median(near))
        allp += power[k]
        if power[k] > 6.0 * med:
            tonal += power[k]
    return db((tonal + 1e-18) / (allp + 1e-18))


def bursts(mono, rate):
    ms = lambda m: int(rate * m / 1000.0)
    n = min(len(mono), ms(400.0))
    X = np.fft.fft(mono[:n].astype(np.float64))
    bin_hz = rate / n
    k = np.arange(n)
    hz = np.minimum(k, n - k) * bin_hz
    X[(hz < 1000.0) | (hz >= 6000.0)] = 0
    y = np.fft.ifft(X).real
    sq = y * y
    w = max(ms(1.5), 1)
    prefix = np.concatenate([[0.0], np.cumsum(sq)])
    hop = max(ms(0.5), 1)
    level = []
    for i in range(0, n, hop):
        lo = max(0, i - w // 2)
        hi = min(i + (w - 1) // 2 + 1, n)
        level.append(db((prefix[hi] - prefix[lo]) / w + 1e-14))
    if not level:
        return 0
    top = max(level)
    on = next(i for i, v in enumerate(level) if v > top - 20.0)
    count = 0
    valley = level[on]
    rising = None
    for v in level[on:on + 120]:
        if rising is None:
            valley = min(valley, v)
            if v - valley >= 9.0:
                rising = v
        elif v > rising:
            rising = v
        elif rising - v >= 9.0:
            if rising > top - 15.0:
                count += 1
            rising = None
            valley = v
    if rising is not None and rising > top - 15.0:
        count += 1
    return count


def measure(mono, rate):
    ms = lambda m: int(rate * m / 1000.0)
    if len(mono) < 512:
        return None
    hop = max(ms(2.0), 1)
    m = len(mono) // hop
    power = (mono[: m * hop].astype(np.float64) ** 2).reshape(m, hop).mean(axis=1)
    pk = int(np.argmax(power))
    peak = power[pk]
    if peak <= 1e-12:
        return None
    quiet = peak * 10 ** -3.0
    below = np.nonzero(power[pk:] < quiet)[0]
    decay_ms = (int(below[0]) if len(below) else m - pk) * 2.0
    start = max(0, pk * hop - ms(2.0))
    attack = mono[start: min(start + ms(20.0), len(mono))].astype(np.float64)
    p, bin_hz = spectrum(attack, rate, 256)
    f = np.arange(len(p)) * bin_hz

    def band(lo, hi):
        return float(p[(f >= lo) & (f < hi)].sum()) + 1e-18

    e = [band(60, 150), band(150, 300), band(300, 700), band(700, 1500), band(1500, 3000), band(3000, 6000), band(6000, 12000)]
    total = sum(e)
    return dict(
        low=db((e[0] + e[1]) / total),
        mid=db(max(e[2], e[3]) / max(e[4], e[5])),
        ton=tonal_db(mono.astype(np.float64), rate, pk * hop),
        bursts=bursts(mono, rate),
        decay=decay_ms,
    )


def old_body_db(mono, rate):
    """前の見分けの胴鳴りの目安（engine::stroke::snare_body_db、0.20.0 まで）"""
    step = max(rate // 200, 1)
    sums = [float((mono[i:i + step].astype(np.float64) ** 2).sum()) for i in range(0, len(mono), step)]
    if not sums:
        return None
    peak = max(range(len(sums)), key=lambda i: (sums[i], i))
    start = peak * step
    n = min(int(rate * 0.06), len(mono) - start)
    if n < rate // 50:
        return None
    part = mono[start:start + n].astype(np.float64)
    i = np.arange(n)
    wd = part * (0.5 - 0.5 * np.cos(2 * np.pi * i / (n - 1)))
    X = np.abs(np.fft.fft(wd)) ** 2
    bin_hz = rate / n

    def band(lo, hi):
        a, b = math.ceil(lo / bin_hz), math.ceil(hi / bin_hz)
        return float(X[a:b].sum())

    body = band(120, 300)
    click = max(band(300, 700), band(700, 1500), band(1500, 3000))
    if body + click <= 1.2e-7:
        return None
    return 10 * math.log10((body + 1e-12) / (click + 1e-12))


def main():
    root, out_path = sys.argv[1], sys.argv[2]
    charts, sounds = [], {}
    for d, _, files in os.walk(root):
        for fn in sorted(files):
            if not fn.lower().endswith(".dtx"):
                continue
            path = os.path.join(d, fn)
            try:
                title, wavs, comments, sd = read_chart(path)
            except Exception as e:  # noqa: BLE001
                charts.append(dict(file=os.path.relpath(path, root), error=str(e)))
                continue
            rows = []
            for wid, n in sorted(sd.items()):
                name = wavs.get(wid)
                key = None
                if name:
                    key = os.path.normcase(os.path.normpath(os.path.join(d, name.replace("\\", "/"))))
                    if key not in sounds:
                        try:
                            x, rate = load_mono(key)
                            sounds[key] = dict(rel=os.path.relpath(key, root), rate=rate, tone=measure(x, rate), body=old_body_db(x, rate))
                        except Exception as e:  # noqa: BLE001
                            sounds[key] = dict(rel=os.path.relpath(key, root), error=f"{type(e).__name__}: {e}")
                rows.append(dict(wav=wid, file=name, comment=comments.get(wid, ""), notes=n, key=key and sounds[key]["rel"]))
            charts.append(dict(file=os.path.relpath(path, root), title=title, sd=rows))
            print(f"{len(charts)} {path}", file=sys.stderr)
    data = dict(charts=charts, sounds={v["rel"]: {k: x for k, x in v.items() if k != "rel"} for v in sounds.values()})
    with gzip.open(out_path, "wt", encoding="utf-8") as fh:
        json.dump(data, fh, ensure_ascii=False, separators=(",", ":"))
    print(f"charts {len(charts)} sounds {len(sounds)} -> {out_path}", file=sys.stderr)


if __name__ == "__main__":
    main()
