//! タイトルの画面（上流 `CStageTitle`）と、終わるときの画面（上流 `CStageEnd`）。
//! スキンの 2_ の画像で、背景とロゴとメニュー（GAME START / CONFIGURATION / EXIT と、このアプリで足した Drills）を出す。
//! メニューの板（2_menu_plate.png）は行の数に合わせて真ん中を縦に伸ばし、下の端をそろえて上へ広げる。
//! 入るときは白からフェードし、決めたら App がシャッター（`shutter`）を閉じて次の画面へ移る（NX v2.0）。
//! 曲を探しているあいだは左上に「曲を探しています」の画像を明滅させる（上流 `CActEnumSongs`）。
//! 新しい版があるときだけ、メニューの下に「更新」の行を足す（このアプリだけ。見本の案 A、2026-11-22）。
//! 落としている間は左上の版の下に進み具合を出し、更新して起動し直したら左下に知らせ、同じ行から変更点を読める。
//! 画面の下には、設定の画面と同じ操作の案内の帯（どのパッドとキーで何ができるか）を出す（2026-11-22 ユーザー依頼）。

use std::f64::consts::PI;
use std::time::{Duration, Instant};

use egui::Color32;
use i18n::{t, tf};

use crate::gfx::{Canvas, Gfx, Opt, Press, src};
use crate::settings_ui::{self as ui, Pad};
use crate::text::Style;
use crate::update::Status;
use crate::update_view::{self, Corner};
use crate::version;

/// メニューの 1 行の高さと幅、左（上流 `MENU_H` など）
const MENU_H: f32 = 39.0;
const MENU_W: f32 = 227.0;
const MENU_X: f32 = 506.0;

/// メニューの板の左と下の端（行が増えたら上へ伸ばす。3 行のときは上流と同じく行が y 513 から）、
/// 板の上と下の、行の外の高さ
const PLATE_X: f32 = 458.0;
const PLATE_BOTTOM: f32 = 648.0;
const PLATE_TOP_PAD: f32 = 19.0;
const PLATE_BOTTOM_PAD: f32 = 18.0;
/// 板の絵の上と下の、伸ばさない高さ（釘とスプレーの縁）
const PLATE_CAP: f32 = 52.0;

/// メニューの 1 行目の上の端
const MENU_Y: f32 = PLATE_BOTTOM - PLATE_BOTTOM_PAD - TitleItem::MENU.len() as f32 * MENU_H;

/// 白いフェードの長さ（上流 `CActFIFOWhite`：0〜100 を 5 ミリ秒ずつ）
const FADE: Duration = Duration::from_millis(500);

/// 「更新」の行（メニューの板の下に足す。見本の案 A）の左上と大きさ。
/// メニューの板（下の端が 640 ほど）と、画面の下の案内の帯（690 から）のあいだに、上下を少し空けて置く
const UPDATE_X: f32 = 471.0;
const UPDATE_Y: f32 = 645.0;
const UPDATE_W: f32 = 300.0;
const UPDATE_H: f32 = 40.0;
/// 「更新」の行の文字の大きさ。収まらないときは一番小さくてここまで
const LABEL_PX: f32 = 22.0;
const LABEL_MIN_PX: f32 = 16.0;
// 「更新」の行は画面の下の案内の帯にかからない
const _: () = assert!(UPDATE_Y + UPDATE_H < ui::LEGEND_Y);

/// 更新のあとの知らせを出しておく時間（秒）と、消えていく時間
const UPDATED_FOR: f32 = 10.0;
const UPDATED_FADE: f32 = 0.6;

/// 終わるときの画面を出しておく一番短い時間（上流 `CStageEnd`：1 秒、かつ音が鳴り終わるまで）
const END_MIN: Duration = Duration::from_millis(1000);

/// メニューの項目
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleItem {
    GameStart,
    /// 基礎練習（このアプリで足した行）
    Drills,
    Config,
    Exit,
    /// 新しい版があるときだけ出る行（落とす、入れ替える）
    Update,
    /// 更新して起動し直したときだけ、「更新」の行の所に出る行（変更点を読む）
    News,
}

impl TitleItem {
    /// 板に並べる行（上から）。「更新」の行は板の下に別に出す
    const MENU: [TitleItem; 4] = [
        TitleItem::GameStart,
        TitleItem::Drills,
        TitleItem::Config,
        TitleItem::Exit,
    ];

    /// 2_menu.png の段（0 Start、1 Options（描かない）、2 Config、3 Quit、4 カーソル、5 光、6 Drills、
    /// 7 Records（使わない。上達の記録は選曲の簡易設定から開く）
    fn sprite_row(self) -> Option<usize> {
        match self {
            TitleItem::GameStart => Some(0),
            TitleItem::Config => Some(2),
            TitleItem::Exit => Some(3),
            TitleItem::Drills => Some(6),
            TitleItem::Update | TitleItem::News => None,
        }
    }
}

/// メニューの行の上の端（カーソルを置く所）。「更新」の行は板の下に離して置く
fn row_y(i: usize) -> f32 {
    if i < TitleItem::MENU.len() {
        MENU_Y + i as f32 * MENU_H
    } else {
        UPDATE_Y + (UPDATE_H - MENU_H) / 2.0
    }
}

pub struct TitleView {
    cursor: usize,
    /// カーソルを動かしているアニメ（向き：上が -1、始めた時刻、始めの値 0〜100）
    moving: Option<(i32, Instant, f64)>,
    /// カーソルの光るアニメの起点
    flash: Instant,
    /// 白からのフェードの始まり
    entered: Instant,
    /// フェードを終えてタイトルの音を鳴らした
    sounded: bool,
    /// 決めた項目（決めたあとは操作を受け付けない。画面はシャッターを閉じてから移る）
    chosen: Option<TitleItem>,
    /// 更新のようす（新しい版があれば「更新」の行を出す）
    update: Status,
    /// 更新して起動し直した（今の版、前の版）と、知らせを出し始めた時刻
    updated: Option<(String, String, Option<Instant>)>,
    /// 変更点の行を出す（まだ読んでいなければ true。NEW の印を付ける）
    news: Option<bool>,
    /// 「更新」の行の NEW の明滅と、回る輪の起点
    since: Instant,
    /// ほかの DTXMania を見つけた（その名前。引き継ぐ場所を知らせる。設定を開いたら消す）
    found: Option<String>,
}

impl TitleView {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            cursor: 0,
            moving: None,
            flash: now,
            entered: now,
            sounded: false,
            chosen: None,
            update: Status::Idle,
            updated: None,
            news: None,
            since: now,
            found: None,
        }
    }

    /// 板の下に足す行。新しい版があれば「更新」、更新したあとなら変更点
    fn extra(&self) -> Option<TitleItem> {
        if self.update != Status::Idle {
            Some(TitleItem::Update)
        } else {
            self.news.map(|_| TitleItem::News)
        }
    }

    /// 出している行の数（板の下に足す行があれば 1 つ多い）
    fn len(&self) -> usize {
        TitleItem::MENU.len() + usize::from(self.extra().is_some())
    }

    /// 画面に入り直す（白からのフェードから。カーソルはそのまま）
    pub fn enter(&mut self) {
        let now = Instant::now();
        self.entered = now;
        self.flash = now;
        self.moving = None;
        self.sounded = false;
        self.chosen = None;
    }

    /// 操作を受け付けるか（フェードの途中は受け付けない）
    pub fn ready(&self) -> bool {
        self.chosen.is_none() && self.entered.elapsed() >= FADE
    }

    /// フェードを終えたらタイトルの音を鳴らす（1 回だけ true）
    pub fn take_title_sound(&mut self) -> bool {
        if !self.sounded && self.entered.elapsed() >= FADE {
            self.sounded = true;
            return true;
        }
        false
    }

    /// カーソルを動かす。動いたら true（上流と同じく端で止まる）
    pub fn move_by(&mut self, delta: i32) -> bool {
        let next = self.cursor as i32 + delta.signum();
        if !self.ready() || next < 0 || next >= self.len() as i32 {
            return false;
        }
        self.cursor = next as usize;
        // 逆向きに動いている途中なら、残りから続ける
        let start = match self.moving {
            Some((dir, _, _)) if dir != delta.signum() => 100.0 - self.move_value(),
            _ => 0.0,
        };
        self.moving = Some((delta.signum(), Instant::now(), start));
        true
    }

    /// マウスで押した行を選ぶ。選べたら true（続けて決める）
    pub fn pick(&mut self, i: usize) -> bool {
        if !self.ready() || i >= self.len() {
            return false;
        }
        self.cursor = i;
        self.moving = None;
        true
    }

    /// 選んでいる項目
    pub fn selected(&self) -> TitleItem {
        let extra = || self.extra().unwrap_or(TitleItem::Exit);
        TitleItem::MENU
            .get(self.cursor)
            .copied()
            .unwrap_or_else(extra)
    }

    /// 決める（v2 と同じく、EXIT のほかは App がシャッターを閉じてから移る）。
    /// 「更新」と変更点はこの画面にとどまるので、続けて操作できる
    pub fn decide(&mut self) -> Option<TitleItem> {
        if !self.ready() {
            return None;
        }
        let item = self.selected();
        if !matches!(item, TitleItem::Update | TitleItem::News) {
            self.chosen = Some(item);
        }
        Some(item)
    }

    /// カーソルの移動のアニメの値（0〜100。1 ミリ秒に 1 進む）
    fn move_value(&self) -> f64 {
        self.moving.map_or(100.0, |(_, at, start)| {
            (start + at.elapsed().as_secs_f64() * 1000.0).min(100.0)
        })
    }

    /// 更新のようすを渡す（毎フレーム）。行が消えたらカーソルを戻す
    pub fn set_update(&mut self, status: &Status) {
        if &self.update != status {
            self.update = status.clone();
            if self.cursor >= self.len() {
                self.cursor = self.len() - 1;
                self.moving = None;
            }
        }
    }

    /// ほかの DTXMania を見つけたことを知らせる（`None` で消す）
    pub fn set_found(&mut self, title: Option<String>) {
        self.found = title;
    }

    /// ほかの DTXMania を見つけたと知らせている
    pub fn found(&self) -> bool {
        self.found.is_some()
    }

    /// 更新して起動し直したことを知らせる（`previous` は前の版。分からなければ空）
    pub fn set_updated(&mut self, current: &str, previous: String) {
        self.updated = Some((current.to_owned(), previous, None));
    }

    /// 変更点の行を出す（`unread` はまだ読んでいない）。読んだあとも、アプリを終えるまでは出しておく
    pub fn set_news(&mut self, unread: bool) {
        self.news = Some(unread);
    }

    /// `covered` は、前回のエラーを聞く板や変更点の板を上に重ねている（下の案内は、重ねたもののほうが出す）
    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx, scanning: bool, covered: bool) {
        match g.skin.tex("Graphics/2_background.jpg") {
            Some(t) => c.draw(&t, 0.0, 0.0),
            None => c.cover(Color32::from_rgb(20, 24, 40)),
        }
        // ロゴ（NX v2.0 は背景の動画の上に透明な 2_background.png を重ねる。動画の代わりは上の静止画）
        if let Some(t) = g.skin.tex_optional("Graphics/2_background.png") {
            c.draw(&t, 0.0, 0.0);
        }
        // 版（v2 は左上 (0, 0) に 12 ピクセルの縁取りした白い文字で出す。1.0 までは後ろに BETA）
        let label = format!("DTXManiaST {}", version::current());
        let style = Style::edged(12.0, Color32::WHITE, Color32::BLACK, 1.0);
        if let Some(t) = g.texts.get(&label, &style) {
            t.draw(c, 0.0, 0.0, 1.0, 1.0);
        }
        draw_plate(c, g);
        for i in 0..TitleItem::MENU.len() {
            g.clickable((MENU_X, row_y(i), MENU_W, MENU_H), Press::Row(i));
        }
        if self.len() > TitleItem::MENU.len() {
            self.draw_update_row(c);
            let row = (UPDATE_X, UPDATE_Y, UPDATE_W, UPDATE_H);
            g.clickable(row, Press::Row(TitleItem::MENU.len()));
        }
        if let Some(t) = g.skin.tex("Graphics/2_menu.png") {
            let mut y = row_y(self.cursor);
            if let Some((dir, _, _)) = self.moving {
                let v = self.move_value();
                // 上へ動いたなら下から、下へ動いたなら上から来る（前の行の位置から今の行へ）
                let last = self.len() as i32 - 1;
                let from = row_y((self.cursor as i32 - dir).clamp(0, last) as usize);
                y += ((from - y) as f64 * ((PI * v / 100.0).cos() + 1.0) / 2.0) as f32;
            }
            // カーソルの光（上流 ctカーソルフラッシュ用：0〜700 を 5 ミリ秒ずつ回し、100 から始まる）
            let flash = (100 + self.flash.elapsed().as_millis() / 5) % 701;
            if flash <= 100 {
                let k = flash as f32 / 100.0;
                let mag = 1.0 + k * 0.5;
                c.draw_opt(
                    &t,
                    MENU_X + MENU_W * (1.0 - mag) / 2.0,
                    y + MENU_H * (1.0 - mag) / 2.0,
                    Opt {
                        src: Some(src(0.0, MENU_H * 5.0, MENU_W, MENU_H)),
                        sx: mag,
                        sy: mag,
                        alpha: 1.0 - k,
                        ..Default::default()
                    },
                );
            }
            c.part(&t, MENU_X, y, src(0.0, MENU_H * 4.0, MENU_W, MENU_H));
            // 上流と同じく OPTION の行は描かない
            for (i, item) in TitleItem::MENU.iter().enumerate() {
                if let Some(row) = item.sprite_row() {
                    let s = src(0.0, MENU_H * row as f32, MENU_W, MENU_H);
                    c.part(&t, MENU_X, row_y(i), s);
                }
            }
        } else {
            draw_plain_menu(c, g, self.cursor);
        }
        if self.len() > TitleItem::MENU.len() {
            self.draw_update_label(c, g);
        }
        if !covered {
            ui::legend(c, g, &self.hints());
        }
        if scanning {
            draw_scanning(c, g, self.entered);
        }
        // 落としている間は左上の版の下に（曲を探している印と重なるときは、その下に）
        if let Status::Downloading {
            version: v,
            percent,
        } = &self.update
        {
            let y = if scanning { 52.0 } else { 22.0 };
            let v = version::label(v);
            update_view::chip(
                c,
                g,
                &tf!(
                    "Downloading v{v}… {percent}%",
                    "v{v} をダウンロード中 {percent}%"
                ),
                Some(f32::from(*percent) / 100.0),
                Corner::TopLeft(6.0, y),
                self.since,
            );
        }
        // 左下の知らせは、下から積む
        let mut bottom = update_view::NOTICE_BOTTOM;
        if let Some((current, previous, shown)) = &mut self.updated {
            let t = shown
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f32();
            let alpha = ((UPDATED_FOR - t) / UPDATED_FADE).clamp(0.0, 1.0);
            bottom = update_view::updated(c, g, current, previous, alpha, bottom);
        }
        if let Some(found) = &self.found {
            update_view::found(c, g, found, bottom);
        }
        // 白からのフェード（出ていくときは v2 と同じくシャッターなので、白へは消さない）
        let a = 1.0 - (self.entered.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
        if a > 0.0 {
            c.cover(Color32::from_white_alpha((a * 255.0) as u8));
        }
    }
}

impl TitleView {
    /// 画面の下の操作の案内（設定の画面と同じ帯）。決定ですることは、選んでいる行で変える。
    /// LC（戻る）はこの画面では使わない（叩き間違えで終わらないように。キーボードの Esc だけ）
    fn hints(&self) -> Vec<ui::Hint<'static>> {
        let mut v: Vec<ui::Hint<'static>> =
            vec![(&[Pad::HT], t("Up", "上")), (&[Pad::LT], t("Down", "下"))];
        let decide = match self.selected() {
            TitleItem::GameStart => Some(t("Start (Enter)", "スタート（Enter）")),
            TitleItem::Drills => Some(t("Open Drills (Enter)", "基礎練習を開く（Enter）")),
            TitleItem::Config => Some(t("Open Settings (Enter)", "設定を開く（Enter）")),
            TitleItem::Exit => Some(t("Quit (Enter)", "終了（Enter）")),
            TitleItem::Update => match &self.update {
                Status::Available(_) => Some(t("Update (Enter)", "アップデート（Enter）")),
                Status::Failed(_) => {
                    Some(t("Retry Download (Enter)", "もう一度ダウンロード（Enter）"))
                }
                Status::Ready(_) => Some(t(
                    "Restart to Update (Enter)",
                    "再起動してアップデート（Enter）",
                )),
                // 落としている間は、決めても何もしない
                Status::Downloading { .. } | Status::Idle => None,
            },
            TitleItem::News => Some(t("Read (Enter)", "読む（Enter）")),
        };
        if let Some(d) = decide {
            v.push((&[Pad::CY, Pad::RD], d));
        }
        v.push((&[], t("Quit (Esc)", "終了（Esc）")));
        v
    }

    /// 「更新」の行の地（カーソルより下に描く）
    fn draw_update_row(&self, c: &Canvas) {
        let (x, y, w, h) = (UPDATE_X, UPDATE_Y, UPDATE_W, UPDATE_H);
        let top = Color32::from_rgba_unmultiplied(8, 40, 12, 235);
        let bottom = Color32::from_rgba_unmultiplied(4, 22, 6, 235);
        ui::vgrad(c, x, y, w, h, top, bottom);
        if let Status::Downloading { percent, .. } = &self.update {
            c.fill(
                x,
                y,
                w * f32::from(*percent) / 100.0,
                h,
                Color32::from_rgba_unmultiplied(255, 156, 46, 71),
            );
        }
        c.frame(
            x,
            y,
            w,
            h,
            Color32::from_rgba_unmultiplied(110, 220, 90, 140),
        );
    }

    /// 「更新」の行の文字（ようすと、選んでいるかで変わる）
    fn draw_update_label(&self, c: &Canvas, g: &mut Gfx) {
        let selected = self.selected() == TitleItem::Update;
        let (label, new) = match &self.update {
            Status::Idle => {
                let v = version::current();
                let label = tf!("What's New in v{v}", "v{v} の変更点");
                (label, self.news == Some(true))
            }
            Status::Available(v) if selected => {
                let v = version::label(v);
                (tf!("Update to v{v}", "v{v} にアップデート"), false)
            }
            Status::Available(v) => {
                let v = version::label(v);
                (tf!("v{v} Available", "新しいバージョン v{v}"), true)
            }
            Status::Downloading { percent, .. } => (
                tf!("Downloading… {percent}%", "ダウンロード中 {percent}%"),
                false,
            ),
            Status::Ready(_) => (
                t("Restart to Update", "再起動してアップデート").to_owned(),
                false,
            ),
            Status::Failed(_) if selected => (
                t("Retry Download", "もう一度ダウンロード").to_owned(),
                false,
            ),
            Status::Failed(_) => (
                t("Download Failed", "ダウンロードに失敗しました").to_owned(),
                false,
            ),
        };
        let style_of = |px: f32| Style {
            bold: true,
            ..Style::edged(px, Color32::WHITE, Color32::BLACK, 2.0)
        };
        let badge = ui::bold(12.0, Color32::from_rgb(26, 15, 0));
        let bw = if new {
            ui::text_width(g, "NEW", &badge) + 12.0
        } else {
            0.0
        };
        let gap = if new { 10.0 } else { 0.0 };
        // 文字と NEW の印を行に収める。長いとき（BETA の付いたバージョンなど）は、横に潰さず文字を小さくする
        let room = UPDATE_W - 24.0 - gap - bw;
        let mut style = style_of(LABEL_PX);
        let full = ui::text_width(g, &label, &style);
        if full > room {
            style = style_of((LABEL_PX * room / full).floor().max(LABEL_MIN_PX));
        }
        let lw = ui::text_width(g, &label, &style).min(room);
        let x = UPDATE_X + (UPDATE_W - lw - gap - bw) / 2.0;
        let cy = UPDATE_Y + UPDATE_H / 2.0;
        if let Some(t) = g.texts.get(&label, &style) {
            t.draw_fit(c, x, cy - t.h / 2.0, lw);
        }
        if new {
            // 見本と同じく 1.2 秒かけて濃くなり、また薄くなる
            let p = self.since.elapsed().as_secs_f32() / 1.2;
            let k = 1.0 - (p % 2.0 - 1.0).abs();
            let alpha = 0.55 + 0.45 * k;
            let bx = x + lw + gap;
            ui::round_fill(
                c,
                bx,
                cy - 9.0,
                bw,
                18.0,
                3.0,
                update_view::ACCENT.gamma_multiply(alpha),
            );
            if let Some(t) = g.texts.get("NEW", &badge) {
                t.draw(c, bx + 6.0, cy - t.h / 2.0, 1.0, alpha);
            }
        }
    }
}

/// メニューの板。上と下（釘とスプレーの縁）はそのまま、真ん中を行の数に合わせて縦に伸ばす
fn draw_plate(c: &Canvas, g: &mut Gfx) {
    let Some(p) = g.skin.tex_optional("Graphics/2_menu_plate.png") else {
        return;
    };
    let h = PLATE_TOP_PAD + TitleItem::MENU.len() as f32 * MENU_H + PLATE_BOTTOM_PAD;
    let top = PLATE_BOTTOM - h;
    let cap = PLATE_CAP.min(p.h / 2.0);
    let mid = p.h - cap * 2.0;
    c.part(&p, PLATE_X, top, src(0.0, 0.0, p.w, cap));
    if mid > 0.0 {
        c.draw_opt(
            &p,
            PLATE_X,
            top + cap,
            Opt {
                src: Some(src(0.0, cap, p.w, mid)),
                sy: (h - cap * 2.0).max(0.0) / mid,
                ..Default::default()
            },
        );
    }
    c.part(&p, PLATE_X, top + h - cap, src(0.0, p.h - cap, p.w, cap));
}

/// 曲を探している印（上流 `CActEnumSongs`：0〜100 を 17 ミリ秒ずつ回し、濃さを sin で揺らす）
pub fn draw_scanning(c: &Canvas, g: &mut Gfx, since: Instant) {
    let Some(t) = g
        .skin
        .tex_optional("Graphics/ScreenTitle NowEnumeratingSongs.png")
    else {
        return;
    };
    let v = (since.elapsed().as_millis() / 17 % 101) as f64;
    let alpha = (176.0 + 80.0 * (2.0 * PI * v * 2.0 / 100.0).sin()).min(255.0) / 255.0;
    c.draw_opt(
        &t,
        18.0,
        7.0,
        Opt {
            alpha: alpha as f32,
            ..Default::default()
        },
    );
}

/// スキンが無いときのメニュー（「更新」の行の文字は別に描く）
fn draw_plain_menu(c: &Canvas, g: &mut Gfx, cursor: usize) {
    for (i, name) in [
        t("Start", "スタート"),
        t("Drills", "基礎練習"),
        t("Settings", "設定"),
        t("Quit", "終了"),
    ]
    .iter()
    .enumerate()
    {
        let color = if i == cursor {
            Color32::from_rgb(255, 200, 0)
        } else {
            Color32::WHITE
        };
        let style = Style::edged(24.0, color, Color32::BLACK, 2.0);
        if let Some(t) = g.texts.get(name, &style) {
            t.draw(
                c,
                MENU_X + (MENU_W - t.w) / 2.0,
                MENU_Y + i as f32 * MENU_H + 4.0,
                1.0,
                1.0,
            );
        }
    }
}

/// 終わるときの画面（上流 `CStageEnd`：9_background.jpg を出し、終わりの音が鳴り終わるまで待つ）。
/// 絵に日本語の文が入っているので、英語の画面では英語の絵を出す
pub struct Ending {
    /// 初めて描いた時刻（画像を読むのに時間がかかっても、出してから待つ）
    shown: Option<Instant>,
    wait: Duration,
}

impl Ending {
    /// `sound` は終わりの音の長さ
    pub fn new(sound: Duration) -> Self {
        Self {
            shown: None,
            wait: sound.max(END_MIN),
        }
    }

    pub fn done(&self) -> bool {
        self.shown.is_some_and(|t| t.elapsed() >= self.wait)
    }

    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx) {
        match g.skin.tex(t(
            "Graphics/9_background.en.jpg",
            "Graphics/9_background.jpg",
        )) {
            Some(t) => c.draw(&t, 0.0, 0.0),
            None => c.cover(Color32::BLACK),
        }
        self.shown.get_or_insert_with(Instant::now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// カーソルを一番下の行（Quit）まで動かす
    fn to_last_row(v: &mut TitleView) {
        for _ in 1..TitleItem::MENU.len() {
            assert!(v.move_by(1));
        }
    }

    #[test]
    fn cursor_stops_at_the_ends() {
        let mut v = TitleView::new();
        v.entered -= FADE;
        assert!(!v.move_by(-1));
        to_last_row(&mut v);
        assert_eq!(v.selected(), TitleItem::Exit);
        assert!(!v.move_by(1));
    }

    #[test]
    fn a_click_picks_only_rows_that_are_there() {
        let mut v = TitleView::new();
        // 出てくる途中は選べない
        assert!(!v.pick(1));
        v.entered -= FADE;
        assert!(v.pick(TitleItem::MENU.len() - 1));
        assert_eq!(v.selected(), TitleItem::Exit);
        // 「更新」の行は、新しいバージョンがあるときだけ
        assert!(!v.pick(TitleItem::MENU.len()));
        v.set_update(&Status::Available("9.9.9".to_owned()));
        assert!(v.pick(TitleItem::MENU.len()));
        assert_eq!(v.selected(), TitleItem::Update);
    }

    #[test]
    fn the_update_row_appears_only_with_a_new_version() {
        let mut v = TitleView::new();
        v.entered -= FADE;
        to_last_row(&mut v);
        assert!(!v.move_by(1));
        v.set_update(&Status::Available("9.9.9".to_owned()));
        assert!(v.move_by(1));
        assert_eq!(v.selected(), TitleItem::Update);
        // 「更新」を決めてもこの画面にとどまる
        assert_eq!(v.decide(), Some(TitleItem::Update));
        assert!(v.ready());
        // 行が消えたら一つ上へ
        v.set_update(&Status::Idle);
        assert_eq!(v.selected(), TitleItem::Exit);
    }

    #[test]
    fn the_change_notes_stay_until_the_app_is_closed() {
        let _en = i18n::scoped(i18n::Lang::En);
        let mut v = TitleView::new();
        v.entered -= FADE;
        v.set_news(true);
        assert!(v.pick(TitleItem::MENU.len()));
        assert_eq!(v.decide(), Some(TitleItem::News));
        assert_eq!(v.hints()[2].1, "Read (Enter)");
        // 読んだあとも行は残る（カーソルが「終了」に落ちて、続けて押したら終わるのを防ぐ）
        v.set_news(false);
        assert_eq!(v.selected(), TitleItem::News);
        assert!(v.ready());
        // もっと新しい版があれば、同じ所がその行に変わる
        v.set_update(&Status::Available("9.9.9".to_owned()));
        assert_eq!(v.selected(), TitleItem::Update);
        v.set_update(&Status::Idle);
        assert_eq!(v.selected(), TitleItem::News);
    }

    #[test]
    fn the_cursor_slides_from_the_previous_row() {
        let n = TitleItem::MENU.len();
        assert_eq!(row_y(1) - row_y(0), MENU_H);
        // 「更新」の行は板の下に離れている
        assert!(row_y(n) > row_y(n - 1) + MENU_H);
    }

    #[test]
    fn the_plate_grows_upward_with_the_rows() {
        let n = TitleItem::MENU.len() as f32;
        // 行の下の端と板の下の端は、行の数によらず同じ所
        assert_eq!(MENU_Y + n * MENU_H + PLATE_BOTTOM_PAD, PLATE_BOTTOM);
        // 板はロゴのしずくより下（行を足しすぎたら気づけるように）
        const { assert!(MENU_Y - PLATE_TOP_PAD >= 410.0) };
        // Drills の行は 2_menu.png の 7 段目
        assert_eq!(TitleItem::Drills.sprite_row(), Some(6));
    }

    #[test]
    fn the_help_bar_names_what_the_selected_row_does() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let names =
            |v: &TitleView| -> Vec<&'static str> { v.hints().iter().map(|h| h.1).collect() };
        let mut v = TitleView::new();
        v.entered -= FADE;
        assert_eq!(names(&v), ["上", "下", "スタート（Enter）", "終了（Esc）"]);
        v.move_by(1);
        assert_eq!(names(&v)[2], "基礎練習を開く（Enter）");
        v.move_by(1);
        assert_eq!(names(&v)[2], "設定を開く（Enter）");
        v.move_by(1);
        assert_eq!(names(&v)[2], "終了（Enter）");
        v.set_update(&Status::Available("9.9.9".to_owned()));
        v.move_by(1);
        assert_eq!(names(&v)[2], "アップデート（Enter）");
        // 落としている間は決めても何もしないので、決定は出さない
        v.set_update(&Status::Downloading {
            version: "9.9.9".to_owned(),
            percent: 40,
        });
        assert_eq!(names(&v), ["上", "下", "終了（Esc）"]);
        // 足のパッドと LC は使わない（決定は CY と RD）
        for (pads, _) in v.hints() {
            assert!(!pads.iter().any(|p| matches!(p, Pad::BD | Pad::LC)));
        }
    }

    #[test]
    fn nothing_is_decided_during_the_fade_in() {
        let mut v = TitleView::new();
        assert_eq!(v.decide(), None);
        v.entered -= FADE;
        assert_eq!(v.decide(), Some(TitleItem::GameStart));
        // 決めたあとは動かない
        assert!(!v.move_by(1));
    }
}
