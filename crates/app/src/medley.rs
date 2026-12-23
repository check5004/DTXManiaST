//! 曲の何か所かを小節の区切りで抜き出し、つないでくり返す試聴。
//!
//! 1 か所だけでは、その曲で鳴る音（タム・ライド・チャイナ…）がそろわないことが多い。見せ場（選曲で流れる所、
//! 見つからなければ音符の多い所）を先頭に、まだ鳴っていない種類の音が鳴る所を足して（[`highlight::cover`]）、
//! 続けて流す。キットを選ぶとき（[`crate::kit_demo`]）に使う。
//!
//! ほかの画面（ミキサーなど）から使うとき:
//! 1. [`choose`] で抜き出す所を決める。網羅したい音の種類は [`Mark`] の `key` で呼ぶ側が決める
//! 2. [`Medley::new`] でくり返しの中の並びにする（曲の時刻とくり返しの時刻の対応は [`Medley::place`]・
//!    [`Medley::song_ms`]、小節の頭は [`Medley::bars_ms`]）
//! 3. [`Medley::render`] で BGM を作る（区間ごとの音は呼ぶ側の関数で作る。混ぜる音符も呼ぶ側で決める）
//! 4. [`crate::sfx::Sfx::play_loop`] で流す。くり返しの頭の時刻は [`crate::sfx::Sfx::take_loop_starts`]
//!
//! つなぎ目: BGM は 1 拍ほどのクロスフェード（小節の頭を真ん中に、同じ大きさに聞こえるよう sin と cos）。
//! ドラムの音符は小節の頭で切り替える（区間の音符は `from_ms` 以上 `to_ms` 未満だけ）。曲の中で続いている
//! 区間どうし（前の区間の終わり＝次の区間の頭）はそのままつなぐ。くり返しの終わりから頭へも同じ。

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Result, anyhow};

use crate::audio::{Sound, load_sound};
use crate::chart_sound::AutoVoice;
use crate::highlight::{self, ChromaBuilder};
pub use crate::highlight::{Bars, Mark};
use crate::stretch::mix_bgm;

/// 見せ場のほかに足す区間の数の上限
pub const MORE: usize = 2;
/// 足す区間の長さ（小節）
pub const MORE_BARS: usize = 4;
/// つなぎ目のクロスフェードの長さ（1 拍。この範囲にそろえる。ミリ秒）
const FADE_MIN_MS: f64 = 150.0;
const FADE_MAX_MS: f64 = 500.0;
/// 曲の音を一度に作る長さ（見せ場を探すとき）
const CHUNK_MS: f64 = 10_000.0;

/// 見せ場をどう決めたか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// 選曲で流れる所
    Preview,
    /// 選曲で流れる所が見つからないので、音符の多い所
    Busiest,
}

/// 曲の BGM（自動で鳴らす音）。見せ場を探すのに使う
pub struct Bgm<'a> {
    pub voices: &'a [AutoVoice],
    pub sounds: &'a HashMap<u16, Sound>,
    pub rate: u32,
}

impl Bgm<'_> {
    /// 曲の時刻 [`from_ms`, `to_ms`) の音（ステレオ）
    pub fn mix(&self, from_ms: f64, to_ms: f64) -> Vec<f32> {
        mix_bgm(self.voices, self.sounds, self.rate, from_ms, to_ms)
    }

    /// 鳴り終わる時刻（ミリ秒）
    fn end_ms(&self) -> f64 {
        let per_ms = f64::from(self.rate) / 1000.0;
        self.voices
            .iter()
            .filter_map(|v| {
                let s = self.sounds.get(&v.wav)?;
                let len = v.len_ms.unwrap_or(f64::INFINITY);
                Some(v.ms + (s.frames() as f64 / per_ms).min(len))
            })
            .fold(0.0, f64::max)
    }
}

/// 選曲の音 `preview` が、曲の音 `bgm` のどこに当たるか
pub fn find_preview(preview: &Path, bgm: &Bgm) -> Result<highlight::Found> {
    let sound = load_sound(preview, bgm.rate)?;
    let mut p = ChromaBuilder::new(bgm.rate);
    p.push_stereo(sound.samples());
    drop(sound);
    let end = bgm.end_ms();
    let mut s = ChromaBuilder::new(bgm.rate);
    let mut at = 0.0;
    while at < end {
        let to = (at + CHUNK_MS).min(end);
        s.push_stereo(&bgm.mix(at, to));
        at = to;
    }
    highlight::locate(&p.finish(), &s.finish())
        .ok_or_else(|| anyhow!("the preview is too short or silent to compare"))
}

/// 抜き出す所を決める（時間がかかる。別のスレッドで呼ぶ）。見せ場は選曲の音 `preview` が当たる所
/// （その中の `marks` が `min_marks` より少なければ、音符の多い所）。そのあとに、見せ場で鳴らない種類の
/// 音が鳴る所を [`MORE`] か所まで足す。`bar_ms` は小節の頭の時刻（小節 0 から順に、最後に曲の終わり）。
/// 小節が無いか、選曲の音が見つからず `marks` も無ければ None
pub fn choose(
    preview: Option<&Path>,
    bgm: &Bgm,
    bar_ms: &[f64],
    marks: &[Mark],
    min_marks: usize,
) -> Option<(Vec<Bars>, How)> {
    let in_bars = |b: Bars| {
        let (from, to) = (bar_ms[b.first], bar_ms[b.first + b.count]);
        marks.iter().filter(|m| (from..to).contains(&m.ms)).count()
    };
    let found = preview.and_then(|p| match find_preview(p, bgm) {
        Ok(f) => {
            log::info!(
                "medley: 選曲の音 {} は {:.0} ms から（一致 {:.2}、長さ {:.0} ms）",
                p.display(),
                f.at_ms,
                f.score,
                f.len_ms
            );
            (f.score >= highlight::MIN_SCORE)
                .then(|| highlight::snap(bar_ms, f.at_ms, f.len_ms))
                .flatten()
        }
        Err(e) => {
            log::warn!("medley: {}: {e:#}", p.display());
            None
        }
    });
    let (first, how) = match found.filter(|&b| in_bars(b) >= min_marks) {
        Some(b) => (b, How::Preview),
        None => {
            let weights: Vec<(f64, f32)> = marks.iter().map(|m| (m.ms, m.weight)).collect();
            (highlight::busiest(bar_ms, &weights)?, How::Busiest)
        }
    };
    Some((highlight::cover(bar_ms, first, marks, MORE, MORE_BARS), how))
}

/// くり返しの中の 1 区間
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub bars: Bars,
    /// 曲の時刻（ミリ秒）。区間は [`from_ms`, `to_ms`)
    pub from_ms: f64,
    pub to_ms: f64,
    /// くり返しの頭からの時刻（ミリ秒）
    pub at_ms: f64,
}

/// 何か所かをつないだくり返し
#[derive(Debug, Clone, PartialEq)]
pub struct Medley {
    /// 流す順
    pub parts: Vec<Part>,
    /// くり返し 1 回の長さ（ミリ秒）
    pub len_ms: f64,
    /// つなぎ目のクロスフェードの長さ（ミリ秒。小節の頭の前後に半分ずつ）
    pub fade_ms: f64,
}

impl Medley {
    /// 区間 `parts` をこの順につなぐ。`bar_ms` は [`choose`] と同じ。区間が無いか、曲の外なら None
    pub fn new(bar_ms: &[f64], parts: &[Bars]) -> Option<Medley> {
        let measures = bar_ms.len().checked_sub(1)?;
        let mut out = Vec::with_capacity(parts.len());
        let mut at = 0.0;
        // 1 拍（4 分の 4 拍子として）と、いちばん短い区間の半分
        let (mut beat, mut limit) = (f64::INFINITY, f64::INFINITY);
        for &b in parts {
            if b.count == 0 || b.first + b.count > measures {
                return None;
            }
            let (from, to) = (bar_ms[b.first], bar_ms[b.first + b.count]);
            if to <= from {
                return None;
            }
            out.push(Part {
                bars: b,
                from_ms: from,
                to_ms: to,
                at_ms: at,
            });
            at += to - from;
            beat = beat.min((bar_ms[b.first + 1] - from) / 4.0);
            limit = limit.min((to - from) / 2.0);
        }
        if out.is_empty() {
            return None;
        }
        Some(Medley {
            parts: out,
            len_ms: at,
            fade_ms: beat.clamp(FADE_MIN_MS, FADE_MAX_MS).min(limit),
        })
    }

    /// 曲の時刻 `song_ms` の音符を鳴らす、くり返しの中の時刻（どの区間にも入らなければ None）
    pub fn place(&self, song_ms: f64) -> Option<f64> {
        self.parts
            .iter()
            .find(|p| (p.from_ms..p.to_ms).contains(&song_ms))
            .map(|p| p.at_ms + song_ms - p.from_ms)
    }

    /// くり返しの中の時刻 `loop_ms`（1 回の長さで回す）に当たる、曲の時刻と区間の番号
    // キット選びでは使わない。ミキサーの試聴（譜面の音をアプリが鳴らす）で使う
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn song_ms(&self, loop_ms: f64) -> (f64, usize) {
        let t = loop_ms.rem_euclid(self.len_ms.max(f64::MIN_POSITIVE));
        let i = self
            .parts
            .partition_point(|p| p.at_ms <= t)
            .saturating_sub(1);
        let p = &self.parts[i];
        (p.from_ms + t - p.at_ms, i)
    }

    /// 小節の頭（くり返しの頭からのミリ秒、最初は 0）
    pub fn bars_ms(&self, bar_ms: &[f64]) -> Vec<f64> {
        self.parts
            .iter()
            .flat_map(|p| {
                bar_ms[p.bars.first..p.bars.first + p.bars.count]
                    .iter()
                    .map(move |ms| p.at_ms + ms - p.from_ms)
            })
            .collect()
    }

    /// 区間 `i` の頭が、前の区間（最初の区間なら最後の区間）の終わりと曲の中で続いている
    fn joined(&self, i: usize) -> bool {
        let n = self.parts.len();
        let prev = &self.parts[(i + n - 1) % n];
        n > 1 && prev.bars.first + prev.bars.count == self.parts[i].bars.first
    }

    /// くり返し 1 回分の BGM（ステレオ、サンプリング周波数 `rate`）。`bgm(from_ms, to_ms)` は曲の時刻の
    /// 音を返す関数（つなぎ目のフェードのぶん、区間の前後に少しはみ出して呼ぶ。曲の外は無音でよい）。
    /// 頭から終わりまですき間なくくり返せる（終わりのつなぎ目のフェードは頭に重ねてある）
    pub fn render(&self, rate: u32, mut bgm: impl FnMut(f64, f64) -> Vec<f32>) -> Vec<f32> {
        let per_ms = f64::from(rate) / 1000.0;
        let total = (self.len_ms * per_ms).round() as usize;
        let mut out = vec![0.0f32; total * 2];
        if total == 0 {
            return out;
        }
        let half = (self.fade_ms / 2.0 * per_ms).round() as usize;
        let starts: Vec<usize> = self
            .parts
            .iter()
            .map(|p| ((p.at_ms * per_ms).round() as usize).min(total))
            .collect();
        let n = self.parts.len();
        for (i, p) in self.parts.iter().enumerate() {
            let begin = starts[i];
            let end = starts.get(i + 1).copied().unwrap_or(total);
            let lead = if self.joined(i) { 0 } else { half };
            let tail = if self.joined((i + 1) % n) { 0 } else { half };
            let frames = end - begin + lead + tail;
            let from = p.from_ms - lead as f64 / per_ms;
            let mut src = bgm(from, from + frames as f64 / per_ms);
            src.resize(frames * 2, 0.0);
            for k in 0..frames {
                let g = crossfade(k, frames, lead, tail);
                let at = (begin as i64 - lead as i64 + k as i64).rem_euclid(total as i64) as usize;
                out[at * 2] += src[k * 2] * g;
                out[at * 2 + 1] += src[k * 2 + 1] * g;
            }
        }
        out
    }
}

/// `frames` フレームの区間の `k` フレーム目の音量。頭の `2 * lead` と終わりの `2 * tail` フレームで
/// 上げ下げする（前後の区間の同じ所と足して同じ大きさに聞こえるよう sin と cos）
fn crossfade(k: usize, frames: usize, lead: usize, tail: usize) -> f32 {
    let quarter = std::f32::consts::FRAC_PI_2;
    if k < 2 * lead {
        (quarter * (k as f32 + 0.5) / (2 * lead) as f32).sin()
    } else if tail > 0 && k + 2 * tail >= frames {
        (quarter * ((frames - k) as f32 - 0.5) / (2 * tail) as f32).sin()
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 小節の頭（1 小節 2 秒、`n` 小節）
    fn bars(n: usize) -> Vec<f64> {
        (0..=n).map(|i| i as f64 * 2000.0).collect()
    }

    fn b(first: usize, count: usize) -> Bars {
        Bars { first, count }
    }

    #[test]
    fn parts_line_up_in_the_loop() {
        let m = Medley::new(&bars(40), &[b(20, 8), b(4, 4), b(32, 4)]).unwrap();
        assert_eq!(m.len_ms, 32_000.0);
        assert_eq!(m.parts[1].at_ms, 16_000.0);
        assert_eq!(m.parts[1].from_ms, 8_000.0);
        assert_eq!(m.parts[2].at_ms, 24_000.0);
        // 1 拍
        assert_eq!(m.fade_ms, 500.0);
        // 曲の時刻 → くり返しの時刻
        assert_eq!(m.place(40_000.0), Some(0.0));
        assert_eq!(m.place(9_000.0), Some(17_000.0));
        assert_eq!(m.place(64_000.0), Some(24_000.0));
        // 区間の終わりちょうどは次の区間（ここではどこにも入らない）
        assert_eq!(m.place(56_000.0), None);
        assert_eq!(m.place(0.0), None);
        // くり返しの時刻 → 曲の時刻
        assert_eq!(m.song_ms(17_000.0), (9_000.0, 1));
        assert_eq!(m.song_ms(32_000.0 + 500.0), (40_500.0, 0));
        assert_eq!(m.song_ms(31_999.0), (71_999.0, 2));
        // 小節の頭
        let bm = m.bars_ms(&bars(40));
        assert_eq!(bm.len(), 16);
        assert_eq!(&bm[..2], &[0.0, 2000.0]);
        assert_eq!(&bm[8..10], &[16_000.0, 18_000.0]);
        assert_eq!(bm[15], 30_000.0);
        // 曲の外、空
        assert_eq!(Medley::new(&bars(10), &[b(8, 4)]), None);
        assert_eq!(Medley::new(&bars(10), &[]), None);
    }

    #[test]
    fn the_fade_is_a_beat() {
        // 1 小節 1 秒（BPM 240）なら 1 拍 250 ms。速すぎても 150 ms
        let fast: Vec<f64> = (0..=20).map(|i| i as f64 * 1000.0).collect();
        assert_eq!(Medley::new(&fast, &[b(0, 4)]).unwrap().fade_ms, 250.0);
        let faster: Vec<f64> = (0..=20).map(|i| i as f64 * 400.0).collect();
        assert_eq!(Medley::new(&faster, &[b(0, 4)]).unwrap().fade_ms, 150.0);
    }

    /// 曲の時刻をそのまま音の値にする BGM（左右とも。ミリ秒）
    fn clock(rate: u32) -> impl FnMut(f64, f64) -> Vec<f32> {
        move |from, to| {
            let per_ms = f64::from(rate) / 1000.0;
            let n = ((to - from) * per_ms).round() as usize;
            (0..n)
                .flat_map(|i| {
                    let ms = (from + i as f64 / per_ms) as f32;
                    [ms, ms]
                })
                .collect()
        }
    }

    #[test]
    fn the_bgm_follows_the_parts() {
        let rate = 1000;
        let bm = bars(40);
        let m = Medley::new(&bm, &[b(20, 2), b(4, 2)]).unwrap();
        let out = m.render(rate, clock(rate));
        assert_eq!(out.len(), 8000 * 2);
        // フェードの外は曲の時刻そのまま
        assert_eq!(out[1000 * 2], 41_000.0);
        assert_eq!(out[5000 * 2 + 1], 9_000.0);
        // つなぎ目（4 秒目）の前後 250 ms は両方が混ざる。真ん中はほぼ同じ割合
        let mid = out[4000 * 2];
        let (outgoing, incoming) = (44_000.0f32, 8_000.0f32);
        let g = std::f32::consts::FRAC_1_SQRT_2;
        assert!((mid - (outgoing + incoming) * g).abs() < 100.0, "{mid}");
        // くり返しの頭にも、最後の区間の終わりが重なる
        let g0 = (std::f32::consts::FRAC_PI_2 * 250.5 / 500.0).sin();
        let expect = 40_000.0 * g0 + 12_000.0 * (1.0 - g0 * g0).sqrt();
        assert!((out[0] - expect).abs() < 100.0, "{} {expect}", out[0]);
    }

    #[test]
    fn joined_parts_are_not_faded() {
        let rate = 1000;
        let bm = bars(40);
        // 小節 4〜5 のあとに小節 6〜7 なら、曲のとおりにつながる
        let m = Medley::new(&bm, &[b(4, 2), b(6, 2), b(20, 2)]).unwrap();
        let out = m.render(rate, clock(rate));
        for f in 3900..4100 {
            assert_eq!(out[f * 2], 8000.0 + f as f32, "{f}");
        }
        // そのほかのつなぎ目はフェード
        assert_ne!(out[8000 * 2], 40_000.0);
    }

    #[test]
    fn a_single_part_loops_with_a_fade() {
        let rate = 1000;
        let bm = bars(40);
        let m = Medley::new(&bm, &[b(10, 4)]).unwrap();
        let out = m.render(rate, clock(rate));
        assert_eq!(out.len(), 8000 * 2);
        assert_eq!(out[4000 * 2], 24_000.0);
        // 終わりと頭は、区間の終わりのあとと頭の前が重なる
        assert!(out[0] > 0.0 && out[0] != 20_000.0);
        let c = crossfade(0, 1000, 250, 250);
        assert!(c > 0.0 && c < 0.01);
        let c = crossfade(999, 1000, 250, 250);
        assert!(c > 0.0 && c < 0.01);
        assert_eq!(crossfade(1000, 2000, 250, 250), 1.0);
        assert_eq!(crossfade(0, 1000, 0, 0), 1.0);
    }
}
