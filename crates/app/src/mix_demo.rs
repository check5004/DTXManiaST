//! ドラムの音のバランス（ミキサー）の試聴。曲の何か所かをつないでくり返し（[`crate::medley`]）、
//! BGM と、ドラムの音符を譜面の音で鳴らす。
//!
//! - 区間は、パートがなるべく全部鳴るように選ぶ（見せ場に、まだ鳴っていないパートが鳴る所を足す）
//! - BGM（BGM・効果音・ギターとベース）は 1 本にまとめてすき間なくくり返す。ドラムはパートの音量がすぐ効くよう、
//!   1 打ずつ出力へ渡す（[`crate::sfx::Sfx::play_mix_loop`]）。BGM にも BGM のパートの音量がすぐ効く
//! - ドラムは叩いた音の系統（叩いた音の音量）で、譜面の音量で鳴らす

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use dtx::{DrumLane, TempoMap};

use crate::chart_sound::{AutoMix, ChartSounds};
use crate::drum_mix::{self, Gains, PARTS, Part};
use crate::game::load_sounds;
use crate::medley::{self, Bgm, Mark, Medley};
use crate::sfx::LoopHit;

/// 選曲で流れる所でも、ドラムの音符がこれより少なければ、音符の多い所にする
const MIN_NOTES: usize = 8;
/// シンバルの音符の重み（音符の多い所を選ぶとき。盛り上がる所はシンバルが多い）
const CYMBAL_WEIGHT: f32 = 2.0;

/// 用意した試聴
pub struct MixDemo {
    /// くり返す BGM（ドラムは入れない）
    pub bgm: crate::audio::Sound,
    /// くり返しの回ごとに鳴らすドラム（くり返しの頭からの時刻の順）
    pub drums: Arc<[LoopHit]>,
    /// くり返し 1 回の長さ（ミリ秒）
    pub len_ms: f64,
    /// パートの大きさをそろえる倍率（そろえないなら全部 1）
    pub level: Gains,
    /// 曲の音量をそろえる倍率（[`crate::song_level`]。パート全部に同じだけかける。そろえないなら 1）
    pub song: f32,
    /// パートごとの、曲全体の音符の数（0 のパートはこの曲で使わない）
    pub notes: [usize; PARTS],
    /// つないだ区間（流す順。先頭が見せ場。くり返しの中の時刻つき）
    pub pieces: Vec<medley::Part>,
    /// BGM の大きさ（[`ENVELOPE_MS`] ごとの山。光る印に使う）
    pub bgm_peaks: Vec<f32>,
}

/// BGM の大きさを見る間隔（ミリ秒）
pub const ENVELOPE_MS: f64 = 20.0;

/// ステレオのサンプル `samples` の、`ENVELOPE_MS` ごとの山
fn peaks(samples: &[f32], rate: u32) -> Vec<f32> {
    let frames = ((f64::from(rate) * ENVELOPE_MS / 1000.0).round() as usize).max(1);
    samples
        .chunks(frames * 2)
        .map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs())))
        .collect()
}

/// 譜面 `path` の試聴を用意する（時間がかかる。別のスレッドで呼ぶ）。`preview` は選曲で流れる音のファイル、
/// `rate` は出力のサンプリング周波数
pub fn prepare(path: &Path, preview: Option<&Path>, rate: u32, auto: AutoMix) -> Result<MixDemo> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let chart = dtx::load(&bytes);
    let tempo = TempoMap::build(&chart);
    let notes = tempo.drum_notes(&chart);
    if notes.is_empty() {
        return Err(anyhow!("no drum notes"));
    }
    let uses = drum_mix::note_parts(&notes, &chart.sound_kinds(&notes));
    let mut chart_sounds = ChartSounds::mixed(&chart, &tempo, auto);
    chart_sounds.set_parts(&uses);
    // ドラムの音符も自動で鳴らす音にまとめ、ハイハットを閉じて止める所を決めてから、BGM とドラムに分ける
    chart_sounds.add_auto_notes(notes.iter().map(|n| (n.ms, n.wav, n.lane)));
    chart_sounds.mute_hats();
    let sounds = load_sounds(
        &chart,
        &chart_sounds,
        path.parent().unwrap_or(Path::new(".")),
        rate,
    );
    // 曲ごとの音量をそろえる上げ下げ（ドラムの音符も譜面の音で鳴らすので、上げるときはその山も見る）
    let song_db = if auto.evens_song() {
        crate::song_level::song_shift_db(path, &chart_sounds.auto, [], &sounds, rate)
    } else {
        0.0
    };
    let (bgm_voices, drum_voices): (Vec<_>, Vec<_>) = chart_sounds
        .auto
        .iter()
        .cloned()
        .partition(|v| v.part == Part::Bgm);
    let level = if auto.even_parts {
        let volume = |w| chart_sounds.gain_pan(w).0;
        drum_mix::even_out(&uses, &sounds, volume, rate, song_db).0
    } else {
        drum_mix::FLAT
    };
    let mut counts = [0; PARTS];
    for &(_, p) in &uses {
        counts[p.index()] += 1;
    }
    let bar_ms: Vec<f64> = (0..=tempo.measure_count())
        .map(|m| tempo.measure_start_ms(m))
        .collect();
    // 網羅したいのはパート
    let marks: Vec<Mark> = notes
        .iter()
        .zip(&uses)
        .map(|(n, &(_, part))| Mark {
            ms: n.ms,
            key: part.index() as u32,
            weight: if matches!(n.lane, DrumLane::CY | DrumLane::LC) {
                CYMBAL_WEIGHT
            } else {
                1.0
            },
        })
        .collect();
    let song = drum_mix::gain(song_db);
    let bgm = Bgm {
        voices: &bgm_voices,
        sounds: &sounds,
        rate,
    };
    let (parts, how) = medley::choose(preview, &bgm, &bar_ms, &marks, MIN_NOTES)
        .ok_or_else(|| anyhow!("no measures"))?;
    let medley = Medley::new(&bar_ms, &parts).ok_or_else(|| anyhow!("no measures"))?;
    let samples = medley.render(rate, |from, to| bgm.mix(from, to));
    let drums = loop_hits(&medley, &drum_voices, &sounds);
    log::info!(
        "mix demo: {} は小節 {} をつないで流す（{how:?}、ドラム {} 打）",
        path.display(),
        parts
            .iter()
            .map(|b| format!("{}〜{}", b.first, b.last()))
            .collect::<Vec<_>>()
            .join("・"),
        drums.len()
    );
    let bgm_peaks = peaks(&samples, rate);
    Ok(MixDemo {
        bgm: crate::audio::Sound::from_samples(samples),
        drums: drums.into(),
        len_ms: medley.len_ms,
        level,
        song,
        notes: counts,
        pieces: medley.parts.clone(),
        bgm_peaks,
    })
}

/// くり返しの中で鳴らすドラム（区間に入る音符だけ。時刻の順）。音の長さはくり返しの区間の終わりまで
fn loop_hits(
    medley: &Medley,
    voices: &[crate::chart_sound::AutoVoice],
    sounds: &HashMap<u16, crate::audio::Sound>,
) -> Vec<LoopHit> {
    let mut hits: Vec<LoopHit> = voices
        .iter()
        .filter_map(|v| {
            let at_ms = medley.place(v.ms)?;
            Some(LoopHit {
                at_ms,
                sound: sounds.get(&v.wav)?.clone(),
                gain: v.gain,
                pan: v.pan,
                len_ms: v.len_ms,
                part: v.part,
            })
        })
        .collect();
    hits.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drums_land_in_the_loop_and_bgm_stays_out() {
        let dir = std::env::temp_dir().join(format!("nxt-mix-demo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 小さな音（48 kHz・16 bit・モノラル、0.1 秒）の WAV
        let wav = |name: &str| {
            let data: Vec<u8> = (0..4800)
                .flat_map(|i| (((i % 50) as i16 - 25) * 400).to_le_bytes())
                .collect();
            let mut b = Vec::new();
            b.extend(b"RIFF");
            b.extend((36 + data.len() as u32).to_le_bytes());
            b.extend(b"WAVEfmt ");
            b.extend(16u32.to_le_bytes());
            b.extend(1u16.to_le_bytes());
            b.extend(1u16.to_le_bytes());
            b.extend(48_000u32.to_le_bytes());
            b.extend(96_000u32.to_le_bytes());
            b.extend(2u16.to_le_bytes());
            b.extend(16u16.to_le_bytes());
            b.extend(b"data");
            b.extend((data.len() as u32).to_le_bytes());
            b.extend(data);
            std::fs::write(dir.join(name), b).unwrap();
        };
        for n in ["bgm.wav", "sd.wav", "hh.wav", "clap.wav"] {
            wav(n);
        }
        // BPM 120 で 1 小節 2 秒。小節 1〜4 にスネアとハイハット、小節 3 にクラップ
        let mut text = String::from(
            "#BPM 120\n#WAV01: bgm.wav\n#WAV02: sd.wav\n#WAV03: hh.wav\n#WAV04: clap.wav\n#00101: 01\n",
        );
        for m in 1..=4 {
            text += &format!("#{m:03}12: 0002\n#{m:03}11: 03030303\n");
        }
        text += "#00316: 04\n";
        let path = dir.join("chart.dtx");
        std::fs::write(&path, text).unwrap();
        let auto = AutoMix {
            even_parts: true,
            ..AutoMix::default()
        };
        let demo = prepare(&path, None, 48_000, auto).unwrap();
        assert_eq!(demo.notes[Part::Sd.index()], 4);
        assert_eq!(demo.notes[Part::Hh.index()], 16);
        assert_eq!(demo.notes[Part::Special.index()], 1);
        assert_eq!(demo.notes[Part::Rd.index()], 0);
        // ドラムはくり返しの中の時刻の順で、BGM の音は入れない
        assert!(!demo.drums.is_empty());
        assert!(demo.drums.windows(2).all(|w| w[0].at_ms <= w[1].at_ms));
        assert!(demo.drums.iter().all(|h| h.part != Part::Bgm));
        assert!(demo.drums.iter().all(|h| h.at_ms < demo.len_ms));
        // クラップの鳴る小節 3 もつないである
        assert!(
            demo.pieces
                .iter()
                .any(|p| (p.bars.first..p.bars.first + p.bars.count).contains(&3))
        );
        assert!(demo.drums.iter().any(|h| h.part == Part::Special));
        std::fs::remove_dir_all(&dir).ok();
    }
}
