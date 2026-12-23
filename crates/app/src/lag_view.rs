//! ずれの表示（このアプリで足したもの。絵は足さずにコードで描く）。
//! - 演奏中の「ずれのバー」: 左のスコアの下に、叩いた音符のずれを横の目盛りに印で出す（osu! の hit error bar と同じ形）。
//!   レーンにはかぶせない。練習ではスコアの場所に練習の欄が出るので、左下（成績の板の下）に出す。
//!   真ん中が ±0、左が早い、右が遅い。帯は判定の幅、印の色は判定の色で、少しずつ消える。▼ と数字は直近の平均
//! - 結果の画面の「ずれ」の欄: 左から「今の補正」→「今回」（ちょうど・早め・遅め、ばらつきの大きさ）→「どうする」
//!   （補正のおすすめと理由。FT で受ける）の 3 つのマス、下に今回の散らばり。基準は engine::lag の lean と spread

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Color32, Stroke, StrokeKind};
use engine::judge::{HitWindows, Judgement};
use engine::lag::{Advice, Lean, SongLag, Spread, lean, spread};
use i18n::{count, t, tf};

use crate::game::Outcome;
use crate::gfx::{Canvas, Gfx};
use crate::play_view::{LagDigits, LagShow};
use crate::text::Style;

/// 印が消えるまで
const MARK_LIFE: Duration = Duration::from_secs(4);
/// 出したばかりの印を長く描く間
const MARK_FRESH: Duration = Duration::from_millis(300);
/// 残しておく印の数（速い曲でも 4 秒ぶんは足りる）
const MAX_MARKS: usize = 256;
/// ▼ と数字に使う、直近の打数
pub const MEAN_OF: usize = 20;

/// バーの板の左端と幅（左の列。スコアと成績の板と同じ幅に収める）
const BOX_X: f32 = 10.0;
const BOX_W: f32 = 276.0;
/// バーの真ん中の x と、POOR の幅の端までの長さ（右に平均の数を出す）
const BAR_X: f32 = BOX_X + 106.0;
const BAR_HALF: f32 = 84.0;
/// バーの真ん中の y（スコアの下の空き。練習では成績の板の下）
const BAR_Y: f32 = 126.0;
const PRACTICE_BAR_Y: f32 = 699.0;

/// 画面に出す判定の名前。演奏中の判定の文字と成績の板（スキンの絵）に合わせて、Poor は「OK」と書く
/// （記録に書く名前は [`Judgement::name`]）
pub fn judgement_name(j: Judgement) -> &'static str {
    match j {
        Judgement::Poor => "OK",
        other => other.name(),
    }
}

/// 判定の色（結果の分析と同じ）
pub fn judgement_color(j: Judgement) -> Color32 {
    match j {
        Judgement::Perfect => Color32::from_rgb(0xFF, 0xE0, 0x60),
        Judgement::Great => Color32::from_rgb(0x70, 0xE0, 0x90),
        Judgement::Good => Color32::from_rgb(0x70, 0xB0, 0xF0),
        Judgement::Poor => Color32::from_rgb(0xB0, 0xB0, 0xB0),
        Judgement::Miss => Color32::from_rgb(0xF0, 0x60, 0x60),
    }
}

/// ずれ `ms` の判定（帯の色に使う。判定の幅の外は POOR の色）
fn zone(w: &HitWindows, ms: f64) -> Judgement {
    let a = ms.abs();
    if a <= w.perfect {
        Judgement::Perfect
    } else if a <= w.great {
        Judgement::Great
    } else if a <= w.good {
        Judgement::Good
    } else {
        Judgement::Poor
    }
}

/// 符号つきのミリ秒（0 は ±0）
pub fn signed_ms(ms: f64) -> String {
    let r = ms.round() as i64;
    if r == 0 {
        "±0 ms".to_owned()
    } else {
        format!("{r:+} ms")
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn draw_text(c: &Canvas, g: &mut Gfx, s: &str, x: f32, y: f32, px: f32, color: Color32) -> f32 {
    let style = Style::edged(px, color, Color32::BLACK, (px / 12.0).max(1.0));
    match g.texts.get(s, &style) {
        Some(t) => {
            t.draw(c, x, y, 1.0, 1.0);
            t.w
        }
        None => 0.0,
    }
}

/// 右をそろえて描く。描いた幅を返す
fn draw_text_right(
    c: &Canvas,
    g: &mut Gfx,
    s: &str,
    right: f32,
    y: f32,
    px: f32,
    color: Color32,
) -> f32 {
    let style = Style::edged(px, color, Color32::BLACK, (px / 12.0).max(1.0));
    match g.texts.get(s, &style) {
        Some(t) => {
            t.draw(c, right - t.w, y, 1.0, 1.0);
            t.w
        }
        None => 0.0,
    }
}

/// 幅 `room` に収まる文字の大きさ（`px` で入らなければ小さくする。横には潰さない）
fn fit_px(g: &mut Gfx, s: &str, px: f32, room: f32) -> f32 {
    let style = Style::edged(px, Color32::WHITE, Color32::BLACK, (px / 12.0).max(1.0));
    match g.texts.get(s, &style) {
        Some(t) if t.w > room && room > 0.0 => (px * room / t.w).floor().max(10.0),
        _ => px,
    }
}

/// 判定の幅の帯（横）。`cx` が ±0、`half` が POOR の端まで
fn bands(c: &Canvas, w: &HitWindows, cx: f32, cy: f32, half: f32, h: f32, alpha: f32) {
    let s = half / w.poor as f32;
    for (ms, j) in [
        (w.poor, Judgement::Poor),
        (w.good, Judgement::Good),
        (w.great, Judgement::Great),
        (w.perfect, Judgement::Perfect),
    ] {
        let a = if j == Judgement::Poor {
            alpha * 0.6
        } else {
            alpha
        };
        let r = ms as f32 * s;
        c.fill(
            cx - r,
            cy - h / 2.0,
            r * 2.0,
            h,
            with_alpha(judgement_color(j), a),
        );
    }
}

/// 下向きの三角（平均の印）
fn caret(c: &Canvas, x: f32, tip_y: f32, color: Color32) {
    c.quad(
        [
            (x - 6.0, tip_y - 7.0),
            (x + 6.0, tip_y - 7.0),
            (x, tip_y),
            (x, tip_y),
        ],
        color,
    );
}

/// 演奏中のずれのバー
#[derive(Debug, Clone)]
pub struct HitErrorBar {
    windows: HitWindows,
    /// 叩いた時刻、ずれ（ミリ秒）、判定。古い順
    marks: VecDeque<(Instant, f64, Judgement)>,
    /// 直近のずれ（▼ と数字）
    recent: VecDeque<f64>,
}

impl HitErrorBar {
    pub fn new(windows: HitWindows) -> Self {
        Self {
            windows: windows.ordered(),
            marks: VecDeque::new(),
            recent: VecDeque::new(),
        }
    }

    /// 叩いた音符 1 つ（見逃しは入れない）
    pub fn push(&mut self, at: Instant, offset_ms: f64, judgement: Judgement) {
        if !offset_ms.is_finite() {
            return;
        }
        if self.marks.len() >= MAX_MARKS {
            self.marks.pop_front();
        }
        self.marks.push_back((at, offset_ms, judgement));
        if self.recent.len() >= MEAN_OF {
            self.recent.pop_front();
        }
        self.recent.push_back(offset_ms);
    }

    /// 直近 [`MEAN_OF`] 打のずれの平均
    pub fn mean(&self) -> Option<f64> {
        (!self.recent.is_empty())
            .then(|| self.recent.iter().sum::<f64>() / self.recent.len() as f64)
    }

    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx, now: Instant, practice: bool) {
        while self
            .marks
            .front()
            .is_some_and(|(at, ..)| now.saturating_duration_since(*at) > MARK_LIFE)
        {
            self.marks.pop_front();
        }
        let cy = if practice { PRACTICE_BAR_Y } else { BAR_Y };
        let w = self.windows;
        let s = BAR_HALF / w.poor as f32;
        c.fill(
            BOX_X,
            cy - 18.0,
            BOX_W,
            36.0,
            Color32::from_black_alpha(165),
        );
        bands(c, &w, BAR_X, cy, BAR_HALF, 4.0, 0.6);
        for &(at, ms, j) in &self.marks {
            let age = now.saturating_duration_since(at);
            let a = 1.0 - age.as_secs_f32() / MARK_LIFE.as_secs_f32();
            let h = if age < MARK_FRESH { 20.0 } else { 15.0 };
            let x = BAR_X + (ms.clamp(-w.poor, w.poor) as f32) * s;
            c.fill(
                x - 1.0,
                cy - h / 2.0,
                2.0,
                h,
                with_alpha(judgement_color(j), a),
            );
        }
        c.fill(BAR_X - 1.0, cy - 12.0, 2.0, 24.0, Color32::WHITE);
        let small = Color32::from_gray(190);
        draw_text(
            c,
            g,
            t("-", "早"),
            BAR_X - BAR_HALF - 15.0,
            cy - 8.0,
            12.0,
            small,
        );
        draw_text_right(
            c,
            g,
            t("+", "遅"),
            BAR_X + BAR_HALF + 15.0,
            cy - 8.0,
            12.0,
            small,
        );
        if let Some(m) = self.mean() {
            let x = BAR_X + (m.clamp(-w.poor, w.poor) as f32) * s;
            caret(c, x, cy - 11.0, Color32::WHITE);
            draw_text_right(
                c,
                g,
                &signed_ms(m),
                BOX_X + BOX_W - 8.0,
                cy - 9.0,
                15.0,
                Color32::WHITE,
            );
        }
    }
}

/// 結果の画面の「ずれ」の欄に出すもの
#[derive(Debug, Clone)]
pub struct LagResult {
    /// この曲の譜面（難易度すべて。この曲の補正を書く先）
    pub charts: Vec<PathBuf>,
    pub advice: Advice,
    /// おすすめにしたなら、その前の値（入力の補正（全体）、この曲の補正）。もう一度 FT でもとに戻す
    pub applied: Option<(f64, f64)>,
    /// 早いを赤、遅いを青で見せる（設定「ずれの色」。演奏中のずれの数字と同じ色にする）
    pub swapped: bool,
}

/// 欄の場所（苦手な小節の欄の上の空き）
const PANEL: (f32, f32, f32, f32) = (836.0, 62.0, 434.0, 222.0);
/// 3 つのマス（今の補正 → 今回 → どうする）の上（欄の上から）と大きさ、間
const TILE_TOP: f32 = 42.0;
const TILE_W: f32 = 126.0;
const TILE_H: f32 = 112.0;
const TILE_GAP: f32 = 14.0;
/// 下の散らばりの帯の上（欄の上から）と高さ
const STRIP_TOP: f32 = 180.0;
const STRIP_H: f32 = 30.0;

const ORANGE: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x40);
const OK_GREEN: Color32 = Color32::from_rgb(0x70, 0xE0, 0x90);
const LABEL: Color32 = Color32::from_gray(200);
const DIM: Color32 = Color32::from_gray(150);

/// おすすめの中身（「この曲の補正 +0 → +10 ms」など）。すすめるものが無ければ None
pub fn advice_text(a: &Advice) -> Option<String> {
    let global = (a.global_ms != a.global_now).then(|| {
        tf!(
            "Global {:+} → {:+}",
            "全体 {:+} → {:+}",
            a.global_now,
            a.global_ms
        )
    });
    let song = (a.song_ms != a.song_now).then(|| {
        tf!(
            "This song {:+} → {:+}",
            "この曲 {:+} → {:+}",
            a.song_now,
            a.song_ms
        )
    });
    match (global, song) {
        (Some(g), Some(s)) => Some(tf!("{g}, {s} ms", "{g}、{s} ms")),
        (Some(_), None) => Some(tf!(
            "Global offset {:+} → {:+} ms",
            "入力の補正（全体 {:+} → {:+} ms）",
            a.global_now,
            a.global_ms
        )),
        (None, Some(_)) => Some(tf!(
            "Song offset {:+} → {:+} ms",
            "この曲の補正 {:+} → {:+} ms",
            a.song_now,
            a.song_ms
        )),
        (None, None) => None,
    }
}

/// 「どうする」のマスに出すこと
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    /// 全体の補正だけ変える。`residual` は最近の曲のずれ（今の全体の補正で）。
    /// ほかの曲の記録が無く、この曲だけで決めたなら `plays` にこの曲の回数
    Global {
        to: i64,
        residual: f64,
        songs: usize,
        plays: Option<usize>,
    },
    /// この曲の補正だけ変える。`residual` はこの曲のずれ（今の補正で）
    Song { to: i64, residual: f64 },
    /// 両方変える。ほかの曲とこの曲のずれ（今の補正で）
    Both {
        global_to: i64,
        song_to: i64,
        others: f64,
        this: f64,
    },
    /// 変えなくてよい。この曲の直近の回数で分かったか（`plays`）、最近の曲の数で分かったか
    Keep { plays: Option<usize>, songs: usize },
    /// 記録が足りず、まだ分からない
    Unknown,
}

fn next(a: &Advice) -> Next {
    let song = a.song.filter(SongLag::enough);
    let songs = a.global.map_or(0, |(_, n)| n);
    let others = a.global_residual_ms().unwrap_or(0.0);
    let this = a.song_residual_ms().unwrap_or(0.0);
    match (a.global_ms != a.global_now, a.song_ms != a.song_now) {
        (true, false) => Next::Global {
            to: a.global_ms,
            residual: others,
            songs,
            // 最近の曲がこの曲だけ（この曲の直近の平均で決めた）
            plays: song.filter(|_| songs <= 1).map(|s| s.sessions),
        },
        (false, true) => Next::Song {
            to: a.song_ms,
            residual: this,
        },
        (true, true) => Next::Both {
            global_to: a.global_ms,
            song_to: a.song_ms,
            others,
            this,
        },
        (false, false) => match song {
            Some(s) => Next::Keep {
                plays: Some(s.sessions),
                songs,
            },
            None if songs > 0 => Next::Keep { plays: None, songs },
            None => Next::Unknown,
        },
    }
}

/// ずれの向き（見出しの大きさの言い方）
pub fn lean_title(l: Lean) -> String {
    match l {
        Lean::OnTime => t("On Time", "ちょうど").to_owned(),
        Lean::Early(ms) => tf!("{ms} ms Early", "{ms} ms 早め"),
        Lean::Late(ms) => tf!("{ms} ms Late", "{ms} ms 遅め"),
    }
}

/// ずれの向き（文の中の言い方）
pub fn lean_phrase(l: Lean) -> String {
    match l {
        Lean::OnTime => t("on time", "ちょうど").to_owned(),
        Lean::Early(ms) => tf!("{ms} ms early", "{ms} ms 早め"),
        Lean::Late(ms) => tf!("{ms} ms late", "{ms} ms 遅め"),
    }
}

fn lean_color(l: Lean, digits: LagDigits) -> Color32 {
    match l {
        Lean::OnTime => OK_GREEN,
        Lean::Early(_) => digits.early_color(),
        Lean::Late(_) => digits.late_color(),
    }
}

/// ばらつきの大きさ（小さい・ふつう・大きい）
pub fn spread_text(s: Spread) -> &'static str {
    match s {
        Spread::Tight => t("Tight", "小さい"),
        Spread::Fair => t("Fair", "ふつう"),
        Spread::Wide => t("Wide", "大きい"),
    }
}

fn spread_color(s: Spread) -> Color32 {
    match s {
        Spread::Tight => OK_GREEN,
        Spread::Fair => judgement_color(Judgement::Perfect),
        Spread::Wide => ORANGE,
    }
}

/// 文字を描く。`align` は 0 で左、0.5 で真ん中、1 で右を `x` にそろえる。
/// `room` に入らなければ文字を小さくする（横には潰さない）。描いた幅を返す
#[allow(clippy::too_many_arguments)]
fn put(
    c: &Canvas,
    g: &mut Gfx,
    s: &str,
    x: f32,
    y: f32,
    px: f32,
    color: Color32,
    bold: bool,
    align: f32,
    room: f32,
) -> f32 {
    let fit = fit_px(g, s, px, room);
    let style = Style {
        bold,
        ..Style::edged(fit, color, Color32::BLACK, (fit / 12.0).max(1.0))
    };
    match g.texts.get(s, &style) {
        Some(t) => {
            t.draw(c, x - t.w * align, y + (px - fit) / 2.0, 1.0, 1.0);
            t.w
        }
        None => 0.0,
    }
}

fn round_box(c: &Canvas, x: f32, y: f32, w: f32, h: f32, fill: Color32, edge: Color32) {
    let r = c.rect(x, y, w, h);
    c.painter().rect_filled(r, 4.0 * c.scale(), fill);
    c.painter().rect_stroke(
        r,
        4.0 * c.scale(),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
}

/// チェックの印（`cx` が真ん中、`y` が上）
fn check(c: &Canvas, cx: f32, y: f32, color: Color32) {
    let s = Stroke::new(5.0 * c.scale(), color);
    let (a, b, d) = (
        c.pos(cx - 15.0, y + 12.0),
        c.pos(cx - 5.0, y + 22.0),
        c.pos(cx + 15.0, y),
    );
    c.painter().line_segment([a, b], s);
    c.painter().line_segment([b, d], s);
}

/// 縦の点線
fn dashed(c: &Canvas, x: f32, y0: f32, y1: f32, color: Color32) {
    let mut y = y0;
    while y < y1 {
        c.fill(x - 1.0, y, 2.0, 4.0f32.min(y1 - y), color);
        y += 7.0;
    }
}

/// 結果の 1 ページ目の「ずれ」の欄（普通のプレイだけ）。
/// 左から「今の補正」→「今回」→「どうする」の 3 つのマス、下に今回の散らばり
pub fn draw_result(c: &Canvas, g: &mut Gfx, o: &Outcome) {
    let Some(lag) = &o.lag else {
        return;
    };
    let (x, y, pw, ph) = PANEL;
    c.fill(x, y, pw, ph, Color32::from_rgba_unmultiplied(8, 8, 16, 225));
    c.frame(x, y, pw, ph, Color32::from_gray(150));
    g.heading(c, x + 12.0, y + 8.0, t("Timing", "ずれ"));
    let a = &lag.advice;
    // パッドの印（FT を 2 回）と、キーボードの O
    let hint = if lag.applied.is_some() {
        Some(t("FT ×2 / O: Undo", "FT ×2 / O：元に戻す"))
    } else if a.changes() {
        Some(t("FT ×2 / O: Apply", "FT ×2 / O：適用する"))
    } else {
        None
    };
    if let Some(hint) = hint {
        draw_text_right(c, g, hint, x + pw - 12.0, y + 16.0, 13.0, Color32::WHITE);
    }
    let digits = LagDigits {
        show: LagShow::On,
        swapped: lag.swapped,
    };
    let top = y + TILE_TOP;
    let xs = [0.0, 1.0, 2.0].map(|i| x + 14.0 + i * (TILE_W + TILE_GAP));
    let labels = [
        t("Offset", "今の補正"),
        t("This Play", "今回"),
        t("Next", "どうする"),
    ];
    for (i, &tx) in xs.iter().enumerate() {
        round_box(
            c,
            tx,
            top,
            TILE_W,
            TILE_H,
            Color32::from_white_alpha(10),
            Color32::from_rgb(90, 90, 100),
        );
        put(
            c,
            g,
            labels[i],
            tx + 8.0,
            top + 6.0,
            13.0,
            LABEL,
            true,
            0.0,
            TILE_W - 16.0,
        );
        if i < 2 {
            let ax = tx + TILE_W + TILE_GAP / 2.0;
            let ay = top + TILE_H / 2.0;
            c.quad(
                [
                    (ax - 4.0, ay - 7.0),
                    (ax + 4.0, ay),
                    (ax + 4.0, ay),
                    (ax - 4.0, ay + 7.0),
                ],
                DIM,
            );
        }
    }
    draw_offsets(c, g, xs[0], top, lag);
    draw_this_play(c, g, xs[1], top, o, digits);
    draw_next(c, g, xs[2], top, lag);
    draw_strip(c, g, x, y + STRIP_TOP, pw, o, a);
}

/// 1 つ目のマス：今の入力の補正（全体）とこの曲の補正。おすすめにしたあとは新しい値と前の値
fn draw_offsets(c: &Canvas, g: &mut Gfx, tx: f32, top: f32, lag: &LagResult) {
    let a = &lag.advice;
    let rows = match lag.applied {
        Some((global, song)) => [
            (a.global_ms, Some(global.round() as i64)),
            (a.song_ms, Some(song.round() as i64)),
        ],
        None => [(a.global_now, None), (a.song_now, None)],
    };
    let names = [t("Global", "全体"), t("Song", "この曲")];
    for (i, (now, before)) in rows.into_iter().enumerate() {
        let ry = top + 32.0 + i as f32 * 36.0;
        draw_text(c, g, names[i], tx + 8.0, ry + 4.0, 13.0, LABEL);
        let changed = before.filter(|&b| b != now);
        let color = if changed.is_some() {
            ORANGE
        } else {
            Color32::WHITE
        };
        let right = tx + TILE_W - 8.0;
        put(
            c,
            g,
            &signed_ms(now as f64),
            right,
            ry,
            18.0,
            color,
            true,
            1.0,
            TILE_W - 60.0,
        );
        if let Some(b) = changed {
            let was = signed_ms(b as f64);
            draw_text_right(
                c,
                g,
                &tf!("was {was}", "前 {was}"),
                right,
                ry + 21.0,
                11.0,
                DIM,
            );
        }
    }
}

/// 2 つ目のマス：今回のずれの平均（ちょうど・早め・遅め）、小さいものさし、ばらつきの大きさ
fn draw_this_play(c: &Canvas, g: &mut Gfx, tx: f32, top: f32, o: &Outcome, digits: LagDigits) {
    let cx = tx + TILE_W / 2.0;
    let Some(mean) = o.offset_mean_ms else {
        put(
            c,
            g,
            t("No notes hit", "叩けた音符なし"),
            cx,
            top + 44.0,
            14.0,
            DIM,
            false,
            0.5,
            TILE_W - 12.0,
        );
        return;
    };
    let l = lean(mean);
    put(
        c,
        g,
        &lean_title(l),
        cx,
        top + 26.0,
        20.0,
        lean_color(l, digits),
        true,
        0.5,
        TILE_W - 12.0,
    );
    // 小さいものさし（黄色が PERFECT の幅、緑が GREAT の幅、白い線がちょうど、▼ が今回の平均）
    let w = o.windows.ordered();
    let (gx0, gx1, gy) = (tx + 10.0, tx + TILE_W - 10.0, top + 66.0);
    let gcx = (gx0 + gx1) / 2.0;
    let s = (gx1 - gx0) / 2.0 / w.great.max(1.0) as f32;
    c.fill(
        gx0,
        gy,
        gx1 - gx0,
        8.0,
        with_alpha(judgement_color(Judgement::Great), 0.55),
    );
    let pr = w.perfect as f32 * s;
    c.fill(
        gcx - pr,
        gy,
        pr * 2.0,
        8.0,
        with_alpha(judgement_color(Judgement::Perfect), 0.8),
    );
    c.fill(gcx - 1.0, gy - 3.0, 2.0, 14.0, Color32::WHITE);
    let mx = gcx + mean.clamp(-w.great, w.great) as f32 * s;
    caret(c, mx, gy - 1.0, Color32::WHITE);
    if let Some(sd) = o.offset_sd_ms {
        draw_text(
            c,
            g,
            t("Spread", "ばらつき"),
            tx + 8.0,
            top + 86.0,
            13.0,
            LABEL,
        );
        let sp = spread(sd, w.perfect, w.great);
        put(
            c,
            g,
            spread_text(sp),
            tx + TILE_W - 8.0,
            top + 85.0,
            14.0,
            spread_color(sp),
            true,
            1.0,
            TILE_W - 70.0,
        );
    }
}

/// 3 つ目のマス：どうするか（補正を変えるなら値と理由、変えなくてよいならチェック）
fn draw_next(c: &Canvas, g: &mut Gfx, tx: f32, top: f32, lag: &LagResult) {
    let cx = tx + TILE_W / 2.0;
    let room = TILE_W - 12.0;
    let big = |g: &mut Gfx, s: &str, y: f32, px: f32, color: Color32| {
        put(c, g, s, cx, top + y, px, color, true, 0.5, room);
    };
    let (reason, color): ((String, String), Color32) = if lag.applied.is_some() {
        check(c, cx, top + 28.0, OK_GREEN);
        big(g, t("Changed", "変えました"), 56.0, 15.0, OK_GREEN);
        (
            (
                t("FT ×2 / O", "FT ×2 / O で").to_owned(),
                t("to undo", "元に戻す").to_owned(),
            ),
            LABEL,
        )
    } else {
        match next(&lag.advice) {
            Next::Global {
                to,
                residual,
                songs,
                plays,
            } => {
                big(g, t("Set Global to", "全体の補正を"), 26.0, 14.0, ORANGE);
                let v = signed_ms(to as f64);
                big(g, &tf!("{v}", "{v} に"), 46.0, 20.0, ORANGE);
                let l = lean_phrase(lean(residual));
                let reason = match plays {
                    Some(n) => {
                        let n = count(n, "play", "plays", "回");
                        (tf!("{l}", "直近 {n}で"), tf!("over {n}", "{l}"))
                    }
                    None => {
                        let n = count(songs, "song", "songs", "曲");
                        (tf!("{l}", "最近の {n}で"), tf!("across {n}", "{l}"))
                    }
                };
                (reason, LABEL)
            }
            Next::Song { to, residual } => {
                big(g, t("Set Song to", "この曲の補正を"), 26.0, 14.0, ORANGE);
                let v = signed_ms(to as f64);
                big(g, &tf!("{v}", "{v} に"), 46.0, 20.0, ORANGE);
                let l = lean_phrase(lean(residual));
                ((t("Only this song is", "この曲だけ").to_owned(), l), LABEL)
            }
            Next::Both {
                global_to,
                song_to,
                others,
                this,
            } => {
                let (gv, sv) = (signed_ms(global_to as f64), signed_ms(song_to as f64));
                big(g, &tf!("Global → {gv}", "全体 → {gv}"), 28.0, 15.0, ORANGE);
                big(g, &tf!("Song → {sv}", "この曲 → {sv}"), 50.0, 15.0, ORANGE);
                let (lo, lt) = (lean_phrase(lean(others)), lean_phrase(lean(this)));
                (
                    (
                        tf!("Others: {lo}", "ほかの曲 {lo}"),
                        tf!("This song: {lt}", "この曲 {lt}"),
                    ),
                    LABEL,
                )
            }
            Next::Keep { plays, songs } => {
                check(c, cx, top + 28.0, OK_GREEN);
                big(g, t("Looks Good", "このままで OK"), 56.0, 15.0, OK_GREEN);
                let reason = match plays {
                    Some(n) => {
                        let n = count(n, "play", "plays", "回");
                        (
                            tf!("Last {n}", "直近 {n}も"),
                            tf!("were on time", "ちょうど"),
                        )
                    }
                    None => {
                        let n = count(songs, "song", "songs", "曲");
                        (
                            tf!("Last {n}", "最近の {n}も"),
                            tf!("were on time", "ちょうど"),
                        )
                    }
                };
                (reason, LABEL)
            }
            Next::Unknown => {
                big(g, t("Not Sure Yet", "記録が少ない"), 40.0, 15.0, DIM);
                (
                    (
                        t("Play a bit more", "もう少し遊ぶと").to_owned(),
                        t("to find out", "分かります").to_owned(),
                    ),
                    DIM,
                )
            }
        }
    };
    put(
        c,
        g,
        &reason.0,
        cx,
        top + 78.0,
        12.0,
        color,
        false,
        0.5,
        room,
    );
    put(
        c,
        g,
        &reason.1,
        cx,
        top + 93.0,
        12.0,
        color,
        false,
        0.5,
        room,
    );
}

/// 下の帯：今回のずれの散らばり。左の「早い」と右の「遅い」、▼ と点線の意味
fn draw_strip(c: &Canvas, g: &mut Gfx, x: f32, sy: f32, pw: f32, o: &Outcome, a: &Advice) {
    let (x0, x1) = (x + 14.0, x + pw - 14.0);
    let ly = sy - 18.0;
    draw_text(c, g, t("Early", "早い"), x0, ly, 12.0, DIM);
    draw_text_right(c, g, t("Late", "遅い"), x1, ly, 12.0, DIM);
    // この曲の直近の平均（おすすめに使えるだけ叩いていれば）
    let recent = a
        .song
        .filter(SongLag::enough)
        .zip(a.song_residual_ms())
        .map(|(s, r)| (s.sessions, r));
    let this = t("This Play", "今回");
    let last = recent.map(|(n, _)| {
        let n = count(n, "play", "plays", "回");
        tf!("Last {n}", "直近 {n}")
    });
    let style = Style::edged(12.0, Color32::WHITE, Color32::BLACK, 1.0);
    let this_w = g.texts.get(this, &style).map_or(0.0, |t| t.w);
    let last_w = last
        .as_ref()
        .and_then(|s| g.texts.get(s, &style))
        .map_or(0.0, |t| t.w + 26.0);
    let mut lx = x + pw / 2.0 - (16.0 + this_w + last_w) / 2.0;
    caret(c, lx + 6.0, ly + 12.0, Color32::WHITE);
    lx += 16.0;
    lx += draw_text(c, g, this, lx, ly, 12.0, Color32::WHITE);
    if let Some(last) = &last {
        dashed(c, lx + 14.0, ly + 3.0, ly + 15.0, ORANGE);
        draw_text(c, g, last, lx + 22.0, ly, 12.0, ORANGE);
    }
    histogram(
        c,
        x0,
        sy,
        x1 - x0,
        STRIP_H,
        &o.offsets,
        &o.windows,
        recent.map(|(_, r)| r),
    );
}

/// 今回のずれの散らばり（4 ms ごとの棒、GOOD の幅まで）。黄色の地が PERFECT の幅、下の帯が判定の幅、
/// 白い線がちょうど、▼ が今回の平均、オレンジの点線が直近の平均
#[allow(clippy::too_many_arguments)]
fn histogram(
    c: &Canvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    offsets: &[f64],
    windows: &HitWindows,
    recent: Option<f64>,
) {
    let win = windows.ordered();
    let range = win.good.max(1.0);
    c.fill(x, y, w, h, Color32::from_black_alpha(130));
    let half = w / 2.0;
    let cx = x + half;
    let s = half / range as f32;
    const BAND_H: f32 = 6.0;
    let by = y + h - BAND_H;
    for (ms, j, alpha) in [
        (win.good, Judgement::Good, 0.55),
        (win.great, Judgement::Great, 0.6),
        (win.perfect, Judgement::Perfect, 0.75),
    ] {
        let r = ms.min(range) as f32 * s;
        c.fill(
            cx - r,
            by,
            r * 2.0,
            BAND_H,
            with_alpha(judgement_color(j), alpha),
        );
    }
    let pr = win.perfect.min(range) as f32 * s;
    c.fill(
        cx - pr,
        y,
        pr * 2.0,
        h - BAND_H,
        with_alpha(judgement_color(Judgement::Perfect), 0.07),
    );
    const BIN: f64 = 4.0;
    let bins = ((range * 2.0) / BIN).ceil() as usize;
    let mut counts = vec![0usize; bins.max(1)];
    for &o in offsets {
        if o.abs() >= range {
            continue;
        }
        let i = (((o + range) / BIN) as usize).min(counts.len() - 1);
        counts[i] += 1;
    }
    let top = counts.iter().copied().max().unwrap_or(0);
    if top > 0 {
        for (i, &n) in counts.iter().enumerate() {
            if n == 0 {
                continue;
            }
            let from = i as f64 * BIN - range;
            let bh = (h - BAND_H - 4.0) * n as f32 / top as f32;
            c.fill(
                cx + from as f32 * s + 0.5,
                by - bh,
                (BIN as f32 * s - 1.0).max(1.0),
                bh,
                judgement_color(zone(&win, from + BIN / 2.0)),
            );
        }
    }
    c.fill(cx - 1.0, y, 2.0, h, Color32::WHITE);
    if let Some(r) = recent {
        dashed(c, cx + r.clamp(-range, range) as f32 * s, y, y + h, ORANGE);
    }
    if !offsets.is_empty() {
        let m = offsets.iter().sum::<f64>() / offsets.len() as f64;
        let mx = cx + m.clamp(-range, range) as f32 * s;
        // 帯の中に下向きに（上に凡例があるので）
        c.quad(
            [(mx - 5.0, y), (mx + 5.0, y), (mx, y + 7.0), (mx, y + 7.0)],
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advice(global: (i64, i64), song: (i64, i64)) -> Advice {
        Advice {
            global: None,
            song: None,
            global_now: global.0,
            global_ms: global.1,
            song_now: song.0,
            song_ms: song.1,
        }
    }

    #[test]
    fn advice_names_what_changes() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert_eq!(advice_text(&advice((3, 3), (0, 0))), None);
        assert_eq!(
            advice_text(&advice((3, 3), (0, 10))).as_deref(),
            Some("この曲の補正 +0 → +10 ms")
        );
        assert_eq!(
            advice_text(&advice((0, 12), (0, 0))).as_deref(),
            Some("入力の補正（全体 +0 → +12 ms）")
        );
        assert_eq!(
            advice_text(&advice((0, 12), (5, -2))).as_deref(),
            Some("全体 +0 → +12、この曲 +5 → -2 ms")
        );
        let _en = i18n::scoped(i18n::Lang::En);
        assert_eq!(
            advice_text(&advice((0, 12), (0, 0))).as_deref(),
            Some("Global offset +0 → +12 ms")
        );
        assert_eq!(
            advice_text(&advice((0, 12), (5, -2))).as_deref(),
            Some("Global +0 → +12, This song +5 → -2 ms")
        );
    }

    fn lag(raw_ms: f64, sessions: usize, hits: u32) -> SongLag {
        SongLag {
            raw_ms,
            sessions,
            hits,
        }
    }

    #[test]
    fn next_says_what_to_change_and_why() {
        // どの曲でも早め（6 曲の中央値 -15）→ 全体を変える。理由は最近の曲の数
        let a = engine::lag::advise(
            &(0..6)
                .map(|i| engine::lag::LagSample {
                    song: format!("s{i}"),
                    hits: 100,
                    raw_ms: -15.0,
                })
                .collect::<Vec<_>>(),
            "s0",
            0,
            0,
        );
        assert_eq!(
            next(&a),
            Next::Global {
                to: -15,
                residual: -15.0,
                songs: 6,
                plays: None
            }
        );
        // 記録がこの曲だけなら、この曲の直近の回数を理由にする
        let a = Advice {
            global: Some((-12.0, 1)),
            song: Some(lag(-12.0, 3, 300)),
            global_ms: -12,
            song_ms: 0,
            global_now: 0,
            song_now: 0,
        };
        assert!(matches!(next(&a), Next::Global { plays: Some(3), .. }));
        // この曲だけ遅め
        let a = Advice {
            global: Some((-15.0, 6)),
            song: Some(lag(-5.0, 4, 400)),
            global_ms: -15,
            song_ms: 10,
            global_now: -15,
            song_now: 0,
        };
        assert_eq!(
            next(&a),
            Next::Song {
                to: 10,
                residual: 10.0
            }
        );
        // 両方
        let a = Advice {
            song_ms: 6,
            global_ms: -6,
            global_now: 0,
            song_now: 0,
            global: Some((-6.0, 5)),
            song: Some(lag(0.0, 2, 200)),
        };
        assert!(matches!(
            next(&a),
            Next::Both {
                global_to: -6,
                song_to: 6,
                ..
            }
        ));
        // 変えなくてよい（この曲の記録で）・（ほかの曲の記録で）・記録が足りない
        let keep = Advice {
            global: Some((-14.0, 5)),
            song: Some(lag(-13.0, 5, 500)),
            global_ms: -15,
            song_ms: 0,
            global_now: -15,
            song_now: 0,
        };
        assert_eq!(
            next(&keep),
            Next::Keep {
                plays: Some(5),
                songs: 5
            }
        );
        let few = Advice {
            song: Some(lag(-13.0, 1, 20)),
            ..keep
        };
        assert_eq!(
            next(&few),
            Next::Keep {
                plays: None,
                songs: 5
            }
        );
        let none = Advice {
            global: None,
            ..few
        };
        assert_eq!(next(&none), Next::Unknown);
    }

    #[test]
    fn lean_words_follow_the_threshold() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert_eq!(lean_title(lean(-4.4)), "ちょうど");
        assert_eq!(lean_title(lean(-11.6)), "12 ms 早め");
        assert_eq!(lean_phrase(lean(9.4)), "9 ms 遅め");
        let _en = i18n::scoped(i18n::Lang::En);
        assert_eq!(lean_title(lean(-11.6)), "12 ms Early");
        assert_eq!(lean_phrase(lean(9.4)), "9 ms late");
        assert_eq!(spread_text(spread(14.8, 34.0, 67.0)), "Tight");
    }

    #[test]
    fn the_bar_keeps_the_recent_mean() {
        let mut b = HitErrorBar::new(HitWindows::default());
        assert_eq!(b.mean(), None);
        let t = Instant::now();
        for i in 0..30 {
            b.push(t, if i < 10 { 100.0 } else { 10.0 }, Judgement::Great);
        }
        // 古い 10 打は平均から外れる
        assert_eq!(b.mean(), Some(10.0));
        b.push(t, f64::NAN, Judgement::Perfect);
        assert_eq!(b.mean(), Some(10.0));
    }

    #[test]
    fn signed_ms_shows_zero_plainly() {
        assert_eq!(signed_ms(0.4), "±0 ms");
        assert_eq!(signed_ms(-12.6), "-13 ms");
        assert_eq!(signed_ms(7.0), "+7 ms");
    }
}
