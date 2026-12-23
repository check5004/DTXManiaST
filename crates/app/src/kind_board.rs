//! 曲を始める前に、特殊な音（スプラッシュ・チャイナ・クラップなど）を叩くか自動で鳴らすかを選ぶ板。
//! 読み込みの画面の右に出す（2026-12-02 ユーザーが見本 https://claude.ai/artifact/Htuuz2CfEXHFM2f5KG5VDv
//! から「A 読み込みの画面」を選んだ）。曲を読みながら選べるので、待つ時間は増えない。
//!
//! 板にはその曲にある種類だけを、数と置かれたレーン付きで並べる。最初は「この設定で始める」を選んだ状態にして、
//! 変えなければ CY を 1 回叩くだけで始まる。扱いは 叩く・追加レーン 1・追加レーン 2・自動 の 4 つ
//! （追加レーンは 2026-12-06 から）。選んだ扱いはこの曲（難易度すべて）に覚える。全部の曲の扱いは設定の画面で変える
//! （2026-12-09 ユーザー「この曲だけに使う ON/OFF、なんの話？」「いらねーよ」「設定にあるだろうが」で、
//! 全部の曲かこの曲だけかを選ぶ行をやめた）。
//!
//! 「次から聞かずに始める」は曲ごと（2026-12-07 ユーザー「曲ごとに設定されるイメージだったけど、全体になってる。
//! まだ未設定の曲はどうするん？」）。決めていない曲は、全体の設定が聞くなら今までどおり板を出す。
//! 全体の設定で聞かないときは、この行は出さない。

use egui::Color32;
use i18n::t;

use crate::gfx::{Canvas, Gfx, Opt, Press, src};
use crate::kind_look::{self, KindLook};
use crate::settings_ui::{
    self as ui, DIM, MAGENTA, MUTED, ORANGE, PANEL_LINE, STRONG, TEXT, bold, glow, plain,
};
use crate::sound_kinds::{self, KindCount, KindPlace, KindPlaces};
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
    /// この曲にある種類と、その扱い（この曲に覚える）
    pub kinds: Vec<(SoundKind, KindPlace)>,
    /// この曲を次から聞かずに始めるか（行を出していなければ None で、今のまま）
    pub dont_ask: Option<bool>,
}

/// 特殊な音の扱いを選ぶ板
#[derive(Debug, Clone)]
pub struct KindBoard {
    counts: Vec<KindCount>,
    /// `counts` の種類ごとの扱い
    places: Vec<KindPlace>,
    /// 譜面が追加レーンを決めている（説明に出す）
    chart_lanes: bool,
    /// この曲は次から聞かずに始める（全体の設定で聞かないなら None で、行を出さない）
    dont_ask: Option<bool>,
    /// 使う追加レーンの数（設定の「追加レーン」。選択肢に出す追加レーン）
    lanes: usize,
    /// 選んでいる行（種類の行、「この曲は次から聞かずに」、「この設定で始める」の順）
    cursor: usize,
    /// 特殊な音の音符の見た目の設定（行の左に、演奏の画面と同じ音符の絵を出す）
    look: KindLook,
}

/// 板を開くときの今の扱い
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardStart {
    /// この曲で使う扱い（この曲だけの扱い・譜面の追加レーン・全部の曲の設定から決めたもの）
    pub places: KindPlaces,
    /// 譜面が追加レーンを決めている
    pub chart_lanes: bool,
    /// この曲を次から聞かずに始めるか（全体の設定で聞かないなら None で、行を出さない）
    pub dont_ask: Option<bool>,
    /// 使う追加レーンの数（設定の「追加レーン」）
    pub lanes: usize,
}

impl KindBoard {
    /// `counts` はこの曲にある種類、`start` は今の扱い、`look` は設定の特殊な音の音符の見た目
    pub fn new(counts: Vec<KindCount>, start: BoardStart, look: KindLook) -> Self {
        let places = counts.iter().map(|c| start.places.get(c.kind)).collect();
        let mut board = Self {
            counts,
            places,
            chart_lanes: start.chart_lanes,
            dont_ask: start.dont_ask,
            lanes: start.lanes,
            cursor: 0,
            look,
        };
        board.cursor = board.start_row();
        board
    }

    /// この曲にある種類
    pub fn counts(&self) -> &[KindCount] {
        &self.counts
    }

    fn rows(&self) -> usize {
        self.start_row() + 1
    }

    /// 「この曲は次から聞かずに」の行（出していなければ None）
    fn dont_ask_row(&self) -> Option<usize> {
        self.dont_ask.map(|_| self.counts.len())
    }

    fn start_row(&self) -> usize {
        self.counts.len() + usize::from(self.dont_ask.is_some())
    }

    /// 選んだもの
    pub fn choice(&self) -> Choice {
        Choice {
            kinds: self
                .counts
                .iter()
                .zip(&self.places)
                .map(|(c, &p)| (c.kind, p))
                .collect(),
            dont_ask: self.dont_ask,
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
            _ if Some(row) == self.dont_ask_row() => {
                let on = self.dont_ask.as_mut()?;
                *on = !*on;
                Some(BoardResult::Changed)
            }
            _ => {
                // 右（FT）・決める（CY・RD）で 叩く → 追加レーン 1 → 追加レーン 2 → 自動 の順、左（SD）で戻る
                // （使わない追加レーンは飛ばす）
                let p = self.places.get_mut(row)?;
                *p = p.step(if input == BoardInput::Left { -1 } else { 1 }, self.lanes);
                Some(BoardResult::Changed)
            }
        }
    }

    /// マウスで押した。行は、選んで次の値にする
    pub fn press(&mut self, press: Press) -> Option<BoardResult> {
        let (row, input) = match press {
            Press::Row(i) => (i, BoardInput::Decide),
            Press::Step(i, d) if d < 0 => (i, BoardInput::Left),
            Press::Step(i, _) => (i, BoardInput::Right),
            Press::Start => (self.start_row(), BoardInput::Decide),
            _ => return None,
        };
        self.cursor = row.min(self.rows() - 1);
        self.input(input)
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
        let toggles = if self.dont_ask.is_some() { 1.0 } else { 0.0 };
        let main_h = 74.0 + row_h * self.counts.len() as f32 + 14.0 + 42.0 * toggles + 58.0;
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
            if self.chart_lanes {
                t(
                    "This song sets its own extra lanes. Change them here if you like.",
                    "この曲は譜面で追加レーンが決めてあります。ここで変えることもできます",
                )
            } else if self.lanes > 0 {
                t(
                    "Play them, show them in an extra lane, or play them automatically?",
                    "叩くか、追加レーンに出すか、自動で鳴らすかを選んでください",
                )
            } else {
                t(
                    "Play them, or play them automatically?",
                    "叩くか、自動で鳴らすかを選んでください",
                )
            },
            inner + 4.0,
            TOP + 42.0,
            &plain(13.0, DIM),
            W - 40.0,
        );
        let mut y = TOP + 70.0;
        for (i, (count, &place)) in self.counts.iter().zip(&self.places).enumerate() {
            let sel = self.cursor == i;
            let area = (inner - 8.0, y, right - inner + 16.0, row_h - 6.0);
            g.clickable(area, Press::Row(i));
            if sel {
                ui::selection(c, area.0, area.1, area.2, area.3, 1.0);
            }
            note_icon(c, g, self.look, count, place, inner, y + 16.0);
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
                right - VALUE_W - 30.0 - (name_x + 8.0 + name_w),
            );
            let strong = place != KindPlace::Auto;
            value(c, g, right, y + 5.0, i, place.label(), strong, sel);
            if row_h > 50.0 {
                ui::text(
                    c,
                    g,
                    how_short(count.kind, place),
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
        if let (Some(dont_ask), Some(row)) = (self.dont_ask, self.dont_ask_row()) {
            let sel = self.cursor == row;
            let area = (inner - 8.0, y, right - inner + 16.0, 36.0);
            g.clickable(area, Press::Row(row));
            if sel {
                ui::selection(c, area.0, area.1, area.2, area.3, 1.0);
            }
            ui::text(
                c,
                g,
                dont_ask_name(),
                inner + 4.0,
                y + 8.0,
                &plain(15.0, TEXT),
                right - inner - 110.0,
            );
            let on_off = if dont_ask { "ON" } else { "OFF" };
            value(c, g, right, y + 8.0, row, on_off, false, sel);
            y += 42.0;
        }
        // 「この設定で始める」（選んでいなくても押せる形に見せる）
        let (bx, bw, bh) = (inner - 8.0, right - inner + 16.0, 44.0);
        g.clickable((bx, y + 4.0, bw, bh), Press::Start);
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
            return (
                t("Start with These Settings", "この設定で始める"),
                t(
                    "What you choose here is kept for this song. For other songs, see Settings > Auto & Grouping > Special Sounds.",
                    "ここで選んだ扱いは、この曲に覚えます。ほかの曲は 設定 ＞ 自動・叩き分け ＞ 特殊な音 の扱いで始めます。",
                )
                .to_owned(),
            );
        }
        if Some(row) == self.dont_ask_row() {
            return (dont_ask_name(), dont_ask_desc().to_owned());
        }
        let (count, place) = (&self.counts[row], self.places[row]);
        (
            sound_kinds::label(count.kind),
            how_long(count.kind, place).to_owned(),
        )
    }
}

/// 「この曲は次から聞かずに始める」の行の名前（簡易設定の「この曲の特殊な音」でも使う）
pub fn dont_ask_name() -> &'static str {
    t(
        "Don't Ask Again for This Song",
        "この曲は次から聞かずに始める",
    )
}

/// 「この曲は次から聞かずに始める」の行の説明
pub fn dont_ask_desc() -> &'static str {
    t(
        "When ON, this song starts right away with these settings from next time. Other songs still ask until you choose for them. To choose again, hit HH twice on the loading screen (Tab on the keyboard).",
        "ON にすると、次からこの曲は聞かずにこの設定ですぐ始めます。ほかの曲は、決めるまでこれまでどおり聞きます。選び直すときは、読み込みの画面で HH を 2 回叩きます（キーボードは Tab）。",
    )
}

/// 行の右の値の一番広い幅（「追加レーン 1」が入る）
const VALUE_W: f32 = 104.0;

/// `row` 番目の行の右の値（◂ 叩く ▸）。`strong` は叩くの緑
#[allow(clippy::too_many_arguments)]
fn value(
    c: &Canvas,
    g: &mut Gfx,
    right: f32,
    y: f32,
    row: usize,
    s: &str,
    strong: bool,
    sel: bool,
) {
    let style = if sel {
        glow(16.0)
    } else if strong {
        bold(16.0, STRONG)
    } else {
        bold(16.0, TEXT)
    };
    let w = ui::text_width(g, s, &style).min(VALUE_W);
    let arrow = if sel { ORANGE } else { MUTED };
    ui::triangle(c, right - 4.0, y + 10.0, 8.0, 1, arrow);
    ui::text_right(c, g, s, right - 14.0, y, &style, VALUE_W);
    ui::triangle(c, right - 24.0 - w, y + 10.0, 8.0, -1, arrow);
    g.clickable((right - 13.0, y - 5.0, 22.0, 30.0), Press::Step(row, 1));
    g.clickable(
        (right - 38.0 - w, y - 5.0, 24.0, 30.0),
        Press::Step(row, -1),
    );
}

/// 行の中に出す、扱いの短い説明
fn how_short(kind: SoundKind, place: KindPlace) -> &'static str {
    match (place, kind.is_cymbal()) {
        (KindPlace::Auto, _) => t(
            "Plays by itself and doesn't count",
            "自動で鳴らす（判定に入れない）",
        ),
        (KindPlace::Lane(_), _) => t("Shown in its own extra lane", "追加レーンに出して叩く"),
        (KindPlace::Play, true) => t(
            "Hit it on an extra cymbal or its lane's pad",
            "追加のシンバルか、置かれたレーンのパッドで",
        ),
        (KindPlace::Play, false) => t(
            "Hit it on its lane's pad or an assigned pad",
            "置かれたレーンのパッドか、割り当てたパッドで",
        ),
    }
}

/// 板の下に出す、扱いの説明
fn how_long(kind: SoundKind, place: KindPlace) -> &'static str {
    match (place, kind.is_cymbal()) {
        (KindPlace::Auto, _) => t(
            "Auto: the sound plays by itself and doesn't count toward your score. Change it with CY or RD (SD goes back).",
            "自動: 音だけ自動で鳴らし、判定に入れません。CY か RD で切り替えます（SD で 1 つ戻ります）。",
        ),
        (KindPlace::Lane(_), _) => t(
            "Extra lane: the notes get their own lane. Hit them on a pad assigned to this sound or to the extra lane in Input, or on the pad of the lane they came from. Change it with CY or RD (SD goes back).",
            "追加レーン: 音符を追加レーンに出します。入力でこの音か追加レーンに割り当てたパッド、または元のレーンのパッドで叩きます。CY か RD で切り替えます（SD で 1 つ戻ります）。",
        ),
        (KindPlace::Play, true) => t(
            "Play: hit them on an extra cymbal assigned to this sound in Input, or on the pad of their lane. Change it with CY or RD (SD goes back).",
            "叩く: 入力でこの音に割り当てた追加のシンバルか、置かれたレーンのパッドで叩きます。CY か RD で切り替えます（SD で 1 つ戻ります）。",
        ),
        (KindPlace::Play, false) => t(
            "Play: hit them on the pad of their lane, or on a pad assigned to this sound in Input. Change it with CY or RD (SD goes back).",
            "叩く: 置かれたレーンのパッドか、入力でこの音に割り当てたパッドで叩きます。CY か RD で切り替えます（SD で 1 つ戻ります）。",
        ),
    }
}

/// 行の左の音符の絵の幅と、大きさ（演奏の画面の音符の 0.8 倍。一番広い CY のチップが収まる）
const ICON_SCALE: f32 = 0.8;
const ICON_W: f32 = 74.0 * ICON_SCALE;

/// 種類 `count` の音符を、演奏の画面と同じ絵で小さく描く（左の `x` から幅 [`ICON_W`]、真ん中の高さ `cy`）。
/// 一番多いレーンのチップから作る（追加レーンに出すなら追加レーンのチップ）。
/// 自動で鳴らす種類は薄く（叩かない音符と分かるように）
fn note_icon(
    c: &Canvas,
    g: &Gfx,
    look: KindLook,
    count: &KindCount,
    place: KindPlace,
    x: f32,
    cy: f32,
) {
    let auto = place == KindPlace::Auto;
    let (sx, w) = if matches!(place, KindPlace::Lane(_)) {
        kind_look::extra_lane_src()
    } else {
        kind_look::lane_src(count.lanes.first().copied().unwrap_or(DrumLane::CY))
    };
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

    fn start(places: &[(SoundKind, KindPlace)]) -> BoardStart {
        let mut p = KindPlaces::default();
        for &(k, place) in places {
            p.set(k, place);
        }
        BoardStart {
            places: p,
            chart_lanes: false,
            dont_ask: Some(false),
            lanes: 2,
        }
    }

    /// 行を押すと次の扱いに、三角で前後に、ボタンで始める
    #[test]
    fn clicking_changes_a_kind_and_starts() {
        let s = start(&[(SoundKind::Clap, KindPlace::Auto)]);
        let mut b = KindBoard::new(counts(), s, KindLook::Both);
        assert_eq!(b.press(Press::Row(0)), Some(BoardResult::Changed));
        assert_eq!(b.cursor, 0);
        assert_ne!(b.places[0], KindPlace::Play);
        let next = b.places[0];
        assert_eq!(b.press(Press::Step(0, 1)), Some(BoardResult::Changed));
        assert_ne!(b.places[0], next);
        assert_eq!(b.press(Press::Step(0, -1)), Some(BoardResult::Changed));
        assert_eq!(b.places[0], next);
        // 板の外や何も無い所では何もしない
        assert_eq!(b.press(Press::Outside), None);
        let Some(BoardResult::Start(choice)) = b.press(Press::Start) else {
            panic!("did not start");
        };
        assert_eq!(
            choice.kinds,
            [(SoundKind::China, next), (SoundKind::Clap, KindPlace::Auto)]
        );
    }

    #[test]
    fn starting_right_away_keeps_the_settings() {
        // 最初は「この設定で始める」を選んでいて、CY 1 回で始まる
        let s = start(&[(SoundKind::Clap, KindPlace::Auto)]);
        let mut b = KindBoard::new(counts(), s, KindLook::Both);
        assert_eq!(
            b.input(BoardInput::Decide),
            Some(BoardResult::Start(Choice {
                kinds: vec![
                    (SoundKind::China, KindPlace::Play),
                    (SoundKind::Clap, KindPlace::Auto)
                ],
                dont_ask: Some(false),
            }))
        );
    }

    #[test]
    fn rows_are_changed_with_the_pads() {
        let mut b = KindBoard::new(counts(), start(&[]), KindLook::Both);
        // 上へ 3 つでチャイナ。右で追加レーン 1、もう一度で追加レーン 2、左で 1 に戻す
        for _ in 0..3 {
            assert_eq!(b.input(BoardInput::Up), Some(BoardResult::Moved));
        }
        assert_eq!(b.input(BoardInput::Up), None);
        assert_eq!(b.input(BoardInput::Right), Some(BoardResult::Changed));
        assert_eq!(b.input(BoardInput::Decide), Some(BoardResult::Changed));
        assert_eq!(b.input(BoardInput::Left), Some(BoardResult::Changed));
        // クラップは左で自動に（叩くから戻ると端で回る）
        b.input(BoardInput::Down);
        assert_eq!(b.input(BoardInput::Left), Some(BoardResult::Changed));
        // 「この曲は次から聞かずに」を ON にして始める
        b.input(BoardInput::Down);
        assert_eq!(b.input(BoardInput::Right), Some(BoardResult::Changed));
        b.input(BoardInput::Down);
        assert_eq!(b.input(BoardInput::Down), None);
        // 「この設定で始める」の行では左右は効かない
        assert_eq!(b.input(BoardInput::Left), None);
        assert_eq!(
            b.input(BoardInput::Decide),
            Some(BoardResult::Start(Choice {
                kinds: vec![
                    (SoundKind::China, KindPlace::Lane(0)),
                    (SoundKind::Clap, KindPlace::Auto)
                ],
                dont_ask: Some(true),
            }))
        );
    }

    #[test]
    fn unused_extra_lanes_are_not_offered() {
        // 追加レーンを使わない設定なら、叩く → 自動 → 叩く
        let s = BoardStart {
            lanes: 0,
            ..start(&[])
        };
        let mut b = KindBoard::new(counts(), s, KindLook::Both);
        for _ in 0..4 {
            b.input(BoardInput::Up);
        }
        b.input(BoardInput::Right);
        assert_eq!(b.places[0], KindPlace::Auto);
        b.input(BoardInput::Right);
        assert_eq!(b.places[0], KindPlace::Play);
        // 1 本なら 叩く → 追加レーン 1 → 自動
        let mut one = KindBoard::new(
            counts(),
            BoardStart {
                lanes: 1,
                ..start(&[])
            },
            KindLook::Both,
        );
        for _ in 0..4 {
            one.input(BoardInput::Up);
        }
        one.input(BoardInput::Right);
        assert_eq!(one.places[0], KindPlace::Lane(0));
        one.input(BoardInput::Right);
        assert_eq!(one.places[0], KindPlace::Auto);
    }

    #[test]
    fn the_dont_ask_row_is_hidden_when_no_song_asks() {
        // 全体の設定で聞かないなら「この曲は次から聞かずに」の行は無く、種類の行のすぐ下が「この設定で始める」
        let s = BoardStart {
            dont_ask: None,
            ..start(&[])
        };
        let mut b = KindBoard::new(counts(), s, KindLook::Both);
        assert_eq!(b.input(BoardInput::Up), Some(BoardResult::Moved));
        assert_eq!(b.input(BoardInput::Right), Some(BoardResult::Changed));
        assert_eq!(b.input(BoardInput::Down), Some(BoardResult::Moved));
        assert_eq!(b.input(BoardInput::Down), None);
        assert_eq!(
            b.input(BoardInput::Decide),
            Some(BoardResult::Start(Choice {
                kinds: vec![
                    (SoundKind::China, KindPlace::Play),
                    (SoundKind::Clap, KindPlace::Lane(0))
                ],
                dont_ask: None,
            }))
        );
    }
}
