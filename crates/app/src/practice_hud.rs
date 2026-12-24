//! 練習中の表示（演奏画面に重ねる）。NX の部品で出す。
//!
//! 練習は、始めの速度から目標の速度まで 10% ずつの段をのぼる（2026-11-22 ユーザーが「段をのぼってクリア」を選択）。
//! 今どこにいて、あと何をすれば終わりかが、いつも見えるようにする。文章は短く、数と絵で見せる。
//! 叩いているあいだは、レーンの上に何も重ねない（2026-11-22 のデザインの決まり）。
//!
//! - スコアの場所（左上）に、この段の何周目かと速度を、スコアの数字（`7_score numbersGD.png`）で
//! - その下の欄に、区間の譜面の絵。この段で落とした音に印（1 回は黄、重なったら赤）
//! - 右のジャケットの場所に、目標と「あと何段」、段の絵、この段の周の丸、段の越え方
//! - 進み具合のバー（`CActPerfProgressBar` の場所）に、曲の中の区間と今叩いている位置
//! - 段の変わり目の助走（判定の音符が落ちてくる前）だけ、レーンの真ん中で「OK! 次は 90%」などを知らせる
//! - 目標の段を越えたら、レーンの真ん中に「クリア！」を出し、少しして結果の画面へ
//! - 助走のカウントを、レーンの真ん中にコンボの数字（`ScreenPlayDrums combo.png`）で大きく
//! - 前の段で重なった拍は、落ちてくる譜面の下に赤い帯で光らせる（`play_view` が描く）

use egui::{Color32, Stroke, StrokeKind};
use engine::practice::{BeatSlot, Next, SPEED_MIN, STEP_SPEED, Section, speed_percent};
use i18n::{count, t, tf};

use crate::chart_picture::Look;
use crate::drill_hud::clock;
use crate::gfx::{Canvas, Gfx, Opt, src};
use crate::play_view::JUDGE_LINE_Y;
use crate::practice::{
    CLEAR_HOLD_MS, Cue, LapState, PEEK_NOTE_MS, Practice, TIME_UP_HOLD_MS, hide_help_name,
    mark_label, mark_line, part_label, pass_line, section_label, wait_progress, way_label,
    wrong_pads,
};
use crate::text::Style;
use engine::practice_way::{Mark, PEEK_BARS, TOUR_LAPS, WAIT_LAPS, Way};

/// 周と速度の数字の場所（上流のスコアと同じ高さ）
pub(crate) const LAP_X: f32 = 40.0;
pub(crate) const SPEED_X: f32 = 150.0;
pub(crate) const LABEL_Y: f32 = 10.0;
pub(crate) const DIGIT_Y: f32 = 41.0;
/// スコアの数字の 1 文字の幅と送り
const DIGIT_W: f32 = 36.0;
const DIGIT_H: f32 = 50.0;
const DIGIT_ADVANCE: f32 = 34.0;

/// 左の欄（スコアの下、左のパネルの上）
const INFO: (f32, f32, f32, f32) = (6.0, 98.0, 282.0, 148.0);

/// 右の欄（ジャケットの場所）
pub(crate) const CARD: (f32, f32, f32, f32) = (918.0, 296.0, 352.0, 330.0);
/// 右の欄の、テンポの行の縦の真ん中（欄の上の端から。見出しの下）
const TEMPO_ROW_CY: f32 = 54.0;
/// クリアのバッジ（`7_Excellent.png` の中の場所と大きさ）と縮め方
const BADGE: (f32, f32, f32, f32) = (402.0, 274.0, 480.0, 177.0);
const BADGE_SCALE: f32 = 0.42;

/// 進み具合のバー（play_view の `draw_progress` と同じ）
const BAR_X: f32 = 855.0;
const BAR_Y: f32 = 15.0;
const BAR_W: f32 = 20.0;
const BAR_H: f32 = 540.0;

/// レーンの場所（知らせの帯の幅）
pub(crate) const LANES_X: f32 = 296.0;
pub(crate) const LANES_W: f32 = 558.0;
/// 知らせの帯の上の端（Reverse では下の端から同じだけ離す）と高さ
const BANNER_Y: f32 = 96.0;
const BANNER_H: f32 = 230.0;
/// 知らせが出る・消える速さ（ミリ秒）
const BANNER_FADE_IN_MS: f64 = 150.0;
const BANNER_FADE_OUT_MS: f64 = 200.0;

/// カウントの数字を出す場所（知らせの帯より判定ラインの側）と、1 打ごとに縮む時間
pub(crate) const COUNT_Y: f32 = 440.0;
pub(crate) const COUNT_POP_MS: f64 = 180.0;

const SECTION_COLOR: Color32 = Color32::from_rgb(0x40, 0xC8, 0xFF);
/// ノーミス・ミス 1 回
pub(crate) const OK_COLOR: Color32 = Color32::from_rgb(0x70, 0xE0, 0x90);
pub(crate) const SLIP_COLOR: Color32 = Color32::from_rgb(0xF0, 0xD0, 0x50);
/// 今の段
pub(crate) const CURRENT_COLOR: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x40);
const DOWN_COLOR: Color32 = SECTION_COLOR;
pub(crate) const GREY: Color32 = Color32::from_gray(200);
const DIM: Color32 = Color32::from_gray(150);
/// お手本の周（自動で叩く）
pub(crate) const DEMO_COLOR: Color32 = Color32::from_rgb(0xB4, 0x8C, 0xFF);
/// 同じ所を 2 周とも落とした（めぐるやり方の ×）
pub(crate) const WEAK_COLOR: Color32 = Color32::from_rgb(0xFF, 0x70, 0x50);

/// めぐった所の出来の色（◎ 緑・○ 黄・× 赤）
pub(crate) fn mark_color(m: Mark) -> Color32 {
    match m {
        Mark::Clean => OK_COLOR,
        Mark::Fair => SLIP_COLOR,
        Mark::Weak => WEAK_COLOR,
    }
}
/// 今の段の文字（橙の上）
pub(crate) const INK: Color32 = Color32::from_rgb(50, 30, 0);

/// 練習中の表示をすべて描く。`now` は表示の補正を足した実時間、`last_chip_ms` は曲の最後の音の時刻、
/// `px_per_ms` は音符の落ちる速さ（判定の音符が知らせの帯に届く前に帯を消す）、`reverse` は下から上へ流すか
/// （知らせとカウントを上下逆の側に出す）、`wide` は左バスドラムや追加レーンを足して広げた幅（レーンの上の知らせを広げ、
/// 進み具合のバーをずらす）。`right` は右の欄を描く画面
#[allow(clippy::too_many_arguments)]
pub fn draw(
    c: &Canvas,
    right: &Canvas,
    g: &mut Gfx,
    p: &Practice,
    now: f64,
    last_chip_ms: f64,
    px_per_ms: f32,
    reverse: bool,
    wide: f32,
    tempo: Option<&crate::tempo_hud::Readout>,
) {
    let ln = Lanes::new(wide);
    draw_progress(c, p, now, last_chip_ms, wide);
    draw_lap_and_speed(c, g, p, now);
    draw_info(c, g, p);
    // 右の欄は、追加レーンを足して広がったら小さくした画面に
    draw_card(right, g, p, now, tempo);
    draw_banner(c, g, ln, p, now, px_per_ms, reverse);
    draw_clear(c, g, ln, p, now, reverse);
    draw_time_up(c, g, ln, p, now, reverse);
    draw_toured(c, g, ln, p, now, reverse);
    draw_waited(c, g, ln, p, now, reverse);
    draw_count_in(c, g, ln, p, now, reverse);
    draw_demo_tag(c, g, ln, p, now, reverse);
}

/// お手本の周のあいだ、レーンの上の端に「お手本」の札（叩かない周なので重ねてよい）
fn draw_demo_tag(c: &Canvas, g: &mut Gfx, ln: Lanes, p: &Practice, now: f64, reverse: bool) {
    let Some(lap) = p.current_lap(now).and_then(|i| p.laps.get(i)) else {
        return;
    };
    if !lap.demo || now < lap.plan.start_ms || now >= lap.plan.end_ms {
        return;
    }
    let text = t("DEMO: watch and listen", "お手本：見て聞く周です");
    let style = Style {
        bold: true,
        ..Style::plain(18.0, Color32::from_rgb(30, 10, 60))
    };
    let Some(tx) = g.texts.get(text, &style) else {
        return;
    };
    let (w, h) = (tx.w + 36.0, 34.0);
    let y = if reverse { 720.0 - 24.0 - h } else { 24.0 };
    let x = ln.cx() - w / 2.0;
    round_fill(c, (x, y, w, h), h / 2.0, DEMO_COLOR.gamma_multiply(0.85));
    tx.draw(c, x + 18.0, y + (h - tx.h) / 2.0, 1.0, 1.0);
}

/// レーンの横の広がり（左バスドラムのレーンを足すと右へ広がる）
#[derive(Clone, Copy)]
struct Lanes {
    w: f32,
}

impl Lanes {
    fn new(wide: f32) -> Self {
        Self { w: LANES_W + wide }
    }

    /// 真ん中の x
    fn cx(self) -> f32 {
        LANES_X + self.w / 2.0
    }
}

/// 高さ `h` の知らせの帯の上の端（チップが出てくる側から `BANNER_Y` 離す）
fn banner_top(h: f32, reverse: bool) -> f32 {
    if reverse {
        720.0 - BANNER_Y - h
    } else {
        BANNER_Y
    }
}

// ---- 文字と形 ----

#[derive(Clone, Copy)]
pub(crate) enum Align {
    Left,
    Right,
    Center,
}

/// 黒い縁の文字
pub(crate) fn edged(px: f32, color: Color32) -> Style {
    Style::edged(px, color, Color32::BLACK, (px / 12.0).max(1.0))
}

pub(crate) fn bold(px: f32, color: Color32) -> Style {
    Style {
        bold: true,
        ..Style::edged(px, color, Color32::BLACK, (px / 10.0).max(1.5))
    }
}

/// 文字を描いて幅を返す。`y` は上の端。`max_w` を超えるときは横に縮める
#[allow(clippy::too_many_arguments)]
pub(crate) fn put(
    c: &Canvas,
    g: &mut Gfx,
    text: &str,
    style: &Style,
    x: f32,
    y: f32,
    align: Align,
    max_w: f32,
    alpha: f32,
) -> f32 {
    let Some(t) = g.texts.get(text, style) else {
        return 0.0;
    };
    let sx = if t.w > max_w { max_w / t.w } else { 1.0 };
    let w = t.w * sx;
    let left = match align {
        Align::Left => x,
        Align::Right => x - w,
        Align::Center => x - w / 2.0,
    };
    t.draw(c, left, y, sx, alpha);
    w
}

/// 文字を、縦の真ん中を `cy` に合わせて描く
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_mid(
    c: &Canvas,
    g: &mut Gfx,
    text: &str,
    style: &Style,
    x: f32,
    cy: f32,
    align: Align,
    max_w: f32,
) -> f32 {
    let h = g.texts.get(text, style).map_or(0.0, |t| t.h);
    put(c, g, text, style, x, cy - h / 2.0, align, max_w, 1.0)
}

/// 角の丸い四角を塗る
pub(crate) fn round_fill(c: &Canvas, (x, y, w, h): (f32, f32, f32, f32), r: f32, color: Color32) {
    c.painter()
        .rect_filled(c.rect(x, y, w, h), r * c.scale(), color);
}

/// 角の丸い枠
pub(crate) fn round_frame(c: &Canvas, (x, y, w, h): (f32, f32, f32, f32), r: f32, color: Color32) {
    c.painter().rect_stroke(
        c.rect(x, y, w, h),
        r * c.scale(),
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    );
}

/// 丸（周の印）
pub(crate) fn dot(c: &Canvas, cx: f32, cy: f32, r: f32, fill: Color32, edge: Color32) {
    let p = c.painter();
    p.circle_filled(c.pos(cx, cy), r * c.scale(), fill);
    p.circle_stroke(c.pos(cx, cy), r * c.scale(), Stroke::new(1.5, edge));
}

/// スコアの数字で `text`（数字と %）を描き、右の端を返す。スキンに無ければふつうの文字で
pub(crate) fn score_digits(
    c: &Canvas,
    g: &mut Gfx,
    text: &str,
    x: f32,
    y: f32,
    scale: f32,
    alpha: f32,
) -> f32 {
    let Some(t) = g.skin.tex("Graphics/7_score numbersGD.png") else {
        let style = Style::edged(
            40.0 * scale,
            Color32::from_rgb(220, 240, 120),
            Color32::BLACK,
            3.0,
        );
        return x + put(c, g, text, &style, x, y, Align::Left, f32::MAX, alpha);
    };
    let pct = g.skin.tex("Graphics/7_RatePercent_l.png");
    let mut at = x;
    for ch in text.chars() {
        if let Some(d) = ch.to_digit(10) {
            c.draw_opt(
                &t,
                at,
                y,
                Opt {
                    src: Some(src(d as f32 * DIGIT_W, 0.0, DIGIT_W, DIGIT_H)),
                    sx: scale,
                    sy: scale,
                    alpha,
                    ..Default::default()
                },
            );
            at += DIGIT_ADVANCE * scale;
        } else if ch == '%' {
            // % は達成率の大きい数字のもの（上流 7_RatePercent_l.png）
            match &pct {
                Some(p) => {
                    c.draw_opt(
                        p,
                        at + 2.0,
                        y + (DIGIT_H - 4.0) * scale - p.h * scale,
                        Opt {
                            sx: scale,
                            sy: scale,
                            alpha,
                            ..Default::default()
                        },
                    );
                    at += 2.0 + p.w * scale;
                }
                None => g.dfp(c, at + 2.0, y + 20.0 * scale, "%", false),
            }
        }
    }
    at
}

/// スコアの数字で描いたときの幅
fn score_digits_width(g: &Gfx, text: &str, scale: f32) -> f32 {
    let pct_w = g
        .skin
        .tex("Graphics/7_RatePercent_l.png")
        .map_or(20.0, |p| p.w);
    text.chars()
        .map(|ch| match ch {
            '%' => 2.0 + pct_w,
            _ => DIGIT_ADVANCE,
        })
        .sum::<f32>()
        * scale
}

// ---- 左上：周と速度 ----

/// 今の段の何周目か（1 から）。段の変わり目の助走のあいだは 1
fn lap_in_attempt(p: &Practice, now: f64) -> usize {
    // めぐり終えた・待ちモードを叩き終えたら、最後の周のまま
    if p.toured() || p.waited() {
        return p.step_laps();
    }
    let started = p
        .attempt_laps()
        .iter()
        .filter(|l| l.plan.audio.at_ms <= now)
        .count();
    started.clamp(1, p.step_laps())
}

/// 見せる速度。叩いている周の速度。周を叩き終えて次の周を待っているときは次の周の速度
fn current_speed(p: &Practice, now: f64) -> u32 {
    let Some(i) = p.current_lap(now) else {
        return p
            .laps
            .first()
            .map_or(p.speed(), |l| speed_percent(l.plan.speed));
    };
    let lap = &p.laps[i];
    if lap.complete() {
        return p
            .laps
            .get(i + 1)
            .map_or(p.speed(), |l| speed_percent(l.plan.speed));
    }
    speed_percent(lap.plan.speed)
}

/// 周（この段の何周目か / 1 段の周の数）と速度（スコアの場所）
fn draw_lap_and_speed(c: &Canvas, g: &mut Gfx, p: &Practice, now: f64) {
    let head = bold(22.0, Color32::WHITE);
    put(
        c,
        g,
        t("LOOP", "周"),
        &head,
        LAP_X,
        LABEL_Y,
        Align::Left,
        100.0,
        1.0,
    );
    put(
        c,
        g,
        t("SPEED", "速度"),
        &head,
        SPEED_X,
        LABEL_Y,
        Align::Left,
        100.0,
        1.0,
    );
    let lap = lap_in_attempt(p, now).min(99).to_string();
    let right = score_digits(c, g, &lap, LAP_X - 10.0, DIGIT_Y, 1.0, 1.0);
    put(
        c,
        g,
        &format!("/{}", p.step_laps()),
        &bold(22.0, Color32::WHITE),
        right + 2.0,
        DIGIT_Y + 24.0,
        Align::Left,
        SPEED_X - right - 8.0,
        1.0,
    );
    let speed = format!("{}%", current_speed(p, now));
    score_digits(c, g, &speed, SPEED_X, DIGIT_Y, 1.0, 1.0);
}

// ---- 左の欄：この段で落とした所 ----

/// 左の欄。区間の譜面の絵に、この段で落とした音の印。段の変わり目（次の段をまだ叩いていない）は、さっきの段の印
fn draw_info(c: &Canvas, g: &mut Gfx, p: &Practice) {
    let (x, y, w, h) = INFO;
    c.fill(x, y, w, h, Color32::from_black_alpha(190));
    c.frame(x, y, w, h, Color32::from_white_alpha(60));
    let started = p.attempt_laps().iter().any(|l| l.judged > 0);
    let (title, marks) = match p.done.last() {
        // 待ちモードは、止まっているときに違うパッドを叩いた音（周はひと続き）
        _ if p.options.way == Way::Wait => (
            t(
                "Wrong pads (where you hesitated)",
                "迷った所（違うパッドを叩いた音）",
            )
            .to_owned(),
            match p.done.last() {
                Some(last) if !started => p.marks_of_attempt(last.index),
                _ => p.attempt_marks(),
            },
        ),
        // めぐるやり方は、次の所の絵に前の所の印を出さない
        Some(last) if !started && !p.options.way.tours() => (
            {
                let laps = count(last.laps, "loop", "loops", "周");
                tf!(
                    "Misses (last step, {laps})",
                    "ミスした所（前の段の {laps}）"
                )
            },
            p.marks_of_attempt(last.index),
        ),
        _ if p.options.way.tours() => (
            tf!(
                "Misses (this spot, {} loops)",
                "ミスした所（この所の {} 周）",
                p.step_laps()
            ),
            p.attempt_marks(),
        ),
        _ => (
            tf!(
                "Misses (this step, {} loops)",
                "ミスした所（この {} 周）",
                p.step_laps()
            ),
            p.attempt_marks(),
        ),
    };
    put(
        c,
        g,
        &title,
        &edged(14.0, Color32::WHITE),
        x + 10.0,
        y + 6.0,
        Align::Left,
        w - 20.0,
        1.0,
    );
    p.picture.draw(
        c,
        g,
        (x + 6.0, y + 28.0, w - 12.0, h - 34.0),
        p.shown_section(),
        &marks,
        Look {
            counts: false,
            weak_times: p.options.rule.weak_times(),
            ..Look::default()
        },
    );
}

// ---- 右の欄：段 ----

pub(crate) fn card_frame(c: &Canvas) {
    round_fill(
        c,
        CARD,
        8.0,
        Color32::from_rgba_unmultiplied(8, 10, 22, 242),
    );
    round_frame(c, CARD, 8.0, Color32::from_white_alpha(70));
}

/// 右の欄。目標と「あと何段」、段の絵、この段の周の丸、段の越え方
fn draw_card(
    c: &Canvas,
    g: &mut Gfx,
    p: &Practice,
    now: f64,
    tempo: Option<&crate::tempo_hud::Readout>,
) {
    card_frame(c);
    let (x, y, w, _) = CARD;
    // 待ちモードは譜面が止まるので、テンポは出さない
    let tempo = tempo.filter(|_| p.options.way != Way::Wait);
    let tours = p.options.way.tours();
    if let Some(r) = tempo {
        // めぐるやり方は見出しのすぐ下から所の並びがあるので、残りの拍も同じ行に
        let below = (!tours).then_some(y + TEMPO_ROW_CY + 28.0);
        crate::tempo_hud::draw_row(c, g, r, x + 14.0, y + TEMPO_ROW_CY, w - 28.0, below);
    }
    if tours {
        draw_tour_card(c, g, p, now);
        return;
    }
    if p.options.way == Way::Wait {
        draw_wait_card(c, g, p, now);
        return;
    }
    let goal = p.plan().goal();
    put(
        c,
        g,
        &tf!("Target {goal}%", "目標 {goal}%"),
        &bold(19.0, Color32::WHITE),
        x + 14.0,
        y + 10.0,
        Align::Left,
        w / 2.0,
        1.0,
    );
    let (right, color) = if p.cleared() {
        (t("CLEAR", "クリア").to_owned(), OK_COLOR)
    } else {
        (steps_left(p.steps_left()), CURRENT_COLOR)
    };
    put(
        c,
        g,
        &right,
        &bold(22.0, color),
        x + w - 14.0,
        y + 7.0,
        Align::Right,
        w / 2.0,
        1.0,
    );
    let current = (!p.cleared()).then(|| p.speed());
    // テンポの行を出すときは、段の絵をその下に縮める（目標の旗が行にかからないよう）
    let stairs = if tempo.is_some() {
        (x + 16.0, y + 94.0, w - 32.0, 106.0)
    } else {
        (x + 16.0, y + 50.0, w - 32.0, 150.0)
    };
    draw_stairs(c, g, p, current, stairs);
    if p.cleared() {
        return;
    }
    // この段の周
    put(
        c,
        g,
        &tf!("This step: {} loops", "この段の {} 周", p.step_laps()),
        &edged(13.0, GREY),
        x + 14.0,
        y + 218.0,
        Align::Left,
        w - 28.0,
        1.0,
    );
    draw_lap_dots(c, g, p, now);
    put(
        c,
        g,
        &pass_line(p.options.rule),
        &edged(14.0, Color32::WHITE),
        x + 14.0,
        y + 290.0,
        Align::Left,
        w - 28.0,
        1.0,
    );
    draw_way_and_time(c, g, p, now);
}

/// 右の欄の、この段（めぐるやり方はこの所）の周の丸と「1 / 4」
fn draw_lap_dots(c: &Canvas, g: &mut Gfx, p: &Practice, now: f64) {
    let (x, y, w, _) = CARD;
    let n = p.step_laps();
    let laps = p.attempt_laps();
    let playing = lap_in_attempt(p, now) - 1;
    let r = 10.0;
    let pitch = ((w - 120.0) / n as f32).min(30.0);
    for i in 0..n {
        let cx = x + 16.0 + r + i as f32 * pitch;
        let cy = y + 256.0;
        match laps.get(i) {
            Some(l) if l.demo => {
                let fill = if i == playing {
                    DEMO_COLOR
                } else {
                    DEMO_COLOR.gamma_multiply(0.45)
                };
                dot(c, cx, cy, r, fill, DEMO_COLOR);
            }
            Some(l) if l.complete() => {
                let fill = if l.clean() { OK_COLOR } else { SLIP_COLOR };
                dot(c, cx, cy, r, fill, fill);
            }
            Some(_) if i == playing => {
                dot(c, cx, cy, r, Color32::TRANSPARENT, CURRENT_COLOR);
                dot(c, cx, cy, r - 4.0, CURRENT_COLOR, CURRENT_COLOR);
            }
            _ => dot(
                c,
                cx,
                cy,
                r,
                Color32::TRANSPARENT,
                Color32::from_white_alpha(90),
            ),
        }
    }
    put_mid(
        c,
        g,
        &format!("{} / {n}", lap_in_attempt(p, now)),
        &bold(18.0, Color32::WHITE),
        x + w - 14.0,
        y + 256.0,
        Align::Right,
        80.0,
    );
}

/// 右の欄の下の行：やり方の今の様子と、今日のメニューの残り時間
fn draw_way_and_time(c: &Canvas, g: &mut Gfx, p: &Practice, now: f64) {
    let (x, y, w, _) = CARD;
    // やり方（今日のメニューの曲は、いつも段をのぼる）
    if let Some((text, color)) = way_line(p, now) {
        put(
            c,
            g,
            &text,
            &edged(13.0, color),
            x + 14.0,
            y + 311.0,
            Align::Left,
            w - 28.0,
            1.0,
        );
    }
    // 今日のメニューの曲は、時間の区切りまでの残り
    if let Some(left) = p.time_left_ms(now) {
        let text = if p.timed_out_at_ms.is_some() || left <= 0.0 {
            t(
                "Time's up: this step is the last",
                "時間です。この段で終わります",
            )
            .to_owned()
        } else {
            tf!(
                "Today's Menu: {} left",
                "今日のメニュー: 残り {}",
                clock(left)
            )
        };
        put(
            c,
            g,
            &text,
            &edged(13.0, CURRENT_COLOR),
            x + 14.0,
            y + 311.0,
            Align::Left,
            w - 28.0,
            1.0,
        );
    }
}

/// めぐるやり方の右の欄。何か所目かと「あと何か所」、めぐる所の並びと出来、この所の周の丸
fn draw_tour_card(c: &Canvas, g: &mut Gfx, p: &Practice, now: f64) {
    let (x, y, w, _) = CARD;
    let stops = p.stops();
    let n = stops.len();
    let at = p.stop_index().unwrap_or(0);
    put(
        c,
        g,
        &tf!("Spot {} of {n}", "{} / {n} か所目", (at + 1).min(n)),
        &bold(19.0, Color32::WHITE),
        x + 14.0,
        y + 10.0,
        Align::Left,
        w / 2.0,
        1.0,
    );
    let (right, color) = if p.toured() {
        (t("DONE", "おしまい").to_owned(), OK_COLOR)
    } else {
        let left = count(p.steps_left(), "spot", "spots", "か所");
        (tf!("{left} to go", "あと {left}"), CURRENT_COLOR)
    };
    put(
        c,
        g,
        &right,
        &bold(22.0, color),
        x + w - 14.0,
        y + 7.0,
        Align::Right,
        w / 2.0,
        1.0,
    );
    // めぐる所の並び。今の所は橙、めぐった所は出来の印
    let marks = p.stop_marks();
    let (rx, rw) = (x + 16.0, w - 32.0);
    let gap = 6.0;
    let cw = (rw - gap * (n.max(1) as f32 - 1.0)) / n.max(1) as f32;
    let (top, ch) = (y + 74.0, 104.0);
    for (i, s) in stops.iter().enumerate() {
        let bx = rx + i as f32 * (cw + gap);
        let cell = (bx, top, cw, ch);
        let current = i == at && !p.toured();
        if current {
            round_fill(
                c,
                (bx - 3.0, top - 3.0, cw + 6.0, ch + 6.0),
                7.0,
                CURRENT_COLOR.gamma_multiply(0.35),
            );
            round_fill(c, cell, 5.0, CURRENT_COLOR.gamma_multiply(0.95));
            put_mid(
                c,
                g,
                t("NOW", "いまここ"),
                &edged(12.0, CURRENT_COLOR),
                bx + cw / 2.0,
                top - 13.0,
                Align::Center,
                cw + gap,
            );
        } else {
            round_fill(c, cell, 5.0, Color32::from_white_alpha(18));
            round_frame(c, cell, 5.0, Color32::from_white_alpha(70));
        }
        let ink = if current { INK } else { GREY };
        let style = |px: f32| {
            if current {
                Style::plain(px, ink)
            } else {
                edged(px, ink)
            }
        };
        put_mid(
            c,
            g,
            t("Meas.", "小節"),
            &style(11.0),
            bx + cw / 2.0,
            top + 14.0,
            Align::Center,
            cw - 4.0,
        );
        let range = if s.first == s.last {
            s.first.to_string()
        } else {
            format!("{}-{}", s.first, s.last)
        };
        put_mid(
            c,
            g,
            &range,
            &Style {
                bold: true,
                ..style(15.0)
            },
            bx + cw / 2.0,
            top + 34.0,
            Align::Center,
            cw - 4.0,
        );
        if let Some(m) = marks.get(i).copied().flatten() {
            put_mid(
                c,
                g,
                m.symbol(),
                &bold(30.0, mark_color(m)),
                bx + cw / 2.0,
                top + 72.0,
                Align::Center,
                cw,
            );
        }
    }
    if p.toured() {
        return;
    }
    put(
        c,
        g,
        &tf!("This spot: {} loops", "この所の {} 周", p.step_laps()),
        &edged(13.0, GREY),
        x + 14.0,
        y + 218.0,
        Align::Left,
        w - 28.0,
        1.0,
    );
    draw_lap_dots(c, g, p, now);
    put(
        c,
        g,
        &mark_line(),
        &edged(13.0, Color32::WHITE),
        x + 14.0,
        y + 290.0,
        Align::Left,
        w - 28.0,
        1.0,
    );
    draw_way_and_time(c, g, p, now);
}

/// 待ちモードの右の欄。周ごとにかかった時間と、違うパッドを叩いた回数
fn draw_wait_card(c: &Canvas, g: &mut Gfx, p: &Practice, now: f64) {
    let (x, y, w, _) = CARD;
    let laps = p.attempt_laps();
    let laps = if laps.is_empty() && p.waited() {
        // 叩き終えたら、終えた周を出したまま
        let first = p.done.last().map_or(0, |d| d.index);
        p.laps
            .iter()
            .filter(|l| l.attempt == first)
            .collect::<Vec<_>>()
    } else {
        laps.iter().collect()
    };
    put(
        c,
        g,
        way_label(Way::Wait),
        &bold(19.0, Color32::WHITE),
        x + 14.0,
        y + 10.0,
        Align::Left,
        w / 2.0,
        1.0,
    );
    let done = laps.iter().filter(|l| l.complete()).count();
    let n = p.step_laps();
    let (right, color) = if p.waited() {
        (t("DONE", "おしまい").to_owned(), OK_COLOR)
    } else {
        let left = count(n - done.min(n), "loop", "loops", "周");
        (tf!("{left} to go", "あと {left}"), CURRENT_COLOR)
    };
    put(
        c,
        g,
        &right,
        &bold(22.0, color),
        x + w - 14.0,
        y + 7.0,
        Align::Right,
        w / 2.0,
        1.0,
    );
    put(
        c,
        g,
        t(
            "The notes stop until you hit the right pad",
            "合うパッドを叩くまで譜面が止まります",
        ),
        &edged(13.0, GREY),
        x + 14.0,
        y + 44.0,
        Align::Left,
        w - 28.0,
        1.0,
    );
    // 周ごとの行。叩き終えた周は時間と違うパッドの回数、今の周は「いまここ」
    let playing = lap_in_attempt(p, now) - 1;
    let (rx, rw, rh) = (x + 14.0, w - 28.0, 40.0);
    for i in 0..n {
        let top = y + 74.0 + i as f32 * (rh + 8.0);
        let cell = (rx, top, rw, rh);
        let lap = laps.get(i);
        let current = !p.waited() && i == playing && lap.is_some_and(|l| !l.complete());
        if current {
            round_fill(c, cell, 5.0, CURRENT_COLOR.gamma_multiply(0.95));
        } else {
            round_fill(c, cell, 5.0, Color32::from_white_alpha(18));
            round_frame(c, cell, 5.0, Color32::from_white_alpha(70));
        }
        let ink = if current { INK } else { Color32::WHITE };
        let style = |px: f32, color: Color32| {
            if current {
                Style {
                    bold: true,
                    ..Style::plain(px, ink)
                }
            } else {
                bold(px, color)
            }
        };
        put_mid(
            c,
            g,
            &tf!("Loop {}", "{} 周目", i + 1),
            &style(15.0, ink),
            rx + 12.0,
            top + rh / 2.0,
            Align::Left,
            90.0,
        );
        let (mid, tail, tail_color) = match lap {
            _ if current => {
                // 叩いている周は、違うパッドを叩いたときだけ回数を出す
                let wrong = lap.map_or(0, |l| l.wrong);
                let tail = if wrong > 0 {
                    wrong_pads(wrong)
                } else {
                    String::new()
                };
                (t("NOW", "いまここ").to_owned(), tail, ink)
            }
            Some(l) if l.complete() => {
                let took = l.took_ms().map_or_else(|| "-".to_owned(), clock);
                let color = if l.wrong == 0 { OK_COLOR } else { SLIP_COLOR };
                (took, wrong_pads(l.wrong), color)
            }
            _ => ("-".to_owned(), String::new(), GREY),
        };
        put_mid(
            c,
            g,
            &mid,
            &style(17.0, Color32::WHITE),
            rx + 104.0,
            top + rh / 2.0,
            Align::Left,
            80.0,
        );
        put_mid(
            c,
            g,
            &tail,
            &style(14.0, tail_color),
            rx + rw - 12.0,
            top + rh / 2.0,
            Align::Right,
            rw - 200.0,
        );
    }
    // 前の周と比べる（2 周目からの励み）
    let finished: Vec<&&LapState> = laps.iter().filter(|l| l.complete()).collect();
    let note = match (finished.first(), finished.last()) {
        (Some(a), Some(b)) if finished.len() >= 2 => {
            wait_progress((a.took_ms(), a.wrong), (b.took_ms(), b.wrong))
        }
        _ => t(
            "No scoring. Just learn the order and the pads",
            "点は付けません。叩く順番と叩き分けを覚えましょう",
        )
        .to_owned(),
    };
    put(
        c,
        g,
        &note,
        &edged(13.0, Color32::WHITE),
        x + 14.0,
        y + 300.0,
        Align::Left,
        w - 28.0,
        1.0,
    );
}

/// 右の欄の下に出す、やり方の今の様子（段をのぼるだけなら None）
fn way_line(p: &Practice, now: f64) -> Option<(String, Color32)> {
    let o = &p.options;
    let name = way_label(o.way);
    let text = match o.way {
        // 「曲を通して」は普通の演奏と同じ画面で、練習の欄は出さない
        Way::Climb | Way::Through => return None,
        Way::Part => tf!(
            "{name}: {} (the rest plays itself)",
            "{name}：{}（ほかは自動）",
            part_label(o.part)
        ),
        Way::Demo => {
            let demo = p
                .current_lap(now)
                .and_then(|i| p.laps.get(i))
                .or(p.laps.first())
                .is_some_and(|l| l.demo);
            if demo {
                return Some((
                    tf!("{name}: watch and listen", "{name}：見て聞きましょう"),
                    DEMO_COLOR,
                ));
            }
            tf!("{name}: your turn", "{name}：自分で叩く番です")
        }
        Way::Build => {
            let (lengths, stage) = p.build_stage()?;
            let path: Vec<String> = lengths.iter().map(u32::to_string).collect();
            let path = path.join(" → ");
            tf!(
                "{name}: {} measures now ({path} measures)",
                "{name}：いま {} 小節（{path} 小節）",
                lengths[stage]
            )
        }
        Way::Break => {
            let state = if p.in_break(now) {
                t("music off now", "いま消えています")
            } else {
                t("off every other 2 measures", "2 小節ずつ消えます")
            };
            match p.break_offset() {
                Some((mean, n)) if n >= 4 => tf!(
                    "{name}: {state} · while off {:+.0} ms",
                    "{name}：{state}・消えている間のずれ {:+.0} ms",
                    mean
                ),
                _ => tf!("{name}: {state}", "{name}：{state}"),
            }
        }
        Way::Hide => {
            if p.peeked_at_ms
                .is_some_and(|at| (0.0..PEEK_NOTE_MS).contains(&(now - at)))
            {
                return Some((
                    tf!(
                        "Missed in a row: the next {PEEK_BARS} measures show the notes",
                        "続けてミスしたので、次の {PEEK_BARS} 小節は音符を出します"
                    ),
                    DEMO_COLOR,
                ));
            }
            let hidden = p
                .current_lap(now)
                .and_then(|i| p.laps.get(i))
                .is_some_and(|l| l.hidden);
            if hidden {
                tf!(
                    "{name}: {} hidden",
                    "{name}：{}を隠しています",
                    hide_help_name(o.hide)
                )
            } else {
                tf!(
                    "{name}: watch this loop and learn it",
                    "{name}：この周は見て覚えます"
                )
            }
        }
        Way::Tour | Way::Fills | Way::Seams => {
            tf!(
                "{name}: {}",
                "{name}：{}",
                section_label(p.current_section())
            )
        }
        Way::Wait => tf!(
            "{name}: the notes wait for the right pad",
            "{name}：合うパッドを叩くまで止まります"
        ),
    };
    Some((text, CURRENT_COLOR))
}

/// 段の絵。越えた段は緑に ✓、今の段（`current`）は橙に「いまここ」、いちばん上の段に旗
fn draw_stairs(
    c: &Canvas,
    g: &mut Gfx,
    p: &Practice,
    current: Option<u32>,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    let steps = p.stairs();
    let done = p.passed_speeds();
    let n = steps.len().max(1) as f32;
    let gap = 6.0;
    let sw = (w - gap * (n - 1.0)) / n;
    // いちばん低い段にも、中の数字が入る高さを残す
    let full = h - 30.0;
    let low = (full / n).max(18.0);
    let rise = (full - low) / (n - 1.0).max(1.0);
    let top_of = |i: usize| y + h - low - i as f32 * rise;
    let px = (sw * 0.2).clamp(11.0, 15.0);
    for (i, &s) in steps.iter().enumerate() {
        let bx = x + i as f32 * (sw + gap);
        let top = top_of(i);
        let cell = (bx, top, sw, y + h - top);
        let ink = if Some(s) == current {
            round_fill(
                c,
                (bx - 3.0, top - 3.0, sw + 6.0, y + h - top + 6.0),
                7.0,
                CURRENT_COLOR.gamma_multiply(0.35),
            );
            round_fill(c, cell, 5.0, CURRENT_COLOR.gamma_multiply(0.95));
            put_mid(
                c,
                g,
                t("NOW", "いまここ"),
                &edged(12.0, CURRENT_COLOR),
                bx + sw / 2.0,
                top - 13.0,
                Align::Center,
                sw + gap,
            );
            INK
        } else if done.contains(&s) {
            round_fill(c, cell, 5.0, OK_COLOR.gamma_multiply(0.7));
            Color32::WHITE
        } else {
            round_fill(c, cell, 5.0, Color32::from_white_alpha(18));
            round_frame(c, cell, 5.0, Color32::from_white_alpha(70));
            GREY
        };
        let style = if ink == INK {
            Style::plain(px, ink)
        } else {
            edged(px, ink)
        };
        // 越えた段の ✓ は、段が低くて下に入らないときは数字の横に
        let tall = y + h - top >= 44.0;
        let passed = done.contains(&s) && Some(s) != current;
        let label = if passed && !tall {
            format!("{s}% ✓")
        } else {
            format!("{s}%")
        };
        put_mid(
            c,
            g,
            &label,
            &style,
            bx + sw / 2.0,
            // 低い段は数字を段の真ん中に
            top + 14.0_f32.min((y + h - top) / 2.0 + 1.0),
            Align::Center,
            sw - 4.0,
        );
        if passed && tall {
            put_mid(
                c,
                g,
                "✓",
                &edged(px + 4.0, Color32::WHITE),
                bx + sw / 2.0,
                top + 36.0,
                Align::Center,
                sw,
            );
        }
    }
    // いちばん上の段（目標）に旗
    let goal = p.plan().goal();
    if let Some(i) = steps.iter().position(|&s| s == goal) {
        let bx = x + i as f32 * (sw + gap);
        let top = top_of(i);
        let fx = bx + sw - 12.0;
        let pnt = c.painter();
        pnt.line_segment(
            [c.pos(fx, top - 28.0), c.pos(fx, top)],
            Stroke::new(2.0 * c.scale(), Color32::WHITE),
        );
        pnt.add(egui::Shape::convex_polygon(
            vec![
                c.pos(fx, top - 28.0),
                c.pos(fx - 16.0, top - 22.0),
                c.pos(fx, top - 16.0),
            ],
            OK_COLOR,
            Stroke::NONE,
        ));
    }
}

// ---- レーンの真ん中の知らせ ----

/// 知らせを出す周と、その濃さ（0〜1）。まだ始まっていない最初の周に知らせがあり、それより前の周を
/// 叩き終えていて、その周の判定の音符が帯に届く前のあいだだけ
fn banner(p: &Practice, now: f64, px_per_ms: f32) -> Option<(&LapState, Cue, f32)> {
    let i = p.laps.iter().position(|l| l.plan.start_ms > now)?;
    let lap = &p.laps[i];
    let cue = lap.cue?;
    if !lap.plan.has_run_up() || p.laps[..i].iter().any(|l| !l.complete()) {
        return None;
    }
    let reach_ms = f64::from((JUDGE_LINE_Y - BANNER_Y) / px_per_ms.max(0.01));
    let hide_at = lap.plan.start_ms - reach_ms;
    let appear_at = match i.checked_sub(1) {
        Some(prev) => p.laps[prev]
            .settled_at_ms
            .unwrap_or(lap.plan.audio.at_ms)
            .min(lap.plan.audio.at_ms),
        None => lap.plan.audio.at_ms - 300.0,
    };
    if now >= hide_at || now < appear_at {
        return None;
    }
    let fade_in = ((now - appear_at) / BANNER_FADE_IN_MS).clamp(0.0, 1.0);
    let fade_out = ((hide_at - now) / BANNER_FADE_OUT_MS).clamp(0.0, 1.0);
    Some((lap, cue, fade_in.min(fade_out) as f32))
}

/// 知らせの帯（黒い地に、上下の色の線）
fn banner_frame(c: &Canvas, ln: Lanes, top: f32, h: f32, color: Color32, alpha: f32) {
    c.fill(
        LANES_X,
        top,
        ln.w,
        h,
        Color32::from_black_alpha(215).gamma_multiply(alpha),
    );
    c.fill(LANES_X, top, ln.w, 2.0, color.gamma_multiply(alpha));
    c.fill(
        LANES_X,
        top + h - 2.0,
        ln.w,
        2.0,
        color.gamma_multiply(alpha),
    );
}

/// 帯の中に 1 行（真ん中ぞろえ、上の端 `y`）
#[allow(clippy::too_many_arguments)]
fn line(c: &Canvas, g: &mut Gfx, ln: Lanes, text: &str, style: &Style, y: f32, alpha: f32) {
    put(
        c,
        g,
        text,
        style,
        ln.cx(),
        y,
        Align::Center,
        ln.w - 24.0,
        alpha,
    );
}

/// 拍の名前（「62 小節目の 3 拍目（HT）」）
fn beat_name(b: BeatSlot, lanes: &[dtx::DrumLane]) -> String {
    let lanes: Vec<&str> = lanes.iter().map(|l| l.name()).collect();
    if lanes.is_empty() {
        tf!(
            "measure {}, beat {}",
            "{} 小節目の {} 拍目",
            b.measure,
            b.beat + 1
        )
    } else {
        tf!(
            "measure {}, beat {} ({})",
            "{} 小節目の {} 拍目（{}）",
            b.measure,
            b.beat + 1,
            lanes.join(t("/", "・"))
        )
    }
}

/// 「あと 2 段」
fn steps_left(n: usize) -> String {
    let n = count(n, "step", "steps", "段");
    tf!("{n} to go", "あと {n}")
}

/// 「2 回」（英語は once・twice）
fn times(n: u32) -> String {
    match n {
        1 => t("once", "1 回").to_owned(),
        2 => t("twice", "2 回").to_owned(),
        n => tf!("{n} times", "{n} 回"),
    }
}

/// 段の始めと、手で速度を変えた周の助走で、レーンの真ん中に知らせる
fn draw_banner(
    c: &Canvas,
    g: &mut Gfx,
    ln: Lanes,
    p: &Practice,
    now: f64,
    px_per_ms: f32,
    reverse: bool,
) {
    let Some((lap, cue, alpha)) = banner(p, now, px_per_ms) else {
        return;
    };
    let top = banner_top(BANNER_H, reverse);
    let speed = speed_percent(lap.plan.speed);
    let last = p.done.last();
    match cue {
        Cue::Start => {
            banner_frame(c, ln, top, BANNER_H, CURRENT_COLOR, alpha);
            line(
                c,
                g,
                ln,
                t("START", "スタート"),
                &bold(34.0, CURRENT_COLOR),
                top + 30.0,
                alpha,
            );
            let s = format!("{speed}%");
            let w = score_digits_width(g, &s, 0.9);
            score_digits(c, g, &s, ln.cx() - w / 2.0, top + 84.0, 0.9, alpha);
            let rule = match p.options.way {
                Way::Climb => tf!(
                    "{} loops per step. {}",
                    "1 段 {} 周。{}",
                    p.step_laps(),
                    pass_line(p.options.rule)
                ),
                w => match start_line(p) {
                    Some(l) => format!("{}：{l}", way_label(w)),
                    None => way_label(w).to_owned(),
                },
            };
            line(
                c,
                g,
                ln,
                &rule,
                &edged(16.0, Color32::WHITE),
                top + 160.0,
                alpha,
            );
            // ドラムだけで止める方法（キーボードなら Esc）。待ちモードは止まって待つので、待った時間で
            let stop = if p.options.way == Way::Wait {
                tf!(
                    "To stop, just stop playing (pauses after {} seconds)",
                    "止めるときは、叩くのをやめる（{} 秒で一時停止）",
                    crate::game::WAIT_REST_S
                )
            } else {
                t(
                    "To stop, just stop playing (pauses after one loop)",
                    "止めるときは、叩くのをやめる（1 周で一時停止）",
                )
                .to_owned()
            };
            line(c, g, ln, &stop, &edged(14.0, GREY), top + 190.0, alpha);
        }
        Cue::Step { next, from } => match next {
            Next::Up(to) => {
                banner_frame(c, ln, top, BANNER_H, OK_COLOR, alpha);
                line(c, g, ln, "OK!", &bold(64.0, OK_COLOR), top + 22.0, alpha);
                line(
                    c,
                    g,
                    ln,
                    &tf!("Next: {to}%", "次は {to}%"),
                    &bold(34.0, Color32::WHITE),
                    top + 112.0,
                    alpha,
                );
                let sub = match last {
                    Some(r) if r.missed == 0 => t("No misses", "ノーミス").to_owned(),
                    Some(r) if r.missed == 1 => t(
                        "1 miss (no beat missed twice)",
                        "ミス 1 回（同じ拍ではない）",
                    )
                    .to_owned(),
                    Some(r) => tf!(
                        "{} misses (no beat missed twice)",
                        "ミス {} 回（同じ拍ではない）",
                        r.missed
                    ),
                    None => String::new(),
                };
                line(c, g, ln, &sub, &edged(16.0, GREY), top + 172.0, alpha);
            }
            Next::Again | Next::Down(_) => {
                let (head, color) = match next {
                    Next::Down(to) => (tf!("Down to {to}%", "{to}% に下げます"), DOWN_COLOR),
                    _ => (tf!("Again at {from}%", "もう一度 {from}%"), SLIP_COLOR),
                };
                banner_frame(c, ln, top, BANNER_H, color, alpha);
                line(c, g, ln, &head, &bold(38.0, color), top + 12.0, alpha);
                let weak = last.map(|r| r.weak()).unwrap_or_default();
                if let (Some(&(b, spot)), Some(last)) = (weak.first(), last) {
                    let more = if weak.len() > 1 {
                        tf!(" and {} more", "ほか {} か所", weak.len() - 1)
                    } else {
                        String::new()
                    };
                    let beat = beat_name(b, &spot.lanes);
                    let n = times(spot.laps);
                    let text = tf!("Missed {n} at {beat}{more}", "{beat}{more}で {n}ミス");
                    line(
                        c,
                        g,
                        ln,
                        &text,
                        &edged(17.0, Color32::WHITE),
                        top + 58.0,
                        alpha,
                    );
                    // その小節の譜面の絵。重なった拍を赤く塗り、落とした音に印
                    let pw = (ln.w - 80.0).min(420.0);
                    p.picture.draw(
                        c,
                        g,
                        (ln.cx() - pw / 2.0, top + 84.0, pw, 82.0),
                        Section::new(b.measure, b.measure),
                        &p.marks_of_attempt(last.index),
                        Look {
                            numbers: false,
                            counts: false,
                            beat: Some((b.measure, b.beat)),
                            weak_times: p.options.rule.weak_times(),
                            alpha,
                            ..Look::default()
                        },
                    );
                }
                let note = match next {
                    Next::Down(_) => tf!(
                        "Two retries in a row at {from}%",
                        "{from}% で、もう一度が 2 回続いたので"
                    ),
                    _ => tf!(
                        "This beat flashes red for the next {} loops",
                        "次の {} 周は、この拍が赤く光ります",
                        p.step_laps()
                    ),
                };
                line(c, g, ln, &note, &edged(15.0, GREY), top + 174.0, alpha);
                // あと 1 回で下げるときは、先に言っておく
                let down = from.checked_sub(STEP_SPEED).filter(|&d| d >= SPEED_MIN);
                if next == Next::Again
                    && p.again_in_row() + 1 >= engine::practice::DOWN_AFTER
                    && matches!(p.plan(), engine::practice::SpeedPlan::Ladder { .. })
                    && let Some(d) = down
                {
                    line(
                        c,
                        g,
                        ln,
                        &tf!(
                            "Two retries in a row will drop it to {d}%",
                            "もう一度が 2 回続いたら、{d}% に下げます"
                        ),
                        &edged(13.0, DIM),
                        top + 200.0,
                        alpha,
                    );
                }
            }
            Next::Clear => {}
        },
        Cue::Grow { from, to } => {
            banner_frame(c, ln, top, BANNER_H, OK_COLOR, alpha);
            line(c, g, ln, "OK!", &bold(64.0, OK_COLOR), top + 22.0, alpha);
            line(
                c,
                g,
                ln,
                &tf!("Next: {from} → {to} measures", "次は {from} → {to} 小節"),
                &bold(34.0, Color32::WHITE),
                top + 112.0,
                alpha,
            );
            line(
                c,
                g,
                ln,
                &tf!(
                    "{} at the same speed ({speed}%)",
                    "{} を同じ速度（{speed}%）で",
                    section_label(lap.section)
                ),
                &edged(16.0, GREY),
                top + 172.0,
                alpha,
            );
        }
        Cue::Stop { index } => {
            let n = p.stops().len();
            banner_frame(c, ln, top, BANNER_H, CURRENT_COLOR, alpha);
            line(
                c,
                g,
                ln,
                &tf!("Next: spot {} of {n}", "次の所 {} / {n}", index + 1),
                &bold(30.0, CURRENT_COLOR),
                top + 18.0,
                alpha,
            );
            line(
                c,
                g,
                ln,
                &section_label(lap.section),
                &bold(34.0, Color32::WHITE),
                top + 66.0,
                alpha,
            );
            // さっきの所の出来
            if let Some(m) = last.and_then(Mark::of) {
                line(
                    c,
                    g,
                    ln,
                    &tf!(
                        "Last spot: {} {}",
                        "さっきの所：{} {}",
                        m.symbol(),
                        mark_label(m)
                    ),
                    &edged(18.0, mark_color(m)),
                    top + 130.0,
                    alpha,
                );
            }
            line(
                c,
                g,
                ln,
                &tf!(
                    "{TOUR_LAPS} loops at {speed}%",
                    "{speed}% で {TOUR_LAPS} 周"
                ),
                &edged(15.0, GREY),
                top + 170.0,
                alpha,
            );
        }
        Cue::Manual { from } => {
            banner_frame(c, ln, top, BANNER_H, Color32::WHITE, alpha);
            line(
                c,
                g,
                ln,
                t("Speed Changed", "速度を変えました"),
                &bold(30.0, Color32::WHITE),
                top + 26.0,
                alpha,
            );
            let text = format!("{from}% → {speed}%");
            line(
                c,
                g,
                ln,
                &text,
                &bold(34.0, CURRENT_COLOR),
                top + 84.0,
                alpha,
            );
            line(
                c,
                g,
                ln,
                t(
                    "This step starts over from loop 1",
                    "この段は 1 周目から数え直します",
                ),
                &edged(16.0, GREY),
                top + 150.0,
                alpha,
            );
        }
    }
}

/// 始めの知らせに出す、やり方のひとこと
fn start_line(p: &Practice) -> Option<String> {
    let o = &p.options;
    Some(match o.way {
        Way::Climb | Way::Through => return None,
        Way::Part => tf!(
            "{}. The rest plays itself",
            "{}。ほかは自動で鳴ります",
            part_label(o.part)
        ),
        Way::Demo => t(
            "Watch the first loop, then play the next",
            "1 周目は見て聞き、2 周目に叩きます",
        )
        .to_owned(),
        Way::Build => tf!(
            "Starting with {}",
            "{} から始めます",
            section_label(p.current_section())
        ),
        Way::Break => t(
            "The music drops out every other 2 measures",
            "曲の音が 2 小節ずつ消えます",
        )
        .to_owned(),
        Way::Hide => tf!(
            "Learn it on loop 1. From loop 2, {} are hidden",
            "1 周目で覚え、2 周目から{}を隠します",
            hide_help_name(o.hide)
        ),
        Way::Tour | Way::Fills | Way::Seams => {
            let n = count(p.stops().len(), "spot", "spots", "か所");
            tf!(
                "{n}, {TOUR_LAPS} loops each",
                "{n}を {TOUR_LAPS} 周ずつめぐります"
            )
        }
        Way::Wait => tf!(
            "The notes wait for the right pad. {WAIT_LAPS} loops",
            "合うパッドを叩くまで止まります。{WAIT_LAPS} 周"
        ),
    })
}

/// 目標の段を越えたら、結果の画面へ進むまでレーンの真ん中に「クリア！」
fn draw_clear(c: &Canvas, g: &mut Gfx, ln: Lanes, p: &Practice, now: f64, reverse: bool) {
    let Some(at) = p.cleared_at_ms else {
        return;
    };
    let since = now - at;
    if !(0.0..CLEAR_HOLD_MS + 500.0).contains(&since) {
        return;
    }
    let alpha = (since / BANNER_FADE_IN_MS).clamp(0.0, 1.0) as f32;
    let h = 260.0;
    let top = banner_top(h, reverse);
    banner_frame(c, ln, top, h, OK_COLOR, alpha);
    let (sx, sy, bw, bh) = BADGE;
    let mut y = top + 14.0;
    if let Some(t) = g.skin.tex("Graphics/7_Excellent.png") {
        c.draw_opt(
            &t,
            ln.cx() - bw * BADGE_SCALE / 2.0,
            y,
            Opt {
                src: Some(src(sx, sy, bw, bh)),
                sx: BADGE_SCALE,
                sy: BADGE_SCALE,
                alpha,
                ..Default::default()
            },
        );
        y += bh * BADGE_SCALE;
    }
    line(
        c,
        g,
        ln,
        t("CLEAR!", "クリア！"),
        &bold(48.0, OK_COLOR),
        y + 4.0,
        alpha,
    );
    let goal = p.done.last().map_or(p.plan().goal(), |r| r.speed);
    line(
        c,
        g,
        ln,
        &tf!(
            "{} loops at {goal}% with no beat missed twice",
            "{goal}% の {} 周を、同じ拍のミスなしで",
            p.step_laps()
        ),
        &edged(16.0, Color32::WHITE),
        y + 70.0,
        alpha,
    );
    line(
        c,
        g,
        ln,
        t("Results coming up…", "まもなく結果へ"),
        &edged(13.0, GREY),
        y + 98.0,
        alpha,
    );
}

/// 時間の区切りを過ぎて終えたら、結果の画面へ進むまでレーンの真ん中に「時間です」
fn draw_time_up(c: &Canvas, g: &mut Gfx, ln: Lanes, p: &Practice, now: f64, reverse: bool) {
    let Some(at) = p.timed_out_at_ms else {
        return;
    };
    let since = now - at;
    if !(0.0..TIME_UP_HOLD_MS + 500.0).contains(&since) {
        return;
    }
    let alpha = (since / BANNER_FADE_IN_MS).clamp(0.0, 1.0) as f32;
    let h = 150.0;
    let top = banner_top(h, reverse);
    banner_frame(c, ln, top, h, CURRENT_COLOR, alpha);
    line(
        c,
        g,
        ln,
        t("TIME'S UP", "時間です"),
        &bold(44.0, CURRENT_COLOR),
        top + 22.0,
        alpha,
    );
    line(
        c,
        g,
        ln,
        t("Results coming up…", "まもなく結果へ"),
        &edged(14.0, GREY),
        top + 96.0,
        alpha,
    );
}

/// めぐり終えたら、結果の画面へ進むまでレーンの真ん中に「ひと回りしました」と所ごとの出来
fn draw_toured(c: &Canvas, g: &mut Gfx, ln: Lanes, p: &Practice, now: f64, reverse: bool) {
    let Some(at) = p.toured_at_ms else {
        return;
    };
    let since = now - at;
    if !(0.0..CLEAR_HOLD_MS + 500.0).contains(&since) {
        return;
    }
    let alpha = (since / BANNER_FADE_IN_MS).clamp(0.0, 1.0) as f32;
    let h = 200.0;
    let top = banner_top(h, reverse);
    banner_frame(c, ln, top, h, OK_COLOR, alpha);
    line(
        c,
        g,
        ln,
        t("TOUR COMPLETE!", "ひと回りしました！"),
        &bold(40.0, OK_COLOR),
        top + 18.0,
        alpha,
    );
    // 所ごとの出来を並べる
    let marks = p.stop_marks();
    let pitch = 48.0;
    let x0 = ln.cx() - pitch * (marks.len() as f32 - 1.0) / 2.0;
    for (i, m) in marks.iter().enumerate() {
        let (sym, color) = match m {
            Some(m) => (m.symbol(), mark_color(*m)),
            None => ("-", GREY),
        };
        let style = bold(34.0, color);
        let h = g.texts.get(sym, &style).map_or(0.0, |t| t.h);
        put(
            c,
            g,
            sym,
            &style,
            x0 + i as f32 * pitch,
            top + 100.0 - h / 2.0,
            Align::Center,
            pitch,
            alpha,
        );
    }
    line(
        c,
        g,
        ln,
        t("Results coming up…", "まもなく結果へ"),
        &edged(13.0, GREY),
        top + 150.0,
        alpha,
    );
}

/// 待ちモードの周を叩き終えたら、結果の画面へ進むまでレーンの真ん中に「おつかれさま」と周ごとの時間
fn draw_waited(c: &Canvas, g: &mut Gfx, ln: Lanes, p: &Practice, now: f64, reverse: bool) {
    let Some(at) = p.waited_at_ms else {
        return;
    };
    let since = now - at;
    if !(0.0..CLEAR_HOLD_MS + 500.0).contains(&since) {
        return;
    }
    let alpha = (since / BANNER_FADE_IN_MS).clamp(0.0, 1.0) as f32;
    let h = 200.0;
    let top = banner_top(h, reverse);
    banner_frame(c, ln, top, h, OK_COLOR, alpha);
    let laps: Vec<&LapState> = p
        .laps
        .iter()
        .filter(|l| l.complete() && !l.notes.is_empty())
        .collect();
    line(
        c,
        g,
        ln,
        &tf!("{} LOOPS DONE!", "{} 周叩けました！", laps.len()),
        &bold(40.0, OK_COLOR),
        top + 18.0,
        alpha,
    );
    // 周ごとの時間を「0:42 → 0:31 → 0:25」と並べる
    let times: Vec<String> = laps
        .iter()
        .map(|l| l.took_ms().map_or_else(|| "-".to_owned(), clock))
        .collect();
    line(
        c,
        g,
        ln,
        &times.join("  →  "),
        &bold(26.0, Color32::WHITE),
        top + 82.0,
        alpha,
    );
    if let (Some(a), Some(b)) = (laps.first(), laps.last()) {
        line(
            c,
            g,
            ln,
            &wait_progress((a.took_ms(), a.wrong), (b.took_ms(), b.wrong)),
            &edged(15.0, Color32::WHITE),
            top + 122.0,
            alpha,
        );
    }
    line(
        c,
        g,
        ln,
        t("Results coming up…", "まもなく結果へ"),
        &edged(13.0, GREY),
        top + 160.0,
        alpha,
    );
}

// ---- 進み具合のバー ----

/// 進み具合のバーの上の y（曲の時刻 → 下が曲の頭）
fn bar_y(song_ms: f64, last_chip_ms: f64) -> f32 {
    let r = (song_ms / last_chip_ms).clamp(0.0, 1.0) as f32;
    BAR_Y + BAR_H * (1.0 - r)
}

/// 進み具合のバーに、曲の中の区間と、今叩いている位置
fn draw_progress(c: &Canvas, p: &Practice, now: f64, last_chip_ms: f64, wide: f32) {
    let bar_x = BAR_X + wide;
    if last_chip_ms <= 0.0 {
        return;
    }
    let t = p.times();
    let top = bar_y(t.end_ms, last_chip_ms);
    let bottom = bar_y(t.start_ms, last_chip_ms);
    let h = (bottom - top).max(3.0);
    c.fill(bar_x, top, BAR_W, h, SECTION_COLOR.gamma_multiply(0.35));
    c.frame(bar_x, top, BAR_W, h, SECTION_COLOR);
    // 今の周の、区間の頭から叩いたところまで
    let Some(i) = p.current_lap(now) else {
        return;
    };
    let song = p.laps[i].plan.song_ms(now).clamp(t.start_ms, t.end_ms);
    let at = bar_y(song, last_chip_ms);
    if bottom > at {
        c.fill(bar_x, at, BAR_W, bottom - at, Color32::from_white_alpha(70));
    }
    c.fill(bar_x - 3.0, at - 1.0, BAR_W + 6.0, 2.0, Color32::WHITE);
}

// ---- 助走のカウント ----

/// 助走のカウント（鳴ったクリックの数。周の中は None）
fn count_in(p: &Practice, now: f64) -> Option<(usize, f64)> {
    let lap = p.laps.iter().find(|l| l.in_run_up(now))?;
    let n = lap.plan.clicks.iter().filter(|&&c| c <= now).count();
    let since = lap.plan.clicks.get(n.checked_sub(1)?).map(|&c| now - c)?;
    Some((n, since))
}

/// 助走のカウントを大きく。クリックが鳴るたびに大きく出て縮む
fn draw_count_in(c: &Canvas, g: &mut Gfx, ln: Lanes, p: &Practice, now: f64, reverse: bool) {
    let Some((n, since)) = count_in(p, now) else {
        return;
    };
    let cy = if reverse { 720.0 - COUNT_Y } else { COUNT_Y };
    let k = (since / COUNT_POP_MS).clamp(0.0, 1.0) as f32;
    let scale = 1.0 + 0.4 * (1.0 - k);
    let d = n.min(9) as u32;
    match g.skin.tex("Graphics/ScreenPlayDrums combo.png") {
        Some(t) => {
            // 1 文字 120×160、5 文字ずつ 2 段（上流のコンボの数字と同じ切り出し）
            let (w, h) = (120.0, 160.0);
            c.draw_opt(
                &t,
                ln.cx() - w * scale / 2.0,
                cy - h * scale / 2.0,
                Opt {
                    src: Some(src((d % 5) as f32 * w, (d / 5) as f32 * h, w, h)),
                    sx: scale,
                    sy: scale,
                    alpha: 0.6 + 0.4 * (1.0 - k),
                    ..Default::default()
                },
            );
        }
        None => {
            let style = Style::edged(96.0, Color32::WHITE, Color32::BLACK, 4.0);
            if let Some(t) = g.texts.get(&d.to_string(), &style) {
                t.draw(c, ln.cx() - t.w / 2.0, cy - t.h / 2.0, 1.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_puts_the_banner_on_the_other_side() {
        assert_eq!(banner_top(BANNER_H, false), BANNER_Y);
        // 下から上へ流すときは、下の端から同じだけ離す
        assert_eq!(banner_top(BANNER_H, true) + BANNER_H, 720.0 - BANNER_Y);
    }

    #[test]
    fn the_bar_runs_from_the_bottom() {
        assert_eq!(bar_y(0.0, 1000.0), BAR_Y + BAR_H);
        assert_eq!(bar_y(1000.0, 1000.0), BAR_Y);
        assert_eq!(bar_y(500.0, 1000.0), BAR_Y + BAR_H / 2.0);
        // 曲の外ははみ出さない
        assert_eq!(bar_y(-10.0, 1000.0), BAR_Y + BAR_H);
        assert_eq!(bar_y(2000.0, 1000.0), BAR_Y);
    }
}
