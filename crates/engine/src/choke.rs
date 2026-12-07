//! シンバルのチョーク（叩いたシンバルを握って音を止める）の判定。
//!
//! 譜面のチョーク（[`dtx::Choke`]）の時刻の前後 [`CHOKE_WINDOW_MS`] の間に、そのシンバルを握れば成功。
//! 叩く音符とは別に数え、スコア・達成率・コンボ・ゲージには入れない（チョークを足した譜面でも、
//! ほかの DTXMania と同じ基準で記録を比べられるように）。

use dtx::DrumLane;

use crate::judge::LaneGroups;

/// 譜面の時刻の前後これだけの間に握れば成功（ミリ秒）。握る動きは叩くより遅れやすいので、叩く音符の
/// POOR の幅より広め
pub const CHOKE_WINDOW_MS: f64 = 150.0;

/// 判定するチョーク 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChokeNote {
    /// 止める時刻（曲の時刻）
    pub ms: f64,
    /// 止めるシンバルのレーン
    pub lane: DrumLane,
}

/// チョーク 1 つの結果
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChokeResult {
    /// 握れた。`offset_ms` は握った時刻 − 譜面の時刻（マイナスは早い）
    Made { offset_ms: f64 },
    /// 握れなかった（自動で止めたものも入れない）
    Missed,
}

/// チョークの集計
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChokeTally {
    pub made: u32,
    pub missed: u32,
}

impl ChokeTally {
    /// 決まったチョークの数
    pub fn total(&self) -> u32 {
        self.made + self.missed
    }
}

/// 1 曲のチョークの判定
#[derive(Debug, Clone, Default)]
pub struct ChokeJudge {
    notes: Vec<ChokeNote>,
    results: Vec<Option<ChokeResult>>,
    /// 自動で止めるチョーク（判定しない。結果は `None` のまま）
    auto: Vec<bool>,
    /// まだ決まっていないかもしれない最初の添字
    first_open: usize,
    tally: ChokeTally,
}

impl ChokeJudge {
    /// `notes` は時刻の順
    pub fn new(notes: Vec<ChokeNote>) -> Self {
        let n = notes.len();
        Self {
            notes,
            results: vec![None; n],
            auto: vec![false; n],
            first_open: 0,
            tally: ChokeTally::default(),
        }
    }

    pub fn notes(&self) -> &[ChokeNote] {
        &self.notes
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// チョーク `i` の結果（まだか、自動なら None）
    pub fn result(&self, i: usize) -> Option<ChokeResult> {
        self.results[i]
    }

    /// チョーク `i` を自動で止める（判定しない）か
    pub fn is_auto(&self, i: usize) -> bool {
        self.auto[i]
    }

    /// `auto`（添字とチョーク）が真を返すチョークを、判定せず自動で止めるものにする（自動で叩くレーンなど）。
    /// 自動かどうかが変わったら真を返す
    pub fn set_auto(&mut self, mut auto: impl FnMut(usize, &ChokeNote) -> bool) -> bool {
        let mut changed = false;
        for (i, (a, n)) in self.auto.iter_mut().zip(&self.notes).enumerate() {
            let now = auto(i, n);
            changed |= *a != now;
            *a = now;
        }
        changed
    }

    /// 判定するチョークがある（どれも自動なら false）
    pub fn has_judged(&self) -> bool {
        self.auto.iter().any(|a| !a)
    }

    pub fn tally(&self) -> ChokeTally {
        self.tally
    }

    /// 時刻 `ms` にレーン `lane` のシンバルを握った。`groups` の寄せ方で取れる、まだ決まっていない
    /// チョークのうち、前後 [`CHOKE_WINDOW_MS`] に入るいちばん近いものを成功にし、その添字とずれを返す
    pub fn grip(&mut self, ms: f64, lane: DrumLane, groups: &LaneGroups) -> Option<(usize, f64)> {
        let from = self.notes[self.first_open..].partition_point(|n| n.ms < ms - CHOKE_WINDOW_MS)
            + self.first_open;
        let best = self.notes[from..]
            .iter()
            .enumerate()
            .take_while(|(_, n)| n.ms <= ms + CHOKE_WINDOW_MS)
            .map(|(k, n)| (from + k, n))
            .filter(|&(i, n)| {
                self.results[i].is_none() && !self.auto[i] && groups.accepts(lane, n.lane)
            })
            .min_by(|a, b| (a.1.ms - ms).abs().total_cmp(&(b.1.ms - ms).abs()))
            .map(|(i, n)| (i, ms - n.ms))?;
        self.results[best.0] = Some(ChokeResult::Made { offset_ms: best.1 });
        self.tally.made += 1;
        Some(best)
    }

    /// 時刻 `now_ms` まで進める。握る幅を過ぎたチョークを見逃しにし、その添字を返す
    pub fn advance(&mut self, now_ms: f64) -> Vec<usize> {
        let mut out = Vec::new();
        let mut i = self.first_open;
        while i < self.notes.len() && self.notes[i].ms + CHOKE_WINDOW_MS < now_ms {
            if self.results[i].is_none() && !self.auto[i] {
                self.results[i] = Some(ChokeResult::Missed);
                self.tally.missed += 1;
                out.push(i);
            }
            i += 1;
        }
        self.first_open = i;
        out
    }

    /// 曲の時刻 `ms` へ飛ぶ（早送り・巻き戻し）。`ms` から後のチョークはもう一度握れるようにし、集計からも外す
    /// （前のものはそのまま）
    pub fn jump_to(&mut self, ms: f64) {
        let at = self.notes.partition_point(|n| n.ms < ms);
        for r in &mut self.results[at..] {
            match r.take() {
                Some(ChokeResult::Made { .. }) => self.tally.made -= 1,
                Some(ChokeResult::Missed) => self.tally.missed -= 1,
                None => {}
            }
        }
        self.first_open = at;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn judge() -> ChokeJudge {
        ChokeJudge::new(vec![
            ChokeNote {
                ms: 1000.0,
                lane: DrumLane::CY,
            },
            ChokeNote {
                ms: 1100.0,
                lane: DrumLane::LC,
            },
            ChokeNote {
                ms: 2000.0,
                lane: DrumLane::CY,
            },
        ])
    }

    #[test]
    fn a_grip_near_the_choke_on_the_same_cymbal_is_made() {
        let mut j = judge();
        let g = LaneGroups::default();
        // 左シンバルを握れば、近い右シンバルのチョークではなく左シンバルのものを取る
        assert_eq!(j.grip(1040.0, DrumLane::LC, &g), Some((1, -60.0)));
        assert_eq!(j.grip(1120.0, DrumLane::CY, &g), Some((0, 120.0)));
        // 幅の外とライドは取れない
        assert_eq!(j.grip(1700.0, DrumLane::CY, &g), None);
        assert_eq!(j.grip(2000.0, DrumLane::RD, &g), None);
        assert_eq!(j.tally(), ChokeTally { made: 2, missed: 0 });
        assert_eq!(j.result(1), Some(ChokeResult::Made { offset_ms: -60.0 }));
    }

    #[test]
    fn chokes_past_the_window_are_missed_once() {
        let mut j = judge();
        assert_eq!(j.advance(1200.0), vec![0]);
        assert_eq!(j.advance(1300.0), vec![1]);
        assert_eq!(j.advance(1300.0), Vec::<usize>::new());
        assert_eq!(j.tally(), ChokeTally { made: 0, missed: 2 });
        assert_eq!(j.result(0), Some(ChokeResult::Missed));
        // 見逃したものは後から握っても取れない
        assert_eq!(j.grip(1100.0, DrumLane::LC, &LaneGroups::default()), None);
    }

    #[test]
    fn auto_chokes_are_not_judged() {
        let mut j = judge();
        assert!(j.set_auto(|_, n| n.lane == DrumLane::LC));
        assert!(!j.set_auto(|_, n| n.lane == DrumLane::LC));
        assert!(j.has_judged());
        assert_eq!(j.grip(1100.0, DrumLane::LC, &LaneGroups::default()), None);
        assert_eq!(j.advance(3000.0), vec![0, 2]);
        assert_eq!(j.result(1), None);
        assert_eq!(j.tally().total(), 2);
    }

    #[test]
    fn jumping_back_reopens_the_chokes_after_it() {
        let mut j = judge();
        j.grip(1000.0, DrumLane::CY, &LaneGroups::default());
        j.advance(3000.0);
        assert_eq!(j.tally(), ChokeTally { made: 1, missed: 2 });
        j.jump_to(1050.0);
        assert_eq!(j.tally(), ChokeTally { made: 1, missed: 0 });
        assert_eq!(j.result(2), None);
        assert_eq!(
            j.grip(2010.0, DrumLane::CY, &LaneGroups::default()),
            Some((2, 10.0))
        );
    }

    #[test]
    fn cymbal_free_lets_either_crash_choke() {
        let mut j = judge();
        let g = LaneGroups {
            cymbal_free: true,
            ..Default::default()
        };
        assert_eq!(j.grip(2000.0, DrumLane::LC, &g), Some((2, 0.0)));
    }
}
