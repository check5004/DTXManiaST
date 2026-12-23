//! 結果の 2 ページ目（詳しい結果）。小節ごと・パッドごと・叩き方のくせを 1 画面に並べる
//! （使いにくい所の一覧の 9）。スクロールはしない。
//!
//! 小節ごとの棒の横には、練習するとよい所を 3 つまで出す。HT・LT（↑↓）で選んでおき、RD を 2 回（P）で
//! その区間の練習メニューを開く。

use dtx::DrumLane;
use egui::{Color32, Rect, pos2, vec2};
use engine::analysis::{NOTABLE_MEAN_MS, Subdivision, Tendency, WeakPhrase, notable_tendencies};
use engine::judge::Judgement;
use engine::practice::Section;
use i18n::{count, t, tf};
use records::NoteHit;
use winit::keyboard::KeyCode;

use crate::choke_pick::PickedChokes;
use crate::game::{Outcome, WeakMap};
use crate::gfx::{Canvas, Gfx, Press};
use crate::history::{TENDENCY_MIN_HITS, TENDENCY_SESSIONS};
use crate::inputs::lane_label;
use crate::lag_view::{judgement_color, judgement_name};
use crate::lane_layout::Layout;
use crate::play_view::{difficulty_color, difficulty_name};
use crate::practice::section_label;
use crate::settings_ui::{self as ui, bold, plain};
use crate::text::Style;
use crate::ui::weakness_color;

/// 「練習するとよい所」に出す数
const SPOTS: usize = 3;

const JUDGEMENTS: [Judgement; 5] = [
    Judgement::Perfect,
    Judgement::Great,
    Judgement::Good,
    Judgement::Poor,
    Judgement::Miss,
];

/// 板の場所（左、上、幅、高さ）
type Area = (f32, f32, f32, f32);
const HEAD: Area = (12.0, 10.0, 1256.0, 54.0);
const MEASURES: Area = (12.0, 72.0, 1256.0, 188.0);
const PADS: Area = (12.0, 268.0, 760.0, 414.0);
const HABITS: Area = (780.0, 268.0, 488.0, 414.0);
/// 拾ったチョークがあるとき、叩き方のくせの板の下に出す板の高さ
const CHOKES_H: f32 = 66.0;

/// 小節ごとの棒の場所
const BARS: Area = (28.0, 118.0, 820.0, 112.0);
/// 「練習するとよい所」の左と幅、行の高さ
const SPOTS_X: f32 = 874.0;
const SPOTS_W: f32 = 380.0;
const SPOT_H: f32 = 40.0;

/// パッドと拍の位置の表の行の高さ（行が多ければ縮める）
const ROW_H: f32 = 41.0;
/// ずれの棒の端（ミリ秒）
const LAG_EDGE_MS: f64 = 30.0;

const EARLY: Color32 = Color32::from_rgb(110, 175, 255);
const LATE: Color32 = Color32::from_rgb(255, 130, 118);

/// パッド 1 つの成績（開いたハイハットは閉じたハイハットと合わせる）
#[derive(Debug, Clone, PartialEq)]
pub struct PadTally {
    lane: DrumLane,
    /// 判定ごとの数（[`JUDGEMENTS`] の順）
    counts: [u32; 5],
    /// 叩けた音符のずれの平均（ミリ秒、マイナスは早い）
    mean_ms: Option<f64>,
}

impl PadTally {
    fn notes(&self) -> u32 {
        self.counts.iter().sum()
    }

    fn misses(&self) -> u32 {
        self.counts[4]
    }
}

/// 音符ごとの記録を、パッドごとに数える
pub fn pad_tallies<'a>(hits: impl IntoIterator<Item = &'a NoteHit>) -> Vec<PadTally> {
    // パッドと、判定ごとの数、ずれの合計、ずれのある音符の数
    let mut sums: Vec<(DrumLane, [u32; 5], f64, u32)> = Vec::new();
    for h in hits {
        let lane = same_pad(h.lane);
        let at = sums.iter().position(|s| s.0 == lane).unwrap_or_else(|| {
            sums.push((lane, [0; 5], 0.0, 0));
            sums.len() - 1
        });
        let (_, counts, sum, timed) = &mut sums[at];
        if let Some(j) = JUDGEMENTS.iter().position(|&j| j == h.judgement) {
            counts[j] += 1;
        }
        if let Some(ms) = h.offset_ms {
            *sum += ms;
            *timed += 1;
        }
    }
    sums.into_iter()
        .map(|(lane, counts, sum, timed)| PadTally {
            lane,
            counts,
            mean_ms: (timed > 0).then(|| sum / f64::from(timed)),
        })
        .collect()
}

/// 開いたハイハットも閉じたハイハットと同じパッド
fn same_pad(lane: DrumLane) -> DrumLane {
    match lane {
        DrumLane::HHO => DrumLane::HH,
        l => l,
    }
}

/// 叩き方のくせの、開いたハイハットと閉じたハイハットを合わせる
fn by_pad(t: &[Tendency]) -> Vec<Tendency> {
    let mut out: Vec<Tendency> = Vec::new();
    for x in t {
        let lane = same_pad(x.lane);
        let Some(o) = out.iter_mut().find(|o| o.lane == lane && o.sub == x.sub) else {
            out.push(Tendency { lane, ..*x });
            continue;
        };
        let (a, b) = (o.hits as f64, x.hits as f64);
        let mean = (o.mean_ms * a + x.mean_ms * b) / (a + b);
        let square = |t: &Tendency| t.sd_ms.powi(2) + t.mean_ms.powi(2);
        let sd = ((square(o) * a + square(x) * b) / (a + b) - mean.powi(2)).max(0.0);
        (o.hits, o.mean_ms, o.sd_ms) = (o.hits + x.hits, mean, sd.sqrt());
    }
    out
}

/// 詳しい結果に出すもの。パッドは演奏の画面のレーンの順に並べる
#[derive(Debug, Default)]
pub struct Detail {
    /// 練習するとよい所（苦手な順）と、選んでいる行
    spots: Vec<WeakPhrase>,
    row: usize,
    pads: Vec<PadTally>,
    habits: Vec<Tendency>,
    /// くせの表の行
    habit_lanes: Vec<DrumLane>,
}

impl Detail {
    pub fn new(o: &Outcome, layout: &Layout) -> Self {
        // LP と左バスドラムは同じレーンに流れることがあるので、そのときは LP を先に
        let order = |l: DrumLane| (layout.chip_x(l) * 10.0) as i32 + i32::from(l == DrumLane::LBD);
        let mut pads = o.pads.clone();
        pads.sort_by_key(|p| order(p.lane));
        let habits = by_pad(&o.tendencies);
        let mut habit_lanes: Vec<DrumLane> = habits.iter().map(|h| h.lane).collect();
        habit_lanes.sort_by_key(|&l| order(l));
        habit_lanes.dedup();
        let spots = o.weak.as_ref().map_or(&[][..], |w| w.phrases.as_slice());
        Self {
            spots: spots.iter().take(SPOTS).cloned().collect(),
            row: 0,
            pads,
            habits,
            habit_lanes,
        }
    }

    /// 練習するとよい所がある（HT・LT で選べる）
    pub fn has_spots(&self) -> bool {
        !self.spots.is_empty()
    }

    /// 上（-1）か下（1）の行へ。端では止まる。動いたら true
    pub fn step(&mut self, by: i32) -> bool {
        let last = self.spots.len() as i32 - 1;
        let to = (self.row as i32 + by).clamp(0, last.max(0)) as usize;
        std::mem::replace(&mut self.row, to) != to
    }

    /// 上から `i` 番目の行を押した。もう選んでいる行なら true（その区間を練習する）
    pub fn pick(&mut self, i: usize) -> bool {
        let to = i.min(self.spots.len().saturating_sub(1));
        std::mem::replace(&mut self.row, to) == to
    }

    /// 一番上の所を選んでいる
    pub fn at_top(&self) -> bool {
        self.row == 0
    }

    /// 選んでいる区間（練習するとよい所が無ければ None）
    pub fn spot(&self) -> Option<Section> {
        self.spots.get(self.row).map(section)
    }

    /// `difficulty` は難易度の名前の絵の段
    pub fn draw(&self, c: &Canvas, g: &mut Gfx, o: &Outcome, difficulty: usize) {
        draw_head(c, g, o, difficulty);
        self.draw_measures(c, g, o);
        self.draw_pads(c, g);
        let (x, y, w, h) = HABITS;
        let below = o.picked_chokes.as_ref();
        let h = if below.is_some() {
            h - CHOKES_H - 8.0
        } else {
            h
        };
        self.draw_habits(c, g, (x, y, w, h));
        if let Some(p) = below {
            draw_chokes(c, g, (x, y + h + 8.0, w, CHOKES_H), p);
        }
    }

    /// 小節ごとの棒と、練習するとよい所
    fn draw_measures(&self, c: &Canvas, g: &mut Gfx, o: &Outcome) {
        let (x, y, ..) = MEASURES;
        frame(c, MEASURES);
        heading(c, g, t("By Measure", "小節ごと"), x, y);
        let Some(w) = &o.weak else {
            return;
        };
        let (bx, _, bw, _) = BARS;
        let small = plain(13.0, ui::MUTED);
        let tx = x + 28.0 + ui::text_width(g, t("By Measure", "小節ごと"), &bold(17.0, ui::TEXT));
        let note = t(
            "Taller, redder bars: more misses and loose hits",
            "棒が高く赤いほど、ミスや外れが多い所",
        );
        let nw = ui::text(c, g, note, tx, y + 12.0, &small, 320.0);
        ui::text_right(c, g, &weak_source(o, w), bx + bw, y + 12.0, &small, 230.0);
        if !o.overcome.is_empty() {
            let kx = tx + nw + 22.0;
            c.fill(kx, y + 19.0, 14.0, 3.0, crate::band::CLEARED_COLOR);
            let name = t("Cleared in practice", "練習でクリアした所");
            ui::text(c, g, name, kx + 20.0, y + 12.0, &small, 130.0);
        }
        self.draw_bars(c, g, o, w);
        self.draw_spots(c, g);
    }

    fn draw_bars(&self, c: &Canvas, g: &mut Gfx, o: &Outcome, w: &WeakMap) {
        let (bx, by, bw, bh) = BARS;
        let n = w.weakness.len();
        if n == 0 {
            return;
        }
        let step = bw / n as f32;
        let gap = if step >= 8.0 {
            2.0
        } else if step >= 4.0 {
            1.0
        } else {
            0.0
        };
        for (m, v) in w.weakness.iter().enumerate() {
            let x = bx + m as f32 * step;
            let back = Color32::from_white_alpha(10);
            c.fill(x + gap / 2.0, by, step - gap, bh, back);
            if let Some(v) = v {
                let h = bar_height(*v, bh);
                let color = weakness_color(Some(*v));
                c.fill(x + gap / 2.0, by + bh - h, step - gap, h, color);
            }
        }
        for m in (0..n).step_by(number_step(step)) {
            let x = bx + m as f32 * step + 1.0;
            let style = plain(12.0, ui::MUTED);
            ui::text(c, g, &m.to_string(), x, by + bh + 7.0, &style, 40.0);
        }
        let span = |s: Section| {
            let first = (s.first as usize).min(n) as f32;
            let end = (s.last as usize + 1).min(n) as f32;
            (bx + first * step, (end - first) * step)
        };
        for k in &o.overcome {
            let (x, w) = span(k.section);
            c.fill(x, by + bh + 2.0, w, 3.0, crate::band::CLEARED_COLOR);
        }
        // 拾ったチョークの所（何の印かは、右下の拾ったチョークの板で分かる）
        for k in o.picked_chokes.iter().flat_map(|p| &p.list) {
            let at = k.at.measure as f32 + k.at.num as f32 / k.at.den.max(1) as f32;
            choke_dot(c, bx + at * step, by + bh - 7.0, k.lane, k.on);
        }
        // 番号の札は枠の上に出す（隣と重なるなら右へずらす）
        let mut order: Vec<usize> = (0..self.spots.len()).collect();
        order.sort_by_key(|&i| self.spots[i].first);
        let place = |i: usize| span(section(&self.spots[i]));
        let centers: Vec<f32> = order
            .iter()
            .map(|&i| place(i).0 + place(i).1 / 2.0)
            .collect();
        let mut tags: Vec<(usize, f32)> =
            order.iter().copied().zip(spread(&centers, 18.0)).collect();
        // 選んでいる所の枠を、隣の枠より上に
        tags.sort_by_key(|&(i, _)| i == self.row);
        for (i, tag) in tags {
            let (x, w) = place(i);
            let color = if i == self.row {
                ui::ORANGE
            } else {
                Color32::WHITE
            };
            ui::round_frame(c, x - 1.0, by - 3.0, w + 2.0, bh + 6.0, 2.0, 2.0, color);
            ui::round_fill(c, tag - 8.0, by - 18.0, 16.0, 15.0, 3.0, color);
            let style = bold(12.0, Color32::BLACK);
            ui::text_center(c, g, &(i + 1).to_string(), tag, by - 18.0, &style, 16.0);
        }
    }

    fn draw_spots(&self, c: &Canvas, g: &mut Gfx) {
        let y = MEASURES.1;
        let small = plain(13.0, ui::MUTED);
        let title = t("Spots to Practice", "練習するとよい所");
        ui::text(c, g, title, SPOTS_X, y + 10.0, &small, 200.0);
        if self.spots.is_empty() {
            let none = t(
                "No weak measures found.",
                "苦手な小節は見つかりませんでした。",
            );
            let style = plain(16.0, ui::TEXT);
            ui::text(c, g, none, SPOTS_X, y + 44.0, &style, SPOTS_W);
            return;
        }
        for (i, p) in self.spots.iter().enumerate() {
            let (x, ry, h) = (SPOTS_X, spot_y(i), SPOT_H);
            let area = Rect::from_min_size(pos2(x, ry), vec2(SPOTS_W, h));
            g.pressable(area, Press::Row(i));
            if i == self.row {
                ui::selection(c, x, ry, SPOTS_W, h, 1.0);
            } else {
                c.fill(x, ry, SPOTS_W, h, Color32::from_white_alpha(9));
            }
            let number = (i + 1).to_string();
            let style = bold(17.0, ui::DIM);
            ui::text(c, g, &number, x + 14.0, ry + 9.0, &style, 30.0);
            let name = section_label(section(p));
            let style = bold(17.0, ui::TEXT);
            ui::text(c, g, &name, x + 40.0, ry + 9.0, &style, 180.0);
            let weak = tf!("Weakness {:.0}%", "苦手度 {:.0}%", p.weakness * 100.0);
            let style = plain(14.0, ui::DIM);
            ui::text_right(c, g, &weak, x + SPOTS_W - 14.0, ry + 11.0, &style, 140.0);
        }
    }

    /// パッドごとの音符の数、判定の割合、ミス、ずれの平均
    fn draw_pads(&self, c: &Canvas, g: &mut Gfx) {
        let (x, y, w, h) = PADS;
        frame(c, PADS);
        heading(c, g, t("By Pad", "パッドごと"), x, y);
        if self.pads.is_empty() {
            let none = t(
                "No notes were played by hand.",
                "自分で叩いた音符がありません。",
            );
            let style = plain(16.0, ui::TEXT);
            ui::text(c, g, none, x + 16.0, y + 48.0, &style, w - 32.0);
            return;
        }
        let small = plain(12.0, ui::MUTED);
        let mut kx = x + 172.0;
        for j in JUDGEMENTS {
            ui::round_fill(c, kx, y + 14.0, 10.0, 10.0, 2.0, judgement_color(j));
            let name = judgement_name(j);
            kx += 26.0 + ui::text(c, g, name, kx + 14.0, y + 11.0, &small, 80.0);
        }
        let misses = t("Misses", "ミス");
        ui::text_right(c, g, misses, x + 548.0, y + 11.0, &small, 60.0);
        let early = plain(12.0, EARLY);
        ui::text(c, g, t("Early", "早い"), x + 572.0, y + 11.0, &early, 60.0);
        let late = plain(12.0, LATE);
        ui::text_right(c, g, t("Late", "遅い"), x + 744.0, y + 11.0, &late, 60.0);
        let rh = row_height(self.pads.len(), h - 44.0);
        for (i, p) in self.pads.iter().enumerate() {
            let ry = y + 38.0 + i as f32 * rh;
            c.fill(
                x + 10.0,
                ry,
                w - 20.0,
                rh - 4.0,
                Color32::from_white_alpha(8),
            );
            draw_pad(c, g, (x, ry, w, rh - 4.0), p);
        }
    }

    /// すべての曲を通した叩き方のくせ。パッド × 拍の中の位置の表と、目立つものを文で
    fn draw_habits(&self, c: &Canvas, g: &mut Gfx, area: Area) {
        let (x, y, w, h) = area;
        frame(c, area);
        heading(c, g, t("Timing Habits", "叩き方のくせ"), x, y);
        let small = plain(12.0, ui::MUTED);
        let from = tf!(
            "All songs, last {TENDENCY_SESSIONS} plays",
            "すべての曲の直近 {TENDENCY_SESSIONS} 回から"
        );
        ui::text_right(c, g, &from, x + w - 14.0, y + 12.0, &small, 240.0);
        let body = plain(15.0, ui::DIM);
        if self.habits.is_empty() {
            let more = tf!(
                "Not enough hits yet. Your habits show up here once a pad has {TENDENCY_MIN_HITS} hits at the same spot in the beat.",
                "まだ記録が足りません。同じパッドの、拍の中の同じ位置を {TENDENCY_MIN_HITS} 回叩くと、ここに出ます。"
            );
            ui::paragraph(
                c,
                g,
                &more,
                x + 16.0,
                y + 48.0,
                w - 32.0,
                24.0,
                y + h,
                &body,
            );
            return;
        }
        // 拍の中の位置。細かい位置の列は、記録があるときだけ
        let subs: Vec<Subdivision> = Subdivision::ALL
            .into_iter()
            .filter(|&s| s != Subdivision::Other || self.habits.iter().any(|t| t.sub == s))
            .collect();
        let (cx, cw) = (x + 66.0, (w - 84.0) / subs.len() as f32);
        for (i, &s) in subs.iter().enumerate() {
            let mid = cx + cw * (i as f32 + 0.5);
            let style = plain(13.0, ui::DIM);
            ui::text_center(c, g, sub_name(s), mid, y + 38.0, &style, cw - 6.0);
        }
        let notable = notable_tendencies(&self.habits, 3);
        let lines = notable.len().max(1) as f32;
        // 表の下に、線、目立つくせ、数字の読み方
        let foot = 12.0 + lines * 21.0 + 26.0;
        let rh = row_height(self.habit_lanes.len(), h - 62.0 - foot);
        for (i, &lane) in self.habit_lanes.iter().enumerate() {
            let ry = y + 60.0 + i as f32 * rh;
            let ch = rh - 4.0;
            pill(c, g, lane, x + 16.0, ry + ch / 2.0, ch);
            for (k, &s) in subs.iter().enumerate() {
                let kx = cx + cw * k as f32 + 2.0;
                let found = self.habits.iter().find(|t| t.lane == lane && t.sub == s);
                let fill = found.map_or(Color32::from_white_alpha(8), |t| lag_color(t.mean_ms));
                ui::round_fill(c, kx, ry, cw - 4.0, ch, 3.0, fill);
                if let Some(t) = found {
                    let style = bold(16.0_f32.min(ch * 0.62), ui::TEXT);
                    let text = lag_text(t.mean_ms);
                    let ty = centered(ry + ch / 2.0, &style);
                    ui::text_center(c, g, &text, kx + cw / 2.0 - 2.0, ty, &style, cw);
                }
            }
        }
        let mut ty = y + 60.0 + self.habit_lanes.len() as f32 * rh + 6.0;
        c.fill(x + 14.0, ty, w - 28.0, 1.0, Color32::from_white_alpha(36));
        ty += 9.0;
        if notable.is_empty() {
            let none = t(
                "No strong habits. Every average is close to the beat.",
                "目立つくせはありません。どれもほぼちょうどです。",
            );
            ui::text(c, g, none, x + 16.0, ty, &body, w - 32.0);
            ty += 21.0;
        }
        for n in &notable {
            let color = if n.mean_ms < 0.0 { EARLY } else { LATE };
            ui::text(
                c,
                g,
                &habit_text(n),
                x + 16.0,
                ty,
                &plain(15.0, color),
                w - 32.0,
            );
            ty += 21.0;
        }
        let read = t(
            "Average timing in ms. Blue is early, red is late.",
            "数字はずれの平均（ミリ秒）。青は早い、赤は遅い",
        );
        ui::text(c, g, read, x + 16.0, ty + 4.0, &small, w - 32.0);
    }
}

fn section(p: &WeakPhrase) -> Section {
    Section::new(p.first, p.last)
}

fn frame(c: &Canvas, (x, y, w, h): Area) {
    c.fill(
        x,
        y,
        w,
        h,
        Color32::from_rgba_unmultiplied_const(8, 8, 16, 225),
    );
    c.frame(x, y, w, h, Color32::from_gray(150));
}

fn heading(c: &Canvas, g: &mut Gfx, name: &str, x: f32, y: f32) {
    ui::text(c, g, name, x + 14.0, y + 8.0, &bold(17.0, ui::TEXT), 200.0);
}

/// 曲名と難易度、全体の数
fn draw_head(c: &Canvas, g: &mut Gfx, o: &Outcome, difficulty: usize) {
    let (x, y, w, _) = HEAD;
    frame(c, HEAD);
    let ms = |v: Option<f64>, f: fn(f64) -> String| v.map_or("-".to_owned(), f);
    let tally = &o.tally;
    let mut stats = vec![
        (
            t("Avg Timing", "ずれの平均"),
            ms(o.offset_mean_ms, |v| format!("{} ms", lag_text(v))),
        ),
        (
            t("Spread", "ばらつき"),
            ms(o.offset_sd_ms, |v| format!("±{v:.0} ms")),
        ),
        (t("Misses", "ミス"), tally.miss.to_string()),
        (
            t("Max Combo", "最大コンボ"),
            format!("{} / {}", tally.max_combo, o.notes),
        ),
        (t("Stray Hits", "空打ち"), tally.stray.to_string()),
    ];
    // シンバルのチョークは点やコンボに入れず、ここに別に出す（自分で握るチョークがあったときだけ）
    if o.chokes.total() > 0 {
        stats.push((
            t("Cymbal Chokes", "シンバルのチョーク"),
            format!("{} / {}", o.chokes.made, o.chokes.total()),
        ));
    }
    let (value, name) = (bold(17.0, ui::TEXT), plain(13.0, ui::MUTED));
    let mut right = x + w - 16.0;
    for (what, v) in stats.iter().rev() {
        ui::text_right(c, g, v, right, y + 18.0, &value, 200.0);
        right -= ui::text_width(g, v, &value) + 7.0;
        ui::text_right(c, g, what, right, y + 21.0, &name, 200.0);
        right -= ui::text_width(g, what, &name) + 24.0;
    }
    // 残りの幅に、曲名と難易度
    let level = level_text(difficulty, o.level);
    let small = bold(15.0, difficulty_color(difficulty));
    let room = right - (x + 16.0) - ui::text_width(g, &level, &small) - 18.0;
    // 長い曲名は、横に縮める前に字を小さくする
    let fits = |g: &mut Gfx, px: f32| ui::text_width(g, &o.title, &bold(px, ui::TEXT)) <= room;
    let px = [24.0, 21.0, 18.0]
        .into_iter()
        .find(|&px| fits(g, px))
        .unwrap_or(16.0);
    let ty = centered(y + 27.0, &bold(px, ui::TEXT));
    let style = bold(px, ui::TEXT);
    let tw = ui::text(c, g, &o.title, x + 16.0, ty, &style, room.max(80.0));
    ui::text(c, g, &level, x + 34.0 + tw, y + 19.0, &small, 200.0);
}

/// 練習するとよい所の、上から `i` 番目の行の上の端
fn spot_y(i: usize) -> f32 {
    MEASURES.1 + 36.0 + i as f32 * 47.0
}

/// 難易度の名前とレベル（「MASTER 7.45」）
fn level_text(difficulty: usize, level: Option<f64>) -> String {
    let name = difficulty_name(difficulty);
    level.map_or(name.to_owned(), |l| format!("{name} {l:.2}"))
}

/// 苦手な小節をどの記録から出したか。「曲を通して」は今回の演奏だけから出す（ふつうの演奏の記録と混ぜない）
pub fn weak_source(o: &Outcome, w: &WeakMap) -> String {
    if o.through.is_some() {
        return t("Based on this play", "今回の演奏から").to_owned();
    }
    let plays = count(w.plays, "play", "plays", "回");
    let laps = count(w.practice_laps, "practice loop", "practice loops", "周");
    match (w.plays, w.practice_laps) {
        (0, 0) => t("No records yet", "まだ記録がありません").to_owned(),
        (_, 0) => tf!("Based on {plays}", "直近のプレイ {plays}から"),
        (0, _) => tf!("Based on {laps}", "直近の練習 {laps}から"),
        _ => tf!(
            "Based on {plays} and {laps}",
            "直近のプレイ {plays}と練習 {laps}から"
        ),
    }
}

/// 苦手度の棒の高さ。ミスが無くても低い棒を出し、苦手度 65 % ほどで上まで届く
fn bar_height(weakness: f64, full: f32) -> f32 {
    (full * (0.08 + 1.4 * weakness as f32)).min(full)
}

/// 小節の番号を何小節おきに書くか（文字が重ならないように）
pub fn number_step(cell: f32) -> usize {
    [1, 2, 4, 8, 16, 32, 64]
        .into_iter()
        .find(|&s| cell * s as f32 >= 32.0)
        .unwrap_or(128)
}

/// 左から並んだ札の真ん中を、`apart` より近づかないように右へずらす
fn spread(centers: &[f32], apart: f32) -> Vec<f32> {
    let mut out: Vec<f32> = Vec::with_capacity(centers.len());
    for &x in centers {
        out.push(out.last().map_or(x, |&before| x.max(before + apart)));
    }
    out
}

/// `n` 行を `room` に入れる行の高さ
fn row_height(n: usize, room: f32) -> f32 {
    (room / n.max(1) as f32).min(ROW_H)
}

/// 判定の割合の帯を `width` に分ける。1 つでもあれば見えるように、細い所は 3 にする
fn segments(counts: &[u32; 5], width: f32) -> [f32; 5] {
    const THIN: f32 = 3.0;
    let total = counts.iter().sum::<u32>().max(1) as f32;
    let share = counts.map(|n| width * n as f32 / total);
    let thin = |w: f32| w > 0.0 && w < THIN;
    // 広げたぶんは、ほかの所を同じ割合で縮めて合わせる
    let widened: f32 = share.iter().filter(|&&w| thin(w)).map(|w| THIN - w).sum();
    let rest: f32 = share.iter().filter(|&&w| !thin(w)).sum();
    share.map(|w| {
        if thin(w) {
            THIN
        } else {
            w * (1.0 - widened / rest.max(1.0))
        }
    })
}

/// パッド 1 つの行。`(x, y)` は板の左と行の上、`h` は行の高さ
fn draw_pad(c: &Canvas, g: &mut Gfx, (x, y, w, h): Area, p: &PadTally) {
    let mid = y + h / 2.0;
    pill(c, g, p.lane, x + 18.0, mid, h);
    let number = p.notes().to_string();
    let style = plain(16.0, ui::TEXT);
    ui::text_right(
        c,
        g,
        &number,
        x + 118.0,
        centered(mid, &style),
        &style,
        60.0,
    );
    let unit = if p.notes() == 1 {
        t("note", "音符")
    } else {
        t("notes", "音符")
    };
    let small = plain(12.0, ui::MUTED);
    ui::text(c, g, unit, x + 122.0, mid - 6.0, &small, 46.0);
    let mut at = x + 172.0;
    for (j, w) in JUDGEMENTS.into_iter().zip(segments(&p.counts, 330.0)) {
        if w > 0.0 {
            let color = judgement_color(j);
            c.fill(
                at,
                mid - 8.5_f32.min(h / 2.0 - 3.0),
                w - 1.0,
                17.0_f32.min(h - 6.0),
                color,
            );
        }
        at += w;
    }
    let style = if p.misses() == 0 {
        plain(17.0, ui::MUTED)
    } else {
        bold(17.0, judgement_color(Judgement::Miss))
    };
    let misses = p.misses().to_string();
    let ty = centered(mid, &style);
    ui::text_right(c, g, &misses, x + 546.0, ty, &style, 50.0);
    // ずれの平均。真ん中が 0、端が ±30 ミリ秒
    let (zero, half) = (x + 640.0, 62.0);
    c.fill(
        zero - half,
        mid - 1.0,
        half * 2.0,
        2.0,
        Color32::from_white_alpha(40),
    );
    c.fill(zero - 0.75, mid - 9.5, 1.5, 19.0, Color32::from_gray(150));
    let style = plain(15.0, ui::TEXT);
    let ty = centered(mid, &style);
    let Some(ms) = p.mean_ms else {
        ui::text_right(c, g, "-", x + w - 16.0, ty, &style, 40.0);
        return;
    };
    let dx = (ms / LAG_EDGE_MS).clamp(-1.0, 1.0) as f32 * half;
    let left = zero + dx.min(0.0);
    c.fill(left, mid - 6.5, dx.abs(), 13.0, lag_color(ms * 1.6));
    ui::text_right(c, g, &lag_text(ms), x + w - 16.0, ty, &style, 40.0);
}

/// パッドの名前の札（左の端 `x`、真ん中の高さ `cy`）
fn pill(c: &Canvas, g: &mut Gfx, lane: DrumLane, x: f32, cy: f32, room: f32) {
    let h = 21.0_f32.min(room - 2.0);
    ui::round_fill(c, x, cy - h / 2.0, 36.0, h, h / 2.0, ui::lane_color(lane));
    let style: Style = bold(14.0_f32.min(h * 0.72), Color32::BLACK);
    let y = centered(cy, &style);
    ui::text_center(c, g, lane.name(), x + 18.0, y, &style, 32.0);
}

/// 数字や英字の真ん中を `cy` に合わせるときの、文字の上の端
fn centered(cy: f32, style: &Style) -> f32 {
    cy - style.px * 0.62
}

/// 早い（青）・遅い（赤）の色。ちょうどに近いほど暗い
fn lag_color(ms: f64) -> Color32 {
    let k = ((ms.abs() - 2.0) / 16.0).clamp(0.0, 1.0) as f32;
    let to = if ms < 0.0 {
        [70.0, 150.0, 255.0]
    } else {
        [255.0, 96.0, 84.0]
    };
    let mix = |i: usize| {
        let from = [46.0, 44.0, 58.0][i];
        (from + (to[i] - from) * k) as u8
    };
    Color32::from_rgb(mix(0), mix(1), mix(2))
}

/// ずれの数字（「+5」「-12」。四捨五入して 0 なら「±0」）
fn lag_text(ms: f64) -> String {
    match ms.round() as i64 {
        0 => "±0".to_owned(),
        n => format!("{n:+}"),
    }
}

fn sub_name(s: Subdivision) -> &'static str {
    match s {
        Subdivision::OnBeat => t("On Beat", "表拍"),
        Subdivision::Eighth => t("8th Offbeat", "8 分裏"),
        Subdivision::Sixteenth => t("16th Offbeat", "16 分裏"),
        Subdivision::Triplet => t("Triplet", "3 連符"),
        Subdivision::Other => t("Other", "細かい位置"),
    }
}

/// 目立つくせの文（ずれの平均が [`NOTABLE_MEAN_MS`] 以上のもの）
fn habit_text(n: &Tendency) -> String {
    debug_assert!(n.mean_ms.abs() >= NOTABLE_MEAN_MS);
    let (lane, sub, ms) = (pad_label(n.lane), sub_name(n.sub), n.mean_ms.abs());
    // 数字で始まるときは間をあける
    let gap = if sub.starts_with(|c: char| c.is_ascii_digit()) {
        " "
    } else {
        ""
    };
    if n.mean_ms < 0.0 {
        tf!(
            "{lane}, {sub}: {ms:.0} ms early on average",
            "{lane}の{gap}{sub}は、平均 {ms:.0} ms 早い"
        )
    } else {
        tf!(
            "{lane}, {sub}: {ms:.0} ms late on average",
            "{lane}の{gap}{sub}は、平均 {ms:.0} ms 遅い"
        )
    }
}

/// 文に出すパッドの名前（ハイハットは開き方を分けない）
fn pad_label(lane: DrumLane) -> &'static str {
    match lane {
        DrumLane::HH | DrumLane::HHO => t("Hi-Hat", "ハイハット"),
        l => lane_label(l),
    }
}

/// 自分で握って拾ったチョーク。譜面に書く画面を開くか、書き足したあとなら元に戻す
fn draw_chokes(c: &Canvas, g: &mut Gfx, area: Area, p: &PickedChokes) {
    let (x, y, w, h) = area;
    frame(c, area);
    let (title, note, key) = if let Some(w) = &p.written {
        let n = p.list.iter().filter(|c| c.on).count();
        let folder = w.backup.as_ref().and_then(|b| b.parent()?.file_name());
        (
            tf!(
                "Chokes You Played: {n} added to the chart",
                "拾ったチョーク {n} か所を譜面に書き足しました"
            ),
            match folder {
                Some(f) => tf!(
                    "The original is saved in {}.",
                    "元の譜面は {} に残しています。",
                    f.to_string_lossy()
                ),
                None => String::new(),
            },
            t("HH ×2 / C: Undo", "HH ×2 / C：元に戻す"),
        )
    } else {
        let n = p.list.len();
        (
            tf!(
                "Chokes You Played: {n} not in the chart",
                "拾ったチョーク {n} か所（譜面にまだ無いもの）"
            ),
            t(
                "Listen to each one, then add them to the chart.",
                "1 か所ずつ聞いて確かめてから、譜面に書けます。",
            )
            .to_owned(),
            t("HH ×2 / C: Check", "HH ×2 / C：確かめる"),
        )
    };
    // 小節ごとの棒の上の印の見方も兼ねる
    let lane = p.list.first().map_or(DrumLane::CY, |k| k.lane);
    choke_dot(c, x + 20.0, y + 21.0, lane, true);
    let style = bold(15.0, ui::TEXT);
    ui::text(c, g, &title, x + 32.0, y + 10.0, &style, w - 46.0);
    let small = plain(13.0, ui::DIM);
    let kw = ui::text_width(g, key, &small);
    ui::text_right(c, g, key, x + w - 14.0, y + 37.0, &small, 200.0);
    let dim = plain(13.0, ui::MUTED);
    ui::text(c, g, &note, x + 14.0, y + 37.0, &dim, w - 44.0 - kw);
    let area = Rect::from_min_size(pos2(x, y), vec2(w, h));
    g.pressable(area, Press::Key(KeyCode::KeyC));
}

/// 拾ったチョークの印（握ったシンバルの色。譜面に書かないものは灰色）
fn choke_dot(c: &Canvas, x: f32, y: f32, lane: DrumLane, on: bool) {
    let color = if on { ui::lane_color(lane) } else { ui::MUTED };
    ui::dot(c, x, y, 5.0, Color32::from_rgb(16, 16, 24));
    ui::dot(c, x, y, 4.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtx::NotePos;

    fn hit(lane: DrumLane, judgement: Judgement, offset_ms: Option<f64>) -> NoteHit {
        NoteHit {
            at: NotePos {
                measure: 0,
                num: 0,
                den: 1,
            },
            lane,
            judgement,
            offset_ms,
            velocity: None,
            articulation: None,
            hh_pedal: None,
            beat_pos: None,
        }
    }

    #[test]
    fn hits_are_counted_by_pad() {
        let v = pad_tallies(&[
            hit(DrumLane::HH, Judgement::Perfect, Some(-4.0)),
            hit(DrumLane::HHO, Judgement::Great, Some(-8.0)),
            hit(DrumLane::SD, Judgement::Miss, None),
            hit(DrumLane::HH, Judgement::Miss, None),
        ]);
        // 開いたハイハットも閉じたハイハットに入れ、ミスはずれの平均に入れない
        assert_eq!(
            v,
            [
                PadTally {
                    lane: DrumLane::HH,
                    counts: [1, 1, 0, 0, 1],
                    mean_ms: Some(-6.0),
                },
                PadTally {
                    lane: DrumLane::SD,
                    counts: [0, 0, 0, 0, 1],
                    mean_ms: None,
                },
            ]
        );
        assert_eq!((v[0].notes(), v[0].misses()), (3, 1));
        assert!(pad_tallies(&[]).is_empty());
    }

    #[test]
    fn open_and_closed_hihat_habits_become_one() {
        let one = |lane, sub, hits, mean_ms, sd_ms| Tendency {
            lane,
            sub,
            hits,
            mean_ms,
            sd_ms,
        };
        let v = by_pad(&[
            one(DrumLane::HH, Subdivision::OnBeat, 30, -10.0, 0.0),
            one(DrumLane::HHO, Subdivision::OnBeat, 10, 10.0, 0.0),
            one(DrumLane::HHO, Subdivision::Eighth, 20, 3.0, 5.0),
        ]);
        assert_eq!(v.len(), 2);
        assert_eq!(
            (v[0].lane, v[0].hits, v[0].mean_ms),
            (DrumLane::HH, 40, -5.0)
        );
        // -10 が 30 回と +10 が 10 回：分散は 100 - 25 = 75
        assert!((v[0].sd_ms - 75.0_f64.sqrt()).abs() < 1e-9);
        assert_eq!(v[1], one(DrumLane::HH, Subdivision::Eighth, 20, 3.0, 5.0));
    }

    #[test]
    fn small_shares_stay_visible() {
        let w = segments(&[996, 0, 2, 0, 2], 330.0);
        assert_eq!((w[1], w[2], w[3], w[4]), (0.0, 3.0, 0.0, 3.0));
        assert!((w.iter().sum::<f32>() - 330.0).abs() < 0.01);
        // 細い所が無ければ、割合のまま
        assert_eq!(
            segments(&[3, 1, 0, 0, 0], 100.0),
            [75.0, 25.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(segments(&[0; 5], 100.0), [0.0; 5]);
    }

    #[test]
    fn everything_fits_with_every_pad() {
        // 11 枚のパッドでも、板からはみ出さず、文字が読める高さ
        let rh = row_height(11, PADS.3 - 44.0);
        assert!(rh >= 32.0 && rh * 11.0 <= PADS.3 - 44.0);
        // 拾ったチョークの板があり、目立つくせが 3 つあっても
        let room = HABITS.3 - CHOKES_H - 8.0 - 62.0 - (12.0 + 3.0 * 21.0 + 26.0);
        assert!(row_height(11, room) >= 15.0);
        assert_eq!(row_height(3, 400.0), ROW_H);
        assert!(spot_y(SPOTS - 1) + SPOT_H < MEASURES.1 + MEASURES.3);
    }

    #[test]
    fn tags_and_numbers_do_not_overlap() {
        assert_eq!(spread(&[10.0, 15.0, 60.0], 18.0), [10.0, 28.0, 60.0]);
        assert_eq!(number_step(20.0), 2);
        assert_eq!(number_step(5.0), 8);
        assert_eq!(number_step(0.1), 128);
        // 苦手度が高いほど高く、板の上までで止まる
        assert!(bar_height(0.0, 100.0) > 5.0);
        assert!(bar_height(0.2, 100.0) < bar_height(0.4, 100.0));
        assert_eq!(bar_height(0.9, 100.0), 100.0);
    }

    #[test]
    fn habits_are_said_in_words() {
        let n = Tendency {
            lane: DrumLane::SD,
            sub: Subdivision::Sixteenth,
            hits: 40,
            mean_ms: -14.6,
            sd_ms: 9.0,
        };
        {
            let _ja = i18n::scoped(i18n::Lang::Ja);
            assert_eq!(habit_text(&n), "スネアの 16 分裏は、平均 15 ms 早い");
            let on = Tendency {
                sub: Subdivision::OnBeat,
                mean_ms: 9.2,
                ..n
            };
            assert_eq!(habit_text(&on), "スネアの表拍は、平均 9 ms 遅い");
        }
        let _en = i18n::scoped(i18n::Lang::En);
        assert_eq!(
            habit_text(&n),
            "Snare, 16th Offbeat: 15 ms early on average"
        );
        assert_eq!(
            (lag_text(-0.4), lag_text(4.6), lag_text(-12.2)),
            ("±0".to_owned(), "+5".to_owned(), "-12".to_owned())
        );
    }

    #[test]
    fn rows_stop_at_both_ends() {
        let mut d = Detail::default();
        // 苦手な所が無ければ動かず、区間も無い
        assert!(!d.has_spots() && !d.step(1) && d.spot().is_none());
        d.spots = [(21, 22), (33, 34), (9, 9)]
            .map(|(first, last)| WeakPhrase {
                first,
                last,
                weakness: 0.4,
                notes: 8,
            })
            .to_vec();
        assert!(d.has_spots());
        assert_eq!(d.spot(), Some(Section::new(21, 22)));
        assert!(!d.step(-1));
        assert!(d.step(1) && d.step(1) && !d.step(1));
        assert_eq!(d.spot(), Some(Section::new(9, 9)));
        // 1 回目に押すと選び、選んでいる行をもう一度押すと練習へ
        assert!(!d.pick(1));
        assert!(d.pick(1));
        assert_eq!(d.spot(), Some(Section::new(33, 34)));
    }
}
