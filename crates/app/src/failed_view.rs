//! ゲージが尽きて曲が中断したあと（STAGE FAILED）の画面。すぐに選曲へ戻さず、次にすることを選べるようにする
//! （使いにくい所の一覧の 7）。
//!
//! 記録は、ここへ来る前に残してある。「もう一度」は一時停止の「はじめからやり直す」と同じで、
//! 読み込みの画面を出さずにすぐ始める。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Color32, Rect, pos2, vec2};
use engine::practice::Section;
use i18n::t;

use crate::game::Play;
use crate::gfx::{Canvas, Gfx, Press};
use crate::play_view::{self, PlayView};
use crate::practice::section_label;
use crate::select_hud::clock;
use crate::settings_ui::{self as ui, Pad, bold, plain};

/// 失敗した所を練習するときの長さ（小節。中断した小節で終わる）と、曲の頭で中断したときの長さの下限
const PRACTICE_BARS: u32 = 8;
const MIN_BARS: u32 = 4;
/// 選ぶ行を出すまでにかける時間
const FADE_IN: Duration = Duration::from_millis(200);

/// 板の左と幅、下の端
const X: f32 = 352.0;
const W: f32 = 576.0;
const BOTTOM: f32 = 678.0;
/// 板の上から 1 行目までと、行の高さ、行から行まで
const ROWS_Y: f32 = 47.0;
const ROW_H: f32 = 44.0;
const ROW_STEP: f32 = 50.0;

/// 次にすること
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// もう一度
    Retry,
    /// ゲージが尽きても中断しない演奏で、もう一度（この 1 回だけ。設定は変えない）
    NoFail,
    /// 失敗した所を区間練習で開く
    Practice(Section),
    /// 選曲へ戻る
    Select,
}

/// 曲名と難易度の段とレベル（Discord に出すのに使う）
type Song = (String, usize, Option<f64>);

pub struct FailedView {
    pub path: PathBuf,
    song: Song,
    /// 中断した所と、曲の長さ（ミリ秒）
    at_ms: f64,
    end_ms: f64,
    rate: f64,
    /// ミスの許容数（Risky）で中断した
    risky: bool,
    rows: Vec<Next>,
    row: usize,
    opened: Instant,
}

impl FailedView {
    /// `now_ms` は中断した曲の時刻
    pub fn new(play: &Play, view: &PlayView, now_ms: f64) -> Self {
        let section = play
            .failed_measure()
            .map(|m| failed_section(m, play.notes_per_measure()));
        Self {
            path: play.path.clone(),
            song: (play.title.clone(), view.difficulty, play.level),
            at_ms: now_ms.max(0.0),
            end_ms: play.end_ms,
            rate: view.finish(play, now_ms).rate,
            risky: play.gauge.risky > 0,
            rows: rows(section),
            row: 0,
            opened: Instant::now(),
        }
    }

    pub fn song(&self) -> (&str, usize, Option<f64>) {
        (&self.song.0, self.song.1, self.song.2)
    }

    /// 上（-1）か下（1）の行へ。端では止まる。動いたら true
    pub fn step(&mut self, by: i32) -> bool {
        let last = self.rows.len() as i32 - 1;
        let to = (self.row as i32 + by).clamp(0, last) as usize;
        std::mem::replace(&mut self.row, to) != to
    }

    /// 上から `i` 番目の行を選ぶ（マウスで押したとき）
    pub fn pick(&mut self, i: usize) {
        self.row = i.min(self.rows.len() - 1);
    }

    pub fn next(&self) -> Next {
        self.rows[self.row]
    }

    /// 失敗した所を練習する行の区間（キーボードの P）
    pub fn section(&self) -> Option<Section> {
        self.rows.iter().find_map(|n| match n {
            Next::Practice(s) => Some(*s),
            _ => None,
        })
    }

    /// 行の名前と、右に添える文
    fn label(&self, next: Next) -> (&'static str, String) {
        match next {
            Next::Retry => (t("Try Again", "もう一度"), String::new()),
            Next::NoFail => (
                if self.risky {
                    t("Try Again with No Fail", "ミスの数で中断せずに、もう一度")
                } else {
                    t("Try Again with No Fail", "ゲージ切れで中断せずに、もう一度")
                },
                t("This time only", "この 1 回だけ").to_owned(),
            ),
            Next::Practice(s) => (
                t("Practice Where You Failed", "失敗した所を練習する"),
                section_label(s),
            ),
            Next::Select => (t("Back to Song Select", "選曲へ戻る"), String::new()),
        }
    }

    pub fn draw(&self, c: &Canvas, g: &mut Gfx) {
        play_view::draw_failed_picture(c, g);
        let shown = self.opened.elapsed().as_secs_f32() / FADE_IN.as_secs_f32();
        let c = &c.faded(shown.min(1.0));
        let h = ROWS_Y + ROW_STEP * self.rows.len() as f32 + 7.0;
        let y = BOTTOM - h;
        ui::pick_panel(c, X, y, W, h);
        self.draw_reached(c, g, y);
        for (i, &next) in self.rows.iter().enumerate() {
            let (x, w) = (X + 14.0, W - 28.0);
            let ry = y + ROWS_Y + ROW_STEP * i as f32;
            let color = if i == self.row {
                ui::selection(c, x, ry, w, ROW_H, 1.0);
                ui::YELLOW
            } else {
                c.fill(x, ry, w, ROW_H, Color32::from_white_alpha(9));
                ui::TEXT
            };
            let (name, note) = self.label(next);
            ui::text(c, g, name, x + 18.0, ry + 11.0, &bold(18.0, color), 372.0);
            let small = plain(14.0, ui::DIM);
            ui::text_right(c, g, &note, x + w - 16.0, ry + 14.0, &small, 140.0);
            let area = Rect::from_min_size(pos2(x, ry), vec2(w, ROW_H));
            g.pressable(area, Press::Row(i));
        }
        ui::legend(
            c,
            g,
            &[
                (&[Pad::HT], t("Up", "上")),
                (&[Pad::LT], t("Down", "下")),
                (&[Pad::CY, Pad::RD], t("Select (Enter)", "決定（Enter）")),
                (&[Pad::LC], t("Song Select (Esc)", "選曲へ戻る（Esc）")),
            ],
        );
    }

    /// 曲のどこまで進んだかと、そこまでの達成率
    fn draw_reached(&self, c: &Canvas, g: &mut Gfx, y: f32) {
        let small = plain(13.0, ui::DIM);
        ui::text(
            c,
            g,
            t("Progress", "ここまで"),
            X + 22.0,
            y + 17.0,
            &small,
            70.0,
        );
        let (bx, bw) = (X + 96.0, 236.0);
        let part = (self.at_ms / self.end_ms.max(1.0)).clamp(0.0, 1.0) as f32;
        ui::round_fill(c, bx, y + 21.0, bw, 8.0, 4.0, Color32::from_white_alpha(36));
        ui::round_fill(c, bx, y + 21.0, bw * part, 8.0, 4.0, ui::ORANGE);
        let time = format!("{} / {}", clock(self.at_ms), clock(self.end_ms));
        let style = plain(15.0, ui::TEXT);
        ui::text(c, g, &time, bx + bw + 12.0, y + 14.0, &style, 110.0);
        let rate = i18n::tf!("Accuracy {:.2} %", "達成率 {:.2} %", self.rate);
        let style = plain(15.0, ui::DIM);
        ui::text_right(c, g, &rate, X + W - 22.0, y + 14.0, &style, 130.0);
    }
}

fn rows(section: Option<Section>) -> Vec<Next> {
    let mut v = vec![Next::Retry, Next::NoFail];
    v.extend(section.map(Next::Practice));
    v.push(Next::Select);
    v
}

/// 中断した小節 `at` までの [`PRACTICE_BARS`] 小節。`notes` は小節ごとの音符の数で、頭の音符の無い小節は入れない。
/// 曲の頭で中断して短すぎるときは、先の小節まで入れる
fn failed_section(at: u32, notes: &[usize]) -> Section {
    let first = (at.saturating_sub(PRACTICE_BARS - 1)..at)
        .find(|&m| notes.get(m as usize).is_some_and(|&n| n > 0))
        .unwrap_or(at);
    let end = (notes.len() as u32).saturating_sub(1).max(at);
    Section::new(first, at.max((first + MIN_BARS - 1).min(end)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(rows: Vec<Next>) -> FailedView {
        FailedView {
            path: PathBuf::new(),
            song: (String::new(), 0, None),
            at_ms: 0.0,
            end_ms: 1000.0,
            rate: 0.0,
            risky: false,
            rows,
            row: 0,
            opened: Instant::now(),
        }
    }

    #[test]
    fn practice_covers_the_eight_measures_up_to_the_failure() {
        let notes = [0, 0, 3, 4, 4, 0, 4, 4, 4, 4, 4, 4, 4];
        // 5 小節目は音符が無いので、6 小節目から
        assert_eq!(failed_section(12, &notes), Section::new(6, 12));
        assert_eq!(failed_section(11, &notes), Section::new(4, 11));
        // 曲の頭の、音符の無い小節は練習しない
        assert_eq!(failed_section(6, &notes), Section::new(2, 6));
        // 曲の頭で中断したら、先の小節も入れて 4 小節にする（曲の終わりは越えない）
        assert_eq!(failed_section(2, &notes), Section::new(2, 5));
        assert_eq!(failed_section(1, &[4, 4]), Section::new(0, 1));
        assert_eq!(failed_section(0, &[4]), Section::new(0, 0));
    }

    #[test]
    fn rows_stop_at_both_ends_and_can_be_picked() {
        let s = Section::new(3, 10);
        let mut v = view(rows(Some(s)));
        assert_eq!(v.next(), Next::Retry);
        assert!(!v.step(-1));
        assert!(v.step(1));
        assert_eq!(v.next(), Next::NoFail);
        assert!(v.step(1));
        assert_eq!(v.next(), Next::Practice(s));
        assert_eq!(v.section(), Some(s));
        assert!(v.step(1));
        assert!(!v.step(1));
        assert_eq!(v.next(), Next::Select);
        v.pick(0);
        assert_eq!(v.next(), Next::Retry);
        // 練習する所が分からなければ、その行を出さない
        let v = view(rows(None));
        assert_eq!(v.rows, [Next::Retry, Next::NoFail, Next::Select]);
        assert_eq!(v.section(), None);
    }
}
