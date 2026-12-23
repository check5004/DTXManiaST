//! 選曲に曲が 1 つも無いときの案内。曲の入れ方と、曲が無くてもできること、戻り方を選べるようにする
//! （空の一覧だけでは、初めての人がそこで行き止まりになる）。

use egui::{Color32, Pos2, Rect, pos2, vec2};
use i18n::{t, tf};

use crate::gfx::{Canvas, Gfx};
use crate::select_hud::{ENTER, ESC, Hint, UP_DOWN};
use crate::settings_ui::{self as ui, Pad};
use crate::sfx::Se;

const X: f32 = 664.0;
const Y: f32 = 158.0;
const W: f32 = 588.0;
const H: f32 = 416.0;
/// 選ぶ行の左の端、一番上の行の上の端、幅、高さ、次の行までの間
const ROW_X: f32 = X + 22.0;
const ROW_Y: f32 = Y + 136.0;
const ROW_W: f32 = W - 44.0;
const ROW_H: f32 = 48.0;
const ROW_STEP: f32 = 55.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// 曲のフォルダを選ぶ
    Folder,
    /// 他の DTXMania から引き継ぐ
    Import,
    /// 基礎練習の画面へ
    Drills,
    Title,
}

const CHOICES: [Choice; 4] = [
    Choice::Folder,
    Choice::Import,
    Choice::Drills,
    Choice::Title,
];

impl Choice {
    fn name(self) -> &'static str {
        match self {
            Choice::Folder => t("Choose a Song Folder", "曲のフォルダを選ぶ"),
            Choice::Import => t("Import from Other DTXMania", "他の DTXMania から引き継ぐ"),
            Choice::Drills => t("Practice Drills", "基礎練習をする"),
            Choice::Title => t("Back to Title", "タイトルへ戻る"),
        }
    }

    fn note(self) -> &'static str {
        match self {
            Choice::Folder => t(
                "A folder with DTX songs in it",
                "DTX の曲が入っているフォルダ",
            ),
            Choice::Import => t("Song folders and settings", "曲のフォルダと設定"),
            Choice::Drills => t("No songs needed", "曲が無くても遊べます"),
            Choice::Title => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Up,
    Down,
    Decide,
}

/// 案内の、選んでいる行
#[derive(Debug, Default)]
pub struct NoSongs {
    row: usize,
}

impl NoSongs {
    /// 鳴らす音と、決めたもの
    pub fn input(&mut self, input: Input) -> (Option<Se>, Option<Choice>) {
        match input {
            Input::Up if self.row > 0 => self.row -= 1,
            Input::Down if self.row + 1 < CHOICES.len() => self.row += 1,
            Input::Up | Input::Down => return (None, None),
            Input::Decide => {
                let choice = CHOICES[self.row];
                let se = match choice {
                    Choice::Title => Se::Cancel,
                    _ => Se::Decide,
                };
                return (Some(se), Some(choice));
            }
        }
        (Some(Se::Move), None)
    }

    /// 押した所（NX の座標）の行を決める
    pub fn click(&mut self, p: Pos2) -> (Option<Se>, Option<Choice>) {
        match (0..CHOICES.len()).find(|&i| row_rect(i).contains(p)) {
            Some(i) => {
                self.row = i;
                self.input(Input::Decide)
            }
            None => (None, None),
        }
    }

    /// `folders` は探した曲のフォルダ
    pub fn draw(&self, c: &Canvas, g: &mut Gfx, folders: &[std::path::PathBuf]) {
        ui::pick_panel(c, X, Y, W, H);
        let left = X + 28.0;
        let right = X + W - 38.0;
        ui::text(
            c,
            g,
            t("No Songs Yet", "まだ曲がありません"),
            left,
            Y + 22.0,
            &ui::bold(26.0, ui::TEXT),
            W - 56.0,
        );
        ui::paragraph(
            c,
            g,
            t(
                "Drag and drop song folders or ZIP files onto this screen to add them. The ZIP files you download work as they are.",
                "曲のフォルダや ZIP を、この画面にドラッグ＆ドロップすると追加できます。ダウンロードした ZIP は、そのまま入れられます。",
            ),
            left,
            Y + 66.0,
            W - 56.0,
            25.0,
            ROW_Y,
            &ui::plain(16.0, ui::DIM),
        );
        for (i, choice) in CHOICES.into_iter().enumerate() {
            let y = ROW_Y + i as f32 * ROW_STEP;
            if i == self.row {
                ui::selection(c, ROW_X, y, ROW_W, ROW_H, 1.0);
            } else {
                c.fill(ROW_X, y, ROW_W, ROW_H, Color32::from_white_alpha(9));
            }
            let name = ui::bold(18.0, ui::TEXT);
            let note = ui::plain(14.0, ui::MUTED);
            let w = ui::text(c, g, choice.name(), ROW_X + 18.0, y + 11.0, &name, 330.0);
            let rest = right - (ROW_X + 18.0 + w) - 20.0;
            ui::text_right(c, g, choice.note(), right, y + 14.0, &note, rest);
        }
        let y = ROW_Y + CHOICES.len() as f32 * ROW_STEP + 8.0;
        c.fill(ROW_X, y, ROW_W, 1.0, Color32::from_white_alpha(40));
        let label = ui::plain(13.0, ui::MUTED);
        let value = ui::plain(14.0, ui::DIM);
        let Some(first) = folders.first() else {
            let none = t(
                "No song folders added yet",
                "曲のフォルダはまだ登録されていません",
            );
            ui::text(c, g, none, left, y + 14.0, &label, right - left);
            return;
        };
        let head = match folders.len() {
            1 => t("Searched folder", "探したフォルダ").to_owned(),
            n => tf!("Searched {n} folders", "探したフォルダ（{n} か所）"),
        };
        let w = ui::text(c, g, &head, left, y + 14.0, &label, 200.0) + 20.0;
        ui::text(
            c,
            g,
            &first.display().to_string(),
            left + w,
            y + 13.0,
            &value,
            right - left - w - 60.0,
        );
        ui::text_right(c, g, t("0 songs", "0 曲"), right, y + 13.0, &value, 60.0);
    }
}

fn row_rect(i: usize) -> Rect {
    Rect::from_min_size(pos2(ROW_X, ROW_Y + i as f32 * ROW_STEP), vec2(ROW_W, ROW_H))
}

/// 下に出す操作の説明
pub fn hints() -> Vec<Hint> {
    vec![
        Hint::new(&[Pad::HT, Pad::LT], UP_DOWN, t("Choose", "選ぶ")),
        Hint::new(&[Pad::CY], ENTER, t("Select", "決定")),
        Hint::new(&[Pad::LC], ESC, t("Back to Title", "タイトルへ戻る")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_stop_at_the_ends_and_decide() {
        let mut v = NoSongs::default();
        assert_eq!(v.input(Input::Up), (None, None));
        assert_eq!(
            v.input(Input::Decide),
            (Some(Se::Decide), Some(Choice::Folder))
        );
        for _ in 0..3 {
            assert_eq!(v.input(Input::Down), (Some(Se::Move), None));
        }
        assert_eq!(v.input(Input::Down), (None, None));
        assert_eq!(
            v.input(Input::Decide),
            (Some(Se::Cancel), Some(Choice::Title))
        );
    }

    #[test]
    fn clicking_a_row_decides_it() {
        let mut v = NoSongs::default();
        let drills = row_rect(2).center();
        assert_eq!(v.click(drills), (Some(Se::Decide), Some(Choice::Drills)));
        // 行の外では何もしない
        assert_eq!(v.click(pos2(100.0, 100.0)), (None, None));
        assert_eq!(v.click(pos2(X + 40.0, Y + 30.0)), (None, None));
    }
}
