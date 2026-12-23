//! 結果の 1 ページ目のスコアの下に出す、自己ベストと前回との差。
//! 右に直近 10 回の達成率の折れ線を出す（右の端が今回、点線が今回より前の自己ベスト）。

use egui::{Color32, Shape, Stroke};
use i18n::{t, tf};

use crate::gfx::{Canvas, Gfx};
use crate::settings_ui as ui;

/// 板（スコアの下、左のパネルの上）
const X: f32 = 24.0;
const Y: f32 = 122.0;
const W: f32 = 412.0;
const H: f32 = 118.0;
/// くらべるものが無いとき（初めて最後まで叩いた）の高さ
const FIRST_H: f32 = 74.0;
/// 折れ線の場所
const GRAPH: (f32, f32, f32, f32) = (X + 294.0, Y + 18.0, 102.0, 74.0);

const UP: Color32 = Color32::from_rgb(120, 240, 130);
const DOWN: Color32 = Color32::from_rgb(120, 190, 255);
const LINE: Color32 = Color32::from_rgb(120, 200, 255);
const BEST: Color32 = Color32::from_rgb(255, 210, 58);

/// 今回の達成率と、この譜面を前に最後まで叩いたときの達成率
#[derive(Debug, Clone, PartialEq)]
pub struct Compare {
    rate: f64,
    /// 今回より前の自己ベスト
    best: Option<f64>,
    /// 直近の達成率（古い順。最後が今回）
    plays: Vec<f64>,
    /// 練習の「曲を通して」なら、その速度（%）。同じ速度で叩いたものとだけくらべる
    speed: Option<u32>,
}

impl Compare {
    /// 折れ線に出す回数（今回も入れて）
    pub const PLAYS: usize = 10;

    /// `earlier` は今回より前の達成率（新しい順）
    pub fn new(rate: f64, best: Option<f64>, earlier: &[f64]) -> Self {
        let mut plays: Vec<f64> = earlier
            .iter()
            .take(Self::PLAYS - 1)
            .rev()
            .copied()
            .collect();
        plays.push(rate);
        Self {
            rate,
            best,
            plays,
            speed: None,
        }
    }

    /// 練習の「曲を通して」。`earlier` は同じ速度 `percent`（%）で最後まで叩いた、これまでの達成率すべて（新しい順）
    pub fn at_speed(percent: u32, rate: f64, earlier: &[f64]) -> Self {
        let best = earlier.iter().copied().reduce(f64::max);
        Self {
            speed: Some(percent),
            ..Self::new(rate, best, earlier)
        }
    }

    /// 前回の達成率
    fn last(&self) -> Option<f64> {
        self.plays.iter().rev().nth(1).copied()
    }

    /// 自己ベストを更新した
    fn record(&self) -> bool {
        self.best.is_some_and(|b| self.rate > b)
    }

    /// 見せる行（名前、前の値、差）
    fn rows(&self) -> Vec<(&'static str, f64, f64)> {
        let best = if self.record() {
            t("Previous Best", "前のベスト")
        } else {
            t("Best", "自己ベスト")
        };
        [(best, self.best), (t("Last Time", "前回"), self.last())]
            .into_iter()
            .filter_map(|(name, from)| Some((name, from?, difference(self.rate, from?))))
            .collect()
    }

    pub fn draw(&self, c: &Canvas, g: &mut Gfx) {
        let rows = self.rows();
        let h = if rows.is_empty() { FIRST_H } else { H };
        c.fill(X, Y, W, h, Color32::from_rgba_unmultiplied(8, 8, 16, 225));
        c.frame(X, Y, W, h, Color32::from_gray(150));
        let title = match self.speed {
            Some(s) => tf!("Accuracy at {s}% Speed", "達成率の変化（速度 {s}%）"),
            None => t("Accuracy", "達成率の変化").to_owned(),
        };
        ui::text(
            c,
            g,
            &title,
            X + 14.0,
            Y + 8.0,
            &ui::plain(13.0, ui::MUTED),
            200.0,
        );
        if rows.is_empty() {
            let first = match self.speed {
                Some(s) => tf!(
                    "First clear at {s}%! Your progress shows here from now on.",
                    "{s}% では初めてのクリアです。次からは、前回との差が出ます。"
                ),
                None => t(
                    "First clear! From the next play, your progress shows here.",
                    "初めてのクリアです。次からは、前回との差がここに出ます。",
                )
                .to_owned(),
            };
            ui::text(
                c,
                g,
                &first,
                X + 14.0,
                Y + 36.0,
                &ui::plain(15.0, ui::TEXT),
                W - 28.0,
            );
            return;
        }
        for (i, (name, from, d)) in rows.into_iter().enumerate() {
            let y = Y + 34.0 + i as f32 * 38.0;
            ui::text(
                c,
                g,
                name,
                X + 14.0,
                y + 4.0,
                &ui::plain(15.0, ui::DIM),
                88.0,
            );
            let from = format!("{from:.2} %");
            ui::text_right(
                c,
                g,
                &from,
                X + 176.0,
                y + 3.0,
                &ui::plain(16.0, ui::TEXT),
                76.0,
            );
            let (color, dir) = match d {
                d if d > 0.0 => (UP, Some(-2)),
                d if d < 0.0 => (DOWN, Some(2)),
                _ => (ui::DIM, None),
            };
            if let Some(dir) = dir {
                ui::triangle(c, X + 192.0, y + 14.0, 11.0, dir, color);
            }
            ui::text(
                c,
                g,
                &difference_text(d),
                X + 204.0,
                y - 1.0,
                &ui::bold(22.0, color),
                78.0,
            );
        }
        self.draw_graph(c, g);
    }

    /// 直近の達成率の折れ線
    fn draw_graph(&self, c: &Canvas, g: &mut Gfx) {
        let (x, y, w, h) = GRAPH;
        c.fill(
            x - 12.0,
            Y + 10.0,
            1.0,
            H - 20.0,
            Color32::from_white_alpha(36),
        );
        let points = self.points();
        let at = |&(px, py): &(f32, f32)| c.pos(x + 6.0 + (w - 12.0) * px, y + h * (1.0 - py));
        if let Some(best) = self.best {
            let by = c.pos(0.0, y + h * (1.0 - self.height(best))).y;
            c.painter().extend(Shape::dashed_line(
                &[
                    egui::pos2(c.pos(x, 0.0).x, by),
                    egui::pos2(c.pos(x + w, 0.0).x, by),
                ],
                Stroke::new(c.scale(), BEST.gamma_multiply(0.7)),
                5.0 * c.scale(),
                4.0 * c.scale(),
            ));
        }
        let line: Vec<egui::Pos2> = points.iter().map(at).collect();
        for p in &line[..line.len() - 1] {
            c.painter().circle_filled(*p, 2.6 * c.scale(), LINE);
        }
        c.painter().add(Shape::line(
            line.clone(),
            Stroke::new(2.0 * c.scale(), LINE),
        ));
        if let Some(p) = line.last() {
            c.painter().circle_filled(*p, 5.5 * c.scale(), ui::ORANGE);
        }
        let n = points.len();
        ui::text_center(
            c,
            g,
            &tf!("Last {n} Plays", "直近 {n} 回"),
            x + w / 2.0,
            Y + H - 19.0,
            &ui::plain(11.5, ui::MUTED),
            w,
        );
    }

    /// 折れ線の点（横も縦も 0〜1。下が 0）
    fn points(&self) -> Vec<(f32, f32)> {
        let steps = (self.plays.len() - 1).max(1) as f32;
        self.plays
            .iter()
            .enumerate()
            .map(|(i, &v)| (i as f32 / steps, self.height(v)))
            .collect()
    }

    /// 達成率の高さ（0〜1）。いちばん低い回といちばん高い回（自己ベストも）の上下に 1 % ずつ空ける
    fn height(&self, v: f64) -> f32 {
        let all = self.plays.iter().copied().chain(self.best);
        let (lo, hi) = all.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        ((v - lo + 1.0) / (hi - lo + 2.0)) as f32
    }
}

/// 画面に出ている小数 2 桁の数どうしの差（見えている数で引き算が合うように）
fn difference(now: f64, from: f64) -> f64 {
    let shown = |v: f64| (v * 100.0).round();
    (shown(now) - shown(from)) / 100.0
}

fn difference_text(d: f64) -> String {
    if d == 0.0 {
        "±0.00".to_owned()
    } else {
        format!("{d:+.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_match_the_numbers_on_screen() {
        // 82.375 は 82.38、81.034 は 81.03 と出るので、差は 1.35
        assert_eq!(difference_text(difference(82.375, 81.034)), "+1.35");
        assert_eq!(difference_text(difference(70.0, 75.5)), "-5.50");
        assert_eq!(difference_text(difference(80.001, 80.004)), "±0.00");
    }

    #[test]
    fn the_last_play_and_the_best_come_from_before() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let k = Compare::new(82.0, Some(85.0), &[78.0, 85.0, 60.0]);
        assert_eq!(k.rows(), [("自己ベスト", 85.0, -3.0), ("前回", 78.0, 4.0)]);
        assert_eq!(k.plays, [60.0, 85.0, 78.0, 82.0]);
        // 更新したら、くらべる相手は「前のベスト」
        let k = Compare::new(90.0, Some(85.0), &[78.0, 85.0]);
        assert_eq!(k.rows()[0], ("前のベスト", 85.0, 5.0));
        // 初めてなら、くらべるものは無い
        assert!(Compare::new(90.0, None, &[]).rows().is_empty());
    }

    #[test]
    fn slowed_plays_take_the_best_from_every_earlier_one() {
        let mut earlier = vec![70.0; 20];
        earlier.push(88.0);
        let k = Compare::at_speed(80, 75.0, &earlier);
        // 折れ線に出ない古いものでも、自己ベストになる
        assert_eq!((k.best, k.last()), (Some(88.0), Some(70.0)));
        assert_eq!(k.plays.len(), Compare::PLAYS);
        assert!(Compare::at_speed(80, 75.0, &[]).rows().is_empty());
    }

    #[test]
    fn the_graph_keeps_ten_plays_inside() {
        let earlier: Vec<f64> = (0..30).map(|i| 90.0 - f64::from(i)).collect();
        // いちばん古い回の外に、もっと高い自己ベストがある
        let k = Compare::new(91.0, Some(99.0), &earlier);
        let p = k.points();
        assert_eq!(p.len(), Compare::PLAYS);
        assert_eq!((p[0].0, p[9].0), (0.0, 1.0));
        assert!(p.windows(2).all(|w| w[0].1 < w[1].1));
        assert!(
            p.iter()
                .all(|&(_, y)| y > 0.0 && y < k.height(99.0) && k.height(99.0) < 1.0)
        );
        // 1 回目でも、同じ数ばかりでも割れない
        assert_eq!(Compare::new(50.0, None, &[]).points(), [(0.0, 0.5)]);
        assert!(
            Compare::new(50.0, Some(50.0), &[50.0, 50.0])
                .points()
                .iter()
                .all(|p| p.1 == 0.5)
        );
    }
}
