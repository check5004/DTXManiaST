//! 曲ごとの音量をそろえる（設定「曲ごとの音量をそろえる」）。
//!
//! 曲を読み込むときに、曲の音（BGM・効果音・ギターとベース。ドラムの音符の音は入れない）を 1 本にまとめて
//! 大きさ（BS.1770 の積分ラウドネス、LUFS）を測り、目安の大きさ [`TARGET_LUFS`] に近づける倍率を決める。
//!
//! - 倍率は、曲の音にも譜面のドラムの音にも同じだけかける（パートごとの音量 [`crate::audio::set_part_gains`] に
//!   掛ける）。パートの釣り合い（[`crate::drum_mix`] のそろえる仕組みとつまみ）と、ドラムと BGM の釣り合いは変わらない
//! - 電子ドラムの音源の音、メトロノーム、画面の効果音には効かない。音源で叩く人には、BGM がどの曲でも同じくらいの
//!   大きさになる
//! - 上げるときは、まとめた音の山が [`PEAK_LIMIT_DB`] を超えないところまで
//! - 選曲のプレビュー（`#PREVIEW`）も、同じ目安にそろえる（[`preview_gain`]）
//! - 測った値は、同じ譜面を読み直すときのために覚えておく（アプリを閉じるまで）

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use crate::audio::Sound;
use crate::chart_sound::AutoVoice;
use crate::drum_mix::{self, Biquad, Part};
use crate::stretch::mix_bgm;

/// そろえる先の大きさ（LUFS）。手元の 126 曲の BGM は -15.9〜-4.8 LUFS（真ん中 -10.3）で、-14 なら 124 曲が
/// ここから 1 dB 以内にそろう（上げきれないのは 2 曲。たいていの曲は下げるだけで、平均 3.8 dB 小さくなる）。
/// -12 にすると、山の上限で上げきれない曲が 14 曲に増える
pub const TARGET_LUFS: f32 = -14.0;
/// 上げ下げする幅の上限（dB）
pub const MAX_SHIFT_DB: f32 = 12.0;
/// 上げるときは、まとめた音の山がここ（dBFS）を超えないところまで
pub const PEAK_LIMIT_DB: f32 = -1.0;
/// 曲の音が、ゲートを通った長さでこれより短ければそろえない（短い効果音だけの曲などで、ドラムまで動かさない）
const MIN_SONG_SECONDS: f64 = 20.0;
/// プレビューがこれより短ければそろえない
const MIN_PREVIEW_SECONDS: f64 = 3.0;
/// まとめて測るときの 1 回の長さ（ミリ秒。曲全体を一度にまとめると大きなメモリが要る）
const CHUNK_MS: f64 = 10_000.0;

/// 測った大きさ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    /// 積分ラウドネス（LUFS）
    pub lufs: f32,
    /// 山（dBFS）
    pub peak_db: f32,
}

impl Level {
    /// 目安に近づけるために上げ下げする dB
    pub fn shift_db(self) -> f32 {
        let want = (TARGET_LUFS - self.lufs).clamp(-MAX_SHIFT_DB, MAX_SHIFT_DB);
        if want > 0.0 {
            want.min((PEAK_LIMIT_DB - self.peak_db).max(0.0))
        } else {
            want
        }
    }

    /// 目安に近づける倍率
    pub fn gain(self) -> f32 {
        drum_mix::gain(self.shift_db())
    }
}

/// 積分ラウドネス（BS.1770-4）を測る。ステレオの音を少しずつ入れる
pub struct Meter {
    filters: [[Biquad; 2]; 2],
    /// 100 ms のフレーム数
    step: usize,
    /// 今の 100 ms に入れたフレーム数と、左右の二乗の和
    filled: usize,
    sum: f64,
    /// 100 ms ごとの二乗の和（左右を足したもの）
    steps: Vec<f64>,
    peak: f32,
}

impl Meter {
    pub fn new(rate: u32) -> Self {
        let k = drum_mix::k_weighting(f64::from(rate));
        Self {
            filters: [k, k],
            step: (rate as usize / 10).max(1),
            filled: 0,
            sum: 0.0,
            steps: Vec::new(),
            peak: 0.0,
        }
    }

    /// ステレオ（左右交互）の音を足す
    pub fn push(&mut self, stereo: &[f32]) {
        for f in stereo.as_chunks::<2>().0 {
            for (ch, &x) in f.iter().enumerate() {
                self.peak = self.peak.max(x.abs());
                let y = self.filters[ch]
                    .iter_mut()
                    .fold(f64::from(x), |x, b| b.run(x));
                self.sum += y * y;
            }
            self.filled += 1;
            if self.filled == self.step {
                self.steps.push(self.sum);
                self.filled = 0;
                self.sum = 0.0;
            }
        }
    }

    /// 測り終える。ゲートを通った長さが `min_seconds` に足りなければ None
    pub fn finish(self, min_seconds: f64) -> Option<Level> {
        // 400 ms の区切りを 100 ms ずつずらす
        let blocks: Vec<f64> = self
            .steps
            .windows(4)
            .map(|w| w.iter().sum::<f64>() / (4 * self.step) as f64)
            .collect();
        let lufs = |power: f64| -0.691 + 10.0 * power.log10();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        // 絶対のゲート（-70 LUFS）と、それを通った平均から 10 LU 下の相対のゲート
        let loud: Vec<f64> = blocks
            .into_iter()
            .filter(|&p| p > 0.0 && lufs(p) > -70.0)
            .collect();
        if loud.is_empty() {
            return None;
        }
        let gate = lufs(mean(&loud)) - 10.0;
        let kept: Vec<f64> = loud.into_iter().filter(|&p| lufs(p) > gate).collect();
        if (kept.len() as f64) * 0.1 < min_seconds {
            return None;
        }
        Some(Level {
            lufs: lufs(mean(&kept)) as f32,
            peak_db: 20.0 * self.peak.max(1e-6).log10(),
        })
    }
}

/// 自動で鳴らす音 `voices` のうち曲の音（[`Part::Bgm`]。BGM・効果音・ギターとベース）を 1 本にまとめて測る
pub fn measure_song(
    voices: &[AutoVoice],
    sounds: &HashMap<u16, Sound>,
    rate: u32,
) -> Option<Level> {
    let song: Vec<AutoVoice> = voices
        .iter()
        .filter(|v| v.part == Part::Bgm && sounds.contains_key(&v.wav))
        .cloned()
        .collect();
    let per_ms = f64::from(rate) / 1000.0;
    let start = song.iter().map(|v| v.ms).fold(0.0, f64::min);
    let end = song
        .iter()
        .map(|v| {
            let len = sounds[&v.wav].frames() as f64 / per_ms;
            v.ms + v.len_ms.map_or(len, |l| l.min(len))
        })
        .fold(f64::NEG_INFINITY, f64::max);
    let mut meter = Meter::new(rate);
    let mut from = start;
    while from < end {
        let to = (from + CHUNK_MS).min(end);
        meter.push(&mix_bgm(&song, sounds, rate, from, to));
        from = to;
    }
    meter.finish(MIN_SONG_SECONDS)
}

/// 譜面ごとに覚えた大きさ（譜面のファイルの更新時刻つき）
type Cache = HashMap<PathBuf, (Option<SystemTime>, Option<Level>)>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// 覚えておく譜面の数（超えたら忘れる）
const CACHE_LIMIT: usize = 500;

/// 譜面 `chart` の曲の音の大きさ（[`measure_song`]）。同じ譜面は一度だけ測る
pub fn song_level(
    chart: &Path,
    voices: &[AutoVoice],
    sounds: &HashMap<u16, Sound>,
    rate: u32,
) -> Option<Level> {
    let modified = std::fs::metadata(chart).and_then(|m| m.modified()).ok();
    if let Ok(cache) = CACHE.lock()
        && let Some(&(m, level)) = cache.get(chart)
        && m == modified
    {
        return level;
    }
    let started = std::time::Instant::now();
    let level = measure_song(voices, sounds, rate);
    match level {
        Some(l) => log::info!(
            "曲の音の大きさ {:.1} LUFS（山 {:.1} dBFS、{:.0} ms）: {}",
            l.lufs,
            l.peak_db,
            started.elapsed().as_secs_f64() * 1000.0,
            chart.display()
        ),
        None => log::info!(
            "曲の音が短いか無いので、曲の音量はそろえない: {}",
            chart.display()
        ),
    }
    if let Ok(mut cache) = CACHE.lock() {
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(chart.to_owned(), (modified, level));
    }
    level
}

/// 譜面 `chart` の曲の音量をそろえる上げ下げ（dB。測れなければ 0）。`voices` は自動で鳴らす音、`played` は
/// そのほかにアプリが鳴らすドラムの音（音の番号と譜面の音量）。上げるときは、曲の音の山のほか、アプリが鳴らす
/// ドラムの音（自動で叩くレーンの音と `played`）の山も [`PEAK_LIMIT_DB`] を超えないところまで
pub fn song_shift_db(
    chart: &Path,
    voices: &[AutoVoice],
    played: impl IntoIterator<Item = (u16, f32)>,
    sounds: &HashMap<u16, Sound>,
    rate: u32,
) -> f32 {
    let Some(level) = song_level(chart, voices, sounds, rate) else {
        return 0.0;
    };
    let drums = voices
        .iter()
        .filter(|v| v.part != Part::Bgm)
        .map(|v| (v.wav, v.gain))
        .chain(played);
    let peak_db = level.peak_db.max(peak_db(drums, sounds));
    let shift = Level { peak_db, ..level }.shift_db();
    log::info!(
        "曲の音量をそろえる: {shift:+.1} dB（曲の音 {:.1} LUFS、ドラムの音込みの山 {peak_db:.1} dBFS）",
        level.lufs
    );
    shift
}

/// 音（音の番号と譜面の音量）のうち、一番大きい山（dBFS）
fn peak_db(drums: impl Iterator<Item = (u16, f32)>, sounds: &HashMap<u16, Sound>) -> f32 {
    let mut loudest: HashMap<u16, f32> = HashMap::new();
    for (wav, gain) in drums {
        let g = loudest.entry(wav).or_insert(0.0);
        *g = g.max(gain);
    }
    let peak = loudest
        .into_iter()
        .filter_map(|(wav, gain)| {
            let s = sounds.get(&wav)?;
            Some(gain * s.samples().iter().fold(0.0f32, |m, v| m.max(v.abs())))
        })
        .fold(0.0, f32::max);
    drum_mix::db(peak)
}

/// 選曲のプレビューもそろえるか（設定「曲ごとの音量をそろえる」）
static PREVIEWS: AtomicBool = AtomicBool::new(true);

/// 設定を変えたときに呼ぶ（次に読むプレビューから効く）
pub fn set_previews(on: bool) {
    PREVIEWS.store(on, Ordering::Relaxed);
}

/// 選曲のプレビューの音 `sound` を目安に近づける倍率（そろえない設定か、短すぎれば 1）
pub fn preview_gain(sound: &Sound, rate: u32) -> f32 {
    if !PREVIEWS.load(Ordering::Relaxed) {
        return 1.0;
    }
    let mut meter = Meter::new(rate);
    meter.push(sound.samples());
    meter.finish(MIN_PREVIEW_SECONDS).map_or(1.0, Level::gain)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const RATE: u32 = 48_000;

    /// 1 kHz のサイン波（左右とも山 `amp`）を `seconds` 秒
    fn sine(amp: f32, seconds: f64) -> Vec<f32> {
        let n = (f64::from(RATE) * seconds) as usize;
        let mut s = Vec::with_capacity(n * 2);
        for i in 0..n {
            let v = amp * (2.0 * PI * 1000.0 * i as f64 / f64::from(RATE)).sin() as f32;
            s.push(v);
            s.push(v);
        }
        s
    }

    fn measure(samples: &[f32], min_seconds: f64) -> Option<Level> {
        let mut m = Meter::new(RATE);
        m.push(samples);
        m.finish(min_seconds)
    }

    #[test]
    fn a_full_scale_1k_sine_on_both_sides_reads_about_zero() {
        // BS.1770: 1 kHz・0 dBFS のサイン波は片方で -3.01 LKFS、左右に入れると 0 LKFS
        let l = measure(&sine(1.0, 5.0), 1.0).unwrap();
        assert!(l.lufs.abs() < 0.2, "{l:?}");
        assert!(l.peak_db.abs() < 0.01);
        let half = measure(&sine(0.5, 5.0), 1.0).unwrap();
        assert!((l.lufs - half.lufs - 6.02).abs() < 0.1, "{half:?}");
    }

    #[test]
    fn silence_and_quiet_parts_are_left_out() {
        // 半分が無音でも、無音は絶対のゲートで外れる
        let mut s = sine(0.5, 5.0);
        s.extend(vec![0.0; RATE as usize * 2 * 5]);
        let gated = measure(&s, 1.0).unwrap();
        let plain = measure(&sine(0.5, 5.0), 1.0).unwrap();
        assert!((gated.lufs - plain.lufs).abs() < 0.2, "{gated:?} {plain:?}");
        // 30 dB 小さい所は相対のゲートで外れる
        let mut s = sine(0.5, 5.0);
        s.extend(sine(0.5 / 31.6, 5.0));
        let quiet = measure(&s, 1.0).unwrap();
        assert!((quiet.lufs - plain.lufs).abs() < 0.3, "{quiet:?}");
        assert_eq!(measure(&vec![0.0; RATE as usize * 2 * 5], 1.0), None);
    }

    #[test]
    fn too_short_to_trust() {
        assert_eq!(measure(&sine(0.5, 2.0), 3.0), None);
        assert!(measure(&sine(0.5, 4.0), 3.0).is_some());
    }

    #[test]
    fn loud_songs_go_down_and_quiet_songs_up_within_the_peak() {
        let at = |lufs, peak_db| Level { lufs, peak_db };
        // 目安より 6 dB 大きい → 6 dB 下げる
        assert!((at(TARGET_LUFS + 6.0, -0.1).shift_db() - -6.0).abs() < 1e-4);
        // 目安より 5 dB 小さく、山に 9 dB の余り → 5 dB 上げる
        assert!((at(TARGET_LUFS - 5.0, -10.0).shift_db() - 5.0).abs() < 1e-4);
        // 山の余りが 2 dB しかなければ 2 dB まで
        assert!((at(TARGET_LUFS - 5.0, -3.0).shift_db() - 2.0).abs() < 1e-4);
        // 山がもう上限を超えていれば上げない
        assert_eq!(at(TARGET_LUFS - 5.0, 0.0).shift_db(), 0.0);
        // 上げ下げは上限まで
        assert!((at(TARGET_LUFS + 30.0, 0.0).shift_db() - -MAX_SHIFT_DB).abs() < 1e-4);
        assert!((at(TARGET_LUFS - 30.0, -40.0).shift_db() - MAX_SHIFT_DB).abs() < 1e-4);
        assert!((at(TARGET_LUFS + 6.0, 0.0).gain() - 0.501).abs() < 0.01);
    }

    fn voice(ms: f64, wav: u16, gain: f32, part: Part) -> AutoVoice {
        AutoVoice {
            ms,
            wav,
            gain,
            pan: 0.0,
            len_ms: None,
            hat: None,
            lane: None,
            part,
        }
    }

    #[test]
    fn the_song_is_measured_without_the_drums_and_with_the_chart_volume() {
        let sounds = HashMap::from([
            (1, Sound::from_samples(sine(0.5, 30.0))),
            (2, Sound::from_samples(sine(1.0, 0.3))),
        ]);
        let alone = measure(&sine(0.5, 30.0), 1.0).unwrap();
        // 10 秒ずつまとめても、1 本の音と同じ大きさ。ドラムの音（大きいスネア）は入れない
        let mut voices = vec![voice(0.0, 1, 1.0, Part::Bgm)];
        voices.extend((0..50).map(|i| voice(f64::from(i) * 500.0, 2, 1.0, Part::Sd)));
        let song = measure_song(&voices, &sounds, RATE).unwrap();
        assert!((song.lufs - alone.lufs).abs() < 0.1, "{song:?} {alone:?}");
        // 譜面の音量（#VOLUME 50）は入れる
        let half = measure_song(&[voice(0.0, 1, 0.5, Part::Bgm)], &sounds, RATE).unwrap();
        assert!((song.lufs - half.lufs - 6.02).abs() < 0.1, "{half:?}");
        // 曲の音が無い・短い曲は測らない
        assert_eq!(measure_song(&voices[1..], &sounds, RATE), None);
        assert_eq!(
            measure_song(&[voice(0.0, 2, 1.0, Part::Bgm)], &sounds, RATE),
            None
        );
    }

    #[test]
    fn hot_drum_sounds_hold_back_raising_a_quiet_song() {
        let dir = std::env::temp_dir().join(format!("nxt-song-level-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chart = dir.join("quiet.dtx");
        std::fs::write(&chart, "#BPM 120\n").unwrap();
        // 曲の音は目安より 10 dB 小さく、山は -10 dBFS 余り
        let quiet = 10f32.powf((TARGET_LUFS - 10.0) / 20.0);
        let sounds = HashMap::from([
            (1, Sound::from_samples(sine(quiet, 30.0))),
            (2, Sound::from_samples(sine(0.5, 0.3))),
        ]);
        let bgm = [voice(0.0, 1, 1.0, Part::Bgm)];
        // ドラムを鳴らさなければ、曲の音の山まで上げる
        let up = song_shift_db(&chart, &bgm, [], &sounds, RATE);
        assert!((up - 10.0).abs() < 0.3, "{up}");
        // 山が -6 dBFS のスネアを鳴らすなら、-1 dBFS までの 5 dB だけ
        let held = song_shift_db(&chart, &bgm, [(2, 1.0)], &sounds, RATE);
        assert!((held - 5.0).abs() < 0.1, "{held}");
        // 自動で叩くレーンの音も見る。譜面の音量（50 = -6 dB）も入れる
        let auto = [bgm[0].clone(), voice(500.0, 2, 0.5, Part::Hh)];
        let half = song_shift_db(&chart, &auto, [], &sounds, RATE);
        assert!((half - 10.0).abs() < 0.3, "{half}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn previews_follow_the_setting() {
        let quiet = Sound::from_samples(sine(0.05, 5.0));
        set_previews(false);
        assert_eq!(preview_gain(&quiet, RATE), 1.0);
        set_previews(true);
        assert!(preview_gain(&quiet, RATE) > 1.5);
    }
}
