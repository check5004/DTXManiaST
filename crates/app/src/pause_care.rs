//! 一時停止の気づかい（普通の演奏）。
//!
//! - 叩くのをやめたら自動で一時停止する（[`Away`]）。演奏中は両手がスティックでふさがっていて、急に手を離したいとき
//!   （電話や来客、スティックを落としたなど）にキーボードへ手を伸ばせない。止まっているあいだに見逃した音符は MISS のまま
//! - 一時停止から続けるときは、止めた所の少し前から流して 4・3・2・1 と数える（[`LeadIn`]）。いきなり止めた所から
//!   流れると、構える前に次の音符が来てしまう。止めた所より前の音符は判定が済んでいるので、叩かなくてもよい
//!
//! 区間練習と基礎練習は、叩かない周で休みにするので、どちらも使わない。

use egui::Color32;
use i18n::t;

use crate::gfx::{Canvas, Gfx};
use crate::settings_ui as ui;

/// 叩かないまま、これだけ過ぎたら一時停止する（ミリ秒。最初に見逃した音符から数える）
const AWAY_MS: f64 = 5000.0;
/// ゲージが残り少ないとき（[`GaugeLeft::Low`]）と、すぐ無くなるとき（[`GaugeLeft::Last`]）は、これだけで止める
/// （ミリ秒）。続けたときに、すぐ STAGE FAILED にならないように
const AWAY_LOW_MS: f64 = 2500.0;
const AWAY_LAST_MS: f64 = 1500.0;
/// 叩くのをやめたとみなす、見逃した音符の数（いっしょに叩く音符は 1 つに数える）。
/// 音符がまばらな所で、休みを長めに取っただけのときに止めないように
const AWAY_NOTES: u32 = 4;
/// いっしょに叩く音符とみなす時刻の差（ミリ秒）
const CHORD_MS: f64 = 5.0;
/// 最後に見逃した音符からこれより過ぎていれば、音符が流れていない（休みや曲の終わり）とみなす（ミリ秒）
const FLOWING_MS: f64 = 1000.0;

/// ゲージの残り（ゲージが尽きたら途中で終わる設定のとき）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeLeft {
    /// 十分ある（尽きても終わらない設定のときも）
    Plenty,
    /// 残り少ない
    Low,
    /// 今来ている音符を見逃すと無くなる
    Last,
}

/// 叩くのをやめたかの見張り
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Away {
    /// 最後に叩いてから、最初に見逃した音符と、最後に見逃した音符の時刻
    missed_ms: Option<(f64, f64)>,
    /// 最後に叩いてから見逃した音符の数
    missed: u32,
    /// もう止めた。叩かずに続けたのなら見ているだけなので、次に叩くまで止めない
    paused: bool,
}

impl Away {
    /// 叩いた（空打ちも）
    pub fn on_hit(&mut self) {
        *self = Self::default();
    }

    /// 時刻 `note_ms` の、自分で叩く音符を見逃した
    pub fn on_miss(&mut self, note_ms: f64) {
        let Some((_, last)) = self.missed_ms.as_mut() else {
            self.missed_ms = Some((note_ms, note_ms));
            self.missed = 1;
            return;
        };
        if note_ms > *last + CHORD_MS {
            self.missed += 1;
            *last = note_ms;
        }
    }

    /// 別の所へ飛んだ（早送り・巻き戻し）。見逃した分を忘れる
    pub fn jumped(&mut self) {
        self.missed_ms = None;
        self.missed = 0;
    }

    /// 時刻 `now_ms` に一時停止するか。止めるなら、次に叩くまでもう止めない
    pub fn check(&mut self, now_ms: f64, gauge: GaugeLeft) -> bool {
        let Some((first, last)) = self.missed_ms else {
            return false;
        };
        let wait = match gauge {
            GaugeLeft::Plenty => AWAY_MS,
            GaugeLeft::Low => AWAY_LOW_MS,
            GaugeLeft::Last => AWAY_LAST_MS,
        };
        if self.paused
            || self.missed < AWAY_NOTES
            || now_ms - first < wait
            || now_ms - last > FLOWING_MS
        {
            return false;
        }
        self.paused = true;
        true
    }
}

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
    fn stops_after_a_while_without_hits() {
        let mut a = Away::default();
        // 0.5 秒ごとの音符を見逃し続ける
        for i in 0..10 {
            let ms = 1000.0 + f64::from(i) * 500.0;
            a.on_miss(ms);
            // いっしょに叩く音符は数えない
            a.on_miss(ms + 1.0);
            assert!(!a.check(ms, GaugeLeft::Plenty), "{ms}");
        }
        assert_eq!(a.missed, 10);
        a.on_miss(6000.0);
        assert!(a.check(6050.0, GaugeLeft::Plenty));
        // 叩かずに続けたら、次に叩くまで止めない
        a.jumped();
        for i in 0..40 {
            let ms = 7000.0 + f64::from(i) * 500.0;
            a.on_miss(ms);
            assert!(!a.check(ms + 100.0, GaugeLeft::Plenty));
        }
        a.on_hit();
        for i in 0..6 {
            a.on_miss(31_000.0 + f64::from(i) * 1000.0);
        }
        assert!(!a.check(35_900.0, GaugeLeft::Plenty));
        assert!(a.check(36_100.0, GaugeLeft::Plenty));
    }

    #[test]
    fn a_long_rest_or_a_few_misses_do_not_stop() {
        let mut a = Away::default();
        assert!(!a.check(60_000.0, GaugeLeft::Plenty));
        // まばらな音符を 3 つ見逃しただけ
        for ms in [10_000.0, 13_000.0, 16_000.0] {
            a.on_miss(ms);
        }
        assert!(!a.check(16_100.0, GaugeLeft::Plenty));
        // 叩けば数え直す
        a.on_hit();
        a.on_miss(18_000.0);
        assert!(!a.check(18_100.0, GaugeLeft::Plenty));
        // 続けて見逃したあと、音符が無くなった（休みか、曲の終わり）
        for ms in [18_500.0, 19_000.0, 19_500.0] {
            a.on_miss(ms);
        }
        assert!(!a.check(24_000.0, GaugeLeft::Plenty));
        // 休みのあとの音符も見逃したら止める
        a.on_miss(24_500.0);
        assert!(a.clone().check(24_600.0, GaugeLeft::Plenty));
        // 飛んだら、飛ぶ前の見逃しは忘れる
        for ms in [31_000.0, 32_000.0, 33_000.0, 34_000.0] {
            a.on_miss(ms);
        }
        a.jumped();
        a.on_miss(39_000.0);
        assert!(!a.check(39_100.0, GaugeLeft::Plenty));
    }

    #[test]
    fn stops_sooner_when_the_gauge_is_about_to_run_out() {
        let mut a = Away::default();
        for i in 0..20 {
            a.on_miss(1000.0 + f64::from(i) * 100.0);
        }
        assert!(!a.clone().check(2450.0, GaugeLeft::Last));
        assert!(a.clone().check(2950.0, GaugeLeft::Last));
        assert!(!a.check(2950.0, GaugeLeft::Low));
        for i in 0..6 {
            a.on_miss(3000.0 + f64::from(i) * 100.0);
        }
        assert!(!a.check(3550.0, GaugeLeft::Plenty));
        assert!(a.check(3550.0, GaugeLeft::Low));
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
