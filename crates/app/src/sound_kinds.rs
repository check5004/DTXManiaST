//! ドラムのレーンに無い音（スプラッシュ・チャイナ・クラップなど。[`dtx::SoundKind`]）の、画面に出す名前と扱い。
//!
//! スプラッシュやチャイナは、追加のシンバルのパッドに割り当てて叩ける（割り当てなければ元のレーンのパッドで叩く）。
//! クラップやタンバリンのように叩けない音は、自動で鳴らして判定に入れない（設定で種類ごとに選ぶ）。

use dtx::{DrumLane, SoundKind};
use i18n::t;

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
    fn every_kind_has_a_name_and_a_lane() {
        for k in SoundKind::ALL {
            assert!(!label(k).is_empty());
            let _ = usual_lane(k);
        }
    }
}
