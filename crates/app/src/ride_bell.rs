//! ライドのベル（カップ）の音符を見分ける。強い順に、譜面に書いた印（`#RIDEBELL`、[`dtx::parse_ride_bells`]）、
//! 音そのもの（[`engine::ride_bell`]。同じ譜面のライドのレーンのほかの音と比べる）、名前（音でもベルらしいときの後押しだけ）。
//! 見た目は [`crate::bell_look`]。判定は変えない。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dtx::{Chart, DrumLane, DrumNote};
use engine::ride_bell::{RideSound, RideTone, bell_sounds};

use crate::audio::load_sound;

/// 音を読む速さ（見分けは周波数で見るので、出力の速さとは関係ない）
const RATE: u32 = 44_100;

/// 譜面のライドのレーンの音符のうち、ベルの音の `#WAVzz` の番号。`dir` は譜面のフォルダ
pub fn ride_bells(chart: &Chart, notes: &[DrumNote], dir: &Path) -> BTreeSet<u16> {
    let ride: BTreeSet<u16> = notes
        .iter()
        .filter(|n| n.lane == DrumLane::RD)
        .map(|n| n.wav)
        .collect();
    if ride.is_empty() {
        return BTreeSet::new();
    }
    // 譜面に印があれば、それだけで決める（`#RIDEBELL none` ならベルの音符は無い）
    if let Some(marks) = chart.ride_bell_marks() {
        let bells: BTreeSet<u16> = marks.intersection(&ride).copied().collect();
        log::info!("ride bells from #RIDEBELL: {}", names(chart, &bells));
        return bells;
    }
    // 音のファイルごとに（同じファイルを 2 つの番号に入れた譜面もある）
    let mut files: BTreeMap<String, Vec<u16>> = BTreeMap::new();
    for &w in &ride {
        if let Some(name) = chart.wav(w) {
            files.entry(name.to_lowercase()).or_default().push(w);
        }
    }
    // 比べる相手が無く、名前の手がかりも無ければ、音を読むまでもない
    let named: BTreeSet<u16> = ride
        .iter()
        .copied()
        .filter(|&w| chart.ride_bell_named(w))
        .collect();
    if files.len() < 2 && named.is_empty() {
        return BTreeSet::new();
    }
    let mut sounds = Vec::new();
    for (file, wavs) in &files {
        let tone = chart
            .wav(wavs[0])
            .and_then(|name| measure(&dir.join(name.replace('\\', "/"))));
        sounds.extend(wavs.iter().map(|&w| RideSound {
            wav: w,
            file: file.clone(),
            tone,
            named: named.contains(&w),
        }));
    }
    for s in &sounds {
        log::debug!(
            "ride sound {}: {:?} named {}",
            chart.wav(s.wav).unwrap_or("?"),
            s.tone,
            s.named
        );
    }
    let bells = bell_sounds(&sounds);
    log::info!("ride bells by sound: {}", names(chart, &bells));
    bells
}

/// 音のファイルを読んで響きを測る（読めなければ `None`）
fn measure(path: &Path) -> Option<RideTone> {
    let sound = load_sound(path, RATE)
        .inspect_err(|e| log::warn!("ride sound {}: {e:#}", path.display()))
        .ok()?;
    let mono: Vec<f32> = sound
        .samples()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[l, r]| (l + r) * 0.5)
        .collect();
    RideTone::measure(&mono, RATE)
}

/// ログに出す音の名前
fn names(chart: &Chart, wavs: &BTreeSet<u16>) -> String {
    let v: Vec<&str> = wavs.iter().map(|&w| chart.wav(w).unwrap_or("?")).collect();
    if v.is_empty() {
        "none".to_owned()
    } else {
        v.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 音程の山と雑音を減衰させて重ねた音を、2 チャンネルの WAV に書く
    fn write_wav(path: &Path, partials: &[(f32, f32)], noise: f32) {
        let n = (RATE as f32 * 0.8) as usize;
        let mut seed = 7u32;
        let mut data = Vec::with_capacity(n * 4);
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let tone: f32 = partials
                .iter()
                .map(|&(f, a)| a * (std::f32::consts::TAU * f * t).sin())
                .sum();
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
            let v = ((-t / 0.5).exp() * (tone + noise * white) * 0.3 * 32767.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&RATE.to_le_bytes());
        b.extend_from_slice(&(RATE * 4).to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b.extend_from_slice(&data);
        std::fs::write(path, b).unwrap();
    }

    fn chart_and_notes(text: &str) -> (Chart, Vec<DrumNote>) {
        let chart = dtx::parse(text);
        let notes = dtx::TempoMap::build(&chart).drum_notes(&chart);
        (chart, notes)
    }

    #[test]
    fn by_sound_and_by_mark() {
        let dir = std::env::temp_dir().join(format!("nxt-ride-bell-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        write_wav(&dir.join("ride.wav"), &[(2210.0, 0.2), (3480.0, 0.1)], 0.6);
        write_wav(
            &dir.join("cup.wav"),
            &[(2210.0, 1.0), (3480.0, 0.5), (5120.0, 0.3)],
            0.01,
        );
        let body = "#WAV01 ride.wav\n#WAV02 cup.wav\n#00119 01020102\n";
        // 音で: 澄んだ方がベル（名前に手がかりが無くても、比べる相手があれば）
        let (chart, notes) = chart_and_notes(&format!("#BPM 120\n{body}"));
        assert_eq!(ride_bells(&chart, &notes, &dir), BTreeSet::from([2]));
        // 譜面の印が勝つ（音とは逆でも）。none ならベルは無い
        let (chart, notes) = chart_and_notes(&format!("#BPM 120\n#RIDEBELL 01\n{body}"));
        assert_eq!(ride_bells(&chart, &notes, &dir), BTreeSet::from([1]));
        let (chart, notes) = chart_and_notes(&format!("#BPM 120\n#RIDEBELL none\n{body}"));
        assert!(ride_bells(&chart, &notes, &dir).is_empty());
        // ライドの音が 1 つだけなら、名前（cup）と音の両方がベルらしいときだけベルにする
        let (chart, notes) = chart_and_notes("#BPM 120\n#WAV02 cup.wav\n#00119 0202\n");
        assert_eq!(ride_bells(&chart, &notes, &dir), BTreeSet::from([2]));
        std::fs::copy(dir.join("cup.wav"), dir.join("r2.wav")).unwrap();
        let (chart, notes) = chart_and_notes("#BPM 120\n#WAV02 r2.wav\n#00119 0202\n");
        assert!(ride_bells(&chart, &notes, &dir).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
