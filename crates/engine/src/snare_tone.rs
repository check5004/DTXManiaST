//! スネアのレーンの音の響きを測り、クロススティックの音を見分ける。
//!
//! DTX にはリムのレーンが無く、譜面の作者はスネアのレーンにクロススティックの音を置く。
//! 音の名前は当てにならない（GM の 37 番の音を `Rimshot` と呼ぶ音源、ただのスネアに付いたひな形の見出し
//! `SE1 Side Stick` など）ので名前は見ず、音そのものを、その曲のふつうのスネア
//! （スネアのレーンで一番多く使う音）と比べて決める（[`cross_sticks`]）。
//!
//! クロススティックは、スティックを寝かせてリムだけを叩く「コッ」という音で、次のとおりのときだけそうとする
//! （[`SnareTone::is_cross_stick`]。迷う音は普通の音符のまま）。
//! - ヘッドを叩かないので、鳴り始めの胴鳴り（300 Hz より下）がふつうのスネアよりずっと弱い
//! - 一度だけ鳴る（手拍子は何度か続けて鳴る）
//! - 中域（300〜1,500 Hz）の木の鳴りが、高域（1,500〜6,000 Hz）より弱くない（スティック同士やクラベスは高域ばかり）
//! - 音程のある鳴りがある（手拍子やブラシは雑音）
//! - 鳴っている長さが、ふつうのスネアの 2.5 倍まで（響きの長い別のスネアを除く）
//!
//! リムショットは、強く叩いたスネアと響きで分けられないので見分けない（普通の音符。ヘッドでもリムでも合っている）。
//!
//! 数は、名前の分かるフリーのドラム音源（Hydrogen のキット、GM の音色 3 種、ドラムマシン）約 460 音で決めた。
//! 同じキットのスネアをふつうのスネアとして比べると、クロススティック 66 音のうち 44 音をクロススティックとし、
//! そうでない約 390 音のうちクロススティックとしたのは、手拍子 2 音（ドラムマシン）と細く響く別のスネア 2 音ほどだった。

use std::collections::HashSet;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

/// 鳴り始めの胴鳴りが、ふつうのスネアよりこれだけ弱い（dB）
const LOWER_THAN_MAIN_DB: f32 = 8.0;
/// 鳴り始めの胴鳴りの割合がこれより下（dB）
const LOW_AT_MOST_DB: f32 = -6.0;
/// 中域と高域の差がこれより上（dB）
const MID_AT_LEAST_DB: f32 = -3.0;
/// 音程のある鳴りの割合がこれより上（dB）
const TONAL_AT_LEAST_DB: f32 = -10.0;
/// 鳴っている長さが、ふつうのスネアのこの倍まで
const DECAY_AT_MOST: f32 = 2.5;

/// 1 つの音の響きの目安。どれも音の大きさによらない
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnareTone {
    /// 鳴り始め 20 ミリ秒の音のうち、300 Hz より下（胴鳴り）の割合（dB。0 が全部）
    pub low_db: f32,
    /// 鳴り始め 20 ミリ秒の、中域（300〜700・700〜1,500 Hz の強い方）と
    /// 高域（1,500〜3,000・3,000〜6,000 Hz の強い方）の差（dB）
    pub mid_db: f32,
    /// 一番大きい所の 3〜63 ミリ秒後の 300〜3,000 Hz のうち、まわりの 6 倍より強い周波数（音程のある鳴り）の割合（dB）
    pub tonal_db: f32,
    /// 鳴り始めてから鳴り直した山の数（1,000〜6,000 Hz の強さで、9 dB 下がってまた 9 dB 上がった山）。
    /// 手拍子は 2 以上
    pub bursts: u32,
    /// 一番大きい所から 30 dB 下がるまでのミリ秒
    pub decay_ms: f32,
}

impl SnareTone {
    /// 1 チャンネルの音 `mono`（`rate` は 1 秒の数）を測る。短すぎるか無音なら `None`
    pub fn measure(mono: &[f32], rate: u32) -> Option<Self> {
        let ms = |m: f32| (rate as f32 * m / 1000.0) as usize;
        if mono.len() < 512 {
            return None;
        }
        // 2 ミリ秒ごとの強さ（2 乗の平均）
        let hop = ms(2.0).max(1);
        let power: Vec<f32> = mono
            .chunks_exact(hop)
            .map(|c| c.iter().map(|v| v * v).sum::<f32>() / hop as f32)
            .collect();
        let (pk, &peak) = power.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
        if peak <= 1e-12 {
            return None;
        }
        let quiet = peak * 10f32.powf(-3.0);
        let below = power[pk..]
            .iter()
            .position(|&p| p < quiet)
            .unwrap_or(power.len() - pk);
        let decay_ms = below as f32 * 2.0;

        let mut fft = FftPlanner::<f32>::new();
        // 鳴り始め（一番大きい 2 ミリ秒の 2 ミリ秒前から 20 ミリ秒）の帯ごとの強さ
        let start = (pk * hop).saturating_sub(ms(2.0));
        let attack = &mono[start..(start + ms(20.0)).min(mono.len())];
        let (power_a, bin_hz) = spectrum(&mut fft, attack, rate, 256);
        let band = |lo: f32, hi: f32| -> f32 {
            power_a
                .iter()
                .enumerate()
                .filter(|(k, _)| (lo..hi).contains(&(*k as f32 * bin_hz)))
                .map(|(_, p)| p)
                .sum::<f32>()
                + 1e-18
        };
        let e = [
            band(60.0, 150.0),
            band(150.0, 300.0),
            band(300.0, 700.0),
            band(700.0, 1500.0),
            band(1500.0, 3000.0),
            band(3000.0, 6000.0),
            band(6000.0, 12000.0),
        ];
        let total: f32 = e.iter().sum();
        let low_db = db((e[0] + e[1]) / total);
        let mid_db = db(e[2].max(e[3]) / e[4].max(e[5]));

        Some(Self {
            low_db,
            mid_db,
            tonal_db: tonal_db(&mut fft, mono, rate, pk * hop),
            bursts: bursts(&mut fft, mono, rate),
            decay_ms,
        })
    }

    /// ふつうのスネア `main` と比べて、クロススティックの音か（決まりはモジュールの説明のとおり）
    pub fn is_cross_stick(&self, main: &SnareTone) -> bool {
        self.low_db <= main.low_db - LOWER_THAN_MAIN_DB
            && self.low_db <= LOW_AT_MOST_DB
            && self.bursts <= 1
            && self.mid_db >= MID_AT_LEAST_DB
            && self.tonal_db >= TONAL_AT_LEAST_DB
            && self.decay_ms <= main.decay_ms * DECAY_AT_MOST
    }
}

/// スネアのレーンの音ごとの（音の番号、音符の数、響き）から、クロススティックの音の番号。
/// ふつうのスネアは音符の一番多い音（同じ数なら番号の小さい方）。その響きが分からなければ何も選ばない
pub fn cross_sticks(sounds: &[(u16, usize, Option<SnareTone>)]) -> HashSet<u16> {
    let Some(&(main_wav, _, Some(main))) = sounds
        .iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
    else {
        return HashSet::new();
    };
    sounds
        .iter()
        .filter(|(w, _, tone)| *w != main_wav && tone.is_some_and(|t| t.is_cross_stick(&main)))
        .map(|(w, _, _)| *w)
        .collect()
}

fn db(ratio: f32) -> f32 {
    10.0 * ratio.max(1e-30).log10()
}

/// ハン窓をかけた `part` の周波数ごとの強さ（0 Hz からナイキストまで）と、1 つの幅（Hz）。
/// `part` が `min_len` より短ければ 0 を足す
fn spectrum(fft: &mut FftPlanner<f32>, part: &[f32], rate: u32, min_len: usize) -> (Vec<f32>, f32) {
    let n = part.len();
    let len = n.max(min_len);
    let mut buf: Vec<Complex<f32>> = (0..len)
        .map(|i| {
            let v = part.get(i).copied().unwrap_or(0.0);
            let w = if n > 1 && i < n {
                0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n - 1) as f32).cos()
            } else {
                0.0
            };
            Complex::new(v * w, 0.0)
        })
        .collect();
    fft.plan_fft_forward(len).process(&mut buf);
    let power = buf[..len / 2 + 1].iter().map(|c| c.norm_sqr()).collect();
    (power, rate as f32 / len as f32)
}

/// 一番大きい 2 ミリ秒（`peak` から）の 3〜63 ミリ秒後の、300〜3,000 Hz のうち音程のある鳴りの割合（dB）。
/// 周波数ごとの強さが、前後 150 Hz の中央値の 6 倍より強い所を音程のある鳴りとする（雑音はほとんど無い）。
/// 短すぎれば負の無限大
fn tonal_db(fft: &mut FftPlanner<f32>, mono: &[f32], rate: u32, peak: usize) -> f32 {
    let ms = |m: f32| (rate as f32 * m / 1000.0) as usize;
    let from = (peak + ms(3.0)).min(mono.len());
    let to = (peak + ms(63.0)).min(mono.len());
    let part = &mono[from..to];
    if part.len() < 256 {
        return f32::NEG_INFINITY;
    }
    let (power, bin_hz) = spectrum(fft, part, rate, 0);
    let half = ((150.0 / bin_hz) as usize).max(2);
    let (mut tonal, mut all) = (0.0f32, 0.0f32);
    let mut near = Vec::with_capacity(2 * half + 1);
    for (k, &p) in power.iter().enumerate() {
        let hz = k as f32 * bin_hz;
        if !(300.0..3000.0).contains(&hz) {
            continue;
        }
        near.clear();
        near.extend_from_slice(&power[k.saturating_sub(half)..(k + half + 1).min(power.len())]);
        near.sort_by(f32::total_cmp);
        let m = near.len();
        let median = if m % 2 == 1 {
            near[m / 2]
        } else {
            (near[m / 2 - 1] + near[m / 2]) * 0.5
        };
        all += p;
        if p > 6.0 * median {
            tonal += p;
        }
    }
    db((tonal + 1e-18) / (all + 1e-18))
}

/// 鳴り始めてから鳴り直した山の数。はじめの 400 ミリ秒の 1,000〜6,000 Hz だけを残し、
/// 強さを 1.5 ミリ秒でならして 0.5 ミリ秒ごとに見る。一番大きい所から 20 dB 下を超えた所から 60 ミリ秒のうち、
/// 9 dB 上がって 9 dB 下がった山で、一番大きい所から 15 dB 以内のものを数える
fn bursts(fft: &mut FftPlanner<f32>, mono: &[f32], rate: u32) -> u32 {
    let ms = |m: f32| (rate as f32 * m / 1000.0) as usize;
    let n = mono.len().min(ms(400.0));
    let mut buf: Vec<Complex<f32>> = mono[..n].iter().map(|&v| Complex::new(v, 0.0)).collect();
    fft.plan_fft_forward(n).process(&mut buf);
    let bin_hz = rate as f32 / n as f32;
    for (k, c) in buf.iter_mut().enumerate() {
        let hz = k.min(n - k) as f32 * bin_hz;
        if !(1000.0..6000.0).contains(&hz) {
            *c = Complex::new(0.0, 0.0);
        }
    }
    fft.plan_fft_inverse(n).process(&mut buf);
    let sq: Vec<f32> = buf
        .iter()
        .map(|c| (c.re / n as f32) * (c.re / n as f32))
        .collect();
    // 1.5 ミリ秒の幅でならす（真ん中に合わせる）
    let w = ms(1.5).max(1);
    let mut prefix = vec![0.0f64; n + 1];
    for (i, v) in sq.iter().enumerate() {
        prefix[i + 1] = prefix[i] + f64::from(*v);
    }
    let hop = ms(0.5).max(1);
    let level: Vec<f32> = (0..n)
        .step_by(hop)
        .map(|i| {
            let lo = i.saturating_sub(w / 2);
            let hi = (i + (w - 1) / 2 + 1).min(n);
            let mean = (prefix[hi] - prefix[lo]) / w as f64;
            db(mean as f32 + 1e-14)
        })
        .collect();
    let Some(top) = level.iter().copied().max_by(f32::total_cmp) else {
        return 0;
    };
    let Some(on) = level.iter().position(|&v| v > top - 20.0) else {
        return 0;
    };
    const DIP: f32 = 9.0;
    const WITHIN: f32 = 15.0;
    let mut count = 0;
    let mut valley = level[on];
    let mut rising: Option<f32> = None;
    for &v in level[on..].iter().take(120) {
        match rising {
            None => {
                valley = valley.min(v);
                if v - valley >= DIP {
                    rising = Some(v);
                }
            }
            Some(high) if v > high => rising = Some(v),
            Some(high) if high - v >= DIP => {
                if high > top - WITHIN {
                    count += 1;
                }
                rising = None;
                valley = v;
            }
            Some(_) => {}
        }
    }
    if rising.is_some_and(|high| high > top - WITHIN) {
        count += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// 減っていく正弦波（`hz` の高さ、`decay_ms` で 1/e、長さ 300 ミリ秒）を `at` ミリ秒から
    fn ping(hz: f32, decay_ms: f32, at: f32) -> Vec<f32> {
        (0..RATE as usize * 3 / 10)
            .map(|i| {
                let t = i as f32 / RATE as f32 - at / 1000.0;
                if t < 0.0 {
                    0.0
                } else {
                    (std::f32::consts::TAU * hz * t).sin() * (-t * 1000.0 / decay_ms).exp()
                }
            })
            .collect()
    }

    /// 決まった種から作る雑音（-1〜1）
    fn noise(len: usize, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..len)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                s as f32 / u32::MAX as f32 * 2.0 - 1.0
            })
            .collect()
    }

    fn mix(parts: &[(f32, Vec<f32>)]) -> Vec<f32> {
        let len = parts.iter().map(|p| p.1.len()).max().unwrap_or(0);
        (0..len)
            .map(|i| {
                parts
                    .iter()
                    .map(|(g, p)| g * p.get(i).unwrap_or(&0.0))
                    .sum()
            })
            .collect()
    }

    /// 雑音を `decay_ms` で減らしたもの（`at` ミリ秒から）
    fn hiss(decay_ms: f32, at: f32, seed: u32) -> Vec<f32> {
        let n = noise(RATE as usize * 3 / 10, seed);
        (0..n.len())
            .map(|i| {
                let t = i as f32 / RATE as f32 - at / 1000.0;
                if t < 0.0 {
                    0.0
                } else {
                    n[i] * (-t * 1000.0 / decay_ms).exp()
                }
            })
            .collect()
    }

    /// 胴鳴り（180 Hz）と響き線（雑音）のスネア
    pub(crate) fn snare() -> Vec<f32> {
        mix(&[(1.0, ping(180.0, 60.0, 0.0)), (0.25, hiss(50.0, 0.0, 7))])
    }

    /// 胴鳴りが弱く、中域（650・1,100 Hz）が鳴る「コッ」
    pub(crate) fn cross_stick() -> Vec<f32> {
        mix(&[
            (1.0, ping(650.0, 25.0, 0.0)),
            (0.6, ping(1100.0, 15.0, 0.0)),
            (0.05, ping(180.0, 30.0, 0.0)),
            (0.03, hiss(10.0, 0.0, 3)),
        ])
    }

    /// 1,500 Hz より上の雑音が 3 回続けて鳴る手拍子
    fn clap() -> Vec<f32> {
        let bright = |at, seed| {
            let n = hiss(8.0, at, seed);
            // 高域だけ残す（となりとの差）
            let mut out = vec![0.0; n.len()];
            for i in 1..n.len() {
                out[i] = n[i] - n[i - 1];
            }
            out
        };
        mix(&[
            (1.0, bright(0.0, 11)),
            (1.0, bright(12.0, 12)),
            (1.0, bright(24.0, 13)),
        ])
    }

    #[test]
    fn a_dry_knock_is_a_cross_stick_next_to_the_snare() {
        let main = SnareTone::measure(&snare(), RATE).unwrap();
        let knock = SnareTone::measure(&cross_stick(), RATE).unwrap();
        assert!(main.low_db > -3.0, "{main:?}");
        assert!(knock.is_cross_stick(&main), "{knock:?} / {main:?}");
        // ふつうのスネアどうしはクロススティックにしない
        assert!(!main.is_cross_stick(&main));
    }

    #[test]
    fn claps_and_noises_are_not_cross_sticks() {
        let main = SnareTone::measure(&snare(), RATE).unwrap();
        let clap = SnareTone::measure(&clap(), RATE).unwrap();
        assert!(clap.bursts >= 2, "{clap:?}");
        assert!(!clap.is_cross_stick(&main));
        // 高域ばかりの音（スティック同士）
        let tick = SnareTone::measure(&ping(5000.0, 10.0, 0.0), RATE).unwrap();
        assert!(tick.mid_db < MID_AT_LEAST_DB, "{tick:?}");
        assert!(!tick.is_cross_stick(&main));
        // 中域の雑音だけ（音程が無い）
        let thud = SnareTone::measure(&hiss(20.0, 0.0, 5), RATE).unwrap();
        assert!(thud.tonal_db < TONAL_AT_LEAST_DB, "{thud:?}");
    }

    #[test]
    fn the_main_snare_is_the_most_used_sound() {
        let main = SnareTone::measure(&snare(), RATE);
        let knock = SnareTone::measure(&cross_stick(), RATE);
        let got = cross_sticks(&[(1, 300, main), (2, 20, knock), (3, 5, main)]);
        assert_eq!(got, HashSet::from([2]));
        // クロススティックの音の方が多ければ、比べる相手がクロススティックになって何も選ばない
        assert!(cross_sticks(&[(1, 10, main), (2, 20, knock)]).is_empty());
        // ふつうのスネアが読めなければ何も選ばない
        assert!(cross_sticks(&[(1, 300, None), (2, 20, knock)]).is_empty());
        assert!(cross_sticks(&[]).is_empty());
    }

    #[test]
    fn silence_and_tiny_sounds_are_not_measured() {
        assert_eq!(SnareTone::measure(&[0.0; 4000], RATE), None);
        assert_eq!(SnareTone::measure(&[0.5; 100], RATE), None);
        assert_eq!(SnareTone::measure(&[], RATE), None);
    }
}
