//! 曲の見せ場（サビなど）を探す。キットを選ぶときに、その曲の見せ場を音源で叩いて聞かせるのに使う
//! （[`crate::kit_demo`]）。
//!
//! 選曲で流れる音（`#PREVIEW`）は、たいてい曲の見せ場を切り出したもの。それが曲のどこに当たるかを、
//! 和音の流れ（12 の音名ごとの強さ。クロマ）で比べて探す。選曲の音はドラムあり・曲の BGM はドラム抜き
//! （またはその逆）のことがあるので、波形そのものでは比べない。ドラムの音は音名の強さにはほとんど出ない。
//! 手元の 124 曲で試したところ、合う所の一致の度合いは 0.76〜1.0、別の曲どうしは 0.2 以下だった（2026-12-06）。
//!
//! 見つからない曲（選曲の音が無い、合う所が無い）は、音符のいちばん多い所を見せ場とする。
//! 見せ場だけでは鳴らない種類の音（タム・ライドなど）は、[`cover`] でほかの所を足して聞かせる。

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// 窓の長さ（秒）。サンプル数は 2 のべき乗に切り上げる（48 kHz で 8192）
const WINDOW_SECONDS: f64 = 0.15;
/// 音名の強さに使う周波数の範囲
const LOW_HZ: f64 = 80.0;
const HIGH_HZ: f64 = 4000.0;
/// 窓の中の音の大きさ（RMS）がこれより小さければ無音とする
const SILENT_RMS: f32 = 1e-4;
/// 1 つの窓の中で、いちばん強い音名からこれより弱い音名は同じ弱さにそろえる（-40 dB）
const FLOOR: f32 = 1e-4;
/// 一致の度合いがこれより低ければ、見つからなかったとする
pub const MIN_SCORE: f32 = 0.5;
/// 比べるのに要る、選曲の音の音のある窓の数（約 2 秒）
const MIN_FRAMES: usize = 40;

/// 音を少しずつ渡して、窓ごとの音名の強さを出す
pub struct ChromaBuilder {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// 使う周波数の番号と、その音名（0〜11）
    bins: Vec<(usize, usize)>,
    /// 音名ごとの、使う周波数の数
    per_class: [f32; 12],
    hop: usize,
    /// まだ窓にしていない音（モノラル）
    pending: Vec<f32>,
    buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    frames: Vec<Frame>,
    hop_ms: f64,
}

/// 1 つの窓の音名の強さ（対数で、12 の平均を 0 にしたもの）。無音なら None
type Frame = Option<[f32; 12]>;

/// 窓ごとの音名の強さ
#[derive(Debug, Clone, Default)]
pub struct Chroma {
    frames: Vec<Frame>,
    /// 窓の送り（ミリ秒）
    pub hop_ms: f64,
}

impl ChromaBuilder {
    /// サンプリング周波数 `rate` の音から作る
    pub fn new(rate: u32) -> Self {
        let r = f64::from(rate.max(1));
        let n = ((r * WINDOW_SECONDS) as usize).next_power_of_two().max(256);
        let hop = n / 4;
        let fft = FftPlanner::new().plan_fft_forward(n);
        let window: Vec<f32> = (0..n)
            .map(|i| {
                let x = std::f64::consts::TAU * i as f64 / n as f64;
                (0.5 - 0.5 * x.cos()) as f32
            })
            .collect();
        let mut bins = Vec::new();
        let mut per_class = [0.0f32; 12];
        for k in 1..n / 2 {
            let hz = k as f64 * r / n as f64;
            if !(LOW_HZ..HIGH_HZ).contains(&hz) {
                continue;
            }
            let class = (12.0 * (hz / 440.0).log2()).round().rem_euclid(12.0) as usize % 12;
            bins.push((k, class));
            per_class[class] += 1.0;
        }
        let scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
        Self {
            fft,
            window,
            bins,
            per_class,
            hop,
            pending: Vec::new(),
            buf: vec![Complex::default(); n],
            scratch,
            frames: Vec::new(),
            hop_ms: hop as f64 * 1000.0 / r,
        }
    }

    /// 続きの音（モノラル）を渡す
    pub fn push(&mut self, mono: &[f32]) {
        self.pending.extend_from_slice(mono);
        let n = self.window.len();
        let mut at = 0;
        while at + n <= self.pending.len() {
            let frame = self.frame(at);
            self.frames.push(frame);
            at += self.hop;
        }
        self.pending.drain(..at);
    }

    /// 続きの音（ステレオ、左右の交互）を渡す
    pub fn push_stereo(&mut self, stereo: &[f32]) {
        let mono: Vec<f32> = stereo
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[l, r]| (l + r) * 0.5)
            .collect();
        self.push(&mono);
    }

    fn frame(&mut self, at: usize) -> Frame {
        let n = self.window.len();
        let samples = &self.pending[at..at + n];
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / n as f32).sqrt();
        if rms < SILENT_RMS {
            return None;
        }
        for ((b, s), w) in self.buf.iter_mut().zip(samples).zip(&self.window) {
            *b = Complex::new(s * w, 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.buf, &mut self.scratch);
        let mut c = [0.0f32; 12];
        for &(k, class) in &self.bins {
            c[class] += self.buf[k].norm_sqr();
        }
        for (v, count) in c.iter_mut().zip(self.per_class) {
            *v /= count.max(1.0);
        }
        let top = c.iter().copied().fold(0.0f32, f32::max);
        if top <= 0.0 {
            return None;
        }
        for v in &mut c {
            *v = (*v + top * FLOOR).ln();
        }
        let mean = c.iter().sum::<f32>() / 12.0;
        for v in &mut c {
            *v -= mean;
        }
        Some(c)
    }

    /// 渡し終えた。窓ごとの音名の強さ
    pub fn finish(self) -> Chroma {
        Chroma {
            frames: self.frames,
            hop_ms: self.hop_ms,
        }
    }
}

/// 選曲の音が曲のどこに当たるか
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// 曲の頭（比べた曲の音の頭）からのミリ秒
    pub at_ms: f64,
    /// 選曲の音の長さ（ミリ秒）
    pub len_ms: f64,
    /// 一致の度合い（-1〜1。[`MIN_SCORE`] 以上なら合う所）
    pub score: f32,
}

/// 平均 `mean` を引いて長さ 1 にする（無音は 0）
fn normalized(frames: &[Frame], mean: &[f32; 12]) -> Vec<[f32; 12]> {
    frames
        .iter()
        .map(|f| match f {
            Some(c) => {
                let mut v = [0.0f32; 12];
                for i in 0..12 {
                    v[i] = c[i] - mean[i];
                }
                let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                if len > 1e-6 {
                    for x in &mut v {
                        *x /= len;
                    }
                    v
                } else {
                    [0.0; 12]
                }
            }
            None => [0.0; 12],
        })
        .collect()
}

/// 選曲の音 `preview` が曲 `song` のどこに当たるか（どちらも同じサンプリング周波数から作ったもの）。
/// 一致の度合いがいちばん高い所を返す（低くても返すので、[`MIN_SCORE`] と比べて使う）。
/// 比べられない（選曲の音が短すぎる・曲より長い）なら None
pub fn locate(preview: &Chroma, song: &Chroma) -> Option<Found> {
    let p_len = preview.frames.len();
    let voiced = preview.frames.iter().filter(|f| f.is_some()).count();
    if voiced < MIN_FRAMES || song.frames.len() < p_len {
        return None;
    }
    // どの窓にも出る音名の偏り（曲の調など）は、曲全体の平均を引いて除く
    let mut mean = [0.0f32; 12];
    let mut count = 0usize;
    for c in song.frames.iter().flatten() {
        for i in 0..12 {
            mean[i] += c[i];
        }
        count += 1;
    }
    if count == 0 {
        return None;
    }
    for m in &mut mean {
        *m /= count as f32;
    }
    let p = normalized(&preview.frames, &mean);
    let s = normalized(&song.frames, &mean);
    let scores: Vec<f32> = (0..=s.len() - p_len)
        .map(|k| {
            let sum: f32 = p
                .iter()
                .zip(&s[k..k + p_len])
                .map(|(a, b)| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>())
                .sum();
            sum / voiced as f32
        })
        .collect();
    let (k, &score) = scores
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    // 隣の窓との釣り合いで、窓の送りより細かく
    let shift = match (k.checked_sub(1).map(|i| scores[i]), scores.get(k + 1)) {
        (Some(a), Some(&b)) => {
            let d = a - 2.0 * score + b;
            if d < 0.0 {
                f64::from((0.5 * (a - b) / d).clamp(-0.5, 0.5))
            } else {
                0.0
            }
        }
        _ => 0.0,
    };
    Some(Found {
        at_ms: (k as f64 + shift) * song.hop_ms,
        len_ms: p_len as f64 * preview.hop_ms,
        score,
    })
}

/// 流す小節（譜面の小節の番号 `first` から `count` 小節）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bars {
    pub first: usize,
    pub count: usize,
}

impl Bars {
    /// 最後の小節の番号
    pub fn last(self) -> usize {
        self.first + self.count.max(1) - 1
    }
}

/// くり返す長さ（小節）の上限
pub const MAX_BARS: usize = 8;

/// 流す小節の数。4 小節か 8 小節にそろえる（フレーズはたいてい 4 の倍数なので）。選曲の音が 6 小節より
/// 長ければ 8 小節（15 秒の選曲の音は 120 BPM で 7 小節半。続きも同じフレーズのはず）、短ければ 4 小節
fn phrase_bars(n: usize) -> usize {
    if n >= 6 { MAX_BARS } else { 4 }
}

/// 時刻 [`start_ms`, `start_ms + len_ms`) を小節の区切りにそろえる。`bar_ms` は小節の頭の時刻
/// （小節 0 から順に、最後に曲の終わり）。頭は近い小節の頭に寄せる（選曲の音は小節の頭の少し前から
/// 始まることも、少し後から始まることもある）
pub fn snap(bar_ms: &[f64], start_ms: f64, len_ms: f64) -> Option<Bars> {
    let measures = bar_ms.len().checked_sub(1)?;
    if measures == 0 {
        return None;
    }
    let first = (0..measures).min_by(|&a, &b| {
        (bar_ms[a] - start_ms)
            .abs()
            .total_cmp(&(bar_ms[b] - start_ms).abs())
    })?;
    // 選曲の音の長さに収まる小節の数（最後の小節は 4 分の 1 まで、はみ出してもよい）
    let end = start_ms + len_ms;
    let mut n = 0;
    while first + n < measures {
        let (a, b) = (bar_ms[first + n], bar_ms[first + n + 1]);
        if b - (b - a) * 0.25 > end {
            break;
        }
        n += 1;
    }
    // 曲の終わりを越えたら、最後の小節の長さで数える
    if first + n == measures {
        let last = bar_ms[measures] - bar_ms[measures - 1];
        if last > 0.0 {
            n += ((end - bar_ms[measures]) / last + 0.25).floor().max(0.0) as usize;
        }
    }
    let count = phrase_bars(n).min(measures);
    // 曲の終わり近くで足りなければ、前へずらす
    Some(Bars {
        first: first.min(measures - count),
        count,
    })
}

/// 音符の多い所。`notes` は音符の時刻と重み（シンバルを重くすると、盛り上がる所を選びやすい）。
/// `bar_ms` は [`snap`] と同じ
pub fn busiest(bar_ms: &[f64], notes: &[(f64, f32)]) -> Option<Bars> {
    let measures = bar_ms.len().checked_sub(1)?;
    if measures == 0 || notes.is_empty() {
        return None;
    }
    let mut per_bar = vec![0.0f32; measures];
    for &(ms, w) in notes {
        let m = bar_ms.partition_point(|&t| t <= ms).saturating_sub(1);
        if let Some(v) = per_bar.get_mut(m) {
            *v += w;
        }
    }
    let count = MAX_BARS.min(measures);
    let (first, _) = (0..=measures - count)
        .map(|s| (s, per_bar[s..s + count].iter().sum::<f32>()))
        // 同じなら早いほう
        .fold(
            (0, f32::MIN),
            |best, (s, v)| if v > best.1 { (s, v) } else { best },
        );
    Some(Bars { first, count })
}

/// 聞かせたい音の 1 打
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    /// 曲の時刻（ミリ秒）
    pub ms: f64,
    /// 音の種類（呼ぶ側で決める。レーン、パート、音のファイルなど）。[`cover`] はこれを網羅するよう選ぶ
    pub key: u32,
    /// 重み（[`busiest`] で音符の多い所を選ぶとき）
    pub weight: f32,
}

/// 見せ場 `first` で鳴らない種類の音が鳴る所を、`bars` 小節ずつ `more` か所まで足す。
/// 新しい種類がいちばん多い所、同じなら新しい種類の打数が多い所、同じなら音符の多い所（重みの和）、
/// 同じなら早い所。もう足しても新しい種類が無ければそこまで。選んだ所どうしは重ならない。
/// 返すのは `first` を先頭に、足した所は曲の順。`bar_ms` は [`snap`] と同じ
pub fn cover(bar_ms: &[f64], first: Bars, marks: &[Mark], more: usize, bars: usize) -> Vec<Bars> {
    let mut out = vec![first];
    let measures = bar_ms.len().saturating_sub(1);
    let count = bars.min(measures);
    if count == 0 {
        return out;
    }
    // 小節ごとの、種類ごとの打数と、重みの和
    let mut per_bar: Vec<BTreeMap<u32, usize>> = vec![BTreeMap::new(); measures];
    let mut weight = vec![0.0f32; measures];
    for m in marks {
        let b = bar_ms.partition_point(|&t| t <= m.ms).saturating_sub(1);
        if b < measures {
            *per_bar[b].entry(m.key).or_default() += 1;
            weight[b] += m.weight;
        }
    }
    let keys = |b: Bars| -> BTreeMap<u32, usize> {
        let mut k = BTreeMap::new();
        for bar in per_bar.iter().skip(b.first).take(b.count) {
            for (&key, &n) in bar {
                *k.entry(key).or_default() += n;
            }
        }
        k
    };
    let mut heard: BTreeSet<u32> = keys(first).into_keys().collect();
    for _ in 0..more {
        let mut best: Option<(Bars, usize, usize, f32)> = None;
        for s in 0..=measures - count {
            let b = Bars { first: s, count };
            if out
                .iter()
                .any(|o| s < o.first + o.count && o.first < s + count)
            {
                continue;
            }
            let (mut fresh, mut hits) = (0, 0);
            for (k, n) in keys(b) {
                if !heard.contains(&k) {
                    fresh += 1;
                    hits += n;
                }
            }
            if fresh == 0 {
                continue;
            }
            let w: f32 = weight[s..s + count].iter().sum();
            let better = best.is_none_or(|(_, f, h, bw)| {
                (fresh, hits).cmp(&(f, h)).then(w.total_cmp(&bw)) == Ordering::Greater
            });
            if better {
                best = Some((b, fresh, hits, w));
            }
        }
        let Some((b, ..)) = best else {
            break;
        };
        heard.extend(keys(b).into_keys());
        out.push(b);
    }
    out[1..].sort_by_key(|b| b.first);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 8000;

    /// 音名 `notes`（440 Hz からの半音）の和音を `secs` 秒
    fn chord(notes: &[i32], secs: f64) -> Vec<f32> {
        let n = (f64::from(RATE) * secs) as usize;
        (0..n)
            .map(|i| {
                let t = i as f64 / f64::from(RATE);
                notes
                    .iter()
                    .map(|&k| {
                        let hz = 440.0 * 2f64.powf(f64::from(k) / 12.0);
                        (std::f64::consts::TAU * hz * t).sin() * 0.2
                    })
                    .sum::<f64>() as f32
            })
            .collect()
    }

    /// 4 つの和音を 2 秒ずつ（8 秒）
    fn progression(chords: &[&[i32]]) -> Vec<f32> {
        chords.iter().flat_map(|c| chord(c, 2.0)).collect()
    }

    fn chroma_of(samples: &[f32]) -> Chroma {
        let mut b = ChromaBuilder::new(RATE);
        // 少しずつ渡しても同じになる
        for part in samples.chunks(1000) {
            b.push(part);
        }
        b.finish()
    }

    /// 雑音（決まった種から）
    fn noise(n: usize, gain: f32) -> Vec<f32> {
        let mut x: u32 = 12345;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                ((x >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * gain
            })
            .collect()
    }

    #[test]
    fn the_preview_is_found_where_its_chords_are() {
        let a: &[i32] = &[0, 4, 7];
        let b: &[i32] = &[5, 9, 12];
        let c: &[i32] = &[7, 11, 14];
        let d: &[i32] = &[-3, 0, 4];
        let e: &[i32] = &[2, 5, 9];
        // 曲: 前奏（a e a e）、見せ場（b c d a）、終わり（e e a a）
        let mut song = progression(&[a, e, a, e]);
        song.extend(progression(&[b, c, d, a]));
        song.extend(progression(&[e, e, a, a]));
        // 選曲の音は見せ場に雑音（ドラムのつもり）を重ねたもの
        let mut preview = progression(&[b, c, d, a]);
        let hiss = noise(preview.len(), 0.3);
        for (s, n) in preview.iter_mut().zip(hiss) {
            *s += n;
        }
        let found = locate(&chroma_of(&preview), &chroma_of(&song)).unwrap();
        assert!((found.at_ms - 8000.0).abs() < 150.0, "{found:?}");
        assert!(found.score > MIN_SCORE, "{found:?}");
        assert!((found.len_ms - 7700.0).abs() < 400.0, "{found:?}");
    }

    #[test]
    fn a_different_song_does_not_match() {
        let song = progression(&[&[0, 4, 7], &[2, 5, 9], &[0, 4, 7], &[2, 5, 9]]);
        let mut long = song.clone();
        long.extend(&song);
        let other = progression(&[&[1, 6, 10], &[3, 8, 11]]);
        let found = locate(&chroma_of(&other), &chroma_of(&long)).unwrap();
        assert!(found.score < MIN_SCORE, "{found:?}");
    }

    #[test]
    fn too_short_or_silent_previews_are_not_compared() {
        let song = chroma_of(&progression(&[&[0, 4, 7], &[2, 5, 9]]));
        assert!(locate(&chroma_of(&chord(&[0, 4, 7], 1.0)), &song).is_none());
        assert!(locate(&chroma_of(&vec![0.0; 8000 * 4]), &song).is_none());
        // 曲より長い
        let long = chroma_of(&progression(&[&[0, 4, 7], &[2, 5, 9], &[0, 4, 7]]));
        assert!(locate(&long, &song).is_none());
    }

    /// 2 秒の小節が `n` 個
    fn bars(n: usize) -> Vec<f64> {
        (0..=n).map(|i| i as f64 * 2000.0).collect()
    }

    #[test]
    fn the_found_place_snaps_to_bars() {
        let b = bars(40);
        // 小節 20 の頭の 0.3 秒前から 16 秒 → 小節 20 から 8 小節
        assert_eq!(
            snap(&b, 39_700.0, 16_000.0),
            Some(Bars {
                first: 20,
                count: 8
            })
        );
        // 頭の 0.4 秒後から 15.6 秒（最後の小節が少し欠ける）も同じ
        assert_eq!(snap(&b, 40_400.0, 15_600.0).unwrap().first, 20);
        assert_eq!(snap(&b, 40_400.0, 15_600.0).unwrap().count, 8);
        // 15 秒（7 小節半）なら 8 小節、10 秒なら 4 小節
        assert_eq!(snap(&b, 39_700.0, 15_000.0).unwrap().count, 8);
        assert_eq!(snap(&b, 40_000.0, 10_000.0).unwrap().count, 4);
        // 30 秒でも 8 小節まで
        assert_eq!(snap(&b, 40_000.0, 30_000.0).unwrap().count, 8);
        // 4 秒しかなくても 4 小節
        assert_eq!(snap(&b, 40_000.0, 4_000.0).unwrap().count, 4);
    }

    #[test]
    fn near_the_end_the_bars_move_earlier() {
        let b = bars(10);
        assert_eq!(
            snap(&b, 16_000.0, 16_000.0),
            Some(Bars { first: 2, count: 8 })
        );
        // 曲が 3 小節しかなければ全部
        assert_eq!(
            snap(&bars(3), 0.0, 16_000.0),
            Some(Bars { first: 0, count: 3 })
        );
        assert_eq!(snap(&[0.0], 0.0, 1000.0), None);
    }

    #[test]
    fn the_busiest_bars_have_the_most_notes() {
        let b = bars(20);
        let mut notes = Vec::new();
        // どの小節にも 4 つ、小節 10〜13 だけ 16 個
        for m in 0..20 {
            let per = if (10..14).contains(&m) { 16 } else { 4 };
            for i in 0..per {
                notes.push((m as f64 * 2000.0 + i as f64 * 2000.0 / per as f64, 1.0));
            }
        }
        // 8 小節の窓は小節 10〜13 を含む中でいちばん早いもの
        assert_eq!(busiest(&b, &notes), Some(Bars { first: 6, count: 8 }));
        // 短い曲は全部
        assert_eq!(
            busiest(&bars(3), &[(100.0, 1.0)]),
            Some(Bars { first: 0, count: 3 })
        );
        assert_eq!(busiest(&b, &[]), None);
        assert_eq!(Bars { first: 6, count: 8 }.last(), 13);
    }

    /// 小節 `bars` の、種類 `key` の 4 分の音符
    fn quarter(bars: std::ops::Range<usize>, key: u32) -> Vec<Mark> {
        bars.flat_map(|m| {
            (0..4).map(move |i| Mark {
                ms: m as f64 * 2000.0 + i as f64 * 500.0,
                key,
                weight: 1.0,
            })
        })
        .collect()
    }

    #[test]
    fn more_parts_bring_the_sounds_not_heard_yet() {
        let b = bars(40);
        // 0: どこにでもある。1: 小節 8〜9 と 30〜31（30〜33 は 2 も）。2: 小節 30〜35。3: 小節 20 に 1 打だけ
        let mut marks = quarter(0..40, 0);
        marks.extend(quarter(8..10, 1));
        marks.extend(quarter(30..32, 1));
        marks.extend(quarter(30..36, 2));
        marks.push(Mark {
            ms: 40_000.0,
            key: 3,
            weight: 1.0,
        });
        let first = Bars {
            first: 10,
            count: 8,
        };
        let parts = cover(&b, first, &marks, 2, 4);
        // 新しい種類が 2 つ（1 と 2）の小節 30〜33、次に 3 のある小節 17〜20 は見せ場と重なるので 18〜21
        assert_eq!(
            parts,
            vec![
                first,
                Bars {
                    first: 18,
                    count: 4
                },
                Bars {
                    first: 30,
                    count: 4
                },
            ]
        );
        // 1 か所だけなら 2 つ入る所
        assert_eq!(cover(&b, first, &marks, 1, 4)[1].first, 30);
    }

    #[test]
    fn nothing_new_means_no_more_parts() {
        let b = bars(20);
        let marks = quarter(0..20, 0);
        let first = Bars { first: 4, count: 8 };
        assert_eq!(cover(&b, first, &marks, 2, 4), vec![first]);
        // 短い曲で、足せる所が無い
        let first = Bars { first: 0, count: 3 };
        assert_eq!(cover(&bars(3), first, &quarter(0..3, 1), 2, 4), vec![first]);
        assert_eq!(cover(&[0.0], first, &[], 2, 4), vec![first]);
    }
}
