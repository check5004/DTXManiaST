//! ドラムのレーンに無い音（スプラッシュ・チャイナ・クラップなど。[`dtx::SoundKind`]）の、画面に出す名前と扱い。
//!
//! スプラッシュやチャイナは、追加のシンバルのパッドに割り当てて叩ける（割り当てなければ元のレーンのパッドで叩く）。
//! クラップやタンバリンのように叩けない音は、自動で鳴らして判定に入れない（設定で種類ごとに選ぶ）。

use std::path::Path;

use anyhow::{Context, Result};
use dtx::{DrumLane, KindSet, SoundKind, TempoMap};
use i18n::{t, tf};

/// 曲にある特殊な音の 1 種類
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindCount {
    pub kind: SoundKind,
    /// 音符の数
    pub notes: usize,
    /// 置かれたレーン（多い順）
    pub lanes: Vec<DrumLane>,
}

/// 譜面 `path` にある特殊な音を、[`SoundKind::ALL`] の順に数える（無ければ空）
pub fn count(path: &Path) -> Result<Vec<KindCount>> {
    let bytes = std::fs::read(path)
        .with_context(|| tf!("Cannot read {}", "{} を読み込めません", path.display()))?;
    let chart = dtx::load(&bytes);
    let notes = TempoMap::build(&chart).drum_notes(&chart);
    let kinds = chart.sound_kinds(&notes);
    Ok(count_notes(&notes, &kinds))
}

/// 音符 `notes` のうち、音の種類 `kinds` の音符を種類ごとに数える
pub fn count_notes(
    notes: &[dtx::DrumNote],
    kinds: &std::collections::HashMap<(u16, DrumLane), SoundKind>,
) -> Vec<KindCount> {
    SoundKind::ALL
        .into_iter()
        .filter_map(|kind| {
            let mut per_lane = [0usize; 12];
            for n in notes {
                if kinds.get(&(n.wav, n.lane)) == Some(&kind) {
                    per_lane[n.lane as usize] += 1;
                }
            }
            let total: usize = per_lane.iter().sum();
            let mut lanes: Vec<DrumLane> = DrumLane::ALL
                .into_iter()
                .filter(|&l| per_lane[l as usize] > 0)
                .collect();
            lanes.sort_by_key(|&l| std::cmp::Reverse(per_lane[l as usize]));
            (total > 0).then_some(KindCount {
                kind,
                notes: total,
                lanes,
            })
        })
        .collect()
}

/// 「CY・LC に 48 個」
pub fn where_text(c: &KindCount) -> String {
    let lanes = c
        .lanes
        .iter()
        .map(|l| l.name())
        .collect::<Vec<_>>()
        .join(t(", ", "・"));
    let n = c.notes;
    tf!("{n} in {lanes}", "{lanes} に {n} 個")
}

/// 扱いの名前（叩く・自動）
pub fn how(auto: bool) -> &'static str {
    if auto {
        t("Auto", "自動")
    } else {
        t("Play", "叩く")
    }
}

/// 「チャイナ 叩く・クラップ 自動」（`auto` は自動にする種類）。3 種類からは「叩く 2 種類・自動 1 種類」
pub fn summary(counts: &[KindCount], auto: &[SoundKind]) -> String {
    if counts.len() > 2 {
        let a = counts.iter().filter(|c| auto.contains(&c.kind)).count();
        let p = counts.len() - a;
        let mut parts = Vec::new();
        if p > 0 {
            parts.push(tf!("Play {p}", "叩く {p} 種類"));
        }
        if a > 0 {
            parts.push(tf!("Auto {a}", "自動 {a} 種類"));
        }
        return parts.join(t(" · ", "・"));
    }
    counts
        .iter()
        .map(|c| {
            let (kind, how) = (label(c.kind), how(auto.contains(&c.kind)));
            tf!("{kind}: {how}", "{kind} {how}")
        })
        .collect::<Vec<_>>()
        .join(t(" · ", "・"))
}

/// 音の種類の名前
pub fn label(kind: SoundKind) -> &'static str {
    match kind {
        SoundKind::Splash => t("Splash", "スプラッシュ"),
        SoundKind::China => t("China", "チャイナ"),
        SoundKind::Cowbell => t("Cowbell", "カウベル"),
        SoundKind::Clap => t("Clap", "クラップ"),
        SoundKind::Tambourine => t("Tambourine", "タンバリン"),
        SoundKind::Shaker => t("Shaker", "シェイカー"),
        SoundKind::Percussion => t("Percussion", "パーカッション"),
    }
}

/// 音の種類の組の名前（1 つならその名前、すべてなら「特殊な音すべて」、ほかは並べる）
pub fn set_label(kinds: KindSet) -> String {
    if kinds == KindSet::ALL {
        return t("All Special Sounds", "特殊な音すべて").to_owned();
    }
    kinds
        .iter()
        .map(label)
        .collect::<Vec<_>>()
        .join(t(", ", "・"))
}

/// 譜面にその種類の音符が無いときに、種類のパッドの空打ちを数えるレーン（作者がよく置くレーン）
pub fn usual_lane(kind: SoundKind) -> DrumLane {
    match kind {
        SoundKind::Splash | SoundKind::China => DrumLane::CY,
        SoundKind::Cowbell => DrumLane::RD,
        SoundKind::Clap => DrumLane::SD,
        SoundKind::Tambourine | SoundKind::Shaker => DrumLane::HH,
        SoundKind::Percussion => DrumLane::HT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_counted_with_their_lanes() {
        // BPM 120。CY と LC にチャイナ（CY に 2 個、LC に 1 個）、HT にクラップ 2 個、ふつうのクラッシュ 1 個
        let text = "#BPM 120\n#WAV01 crash.ogg\n#WAV02 China_52.ogg\n#WAV03 HandClap.ogg\n\
                    #00116: 01020002\n#0011A: 00000200\n#00114: 00030003\n";
        let path = std::env::temp_dir().join(format!("nxt-kind-count-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let counts = count(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            counts,
            vec![
                KindCount {
                    kind: SoundKind::China,
                    notes: 3,
                    lanes: vec![DrumLane::CY, DrumLane::LC],
                },
                KindCount {
                    kind: SoundKind::Clap,
                    notes: 2,
                    lanes: vec![DrumLane::HT],
                },
            ]
        );
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert_eq!(where_text(&counts[0]), "CY・LC に 3 個");
        assert_eq!(
            summary(&counts, &[SoundKind::Clap]),
            "チャイナ 叩く・クラップ 自動"
        );
        // 3 種類からは数だけ
        let mut more = counts.clone();
        more.push(KindCount {
            kind: SoundKind::Tambourine,
            notes: 1,
            lanes: vec![DrumLane::HH],
        });
        assert_eq!(
            summary(&more, &[SoundKind::Clap, SoundKind::Tambourine]),
            "叩く 1 種類・自動 2 種類"
        );
        assert_eq!(summary(&more, &[]), "叩く 3 種類");
    }

    #[test]
    fn every_kind_has_a_name_and_a_lane() {
        for k in SoundKind::ALL {
            assert!(!label(k).is_empty());
            let _ = usual_lane(k);
        }
    }
}
