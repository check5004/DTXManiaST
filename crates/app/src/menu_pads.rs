//! メニューの画面に届いた電子ドラムの打撃のうち、操作として受けるものを選ぶ。
//!
//! 電子ドラムは、スティックが触れただけの弱い打撃や、1 打の振動で隣のパッドが鳴った打撃も送ってくる。
//! 曲や項目を送るパッドなら 1 つ動くだけだが、決定や戻るに当たると画面が変わってしまう。そこで、
//!
//! - ほぼ同時に届いた別のパッドは、いちばん強いものだけを受ける（[`MenuPads::ready`]）
//! - 決定・戻るなどの操作は、そのパッドのいつもの強さに比べて弱すぎる打撃と、同じパッドの二度打ちでは
//!   動かさない（[`MenuPads::judge`]）。必要な強さは設定で選べる（[`Firmness`]）
//!
//! 曲や項目を送るパッドは速く続けて（ロールで）叩くので、弱くても、続けて届いてもそのまま受ける。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use dtx::DrumLane;
use engine::input::Pad;

use crate::pad_guard::same_pad;
use crate::{midi, touch};

/// 別のパッドの打撃がこれより近ければ、同じ 1 打で鳴ったものとする
const TOGETHER_US: i64 = 40_000;
/// あとから届く強い打撃を待つ時間。届いてからこれだけ待って渡す（送る速さは変わらない）
const WAIT_US: i64 = 20_000;
/// 決定や戻るで、同じパッドの打撃がこれより近ければ二度打ちとする
const BOUNCE_US: i64 = 70_000;
/// 弱すぎる打撃が同じパッドでこの時間のうちに 2 回続いたら、わざと叩いているとみて知らせる
const AGAIN_US: i64 = 1_500_000;
/// その知らせを出しておく時間
const HINT_FOR: Duration = Duration::from_millis(2500);

/// 決定や戻るに必要な強さ（設定「決定・戻るに必要な強さ」）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Firmness {
    /// どの強さでも
    Any,
    Light,
    #[default]
    Normal,
    Firm,
}

impl Firmness {
    /// 設定の選択肢の並び（[`crate::settings::MENU_FIRMNESS`]）
    pub const ALL: [Self; 4] = [Self::Any, Self::Light, Self::Normal, Self::Firm];

    /// 必要な強さ（そのパッドのいつもの強さを 1 として）
    pub fn needed(self) -> f32 {
        match self {
            Self::Any => 0.0,
            Self::Light => 0.15,
            Self::Normal => 0.25,
            Self::Firm => 0.4,
        }
    }
}

/// メニューの画面に届いた 1 打
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuHit {
    pub lane: DrumLane,
    pub at_us: i64,
    /// 強さ（そのパッドのいつもの強さを 1 として。[`touch::strength`]）
    pub strength: f32,
    /// マウスでしたもの（画面の下の操作の説明を押した、ホイールを回した）。強さや二度打ちは見ない
    pub clicked: bool,
}

impl MenuHit {
    /// MIDI のポート `port` の、レーン `lane` のパッド `pad` を強さ `velocity` で叩いた
    pub fn new(port: &str, lane: DrumLane, pad: Pad, velocity: u8, at_us: i64) -> Self {
        Self {
            lane,
            at_us,
            strength: touch::strength(midi::base_name(port), &format!("{pad:?}"), velocity),
            clicked: false,
        }
    }

    /// マウスで、このパッドを叩いたのと同じことをした
    pub fn click(lane: DrumLane, at_us: i64) -> Self {
        Self {
            lane,
            at_us,
            strength: 1.0,
            clicked: true,
        }
    }
}

/// 決定や戻るの打撃をどうするか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Take,
    /// 二度打ち、または触れただけの弱い打撃
    Ignore,
}

/// 届いた打撃のうち、まだ渡していないものと、少し前に渡したもの
#[derive(Debug, Default)]
pub struct MenuPads {
    waiting: VecDeque<MenuHit>,
    /// 最後に渡した打撃
    last: Option<MenuHit>,
    /// 決定や戻るとして最後に受けた打撃（パッドと時刻）
    taken: Option<(DrumLane, i64)>,
    /// 弱すぎて受けなかった打撃（パッドと時刻）
    soft: Option<(DrumLane, i64)>,
    /// 弱すぎると知らせているパッドと、知らせ始めた時刻
    hint: Option<(DrumLane, Instant)>,
    /// 最後に届いた打撃（設定の画面に強さを出す）
    seen: Option<(DrumLane, f32)>,
}

impl MenuPads {
    /// 打撃が届いた（届いた順に）。足で踏むパッドはメニューの操作に使わないので入れない
    pub fn push(&mut self, hit: MenuHit) {
        if matches!(hit.lane, DrumLane::BD | DrumLane::LP | DrumLane::LBD) {
            return;
        }
        self.seen = Some((hit.lane, hit.strength));
        self.waiting.push_back(hit);
    }

    /// メニューでない画面に移った。まだ渡していない打撃を捨てる
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.hint = None;
    }

    /// 渡してよくなった打撃。ほぼ同時に別のパッドがもっと強く鳴っていたものは、1 打の振動で鳴ったものとして除く
    pub fn ready(&mut self, now_us: i64) -> Vec<MenuHit> {
        let mut out = Vec::new();
        while let Some(&hit) = self.waiting.front() {
            if now_us - hit.at_us < WAIT_US {
                break;
            }
            self.waiting.pop_front();
            let together = |o: &MenuHit| {
                same_pad(o.lane) != same_pad(hit.lane) && (o.at_us - hit.at_us).abs() <= TOGETHER_US
            };
            let covered = self
                .last
                .is_some_and(|l| together(&l) && l.strength >= hit.strength)
                || self
                    .waiting
                    .iter()
                    .any(|o| together(o) && o.strength > hit.strength);
            if covered {
                continue;
            }
            self.last = Some(hit);
            out.push(hit);
        }
        out
    }

    /// 決定や戻るとして受けるか。`needed` は必要な強さ（[`Firmness::needed`]）
    pub fn judge(&mut self, hit: MenuHit, needed: f32, now: Instant) -> Verdict {
        if hit.clicked {
            return Verdict::Take;
        }
        let lane = same_pad(hit.lane);
        let near = |at: Option<(DrumLane, i64)>, within: i64| {
            at.is_some_and(|(l, t)| l == lane && (0..=within).contains(&(hit.at_us - t)))
        };
        if near(self.taken, BOUNCE_US) {
            return Verdict::Ignore;
        }
        if hit.strength < needed {
            // 振動で 2 回鳴っただけなら、わざと叩いたとはみない
            if near(self.soft, AGAIN_US) && !near(self.soft, BOUNCE_US) {
                self.hint = Some((lane, now));
            }
            self.soft = Some((lane, hit.at_us));
            return Verdict::Ignore;
        }
        self.taken = Some((lane, hit.at_us));
        self.soft = None;
        self.hint = None;
        Verdict::Take
    }

    /// 弱すぎると知らせるパッド
    pub fn hint(&self, now: Instant) -> Option<DrumLane> {
        self.hint
            .filter(|&(_, t)| now.saturating_duration_since(t) < HINT_FOR)
            .map(|(lane, _)| lane)
    }

    /// 最後に届いた打撃のパッドと強さ
    pub fn seen(&self) -> Option<(DrumLane, f32)> {
        self.seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(lane: DrumLane, at_ms: i64, strength: f32) -> MenuHit {
        MenuHit {
            lane,
            at_us: at_ms * 1000,
            strength,
            clicked: false,
        }
    }

    /// 打撃を順に入れて、全部渡し終えるまで待つ（毎フレーム 16 ms おきに見る）
    fn passed(hits: &[MenuHit]) -> Vec<DrumLane> {
        let mut p = MenuPads::default();
        let mut next = 0;
        let mut out = Vec::new();
        for frame in 0..200 {
            let now = frame * 16_000;
            while next < hits.len() && hits[next].at_us <= now {
                p.push(hits[next]);
                next += 1;
            }
            out.extend(p.ready(now).into_iter().map(|h| h.lane));
        }
        out
    }

    #[test]
    fn a_pad_that_rang_with_another_is_dropped() {
        use DrumLane as L;
        // 右のシンバルを叩いた振動で、左のシンバル（戻る）も弱く鳴った。どちらが先に届いても、強いほうだけ
        assert_eq!(
            passed(&[hit(L::CY, 100, 0.9), hit(L::LC, 103, 0.3)]),
            [L::CY]
        );
        assert_eq!(
            passed(&[hit(L::LC, 100, 0.3), hit(L::CY, 103, 0.9)]),
            [L::CY]
        );
        // 少し遅れて鳴ったものも
        assert_eq!(
            passed(&[hit(L::CY, 100, 0.9), hit(L::LC, 135, 0.3)]),
            [L::CY]
        );
        // 続けて叩いた別のパッドは、どちらも受ける
        assert_eq!(
            passed(&[hit(L::LT, 100, 0.9), hit(L::CY, 180, 0.6)]),
            [L::LT, L::CY]
        );
        // 足で踏むパッドはメニューの操作に使わない
        assert_eq!(
            passed(&[hit(L::BD, 100, 1.2), hit(L::CY, 101, 0.8)]),
            [L::CY]
        );
    }

    #[test]
    fn a_soft_roll_on_one_pad_all_passes() {
        // ロール（35 ms おき、弱い打撃が混ざる）
        let roll: Vec<MenuHit> = (0..30)
            .map(|i| hit(DrumLane::LT, 100 + i * 35, 0.1 + 0.2 * (i % 3) as f32))
            .collect();
        assert_eq!(passed(&roll).len(), 30);
        // 開いたハイハットと閉じたハイハットは同じパッド
        assert_eq!(
            passed(&[hit(DrumLane::HH, 100, 0.8), hit(DrumLane::HHO, 130, 0.7)]).len(),
            2
        );
    }

    #[test]
    fn hits_wait_only_a_moment() {
        let mut p = MenuPads::default();
        p.push(hit(DrumLane::CY, 100, 1.0));
        assert!(p.ready(110_000).is_empty());
        assert_eq!(p.ready(120_000).len(), 1);
        // メニューでない画面に移ったら捨てる
        p.push(hit(DrumLane::CY, 200, 1.0));
        p.clear();
        assert!(p.ready(400_000).is_empty());
    }

    #[test]
    fn brushing_a_cymbal_does_not_select() {
        let now = Instant::now();
        let needed = Firmness::Normal.needed();
        let mut p = MenuPads::default();
        assert_eq!(
            p.judge(hit(DrumLane::LC, 0, 0.1), needed, now),
            Verdict::Ignore
        );
        assert_eq!(p.hint(now), None);
        // ふつうに叩けば、強くなくても受ける
        assert_eq!(
            p.judge(hit(DrumLane::LC, 500, 0.4), needed, now),
            Verdict::Take
        );
        // 「どの強さでも」なら、どれだけ弱くても受ける
        let any = Firmness::Any.needed();
        assert_eq!(
            p.judge(hit(DrumLane::CY, 900, 0.01), any, now),
            Verdict::Take
        );
    }

    #[test]
    fn soft_hits_twice_in_a_row_show_a_hint() {
        let now = Instant::now();
        let needed = Firmness::Normal.needed();
        let mut p = MenuPads::default();
        let mut soft = |lane, ms| {
            p.judge(hit(lane, ms, 0.1), needed, now);
            p.hint(now)
        };
        assert_eq!(soft(DrumLane::CY, 0), None);
        // 別のパッド、二度打ち、間があいたときは知らせない
        assert_eq!(soft(DrumLane::LC, 300), None);
        assert_eq!(soft(DrumLane::LC, 340), None);
        assert_eq!(soft(DrumLane::LC, 3000), None);
        assert_eq!(soft(DrumLane::LC, 3400), Some(DrumLane::LC));
        // 受けたら消す。しばらくしても消える
        assert_eq!(p.hint(now + HINT_FOR), None);
        p.judge(hit(DrumLane::LC, 3800, 0.8), needed, now);
        assert_eq!(p.hint(now), None);
    }

    #[test]
    fn one_hit_that_bounces_selects_once() {
        let now = Instant::now();
        let mut p = MenuPads::default();
        assert_eq!(p.judge(hit(DrumLane::CY, 0, 1.0), 0.25, now), Verdict::Take);
        assert_eq!(
            p.judge(hit(DrumLane::CY, 50, 0.6), 0.25, now),
            Verdict::Ignore
        );
        // 2 回叩く操作（HH 2 回など）の速さなら受ける
        assert_eq!(
            p.judge(hit(DrumLane::CY, 120, 0.9), 0.25, now),
            Verdict::Take
        );
        // 画面の下の説明を押したものは、いつでも受ける
        let click = MenuHit::click(DrumLane::CY, 130_000);
        assert_eq!(p.judge(click, 0.25, now), Verdict::Take);
    }
}
