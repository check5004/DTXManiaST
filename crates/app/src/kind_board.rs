//! 曲を始める前に、特殊な音（スプラッシュ・チャイナ・クラップなど）を叩くか自動で鳴らすかを選ぶ板。
//! 読み込みの画面の右に出す（2026-12-02 ユーザーが見本 https://claude.ai/artifact/Htuuz2CfEXHFM2f5KG5VDv
//! から「A 読み込みの画面」を選んだ）。曲を読みながら選べるので、待つ時間は増えない。
//!
//! 板にはその曲にある種類だけを、数と置かれたレーン付きで並べる。最初は「この設定で始める」を選んだ状態にして、
//! 変えなければ CY を 1 回叩くだけで始まる。選んだ扱いは種類ごとに覚えて、ほかの曲でも使う。

use egui::Color32;
use i18n::t;

use crate::gfx::{Canvas, Gfx, Opt, src};
use crate::kind_look::{self, KindLook};
use crate::settings_ui::{
    self as ui, DIM, MAGENTA, MUTED, ORANGE, PANEL_LINE, STRONG, TEXT, bold, glow, plain,
};
use crate::sound_kinds::{self, KindCount};
use dtx::{DrumLane, SoundKind};

/// 板の左と幅（読み込みの画面の右。曲名とアーティストはその左に収める）
pub const X: f32 = 850.0;
pub const W: f32 = 400.0;
const TOP: f32 = 40.0;
/// 板の下の端の限り（画面の下の案内の帯の上）
const BOTTOM_LIMIT: f32 = 682.0;

/// 板の操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardInput {
    Up,
    Down,
    Left,
    Right,
    Decide,
}

/// 操作の結果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardResult {
    /// カーソルを動かした
    Moved,
    /// 扱いを切り替えた
    Changed,
    /// 「この設定で始める」を決めた
    Start(Choice),
}

/// 板で選んだもの
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// この曲にある種類と、自動で鳴らすか
    pub kinds: Vec<(SoundKind, bool)>,
    /// 次からも曲を始める前に聞くか
    pub ask: bool,
}

/// 特殊な音の扱いを選ぶ板
#[derive(Debug, Clone)]
pub struct KindBoard {
    counts: Vec<KindCount>,
    /// `counts` の種類ごとに、自動で鳴らすか
    auto: Vec<bool>,
    /// 次からは聞かずにこの設定で始める
    dont_ask: bool,
    /// 選んでいる行（種類の行、「次からは聞かずに」、「この設定で始める」の順）
    cursor: usize,
    /// 特殊な音の音符の見た目の設定（行の左に、演奏の画面と同じ音符の絵を出す）
    look: KindLook,
}

impl KindBoard {
    /// `counts` はこの曲にある種類、`auto_kinds` は今の設定で自動にしている種類、`ask` は今の「曲を始める前に聞く」、
    /// `look` は設定の特殊な音の音符の見た目
    pub fn new(
        counts: Vec<KindCount>,
        auto_kinds: &[SoundKind],
        ask: bool,
        look: KindLook,
    ) -> Self {
        let auto = counts
            .iter()
            .map(|c| auto_kinds.contains(&c.kind))
            .collect();
        let cursor = counts.len() + 1;
        Self {
            counts,
            auto,
            dont_ask: !ask,
            cursor,
            look,
        }
    }

    /// この曲にある種類
    pub fn counts(&self) -> &[KindCount] {
        &self.counts
    }

    fn rows(&self) -> usize {
        self.counts.len() + 2
    }

    fn dont_ask_row(&self) -> usize {
        self.counts.len()
    }

    fn start_row(&self) -> usize {
        self.counts.len() + 1
    }

    /// 選んだもの
    pub fn choice(&self) -> Choice {
        Choice {
            kinds: self
                .counts
                .iter()
                .zip(&self.auto)
                .map(|(c, &a)| (c.kind, a))
                .collect(),
            ask: !self.dont_ask,
        }
    }

    pub fn input(&mut self, input: BoardInput) -> Option<BoardResult> {
        let row = self.cursor;
        match input {
            BoardInput::Up | BoardInput::Down => {
                let to = if input == BoardInput::Up {
                    row.saturating_sub(1)
                } else {
                    (row + 1).min(self.rows() - 1)
                };
                (to != row).then(|| {
                    self.cursor = to;
                    BoardResult::Moved
                })
            }
            _ if row == self.start_row() => {
                (input == BoardInput::Decide).then(|| BoardResult::Start(self.choice()))
            }
            _ if row == self.dont_ask_row() => {
                self.dont_ask = !self.dont_ask;
                Some(BoardResult::Changed)
            }
            _ => {
                let a = self.auto.get_mut(row)?;
                *a = !*a;
                Some(BoardResult::Changed)
            }
        }
    }

    /// 種類の行の高さ（3 つまでは扱いの説明も行に出し、それより多ければ詰める）
    fn kind_row_h(&self) -> f32 {
        if self.counts.len() <= 3 { 58.0 } else { 40.0 }
    }

    pub fn draw(&self, c: &Canvas, g: &mut Gfx) {
        let x = X;
        let inner = x + 18.0;
        let right = x + W - 18.0;
        let row_h = self.kind_row_h();
        let main_h = 74.0 + row_h * self.counts.len() as f32 + 14.0 + 42.0 + 58.0;
        ui::pick_panel(c, x, TOP, W, main_h);
        ui::text(
            c,
            g,
            t("This Song's Special Sounds", "この曲の特殊な音"),
            inner + 4.0,
            TOP + 12.0,
            &bold(19.0, TEXT),
            W - 40.0,
        );
        ui::text(
            c,
            g,
            t(
                "Play them yourself, or let them play automatically?",
                "叩くか、自動で鳴らすかを選んでください",
            ),
            inner + 4.0,
            TOP + 42.0,
            &plain(13.0, DIM),
            W - 40.0,
        );
        let mut y = TOP + 70.0;
        for (i, (count, &auto)) in self.counts.iter().zip(&self.auto).enumerate() {
            let sel = self.cursor == i;
            if sel {
                ui::selection(c, inner - 8.0, y, right - inner + 16.0, row_h - 6.0, 1.0);
            }
            note_icon(c, g, self.look, count, auto, inner, y + 16.0);
            let name_x = inner + ICON_W + 8.0;
            let name_w = ui::text(
                c,
                g,
                sound_kinds::label(count.kind),
                name_x,
                y + 5.0,
                &bold(17.0, TEXT),
                150.0,
            );
            ui::text(
                c,
                g,
                &sound_kinds::where_text(count),
                name_x + 8.0 + name_w,
                y + 10.0,
                &plain(12.0, MUTED),
                right - 110.0 - (name_x + 8.0 + name_w),
            );
            value(c, g, right, y + 5.0, sound_kinds::how(auto), !auto, sel);
            if row_h > 50.0 {
                ui::text(
                    c,
                    g,
                    how_short(count.kind, auto),
                    name_x,
                    y + 31.0,
                    &plain(12.0, DIM),
                    right - inner - 14.0,
                );
            }
            y += row_h;
        }
        c.fill(inner, y + 4.0, right - inner, 1.0, PANEL_LINE);
        y += 14.0;
        let sel = self.cursor == self.dont_ask_row();
        if sel {
            ui::selection(c, inner - 8.0, y, right - inner + 16.0, 36.0, 1.0);
        }
        ui::text(
            c,
            g,
            t("Don't Ask Next Time", "次からは聞かずにこの設定で始める"),
            inner + 4.0,
            y + 8.0,
            &plain(15.0, TEXT),
            right - inner - 110.0,
        );
        let on_off = if self.dont_ask { "ON" } else { "OFF" };
        value(c, g, right, y + 8.0, on_off, false, sel);
        y += 42.0;
        // 「この設定で始める」（選んでいなくても押せる形に見せる）
        let (bx, bw, bh) = (inner - 8.0, right - inner + 16.0, 44.0);
        if self.cursor == self.start_row() {
            ui::selection(c, bx, y + 4.0, bw, bh, 1.0);
            ui::text_center(
                c,
                g,
                t("Start with These Settings", "この設定で始める"),
                bx + bw / 2.0,
                y + 15.0,
                &glow(17.0),
                bw - 20.0,
            );
        } else {
            ui::round_frame(c, bx, y + 4.0, bw, bh, 3.0, 1.5, ORANGE.gamma_multiply(0.6));
            ui::text_center(
                c,
                g,
                t("Start with These Settings", "この設定で始める"),
                bx + bw / 2.0,
                y + 15.0,
                &plain(17.0, TEXT),
                bw - 20.0,
            );
        }
        // 選んでいる行の説明（板の下）
        let (title, body) = self.help();
        let top = TOP + main_h + 6.0;
        let body_style = plain(12.5, DIM);
        let lines = g.texts.wrap(&body, body_style.px, W - 40.0).len() as f32;
        let h = (44.0 + lines * 19.0).min(BOTTOM_LIMIT - top);
        if h < 40.0 {
            return;
        }
        ui::pick_panel(c, x, top, W, h);
        ui::text(
            c,
            g,
            title,
            inner + 4.0,
            top + 12.0,
            &bold(14.0, TEXT),
            W - 40.0,
        );
        ui::paragraph(
            c,
            g,
            &body,
            inner + 4.0,
            top + 36.0,
            W - 40.0,
            19.0,
            top + h,
            &body_style,
        );
    }

    /// 選んでいる行の名前と説明
    fn help(&self) -> (&'static str, String) {
        let row = self.cursor;
        if row == self.start_row() {
            let body = t(
                "You can change these later in Settings > Auto & Grouping > Special Sounds.",
                "あとで 設定 ＞ 自動・叩き分け ＞ 特殊な音 でも変えられます。",
            )
            .to_owned();
            return (t("Start with These Settings", "この設定で始める"), body);
        }
        if row == self.dont_ask_row() {
            return (
                t("Don't Ask Next Time", "次からは聞かずにこの設定で始める"),
                t(
                    "When ON, songs with special sounds start right away with these settings. To choose again, hit HH twice on the loading screen (Tab on the keyboard).",
                    "ON にすると、次からは特殊な音がある曲もこの設定ですぐ始めます。選び直すときは、読み込みの画面で HH を 2 回叩きます（キーボードは Tab）。",
                )
                .to_owned(),
            );
        }
        let (count, auto) = (&self.counts[row], self.auto[row]);
        (
            sound_kinds::label(count.kind),
            how_long(count.kind, auto).to_owned(),
        )
    }
}

/// 行の右の値（◂ 叩く ▸）。`strong` は叩くの緑
fn value(c: &Canvas, g: &mut Gfx, right: f32, y: f32, s: &str, strong: bool, sel: bool) {
    let style = if sel {
        glow(16.0)
    } else if strong {
        bold(16.0, STRONG)
    } else {
        bold(16.0, TEXT)
    };
    let w = ui::text_width(g, s, &style).min(80.0);
    let arrow = if sel { ORANGE } else { MUTED };
    ui::triangle(c, right - 4.0, y + 10.0, 8.0, 1, arrow);
    ui::text_right(c, g, s, right - 14.0, y, &style, 80.0);
    ui::triangle(c, right - 24.0 - w, y + 10.0, 8.0, -1, arrow);
}

/// 行の中に出す、扱いの短い説明
fn how_short(kind: SoundKind, auto: bool) -> &'static str {
    match (auto, kind.is_cymbal()) {
        (true, _) => t(
            "Plays by itself and doesn't count",
            "自動で鳴らす（判定に入れない）",
        ),
        (false, true) => t(
            "Hit it on an extra cymbal or its lane's pad",
            "追加のシンバルか、置かれたレーンのパッドで",
        ),
        (false, false) => t(
            "Hit it on its lane's pad or an assigned pad",
            "置かれたレーンのパッドか、割り当てたパッドで",
        ),
    }
}

/// 板の下に出す、扱いの説明
fn how_long(kind: SoundKind, auto: bool) -> &'static str {
    match (auto, kind.is_cymbal()) {
        (true, _) => t(
            "Auto: the sound plays by itself and doesn't count toward your score. Change it with CY or RD.",
            "自動: 音だけ自動で鳴らし、判定に入れません。CY か RD で切り替えます。",
        ),
        (false, true) => t(
            "Play: hit them on an extra cymbal assigned to this sound in Input, or on the pad of their lane. Change it with CY or RD.",
            "叩く: 入力でこの音に割り当てた追加のシンバルか、置かれたレーンのパッドで叩きます。CY か RD で切り替えます。",
        ),
        (false, false) => t(
            "Play: hit them on the pad of their lane, or on a pad assigned to this sound in Input. Change it with CY or RD.",
            "叩く: 置かれたレーンのパッドか、入力でこの音に割り当てたパッドで叩きます。CY か RD で切り替えます。",
        ),
    }
}

/// 行の左の音符の絵の幅と、大きさ（演奏の画面の音符の 0.8 倍。一番広い CY のチップが収まる）
const ICON_SCALE: f32 = 0.8;
const ICON_W: f32 = 74.0 * ICON_SCALE;

/// 種類 `count` の音符を、演奏の画面と同じ絵で小さく描く（左の `x` から幅 [`ICON_W`]、真ん中の高さ `cy`）。
/// 一番多いレーンのチップから作る。自動で鳴らす種類は薄く（叩かない音符と分かるように）
fn note_icon(c: &Canvas, g: &Gfx, look: KindLook, count: &KindCount, auto: bool, x: f32, cy: f32) {
    let lane = count.lanes.first().copied().unwrap_or(DrumLane::CY);
    let (sx, w) = kind_look::lane_src(lane);
    let (tex, top) = match look.row(count.kind) {
        Some(top) => (crate::play_view::kind_tex(g), top),
        None => (g.skin.tex("Graphics/7_chips_drums.png"), 0.0),
    };
    let Some(tex) = tex else {
        return;
    };
    // チップの絵は高さ 64 ドットの真ん中にある
    c.draw_opt(
        &tex,
        x + (ICON_W - w * ICON_SCALE) / 2.0,
        cy - 32.0 * ICON_SCALE,
        Opt {
            src: Some(src(sx, top, w, 64.0)),
            sx: ICON_SCALE,
            sy: ICON_SCALE,
            alpha: if auto { 0.35 } else { 1.0 },
            ..Default::default()
        },
    );
}

/// 種類の色（曲名の下の 1 行に出す印。スプラッシュとチャイナは演奏の画面の音符と同じ白と橙）
pub fn kind_color(kind: SoundKind) -> Color32 {
    match kind {
        SoundKind::Splash => kind_look::SPLASH_COLOR,
        SoundKind::China => kind_look::CHINA_COLOR,
        SoundKind::Cowbell => Color32::from_rgb(255, 214, 90),
        SoundKind::Clap => Color32::from_rgb(214, 210, 226),
        SoundKind::Tambourine => Color32::from_rgb(140, 230, 150),
        SoundKind::Shaker => Color32::from_rgb(200, 160, 255),
        SoundKind::Percussion => MAGENTA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtx::DrumLane;

    fn counts() -> Vec<KindCount> {
        vec![
            KindCount {
                kind: SoundKind::China,
                notes: 48,
                lanes: vec![DrumLane::CY],
            },
            KindCount {
                kind: SoundKind::Clap,
                notes: 32,
                lanes: vec![DrumLane::HT],
            },
        ]
    }

    #[test]
    fn starting_right_away_keeps_the_settings() {
        // 最初は「この設定で始める」を選んでいて、CY 1 回で始まる
        let mut b = KindBoard::new(counts(), &[SoundKind::Clap], true, KindLook::Both);
        assert_eq!(
            b.input(BoardInput::Decide),
            Some(BoardResult::Start(Choice {
                kinds: vec![(SoundKind::China, false), (SoundKind::Clap, true)],
                ask: true,
            }))
        );
    }

    #[test]
    fn rows_are_changed_with_the_pads() {
        let mut b = KindBoard::new(counts(), &[], true, KindLook::Both);
        // 上へ 2 つでクラップ、切り替えて自動に
        assert_eq!(b.input(BoardInput::Up), Some(BoardResult::Moved));
        assert_eq!(b.input(BoardInput::Up), Some(BoardResult::Moved));
        assert_eq!(b.input(BoardInput::Decide), Some(BoardResult::Changed));
        // 一番上より上へは動かない
        assert_eq!(b.input(BoardInput::Up), Some(BoardResult::Moved));
        assert_eq!(b.input(BoardInput::Up), None);
        // 「次からは聞かずに」を ON にして始める
        for _ in 0..2 {
            b.input(BoardInput::Down);
        }
        assert_eq!(b.input(BoardInput::Right), Some(BoardResult::Changed));
        b.input(BoardInput::Down);
        assert_eq!(b.input(BoardInput::Down), None);
        // 「この設定で始める」の行では左右は効かない
        assert_eq!(b.input(BoardInput::Left), None);
        assert_eq!(
            b.input(BoardInput::Decide),
            Some(BoardResult::Start(Choice {
                kinds: vec![(SoundKind::China, false), (SoundKind::Clap, true)],
                ask: false,
            }))
        );
    }
}
