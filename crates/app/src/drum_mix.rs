//! 譜面の音をパートごとに整える（パートごとの音量と、パートの大きさをそろえる仕組み）。
//!
//! パートは BGM とドラムの 11 本（開いたハイハットはハイハット、左バスドラムはバスドラムに入れ、スプラッシュ・
//! クラップなどの特殊な音は 1 本にまとめる）。音を鳴らす所（[`crate::audio`]）が、音ごとにそのパートの音量をかける。
//!
//! パートの大きさをそろえる: 曲を読むときに、パートで一番多く使う音の大きさを測り、パートどうしの釣り合いを
//! 手元の曲（126 曲・335 譜面、2026-12-07）の真ん中に寄せる。スネアとバスドラムの大きさは曲のままにするので、
//! ドラム全体の大きさ（BGM との釣り合い）は変えない。

use std::collections::HashMap;
use std::f64::consts::PI;

use dtx::{AutoChannel, DrumLane, DrumNote, SoundKind};

use crate::audio::Sound;
use crate::chart_sound::AutoVoice;

/// 音量をかける単位（ミキサーのつまみ 1 本ずつ）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// 曲の音（BGM・効果音・ギターとベース）
    Bgm,
    Lc,
    /// 閉じた・開いたハイハット
    Hh,
    Lp,
    Sd,
    Ht,
    /// バスドラムと左バスドラム
    Bd,
    Lt,
    Ft,
    Cy,
    Rd,
    /// ドラムのレーンに無い音（スプラッシュ・チャイナ・クラップなど）
    Special,
}

/// パートの数
pub const PARTS: usize = 12;

/// パートごとの音量の倍率（[`Part::index`] の並び）
pub type Gains = [f32; PARTS];

/// どのパートも変えない
pub const FLAT: Gains = [1.0; PARTS];

/// ミキサーのつまみ（パートごとの %。100 がそろえた釣り合いのまま）
pub type Faders = [u8; PARTS];

/// つまみの既定
pub const UNITY: Faders = [100; PARTS];
/// つまみの上限（%）と刻み
pub const FADER_MAX: u8 = 150;
pub const FADER_STEP: u8 = 5;

/// 全曲のつまみ `all` に、この曲で変えた差 `song`（% の差）を乗せる
pub fn with_song(all: &Faders, song: &[i16; PARTS]) -> Faders {
    std::array::from_fn(|i| (i16::from(all[i]) + song[i]).clamp(0, i16::from(FADER_MAX)) as u8)
}

/// パートの大きさをそろえる倍率 `level` に、つまみ `faders` をかけた、鳴らすときの倍率
pub fn gains(level: &Gains, faders: &Faders) -> Gains {
    std::array::from_fn(|i| level[i] * f32::from(faders[i]) / 100.0)
}

/// この曲で変えた差（% の差）を記録に書く形にする（'hh=-10,rd=5'。差の無いパートは書かない）
pub fn encode_song(song: &[i16; PARTS]) -> String {
    Part::ALL
        .iter()
        .filter(|p| song[p.index()] != 0)
        .map(|p| format!("{}={}", p.key(), song[p.index()]))
        .collect::<Vec<_>>()
        .join(",")
}

/// 記録に書いた差を読む（読めない所は差なし）
pub fn decode_song(text: &str) -> [i16; PARTS] {
    let mut out = [0; PARTS];
    for item in text.split(',') {
        let Some((key, value)) = item.split_once('=') else {
            continue;
        };
        if let (Some(p), Ok(v)) = (Part::from_key(key.trim()), value.trim().parse::<i16>()) {
            out[p.index()] = v.clamp(-i16::from(FADER_MAX), i16::from(FADER_MAX));
        }
    }
    out
}

impl Part {
    pub const ALL: [Part; PARTS] = [
        Self::Bgm,
        Self::Lc,
        Self::Hh,
        Self::Lp,
        Self::Sd,
        Self::Ht,
        Self::Bd,
        Self::Lt,
        Self::Ft,
        Self::Cy,
        Self::Rd,
        Self::Special,
    ];

    /// 設定のファイルや記録に書く名前。一度出したら変えない
    pub fn key(self) -> &'static str {
        match self {
            Self::Bgm => "bgm",
            Self::Lc => "lc",
            Self::Hh => "hh",
            Self::Lp => "lp",
            Self::Sd => "sd",
            Self::Ht => "ht",
            Self::Bd => "bd",
            Self::Lt => "lt",
            Self::Ft => "ft",
            Self::Cy => "cy",
            Self::Rd => "rd",
            Self::Special => "special",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// レーン `lane` の音のパート
    pub fn of_lane(lane: DrumLane) -> Self {
        match lane {
            DrumLane::HH | DrumLane::HHO => Self::Hh,
            DrumLane::SD => Self::Sd,
            DrumLane::BD | DrumLane::LBD => Self::Bd,
            DrumLane::HT => Self::Ht,
            DrumLane::LT => Self::Lt,
            DrumLane::CY => Self::Cy,
            DrumLane::FT => Self::Ft,
            DrumLane::RD => Self::Rd,
            DrumLane::LC => Self::Lc,
            DrumLane::LP => Self::Lp,
        }
    }

    /// 自動で鳴らす音のチャンネル `channel` のパート（0x84〜0x87 はハイハット・シンバル・ライド・左シンバル）
    pub fn of_auto(channel: AutoChannel) -> Self {
        match channel {
            AutoChannel::Drum(0x84) => Self::Hh,
            AutoChannel::Drum(0x85) => Self::Cy,
            AutoChannel::Drum(0x86) => Self::Rd,
            AutoChannel::Drum(0x87) => Self::Lc,
            _ => Self::Bgm,
        }
    }

    /// 釣り合いの目安: パートで一番多く使う音の大きさの、スネアとの差（dB）。手元の曲の真ん中。
    /// BGM と特殊な音はそろえない
    fn target_db(self) -> Option<f32> {
        Some(match self {
            Self::Lc => -2.2,
            Self::Hh => -10.5,
            Self::Lp => -17.2,
            Self::Sd => 0.0,
            Self::Ht => -2.2,
            Self::Bd => -0.4,
            Self::Lt => -2.2,
            Self::Ft => -3.1,
            Self::Cy => -3.0,
            Self::Rd => -8.8,
            Self::Bgm | Self::Special => return None,
        })
    }
}

/// 音符 `notes` の音の番号とパート（`kinds` に入っている音は、レーンに関わらず特殊な音）
pub fn note_parts(
    notes: &[DrumNote],
    kinds: &HashMap<(u16, DrumLane), SoundKind>,
) -> Vec<(u16, Part)> {
    notes
        .iter()
        .map(|n| {
            let part = if kinds.contains_key(&(n.wav, n.lane)) {
                Part::Special
            } else {
                Part::of_lane(n.lane)
            };
            (n.wav, part)
        })
        .collect()
}

/// 自動で鳴らす音 `voices` に、パートごとの音量 `gains` をかけたもの（練習の区間の音のように、1 本にまとめる前に）
pub fn scaled(voices: &[AutoVoice], gains: &Gains) -> Vec<AutoVoice> {
    voices
        .iter()
        .map(|v| AutoVoice {
            gain: v.gain * gains[v.part.index()],
            ..v.clone()
        })
        .collect()
}

/// 音の番号ごとのパート。いくつかのパートで使う音は、一番多く使うパートにする
pub fn wav_parts(uses: &[(u16, Part)]) -> HashMap<u16, Part> {
    let mut best: HashMap<u16, (Part, usize)> = HashMap::new();
    for (&(wav, part), &n) in &count(uses) {
        let e = best.entry(wav).or_insert((part, n));
        if n > e.1 || (n == e.1 && part < e.0) {
            *e = (part, n);
        }
    }
    best.into_iter().map(|(w, (p, _))| (w, p)).collect()
}

/// 音とパートの組ごとの音符の数
fn count(uses: &[(u16, Part)]) -> HashMap<(u16, Part), usize> {
    let mut out = HashMap::new();
    for &u in uses {
        *out.entry(u).or_insert(0) += 1;
    }
    out
}

/// これより音符の少ないパートはそろえない（たまに鳴る音で全体を動かさない）
const MIN_NOTES: usize = 8;
/// そろえるときに上げ下げする幅の上限（dB）
const MAX_SHIFT_DB: f32 = 9.0;
/// 上げるときは、その音の山がここ（dBFS）を超えないところまで
const PEAK_LIMIT_DB: f32 = -1.0;

/// 測ったパート 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    pub part: Part,
    /// パートの音符の数
    pub notes: usize,
    /// 一番多く使う音の大きさ（[`loudness`]、譜面の音量込み）
    pub loudness_db: f32,
    /// その音の山（dBFS、譜面の音量と曲ごとの音量をそろえる上げ下げ込み）
    pub peak_db: f32,
}

/// 曲の音符の音とパート `uses` と、読んだ音 `sounds` から、パートの大きさをそろえる倍率を決める。
/// `volume` は音の番号ごとの譜面の音量（0〜1）。`song_db` は曲ごとの音量をそろえる上げ下げ（[`crate::song_level`]。
/// パート全部にかかるので、上げるときの山の上限はそれも込みで見る）
pub fn even_out(
    uses: &[(u16, Part)],
    sounds: &HashMap<u16, Sound>,
    volume: impl Fn(u16) -> f32,
    rate: u32,
    song_db: f32,
) -> (Gains, Vec<Measured>) {
    let counts = count(uses);
    // パートごとに、一番多く使う音（同じ数なら番号の小さいほう）と、パートの音符の数
    let mut top: HashMap<Part, (u16, usize)> = HashMap::new();
    let mut totals: HashMap<Part, usize> = HashMap::new();
    for (&(wav, part), &n) in &counts {
        *totals.entry(part).or_insert(0) += n;
        let e = top.entry(part).or_insert((wav, n));
        if n > e.1 || (n == e.1 && wav < e.0) {
            *e = (wav, n);
        }
    }
    let mut measured: Vec<Measured> = top
        .into_iter()
        .filter(|(part, _)| part.target_db().is_some())
        .filter_map(|(part, (wav, _))| {
            let notes = totals[&part];
            if notes < MIN_NOTES {
                return None;
            }
            let (loud, peak) = loudness(sounds.get(&wav)?, rate)?;
            let v = db(volume(wav));
            Some(Measured {
                part,
                notes,
                loudness_db: loud + v,
                peak_db: peak + v + song_db,
            })
        })
        .collect();
    measured.sort_by_key(|m| m.part);
    let shifts = shifts_db(&measured);
    (shifts.map(gain), measured)
}

/// 測ったパートから、パートごとに上げ下げする dB を決める（測っていないパートは 0）
fn shifts_db(measured: &[Measured]) -> [f32; PARTS] {
    let mut out = [0.0; PARTS];
    // 目安からのずれ
    let off = |m: &Measured| m.loudness_db - m.part.target_db().unwrap_or(0.0);
    // ドラム全体の大きさの基準: スネアとバスドラムのずれの平均（どちらも無ければ、音符の多さで重みを付けた真ん中）
    let backbone: Vec<f32> = measured
        .iter()
        .filter(|m| matches!(m.part, Part::Sd | Part::Bd))
        .map(off)
        .collect();
    let base = if backbone.is_empty() {
        let mut all: Vec<(f32, usize)> = measured.iter().map(|m| (off(m), m.notes)).collect();
        match weighted_median(&mut all) {
            Some(v) => v,
            None => return out,
        }
    } else {
        backbone.iter().sum::<f32>() / backbone.len() as f32
    };
    for m in measured {
        let mut shift = (base - off(m)).clamp(-MAX_SHIFT_DB, MAX_SHIFT_DB);
        if shift > 0.0 {
            shift = shift.min((PEAK_LIMIT_DB - m.peak_db).max(0.0));
        }
        out[m.part.index()] = shift;
    }
    out
}

/// 重みを付けた真ん中（値, 重み）
fn weighted_median(values: &mut [(f32, usize)]) -> Option<f32> {
    values.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: usize = values.iter().map(|v| v.1).sum();
    let mut seen = 0;
    for &(v, w) in values.iter() {
        seen += w;
        if seen * 2 >= total {
            return Some(v);
        }
    }
    None
}

/// 倍率を dB に（0 は -120 dB）
pub fn db(gain: f32) -> f32 {
    20.0 * gain.max(1e-6).log10()
}

/// dB を倍率に
pub fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// 大きさを測る所（頭から 1 秒）
const MEASURE_SECONDS: f64 = 1.0;
/// 大きさを見る窓（50 ms の平均の、一番大きいところ）
const WINDOW_SECONDS: f64 = 0.05;

/// 音の大きさ: 耳の感じ方に近い重み付け（BS.1770 の K 特性）をかけ、50 ms の平均の一番大きいところ（LUFS と同じ目盛り）と、
/// 山（dBFS）。頭の 1 秒だけ見る。左右は平均する。無音なら `None`
pub fn loudness(sound: &Sound, rate: u32) -> Option<(f32, f32)> {
    let s = sound.samples();
    let frames = sound
        .frames()
        .min((f64::from(rate) * MEASURE_SECONDS) as usize);
    let peak = s.iter().fold(0.0f32, |p, v| p.max(v.abs()));
    if frames == 0 || peak <= 0.0 {
        return None;
    }
    let mut filters = k_weighting(f64::from(rate));
    let window = ((f64::from(rate) * WINDOW_SECONDS) as usize).clamp(1, frames);
    // 窓の中の二乗の和を、足して引いて動かす
    let mut squares = vec![0.0f64; frames];
    for (i, sq) in squares.iter_mut().enumerate() {
        let x = (f64::from(s[i * 2]) + f64::from(s[i * 2 + 1])) / 2.0;
        let y = filters.iter_mut().fold(x, |x, f| f.run(x));
        *sq = y * y;
    }
    let mut sum: f64 = squares[..window].iter().sum();
    let mut most = sum;
    for i in window..frames {
        sum += squares[i] - squares[i - window];
        most = most.max(sum);
    }
    let mean = most / window as f64;
    if mean <= 1e-12 {
        return None;
    }
    Some(((-0.691 + 10.0 * mean.log10()) as f32, db(peak)))
}

/// 2 次のフィルター（直接形 I）
#[derive(Debug, Clone, Copy)]
pub(crate) struct Biquad {
    b: [f64; 3],
    a: [f64; 3],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b,
            a,
            x: [0.0; 2],
            y: [0.0; 2],
        }
    }

    pub(crate) fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[1] * self.y[0]
            - self.a[2] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// K 特性（高い音を少し上げる棚と、低い音を切るフィルター）。サンプリング周波数 `rate` に合わせて作る
pub(crate) fn k_weighting(rate: f64) -> [Biquad; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (PI * f0 / rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad::new(
        [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    );
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let high_pass = Biquad::new(
        [1.0, -2.0, 1.0],
        [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    );
    [shelf, high_pass]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `rate` Hz で `hz` のサイン波を `seconds` 秒、山 `amp` で（ステレオ）
    fn sine(rate: u32, hz: f64, amp: f32, seconds: f64) -> Sound {
        let n = (f64::from(rate) * seconds) as usize;
        let mut s = Vec::with_capacity(n * 2);
        for i in 0..n {
            let v = amp * (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() as f32;
            s.push(v);
            s.push(v);
        }
        Sound::from_samples(s)
    }

    #[test]
    fn k_weighting_matches_the_standard_at_48k() {
        // BS.1770 に載っている 48 kHz の係数
        let [shelf, high_pass] = k_weighting(48_000.0);
        let want = [1.53512485958697, -2.69169618940638, 1.19839281085285];
        for (a, b) in shelf.b.iter().zip(want) {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
        for (a, b) in shelf
            .a
            .iter()
            .zip([1.0, -1.69065929318241, 0.73248077421585])
        {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
        for (a, b) in high_pass
            .a
            .iter()
            .zip([1.0, -1.99004745483398, 0.99007225036621])
        {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
    }

    #[test]
    fn a_full_scale_1k_sine_reads_about_minus_3() {
        // BS.1770: 1 kHz・0 dBFS のサイン波（片方のチャンネル）は -3.01 LKFS。左右の平均なので両方に入れる
        let (loud, peak) = loudness(&sine(48_000, 1000.0, 1.0, 0.5), 48_000).unwrap();
        assert!((loud - -3.0).abs() < 0.3, "{loud}");
        assert!(peak.abs() < 0.01);
        // 半分の大きさなら 6 dB 小さい。44.1 kHz でも同じ
        let (half, _) = loudness(&sine(44_100, 1000.0, 0.5, 0.5), 44_100).unwrap();
        assert!((loud - half - 6.02).abs() < 0.3, "{loud} {half}");
    }

    #[test]
    fn silence_has_no_loudness() {
        assert_eq!(
            loudness(&Sound::from_samples(vec![0.0; 2000]), 48_000),
            None
        );
        assert_eq!(loudness(&Sound::from_samples(Vec::new()), 48_000), None);
    }

    fn m(part: Part, notes: usize, loudness_db: f32) -> Measured {
        Measured {
            part,
            notes,
            loudness_db,
            peak_db: -20.0,
        }
    }

    #[test]
    fn parts_move_to_the_usual_balance_around_snare_and_bass() {
        // スネア -10、バスドラム -10.4（目安どおり）。ハイハットはスネアと同じ大きさで、目安より 10.5 dB 大きい
        let shifts = shifts_db(&[
            m(Part::Sd, 100, -10.0),
            m(Part::Bd, 200, -10.4),
            m(Part::Hh, 400, -10.0),
            m(Part::Rd, 50, -30.0),
        ]);
        assert!(shifts[Part::Sd.index()].abs() < 0.01);
        assert!(shifts[Part::Bd.index()].abs() < 0.01);
        assert!(
            (shifts[Part::Hh.index()] - -9.0).abs() < 0.01,
            "上げ下げは 9 dB まで"
        );
        // ライドは目安（-18.8）より 11.2 dB 小さい → 9 dB まで上げる
        assert!((shifts[Part::Rd.index()] - 9.0).abs() < 0.01);
        assert_eq!(shifts[Part::Bgm.index()], 0.0);
    }

    #[test]
    fn snare_and_bass_meet_in_the_middle() {
        // バスドラムがいつもより 2 dB 大きい → スネアを 1 dB 上げ、バスドラムを 1 dB 下げる（全体の大きさは同じ）
        let shifts = shifts_db(&[m(Part::Sd, 100, -10.0), m(Part::Bd, 100, -8.4)]);
        assert!((shifts[Part::Sd.index()] - 1.0).abs() < 0.01);
        assert!((shifts[Part::Bd.index()] - -1.0).abs() < 0.01);
    }

    #[test]
    fn boosts_stop_below_clipping() {
        let mut loud_peak = m(Part::Cy, 100, -30.0);
        loud_peak.peak_db = -4.0;
        let shifts = shifts_db(&[m(Part::Sd, 100, -10.0), loud_peak]);
        // 目安どおりなら 17 dB 上げたいが、山が -1 dBFS になるまで
        assert!((shifts[Part::Cy.index()] - 3.0).abs() < 0.01);
    }

    #[test]
    fn without_snare_and_bass_the_busiest_parts_set_the_level() {
        let shifts = shifts_db(&[m(Part::Hh, 300, -20.5), m(Part::Cy, 10, -5.0)]);
        assert_eq!(shifts[Part::Hh.index()], 0.0);
        assert!((shifts[Part::Cy.index()] - -8.0).abs() < 0.01);
    }

    #[test]
    fn rare_parts_and_specials_are_left_alone() {
        let rate = 48_000;
        let sounds: HashMap<u16, Sound> = [
            (1, sine(rate, 200.0, 0.5, 0.3)),
            (2, sine(rate, 200.0, 0.5, 0.3)),
            (3, sine(rate, 3000.0, 0.9, 0.3)),
            (4, sine(rate, 3000.0, 0.9, 0.3)),
        ]
        .into();
        let mut uses = vec![(1, Part::Sd); 20];
        uses.extend([(2, Part::Bd); 20]);
        uses.extend([(3, Part::Cy); 3]);
        uses.extend([(4, Part::Special); 30]);
        let (gains, measured) = even_out(&uses, &sounds, |_| 1.0, rate, 0.0);
        assert_eq!(
            measured.iter().map(|m| m.part).collect::<Vec<_>>(),
            vec![Part::Sd, Part::Bd]
        );
        assert_eq!(gains[Part::Cy.index()], 1.0);
        assert_eq!(gains[Part::Special.index()], 1.0);
    }

    #[test]
    fn a_song_turned_down_leaves_room_to_raise_a_part() {
        let rate = 48_000;
        // ハイタムは山が -0.9 dBFS と大きいのに、低い音なので小さく聞こえる（目安まで上げたい）
        let sounds: HashMap<u16, Sound> = [
            (1, sine(rate, 200.0, 0.5, 0.3)),
            (2, sine(rate, 200.0, 0.5, 0.3)),
            (3, sine(rate, 20.0, 0.9, 0.3)),
        ]
        .into();
        let mut uses = vec![(1, Part::Sd); 20];
        uses.extend([(2, Part::Bd); 20]);
        uses.extend([(3, Part::Ht); 20]);
        let ht = |song_db| {
            20.0 * even_out(&uses, &sounds, |_| 1.0, rate, song_db).0[Part::Ht.index()].log10()
        };
        // 曲をそのまま鳴らすなら、山が上限を超えるので上げない
        assert_eq!(ht(0.0), 0.0);
        // 曲ごとの音量をそろえて 6 dB 下げるなら、山が上限（-1 dBFS）に届くまでは上げる
        let up = ht(-6.0);
        let room = -1.0 - (20.0 * 0.9f32.log10() - 6.0);
        assert!((up - room).abs() < 0.05, "{up} {room}");
    }

    #[test]
    fn the_chart_volume_counts_in_the_loudness() {
        let rate = 48_000;
        let sounds: HashMap<u16, Sound> = [
            (1, sine(rate, 200.0, 0.5, 0.3)),
            (2, sine(rate, 200.0, 0.5, 0.3)),
        ]
        .into();
        let mut uses = vec![(1, Part::Sd); 20];
        uses.extend([(2, Part::Bd); 20]);
        let (_, measured) = even_out(
            &uses,
            &sounds,
            |w| if w == 2 { 0.5 } else { 1.0 },
            rate,
            0.0,
        );
        let diff = measured[0].loudness_db - measured[1].loudness_db;
        assert!((diff - 6.02).abs() < 0.05, "{diff}");
    }

    #[test]
    fn song_changes_ride_on_the_all_songs_faders() {
        let mut all = UNITY;
        all[Part::Hh.index()] = 80;
        let mut song = [0; PARTS];
        song[Part::Hh.index()] = -10;
        song[Part::Rd.index()] = 70;
        let f = with_song(&all, &song);
        assert_eq!(f[Part::Hh.index()], 70);
        assert_eq!(f[Part::Rd.index()], FADER_MAX);
        assert_eq!(f[Part::Sd.index()], 100);
        let text = encode_song(&song);
        assert_eq!(text, "hh=-10,rd=70");
        assert_eq!(decode_song(&text), song);
        assert_eq!(decode_song("xx=5,hh=oops,sd=5"), {
            let mut s = [0; PARTS];
            s[Part::Sd.index()] = 5;
            s
        });
        let mut level = FLAT;
        level[Part::Hh.index()] = 0.5;
        let g = gains(&level, &f);
        assert!((g[Part::Hh.index()] - 0.35).abs() < 1e-6);
        assert_eq!(g[Part::Bgm.index()], 1.0);
    }

    #[test]
    fn each_sound_belongs_to_the_part_that_uses_it_most() {
        let mut uses = vec![(5, Part::Cy); 3];
        uses.extend([(5, Part::Special); 7]);
        uses.push((6, Part::Sd));
        let parts = wav_parts(&uses);
        assert_eq!(parts[&5], Part::Special);
        assert_eq!(parts[&6], Part::Sd);
    }
}
