//! 字を打つ欄（曲の検索とプレイヤー名）。打った字と日本語入力を受け取り、字とカーソルを描く。

use std::time::Instant;

use egui::{Color32, Event, ImeEvent, Key, Rect};

use crate::gfx::{Canvas, Gfx};
use crate::settings_ui as ui;

/// 欄の高さ
pub const H: f32 = 46.0;
/// カーソルの点滅（出すあいだと消すあいだ、秒）
const BLINK_S: f32 = 0.55;

pub struct TextField {
    text: String,
    /// 日本語入力などで、まだ決まっていない字
    preedit: String,
    /// 受け取る字の数の上限
    max: usize,
    /// 最後に打った時刻（打った直後はカーソルを消さない）
    typed: Instant,
}

impl TextField {
    /// `text` は初めから入れておく字、`max` は受け取る字の数の上限
    pub fn new(text: &str, max: usize) -> Self {
        let mut f = Self {
            text: String::new(),
            preedit: String::new(),
            max,
            typed: Instant::now(),
        };
        f.push(text);
        f
    }

    /// 打った字（まだ決まっていない字も入れる）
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

    /// 打った字を受け取る。見えている字が変わったら true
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
        // 先頭の空白は受け取らない（Space で決定して欄を開くと、その空白も届く）
        let s = if self.text.is_empty() {
            s.trim_start()
        } else {
            s
        };
        let room = self.max.saturating_sub(self.text.chars().count());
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

    /// 欄の枠
    pub fn draw_frame(c: &Canvas, x: f32, y: f32, w: f32) {
        ui::round_fill(c, x, y, w, H, 6.0, Color32::from_rgb(28, 25, 40));
        ui::round_frame(c, x, y, w, H, 6.0, 2.0, ui::ORANGE);
    }

    /// 上の端が `y` の欄に、字とカーソルを描く。`x` は字の左の端、`w` は使える幅、`hint` は空のときの案内。
    /// 返すのはカーソルの場所
    pub fn draw(&self, c: &Canvas, g: &mut Gfx, (x, y, w): (f32, f32, f32), hint: &str) -> Rect {
        let top = y + 9.0;
        let big = ui::bold(22.0, ui::TEXT);
        let mut end = x;
        if self.is_empty() {
            let style = ui::plain(18.0, ui::MUTED);
            ui::text(c, g, hint, x + 6.0, top + 2.0, &style, w);
        } else {
            // 長くて収まらなければ、全体を横に縮める
            let whole = ui::text_width(g, &self.word(), &big).max(1.0);
            let k = (w / whole).min(1.0);
            let part = ui::text_width(g, &self.text, &big) * k;
            ui::text(c, g, &self.text, end, top, &big, part);
            end += part;
            if self.composing() {
                let style = ui::bold(22.0, ui::YELLOW);
                let part = ui::text_width(g, &self.preedit, &style) * k;
                ui::text(c, g, &self.preedit, end, top, &style, part);
                c.fill(end, y + 38.0, part, 1.5, ui::YELLOW);
                end += part;
            }
        }
        let cursor = (end + 3.0, y + 10.0, 2.0, 26.0);
        if ((self.typed.elapsed().as_secs_f32() / BLINK_S) as u32).is_multiple_of(2) {
            c.fill(cursor.0, cursor.1, cursor.2, cursor.3, ui::YELLOW);
        }
        c.rect(cursor.0, cursor.1, cursor.2, cursor.3)
    }
}

/// 日本語入力を使えるようにし、候補を欄の下に出す。`cursor` は [`TextField::draw`] が返した場所
pub fn ime(field: Rect, cursor: Rect) -> egui::output::IMEOutput {
    egui::output::IMEOutput {
        purpose: egui::IMEPurpose::Normal,
        rect: field,
        cursor_rect: cursor,
        should_interrupt_composition: false,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn text(s: &str) -> Event {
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
        let mut b = TextField::new("", 80);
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
        assert_eq!(b.word().chars().count(), 80);
        // 初めから入れておく字も同じ
        assert_eq!(TextField::new("abcdef", 4).word(), "abcd");
        // 先頭の空白は受け取らない
        let mut c = TextField::new("", 80);
        assert!(!c.feed(&[text(" ")]));
        c.feed(&[text("a"), text(" "), text("b")]);
        assert_eq!(c.word(), "a b");
    }

    #[test]
    fn japanese_input_shows_before_it_is_fixed() {
        let mut b = TextField::new("", 80);
        b.feed(&[text("あ")]);
        assert!(b.feed(&[preedit("せんぼん")]));
        assert_eq!(b.word(), "あせんぼん");
        assert!(b.composing());
        // 変換しているあいだの Backspace は、日本語入力のほうの操作
        assert!(!b.feed(&[key(Key::Backspace, false)]));
        assert!(b.feed(&[preedit("千本")]));
        // 決めても、見えている言葉が同じなら変わっていない
        assert!(!b.feed(&[preedit(""), Event::Ime(ImeEvent::Commit("千本".to_owned()))]));
        assert_eq!(b.word(), "あ千本");
        assert!(!b.composing());
    }
}
