//! リプレイの画面。記録したプレイを演奏の画面のまま再生し（叩いた所は音符と一緒に流れる線。
//! 色は演奏中のずれの数字と同じで、早いは青、遅いは赤）、
//! CY で止めると、止めた所の 2 小節を横の譜面とずれのグラフで見せる（見本の案 C、2026-11-25）。
//! 入口は結果の画面（HH）と、選曲の左上のランキング（[`crate::ranking_view`]）。

use chrono::TimeZone;
use dtx::DrumLane;
use egui::Color32;
use engine::judge::Judgement;
use engine::practice::Section;
use i18n::{t, tf};

use crate::game::{Outcome, Play};
use crate::gfx::{Canvas, Gfx};
use crate::lag_view::{judgement_color, signed_ms};
use crate::play_view::{PlayView, STRAY_MARK};
use crate::practice::section_label;
use crate::result_view::ResultView;
use crate::settings_ui::{self as ui, Pad};
use crate::sfx::Se;

/// 横の譜面の行の順（上から。楽譜と同じくシンバルが上、バスドラが下）。開いたハイハットは閉じたハイハットの行
const ROWS: [DrumLane; 11] = [
    DrumLane::LC,
    DrumLane::CY,
    DrumLane::RD,
    DrumLane::HH,
    DrumLane::HT,
    DrumLane::SD,
    DrumLane::LT,
    DrumLane::FT,
    DrumLane::BD,
    DrumLane::LBD,
    DrumLane::LP,
];

fn row_of(lane: DrumLane) -> DrumLane {
    if lane == DrumLane::HHO {
        DrumLane::HH
    } else {
        lane
    }
}

/// 再生中の HT・LT で飛ぶ小節の数と、止めて見る小節の数
const JUMP_MEASURES: i32 = 4;
const DETAIL_MEASURES: u32 = 2;

const PANEL_FILL: Color32 = Color32::from_rgb(10, 10, 18);
const MISS_RED: Color32 = Color32::from_rgb(240, 96, 96);
const REPLAY_RED: Color32 = Color32::from_rgb(220, 50, 70);

/// リプレイを閉じたら戻る先
pub enum Back {
    /// 来たときの結果の画面
    Result(Box<Outcome>, Box<ResultView>),
    /// 選曲（ランキングは選んでいた行のまま）
    Select,
}

/// 再生しているリプレイ
pub struct ReplayRun {
    pub play: Box<Play>,
    pub view: Box<PlayView>,
    pub back: Back,
    /// 板に出す、曲名と遊んだ日時
    label: String,
    /// 小節の頭の時刻（判定の時刻。最後は曲の終わりの小節線）
    bars: Vec<f64>,
    /// 小節ごとの MISS の数（板の赤い印）
    misses: Vec<u32>,
    /// 見られる最後の小節（途中でやめたプレイは、やめた所まで）
    last: u32,
    /// 最後に判定した音符の時刻（再生し終えたら、そこを横の譜面で見せる）
    last_note_ms: f64,
    /// 止めて見ている小節（最初の小節。再生中は None）
    detail: Option<u32>,
    /// 最後まで再生した（CY で最初から）
    ended: bool,
}

/// 遊んだ日時（板と一覧に出す）
pub fn when_label(started_at: i64) -> String {
    match chrono::Local.timestamp_opt(started_at, 0).single() {
        Some(at) => at.format(t("%b %-d %H:%M", "%-m月%-d日 %H:%M")).to_string(),
        None => String::new(),
    }
}

/// 3 桁ごとに区切った数
pub fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// 曲の時刻（ミリ秒）を「1:05」に
fn clock(ms: f64) -> String {
    let s = (ms.max(0.0) / 1000.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl ReplayRun {
    pub fn new(play: Box<Play>, mut view: Box<PlayView>, back: Back, when: &str) -> Self {
        view.show_all_chips();
        let mut bars: Vec<f64> = play.lines.iter().filter(|l| l.bar).map(|l| l.ms).collect();
        if bars.is_empty() {
            bars.push(0.0);
        }
        if bars.len() < 2 {
            bars.push(bars[0] + 2000.0);
        }
        let measures = bars.len() - 1;
        let mut misses = vec![0; measures];
        let mut last_note_ms: f64 = 0.0;
        let (end_ms, judged) = play
            .replay()
            .map_or((play.end_ms, &[][..]), |f| (f.end_ms, f.judged.as_slice()));
        for (n, j) in play.judge.notes().iter().zip(judged) {
            let Some((judgement, _)) = j else {
                continue;
            };
            last_note_ms = last_note_ms.max(n.ms);
            if *judgement == Judgement::Miss
                && let Some(m) = misses.get_mut(n.at.measure as usize)
            {
                *m += 1;
            }
        }
        let label = format!("{}　{when}", play.title);
        let mut run = Self {
            play,
            view,
            back,
            label,
            bars,
            misses,
            last: measures.saturating_sub(1) as u32,
            last_note_ms,
            detail: None,
            ended: false,
        };
        run.last = run.measure_at(end_ms);
        run
    }

    /// 閉じて、戻る先を返す（再生している曲は捨てる）
    pub fn into_back(self) -> Back {
        self.back
    }

    /// 判定の時刻 `ms` がある小節
    fn measure_at(&self, ms: f64) -> u32 {
        let m = self.bars.partition_point(|&b| b <= ms).saturating_sub(1);
        (m as u32).min(self.last)
    }

    /// 小節 `m` の頭の時刻
    fn bar_ms(&self, m: u32) -> f64 {
        self.bars[(m as usize).min(self.bars.len() - 1)]
    }

    /// 止めた所 `ms` で見せる 2 小節の最初の小節。止めたのは気になった音のあとなので、
    /// 小節の頭から 4 分の 3 までなら 1 つ前の小節から見せる
    fn window_at(&self, ms: f64) -> u32 {
        let m = self.measure_at(ms);
        let len = self.bar_ms(m + 1) - self.bar_ms(m);
        let first = self.measure_at(ms - 0.75 * len);
        first.min(self.last.saturating_sub(DETAIL_MEASURES - 1))
    }

    /// 止めているか（止めた所の横の譜面を出している）
    pub fn paused(&self) -> bool {
        self.detail.is_some()
    }

    /// 時間を進める。最後まで再生したら止めて、最後の 2 小節を見せる
    pub fn tick(&mut self, view_ahead_ms: f64) {
        self.play.view_ahead_ms = view_ahead_ms;
        self.play.update();
        self.view.feed(&mut self.play);
        if !self.ended && !self.play.paused() && self.play.finished() {
            self.play.toggle_pause();
            self.ended = true;
            self.detail = Some(self.window_at(self.last_note_ms));
        }
    }

    /// CY：止める・つづける（再生し終えていたら最初から）
    pub fn toggle(&mut self) {
        if self.ended {
            self.ended = false;
            self.detail = None;
            self.play.replay_jump(f64::MIN);
            self.view.rewind(&mut self.play);
            if self.play.paused() {
                self.play.toggle_pause();
            }
            return;
        }
        self.detail = if self.play.toggle_pause() {
            Some(self.window_at(self.play.replay_ms()))
        } else {
            None
        };
    }

    /// HT（-1）・LT（+1）：再生中は 4 小節、止めているときは見ている 2 小節ずつ前後へ
    pub fn step(&mut self, dir: i32) -> Option<Se> {
        let target = match self.detail {
            Some(first) => {
                let max = self.last.saturating_sub(DETAIL_MEASURES - 1) as i32;
                let f = (first as i32 + DETAIL_MEASURES as i32 * dir).clamp(0, max) as u32;
                if f == first {
                    return None;
                }
                self.detail = Some(f);
                self.ended = false;
                f
            }
            None => {
                let now = self.play.replay_ms();
                let m = self.measure_at(now) as i32;
                let target = (m + JUMP_MEASURES * dir).clamp(0, self.last as i32) as u32;
                // 最後の小節の近くで先へ送っても、前へは戻さない
                if dir > 0 && self.lead_in(target) <= now {
                    return None;
                }
                target
            }
        };
        self.jump_to_measure(target);
        Some(Se::Move)
    }

    /// 小節 `m` へ飛ぶときの行き先（少し前から聴けるように、1 拍前）
    fn lead_in(&self, m: u32) -> f64 {
        let start = self.bar_ms(m);
        start - (self.bar_ms(m + 1) - start) / 4.0
    }

    /// 小節 `m` の 1 拍前へ飛ぶ
    fn jump_to_measure(&mut self, m: u32) {
        let to = self.lead_in(m) + self.play.song_offset_ms;
        self.play.replay_jump(to);
        self.view.rewind(&mut self.play);
    }

    /// RD で区間練習にする小節（止めていれば見ている 2 小節、再生中は今の所の 2 小節）
    pub fn section(&self) -> Section {
        let first = self
            .detail
            .unwrap_or_else(|| self.window_at(self.play.replay_ms()));
        Section::new(first, (first + DETAIL_MEASURES - 1).min(self.last))
    }

    /// 画面の下に出すパッドの役目
    fn hints(&self) -> Vec<ui::Hint<'static>> {
        let play: ui::Hint<'static> = if self.ended {
            (
                &[Pad::CY],
                t("Play from Start (Space)", "最初から再生（Space）"),
            )
        } else if self.paused() {
            (&[Pad::CY], t("Play (Space)", "再生（Space）"))
        } else {
            (&[Pad::CY], t("Pause (Space)", "一時停止（Space）"))
        };
        let step: ui::Hint<'static> = if self.paused() {
            (
                &[Pad::HT, Pad::LT],
                t(
                    "Previous / Next 2 Measures (← →)",
                    "2 小節もどる・すすむ（← →）",
                ),
            )
        } else {
            (
                &[Pad::HT, Pad::LT],
                t(
                    "Back / Forward 4 Measures (← →)",
                    "4 小節もどる・すすむ（← →）",
                ),
            )
        };
        let back: ui::Hint<'static> = match self.back {
            Back::Result(..) => (&[Pad::LC], t("Back to Results (Esc)", "結果へ戻る（Esc）")),
            Back::Select => (&[Pad::LC], t("Song Select (Esc)", "選曲へ戻る（Esc）")),
        };
        vec![
            play,
            step,
            (
                &[Pad::RD],
                t("×2 Practice Here (P)", "×2 ここを区間練習（P）"),
            ),
            back,
        ]
    }

    /// 1 フレーム描く
    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx, px_per_ms: f32, visual_offset_ms: f64) {
        let now = self.play.view_ms(visual_offset_ms);
        self.view.draw(c, g, &self.play, now, px_per_ms);
        self.view.draw_takes(c, &self.play, now, px_per_ms);
        self.draw_panel(c, g);
        if let Some(first) = self.detail {
            c.cover(Color32::from_black_alpha(150));
            self.draw_detail(c, g, first);
        }
        ui::legend(c, g, &self.hints());
    }

    /// 右下の板（REPLAY の札、曲名と日時、進み具合と MISS のあった小節の印）
    fn draw_panel(&self, c: &Canvas, g: &mut Gfx) {
        // 曲名とアーティスト（演奏の画面の右下）を隠す
        c.fill(932.0, 600.0, 348.0, 90.0, Color32::from_rgb(14, 12, 20));
        let (x0, y0, w, h) = (940.0, 606.0, 322.0, 80.0);
        ui::round_fill(c, x0, y0, w, h, 5.0, Color32::from_rgb(8, 8, 14));
        ui::round_frame(c, x0, y0, w, h, 5.0, 1.0, Color32::from_rgb(90, 90, 110));
        ui::round_fill(c, x0 + 10.0, y0 + 9.0, 72.0, 20.0, 4.0, REPLAY_RED);
        ui::text_center(
            c,
            g,
            "REPLAY",
            x0 + 46.0,
            y0 + 11.0,
            &ui::bold(12.0, Color32::WHITE),
            70.0,
        );
        ui::text(
            c,
            g,
            &self.label,
            x0 + 92.0,
            y0 + 10.0,
            &ui::plain(14.0, ui::DIM),
            w - 100.0,
        );
        // 進み具合（MISS のあった小節に赤い印）
        let (bx0, bx1, by) = (x0 + 12.0, x0 + w - 12.0, y0 + 46.0);
        let end = self
            .play
            .replay()
            .map_or(self.play.end_ms, |f| f.end_ms)
            .max(1.0);
        let x_of = |ms: f64| bx0 + (bx1 - bx0) * (ms / end).clamp(0.0, 1.0) as f32;
        let head = self.play.replay_ms();
        c.fill(bx0, by - 3.0, bx1 - bx0, 6.0, Color32::from_rgb(50, 50, 64));
        c.fill(
            bx0,
            by - 3.0,
            x_of(head) - bx0,
            6.0,
            Color32::from_rgb(200, 200, 215),
        );
        for (m, &n) in self.misses.iter().enumerate() {
            if n == 0 {
                continue;
            }
            let mid = (self.bar_ms(m as u32) + self.bar_ms(m as u32 + 1)) / 2.0;
            c.fill(x_of(mid) - 1.0, by - 10.0, 2.0, 5.0, MISS_RED);
        }
        ui::dot(c, x_of(head), by, 6.0, Color32::WHITE);
        let status = if self.ended {
            t("End", "終わり").to_owned()
        } else if self.paused() {
            tf!(
                "Paused {} / {}",
                "一時停止中 {} / {}",
                clock(head),
                clock(end)
            )
        } else {
            format!("▶ {} / {}", clock(head), clock(end))
        };
        let small = ui::plain(12.0, ui::MUTED);
        ui::text(c, g, &status, bx0, by + 9.0, &small, 150.0);
        // 叩いた所の線の色の見方は再生中だけ（止めると横の譜面に見方を出す）。右をそろえる
        if self.paused() {
            return;
        }
        let digits = self.view.lag_digits();
        let keys = [
            (digits.early_color(), t("Early", "早い")),
            (digits.late_color(), t("Late", "遅い")),
            (STRAY_MARK, t("Stray", "空打ち")),
        ];
        let mut x = bx1;
        for (color, word) in keys.into_iter().rev() {
            x -= ui::text_width(g, word, &small);
            ui::text(c, g, word, x, by + 9.0, &small, 60.0);
            x -= 22.0;
            hit_key(c, x, by + 17.0, color);
            x -= 18.0;
        }
    }

    /// 止めた所の 2 小節（横の譜面とずれのグラフ）
    fn draw_detail(&self, c: &Canvas, g: &mut Gfx, first: u32) {
        let Some(f) = self.play.replay() else {
            return;
        };
        let digits = self.view.lag_digits();
        let last = (first + DETAIL_MEASURES - 1).min(self.last);
        ui::round_fill(c, 60.0, 70.0, 1160.0, 530.0, 8.0, PANEL_FILL);
        ui::round_frame(
            c,
            60.0,
            70.0,
            1160.0,
            530.0,
            8.0,
            2.0,
            Color32::from_rgb(120, 120, 140),
        );
        let section = section_label(Section::new(first, last));
        let title = if self.ended {
            tf!("End of Replay · {section}", "再生終了　{section}")
        } else {
            tf!("Paused · {section}", "一時停止　{section}")
        };
        ui::text(c, g, &title, 84.0, 82.0, &ui::bold(20.0, ui::TEXT), 600.0);

        let (t0, t1) = (self.bar_ms(first), self.bar_ms(last + 1));
        let notes = self.play.judge.notes();
        let shown: Vec<usize> = (0..notes.len())
            .filter(|&i| notes[i].ms >= t0 - 1.0 && notes[i].ms < t1 - 1.0)
            .collect();
        // まとめ（MISS と GREAT の数、ずれの平均）
        let (mut miss, mut great, mut sum, mut hits) = (0, 0, 0.0, 0);
        for &i in &shown {
            match f.judged.get(i).copied().flatten() {
                Some((Judgement::Miss, _)) => miss += 1,
                Some((j, o)) => {
                    if j == Judgement::Great {
                        great += 1;
                    }
                    if let Some(o) = o {
                        sum += o;
                        hits += 1;
                    }
                }
                None => {}
            }
        }
        let mut summary = format!("MISS {miss}　GREAT {great}");
        // 早め・遅めは、演奏中のずれの数字と同じ色で右の端に
        let mut right = 1196.0;
        if hits > 0 {
            let mean = sum / f64::from(hits);
            let lean = if mean <= -3.0 {
                Some((t(" (early)", "（早め）"), digits.early_color()))
            } else if mean >= 3.0 {
                Some((t(" (late)", "（遅め）"), digits.late_color()))
            } else {
                None
            };
            if let Some((lean, color)) = lean {
                let style = ui::plain(15.0, color);
                let w = ui::text_width(g, lean, &style);
                ui::text_right(c, g, lean, right, 88.0, &style, w);
                right -= w;
            }
            let ms = signed_ms(mean);
            summary.push_str(&tf!("　Avg offset {ms}", "　ずれの平均 {ms}"));
        }
        ui::text_right(
            c,
            g,
            &summary,
            right,
            88.0,
            &ui::plain(15.0, ui::DIM),
            560.0,
        );

        // 横の譜面
        let (x0, y0, x1, y1) = (84.0, 140.0, 1196.0, 400.0);
        let label_w = 44.0;
        let gx0 = x0 + label_w;
        let rows: Vec<DrumLane> = ROWS
            .into_iter()
            .filter(|&r| shown.iter().any(|&i| row_of(notes[i].lane) == r))
            .collect();
        let span = (t1 - t0).max(1.0);
        let px = (x1 - gx0 - 20.0) / span as f32;
        // 小節の頭より早く叩いた線が名前に重ならないように、左を少しあける
        let x_of = |ms: f64| gx0 + 14.0 + (ms - t0) as f32 * px;
        let rh = (y1 - y0) / rows.len().max(1) as f32;
        for (i, &lane) in rows.iter().enumerate() {
            let ry = y0 + i as f32 * rh;
            if i % 2 == 0 {
                c.fill(gx0, ry, x1 - gx0, rh, Color32::from_rgb(18, 18, 30));
            }
            let style = ui::bold(13.0, ui::lane_color(lane));
            ui::text_center(
                c,
                g,
                lane.name(),
                x0 + label_w / 2.0,
                ry + rh / 2.0 - 9.0,
                &style,
                label_w,
            );
        }
        // 拍と小節の線、小節の番号
        for l in self
            .play
            .lines
            .iter()
            .filter(|l| l.ms >= t0 - 1.0 && l.ms <= t1 + 1.0)
        {
            let x = x_of(l.ms);
            if l.bar {
                c.fill(x - 1.0, y0, 2.0, y1 - y0, Color32::from_rgb(110, 110, 130));
            } else {
                c.fill(x - 0.5, y0, 1.0, y1 - y0, Color32::from_rgb(45, 45, 60));
            }
        }
        for m in first..=last {
            ui::text(
                c,
                g,
                &m.to_string(),
                x_of(self.bar_ms(m)) + 4.0,
                y0 - 20.0,
                &ui::plain(12.0, ui::MUTED),
                60.0,
            );
        }
        if rows.is_empty() {
            ui::text_center(
                c,
                g,
                t("No notes in these measures", "この小節には音符がありません"),
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0 - 10.0,
                &ui::plain(16.0, ui::MUTED),
                600.0,
            );
        }
        let row_y = |lane: DrumLane| {
            rows.iter()
                .position(|&r| r == row_of(lane))
                .map(|r| y0 + (r as f32 + 0.5) * rh)
        };
        let (hw, hh) = (5.0, (rh * 0.36).min(11.0));
        for &i in &shown {
            let n = &notes[i];
            let Some(cy) = row_y(n.lane) else {
                continue;
            };
            let x = x_of(n.ms);
            match f.judged.get(i).copied().flatten() {
                Some((Judgement::Miss, _)) => {
                    ui::round_frame(c, x - hw, cy - hh, hw * 2.0, hh * 2.0, 3.0, 2.0, MISS_RED);
                    cross(c, x, cy, 4.0, MISS_RED);
                }
                Some((j, o)) => {
                    let color = if o.is_some() {
                        judgement_color(j)
                    } else {
                        // 自動で叩いた音符
                        Color32::from_rgb(120, 120, 140)
                    };
                    ui::round_fill(c, x - hw, cy - hh, hw * 2.0, hh * 2.0, 3.0, color);
                    if let Some(o) = o {
                        let hx = x_of(n.ms + o);
                        let line = digits.color_of(o).unwrap_or(Color32::WHITE);
                        c.fill(hx - 1.0, cy - hh - 4.0, 2.0, hh * 2.0 + 8.0, line);
                    }
                }
                // 判定する前にやめた所
                None => ui::round_frame(
                    c,
                    x - hw,
                    cy - hh,
                    hw * 2.0,
                    hh * 2.0,
                    3.0,
                    1.5,
                    Color32::from_rgb(120, 120, 140),
                ),
            }
        }
        // 音符の無い所を叩いた（灰色の線）
        let mut strays = false;
        for (tk, m) in f.takes.iter().zip(&f.matched) {
            if m.is_some() || tk.ms < t0 || tk.ms >= t1 {
                continue;
            }
            if let Some(cy) = row_y(tk.lane) {
                c.fill(
                    x_of(tk.ms) - 1.0,
                    cy - hh - 4.0,
                    2.0,
                    hh * 2.0 + 8.0,
                    STRAY_MARK,
                );
                strays = true;
            }
        }
        let head = self.play.replay_ms();
        let head_x = (head >= t0 && head <= t1).then(|| x_of(head));
        if let Some(hx) = head_x {
            c.fill(
                hx - 1.0,
                y0 - 4.0,
                2.0,
                y1 - y0 + 8.0,
                Color32::from_rgb(255, 255, 255),
            );
        }

        // 色の見方（音符の判定、叩いた所の線。右をそろえる）
        let small = ui::plain(12.0, ui::DIM);
        let ly = 410.0;
        let mut keys: Vec<(Key, &str)> = [
            Judgement::Perfect,
            Judgement::Great,
            Judgement::Good,
            Judgement::Poor,
            Judgement::Miss,
        ]
        .into_iter()
        .map(|j| (Key::Note(j), j.name()))
        .collect();
        keys.push((Key::Label, t("Your Hit:", "叩いた所:")));
        keys.push((Key::Line(digits.early_color()), t("Early", "早い")));
        keys.push((Key::Line(digits.late_color()), t("Late", "遅い")));
        if strays {
            keys.push((Key::Line(STRAY_MARK), t("Stray Hit", "空打ち")));
        }
        let widths: Vec<f32> = keys
            .iter()
            .map(|(k, s)| k.width() + ui::text_width(g, s, &small))
            .collect();
        let gaps: Vec<f32> = keys.iter().map(|(k, _)| k.gap()).collect();
        let total = widths.iter().sum::<f32>() + gaps[..gaps.len() - 1].iter().sum::<f32>();
        let mut lx = x1 - total;
        for (((k, s), w), gap) in keys.iter().zip(&widths).zip(&gaps) {
            match *k {
                Key::Note(Judgement::Miss) => {
                    ui::round_frame(c, lx, ly, 10.0, 16.0, 3.0, 2.0, MISS_RED)
                }
                Key::Note(j) => ui::round_fill(c, lx, ly, 10.0, 16.0, 3.0, judgement_color(j)),
                Key::Line(color) => c.fill(lx, ly - 2.0, 2.0, 20.0, color),
                Key::Label => {}
            }
            ui::text(c, g, s, lx + k.width(), ly, &small, 100.0);
            lx += w + gap;
        }

        // ずれ（横は時刻、縦はずれ。上が遅い・下が早い。点の色は早い・遅い）
        ui::text(
            c,
            g,
            t("Offset", "ずれ"),
            84.0,
            410.0,
            &ui::bold(14.0, ui::DIM),
            200.0,
        );
        let (gx0, gy0, gx1, gy1) = (128.0, 456.0, x1, 576.0);
        let w = self.play.judge.windows();
        let cy = (gy0 + gy1) / 2.0;
        let sy = (gy1 - gy0) / 2.0 / w.poor.max(1.0) as f32;
        let band = |ms: f64, color: Color32| {
            let h = (ms as f32 * sy).min((gy1 - gy0) / 2.0);
            c.fill(gx0, cy - h, gx1 - gx0, h * 2.0, color);
        };
        band(w.great, Color32::from_rgb(22, 30, 26));
        band(w.perfect, Color32::from_rgb(36, 40, 22));
        c.fill(
            gx0,
            cy - 0.5,
            gx1 - gx0,
            1.0,
            Color32::from_rgb(120, 120, 120),
        );
        let label = ui::plain(12.0, ui::MUTED);
        ui::text_right(
            c,
            g,
            "MISS",
            gx0 - 6.0,
            gy0 - 21.0,
            &ui::plain(11.0, MISS_RED),
            60.0,
        );
        ui::text_right(
            c,
            g,
            t("Late", "遅い"),
            gx0 - 6.0,
            gy0,
            &ui::plain(12.0, digits.late_color()),
            60.0,
        );
        ui::text_right(
            c,
            g,
            t("Early", "早い"),
            gx0 - 6.0,
            gy1 - 16.0,
            &ui::plain(12.0, digits.early_color()),
            60.0,
        );
        ui::text_right(c, g, "0", gx0 - 6.0, cy - 8.0, &label, 60.0);
        for m in first..=last + 1 {
            let x = x_of(self.bar_ms(m));
            c.fill(x - 0.5, gy0, 1.0, gy1 - gy0, Color32::from_rgb(70, 70, 90));
        }
        for &i in &shown {
            let x = x_of(notes[i].ms);
            match f.judged.get(i).copied().flatten() {
                Some((Judgement::Miss, _)) => cross(c, x, gy0 - 14.0, 4.0, MISS_RED),
                // 点の色も叩いた所の線と同じく早い・遅い（判定は上の譜面の色と帯で分かる。
                // GOOD の青を遅い側に描くと、早いと見間違えるので）
                Some((_, Some(o))) => {
                    let y = (cy - o as f32 * sy).clamp(gy0, gy1);
                    ui::dot(c, x, y, 4.0, digits.color_of(o).unwrap_or(Color32::WHITE));
                }
                _ => {}
            }
        }
        if let Some(hx) = head_x {
            c.fill(hx - 1.0, gy0, 2.0, gy1 - gy0, Color32::WHITE);
        }
    }
}

/// 色の見方の 1 つ（横の譜面の下）
#[derive(Clone, Copy, PartialEq)]
enum Key {
    /// 音符の判定の色
    Note(Judgement),
    /// 叩いた所の線の色
    Line(Color32),
    /// 見出し（印なし）
    Label,
}

impl Key {
    /// 印と、文字までのあき
    fn width(self) -> f32 {
        match self {
            Key::Note(_) => 16.0,
            Key::Line(_) => 8.0,
            Key::Label => 0.0,
        }
    }

    /// 次の見方までのあき（見出しのあとは詰める）
    fn gap(self) -> f32 {
        if self == Key::Label { 6.0 } else { 14.0 }
    }
}

/// 再生中の叩いた所の印（左右の三角で挟んだ横の線）の小さな見本。`x` は線の左の端、`y` は真ん中
fn hit_key(c: &Canvas, x: f32, y: f32, color: Color32) {
    let (x0, x1) = (x, x + 12.0);
    c.fill(x0, y - 1.5, x1 - x0, 3.0, color);
    c.quad(
        [(x0 - 5.0, y - 4.0), (x0, y), (x0, y), (x0 - 5.0, y + 4.0)],
        color,
    );
    c.quad(
        [(x1 + 5.0, y - 4.0), (x1, y), (x1, y), (x1 + 5.0, y + 4.0)],
        color,
    );
}

/// × の印
fn cross(c: &Canvas, x: f32, y: f32, r: f32, color: Color32) {
    let p = c.painter();
    let stroke = egui::Stroke::new(2.0 * c.scale(), color);
    p.line_segment([c.pos(x - r, y - r), c.pos(x + r, y + r)], stroke);
    p.line_segment([c.pos(x - r, y + r), c.pos(x + r, y - r)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_and_times_are_written_like_the_result_screen() {
        assert_eq!(grouped(629_648), "629,648");
        assert_eq!(grouped(1_000_000), "1,000,000");
        assert_eq!(grouped(12), "12");
        assert_eq!(clock(65_400.0), "1:05");
        assert_eq!(clock(-10.0), "0:00");
    }
}
