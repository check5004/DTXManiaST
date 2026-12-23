//! 一時停止から続けるとき（普通の演奏と「曲を通して」）、止めた所の少し前から流して 4・3・2・1 と数える
//! （[`LeadIn`]）。いきなり止めた所から流れると、構える前に次の音符が来てしまう。止めた所より前の音符は
//! 判定が済んでいるので、叩かなくてもよい。
//!
//! 区間練習と基礎練習は、続けると周の頭から始め直すので使わない。

use egui::Color32;
use i18n::t;

use crate::gfx::{Canvas, Gfx};
use crate::settings_ui as ui;

/// 数える数
const COUNTS: usize = 4;
/// 数える間隔の範囲（ミリ秒）。1 拍がこれより短い曲は 2 拍か 4 拍ごと、長い曲は半拍ごとに数える
const STEP_MS: std::ops::RangeInclusive<f64> = 330.0..=1250.0;
/// 拍では数えられない曲（テンポを演出に使っている曲）で、数える間隔（ミリ秒）
const PLAIN_STEP_MS: f64 = 500.0;
/// 最初に数える前に流す長さ（ミリ秒）。1 つ目の音の頭が切れないように
const BEFORE_MS: f64 = 150.0;
/// 止めた所の、これより近くの拍は数えない（ミリ秒）。数え終わる前に音符が来ないように
const NEAR_MS: f64 = 60.0;
/// 続けたときに、これより短ければ数えない（ミリ秒。曲の始まりで止めたとき）
const SHORTEST_MS: f64 = 300.0;

/// 一時停止から続けるときに、止めた所の少し前から流して数える
#[derive(Debug, Clone, PartialEq)]
pub struct LeadIn {
    /// ここから流す（曲の時刻）
    pub from_ms: f64,
    /// 止めた所（曲の時刻）。ここからは叩く
    pub until_ms: f64,
    /// 数える時刻（曲の時刻。早い順）。最後が「1」
    pub counts: Vec<f64>,
}

impl LeadIn {
    /// `beats` は曲の拍の時刻（早い順）、`until_ms` は止めた所、`start_ms` は曲の時刻の始まり。
    /// 曲の始まりで止めて、数える間が無ければ None
    pub fn new(beats: &[f64], until_ms: f64, start_ms: f64) -> Option<Self> {
        let mut counts = count_times(beats, until_ms);
        counts.retain(|&ms| ms >= start_ms);
        let from_ms = (counts.first()? - BEFORE_MS).max(start_ms);
        (until_ms - from_ms >= SHORTEST_MS).then_some(Self {
            from_ms,
            until_ms,
            counts,
        })
    }

    /// 時刻 `now_ms` に出す数（4 から 1 まで減っていく。最初に数える前は、最初の数）
    pub fn left(&self, now_ms: f64) -> usize {
        let done = self.counts.partition_point(|&ms| ms <= now_ms);
        self.counts.len() + 1 - done.max(1)
    }

    /// 数の数（曲の始まりのそばでは 4 より少ない）
    pub fn total(&self) -> usize {
        self.counts.len()
    }
}

/// 止めた所までに数える時刻（早い順）。拍に合わせて 4 つ（曲の始まりのそばでは、あるだけ）
fn count_times(beats: &[f64], until_ms: f64) -> Vec<f64> {
    let plain = || {
        (1..=COUNTS)
            .rev()
            .map(|k| until_ms - PLAIN_STEP_MS * k as f64)
            .collect()
    };
    let before = &beats[..beats.partition_point(|&ms| ms < until_ms - NEAR_MS)];
    let recent = &before[before.len().saturating_sub(COUNTS + 1)..];
    let [first, .., last] = recent else {
        return recent.to_vec();
    };
    let beat = (last - first) / (recent.len() - 1) as f64;
    let mut counts: Vec<f64> = if beat > *STEP_MS.end() {
        if !STEP_MS.contains(&(beat / 2.0)) {
            return plain();
        }
        let mut halves: Vec<f64> = recent
            .windows(2)
            .flat_map(|w| [w[0], (w[0] + w[1]) / 2.0])
            .collect();
        halves.push(*last);
        halves.push(last + beat / 2.0);
        halves.retain(|&ms| ms < until_ms - NEAR_MS);
        halves.into_iter().rev().take(COUNTS).collect()
    } else {
        let Some(every) = [1, 2, 4]
            .into_iter()
            .find(|&n| STEP_MS.contains(&(beat * n as f64)))
        else {
            return plain();
        };
        let back = before.iter().rev().skip(every - 1).step_by(every);
        back.take(COUNTS).copied().collect()
    };
    counts.reverse();
    // 途中でテンポが大きく変わって、間が空きすぎるとき
    if counts
        .first()
        .is_some_and(|ms| until_ms - ms > STEP_MS.end() * (COUNTS + 1) as f64)
    {
        return plain();
    }
    counts
}

/// 残りの数を、左の列の BPM の場所に出す
pub fn draw_count(c: &Canvas, g: &mut Gfx, l: &LeadIn, now_ms: f64) {
    let (x, y, w, h) = crate::tempo_hud::COLUMN;
    let left = l.left(now_ms);
    c.fill(x, y, w, h, Color32::from_rgb(8, 6, 14));
    ui::round_frame(c, x, y, w, h, 2.0, 2.0, ui::ORANGE);
    let title = ui::bold(15.0, ui::DIM);
    let text = t("Until where you paused", "止めた所まで");
    ui::text(c, g, text, x + 12.0, y + 8.0, &title, w - 24.0);
    ui::text(
        c,
        g,
        &left.to_string(),
        x + 16.0,
        y + 26.0,
        &ui::glow(54.0),
        60.0,
    );
    for i in 0..l.total() {
        let (cx, cy) = (x + 112.0 + i as f32 * 40.0, y + 56.0);
        if i < left {
            ui::dot(c, cx, cy, 11.0, ui::ORANGE);
        } else {
            c.painter().circle_stroke(
                c.pos(cx, cy),
                11.0 * c.scale(),
                egui::Stroke::new(2.0 * c.scale(), Color32::from_gray(110)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 拍 `beat` ミリ秒の拍の列
    fn beats(beat: f64) -> Vec<f64> {
        (0..200).map(|i| f64::from(i) * beat).collect()
    }

    #[test]
    fn counts_four_beats_to_the_place_it_stopped() {
        // 120 BPM。拍と拍の間で止めた
        let l = LeadIn::new(&beats(500.0), 10_200.0, -1000.0).unwrap();
        assert_eq!(l.counts, [8500.0, 9000.0, 9500.0, 10_000.0]);
        assert_eq!((l.from_ms, l.until_ms), (8350.0, 10_200.0));
        let shown: Vec<usize> = [8350.0, 8500.0, 8999.0, 9000.0, 9600.0, 10_000.0, 10_199.0]
            .iter()
            .map(|&ms| l.left(ms))
            .collect();
        assert_eq!(shown, [4, 4, 4, 3, 2, 1, 1]);
        // 拍のすぐ後で止めたら、その拍は数えない
        let l = LeadIn::new(&beats(500.0), 10_020.0, -1000.0).unwrap();
        assert_eq!(l.counts, [8000.0, 8500.0, 9000.0, 9500.0]);
    }

    #[test]
    fn fast_and_slow_songs_are_counted_at_a_playable_pace() {
        // 240 BPM は 2 拍ごと
        let l = LeadIn::new(&beats(250.0), 10_100.0, 0.0).unwrap();
        assert_eq!(l.counts, [8250.0, 8750.0, 9250.0, 9750.0]);
        // 40 BPM は半拍ごと
        let l = LeadIn::new(&beats(1500.0), 9200.0, 0.0).unwrap();
        assert_eq!(l.counts, [6750.0, 7500.0, 8250.0, 9000.0]);
        // 始まりのそばでも、速い曲は 2 拍ごと
        let l = LeadIn::new(&beats(250.0), 1100.0, -1000.0).unwrap();
        assert_eq!(l.counts, [250.0, 750.0]);
        // テンポを演出に使っている曲（1 拍 5 ミリ秒、1 拍 1 分）
        for beat in [5.0, 60_000.0] {
            let l = LeadIn::new(&beats(beat), 150_000.0, 0.0).unwrap();
            assert_eq!(l.counts, [148_000.0, 148_500.0, 149_000.0, 149_500.0]);
        }
    }

    #[test]
    fn near_the_start_of_the_song_there_is_less_to_count() {
        let l = LeadIn::new(&beats(500.0), 1200.0, -1000.0).unwrap();
        assert_eq!(l.counts, [0.0, 500.0, 1000.0]);
        assert_eq!((l.total(), l.left(-100.0), l.left(1100.0)), (3, 3, 1));
        // 曲が始まる前か、始まってすぐなら数えない
        assert_eq!(LeadIn::new(&beats(500.0), -500.0, -1000.0), None);
        assert_eq!(LeadIn::new(&beats(500.0), 100.0, 0.0), None);
    }
}
