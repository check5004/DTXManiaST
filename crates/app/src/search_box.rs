//! 曲の検索の欄（選曲で F3 か Ctrl+F）。並べ替えの帯の所に出す。
//! 曲を探すのは [`crate::songs::SongList::set_search`]。

use egui::{Color32, Event, Rect, Stroke, pos2, vec2};
use i18n::{t, tf};
use winit::keyboard::KeyCode;

use crate::gfx::{Canvas, Gfx, Press};
use crate::settings_ui as ui;
use crate::text_field::{self, H, TextField};

/// 欄の場所
const X: f32 = 650.0;
const Y: f32 = 50.0;
const W: f32 = 606.0;
/// 打った字の左の端と、使える幅
const TEXT_X: f32 = X + 50.0;
const TEXT_W: f32 = 396.0;
/// 受け取る字の数の上限
const MAX_CHARS: usize = 80;

pub struct SearchBox {
    field: TextField,
}

impl SearchBox {
    pub fn new() -> Self {
        Self {
            field: TextField::new("", MAX_CHARS),
        }
    }

    /// 探す言葉（まだ決まっていない字も入れる。変換しながら絞れる）
    pub fn word(&self) -> String {
        self.field.word()
    }

    pub fn is_empty(&self) -> bool {
        self.field.is_empty()
    }

    /// 日本語入力などで、まだ決まっていない字がある
    pub fn composing(&self) -> bool {
        self.field.composing()
    }

    /// 打った字を受け取る。探す言葉が変わったら true
    pub fn feed(&mut self, events: &[Event]) -> bool {
        self.field.feed(events)
    }

    /// `hits` は合った曲の数（まだ何も打っていなければ None）。返すのはカーソルの場所
    pub fn draw(&self, c: &Canvas, g: &mut Gfx, hits: Option<usize>) -> Rect {
        c.fill(620.0, 36.0, 660.0, 88.0, Color32::from_rgb(10, 10, 13));
        TextField::draw_frame(c, X, Y, W);
        // 虫めがね
        let line = Stroke::new(2.6 * c.scale(), ui::DIM);
        c.painter()
            .circle_stroke(c.pos(X + 24.0, Y + 21.0), 8.0 * c.scale(), line);
        c.painter()
            .line_segment([c.pos(X + 30.0, Y + 27.0), c.pos(X + 37.0, Y + 34.0)], line);
        let hint = t("Type to search", "探したい曲の名前を入力");
        let cursor = self.field.draw(c, g, (TEXT_X, Y, TEXT_W), hint);
        if let Some(n) = hits {
            let (what, color) = match n {
                0 => (t("No matches", "見つかりません").to_owned(), ui::MUTED),
                1 => (t("1 song", "1 曲").to_owned(), ui::YELLOW),
                _ => (tf!("{n} songs", "{n} 曲"), ui::YELLOW),
            };
            let right = close_rect().min.x - 8.0;
            ui::text_right(c, g, &what, right, Y + 12.0, &ui::bold(17.0, color), 130.0);
        }
        // 閉じる「×」（Esc と同じ）
        g.pressable(close_rect(), Press::Key(KeyCode::Escape));
        let m = close_rect().center();
        let r = 6.5;
        let line = Stroke::new(2.0 * c.scale(), ui::DIM);
        for (dx, dy) in [(r, r), (r, -r)] {
            c.painter()
                .line_segment([c.pos(m.x - dx, m.y - dy), c.pos(m.x + dx, m.y + dy)], line);
        }
        ui::text(
            c,
            g,
            t(
                "Searches titles, artists, BOX and folder names. Esc closes it.",
                "曲名・アーティスト・BOX やフォルダの名前から探します。Esc で元の並びに戻ります。",
            ),
            X + 4.0,
            Y + 53.0,
            &ui::plain(13.0, ui::MUTED),
            W - 8.0,
        );
        cursor
    }
}

/// 日本語入力の候補を出す所（欄の下）
pub fn ime(c: &Canvas, cursor: Rect) -> egui::output::IMEOutput {
    text_field::ime(c.rect(X, Y, W, H), cursor)
}

fn close_rect() -> Rect {
    Rect::from_center_size(pos2(X + W - 24.0, Y + H / 2.0), vec2(36.0, H))
}
