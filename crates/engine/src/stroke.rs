//! スネアの打ち分け（ヘッド・リムショット・クロススティック）。
//!
//! 譜面のスネアの音符は、音の響きがクロススティックの音（[`crate::snare_tone`]。名前は見ない）なら
//! クロススティックの音符、ほかは普通の音符とする。リムショットは強く叩いたスネアと響きで分けられないので、
//! 譜面の音符としては出さない（普通の音符をリムショットで叩くのは合っている）。
//! 分けない設定では、クロススティックの音符を「リム」（リムショットでもクロススティックでも合っている）にする。
//! 叩いた所は電子ドラムが送るノート番号の叩き方（[`Articulation`]）で分かる。決まりは次のとおり。
//!
//! | 譜面の音符 | ヘッド | リム（リムショット） | クロススティック |
//! | --- | --- | --- | --- |
//! | 普通の音符 | 合っている | 合っている | 違う（ヘッドで叩く） |
//! | リムショット | 違う | 合っている | 違う |
//! | クロススティック | 違う | 違う（設定で合っているにもできる） | 合っている |
//! | リム（分けない） | 違う（リムで叩く） | 合っている | 合っている |
//!
//! 普通の音符をリムショット（ヘッドとリムを同時に）で叩くのは、アクセントでよくやるので合っているとする。
//! リムショットの音符は今の譜面からは作らないが、叩いた所の種類（[`Stroke::of_hit`]）として使う。
//! 電子ドラムでクロススティックを出さない人（XStick を使わない設定など）のために、
//! クロススティックの音符をリムで叩いても合っているとする設定がある（[`SnareRule::cross_rim_ok`]）。
//! 判定（PERFECT など）は変えない。違う所を叩いたことを知らせ、結果で数えるだけに使う。

use crate::input::Articulation;

/// スネアのどこで叩く音符か / 叩いた音を鳴らすならどの音か
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stroke {
    Head,
    /// リムショット（ヘッドとリムを同時に）
    Rimshot,
    /// クロススティック（スティックを寝かせて、リムだけを叩く）
    CrossStick,
    /// リムショットかクロススティック（分けない設定のリムの音符）
    Rim,
}

/// 打ち分けの決まり（設定から）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnareRule {
    /// リムの音符をリムショットとクロススティックに分ける（分けなければどちらも [`Stroke::Rim`]）
    pub split: bool,
    /// クロススティックの音符をリム（リムショット）で叩いても合っているとする
    pub cross_rim_ok: bool,
}

impl Default for SnareRule {
    fn default() -> Self {
        Self {
            split: true,
            cross_rim_ok: false,
        }
    }
}

impl Stroke {
    /// 響きがクロススティックの音の音符の種類（分けない設定ならリム）
    pub fn of_cross_stick(rule: SnareRule) -> Self {
        if rule.split {
            Self::CrossStick
        } else {
            Self::Rim
        }
    }

    /// 叩いた所の種類（リムはリムショット、クロススティックはクロススティック、ほかはヘッド）
    pub fn of_hit(hit: Articulation) -> Self {
        match hit {
            Articulation::Rim => Self::Rimshot,
            Articulation::CrossStick => Self::CrossStick,
            _ => Self::Head,
        }
    }

    /// リムの音符か
    pub fn is_rim(self) -> bool {
        self != Self::Head
    }

    /// 叩いた所が、音符 `self` に合っていないなら、叩くべきだった方（`self`）。合っていれば `None`
    pub fn wrong_for(self, hit: Articulation, rule: SnareRule) -> Option<Self> {
        use Articulation::{CrossStick, Rim};
        let ok = match self {
            Self::Head => hit != CrossStick,
            Self::Rimshot => hit == Rim,
            Self::CrossStick => hit == CrossStick || (rule.cross_rim_ok && hit == Rim),
            Self::Rim => matches!(hit, Rim | CrossStick),
        };
        (!ok).then_some(self)
    }

    /// 叩いた所で鳴らす音の種類。音符に合っていればその音符の種類、違っていれば叩いた所の種類
    /// （リムショットの音符をヘッドで叩いたらヘッドの音、普通の音符をクロススティックで叩いたらクロススティックの音）
    pub fn sound_for(self, hit: Articulation, rule: SnareRule) -> Self {
        match self.wrong_for(hit, rule) {
            None => self,
            Some(_) => Self::of_hit(hit),
        }
    }
}

/// 1 種類の音符を電子ドラムで叩いた数（キーボードと自動は数えない）と、そのうち合っていた数
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StrokeCount {
    pub hit: u32,
    pub ok: u32,
}

/// 1 回の演奏のスネアの打ち分けの数
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrokeTally {
    pub head: StrokeCount,
    pub rimshot: StrokeCount,
    pub cross: StrokeCount,
    /// 分けない設定のリムの音符
    pub rim: StrokeCount,
    /// リムの音符を違う所で叩いた小節（小さい順、重なりなし）。種類ごと
    pub rimshot_missed: Vec<u32>,
    pub cross_missed: Vec<u32>,
    pub rim_missed: Vec<u32>,
}

impl StrokeTally {
    /// スネアの音符を 1 つ数える。`measure` は音符の小節
    pub fn add(&mut self, note: Stroke, hit: Articulation, measure: u32, rule: SnareRule) {
        let ok = note.wrong_for(hit, rule).is_none();
        let (count, missed) = match note {
            Stroke::Head => (&mut self.head, None),
            Stroke::Rimshot => (&mut self.rimshot, Some(&mut self.rimshot_missed)),
            Stroke::CrossStick => (&mut self.cross, Some(&mut self.cross_missed)),
            Stroke::Rim => (&mut self.rim, Some(&mut self.rim_missed)),
        };
        count.hit += 1;
        if ok {
            count.ok += 1;
        } else if let Some(m) = missed
            && let Err(i) = m.binary_search(&measure)
        {
            m.insert(i, measure);
        }
    }

    /// 1 つでも数えた
    pub fn any(&self) -> bool {
        self.head.hit + self.rimshot.hit + self.cross.hit + self.rim.hit > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Articulation::*;

    const SPLIT: SnareRule = SnareRule {
        split: true,
        cross_rim_ok: false,
    };

    #[test]
    fn cross_stick_sounds_are_rim_notes_when_not_split() {
        assert_eq!(Stroke::of_cross_stick(SPLIT), Stroke::CrossStick);
        let one = SnareRule {
            split: false,
            ..SPLIT
        };
        assert_eq!(Stroke::of_cross_stick(one), Stroke::Rim);
    }

    #[test]
    fn rules() {
        let w = |note: Stroke, hit| note.wrong_for(hit, SPLIT);
        assert_eq!(w(Stroke::Head, Head), None);
        assert_eq!(w(Stroke::Head, Rim), None);
        assert_eq!(w(Stroke::Head, CrossStick), Some(Stroke::Head));
        assert_eq!(w(Stroke::Rimshot, Rim), None);
        assert_eq!(w(Stroke::Rimshot, Head), Some(Stroke::Rimshot));
        assert_eq!(w(Stroke::Rimshot, CrossStick), Some(Stroke::Rimshot));
        assert_eq!(w(Stroke::CrossStick, CrossStick), None);
        assert_eq!(w(Stroke::CrossStick, Rim), Some(Stroke::CrossStick));
        assert_eq!(w(Stroke::CrossStick, Head), Some(Stroke::CrossStick));
        assert_eq!(w(Stroke::Rim, Rim), None);
        assert_eq!(w(Stroke::Rim, CrossStick), None);
        assert_eq!(w(Stroke::Rim, Head), Some(Stroke::Rim));
        // スネアにシンバルのパッドを割り当てたときなど（ヘッドと同じ扱い）
        assert_eq!(w(Stroke::Rimshot, Edge), Some(Stroke::Rimshot));
        assert_eq!(w(Stroke::Head, Bow), None);
        // クロススティックの音符はリムでも合っているとする設定
        let easy = SnareRule {
            cross_rim_ok: true,
            ..SPLIT
        };
        assert_eq!(Stroke::CrossStick.wrong_for(Rim, easy), None);
        assert_eq!(
            Stroke::CrossStick.wrong_for(Head, easy),
            Some(Stroke::CrossStick)
        );
    }

    #[test]
    fn sounds_follow_where_you_hit() {
        let s = |note: Stroke, hit| note.sound_for(hit, SPLIT);
        assert_eq!(s(Stroke::Rimshot, Head), Stroke::Head);
        assert_eq!(s(Stroke::CrossStick, Rim), Stroke::Rimshot);
        assert_eq!(s(Stroke::Head, CrossStick), Stroke::CrossStick);
        assert_eq!(s(Stroke::Rim, CrossStick), Stroke::Rim);
        // リムショットは普通の音符の音のまま
        assert_eq!(s(Stroke::Head, Rim), Stroke::Head);
    }

    #[test]
    fn tally() {
        let mut t = StrokeTally::default();
        t.add(Stroke::CrossStick, CrossStick, 3, SPLIT);
        t.add(Stroke::CrossStick, Rim, 12, SPLIT);
        t.add(Stroke::CrossStick, Head, 5, SPLIT);
        t.add(Stroke::CrossStick, Rim, 12, SPLIT);
        t.add(Stroke::Rimshot, Rim, 7, SPLIT);
        t.add(Stroke::Rimshot, Head, 8, SPLIT);
        t.add(Stroke::Head, Head, 1, SPLIT);
        t.add(Stroke::Head, CrossStick, 1, SPLIT);
        assert_eq!(t.cross, StrokeCount { hit: 4, ok: 1 });
        assert_eq!(t.rimshot, StrokeCount { hit: 2, ok: 1 });
        assert_eq!(t.head, StrokeCount { hit: 2, ok: 1 });
        assert_eq!(t.cross_missed, vec![5, 12]);
        assert_eq!(t.rimshot_missed, vec![8]);
        assert!(t.rim_missed.is_empty() && t.any());
        assert!(!StrokeTally::default().any());
    }
}
