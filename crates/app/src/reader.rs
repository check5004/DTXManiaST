//! 読むための板（アップデートの変更点、キーとパッドの一覧）。タイトルと設定の画面の上に重ね、長い文を上下に送って読む。
//!
//! HT / LT・↑↓・ホイールで送り、LC・Esc・板の外を押すと閉じる。決めることがある板（アップデートの前）だけ、
//! 下にボタンを出す。

use std::time::Instant;

use dtx::DrumLane;
use egui::Color32;
use i18n::t;

use crate::gfx::{Canvas, Gfx, Press};
use crate::settings_ui::{self as ui, Pad, bold, plain};
use crate::sfx::Se;
use crate::text::Style;

/// 板の左上と大きさ
const PANEL: (f32, f32, f32, f32) = (140.0, 40.0, 1000.0, 634.0);
/// 文を出す所の左の端、上の端、幅（右の端に、送った位置の棒を置く）
const LEFT: f32 = PANEL.0 + 36.0;
const TOP: f32 = PANEL.1 + 76.0;
const WIDTH: f32 = PANEL.2 - 72.0 - 22.0;
/// 文を出す所の下の端（ボタンの無い板と、ある板）
const BOTTOM: f32 = PANEL.1 + PANEL.3 - 20.0;
const BUTTON_H: f32 = 44.0;
const BOTTOM_WITH_BUTTONS: f32 = PANEL.1 + PANEL.3 - BUTTON_H - 38.0;
/// 1 回で送る高さ（3 行ほど）
const STEP: f32 = 76.0;
/// キーの一覧の、パッドの列とすることの列の左の端（文の左の端から）
const PADS_X: f32 = 230.0;
const DOES_X: f32 = 380.0;

/// 操作 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    /// キーの名前。「/」「+」「×2」は、キーの形にせずそのまま間に書く
    pub keys: Vec<String>,
    pub pads: Vec<DrumLane>,
    /// パッドは続けて 2 回叩く
    pub twice: bool,
    /// すること
    pub does: String,
}

/// 板に並べるもの（上から）
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// 大きな区切り（バージョン、画面の名前）
    Heading(String),
    /// 点を付けた、目立たせる行
    Lead(String),
    /// [`Part::Lead`] の下に続く文
    Text(String),
    /// 1 つ下げて点を付けた文
    Point(String),
    /// 操作の並びの下に添える文
    Note(String),
    /// 操作 1 つ（キー、電子ドラムのパッド、すること）
    Action(Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Up,
    Down,
    PageUp,
    PageDown,
    Decide,
    Cancel,
}

/// 板を閉じるとき、何をして閉じるか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Close,
    /// ボタンの操作（アップデート）に進む
    Go,
}

/// 折り返して、置く高さを決めた 1 行
struct Line {
    /// 文を出す所の一番上からの高さ
    y: f32,
    h: f32,
    ink: Ink,
}

enum Ink {
    /// 左からの幅、文、文字の形、前に付ける点（左からの幅と色）
    Text(f32, String, Style, Option<(f32, Color32)>),
    Heading(String),
    Action(Action),
}

pub struct Reader {
    title: String,
    /// 題の右に添える文
    side: String,
    /// 決めて進めるときのボタンの文（無ければ、読んで閉じるだけ）
    go: Option<&'static str>,
    parts: Vec<Part>,
    lines: Option<Vec<Line>>,
    /// 並べた文の高さ
    height: f32,
    /// 今の位置と、送る先
    scroll: f32,
    target: f32,
    drawn: Instant,
}

impl Reader {
    pub fn new(title: String, side: String, parts: Vec<Part>, go: Option<&'static str>) -> Self {
        Self {
            title,
            side,
            go,
            parts,
            lines: None,
            height: 0.0,
            scroll: 0.0,
            target: 0.0,
            drawn: Instant::now(),
        }
    }

    fn bottom(&self) -> f32 {
        if self.go.is_some() {
            BOTTOM_WITH_BUTTONS
        } else {
            BOTTOM
        }
    }

    /// 一番下まで送ったときの位置
    fn end(&self) -> f32 {
        (self.height - (self.bottom() - TOP)).max(0.0)
    }

    /// 鳴らす音と、閉じるなら何をして閉じるか
    pub fn input(&mut self, input: Input) -> (Option<Se>, Option<Done>) {
        let page = self.bottom() - TOP - STEP / 2.0;
        let by = match input {
            Input::Up => -STEP,
            Input::Down => STEP,
            Input::PageUp => -page,
            Input::PageDown => page,
            Input::Decide if self.go.is_some() => return (Some(Se::Decide), Some(Done::Go)),
            Input::Decide | Input::Cancel => return (Some(Se::Cancel), Some(Done::Close)),
        };
        let to = (self.target + by).clamp(0.0, self.end());
        let moved = (to - self.target).abs() > 0.5;
        self.target = to;
        (moved.then_some(Se::Move), None)
    }

    /// 板のボタンか、板の外を押した
    pub fn press(&mut self, press: Press) -> (Option<Se>, Option<Done>) {
        match press {
            Press::Start => self.input(Input::Decide),
            Press::Outside | Press::Row(_) => self.input(Input::Cancel),
            _ => (None, None),
        }
    }

    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx) {
        let (px, py, pw, ph) = PANEL;
        c.cover(Color32::from_black_alpha(170));
        g.block(Press::Outside);
        g.clickable(PANEL, Press::Nothing);
        ui::pick_panel(c, px, py, pw, ph);
        let side = plain(17.0, ui::DIM);
        let side_w = ui::text_width(g, &self.side, &side);
        let right = px + pw - 36.0;
        ui::text_right(c, g, &self.side, right, py + 32.0, &side, 400.0);
        let title_w = pw - 72.0 - side_w - 20.0;
        ui::text(
            c,
            g,
            &self.title,
            LEFT,
            py + 24.0,
            &bold(26.0, ui::TEXT),
            title_w,
        );
        if self.lines.is_none() {
            let (lines, height) = lay_out(g, &self.parts);
            self.lines = Some(lines);
            self.height = height;
        }
        let k = 1.0 - (-self.drawn.elapsed().as_secs_f32().min(0.1) * 22.0).exp();
        self.drawn = Instant::now();
        self.scroll += (self.target - self.scroll) * k;
        if (self.target - self.scroll).abs() < 0.5 {
            self.scroll = self.target;
        }
        self.draw_lines(c, g);
        self.draw_bar(c);
        self.draw_buttons(c, g);
        let up_down: ui::Hint<'_> = (&[Pad::HT, Pad::LT], t("Scroll (↑ ↓)", "上下に送る（↑↓）"));
        match self.go {
            Some(go) => {
                let go = format!("{go}{}", t(" (Enter)", "（Enter）"));
                let close = t("Not Now (Esc)", "あとにする（Esc）");
                ui::legend(
                    c,
                    g,
                    &[up_down, (&[Pad::CY, Pad::RD], &go), (&[Pad::LC], close)],
                );
            }
            None => ui::legend(
                c,
                g,
                &[up_down, (&[Pad::LC], t("Close (Esc)", "閉じる（Esc）"))],
            ),
        }
    }

    fn draw_lines(&self, c: &Canvas, g: &mut Gfx) {
        let bottom = self.bottom();
        let c = &c.with_clip(c.rect(PANEL.0, TOP, PANEL.2, bottom - TOP));
        for line in self.lines.iter().flatten() {
            let y = TOP + line.y - self.scroll;
            if y + line.h < TOP || y > bottom {
                continue;
            }
            match &line.ink {
                Ink::Text(indent, text, style, dot) => {
                    if let Some((x, color)) = dot {
                        ui::dot(c, LEFT + x, y + line.h / 2.0, 3.0, *color);
                    }
                    ui::text(c, g, text, LEFT + indent, y, style, WIDTH - indent);
                }
                Ink::Heading(text) => {
                    let style = bold(20.0, ui::YELLOW);
                    let w = ui::text(c, g, text, LEFT, y, &style, WIDTH);
                    let x = LEFT + w + 14.0;
                    let line_y = y + line.h / 2.0;
                    c.fill(x, line_y, LEFT + WIDTH - x, 1.0, ui::PANEL_LINE);
                }
                Ink::Action(a) => draw_action(c, g, a, y),
            }
        }
    }

    /// 送った位置の棒（右の端）と、まだ下に続くときの印
    fn draw_bar(&self, c: &Canvas) {
        let end = self.end();
        if end <= 0.0 {
            return;
        }
        let view = self.bottom() - TOP;
        let x = PANEL.0 + PANEL.2 - 22.0;
        ui::round_fill(c, x, TOP, 5.0, view, 2.5, Color32::from_white_alpha(24));
        let h = (view * view / self.height).max(36.0);
        let y = TOP + (view - h) * (self.scroll / end).clamp(0.0, 1.0);
        ui::round_fill(c, x, y, 5.0, h, 2.5, Color32::from_white_alpha(130));
    }

    fn draw_buttons(&self, c: &Canvas, g: &mut Gfx) {
        let Some(go) = self.go else {
            return;
        };
        let right = PANEL.0 + PANEL.2 - 36.0;
        let y = PANEL.1 + PANEL.3 - BUTTON_H - 20.0;
        let (go_w, later_w, gap) = (280.0, 190.0, 14.0);
        let x = right - go_w;
        g.clickable((x, y, go_w, BUTTON_H), Press::Start);
        ui::selection(c, x, y, go_w, BUTTON_H, 1.0);
        let style = bold(18.0, ui::YELLOW);
        ui::text_center(c, g, go, x + go_w / 2.0, y + 10.0, &style, go_w - 20.0);
        let x = x - gap - later_w;
        g.clickable((x, y, later_w, BUTTON_H), Press::Row(0));
        ui::round_fill(
            c,
            x,
            y,
            later_w,
            BUTTON_H,
            4.0,
            Color32::from_white_alpha(18),
        );
        let later = t("Not Now", "あとにする");
        let style = bold(17.0, ui::TEXT);
        ui::text_center(
            c,
            g,
            later,
            x + later_w / 2.0,
            y + 11.0,
            &style,
            later_w - 20.0,
        );
    }
}

/// 操作 1 つを、キー、パッド、することの順に書く
fn draw_action(c: &Canvas, g: &mut Gfx, a: &Action, y: f32) {
    draw_keys(c, g, &a.keys, LEFT, y);
    let mut x = LEFT + PADS_X;
    for &lane in &a.pads {
        ui::round_fill(c, x, y + 3.0, 40.0, 22.0, 11.0, ui::lane_color(lane));
        let name = bold(14.0, Color32::BLACK);
        ui::text_center(c, g, lane.name(), x + 20.0, y + 5.0, &name, 40.0);
        x += 46.0;
    }
    if a.twice {
        ui::text(c, g, "×2", x, y + 4.0, &plain(15.0, ui::DIM), 40.0);
    }
    let (x, w) = (LEFT + DOES_X, WIDTH - DOES_X);
    ui::text(c, g, &a.does, x, y + 3.0, &plain(17.0, ui::TEXT), w);
}

/// キーの名前を、キーの形の札で並べる（「+」と「/」と「×2」は、札にせずそのまま書く）
fn draw_keys(c: &Canvas, g: &mut Gfx, keys: &[String], x: f32, y: f32) {
    let cap = bold(14.0, Color32::from_rgb(20, 18, 26));
    let mark = plain(15.0, ui::DIM);
    let mut x = x;
    for key in keys {
        if matches!(key.as_str(), "+" | "/" | "×2") {
            x += ui::text(c, g, key, x, y + 4.0, &mark, 40.0) + 6.0;
            continue;
        }
        let w = (ui::text_width(g, key, &cap) + 14.0).max(26.0);
        ui::round_fill(
            c,
            x,
            y + 3.0,
            w,
            23.0,
            4.0,
            Color32::from_rgb(226, 224, 236),
        );
        ui::text_center(c, g, key, x + w / 2.0, y + 5.0, &cap, w);
        x += w + 6.0;
    }
}

/// 文を折り返して、上から並べる
fn lay_out(g: &mut Gfx, parts: &[Part]) -> (Vec<Line>, f32) {
    let mut lines = Vec::new();
    let mut y = 0.0;
    for part in parts {
        // 行のまとまりの前の間、左の端、1 行の高さ、文字、点
        let (gap, indent, h, style, dot, text) = match part {
            Part::Heading(text) => {
                y += if y > 0.0 { 26.0 } else { 0.0 };
                lines.push(Line {
                    y,
                    h: 28.0,
                    ink: Ink::Heading(text.clone()),
                });
                y += 28.0;
                continue;
            }
            Part::Action(action) => {
                lines.push(Line {
                    y: y + 4.0,
                    h: 30.0,
                    ink: Ink::Action(action.clone()),
                });
                y += 34.0;
                continue;
            }
            Part::Lead(text) => (
                12.0,
                18.0,
                27.0,
                bold(18.0, ui::TEXT),
                Some((5.0, ui::MAGENTA)),
                text,
            ),
            Part::Text(text) => (0.0, 18.0, 25.0, plain(16.0, ui::DIM), None, text),
            Part::Note(text) => (10.0, 0.0, 25.0, plain(16.0, ui::DIM), None, text),
            Part::Point(text) => (
                2.0,
                38.0,
                25.0,
                plain(16.0, ui::DIM),
                Some((25.0, ui::MUTED)),
                text,
            ),
        };
        y += gap;
        let mut dot = dot;
        for row in g.texts.wrap(text, style.px, WIDTH - indent) {
            lines.push(Line {
                y,
                h,
                ink: Ink::Text(indent, row, style, dot.take()),
            });
            y += h;
        }
    }
    (lines, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(height: f32, go: Option<&'static str>) -> Reader {
        Reader {
            height,
            ..Reader::new(String::new(), String::new(), Vec::new(), go)
        }
    }

    #[test]
    fn it_scrolls_between_the_ends() {
        let view = BOTTOM - TOP;
        let mut r = reader(view + 100.0, None);
        assert_eq!(r.input(Input::Up), (None, None));
        assert_eq!(r.input(Input::Down), (Some(Se::Move), None));
        assert_eq!(r.input(Input::Down), (Some(Se::Move), None));
        assert_eq!(r.target, 100.0);
        assert_eq!(r.input(Input::Down), (None, None));
        r.input(Input::PageUp);
        assert_eq!(r.target, 0.0);
        // 全部が収まっていれば動かない
        let mut r = reader(view, None);
        assert_eq!(r.input(Input::PageDown), (None, None));
    }

    #[test]
    fn deciding_goes_on_only_with_a_button() {
        let close = (Some(Se::Cancel), Some(Done::Close));
        let mut read = reader(0.0, None);
        assert_eq!(read.input(Input::Decide), close);
        assert_eq!(read.press(Press::Outside), close);
        let mut ask = reader(0.0, Some("Update Now"));
        let go = (Some(Se::Decide), Some(Done::Go));
        assert_eq!(ask.input(Input::Decide), go);
        assert_eq!(ask.press(Press::Start), go);
        assert_eq!(ask.press(Press::Row(0)), close);
        assert_eq!(ask.input(Input::Cancel), close);
        assert_eq!(ask.press(Press::Nothing), (None, None));
    }

    #[test]
    fn it_stays_above_the_help_bar() {
        const { assert!(PANEL.1 + PANEL.3 < ui::LEGEND_Y) };
        const { assert!(BOTTOM_WITH_BUTTONS < BOTTOM) };
    }
}
