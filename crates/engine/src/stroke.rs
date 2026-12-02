//! スネアの打ち分け（ヘッド・リムショット・クロススティック）。
//!
//! 譜面のスネアの音符は、リムの音らしい音（[`dtx::Chart::rim_names`]）ならリムの音符、ほかは普通の音符とする。
//! リムの音符は、名前の手がかりと音そのもの（[`snare_body_db`]）でリムショットかクロススティックに分ける
//! （[`Stroke::of_rim`]）。分けない設定では、どちらも「リム」（どちらで叩いても合っている）にまとめる。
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
//! 電子ドラムでクロススティックを出さない人（XStick を使わない設定など）のために、
//! クロススティックの音符をリムで叩いても合っているとする設定がある（[`SnareRule::cross_rim_ok`]）。
//! 判定（PERFECT など）は変えない。違う所を叩いたことを知らせ、結果で数えるだけに使う。

use dtx::RimName;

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

/// 音の胴鳴りの目安（[`snare_body_db`]）がこれより下なら、「コッ」と鳴るだけのクロススティック
pub const CROSS_STICK_BELOW_DB: f32 = -3.0;
/// 音の胴鳴りの目安がこれ以上なら、スネアの響きが強いリムショット
pub const RIMSHOT_FROM_DB: f32 = 1.8;

impl Stroke {
    /// リムの音符の種類。名前の手がかり `name` と、音の胴鳴りの目安 `body_db`（読めなければ `None`）から。
    /// 名前がクロススティックならクロススティック。名前がリムショットなら、音がはっきり「コッ」でなければリムショット。
    /// 名前がリムだけなら、音がスネアらしく響けばリムショット。決まらなければクロススティック
    /// （DTX のリムの音はほとんどクロススティックで、本物のリムショットは普通の音符で書かれることが多い）
    pub fn of_rim(name: RimName, body_db: Option<f32>, rule: SnareRule) -> Self {
        if !rule.split {
            return Self::Rim;
        }
        match (name, body_db) {
            (RimName::CrossStick, _) => Self::CrossStick,
            (RimName::Rimshot, Some(db)) if db < CROSS_STICK_BELOW_DB => Self::CrossStick,
            (RimName::Rimshot, _) => Self::Rimshot,
            (RimName::Rim, Some(db)) if db >= RIMSHOT_FROM_DB => Self::Rimshot,
            (RimName::Rim, _) => Self::CrossStick,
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

/// 音の胴鳴りの目安（デシベル）。一番大きい所から 60 ミリ秒の、スネアの胴鳴り（120〜300 Hz）の強さと、
/// 「コッ」という所（300〜700・700〜1,500・1,500〜3,000 Hz のうち一番強い帯）の強さの比。
/// クロススティックは胴鳴りが弱く（マイナス）、リムショットはスネアと同じく胴鳴りが強い（プラス）。
/// フリーのドラム音源 36 音で、[`CROSS_STICK_BELOW_DB`] より下と [`RIMSHOT_FROM_DB`] 以上で 30 音が分かれ、
/// 逆の側に出た音は無かった。`mono` は 1 チャンネルの音、`rate` はその 1 秒の数。短すぎるか無音なら `None`
pub fn snare_body_db(mono: &[f32], rate: u32) -> Option<f32> {
    let rate_f = rate as f32;
    // 5 ミリ秒ごとの強さで、一番大きい所を探す
    let step = (rate / 200).max(1) as usize;
    let peak = mono
        .chunks(step)
        .enumerate()
        .map(|(i, c)| (i, c.iter().map(|v| v * v).sum::<f32>()))
        .max_by(|a, b| a.1.total_cmp(&b.1))?
        .0;
    let start = peak * step;
    let n = ((rate_f * 0.06) as usize).min(mono.len() - start);
    if n < (rate / 50) as usize {
        return None;
    }
    let part = &mono[start..start + n];
    // ハン窓をかけ、要る周波数だけ DFT で強さを出す
    let windowed: Vec<f32> = part
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n - 1) as f32).cos();
            v * w
        })
        .collect();
    let bin_hz = rate_f / n as f32;
    let band = |lo: f32, hi: f32| -> f32 {
        let first = (lo / bin_hz).ceil() as usize;
        let last = (hi / bin_hz).ceil() as usize;
        (first..last)
            .map(|k| {
                let w = std::f32::consts::TAU * k as f32 / n as f32;
                let (mut re, mut im) = (0.0f32, 0.0f32);
                for (i, v) in windowed.iter().enumerate() {
                    let (s, c) = (w * i as f32).sin_cos();
                    re += v * c;
                    im -= v * s;
                }
                re * re + im * im
            })
            .sum()
    };
    let body = band(120.0, 300.0);
    let click = band(300.0, 700.0)
        .max(band(700.0, 1500.0))
        .max(band(1500.0, 3000.0));
    if body + click <= f32::EPSILON {
        return None;
    }
    Some(10.0 * ((body + 1e-12) / (click + 1e-12)).log10())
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
    fn rim_notes_are_told_apart_by_name_then_sound() {
        use RimName as N;
        let of = |name, db| Stroke::of_rim(name, db, SPLIT);
        assert_eq!(of(N::CrossStick, Some(8.0)), Stroke::CrossStick);
        assert_eq!(of(N::Rimshot, None), Stroke::Rimshot);
        assert_eq!(of(N::Rimshot, Some(-1.0)), Stroke::Rimshot);
        // rimshot という名前でも「コッ」と鳴るだけならクロススティック（ドラムマシンの Rim Shot）
        assert_eq!(of(N::Rimshot, Some(-6.0)), Stroke::CrossStick);
        assert_eq!(of(N::Rim, Some(4.0)), Stroke::Rimshot);
        assert_eq!(of(N::Rim, Some(RIMSHOT_FROM_DB)), Stroke::Rimshot);
        // 決まらなければクロススティック
        assert_eq!(of(N::Rim, Some(0.0)), Stroke::CrossStick);
        assert_eq!(of(N::Rim, None), Stroke::CrossStick);
        // 分けない設定
        let one = SnareRule {
            split: false,
            ..SPLIT
        };
        assert_eq!(Stroke::of_rim(N::CrossStick, None, one), Stroke::Rim);
        assert_eq!(Stroke::of_rim(N::Rimshot, None, one), Stroke::Rim);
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

    /// 減っていく正弦波（`hz` の高さ、`decay_ms` で 1/e）
    fn ping(hz: f32, decay_ms: f32, rate: u32) -> Vec<f32> {
        (0..rate / 4)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (std::f32::consts::TAU * hz * t).sin() * (-t * 1000.0 / decay_ms).exp()
            })
            .collect()
    }

    #[test]
    fn body_db_tells_a_snare_ring_from_a_click() {
        let rate = 44_100;
        // 胴鳴り（200 Hz）が強い音はプラス、「コッ」（1 kHz）だけの音はマイナス
        let snare: Vec<f32> = ping(200.0, 80.0, rate)
            .iter()
            .zip(ping(1000.0, 20.0, rate))
            .map(|(a, b)| a + 0.3 * b)
            .collect();
        let click: Vec<f32> = ping(1000.0, 20.0, rate)
            .iter()
            .zip(ping(200.0, 30.0, rate))
            .map(|(a, b)| a + 0.1 * b)
            .collect();
        let s = snare_body_db(&snare, rate).unwrap();
        let c = snare_body_db(&click, rate).unwrap();
        assert!(s > RIMSHOT_FROM_DB, "{s}");
        assert!(c < CROSS_STICK_BELOW_DB, "{c}");
        // 無音や短すぎる音は分からない
        assert_eq!(snare_body_db(&[0.0; 4000], rate), None);
        assert_eq!(snare_body_db(&[0.5; 100], rate), None);
        assert_eq!(snare_body_db(&[], rate), None);
    }
}
