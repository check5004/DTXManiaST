//! 曲の検索の欄（選曲で F3 か Ctrl+F）。並べ替えの帯の所に出し、打った字と日本語入力をここで受け取る。
//! 曲を探すのは [`crate::songs::SongList::set_search`]。

use std::time::Instant;

use egui::{Color32, Event, ImeEvent, Key, Rect, Stroke, pos2, vec2};
use i18n::{t, tf};
use winit::keyboard::KeyCode;

use crate::gfx::{Canvas, Gfx, Press};
use crate::settings_ui as ui;

/// 欄の場所
const X: f32 = 650.0;
const Y: f32 = 50.0;
const W: f32 = 606.0;
const H: f32 = 46.0;
/// 打った字の左の端と、使える幅
const TEXT_X: f32 = X + 50.0;
const TEXT_W: f32 = 396.0;
/// 受け取る字の数の上限
const MAX_CHARS: usize = 80;
/// カーソルの点滅（出すあいだと消すあいだ、秒）
const BLINK_S: f32 = 0.55;

pub struct SearchBox {
    text: String,
    /// 日本語入力などで、まだ決まっていない字
    preedit: String,
    /// 最後に打った時刻（打った直後はカーソルを消さない）
    typed: Instant,
}

impl SearchBox {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            preedit: String::new(),
            typed: Instant::now(),
        }
    }

    /// 探す言葉（まだ決まっていない字も入れる。変換しながら絞れる）
    pub fn word(&self) -> String {
        format!("{}{}", self.text, self.preedit)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.preedit.is_empty()
    }

    /// 日本語入力などで、まだ決まっていない字がある
    pub fn composing(&self) -> bool {
        !self.preedit.is_empty()
    }

    /// 打った字を受け取る。探す言葉が変わったら true
    pub fn feed(&mut self, events: &[Event]) -> bool {
        let before = self.word();
        for e in events {
            match e {
                Event::Text(s) | Event::Paste(s) => self.push(s),
                Event::Ime(ImeEvent::Preedit { text, .. }) => self.preedit.clone_from(text),
                Event::Ime(ImeEvent::Commit(s)) => {
                    self.preedit.clear();
                    self.push(s);
                }
                Event::Key {
                    key: Key::Backspace,
                    pressed: true,
                    modifiers,
                    ..
                } if !self.composing() => {
                    if modifiers.command || modifiers.ctrl || modifiers.alt {
                        self.pop_word();
                    } else {
                        self.text.pop();
                    }
                }
                Event::Key {
                    key: Key::Delete,
                    pressed: true,
                    ..
                } if !self.composing() => self.text.clear(),
                _ => continue,
            }
            self.typed = Instant::now();
        }
        self.word() != before
    }

    fn push(&mut self, s: &str) {
        let room = MAX_CHARS.saturating_sub(self.text.chars().count());
        // 貼り付けた文字の改行などは空白に
        let clean = s.chars().map(|c| if c.is_control() { ' ' } else { c });
        self.text.extend(clean.take(room));
    }

    /// 最後の 1 語を消す
    fn pop_word(&mut self) {
        let rest = self.text.trim_end();
        let cut = rest.rfind(char::is_whitespace).map_or(0, |i| {
            i + rest[i..].chars().next().map_or(1, char::len_utf8)
        });
        self.text.truncate(cut);
    }

    /// `hits` は合った曲の数（まだ何も打っていなければ None）。返すのはカーソルの場所
    pub fn draw(&self, c: &Canvas, g: &mut Gfx, hits: Option<usize>) -> Rect {
        c.fill(620.0, 36.0, 660.0, 88.0, Color32::from_rgb(10, 10, 13));
        ui::round_fill(c, X, Y, W, H, 6.0, Color32::from_rgb(28, 25, 40));
        ui::round_frame(c, X, Y, W, H, 6.0, 2.0, ui::ORANGE);
        // 虫めがね
        let line = Stroke::new(2.6 * c.scale(), ui::DIM);
        c.painter()
            .circle_stroke(c.pos(X + 24.0, Y + 21.0), 8.0 * c.scale(), line);
        c.painter()
            .line_segment([c.pos(X + 30.0, Y + 27.0), c.pos(X + 37.0, Y + 34.0)], line);
        let y = Y + 9.0;
        let big = ui::bold(22.0, ui::TEXT);
        let mut x = TEXT_X;
        if self.is_empty() {
            let hint = t("Type to search", "探したい曲の名前を入力");
            ui::text(
                c,
                g,
                hint,
                x + 6.0,
                y + 2.0,
                &ui::plain(18.0, ui::MUTED),
                TEXT_W,
            );
        } else {
            // 長くて収まらなければ、全体を横に縮める
            let whole = ui::text_width(g, &self.word(), &big).max(1.0);
            let k = (TEXT_W / whole).min(1.0);
            let w = ui::text_width(g, &self.text, &big) * k;
            ui::text(c, g, &self.text, x, y, &big, w);
            x += w;
            if self.composing() {
                let style = ui::bold(22.0, ui::YELLOW);
                let w = ui::text_width(g, &self.preedit, &style) * k;
                ui::text(c, g, &self.preedit, x, y, &style, w);
                c.fill(x, Y + 38.0, w, 1.5, ui::YELLOW);
                x += w;
            }
        }
        let cursor = (x + 3.0, Y + 10.0, 2.0, 26.0);
        if ((self.typed.elapsed().as_secs_f32() / BLINK_S) as u32).is_multiple_of(2) {
            c.fill(cursor.0, cursor.1, cursor.2, cursor.3, ui::YELLOW);
        }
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
        c.rect(cursor.0, cursor.1, cursor.2, cursor.3)
    }
}

/// 日本語入力の候補を出す所（欄の下）
pub fn ime(c: &Canvas, cursor: Rect) -> egui::output::IMEOutput {
    egui::output::IMEOutput {
        purpose: egui::IMEPurpose::Normal,
        rect: c.rect(X, Y, W, H),
        cursor_rect: cursor,
        should_interrupt_composition: false,
    }
}

fn close_rect() -> Rect {
    Rect::from_center_size(pos2(X + W - 24.0, Y + H / 2.0), vec2(36.0, H))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Event {
        Event::Text(s.to_owned())
    }

    fn key(key: Key, ctrl: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                ctrl,
                command: ctrl,
                ..Default::default()
            },
        }
    }

    fn preedit(s: &str) -> Event {
        Event::Ime(ImeEvent::Preedit {
            text: s.to_owned(),
            active_range_chars: None,
        })
    }

    #[test]
    fn typing_and_deleting_change_the_word() {
        let mut b = SearchBox::new();
        assert!(b.is_empty());
        assert!(b.feed(&[text("n"), text("e"), text("o")]));
        assert_eq!(b.word(), "neo");
        // 字と関係ない操作では変わらない
        assert!(!b.feed(&[key(Key::ArrowDown, false)]));
        assert!(b.feed(&[key(Key::Backspace, false)]));
        assert_eq!(b.word(), "ne");
        // Ctrl+Backspace は 1 語、Delete は全部
        b.feed(&[text("on 　sky line")]);
        b.feed(&[key(Key::Backspace, true)]);
        assert_eq!(b.word(), "neon 　sky ");
        b.feed(&[key(Key::Backspace, true)]);
        assert_eq!(b.word(), "neon 　");
        b.feed(&[key(Key::Delete, false)]);
        assert!(b.is_empty());
        // 貼り付けた改行は空白にし、長すぎる分は受け取らない
        b.feed(&[Event::Paste(format!("a\nb{}", "x".repeat(200)))]);
        assert!(b.word().starts_with("a b"));
        assert_eq!(b.word().chars().count(), MAX_CHARS);
    }

    #[test]
    fn japanese_input_searches_before_it_is_fixed() {
        let mut b = SearchBox::new();
        b.feed(&[text("あ")]);
        assert!(b.feed(&[preedit("せんぼん")]));
        assert_eq!(b.word(), "あせんぼん");
        assert!(b.composing());
        // 変換しているあいだの Backspace は、日本語入力のほうの操作
        assert!(!b.feed(&[key(Key::Backspace, false)]));
        assert!(b.feed(&[preedit("千本")]));
        // 決めても、見えている言葉が同じなら探し直さない
        assert!(!b.feed(&[preedit(""), Event::Ime(ImeEvent::Commit("千本".to_owned()))]));
        assert_eq!(b.word(), "あ千本");
        assert!(!b.composing());
    }
}
