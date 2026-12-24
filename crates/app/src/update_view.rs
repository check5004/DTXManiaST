//! 更新のようすを画面に出す部品（見本の案 A、2026-11-22）。
//! - 落としている間の、画面の隅の小さな印（回る輪と %）
//! - 「再起動して入れ替える」を選んだあとの「更新しています」の板
//! - 更新して起動し直したときの「v… になりました」の知らせ
//!
//! タイトルのメニューの下に足す「更新」の行は `title_view` が描く。

use std::f32::consts::TAU;
use std::time::Instant;

use egui::Color32;
use egui::epaint::{PathShape, PathStroke};
use i18n::{t, tf};

use crate::gfx::{Canvas, Gfx};
use crate::settings_ui as ui;
use crate::version;

/// 落としているときの印などの橙（見本の `--accent`）
pub const ACCENT: Color32 = Color32::from_rgb(255, 156, 46);
/// 更新のあとの知らせの緑（見本の `--ok`）
const OK: Color32 = Color32::from_rgb(79, 212, 111);
/// 小さな板の地と縁
const CHIP_BG: Color32 = Color32::from_rgba_premultiplied(8, 6, 14, 199);
const CHIP_LINE: Color32 = Color32::from_rgba_premultiplied(46, 46, 46, 46);
const SUB: Color32 = Color32::from_rgb(201, 195, 220);

/// 隅の印を置く所
#[derive(Debug, Clone, Copy)]
pub enum Corner {
    /// 左上を (x, y) に
    TopLeft(f32, f32),
    /// 右上を (x, y) に
    TopRight(f32, f32),
    /// 右下を (x, y) に
    BottomRight(f32, f32),
}

/// 回る輪（薄い輪の上を、橙の 4 分の 1 が回る）
pub fn spinner(c: &Canvas, cx: f32, cy: f32, r: f32, since: Instant) {
    let s = c.scale();
    c.painter().circle_stroke(
        c.pos(cx, cy),
        r * s,
        egui::Stroke::new(2.0 * s, Color32::from_white_alpha(64)),
    );
    let start = since.elapsed().as_secs_f32() * TAU;
    let pts = (0..=12)
        .map(|i| {
            let a = start + i as f32 / 12.0 * TAU / 4.0;
            c.pos(cx + r * a.cos(), cy + r * a.sin())
        })
        .collect();
    c.painter()
        .add(PathShape::line(pts, PathStroke::new(2.0 * s, ACCENT)));
}

/// 隅の小さな印。`progress`（0〜1）があれば回る輪と下の細い棒も出す
pub fn chip(
    c: &Canvas,
    g: &mut Gfx,
    text: &str,
    progress: Option<f32>,
    corner: Corner,
    since: Instant,
) {
    let style = ui::bold(14.0, Color32::WHITE);
    let tw = ui::text_width(g, text, &style);
    let ring = if progress.is_some() { 22.0 } else { 0.0 };
    let (w, h) = (20.0 + ring + tw, 28.0);
    let (x, y) = match corner {
        Corner::TopLeft(x, y) => (x, y),
        Corner::TopRight(r, y) => (r - w, y),
        Corner::BottomRight(r, b) => (r - w, b - h),
    };
    ui::round_fill(c, x, y, w, h, 4.0, CHIP_BG);
    ui::round_frame(c, x, y, w, h, 4.0, 1.0, CHIP_LINE);
    if let Some(p) = progress {
        spinner(c, x + 17.0, y + 13.0, 6.0, since);
        let (bx, bw) = (x + 10.0, w - 20.0);
        c.fill(bx, y + h - 5.0, bw, 2.0, Color32::from_white_alpha(38));
        c.fill(bx, y + h - 5.0, bw * p.clamp(0.0, 1.0), 2.0, ACCENT);
    }
    ui::text(c, g, text, x + 10.0 + ring, y + 4.0, &style, tw);
}

/// 「再起動して入れ替える」を選んだあと、閉じるまで出す板
pub fn applying(c: &Canvas, g: &mut Gfx, from: &str, to: &str, since: Instant) {
    c.cover(Color32::from_rgba_premultiplied(3, 3, 9, 219));
    let (x, y, w, h) = (360.0, 260.0, 560.0, 200.0);
    ui::pick_panel(c, x, y, w, h);
    let (tx, tw) = (x + 32.0, w - 64.0);
    // 前のバージョンに戻すとき（設定の「前のバージョンに戻す」）
    let back = crate::update::numbers(to) < crate::update::numbers(from);
    ui::text(
        c,
        g,
        if back {
            t("Rolling Back", "前のバージョンに戻しています")
        } else {
            t("Updating", "アップデート中")
        },
        tx,
        y + 24.0,
        &ui::bold(30.0, Color32::WHITE),
        tw,
    );
    ui::text(
        c,
        g,
        &format!("v{} → v{}", version::label(from), version::label(to)),
        tx,
        y + 68.0,
        &ui::bold(22.0, ACCENT),
        tw,
    );
    let note = if back {
        tf!(
            "The game will close, then start {to} in a few seconds.",
            "いったん終了します。\n数秒後に {to} が自動で起動します。"
        )
    } else {
        t(
            "The game will close to install the update, then start the new version in a few seconds.",
            "アップデートのためにいったん終了します。\n数秒後に新しいバージョンが自動で起動します。",
        )
        .to_owned()
    };
    ui::paragraph(
        c,
        g,
        &note,
        tx,
        y + 106.0,
        tw,
        26.0,
        y + h - 30.0,
        &ui::plain(16.0, ui::DIM),
    );
    // 左から右へ流れる棒（どれだけ進んだかは分からないので、動いていることだけを見せる）
    let (by, bh) = (y + h - 24.0, 6.0);
    ui::round_fill(c, tx, by, tw, bh, 3.0, Color32::from_white_alpha(31));
    let t = (since.elapsed().as_secs_f32() / 1.4).fract();
    let seg = tw * 0.3;
    let left = (tx - seg + t * (tw + seg)).max(tx);
    let right = (tx - seg + t * (tw + seg) + seg).min(tx + tw);
    if right > left {
        ui::round_fill(c, left, by, right - left, bh, 3.0, ACCENT);
    }
}

/// 左下の知らせの左と、右の端の上限（タイトルの「更新」の行にかからない）
const NOTICE_X: f32 = 16.0;
const NOTICE_RIGHT: f32 = 455.0;
/// 知らせどうしの間
const NOTICE_GAP: f32 = 8.0;
/// 左下の知らせの下の端（操作の案内の帯の上）
pub const NOTICE_BOTTOM: f32 = ui::LEGEND_Y - 12.0;

/// 更新して起動し直したときの知らせ（左下）。`previous` は前の版（分からなければ空）。
/// `bottom` を下の端にして描き、その上に次の知らせを置くときの下の端を返す
pub fn updated(
    c: &Canvas,
    g: &mut Gfx,
    current: &str,
    previous: &str,
    alpha: f32,
    bottom: f32,
) -> f32 {
    let current = version::label(current);
    let main = tf!("Updated to v{current}", "v{current} になりました");
    let previous = version::label(previous);
    let sub =
        (!previous.is_empty()).then(|| tf!("from v{previous}", "前のバージョンは v{previous}"));
    notice(c, g, &main, sub.as_deref(), OK, alpha, bottom)
}

/// ほかの DTXMania を見つけたときの知らせ（[`updated`] と同じく積む）
pub fn found(c: &Canvas, g: &mut Gfx, title: &str, bottom: f32) -> f32 {
    let main = tf!("Found {title}", "{title} が見つかりました");
    let sub = t(
        "Import its pad mapping and settings from Settings > General",
        "パッドの割り当てや設定は、設定の「全般」から引き継げます",
    );
    notice(c, g, &main, Some(sub), ACCENT, 1.0, bottom)
}

/// 左下の知らせ 1 つ。1 行に収まらなければ、添える文を 2 行目に置く
fn notice(
    c: &Canvas,
    g: &mut Gfx,
    main: &str,
    sub: Option<&str>,
    bar: Color32,
    alpha: f32,
    bottom: f32,
) -> f32 {
    if alpha <= 0.0 {
        return bottom;
    }
    let a = |col: Color32| col.gamma_multiply(alpha);
    let main_style = ui::bold(17.0, Color32::WHITE);
    let sub_style = ui::plain(14.0, SUB);
    let mw = ui::text_width(g, main, &main_style);
    let sw = sub.map_or(0.0, |s| ui::text_width(g, s, &sub_style));
    let (pad, gap) = (18.0 + 14.0, if sub.is_some() { 10.0 } else { 0.0 });
    let one_line = NOTICE_X + pad + mw + gap + sw <= NOTICE_RIGHT;
    let (w, h) = if one_line {
        (pad + mw + gap + sw, 38.0)
    } else {
        ((pad + mw.max(sw)).min(NOTICE_RIGHT - NOTICE_X), 60.0)
    };
    let (x, y) = (NOTICE_X, bottom - h);
    ui::round_fill(c, x, y, w, h, 4.0, a(CHIP_BG));
    ui::round_frame(c, x, y, w, h, 4.0, 1.0, a(CHIP_LINE));
    c.fill(x, y, 4.0, h, a(bar));
    if let Some(t) = g.texts.get(main, &main_style) {
        t.draw(c, x + 18.0, y + 8.0, 1.0, alpha);
    }
    if let Some(s) = sub
        && let Some(t) = g.texts.get(s, &sub_style)
    {
        let (sx, sy) = if one_line {
            (x + 18.0 + mw + gap, y + 11.0)
        } else {
            (x + 18.0, y + 33.0)
        };
        t.draw(c, sx, sy, fit(sw, w - pad), alpha);
    }
    y - NOTICE_GAP
}

/// 幅 `w` の文字を `max` に収める倍率
fn fit(w: f32, max: f32) -> f32 {
    if w > max { max / w } else { 1.0 }
}
