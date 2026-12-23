//! 画面。egui で描く。演奏中の情報の窓と、知らせ。
//! 画面の関数は状態を変えず、押されたものを返す（変えるのは main.rs）。

use std::path::PathBuf;

use egui::{Align2, Color32, Pos2, RichText};
use engine::input::{Articulation, Pad};
use engine::practice::Section;
use i18n::{t, tf};

use crate::config::Config;
use crate::game::Play;
use crate::gfx::Canvas;
use crate::inputs::lane_label;

/// 選曲の画面で押されたもの
#[derive(Debug, Clone, PartialEq)]
pub enum SelectAction {
    /// 選んでいる行に入る（BOX なら中へ、曲なら始める）
    Enter,
    Back,
    Rescan,
    /// 選んでいる曲の区間を練習する
    Practice,
}

/// 結果の画面で押されたもの
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResultAction {
    Back,
    /// もう一度（練習なら同じ区間を）
    Retry,
    /// 区間を選ぶ画面へ。`Some` ならその区間を選んでおく
    Practice(Option<Section>),
    /// 今日のメニューの次へ
    Next,
    /// 拾ったチョークを確かめる画面をマウスで操作した
    Review(crate::choke_review::Input),
}

/// 遊ぶ譜面のパス（ドロップや引数で渡されたもの）の扱い
pub fn is_chart_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("dtx"))
}

/// フォルダを選ぶ（OS のダイアログ）
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

/// ファイルを選ぶ（OS のダイアログ）。`filter` は名前と拡張子
pub fn pick_file(title: &str, filter: (&str, &[&str])) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter.0, filter.1)
        .pick_file()
}

/// 保存するファイルを選ぶ（OS のダイアログ）。`filter` は名前と拡張子、`name` は初めの名前
pub fn save_file(title: &str, filter: (&str, &[&str]), name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter.0, filter.1)
        .set_file_name(name)
        .save_file()
}

/// 短い知らせを出す所
pub struct ToastAt {
    /// 1280×720 の画面での位置
    pub pos: (f32, f32),
    /// 知らせのどこを `pos` に合わせるか（下の端なら、2 行になったときに上へ伸びる）
    pub pivot: Align2,
    /// 折り返す幅
    pub w: f32,
}

/// 短い知らせを出す
pub fn play_toast(ctx: &egui::Context, c: &Canvas, msg: &str, at: ToastAt) {
    let (x, y) = at.pos;
    // 文ごとに別の Id にする（egui は Area の大きさを Id ごとに覚えるので、同じ Id だと
    // 前の短い知らせの幅で長い知らせを折り返してしまう）
    egui::Area::new(egui::Id::unique(("play-toast", msg, c.scale().to_bits())))
        .fixed_pos(c.pos(x, y))
        .pivot(at.pivot)
        // 決めておかないと、画面が大きくても 600 ドットで折り返す
        .default_width(at.w * c.scale())
        .interactable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_black_alpha(210))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 6))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(msg)
                            .color(Color32::WHITE)
                            .size(15.0 * c.scale()),
                    );
                });
        });
}

/// 演奏中に NX の画面へ重ねるもの
pub struct PlayOverlay<'a> {
    pub play: &'a Play,
    pub config: &'a Config,
    pub midi_ports: &'a [String],
    /// 設定と入力の情報を出す（I で切り替え）
    pub show_info: bool,
}

/// 演奏中の重ね書き。情報の窓（左、I で切り替え）。練習中の表示は practice_hud で NX の部品で描く
pub fn draw_play_overlay(ctx: &egui::Context, c: &Canvas, o: &PlayOverlay<'_>) {
    let s = c.scale();
    if o.show_info {
        nx_panel(ctx, "play-info", c.pos(6.0, 250.0), 282.0 * s, |ui| {
            play_info(ui, o, s);
        });
    }
}

/// NX の画面に重ねる、半透明の黒い欄
fn nx_panel(ctx: &egui::Context, id: &str, at: Pos2, width: f32, body: impl FnOnce(&mut egui::Ui)) {
    egui::Area::new(egui::Id::unique(id))
        .fixed_pos(at)
        .interactable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_black_alpha(190))
                .corner_radius(4.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(width - 16.0);
                    ui.style_mut().visuals.override_text_color = Some(Color32::from_gray(230));
                    ui.spacing_mut().item_spacing.y = 2.0;
                    body(ui);
                });
        });
}

/// 設定と入力の情報（I で出す）
fn play_info(ui: &mut egui::Ui, o: &PlayOverlay<'_>, s: f32) {
    let play = o.play;
    let small = |t: String| RichText::new(t).size(11.0 * s);
    match &play.audio {
        Some(a) => ui.label(small(tf!("Audio: {}", "音: {}", a.device_name()))),
        None => ui.label(small(
            t(
                "Audio: no output (clock uses system time)",
                "音: 出力なし（時計はシステム時刻）",
            )
            .to_owned(),
        )),
    };
    if o.midi_ports.is_empty() {
        ui.label(small(
            t(
                "MIDI input: none found (you can play on the keyboard)",
                "MIDI 入力: 見つかりません（キーボードで叩けます）",
            )
            .to_owned(),
        ));
    } else {
        ui.label(small(tf!(
            "MIDI input: {}",
            "MIDI 入力: {}",
            o.midi_ports.join(", ")
        )));
    }
    ui.separator();
    ui.label(small(tf!(
        "Input offset {:+.0} ms (- / =)",
        "入力の補正 {:+.0}ms（- / =）",
        play.input_offset_ms
    )));
    ui.label(small(tf!(
        "Visual offset {:+.0} ms ([ / ])",
        "表示の補正 {:+.0}ms（[ / ]）",
        o.config.visual_offset_ms
    )));
    ui.label(small(tf!(
        "Scroll speed {} (↑ / ↓)",
        "譜面の速さ {}（↑ / ↓）",
        crate::config::scroll_text(o.config.scroll_step())
    )));
    ui.label(small(tf!(
        "Hit sounds {} ({})",
        "叩いた音 {}（{}）",
        if play.drum_sounds {
            t("on", "鳴らす")
        } else {
            t("off", "鳴らさない")
        },
        crate::HIT_SOUND_KEY_NAME
    )));
    ui.label(small(if play.practice.is_some() {
        t(
            "←→ shift section by a measure, , . speed ±5%, R restart, Esc or Space pause (quit from there)",
            "←→ 区間を 1 小節ずらす、, . 速度 ±5%、R 最初から、Esc か Space 一時停止（やめるのもここから）",
        )
        .to_owned()
    } else {
        t(
            "←→ rewind / fast-forward, R retry, Esc or Space pause (quit from there)",
            "←→ 巻き戻し・早送り、R やり直し、Esc か Space 一時停止（やめるのもここから）",
        )
        .to_owned()
    }));
    ui.separator();
    match &play.last_input {
        Some(i) => {
            ui.label(small(tf!(
                "Last input {} / {} / {}",
                "最後の入力 {} / {} / {}",
                i.source,
                i.pad.map_or("-", pad_label),
                i.articulation.map_or("-", articulation_label)
            )));
            ui.label(small(tf!(
                "Lane {} / velocity {} / hi-hat pedal {}{}",
                "レーン {} / ベロシティ {} / ハイハットのペダル {}{}",
                match (i.kinds.is_empty(), i.extra) {
                    (false, _) => crate::sound_kinds::set_label(i.kinds),
                    (true, Some(x)) => crate::inputs::target_label(engine::input::Target::Extra(x)),
                    (true, None) => i.lane.map_or("-", lane_label).to_owned(),
                },
                i.velocity,
                opt(i.hh_pedal),
                if i.half_open {
                    t(
                        " (half-open: counts as HH or HHO)",
                        "（半開き。HH でも HHO でも取れる）",
                    )
                } else {
                    ""
                }
            )));
        }
        None => {
            ui.label(small(t("Last input -", "最後の入力 -").to_owned()));
        }
    }
    ui.label(small(tf!(
        "Hi-hat pedal now {} (0 open, 127 closed)",
        "今のハイハットのペダル {}（0 で開、127 で閉）",
        opt(play.hh_pedal)
    )));
}

/// 機器のパッドの名前（演奏中の情報の窓に出す）
fn pad_label(p: Pad) -> &'static str {
    match p {
        Pad::Kick => t("Kick", "キック"),
        Pad::LeftKick => t("Left Kick", "左のキック"),
        Pad::Snare => t("Snare", "スネア"),
        Pad::Tom1 => t("Tom 1", "タム 1"),
        Pad::Tom2 => t("Tom 2", "タム 2"),
        Pad::Tom3 => t("Tom 3", "タム 3"),
        Pad::Tom4 => t("Tom 4", "タム 4"),
        Pad::HiHat => t("Hi-Hat", "ハイハット"),
        Pad::HiHatPedal => t("Hi-Hat Pedal", "ハイハットのペダル"),
        Pad::Crash1 => t("Crash 1", "クラッシュ 1"),
        Pad::Crash2 => t("Crash 2", "クラッシュ 2"),
        Pad::Ride => t("Ride", "ライド"),
        Pad::Aux => "AUX",
    }
}

/// 叩き方の名前（演奏中の情報の窓に出す）
fn articulation_label(a: Articulation) -> &'static str {
    match a {
        Articulation::Head => t("Head", "ヘッド"),
        Articulation::Rim => t("Rim", "リム"),
        Articulation::CrossStick => t("Cross Stick", "クロススティック"),
        Articulation::Bow => t("Bow", "ボウ"),
        Articulation::Edge => t("Edge", "エッジ"),
        Articulation::Bell => t("Bell", "ベル"),
    }
}

/// 無いときは「-」と出す
fn opt<T: std::fmt::Debug>(v: Option<T>) -> String {
    v.map_or_else(|| "-".to_owned(), |v| format!("{v:?}"))
}

/// 苦手度の色。0 は緑、0.25 で黄、0.6 以上は赤。記録の無い小節は暗い灰色
pub fn weakness_color(v: Option<f64>) -> Color32 {
    const GREEN: [f32; 3] = [70.0, 160.0, 100.0];
    const YELLOW: [f32; 3] = [230.0, 200.0, 70.0];
    const RED: [f32; 3] = [235.0, 75.0, 65.0];
    let Some(v) = v else {
        return Color32::from_gray(48);
    };
    let v = v.clamp(0.0, 1.0) as f32;
    let (a, b, t) = if v < 0.25 {
        (GREEN, YELLOW, v / 0.25)
    } else {
        (YELLOW, RED, ((v - 0.25) / 0.35).min(1.0))
    };
    let mix = |i: usize| (a[i] + (b[i] - a[i]) * t).round() as u8;
    Color32::from_rgb(mix(0), mix(1), mix(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weakness_colors() {
        assert_eq!(weakness_color(None), Color32::from_gray(48));
        assert_eq!(weakness_color(Some(0.0)), Color32::from_rgb(70, 160, 100));
        assert_eq!(weakness_color(Some(0.25)), Color32::from_rgb(230, 200, 70));
        assert_eq!(weakness_color(Some(0.6)), Color32::from_rgb(235, 75, 65));
        assert_eq!(weakness_color(Some(1.0)), Color32::from_rgb(235, 75, 65));
    }
}
