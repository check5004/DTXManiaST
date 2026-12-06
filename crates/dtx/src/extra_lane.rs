//! 曲ごとの追加レーン（`#EXLANE1`・`#EXLANE2`）。
//!
//! DTX のドラムのレーンは 12 本だけなので、スプラッシュやカウベルなど（[`SoundKind`]）は近いレーンに置かれる。
//! DTXManiaST は、そうした音のためにレーンを 2 本まで足して出せる。どの音をどのレーンに出すかは、
//! 遊ぶ人の設定（全部の曲）のほか、譜面の次の行で曲ごとに決められる。DTX Web Editor が書く。
//!
//! ```text
//! #EXLANE1 splash china
//! #EXLANE2 cowbell
//! ```
//!
//! 値は [`SoundKind::key`] の名前を空白か `,` で区切って並べる（大文字と小文字は問わない。知らない名前は読み飛ばす）。
//! どちらかの行があれば、譜面がこの曲の追加レーンを決めたものとし、書いていない種類は元のレーンに出す。
//! 同じ種類を両方に書いたら、1 本目にする。どの種類も追加レーンに出さないと決めた譜面は、
//! DTX Web Editor が `#EXLANE1 none` と書く（`none` は知らない名前として読み飛ばし、行があることだけが効く）。
//!
//! 上流の DTXMania は、知らないヘッダの行を読み飛ばす（5 文字のコマンドだけを音符の行として読み、
//! `EXLANE1` で始まる名前のコマンドも無い）ので、この行を足した譜面もそのまま遊べる。

use crate::parse::Chart;
use crate::sound_kind::{KindSet, SoundKind};

/// 足せるレーンの数
pub const EXTRA_LANES: usize = 2;

/// 追加レーンの行の名前（`#EXLANE1`・`#EXLANE2`）
pub const EXTRA_LANE_KEYS: [&str; EXTRA_LANES] = ["EXLANE1", "EXLANE2"];

/// 種類ごとの追加レーン（1 本目が 0、2 本目が 1。元のレーンに出す種類はどちらにも入らない）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct ExtraLanes(pub [KindSet; EXTRA_LANES]);

impl ExtraLanes {
    /// どの種類も元のレーンに出す
    pub const NONE: ExtraLanes = ExtraLanes([KindSet::EMPTY; EXTRA_LANES]);

    /// 種類 `kind` を出す追加レーン（元のレーンなら `None`）
    pub fn lane_of(&self, kind: SoundKind) -> Option<usize> {
        self.0.iter().position(|s| s.contains(kind))
    }

    /// 種類 `kind` を追加レーン `lane` に出す（`None` なら元のレーンに戻す）
    pub fn set(&mut self, kind: SoundKind, lane: Option<usize>) {
        let one = KindSet::one(kind);
        for (i, s) in self.0.iter_mut().enumerate() {
            *s = if Some(i) == lane {
                s.union(one)
            } else {
                s.minus(one)
            };
        }
    }

    /// 追加レーン `lane` に出す種類
    pub fn kinds(&self, lane: usize) -> KindSet {
        self.0.get(lane).copied().unwrap_or_default()
    }

    /// どれかの種類を出す追加レーン
    pub fn used(&self) -> [bool; EXTRA_LANES] {
        self.0.map(|s| !s.is_empty())
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|s| s.is_empty())
    }

    /// `#EXLANE1` などの値（[`SoundKind::key`] を空白で区切る。空なら空の文字列）
    pub fn value(&self, lane: usize) -> String {
        self.kinds(lane)
            .iter()
            .map(SoundKind::key)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// `#EXLANE1` などの値から（[`ExtraLanes::value`] の逆）。`values` は 1 本目から順に、行が無ければ `None`。
    /// どの行も無ければ `None`
    pub fn from_values(values: [Option<&str>; EXTRA_LANES]) -> Option<Self> {
        if values.iter().all(Option::is_none) {
            return None;
        }
        let mut out = Self::NONE;
        for (i, v) in values.iter().enumerate() {
            for word in v
                .unwrap_or("")
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|w| !w.is_empty())
            {
                let Some(kind) = SoundKind::from_key(&word.to_ascii_lowercase()) else {
                    continue;
                };
                if out.lane_of(kind).is_none() {
                    out.set(kind, Some(i));
                }
            }
        }
        Some(out)
    }
}

impl Chart {
    /// 譜面が決めた追加レーン（`#EXLANE1`・`#EXLANE2`）。どちらの行も無ければ `None`
    pub fn extra_lanes(&self) -> Option<ExtraLanes> {
        ExtraLanes::from_values(EXTRA_LANE_KEYS.map(|k| self.field(k)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SoundKind::*;

    #[test]
    fn lines_say_which_kinds_go_to_the_extra_lanes() {
        let chart = crate::load(b"#TITLE x\n#EXLANE1 Splash, CHINA\n#exlane2 cowbell bell\n");
        let lanes = chart.extra_lanes().unwrap();
        assert_eq!(lanes.lane_of(Splash), Some(0));
        assert_eq!(lanes.lane_of(China), Some(0));
        assert_eq!(lanes.lane_of(Cowbell), Some(1));
        assert_eq!(lanes.lane_of(Clap), None);
        assert_eq!(lanes.used(), [true, true]);
        assert_eq!(lanes.value(0), "splash china");
        assert_eq!(lanes.value(1), "cowbell");
        // 行が無ければ譜面は決めていない
        assert_eq!(crate::load(b"#TITLE x\n").extra_lanes(), None);
        // 空の行でも決めたことになる（どの種類も元のレーン）
        let empty = crate::load(b"#EXLANE1\n").extra_lanes().unwrap();
        assert!(empty.is_empty());
        // エディタが書く「どれも出さない」
        let none = crate::load(b"#EXLANE1: none\n").extra_lanes().unwrap();
        assert!(none.is_empty());
        // 両方に書いた種類は 1 本目
        let both = crate::load(b"#EXLANE2 clap\n#EXLANE1 clap\n")
            .extra_lanes()
            .unwrap();
        assert_eq!(both.lane_of(Clap), Some(0));
        assert_eq!(both.used(), [true, false]);
    }

    #[test]
    fn set_moves_a_kind_between_lanes() {
        let mut l = ExtraLanes::NONE;
        l.set(Splash, Some(1));
        l.set(Splash, Some(0));
        assert_eq!(l.lane_of(Splash), Some(0));
        assert_eq!(l.kinds(1), KindSet::EMPTY);
        l.set(Splash, None);
        assert!(l.is_empty());
    }
}
