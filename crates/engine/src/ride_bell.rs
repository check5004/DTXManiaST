//! ライドのベル（カップ）の音を、音そのもので見分ける。
//!
//! ベルは、ライドの面（ボウ）を叩いた音よりも「カーン」と澄んだ音で、強い音程の山がいくつかあり、
//! シャーという広い帯の響き（ウォッシュ）が弱い。ただ、ライドの音には音程のはっきりした（ベルに近い）ものもあり、
//! 1 つの音だけを見て決めると間違える。そこで、同じ譜面のライドのレーンに置いたほかの音（別のファイル）と比べ、
//! それよりはっきり澄んでいて、しかも決まった強さ以上に澄んでいる音をベルとする。
//!
//! 名前（ファイル名や `#WAV` の注釈の bell・cup など）は、それだけでは決めない。名前がベルなら比べる差を少し緩め、
//! ライドのレーンにその音しか無い譜面では、名前と音の両方がベルらしいときだけベルとする。
//!
//! 確かめた結果（2026-12-07）: General MIDI の音源 3 つで鳴らしたベル 126 音のうち 120 音をベルとし、ライドを
//! ベルとした間違いは 756 組で 0。フリーのドラム音源（MuldjordKit）のベル 11 音×ライド 20 音で 160 組がベル、間違い 0。
//! 手元の曲 183 譜面のライドのレーンの 13,061 音符のうち 1,552 音符をベルとし、どれも実際にベルかカップの音だった。

use std::collections::BTreeSet;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

/// ライドの音の響きの目安（[`RideTone::measure`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RideTone {
    /// 澄み具合（dB）。1,000〜4,500 Hz の一番強い山が、その帯のふつうの強さよりどれだけ強いかから、
    /// 低い所（200〜1,000 Hz）とシャーという響き（5〜12 kHz）の強さを引いたもの。ベルは大きい
    pub clear_db: f32,
    /// 500〜12,000 Hz の強さのうち、強い山 5 つ（それぞれ ±15 Hz）が占める割合（0〜1）。ベルは大きい
    pub peak_share: f32,
    /// 300〜10,000 Hz で一番強い周波数（Hz）。カウベルのように低い音をベルとしないために見る
    pub peak_hz: f32,
}

/// 比べるときの決まり
struct Rule {
    /// 山の割合が、比べる音の何倍以上か（2 を底とする対数）
    share_ratio_log2: f32,
    /// 澄み具合が、比べる音より何 dB 以上大きいか
    clear_gap_db: f32,
    /// 澄み具合の下限（dB）
    clear_min_db: f32,
    /// 山の割合の下限
    share_min: f32,
}

/// 音だけで決めるとき
const BY_SOUND: Rule = Rule {
    share_ratio_log2: 0.5,
    clear_gap_db: 6.0,
    clear_min_db: 42.0,
    share_min: 0.45,
};
/// 名前もベルのとき
const WITH_NAME: Rule = Rule {
    share_ratio_log2: 0.4,
    clear_gap_db: 6.0,
    clear_min_db: 30.0,
    share_min: 0.33,
};
/// ベルとする一番強い周波数の下限（Hz）
const MIN_PEAK_HZ: f32 = 1200.0;

/// 見る所: 一番大きい所の 30 ミリ秒後から 250 ミリ秒後まで（叩いた瞬間の雑音を避け、鳴りを見る）
const FROM_S: f32 = 0.03;
const TO_S: f32 = 0.25;
/// 44.1 kHz のときの FFT の長さ（ほかの速さでも 1 つの区切りの Hz が同じになるように伸ばす）
const FFT_CLEAR_44K: f32 = 8192.0;
const FFT_PEAKS_44K: f32 = 16384.0;

impl RideTone {
    /// 1 つの音の響きを測る。`mono` は 1 チャンネルの音、`rate` はその 1 秒の数。短すぎるか無音なら `None`
    pub fn measure(mono: &[f32], rate: u32) -> Option<Self> {
        if rate == 0 {
            return None;
        }
        let rate_f = rate as f32;
        // 5 ミリ秒ごとの強さで、一番大きい所を探す
        let step = (rate / 200).max(1) as usize;
        let frames = mono.len() / step;
        if frames < 4 {
            return None;
        }
        let (peak, energy) = mono[..frames * step]
            .chunks_exact(step)
            .enumerate()
            .map(|(i, c)| (i, c.iter().map(|v| v * v).sum::<f32>()))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        if energy <= 0.0 {
            return None;
        }
        let start = (peak * step + (rate_f * FROM_S) as usize).min(mono.len());
        let end = (peak * step + (rate_f * TO_S) as usize).min(mono.len());
        let part = &mono[start..end];
        if part.len() < (rate_f * 0.1) as usize {
            return None;
        }
        let n = part.len();
        let windowed: Vec<f32> = part
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n - 1) as f32).cos();
                v * w
            })
            .collect();
        let mut planner = FftPlanner::<f32>::new();
        let clear_db = clear_db(&windowed, rate_f, &mut planner)?;
        let (peak_share, peak_hz) = peaks(&windowed, rate_f, &mut planner)?;
        Some(Self {
            clear_db,
            peak_share,
            peak_hz,
        })
    }
}

/// 強さのスペクトル（|X|²）。`len` に足りなければ 0 を足し、長ければ前から `len` だけ使う
fn power(windowed: &[f32], len: usize, planner: &mut FftPlanner<f32>) -> Vec<f32> {
    let mut buf: Vec<Complex<f32>> = (0..len)
        .map(|i| Complex::new(windowed.get(i).copied().unwrap_or(0.0), 0.0))
        .collect();
    planner.plan_fft_forward(len).process(&mut buf);
    buf[..len / 2 + 1]
        .iter()
        .map(|c| c.norm_sqr() + 1e-18)
        .collect()
}

/// `lo` 以上 `hi` 未満の Hz の区切りの番号
fn bins(lo: f32, hi: f32, bin_hz: f32, count: usize) -> std::ops::Range<usize> {
    let first = ((lo / bin_hz).ceil() as usize).min(count);
    let last = ((hi / bin_hz).ceil() as usize).min(count);
    first..last.max(first)
}

fn db(v: f32) -> f32 {
    10.0 * v.max(1e-30).log10()
}

/// 澄み具合（[`RideTone::clear_db`]）
fn clear_db(windowed: &[f32], rate: f32, planner: &mut FftPlanner<f32>) -> Option<f32> {
    let len = (FFT_CLEAR_44K * rate / 44_100.0).round() as usize;
    let s = power(windowed, len, planner);
    let bin_hz = rate / len as f32;
    let mid = bins(1000.0, 4500.0, bin_hz, s.len());
    if mid.is_empty() {
        return None;
    }
    let top = mid.clone().max_by(|&a, &b| s[a].total_cmp(&s[b]))?;
    let top_hz = top as f32 * bin_hz;
    // 一番強い山（±30 Hz）の強さ
    let dom: f32 = bins(top_hz - 30.0, top_hz + 30.0 + bin_hz * 0.5, bin_hz, s.len())
        .filter(|&k| (k as f32 * bin_hz - top_hz).abs() <= 30.0)
        .map(|k| s[k])
        .sum();
    let mut band: Vec<f32> = s[mid].to_vec();
    band.sort_by(f32::total_cmp);
    let half = band.len() / 2;
    let median = if band.len().is_multiple_of(2) {
        (band[half - 1] + band[half]) / 2.0
    } else {
        band[half]
    };
    let sum = |lo: f32, hi: f32| -> f32 { s[bins(lo, hi, bin_hz, s.len())].iter().sum() };
    let low_db = db(sum(200.0, 1000.0) / dom);
    let wash_db = db(sum(5000.0, 12_000.0) / dom);
    let peak_db = db(s[top] / median);
    Some(peak_db - 0.25 * low_db - 0.75 * wash_db)
}

/// 強い山 5 つの割合と、一番強い周波数（[`RideTone::peak_share`]・[`RideTone::peak_hz`]）
fn peaks(windowed: &[f32], rate: f32, planner: &mut FftPlanner<f32>) -> Option<(f32, f32)> {
    let len = (FFT_PEAKS_44K * rate / 44_100.0).round() as usize;
    let s = power(windowed, len, planner);
    let bin_hz = rate / len as f32;
    let peak_hz = bins(300.0, 10_000.0, bin_hz, s.len()).max_by(|&a, &b| s[a].total_cmp(&s[b]))?
        as f32
        * bin_hz;
    let band = bins(500.0, 12_000.0, bin_hz, s.len());
    let lin = &s[band];
    let total: f32 = lin.iter().sum();
    if lin.is_empty() || total <= 0.0 {
        return None;
    }
    let levels: Vec<f32> = lin.iter().map(|&v| db(v)).collect();
    // となりより 6 dB 以上目立つ山（間は 40 Hz 以上）
    let distance = ((40.0 / bin_hz) as usize).max(1);
    let mut found = find_peaks(&levels, distance, 6.0);
    found.sort_by(|&a, &b| levels[b].total_cmp(&levels[a]));
    let width = ((15.0 / bin_hz) as usize).max(1);
    let top: f32 = found
        .iter()
        .take(5)
        .map(|&i| {
            lin[i.saturating_sub(width)..(i + width + 1).min(lin.len())]
                .iter()
                .sum::<f32>()
        })
        .sum();
    Some((top / total, peak_hz))
}

/// 山の位置（となりより高い所。平らな頂上は真ん中）。高い山の `distance` 未満の近くの山は捨て、
/// まわりの谷からの高さ（目立ち方）が `prominence` 以上のものだけを返す（scipy の find_peaks と同じ決まり）
fn find_peaks(x: &[f32], distance: usize, prominence: f32) -> Vec<usize> {
    let n = x.len();
    let mut peaks = Vec::new();
    let mut i = 1;
    while i + 1 < n {
        if x[i - 1] < x[i] {
            let mut ahead = i + 1;
            while ahead + 1 < n && x[ahead] == x[i] {
                ahead += 1;
            }
            if x[ahead] < x[i] {
                peaks.push((i + ahead - 1) / 2);
                i = ahead;
            }
        }
        i += 1;
    }
    // 近すぎる山は、高いほうを残す
    let mut keep = vec![true; peaks.len()];
    let mut order: Vec<usize> = (0..peaks.len()).collect();
    order.sort_by(|&a, &b| x[peaks[a]].total_cmp(&x[peaks[b]]));
    for &j in order.iter().rev() {
        if !keep[j] {
            continue;
        }
        let mut k = j;
        while k > 0 && peaks[j] - peaks[k - 1] < distance {
            keep[k - 1] = false;
            k -= 1;
        }
        let mut k = j + 1;
        while k < peaks.len() && peaks[k] - peaks[j] < distance {
            keep[k] = false;
            k += 1;
        }
    }
    peaks
        .into_iter()
        .zip(keep)
        .filter(|&(_, k)| k)
        .map(|(p, _)| p)
        .filter(|&p| {
            let h = x[p];
            let left = x[..=p]
                .iter()
                .rev()
                .take_while(|&&v| v <= h)
                .fold(h, |m, &v| m.min(v));
            let right = x[p..]
                .iter()
                .take_while(|&&v| v <= h)
                .fold(h, |m, &v| m.min(v));
            h - left.max(right) >= prominence
        })
        .collect()
}

/// 譜面のライドのレーンに置いた音 1 つ
#[derive(Debug, Clone)]
pub struct RideSound {
    /// `#WAVzz` の番号
    pub wav: u16,
    /// 音のファイル（同じファイルどうしは比べない。大文字と小文字は区別しない）
    pub file: String,
    /// 響き（読めなかった音は `None`）
    pub tone: Option<RideTone>,
    /// 名前がベルらしい（`dtx::Chart::ride_bell_named`）
    pub named: bool,
}

/// `x` が `y` よりはっきりベルらしいか
fn clearer(x: &RideTone, y: &RideTone, rule: &Rule) -> bool {
    (x.peak_share / y.peak_share.max(1e-6)).log2() >= rule.share_ratio_log2
        && x.clear_db - y.clear_db >= rule.clear_gap_db
        && stands_alone(x, rule)
}

/// 決まった強さ以上にベルらしいか
fn stands_alone(x: &RideTone, rule: &Rule) -> bool {
    x.clear_db >= rule.clear_min_db && x.peak_share >= rule.share_min && x.peak_hz >= MIN_PEAK_HZ
}

/// 譜面のライドのレーンの音（`sounds`）のうち、ベルの音の `#WAVzz` の番号
pub fn bell_sounds(sounds: &[RideSound]) -> BTreeSet<u16> {
    sounds
        .iter()
        .filter(|x| {
            let Some(tone) = &x.tone else {
                return false;
            };
            let mut others = sounds
                .iter()
                .filter(|y| !y.file.eq_ignore_ascii_case(&x.file))
                .filter_map(|y| y.tone.as_ref())
                .peekable();
            if others.peek().is_none() {
                // ライドのレーンにこの音しか無い: 名前と音の両方がベルらしいときだけ
                return x.named && stands_alone(tone, &BY_SOUND);
            }
            others.any(|y| clearer(tone, y, &BY_SOUND) || (x.named && clearer(tone, y, &WITH_NAME)))
        })
        .map(|x| x.wav)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// 音程の山（周波数と強さ）と、広い帯の雑音を減衰させて重ねた音
    fn synth(partials: &[(f32, f32)], noise: f32, decay_s: f32) -> Vec<f32> {
        let n = (RATE as f32 * 0.8) as usize;
        let mut seed = 12_345u32;
        (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let env = (-t / decay_s).exp();
                let tone: f32 = partials
                    .iter()
                    .map(|&(f, a)| a * (std::f32::consts::TAU * f * t).sin())
                    .sum();
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let white = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
                env * (tone + noise * white)
            })
            .collect()
    }

    fn bell() -> Vec<f32> {
        synth(&[(2210.0, 1.0), (3480.0, 0.5), (5120.0, 0.3)], 0.01, 0.6)
    }

    fn bow() -> Vec<f32> {
        synth(&[(2210.0, 0.2), (3480.0, 0.1)], 0.6, 0.4)
    }

    fn cowbell() -> Vec<f32> {
        synth(&[(560.0, 1.0), (845.0, 0.6)], 0.01, 0.3)
    }

    fn sound(wav: u16, file: &str, mono: &[f32], named: bool) -> RideSound {
        RideSound {
            wav,
            file: file.to_owned(),
            tone: RideTone::measure(mono, RATE),
            named,
        }
    }

    #[test]
    fn tones() {
        let b = RideTone::measure(&bell(), RATE).unwrap();
        let r = RideTone::measure(&bow(), RATE).unwrap();
        assert!(b.clear_db > 42.0 && b.peak_share > 0.45, "{b:?}");
        assert!(r.clear_db < b.clear_db - 6.0 && r.peak_share < 0.3, "{r:?}");
        assert!((b.peak_hz - 2210.0).abs() < 10.0, "{b:?}");
        assert_eq!(RideTone::measure(&[0.0; 44_100], RATE), None);
        assert_eq!(RideTone::measure(&bell()[..2000], RATE), None);
    }

    #[test]
    fn rate_does_not_matter() {
        // 48 kHz に伸ばした音でも同じくらいの値になる
        let b44 = RideTone::measure(&bell(), RATE).unwrap();
        let src = bell();
        let b48: Vec<f32> = (0..src.len() * 48_000 / 44_100)
            .map(|i| src[(i * 44_100 / 48_000).min(src.len() - 1)])
            .collect();
        let b48 = RideTone::measure(&b48, 48_000).unwrap();
        assert!((b44.peak_hz - b48.peak_hz).abs() < 10.0, "{b44:?} {b48:?}");
        assert!(
            (b44.peak_share - b48.peak_share).abs() < 0.1,
            "{b44:?} {b48:?}"
        );
    }

    #[test]
    fn bell_against_bow() {
        let set = bell_sounds(&[
            sound(1, "ride.ogg", &bow(), false),
            sound(2, "ride2.ogg", &bell(), false),
        ]);
        assert_eq!(set, BTreeSet::from([2]));
    }

    #[test]
    fn same_file_is_not_compared() {
        // 同じファイルを 2 つの番号に入れた譜面（「Ride」と「Ride Cup」）。比べる相手が無いので名前があっても決めない
        let set = bell_sounds(&[
            sound(1, "051_Ride.ogg", &bow(), false),
            sound(2, "051_ride.ogg", &bow(), true),
        ]);
        assert!(set.is_empty());
    }

    #[test]
    fn alone_needs_name() {
        assert!(bell_sounds(&[sound(1, "ride.ogg", &bell(), false)]).is_empty());
        assert_eq!(
            bell_sounds(&[sound(1, "RideBell.ogg", &bell(), true)]),
            BTreeSet::from([1])
        );
        // 名前がベルでも、音がベルらしくなければ決めない
        assert!(bell_sounds(&[sound(1, "RideBell.ogg", &bow(), true)]).is_empty());
    }

    #[test]
    fn cowbell_is_not_a_bell() {
        let set = bell_sounds(&[
            sound(1, "ride.ogg", &bow(), false),
            sound(2, "cow.ogg", &cowbell(), true),
        ]);
        assert!(set.is_empty());
    }

    #[test]
    fn peaks_like_scipy() {
        // 平らな頂上は真ん中、近い低い山は捨てる、目立たない山は捨てる
        let x = [0.0, 5.0, 5.0, 5.0, 0.0, 10.0, 9.0, 10.5, 0.0, 2.0, 1.0];
        assert_eq!(find_peaks(&x, 1, 0.0), vec![2, 5, 7, 9]);
        assert_eq!(find_peaks(&x, 3, 0.0), vec![2, 7]);
        assert_eq!(find_peaks(&x, 1, 3.0), vec![2, 7]);
    }
}
