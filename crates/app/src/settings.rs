//! 設定の項目の表。1 項目 1 件で、config.toml のキー・分類・日本語の名前・種類（ON/OFF・選択肢・数・まとめて切り替え）・
//! 選択肢か範囲と刻み・既定・説明・演奏中に変えてよいか を持つ。設定の画面はこの表から行を作る。
//! 値は config.toml の `[settings]` の表にキーごとに書く。書いていないもの、読めないものは既定。
//!
//! NX から移す設定はここに足していく（棚卸し: https://claude.ai/artifact/AH4xxgyx2hqybH6Q5Kb1rw ）。
//! 前からある設定（曲のフォルダ、補正、音量など）は `Config` の欄のまま。

use std::collections::BTreeMap;

use dtx::{DrumLane, KindSet, SoundKind};

use crate::sound_kinds::{KindPlace, KindPlaces};
use engine::judge::{BdGroup, CyGroup, FtGroup, HhGroup, HitWindows, LaneGroups};
use i18n::{EMPTY, Tr, tr};
use serde::{Deserialize, Serialize};

/// 分類（設定の画面の左の列。名前は [`Group::label`]）。
/// 左の列は NX v2.0 と同じく「システム」と「ドラム」の 2 段に分ける（2026-11-22 ユーザーが見本から案 A を選んだ）。
/// システムは NX の System ＞ Graphics・Audio・Gameplay と同じ小分け、ドラムは NX の Drums にあったもの
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// システム ＞ 画面（窓の出し方、垂直同期、譜面の動画。NX の System ＞ Graphics）
    Display,
    /// システム ＞ 音（音量、鳴らすもの。NX の System ＞ Audio）
    Sound,
    /// システム ＞ ゲームプレイ（演奏の決まり、判定の幅、ずれの表示、記録。NX の System ＞ Gameplay と HAZARD・Tight）
    Play,
    /// システム ＞ 曲
    Songs,
    /// システム ＞ アプリ
    App,
    /// ドラム ＞ 譜面（流れ方、見えにくくする、レーンとチップ、画面の部品）
    View,
    /// ドラム ＞ 自動・叩き分け（自動で叩く、叩き分け、共通にしたときの音、Muting LP）
    Pads,
    /// ドラム ＞ タイミング（補正）
    Timing,
    /// ドラム ＞ 入力（パッドとキーの割り当て、MIDI 機器）
    Input,
    /// 練習
    Practice,
}

impl Group {
    pub fn label(self) -> &'static str {
        let label = match self {
            Self::Display => tr("Display", "画面"),
            Self::Sound => tr("Sound", "音"),
            Self::Play => tr("Gameplay", "ゲームプレイ"),
            Self::Songs => tr("Songs", "曲"),
            Self::App => tr("General", "全般"),
            Self::View => tr("Chart", "譜面"),
            Self::Pads => tr("Auto & Grouping", "自動・叩き分け"),
            Self::Timing => tr("Timing", "タイミング"),
            Self::Input => tr("Input", "入力"),
            Self::Practice => tr("Practice", "練習"),
        };
        label.get()
    }
}

/// 選択肢 1 つ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// config.toml に書く名前
    pub key: &'static str,
    /// 画面に出す名前
    pub label: Tr,
}

/// 項目の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// ON / OFF
    Toggle { default: bool },
    /// 選択肢から 1 つ（設定の画面では ◀▶ で隣へ。端で止まる）
    Choice {
        choices: &'static [Choice],
        default: usize,
    },
    /// 数（設定の画面では ◀▶ で `step` ずつ）
    Number {
        min: i64,
        max: i64,
        step: i64,
        default: i64,
        unit: Tr,
        /// 0 のときに数の代わりに出す名前（Risky の「OFF」など）
        zero: Option<Tr>,
    },
    /// ほかの ON / OFF をまとめて切り替える。値は全部 ON なら ON、全部 OFF なら OFF、混ざっていれば「-」
    /// （上流の三つの状態の項目 `CItemThreeState`）
    All { members: &'static [&'static str] },
}

/// 設定の項目 1 つ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Def {
    /// config.toml の `[settings]` のキー
    pub key: &'static str,
    pub group: Group,
    /// 分類の中の小見出し（無ければ空）
    pub section: Tr,
    /// 画面に出す名前
    pub name: Tr,
    pub kind: Kind,
    /// 説明のパネルに出す文
    pub desc: Tr,
    /// 演奏中に変えてよいか
    pub in_play: bool,
}

/// 自動演奏のレーン 1 つ
const fn auto_lane(key: &'static str, name: Tr) -> Def {
    Def {
        key,
        group: Group::Pads,
        section: AUTO_SECTION,
        name,
        kind: Kind::Toggle { default: false },
        desc: AUTO_LANE_DESC,
        in_play: false,
    }
}

const AUTO_SECTION: Tr = tr("Auto Play", "自動で叩く");

/// 音の出し方と、低遅延のときのバッファの長さ（ミリ秒。0 は自動）
pub const AUDIO_OUTPUT: &str = "audio_output";
pub const AUDIO_BUFFER: &str = "audio_buffer";

/// 音の出し方の小見出し（音を出す機器の行もここに出す）
pub const OUTPUT_SECTION: Tr = tr("Output", "出力");
/// 曲のフォルダの小見出し（フォルダの行もここに出す）
pub const SONG_FOLDERS: Tr = tr("Song Folders", "曲のフォルダ");

/// 早送り・巻き戻しの幅（ミリ秒）
pub const SKIP_MS: &str = "skip_ms";
/// ほかのウィンドウへ移ったら一時停止する
pub const PAUSE_ON_BLUR: &str = "pause_on_blur";
/// 窓と画面の保存（上流の FullScreen、VSyncWait、AutoSaveResult）
pub const DISPLAY_MODE: &str = "display_mode";
pub const VSYNC: &str = "vsync";
/// ウィンドウの大きさ（前回のままか、決まった大きさ）
pub const WINDOW_SIZE: &str = "window_size";
/// 1 秒に描く回数の上限
pub const FPS_LIMIT: &str = "fps_limit";
/// ほかの窓を使っているあいだ、描く回数を下げる（演奏中は除く）
pub const BACKGROUND_FPS: &str = "background_fps";
/// FPS と遅延の表示（このアプリで足したもの。並びは [`crate::perf::Mode`] と同じ）
pub const MONITOR: &str = "monitor";
pub const AUTO_SAVE_RESULT: &str = "auto_save_result";
/// 小さな更新（版の最後の数だけが上がるもの）も知らせる（[`crate::update`]）
pub const SMALL_UPDATES: &str = "small_updates";
/// Discord に遊んでいる曲を出す（[`crate::discord`]）
pub const DISCORD: &str = "discord";
/// エラーで終了したら、次に起動したときに報告するかを聞く（[`crate::crash`]）
pub const CRASH_ASK: &str = "crash_ask";
/// 最初から入っている曲を一覧に出す（[`crate::demo_song`]）。起動したときに決めて、いつも書いておく
/// （[`crate::config::Config::settle_demo_song`]）
pub const DEMO_SONG: &str = "demo_song";

/// ゲージの減り方（MISS の減りにかける数を選ぶ）
pub const DAMAGE_LEVEL: &str = "damage_level";
/// ミスの許容数（0 なら使わない）
pub const RISKY: &str = "risky";
/// GREAT と GOOD でもゲージが減る
pub const HAZARD: &str = "hazard";
/// 空打ちをミスにする
pub const TIGHT: &str = "tight";

/// 判定の幅（PERFECT・GREAT・GOOD・OK）のキー。ペダル以外とペダル
pub const HIT_KEYS: [&str; 4] = ["hit_perfect", "hit_great", "hit_good", "hit_poor"];
pub const PEDAL_HIT_KEYS: [&str; 4] = [
    "pedal_hit_perfect",
    "pedal_hit_great",
    "pedal_hit_good",
    "pedal_hit_poor",
];

/// 譜面の見た目（上流のドラムの設定）
pub const JUDGE_LINE_POS: &str = "judge_line_pos";
pub const REVERSE: &str = "reverse";
pub const HID_SUD: &str = "hid_sud";
pub const SHUTTER_IN: &str = "shutter_in";
pub const SHUTTER_OUT: &str = "shutter_out";
pub const DARK: &str = "dark";
pub const LANE_DISP: &str = "lane_disp";
pub const JUDGE_LINE_DISP: &str = "judge_line_disp";
pub const LANE_FLUSH: &str = "lane_flush";
pub const ATTACK_EFFECT: &str = "attack_effect";
pub const JUDGE_POSITION: &str = "judge_position";
pub const COMBO_DISP: &str = "combo_disp";
pub const MIN_COMBO: &str = "min_combo";
pub const LANE_TYPE: &str = "lane_type";
pub const RD_POSITION: &str = "rd_position";
pub const HHO_GRAPHICS: &str = "hho_graphics";
pub const LBD_GRAPHICS: &str = "lbd_graphics";
/// スネアのリムの音符の出し方（リムショットとクロススティックに分けるかも）
pub const RIM_GRAPHICS: &str = "rim_graphics";
/// スプラッシュ・チャイナの音符の札（[`crate::sound_kinds`]）
/// 特殊な音の音符の見た目。キーは札を付けていた頃の名前のまま（そのとき「区別しない」にした人はそのまま）
pub const SPECIAL_NOTES: &str = "cymbal_tags";
/// 音符の色（[`crate::note_colors`]）
pub const NOTE_COLORS: &str = "note_colors";
/// 自動で鳴らす特殊な音（クラップなど）の音符を出すか
pub const AUTO_SOUND_NOTES: &str = "auto_sound_notes";
/// ライドのベルの音符の見た目（[`crate::bell_look`]。区別しないならベルを見分けない）
pub const RIDE_BELL: &str = "ride_bell";
/// スネアの音符を違う所で叩いたら、判定の下に札を出す
pub const STROKE_TAGS: &str = "stroke_tags";
/// クロススティックの音符をリム（リムショット）で叩いても合っているとする
pub const CROSS_RIM_OK: &str = "cross_rim_ok";
/// ずれのバー（叩いた音符のずれを、判定の線の時刻を真ん中にした横の目盛りに印で出す）
pub const HIT_ERROR_BAR: &str = "hit_error_bar";
/// 今の BPM と曲中のテンポの変化（[`crate::tempo_hud`]）
pub const TEMPO_CUES: &str = "tempo_cues";
/// 譜面の動画（上流 `bAVIEnabled` と `nMovieAlpha`）
pub const AVI: &str = "avi";
pub const MOVIE_ALPHA: &str = "movie_alpha";

/// 選択肢の表を `[key, label]` の並びから作る
macro_rules! choices {
    ($($key:literal => $label:expr),+ $(,)?) => {
        &[$(Choice { key: $key, label: $label }),+]
    };
}

/// 音の出し方の選び方（並びは [`crate::audio::OutputMode`] と同じ）
const AUDIO_OUTPUT_CHOICES: &[Choice] = choices![
    "standard" => tr("Standard", "標準"),
    "low_latency" => tr("Low Latency", "低遅延"),
];

/// 画面の出し方（並びは [`DisplayMode`] と同じ）
const DISPLAY_MODE_CHOICES: &[Choice] = choices![
    "window" => tr("Windowed", "ウィンドウ"),
    "borderless" => tr("Borderless Window", "ボーダーレス"),
    "fullscreen" => tr("Fullscreen", "フルスクリーン"),
];

/// 0.4.2 までの全画面の ON / OFF のキー（読むだけ。[`Values::upgrade`] で画面の出し方に写す）
const OLD_FULLSCREEN: &str = "fullscreen";

/// 垂直同期の選び方（並びは [`Vsync`] と同じ）。0.8 までは ON / OFF だけ（[`Values::upgrade`] で写す）
const VSYNC_CHOICES: &[Choice] = choices![
    "on" => tr("ON", "ON"),
    "low_latency" => tr("Low Latency (no tearing)", "低遅延（ティアリングなし）"),
    "off" => tr("OFF", "OFF"),
];

/// 垂直同期
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vsync {
    /// 絵をモニターに合わせて出す（FIFO）
    On,
    /// モニターに合わせたまま、待たずに一番新しい絵を出す（Mailbox）。使えなければ ON と同じ
    LowLatency,
    /// 待たずに出す（裂けることがある）
    Off,
}

impl Vsync {
    const ALL: [Self; 3] = [Self::On, Self::LowLatency, Self::Off];
}

/// ウィンドウの大きさの選び方。先頭は前回の大きさ、あとは窓の中の大きさ（ドット）
const WINDOW_SIZE_CHOICES: &[Choice] = choices![
    "last" => tr("Last Used", "前回のまま"),
    "1280x720" => tr("1280×720", "1280×720"),
    "1600x900" => tr("1600×900", "1600×900"),
    "1920x1080" => tr("1920×1080", "1920×1080"),
    "2560x1440" => tr("2560×1440", "2560×1440"),
];

/// [`WINDOW_SIZE_CHOICES`] の 2 つめからの大きさ
const WINDOW_SIZES: [(u32, u32); 4] = [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440)];

/// フレームレートの上限の選び方（並びは [`FPS_LIMITS`] と同じ。先頭は無制限）
const FPS_LIMIT_CHOICES: &[Choice] = choices![
    "off" => tr("Unlimited", "無制限"),
    "60" => tr("60", "60"),
    "120" => tr("120", "120"),
    "144" => tr("144", "144"),
    "240" => tr("240", "240"),
    "360" => tr("360", "360"),
];

/// [`FPS_LIMIT_CHOICES`] の 2 つめからの回数
const FPS_LIMITS: [u32; 5] = [60, 120, 144, 240, 360];

/// ほかの窓を見ているときの選び方
const BACKGROUND_FPS_CHOICES: &[Choice] = choices![
    "keep" => tr("Full Rate", "そのまま"),
    "low" => tr("Lower Frame Rate", "フレームレートを下げる"),
];

/// 画面の「なめらかさと遅れ」の小見出し
const DISPLAY_SMOOTH: Tr = tr("Performance", "パフォーマンス");

/// 画面の出し方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    /// 枠のある窓
    Window,
    /// 枠のない窓を画面いっぱいに（OS とドライバーには普通の窓）
    Borderless,
    /// OS の全画面（解像度は変えない）
    Fullscreen,
}

impl DisplayMode {
    const ALL: [Self; 3] = [Self::Window, Self::Borderless, Self::Fullscreen];

    /// config.toml に書く名前
    pub fn name(self) -> &'static str {
        DISPLAY_MODE_CHOICES[self as usize].key
    }

    /// [`DisplayMode::name`] から（読めなければ `None`）
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// FPS と遅延の表示（並びは [`crate::perf::Mode`] と同じ）
const MONITOR_CHOICES: &[Choice] = choices![
    "off" => tr("OFF", "OFF"),
    "compact" => tr("Compact", "簡易"),
    "detail" => tr("Detailed", "詳細"),
];

/// 上流 `nHidSud`（並びは上流と同じ）
pub const HID_SUD_CHOICES: &[Choice] = choices![
    "off" => tr("OFF", "OFF"),
    "hidden" => tr("HIDDEN (notes vanish partway)", "HIDDEN（途中から消える）"),
    "sudden" => tr("SUDDEN (notes appear late)", "SUDDEN（途中から出る）"),
    "hid_sud" => tr("HID-SUD (visible only midway)", "HID-SUD（途中だけ見える）"),
    "stealth" => tr("STEALTH (invisible)", "STEALTH（見えない）"),
];

/// 上流 `EDarkMode`
const DARK_CHOICES: &[Choice] = choices![
    "off" => tr("OFF", "OFF"),
    "half" => tr("HALF", "HALF"),
    "full" => tr("FULL", "FULL"),
];

/// 上流 `nLaneDisp`
pub const LANE_DISP_CHOICES: &[Choice] = choices![
    "all_on" => tr("Show All", "すべて表示"),
    "lane_off" => tr("Dim Lanes", "レーンを暗く"),
    "line_off" => tr("Hide Bar Lines", "小節線を消す"),
    "all_off" => tr("Dim + Hide Lines", "暗く＋線を消す"),
];

/// 上流 `eAttackEffect`
pub const ATTACK_EFFECT_CHOICES: &[Choice] = choices![
    "all_on" => tr("Show All", "すべて表示"),
    "chip_off" => tr("Hide Flying Notes", "飛ぶ音符を消す"),
    "effect_only" => tr("Sparks Only", "火花だけ"),
    "all_off" => tr("Hide All", "すべて消す"),
];

/// 上流 `JudgementStringPosition`
pub const JUDGE_POSITION_CHOICES: &[Choice] = choices![
    "lane" => tr("On the Lanes", "レーンの上"),
    "below" => tr("Below the Judge Line", "判定ラインの下"),
    "off" => tr("OFF", "出さない"),
];

/// 上流 `eLaneType.Drums`（名前は HH と LT のあいだの並び）
const LANE_TYPE_CHOICES: &[Choice] = choices![
    "a" => tr("A (LP SD HT BD)", "A（LP SD HT BD）"),
    "b" => tr("B (SD LP BD HT)", "B（SD LP BD HT）"),
    "c" => tr("C (LP SD BD HT)", "C（LP SD BD HT）"),
    "d" => tr("D (SD HT LP BD)", "D（SD HT LP BD）"),
];

/// 上流 `eRDPosition`（並びは上流と逆で、既定の RCRD が先）
const RD_POSITION_CHOICES: &[Choice] = choices![
    "right" => tr("CY RD (RD at far right)", "CY RD（右端が RD）"),
    "left_of_cy" => tr("RD CY (CY at far right)", "RD CY（右端が CY）"),
];

/// 音符の色（並びは [`crate::note_colors::NotePalette::from_choice`] と同じ）
const NOTE_COLORS_CHOICES: &[Choice] = choices![
    "standard" => tr("Standard", "標準"),
    "red_green" => tr("Red-Green Friendly", "赤と緑を見分けやすく"),
    "blue_yellow" => tr("Blue-Yellow Friendly", "青と黄を見分けやすく"),
];

/// 上流 `eHHOGraphics.Drums`
const HHO_GRAPHICS_CHOICES: &[Choice] = choices![
    "a" => tr("A (with ring)", "A（丸あり）"),
    "b" => tr("B (no ring)", "B（丸なし）"),
    "c" => tr("C (same as closed)", "C（クローズと同じ）"),
];

/// 左バスドラムの出し方。先頭の 2 つはこのアプリのもの（BD のレーンに水色で出す、LP の右に水色のレーンを足す）、
/// あとの 2 つは上流 `eLBDGraphics.Drums`
const LBD_GRAPHICS_CHOICES: &[Choice] = choices![
    "bd_lane" => tr("BD Lane (light blue)", "BD のレーン（水色）"),
    "own_lane" => tr("Own Lane Beside LP", "LP の右に専用レーン（水色）"),
    "a" => tr("LP Lane (same look)", "LP のレーン（同じ見た目）"),
    "b" => tr("LP Lane (purple)", "LP のレーン（紫）"),
];

/// スネアのリムの音符の出し方（並びは [`crate::rim_look::RimLook`] と同じ）。
/// 前の 3 つはリムショットとクロススティックに分け、クロススティックの見た目を選ぶ
const RIM_GRAPHICS_CHOICES: &[Choice] = choices![
    "stick" => tr("Split: Stick Across", "2 種に分ける（斜めの棒）"),
    "hollow" => tr("Split: Outline", "2 種に分ける（縁だけ）"),
    "white" => tr("Split: White", "2 種に分ける（白）"),
    "ears" => tr("One Kind: Marks on Ends", "まとめて両端に印"),
    "off" => tr("OFF", "区別しない"),
];

/// 特殊な音の音符の見た目（並びは [`crate::kind_look::KindLook`] と同じ。札の頃の "tags" は既定になる）
const SPECIAL_NOTES_CHOICES: &[Choice] = choices![
    "both" => tr("Shape & Color", "形と色"),
    "shape" => tr("Shape", "形"),
    "color" => tr("Color", "色"),
    "off" => tr("OFF", "区別しない"),
];

/// ライドのベルの音符の見た目（並びは [`crate::bell_look::BellLook`] と同じ）
const RIDE_BELL_CHOICES: &[Choice] = choices![
    "dome" => tr("Dome", "山"),
    "diamond" => tr("Diamond", "ひし形"),
    "gold" => tr("Gold Dome", "金色の山"),
    "off" => tr("OFF", "区別しない"),
];

/// 自動で鳴らす特殊な音の音符
const AUTO_SOUND_NOTES_CHOICES: &[Choice] = choices![
    "hidden" => tr("Hidden", "出さない"),
    "faint" => tr("Faint", "薄く出す"),
];

const VIEW_LANES: Tr = tr("Screen Elements", "画面の表示");
const VIEW_ORDER: Tr = tr("Lanes & Notes", "レーンと音符");
const VIEW_HIDE: Tr = tr("Note Hiding", "音符を隠す");
/// 画面の「動画」（NX v2.0 では System ＞ Graphics）
const DISPLAY_MOVIE: Tr = tr("Video", "動画");

/// 0〜100 の数（判定ラインの高さ、シャッター）
const fn percent(key: &'static str, section: Tr, name: Tr, desc: Tr) -> Def {
    Def {
        key,
        group: Group::View,
        section,
        name,
        kind: Kind::Number {
            min: 0,
            max: 100,
            step: 1,
            default: 0,
            unit: EMPTY,
            zero: None,
        },
        desc,
        in_play: false,
    }
}

/// 譜面の見た目の ON / OFF（既定は ON）
const fn view_toggle(key: &'static str, name: Tr, desc: Tr) -> Def {
    Def {
        key,
        group: Group::View,
        section: VIEW_LANES,
        name,
        kind: Kind::Toggle { default: true },
        desc,
        in_play: false,
    }
}

/// 譜面の見た目の選択肢
const fn view_choice(
    key: &'static str,
    section: Tr,
    name: Tr,
    choices: &'static [Choice],
    desc: Tr,
) -> Def {
    Def {
        key,
        group: Group::View,
        section,
        name,
        kind: Kind::Choice {
            choices,
            default: 0,
        },
        desc,
        in_play: false,
    }
}

/// 叩き分け（上流の HH / FT / CY / BD Group と CymbalFree）
pub const HH_GROUP: &str = "hh_group";
pub const FT_GROUP: &str = "ft_group";
pub const CY_GROUP: &str = "cy_group";
pub const BD_GROUP: &str = "bd_group";
pub const CYMBAL_FREE: &str = "cymbal_free";
/// 叩き分けを共通にしたとき、譜面の音とパッドの音のどちらを鳴らすか（上流の HH / FT / CY Priority）
pub const HH_PRIORITY: &str = "hh_priority";
pub const FT_PRIORITY: &str = "ft_priority";
pub const CY_PRIORITY: &str = "cy_priority";
/// 閉じたハイハットと左ペダルで、鳴っているハイハットの音を止める（上流の Muting LP）
pub const MUTING_LP: &str = "muting_lp";
/// 譜面のシンバルのチョーク（握って止める所）の扱い（並びは [`crate::game::ChokeMode`] と同じ）
pub const CHOKE: &str = "choke";
/// チョークの印の形（並びは [`crate::choke_look::ChokeLook`] と同じ）
pub const CHOKE_GRAPHICS: &str = "choke_graphics";
/// 自分で握ったチョークを拾い、結果の画面から譜面に書けるようにする
pub const PICK_CHOKES: &str = "pick_chokes";

const CHOKE_CHOICES: &[Choice] = choices![
    "grab" => tr("Grab", "自分で握る"),
    "auto" => tr("Auto", "自動で止める"),
    "off" => tr("OFF", "使わない"),
];

const CHOKE_GRAPHICS_CHOICES: &[Choice] = choices![
    "line_clamp" => tr("Line and Clamp", "線でつなぎ、挟む形"),
    "line" => tr("Line to the Stop", "線でつなぐ"),
    "outline" => tr("Outline", "白抜き"),
    "clamp" => tr("Clamp", "挟む形"),
];

const GROUP_SECTION: Tr = tr("Pad Grouping", "叩き分け");
/// 叩き分けを共通にしたとき鳴らす音（NX では Group の隣）
const PRIORITY_SECTION: Tr = tr("Sound When Grouped", "叩き分けないときの音");

/// 上流 `EHHGroup` の並び
const HH_GROUP_CHOICES: &[Choice] = choices![
    "hh0" => tr("HH-0 (all separate)", "HH-0（すべて叩き分ける）"),
    "hh1" => tr("HH-1 (left cymbal = hi-hat)", "HH-1（左シンバル＝ハイハット）"),
    "hh2" => tr("HH-2 (open = closed hi-hat)", "HH-2（オープン＝クローズ）"),
    "hh3" => tr("HH-3 (all grouped)", "HH-3（すべて同じ）"),
];
const FT_GROUP_CHOICES: &[Choice] = choices![
    "ft0" => tr("FT-0 (separate)", "FT-0（叩き分ける）"),
    "ft1" => tr("FT-1 (grouped with low tom)", "FT-1（ロータムと同じ）"),
];
const CY_GROUP_CHOICES: &[Choice] = choices![
    "cy0" => tr("CY-0 (separate)", "CY-0（叩き分ける）"),
    "cy1" => tr("CY-1 (grouped with ride)", "CY-1（ライドと同じ）"),
];
/// 上流 `EBDGroup` の並び
const BD_GROUP_CHOICES: &[Choice] = choices![
    "bd0" => tr("BD-0 (all separate)", "BD-0（すべて叩き分ける）"),
    "bd1" => tr("BD-1 (left bass = bass drum)", "BD-1（左バスドラム＝バスドラム）"),
    "bd2" => tr("BD-2 (left pedal = left bass)", "BD-2（左ペダル＝左バスドラム）"),
    "bd3" => tr("BD-3 (all grouped)", "BD-3（すべて同じ）"),
];
/// 上流 `EPlaybackPriority`
const PRIORITY_CHOICES: &[Choice] = choices![
    "chip" => tr("Chart's Sound", "譜面の音"),
    "pad" => tr("Pad's Sound", "叩いたパッドの音"),
];

/// 叩き分けの選択肢
const fn group_choice(key: &'static str, name: Tr, choices: &'static [Choice], desc: Tr) -> Def {
    Def {
        key,
        group: Group::Pads,
        section: GROUP_SECTION,
        name,
        kind: Kind::Choice {
            choices,
            default: 0,
        },
        desc,
        in_play: false,
    }
}

/// 鳴らす音の優先
const fn priority(key: &'static str, name: Tr, desc: Tr) -> Def {
    Def {
        key,
        group: Group::Pads,
        section: PRIORITY_SECTION,
        name,
        kind: Kind::Choice {
            choices: PRIORITY_CHOICES,
            default: 0,
        },
        desc,
        in_play: false,
    }
}

/// 特殊な音（ドラムのレーンに無い音。スプラッシュ・チャイナ・クラップなど）を曲を始める前に聞く。
/// 板で「この曲は次から聞かずに」にした曲は、ON でも聞かない（曲ごとの記録）
pub const ASK_SOUND_KINDS: &str = "ask_special_sounds";

/// 0.20 までの「曲を始める前に聞く」のキー。板の「次からは聞かずに」が全部の曲について書いていたので、
/// 曲ごとに変えたときに読まずに消し、どの曲も一度は聞き直す（[`Values::upgrade`]）
const OLD_ASK_SOUND_KINDS: &str = "ask_sound_kinds";

/// 特殊な音の種類ごとの扱いのキー（[`SoundKind::ALL`] の並び）
pub const SOUND_KIND_KEYS: [&str; 7] = [
    "sound_splash",
    "sound_china",
    "sound_cowbell",
    "sound_clap",
    "sound_tambourine",
    "sound_shaker",
    "sound_percussion",
];

/// 特殊な音の種類 `kind` の扱いのキー
pub fn sound_kind_key(kind: SoundKind) -> &'static str {
    let i = SoundKind::ALL.iter().position(|&k| k == kind).unwrap_or(0);
    SOUND_KIND_KEYS[i]
}

const SOUND_KIND_SECTION: Tr = tr("Special Sounds", "特殊な音");

/// 特殊な音の追加レーンの設定の欄（使う数・場所・パッドの絵・幅・譜面の追加レーン）
const EXTRA_LANE_SECTION: Tr = tr("Extra Lanes", "追加レーン");

/// 特殊な音の追加レーンを使う数（使わない・1 本・2 本）。使わない追加レーンにした種類は元のレーンで叩く
pub const EXTRA_LANE_COUNT: &str = "extra_lanes";

/// 追加レーンを使い始めたとき（使わない → 1 本・2 本）、どの種類も追加レーンに出していなければ出す種類。
/// 1 本なら全部を 1 本目、2 本ならシンバルを 1 本目・カウベルを 2 本目（[`Values::fill_extra_lanes`]）
const EXTRA_LANE_STARTERS: [SoundKind; 3] =
    [SoundKind::Splash, SoundKind::China, SoundKind::Cowbell];

/// 特殊な音の扱い（置かれたレーンで叩く、追加レーンで叩く、自動で鳴らす。[`crate::sound_kinds::KindPlace`] の順）
pub const SOUND_KIND_CHOICES: &[Choice] = choices![
    "play" => tr("Play", "叩く"),
    "lane1" => tr("Extra Lane 1", "追加レーン 1"),
    "lane2" => tr("Extra Lane 2", "追加レーン 2"),
    "auto" => tr("Auto", "自動"),
];

/// [`SOUND_KIND_CHOICES`] の「自動」の番号
const SOUND_KIND_AUTO: usize = 3;

/// 特殊な音の種類 1 つ。`auto` は既定で自動にするか
const fn sound_kind(key: &'static str, name: Tr, auto: bool, desc: Tr) -> Def {
    Def {
        key,
        group: Group::Pads,
        section: SOUND_KIND_SECTION,
        name,
        kind: Kind::Choice {
            choices: SOUND_KIND_CHOICES,
            default: if auto { SOUND_KIND_AUTO } else { 0 },
        },
        desc,
        in_play: false,
    }
}

/// 特殊な音を叩いたときに鳴らす音のキー（[`SoundKind::ALL`] の並び）。0 が電子ドラム、1 が譜面の音
pub const KIND_SOUND_KEYS: [&str; 7] = [
    "kind_sound_splash",
    "kind_sound_china",
    "kind_sound_cowbell",
    "kind_sound_clap",
    "kind_sound_tambourine",
    "kind_sound_shaker",
    "kind_sound_percussion",
];

/// 特殊な音の種類 `kind` を叩いたときに鳴らす音のキー
pub fn kind_sound_key(kind: SoundKind) -> &'static str {
    let i = SoundKind::ALL.iter().position(|&k| k == kind).unwrap_or(0);
    KIND_SOUND_KEYS[i]
}

const KIND_SOUND_SECTION: Tr = tr("Special Hit Sounds", "特殊な音を叩いたときの音");

/// 特殊な音を叩いたときの音の小見出し
pub fn kind_sound_section() -> &'static str {
    KIND_SOUND_SECTION.get()
}

/// 特殊な音を叩いたときの音の選択肢
const KIND_SOUND_CHOICES: &[Choice] = choices![
    "module" => tr("Drum Module", "電子ドラム"),
    "chart" => tr("Chart", "譜面の音"),
];

/// 特殊な音を叩いたときの音。既定は電子ドラム
const fn kind_sound(key: &'static str, name: Tr) -> Def {
    Def {
        key,
        group: Group::Pads,
        section: KIND_SOUND_SECTION,
        name,
        kind: Kind::Choice {
            choices: KIND_SOUND_CHOICES,
            default: 0,
        },
        desc: tr(
            "The sound when you hit this kind of note.\nDrum Module: your drum module's own sound.\nChart: the app plays the chart's sound. Turn that pad down on your module.\nWith Hit Sounds ON, the chart's sound plays either way.",
            "この音の音符を叩いたときの音です。\n電子ドラム: 電子ドラムの音のままです。\n譜面の音: アプリが譜面の音を鳴らします。電子ドラムのそのパッドの音量は本体で下げてください。\n「叩いた音」が ON なら、どちらでも譜面の音が鳴ります。",
        ),
        in_play: false,
    }
}

/// 特殊な音の追加レーン 1 本目・2 本目を差し込む所（[`crate::lane_layout::EXTRA_PLACES`] の添字）
pub const EXTRA_LANE_PLACES: [&str; 2] = ["extra_lane1_place", "extra_lane2_place"];
/// 特殊な音の追加レーン 1 本目・2 本目のパッドの絵（[`crate::lane_layout::ExtraPad`]）
pub const EXTRA_LANE_PADS: [&str; 2] = ["extra_lane1_pad", "extra_lane2_pad"];

/// 追加レーンを差し込む所の選択肢（並びは [`crate::lane_layout::EXTRA_PLACES`] と同じ）
const EXTRA_PLACE_CHOICES: &[Choice] = choices![
    "left" => tr("Left Edge", "左の端"),
    "lc" => tr("Right of LC", "LC の右"),
    "hh" => tr("Right of HH", "HH の右"),
    "lp" => tr("Right of LP", "LP の右"),
    "sd" => tr("Right of SD", "SD の右"),
    "ht" => tr("Right of HT", "HT の右"),
    "bd" => tr("Right of BD", "BD の右"),
    "lt" => tr("Right of LT", "LT の右"),
    "ft" => tr("Right of FT", "FT の右"),
    "cy" => tr("Right of CY", "CY の右"),
    "rd" => tr("Right of RD", "RD の右"),
    "right" => tr("Right Edge", "右の端"),
];

/// 追加レーンのパッドの絵の選択肢（並びは [`crate::lane_layout::ExtraPad`] と同じ）
const EXTRA_PAD_CHOICES: &[Choice] = choices![
    "cymbal" => tr("Cymbal", "シンバル"),
    "drum" => tr("Drum", "太鼓"),
];

/// 追加レーン `i`（0 が 1 本目）を差し込む所の設定
const fn extra_lane_place(i: usize, name: Tr, desc: Tr, default: usize) -> Def {
    Def {
        key: EXTRA_LANE_PLACES[i],
        group: Group::Pads,
        section: EXTRA_LANE_SECTION,
        name,
        kind: Kind::Choice {
            choices: EXTRA_PLACE_CHOICES,
            default,
        },
        desc,
        in_play: false,
    }
}

/// 追加レーン `i` のパッドの絵の設定
const fn extra_lane_pad(i: usize, name: Tr, desc: Tr) -> Def {
    Def {
        key: EXTRA_LANE_PADS[i],
        group: Group::Pads,
        section: EXTRA_LANE_SECTION,
        name,
        kind: Kind::Choice {
            choices: EXTRA_PAD_CHOICES,
            default: 0,
        },
        desc,
        in_play: false,
    }
}
/// 特殊な音の追加レーンを足して広がったレーンを、細くして元の幅に収めるか
pub const EXTRA_LANE_WIDTH: &str = "extra_lane_width";
/// 譜面が決めた追加レーン（`#EXLANE1`・`#EXLANE2`）を使う
pub const CHART_EXTRA_LANES: &str = "chart_extra_lanes";

const CYMBAL_KIND_DESC: Tr = tr(
    "Notes whose sound is named like this (they sit in the CY, LC or RD lane).\nPlay: hit them on a pad assigned to this sound in Input, or on the pad of their lane. Extra Lane: show them in an extra lane of their own (when Extra Lanes below is on). Auto: they play by themselves and don't count.",
    "音の名前でこの音と分かった音符です（CY・LC・RD などのレーンにあります）。\n叩く: 入力でこの音に割り当てたパッドか、置かれたレーンのパッドで叩きます。追加レーン: 足したレーンに出します（下の「追加レーン」を使うとき）。自動: 音だけ鳴らし、判定に入れません。",
);

const AUTO_KIND_DESC: Tr = tr(
    "Notes whose sound is named like this (authors put them in a nearby lane, like HT or SD).\nAuto: they play by themselves and don't count toward your score. Play: hit them like any note in their lane, or on a pad assigned to this sound. Extra Lane: show them in an extra lane of their own (when Extra Lanes below is on).",
    "音の名前でこの音と分かった音符です（作者が HT や SD など近いレーンに置いています）。\n自動: 音だけ鳴らし、判定やスコアに入れません。叩く: 置かれたレーンの音符として、またはこの音に割り当てたパッドで叩きます。追加レーン: 足したレーンに出します（下の「追加レーン」を使うとき）。",
);

/// 音量と鳴らすもの（上流の ChipVolume、AutoVolume、BGM Sound、BGMAdjust、Metronome）
pub const CHIP_VOLUME: &str = "chip_volume";
pub const AUTO_VOLUME: &str = "auto_volume";
/// メトロノームと練習の数え始めのクリックの音量、画面の効果音の音量（このアプリで足した）
pub const METRONOME_VOLUME: &str = "metronome_volume";
pub const SE_VOLUME: &str = "se_volume";
pub const BGM_SOUND: &str = "bgm_sound";
/// 曲ごとの音量をそろえる（[`crate::song_level`]）
pub const EVEN_SONGS: &str = "even_song_volume";
pub const BGM_ADJUST: &str = "bgm_adjust";
pub const METRONOME: &str = "metronome";
/// 叩いた音を鳴らしているあいだ、つないでいる音源（V シリーズ）のキット全体の音を消す。
/// 画面には音源をつないでいるときだけ、機種の名前で出す（config_view）
pub const MUTE_MODULE: &str = "mute_module_with_hit_sounds";

/// 叩く強さで叩いた音の大きさを変える度合い（[`crate::touch::Response::ALL`] と同じ並び）
pub const HIT_DYNAMICS: &str = "hit_dynamics";
/// 譜面が同じ音を小さい音量で別に登録した音符（ゴーストなど）を、強さが届く機器では叩いた強さに任せるか
pub const CHART_DYNAMICS: &str = "chart_dynamics";

const HIT_DYNAMICS_SECTION: Tr = tr("Hit Dynamics", "叩く強さ");

/// メニューで決定や戻るに必要な、叩く強さ（[`crate::menu_pads::Firmness::ALL`] と同じ並び）
pub const MENU_FIRMNESS: &str = "menu_hit_strength";

const MENU_FIRMNESS_CHOICES: &[Choice] = &[
    Choice {
        key: "any",
        label: tr("Any", "どの強さでも"),
    },
    Choice {
        key: "light",
        label: tr("Light", "弱め"),
    },
    Choice {
        key: "normal",
        label: tr("Normal", "ふつう"),
    },
    Choice {
        key: "firm",
        label: tr("Firm", "強め"),
    },
];

/// ドラムのパートの大きさをそろえる（[`crate::drum_mix::even_out`]）
pub const EVEN_PARTS: &str = "even_parts";

const DRUM_MIX_SECTION: Tr = tr("Drum Mix", "ドラムの音のバランス");

const HIT_DYNAMICS_CHOICES: &[Choice] = &[
    Choice {
        key: "off",
        label: tr("Off", "変えない"),
    },
    Choice {
        key: "low",
        label: tr("Low", "小さく"),
    },
    Choice {
        key: "normal",
        label: tr("Normal", "ふつう"),
    },
    Choice {
        key: "high",
        label: tr("High", "大きく"),
    },
];

const CHART_DYNAMICS_CHOICES: &[Choice] = &[
    Choice {
        key: "touch",
        label: tr("By Velocity", "叩いた強さで"),
    },
    Choice {
        key: "chart",
        label: tr("As Charted", "譜面のまま"),
    },
];

/// 音量ミキサーの系統ごとの音量（全体の音量の下に並べる順。[`crate::audio::Bus::ALL`] と同じ並び）
pub const VOLUMES: [&str; 4] = [AUTO_VOLUME, CHIP_VOLUME, METRONOME_VOLUME, SE_VOLUME];

/// 音量（0〜100 %、5 刻み）
const fn volume(key: &'static str, name: Tr, default: i64, desc: Tr) -> Def {
    Def {
        key,
        group: Group::Sound,
        section: tr("Volume", "音量"),
        name,
        kind: Kind::Number {
            min: 0,
            max: 100,
            step: 5,
            default,
            unit: tr(" %", " %"),
            zero: None,
        },
        desc,
        in_play: false,
    }
}

const RULE_SECTION: Tr = tr("Rules", "ルール");

/// ゲージの減り方の選択肢（上流 `EDamageLevel`。並びは MISS の減りにかける数 [`DAMAGE_FACTORS`] と同じ）
const DAMAGE_CHOICES: &[Choice] = &[
    Choice {
        key: "small",
        label: tr("Low", "少ない"),
    },
    Choice {
        key: "normal",
        label: tr("Normal", "ふつう"),
    },
    Choice {
        key: "large",
        label: tr("High", "多い"),
    },
];

/// MISS のゲージの減りにかける数（上流 `fDamageLevelFactor`）
const DAMAGE_FACTORS: [f64; 3] = [0.25, 0.5, 0.75];

/// 判定の幅 1 つ（上流 Config.ini の `[HitRange]`。上流は 0〜999）
const fn hit_window(key: &'static str, section: Tr, name: Tr, default: i64, desc: Tr) -> Def {
    Def {
        key,
        group: Group::Play,
        section,
        name,
        kind: Kind::Number {
            min: 0,
            max: 500,
            step: 1,
            default,
            unit: tr(" ms", " ms"),
            zero: None,
        },
        desc,
        in_play: false,
    }
}

const HIT_DESC: Tr = tr(
    "A hit within this many ms before or after a note gets this judgment (defaults: PERFECT 34, GREAT 67, GOOD 84, OK 117).\nHits outside the OK window are stray hits. Keep the windows widening from PERFECT to OK; if one is set wider than the next, the next is widened to match.",
    "音符の時刻から前後この幅までに叩くと、この判定になります（既定は PERFECT 34、GREAT 67、GOOD 84、OK 117）。\nOK の幅より外は空打ちです。PERFECT から OK の順に広くしてください。前の判定の幅が後の判定より広いときは、後の判定もそこまで広げて使います。",
);
const PEDAL_HIT_DESC: Tr = tr(
    "Judgment windows for the bass drum, left pedal and left bass drum only (defaults match the other lanes: PERFECT 34, GREAT 67, GOOD 84, OK 117).\nAs with the other lanes, if one window is set wider than the next, the next is widened to match.",
    "バスドラム・左ペダル・左バスドラムだけの判定の幅です（既定はほかのレーンと同じ PERFECT 34、GREAT 67、GOOD 84、OK 117）。\nほかのレーンと同じく、前の判定の幅が後の判定より広いときは、後の判定もそこまで広げて使います。",
);

/// オートのまとめての切り替え
pub const AUTO_ALL: &str = "auto_all";

/// オートの項目のキーと、そのキーで自動で叩くレーン（上流 `bAutoPlay` の LC〜RD。HH は閉と開の両方）。
/// 並びは上流の設定画面と同じ
pub const AUTO_LANES: [(&str, &[DrumLane]); 11] = [
    ("auto_lc", &[DrumLane::LC]),
    ("auto_hh", &[DrumLane::HH, DrumLane::HHO]),
    ("auto_lp", &[DrumLane::LP]),
    ("auto_lbd", &[DrumLane::LBD]),
    ("auto_sd", &[DrumLane::SD]),
    ("auto_bd", &[DrumLane::BD]),
    ("auto_ht", &[DrumLane::HT]),
    ("auto_lt", &[DrumLane::LT]),
    ("auto_ft", &[DrumLane::FT]),
    ("auto_cy", &[DrumLane::CY]),
    ("auto_rd", &[DrumLane::RD]),
];

const AUTO_KEYS: [&str; 11] = {
    let mut keys = [""; 11];
    let mut i = 0;
    while i < AUTO_LANES.len() {
        keys[i] = AUTO_LANES[i].0;
        i += 1;
    }
    keys
};

const AUTO_LANE_DESC: Tr = tr(
    "When ON, notes in this lane are played for you, sound included. Handy for working on the other lanes.\nPlays with any auto lane don't count toward your best records (Hi-Hat covers both closed and open).",
    "ON にすると、このレーンの音符を自動で叩きます（音も鳴らします）。ほかのレーンの練習に。\n自動のレーンがあるプレイは、ベストの記録に入れません（ハイハットはオープンも含みます）。",
);

/// すべての項目（設定の画面の並び）
pub const ALL: &[Def] = &[
    Def {
        key: AUTO_ALL,
        group: Group::Pads,
        section: AUTO_SECTION,
        name: tr("Auto Play", "自動演奏"),
        kind: Kind::All {
            members: &AUTO_KEYS,
        },
        desc: tr(
            "Turns auto play ON or OFF for every drum lane at once. You can also set lanes one by one below.\nPlays with every lane on auto are not recorded.",
            "ドラムのすべてのレーンの自動演奏を、まとめて ON / OFF にします。下の各レーンで 1 つずつも選べます。\n全部を自動にしたプレイは記録に残しません。",
        ),
        in_play: false,
    },
    auto_lane("auto_lc", tr("　Left Cymbal", "　左シンバル")),
    auto_lane("auto_hh", tr("　Hi-Hat", "　ハイハット")),
    auto_lane("auto_lp", tr("　Left Pedal", "　左ペダル")),
    auto_lane("auto_lbd", tr("　Left Bass Drum", "　左バスドラム")),
    auto_lane("auto_sd", tr("　Snare", "　スネア")),
    auto_lane("auto_bd", tr("　Bass Drum", "　バスドラム")),
    auto_lane("auto_ht", tr("　High Tom", "　ハイタム")),
    auto_lane("auto_lt", tr("　Low Tom", "　ロータム")),
    auto_lane("auto_ft", tr("　Floor Tom", "　フロアタム")),
    auto_lane("auto_cy", tr("　Right Cymbal", "　右シンバル")),
    auto_lane("auto_rd", tr("　Ride", "　ライド")),
    Def {
        key: DAMAGE_LEVEL,
        group: Group::Play,
        section: RULE_SECTION,
        name: tr("Gauge Damage", "ゲージの減り方"),
        kind: Kind::Choice {
            choices: DAMAGE_CHOICES,
            default: 1,
        },
        desc: tr(
            "How much the gauge drops when you miss a note (MISS).\nHas no effect while Risky is in use.",
            "見逃したとき（MISS）にゲージがどれだけ減るかを選びます。\nミスの許容数（Risky）を使うときは効きません。",
        ),
        in_play: false,
    },
    Def {
        key: RISKY,
        group: Group::Play,
        section: RULE_SECTION,
        name: tr("Risky", "ミスの許容数（Risky）"),
        kind: Kind::Number {
            min: 0,
            max: 10,
            step: 1,
            default: 0,
            unit: tr(" misses", " 回"),
            zero: Some(tr("OFF", "OFF")),
        },
        desc: tr(
            "Once your OKs and MISSes reach this count, the gauge runs out and you get STAGE FAILED (when Fail on Empty Gauge is ON).\nThe gauge starts full and drops by the same amount on every miss. OFF uses the normal gauge.",
            "OK と MISS がこの回数になると、ゲージが尽きて STAGE FAILED になります（「ゲージ切れで中断」が ON のとき）。\nゲージは満タンから始まり、ミスのたびに同じだけ減ります。OFF ならふつうのゲージです。",
        ),
        in_play: false,
    },
    Def {
        key: HAZARD,
        group: Group::Play,
        section: RULE_SECTION,
        name: tr("HAZARD", "GREAT・GOOD でも減る（HAZARD）"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "GREAT and GOOD drain the gauge as much as a MISS (with Risky, they use up your remaining misses).\nFor when you're going for nothing but PERFECTs.",
            "GREAT と GOOD でも、MISS と同じだけゲージが減ります（Risky なら残りの回数が減ります）。\nPERFECT だけを狙うときに。",
        ),
        in_play: false,
    },
    Def {
        key: TIGHT,
        group: Group::Play,
        section: RULE_SECTION,
        name: tr("Tight", "空打ちをミスに（Tight）"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "Hitting where there's no note gives a MISS: your combo breaks and the gauge drops (it isn't added to the MISS count).\nNot used in section practice.",
            "音符の無いところを叩くと MISS になり、コンボが切れてゲージが減ります（MISS の数には入れません）。\n区間練習では効きません。",
        ),
        in_play: false,
    },
    group_choice(
        HH_GROUP,
        tr("Hi-Hat Grouping", "ハイハットの叩き分け"),
        HH_GROUP_CHOICES,
        tr(
            "Whether the left cymbal, closed hi-hat and open hi-hat count as separate pads. Grouped lanes accept a hit on any of them.\nLanes the chart doesn't use are always grouped, since there's nothing to tell apart.",
            "左シンバル・ハイハット（閉）・ハイハット（開）を叩き分けるかを選びます。叩き分けないレーンは、どれを叩いても取れます。\n譜面で使っていないレーンは、叩き分けようがないので同じに扱います。",
        ),
    ),
    group_choice(
        FT_GROUP,
        tr("Floor Tom Grouping", "フロアタムの叩き分け"),
        FT_GROUP_CHOICES,
        tr(
            "Whether the low tom and floor tom count as separate pads.",
            "ロータムとフロアタムを叩き分けるかを選びます。",
        ),
    ),
    group_choice(
        CY_GROUP,
        tr("Cymbal Grouping", "シンバルの叩き分け"),
        CY_GROUP_CHOICES,
        tr(
            "Whether the right cymbal and ride count as separate pads. If the chart has no ride, they are grouped.",
            "右シンバルとライドを叩き分けるかを選びます。譜面にライドが無ければ同じに扱います。",
        ),
    ),
    group_choice(
        BD_GROUP,
        tr("Pedal Grouping", "ペダルの叩き分け"),
        BD_GROUP_CHOICES,
        tr(
            "Whether the left pedal, left bass drum and bass drum count as separate pads.\nIf no pad or key is assigned to the left bass drum, the bass drum can hit left bass drum notes even with BD-0.",
            "左ペダル・左バスドラム・バスドラムを叩き分けるかを選びます。\n左バスドラムにパッドもキーも割り当てていなければ、BD-0 でもバスドラムで左バスドラムの音符を取れます。",
        ),
    ),
    Def {
        key: CYMBAL_FREE,
        group: Group::Pads,
        section: GROUP_SECTION,
        name: tr("Group Left & Right Cymbals", "左右のシンバルを同じに扱う"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "The left and right cymbals count as one (either can hit notes for both).\nWhether the ride joins them follows Cymbal Grouping.",
            "左シンバルと右シンバルを同じに扱います（どちらで叩いても取れます）。\nライドも同じに扱うかは、「シンバルの叩き分け」に従います。",
        ),
        in_play: false,
    },
    Def {
        key: SKIP_MS,
        group: Group::Play,
        section: tr("Keys During Play", "演奏中のキー"),
        name: tr("Skip Length", "早送り・巻き戻しの幅"),
        kind: Kind::Number {
            min: 1000,
            max: 20000,
            step: 1000,
            default: 5000,
            unit: tr(" ms", " ms"),
            zero: None,
        },
        desc: tr(
            "During play, → skips ahead and ← skips back by this much (in practice they shift the section instead).\nPlays you skip through aren't recorded. Space or Pause pauses the game.",
            "演奏中に → で先へ、← で前へ、この幅だけ飛びます（練習では区間をずらします）。\n早送りや巻き戻しをしたプレイは記録に残しません。Space か Pause キーで一時停止します。",
        ),
        in_play: true,
    },
    Def {
        key: PAUSE_ON_BLUR,
        group: Group::Play,
        section: tr("Keys During Play", "演奏中のキー"),
        name: tr(
            "Pause When Switching Away",
            "ほかのウィンドウに移ったら一時停止",
        ),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "When ON, the game pauses if you switch to another window during play, such as after clicking a notification.\nPads still work while the game is in the background, so leave this OFF if you play with the window behind something else.",
            "ON にすると、演奏中に通知をクリックするなどしてほかのウィンドウへ移ったとき、一時停止します。\nパッドはウィンドウが後ろにあっても届くので、ほかのウィンドウを前に出したまま遊ぶときは OFF のままにしてください。",
        ),
        in_play: false,
    },
    Def {
        key: DISPLAY_MODE,
        group: Group::Display,
        section: EMPTY,
        name: tr("Display Mode", "画面モード"),
        kind: Kind::Choice {
            choices: DISPLAY_MODE_CHOICES,
            default: 0,
        },
        desc: tr(
            "Borderless fills the screen with a frameless window, so you can switch to other windows or show them on top instantly.\nFullscreen can get frames on screen slightly sooner, but the screen may go black for a moment when switching. Alt+Enter or F11 switches between windowed and the full-screen mode you used last, at any time.",
            "ボーダーレスは、枠のないウィンドウを画面いっぱいに広げます。ほかのウィンドウへすぐ切り替えたり、上に重ねたりできます。\nフルスクリーンは表示が少し早くなることがありますが、切り替えのときに画面が一瞬暗くなることがあります。Alt+Enter か F11 で、いつでもウィンドウと最後に使った方を切り替えられます。",
        ),
        in_play: true,
    },
    Def {
        key: WINDOW_SIZE,
        group: Group::Display,
        section: EMPTY,
        name: tr("Window Size", "ウィンドウサイズ"),
        kind: Kind::Choice {
            choices: WINDOW_SIZE_CHOICES,
            default: 0,
        },
        desc: tr(
            "Window size in windowed mode. It changes as soon as you pick it.\nLast Used: opens at the size you last resized it to.\nThe window always opens where it was last time.",
            "ウィンドウモードのときの大きさです。選ぶとすぐに変わります。\n前回のまま: 最後に手で変えた大きさで開きます。\nどれを選んでも、ウィンドウは前回と同じ位置に開きます。",
        ),
        in_play: false,
    },
    Def {
        key: VSYNC,
        group: Group::Display,
        section: DISPLAY_SMOOTH,
        name: tr("V-Sync", "垂直同期"),
        kind: Kind::Choice {
            choices: VSYNC_CHOICES,
            default: 0,
        },
        desc: tr(
            "ON: syncs frames to the monitor's refresh.\nLow Latency: stays synced but shows the newest frame without waiting, so it's quicker than ON with no tearing (same as ON on GPUs that don't support it).\nOFF: fastest, but the picture may tear.",
            "ON: モニターのリフレッシュレートに合わせて表示します。\n低遅延: 合わせたまま、待たずに最新のフレームを表示します。ON より早く、ティアリングも出ません（対応していない GPU では ON と同じ）。\nOFF: いちばん早いですが、画面が横にずれる（ティアリング）ことがあります。",
        ),
        in_play: true,
    },
    Def {
        key: FPS_LIMIT,
        group: Group::Display,
        section: DISPLAY_SMOOTH,
        name: tr("Frame Rate Limit", "フレームレートの上限"),
        kind: Kind::Choice {
            choices: FPS_LIMIT_CHOICES,
            default: 0,
        },
        desc: tr(
            "The most frames drawn per second. With V-Sync on Low Latency or OFF, a lower limit means less GPU heat and fan noise.\nA lower limit never delays hit sounds or judgment.",
            "1 秒間に描画するフレーム数の上限です。垂直同期が低遅延か OFF のときは、下げると GPU の発熱とファンの音を抑えられます。\n下げても、叩いた音と判定は遅れません。",
        ),
        in_play: true,
    },
    Def {
        key: BACKGROUND_FPS,
        group: Group::Display,
        section: DISPLAY_SMOOTH,
        name: tr("When in Background", "バックグラウンドのとき"),
        kind: Kind::Choice {
            choices: BACKGROUND_FPS_CHOICES,
            default: 0,
        },
        desc: tr(
            "While you're using another window, drops to 30 frames per second to give the GPU a rest.\nNever lowered during play or practice.",
            "ほかのウィンドウを使っているあいだ、フレームレートを 30 FPS に下げて GPU を休ませます。\n演奏中と練習中は下げません。",
        ),
        in_play: false,
    },
    Def {
        key: MONITOR,
        group: Group::Display,
        section: DISPLAY_SMOOTH,
        name: tr("Performance Overlay", "FPS と遅延の表示"),
        kind: Kind::Choice {
            choices: MONITOR_CHOICES,
            default: 0,
        },
        desc: tr(
            "Shows FPS and the time from a hit to its sound in the top-right corner. F9 also cycles it.\nJudgment uses the time of the hit, so this delay doesn't affect it.",
            "画面の右上に、FPS と、叩いてから音が鳴るまでの時間を表示します。F9 でも切り替えられます。\n判定は叩いた時刻で行うので、この遅れは判定に影響しません。",
        ),
        in_play: true,
    },
    Def {
        key: AUTO_SAVE_RESULT,
        group: Group::Play,
        section: tr("Records", "記録"),
        name: tr("Save New Record Screenshots", "記録更新時に結果画面を保存"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "When you set a new record, the result screen is saved as a PNG in the chart's folder (chart name.date_DRUMS_rank.png).\nF12 saves a screenshot to DTXManiaST in your Pictures folder at any time.",
            "記録を更新したとき、結果画面を PNG 画像で譜面と同じフォルダに保存します（譜面の名前.日時_DRUMS_ランク.png）。\nF12 を押すと、いつでも画面を「ピクチャ」フォルダの DTXManiaST に保存できます。",
        ),
        in_play: false,
    },
    percent(
        JUDGE_LINE_POS,
        tr("Scrolling", "流れ方"),
        tr("Judge Line Height", "判定ラインの高さ"),
        tr(
            "How far to raise the judge line from the bottom, in pixels (0–100). Notes, bar lines and sparks move with it.",
            "判定ラインを下から何ドット上げるか（0〜100）。音符と小節線、火花も一緒に動きます。",
        ),
    ),
    Def {
        key: REVERSE,
        group: Group::View,
        section: tr("Scrolling", "流れ方"),
        name: tr("Reverse", "下から上へ流す（Reverse）"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "Puts the judge line at the top and scrolls notes upward. Judge Line Height then moves it down.\nThe shutter on the side notes come from (the bottom) uses the Top Shutter value.",
            "判定ラインを上に置き、音符を下から上へ流します。「判定ラインの高さ」は下げる向きになります。\nシャッターは、音符が出てくる側（下）に「上のシャッター」の値を使います。",
        ),
        in_play: false,
    },
    view_choice(
        LANE_TYPE,
        VIEW_ORDER,
        tr("Lane Order", "レーンの並び"),
        LANE_TYPE_CHOICES,
        tr(
            "The order of the lanes between HH and LT. B keeps pedals and toms together, C keeps the toms together, and D is symmetrical.\nCY and RD follow RD Position. Pads and judgment text move with their lanes.",
            "HH と LT のあいだの並び。B はペダルとタム、C はタムをまとめ、D は左右対称。\nCY と RD は「RD の位置」で決まり、パッドや判定の文字も一緒に動きます。",
        ),
    ),
    view_choice(
        RD_POSITION,
        VIEW_ORDER,
        tr("RD Position", "RD の位置"),
        RD_POSITION_CHOICES,
        tr(
            "Whether the ride lane sits at the far right or to the left of the cymbal (CY).",
            "ライドシンバルのレーンを右端に置くか、シンバル（CY）の左に置くか。",
        ),
    ),
    view_choice(
        NOTE_COLORS,
        VIEW_ORDER,
        tr("Note Colors", "音符の色"),
        NOTE_COLORS_CHOICES,
        tr(
            "Changes some note colors so neighboring lanes are easier to tell apart.\nRed-Green Friendly: HT white, FT blue, CY light blue. Blue-Yellow Friendly: RD white, FT purple, CY teal.\nPads and lane flashes keep their colors.",
            "となりのレーンの音符を見分けやすいよう、いくつかの音符の色を変えます。\n赤と緑を見分けやすく: HT を白、FT を青、CY を水色に。青と黄を見分けやすく: RD を白、FT を紫、CY を青緑に。\nパッドやレーンの光の色は変わりません。",
        ),
    ),
    view_choice(
        HHO_GRAPHICS,
        VIEW_ORDER,
        tr("Open Hi-Hat Look", "オープンハイハットの見た目"),
        HHO_GRAPHICS_CHOICES,
        tr(
            "A has a ring around the note, B has no ring, and C looks the same as a closed hi-hat.",
            "A は音符のまわりに丸があり、B は丸がなく、C はクローズのハイハットと同じ見た目です。",
        ),
    ),
    view_choice(
        LBD_GRAPHICS,
        VIEW_ORDER,
        tr("Left Bass Drum Lane", "左バスドラムの表示"),
        LBD_GRAPHICS_CHOICES,
        tr(
            "Shows left bass drum (LBD) notes in light blue on the BD lane, on an extra lane to the right of LP (laid out like a real double pedal), or on the LP lane.\nLane flashes, judgment text and sparks appear on whichever lane shows the note.",
            "左バスドラム（LBD）の音符を、BD のレーンに水色で出すか、LP の右の専用レーン（本物のツインペダルと同じ並び）に出すか、LP のレーンに出すかを選びます。\nレーンの光・判定の文字・火花も、音符を出したレーンに出ます。",
        ),
    ),
    view_choice(
        RIM_GRAPHICS,
        VIEW_ORDER,
        tr("Snare Rim Notes", "スネアのリムの音符"),
        RIM_GRAPHICS_CHOICES,
        tr(
            "Snare notes whose sound is named like Rim or SideStick are rim notes. \"Split\" tells rimshots (marks on both ends) from cross sticks by the sound's name and tone, and picks the cross-stick look.\n\"One Kind\" treats both alike; OFF makes them look like normal notes.",
            "音の名前が Rim や SideStick のスネアの音符をリムの音符にします。「2 種に分ける」は、音の名前と響きでリムショット（両端に印）とクロススティックに分け、クロススティックの見た目を選びます。\n「まとめて」は 2 種を同じに扱い、「区別しない」は普通の音符と同じ見た目にします。",
        ),
    ),
    Def {
        key: STROKE_TAGS,
        group: Group::View,
        section: VIEW_ORDER,
        name: tr("Wrong Stroke Alerts", "違う叩き方の知らせ"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "When you hit a snare note on the wrong spot (head, rimshot or cross stick), a small tag under the judgment shows the right one.\nThe judgment itself never changes.",
            "スネアの音符をヘッド・リムショット・クロススティックの違う叩き方で叩いたとき、判定の下に正しい叩き方を小さく出します。\n判定は変わりません。",
        ),
        in_play: false,
    },
    Def {
        key: CROSS_RIM_OK,
        group: Group::View,
        section: VIEW_ORDER,
        name: tr("Rim OK on Cross Sticks", "クロスはリムでも可"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "Counts a rimshot on a cross-stick note as correct.\nFor kits or settings that don't send cross stick (XStick off, for example).",
            "クロススティックの音符をリムショットで叩いても合っているとします。\nクロススティックを送らない電子ドラムや設定（XStick を使わないなど）向けです。",
        ),
        in_play: false,
    },
    view_choice(
        SPECIAL_NOTES,
        VIEW_ORDER,
        tr("Special Sound Notes", "特殊な音の音符"),
        SPECIAL_NOTES_CHOICES,
        tr(
            "How splash and china notes look. Shape: splash is short, china has upturned ends. Color: splash is white, china is orange.\nClaps, cowbells and such that you play are split in three. With OFF, they look like normal notes.",
            "スプラッシュ・チャイナの音符の見た目です。形: スプラッシュは短く、チャイナは両はしが反った形に。色: スプラッシュは白、チャイナは橙に。\n「叩く」にしたクラップなどは 3 つに切った音符です。「区別しない」は普通の音符と同じ見た目です。",
        ),
    ),
    view_choice(
        CHOKE_GRAPHICS,
        VIEW_ORDER,
        tr("Choke Marks", "チョークの印"),
        CHOKE_GRAPHICS_CHOICES,
        tr(
            "How the spot to grab a cymbal (a choke) looks. Line and Clamp: a line runs from the cymbal note up to two arrows pinching from both sides. Line: the line ends in an outlined note. Outline: just the outlined note. Clamp: just the arrows.",
            "シンバルを握って止める所（チョーク）の見た目です。線でつなぎ、挟む形: シンバルの音符から止める所まで線を伸ばし、先に両はしから挟む三角。線でつなぐ: 線の先にふちだけの音符。白抜き: ふちだけの音符だけ。挟む形: 挟む三角だけ。",
        ),
    ),
    view_choice(
        AUTO_SOUND_NOTES,
        VIEW_ORDER,
        tr("Auto Sound Notes", "自動で鳴らす音の音符"),
        AUTO_SOUND_NOTES_CHOICES,
        tr(
            "Notes for sounds set to Auto under Special Sounds (like clap). Hidden only plays the sound; Faint shows them pale so you can see where they are.",
            "特殊な音で「自動」にした音（クラップなど）の音符です。「出さない」は音だけ鳴らし、「薄く出す」はどこで鳴るか分かるよう薄く流します。",
        ),
    ),
    view_choice(
        RIDE_BELL,
        VIEW_ORDER,
        tr("Ride Bell Notes", "ライドのベルの音符"),
        RIDE_BELL_CHOICES,
        tr(
            "How ride notes played on the bell (cup) look. Bells are found by their sound, or by bell marks set in DTX Web Editor.\nWith OFF they look like normal ride notes. Judgment never changes.",
            "ライドの音符のうち、ベル（カップ）の音の音符の見た目です。音で見分け、DTX Web Editor でベルの印を付けた譜面はそれに従います。\n「区別しない」は普通のライドの音符と同じ見た目です。判定は変わりません。",
        ),
    ),
    view_choice(
        HID_SUD,
        VIEW_HIDE,
        tr("Note Hiding", "音符を隠す"),
        HID_SUD_CHOICES,
        tr(
            "HIDDEN makes notes vanish as they near the judge line; SUDDEN keeps them hidden until they get close.\nHID-SUD does both, and STEALTH hides them the whole way (for practicing from memory).",
            "HIDDEN は判定ラインの近くで音符が消え、SUDDEN は判定ラインの近くまで来てから音符が出ます。\nHID-SUD は両方、STEALTH はずっと見えません（譜面を覚える練習に）。",
        ),
    ),
    percent(
        SHUTTER_IN,
        VIEW_HIDE,
        tr("Top Shutter", "上のシャッター"),
        tr(
            "How much of the side notes come from (the top) the shutter covers (0–100; 100 is the full screen height).",
            "音符が出てくる側（上）を、シャッターでどこまで隠すか（0〜100。100 で画面の高さ全部）。",
        ),
    ),
    percent(
        SHUTTER_OUT,
        VIEW_HIDE,
        tr("Bottom Shutter", "下のシャッター"),
        tr(
            "How much of the judge line side (the bottom) the shutter covers (0–100; 100 is the full screen height).",
            "判定ラインの側（下）を、シャッターでどこまで隠すか（0〜100。100 で画面の高さ全部）。",
        ),
    ),
    view_choice(
        DARK,
        VIEW_LANES,
        tr("Dark", "暗くする（Dark）"),
        DARK_CHOICES,
        tr(
            "Sets the three options below at once. HALF dims the lanes; FULL also hides bar lines, the judge line, lane flashes and the progress bar.\nYou can still change the three below one by one afterwards.",
            "下の 3 つをまとめて切り替えます。HALF はレーンを暗くし、FULL はさらに小節線・判定ライン・レーンの光・進み具合のバーを消します。\n選んだあとで下の 3 つを 1 つずつ変えることもできます。",
        ),
    ),
    view_choice(
        LANE_DISP,
        VIEW_LANES,
        tr("Lanes & Bar Lines", "レーンと小節線"),
        LANE_DISP_CHOICES,
        tr(
            "Whether to dim the lane background and whether to hide bar and beat lines.",
            "レーンの背景を暗くするか、小節線と拍線を消すかを選びます。",
        ),
    ),
    view_toggle(
        JUDGE_LINE_DISP,
        tr("Judge Line", "判定ライン"),
        tr(
            "Whether to show the judge line.",
            "判定ラインを出すかどうか。",
        ),
    ),
    view_toggle(
        LANE_FLUSH,
        tr("Lane Flash", "レーンの光"),
        tr(
            "Whether lanes light up when you hit.",
            "叩いたときにレーンを光らせるかどうか。",
        ),
    ),
    view_choice(
        ATTACK_EFFECT,
        VIEW_LANES,
        tr("Hit Effects", "叩いたときの効果"),
        ATTACK_EFFECT_CHOICES,
        tr(
            "How much of the sparks, stars and flying notes to show when you hit a note.",
            "音符を取ったときの火花・星・飛んでいく音符を、どこまで出すか。",
        ),
    ),
    view_choice(
        JUDGE_POSITION,
        VIEW_LANES,
        tr("Judgment Position", "判定の文字の位置"),
        JUDGE_POSITION_CHOICES,
        tr(
            "Shows PERFECT and the other judgments on the lanes or below the judge line. You can also turn them off.",
            "PERFECT などの文字を、レーンの上か、判定ラインの下に出します。出さないこともできます。",
        ),
    ),
    view_toggle(
        COMBO_DISP,
        tr("Combo", "コンボ"),
        tr(
            "Whether to show your combo count.",
            "コンボの数を出すかどうか。",
        ),
    ),
    view_toggle(
        TEMPO_CUES,
        tr("BPM and Tempo Changes", "BPM とテンポの変化"),
        tr(
            "Shows the current BPM in the left column (in the practice panel on the right during practice). Two measures before the tempo changes mid-song, the next BPM and a beat countdown appear, and the bar line where it changes turns orange (faster) or blue (slower).\nSmall wobbles in tempo aren't shown. In practice, the BPM is the tempo you actually hear.",
            "左の列（練習では右の練習の欄）に今の BPM を出します。曲の途中でテンポが変わるときは、2 小節前から次の BPM と残りの拍を出し、変わる所の小節線を、速くなるならオレンジ、遅くなるなら青にします。\n小さな揺れは知らせません。練習では、実際に鳴るテンポを出します。",
        ),
    ),
    Def {
        key: HIT_ERROR_BAR,
        group: Group::Play,
        section: tr("Timing Display", "ずれの表示"),
        name: tr("Hit Error Bar", "ずれのバー"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "Marks the timing of each hit under the score on the left (bottom left in practice). The center is ±0, left is early and right is late.\nMarks take the judgment's color and fade out. The ▼ and the number show the average of your last 20 hits.",
            "左のスコアの下（練習では左下）に、叩いたずれを印で出します。真ん中が ±0 で、左が早く、右が遅いです。\n印の色は判定の色で、少しずつ消えます。▼ と数字は直近 20 打の平均です。",
        ),
        in_play: true,
    },
    Def {
        key: MIN_COMBO,
        group: Group::View,
        section: VIEW_LANES,
        name: tr("Show Combo From", "コンボを出し始める数"),
        kind: Kind::Number {
            min: 1,
            max: 99999,
            step: 1,
            default: 10,
            unit: EMPTY,
            zero: None,
        },
        desc: tr(
            "The combo count appears once your combo reaches this number.",
            "コンボがこの数になったら、コンボの数を出します。",
        ),
        in_play: false,
    },
    Def {
        key: AVI,
        group: Group::Display,
        section: DISPLAY_MOVIE,
        name: tr("Background Video", "背景動画"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "Plays the song's background video behind the lanes.\nWindows only for now; MP4 and AVI files are played with Windows' own decoders.",
            "曲の背景動画を、レーンの後ろに流します。\n今は Windows だけで使えます（MP4 や AVI を Windows の機能で再生します）。",
        ),
        in_play: false,
    },
    Def {
        key: MOVIE_ALPHA,
        group: Group::Display,
        section: DISPLAY_MOVIE,
        name: tr("Lane Transparency", "レーンの透明度"),
        kind: Kind::Number {
            min: 0,
            max: 100,
            step: 10,
            default: 0,
            unit: tr(" %", " %"),
            zero: None,
        },
        desc: tr(
            "How see-through the lane background is (0–100 %). Raise it to see the video or background behind the lanes.",
            "レーンの背景をどれだけ透かすか（0〜100 %）。上げると、後ろの動画や背景が見えます。",
        ),
        in_play: false,
    },
    priority(
        HH_PRIORITY,
        tr("Hi-Hat Sound", "ハイハットの音"),
        tr(
            "With the hi-hat or left cymbal grouped, when you hit a note with a different pad, play either the chart note's sound or the sound of the pad you hit.",
            "ハイハットや左シンバルを叩き分けないとき、別のレーンの音符を取ったら、譜面の音符の音を鳴らすか、叩いたパッドの音を鳴らすかを選びます。",
        ),
    ),
    priority(
        FT_PRIORITY,
        tr("Floor Tom Sound", "フロアタムの音"),
        tr(
            "With the low and floor toms grouped, play either the chart note's sound or the sound of the pad you hit.",
            "ロータムとフロアタムを叩き分けないとき、譜面の音符の音を鳴らすか、叩いたパッドの音を鳴らすかを選びます。",
        ),
    ),
    priority(
        CY_PRIORITY,
        tr("Cymbal Sound", "シンバルの音"),
        tr(
            "With the cymbal and ride grouped, play either the chart note's sound or the sound of the pad you hit.",
            "シンバルとライドを叩き分けないとき、譜面の音符の音を鳴らすか、叩いたパッドの音を鳴らすかを選びます。",
        ),
    ),
    Def {
        key: MUTING_LP,
        group: Group::Pads,
        section: tr("Hi-Hat", "ハイハット"),
        name: tr("Hi-Hat Choke", "ハイハットを閉じたら音を止める"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "When a closed hi-hat (HH) or left pedal (LP) sound plays, any hi-hat still ringing (open ones too) is cut off, just like closing a real hi-hat. This applies to your hits, auto-played lanes and the chart's own hi-hat sounds alike.",
            "閉じたハイハット（HH）か左ペダル（LP）の音が鳴ったら、鳴り続けているハイハットの音（オープンも）を止めます。本物のハイハットを閉じたときと同じです。\n叩いた音のほか、自動演奏や譜面のハイハットの音にも効きます。",
        ),
        in_play: false,
    },
    Def {
        key: CHOKE,
        group: Group::Pads,
        section: tr("Cymbals", "シンバル"),
        name: tr("Cymbal Chokes", "シンバルのチョーク"),
        kind: Kind::Choice {
            choices: CHOKE_CHOICES,
            default: 0,
        },
        desc: tr(
            "Some charts mark where to grab a cymbal to stop its sound (a choke).\nGrab: you grab the cymbal edge. It's counted apart from your score. Drum kits that can't send chokes stop the sound for you.\nAuto: the sound always stops by itself. OFF: chokes are ignored.",
            "シンバルを握って音を止める所（チョーク）が書いてある譜面の扱いです。\n自分で握る: ふちを握って止めます。スコアとは別に数えます。チョークを送れない電子ドラムでは自動で止めます。\n自動で止める: いつも自動で止めます。使わない: チョークを無視します。",
        ),
        in_play: false,
    },
    Def {
        key: PICK_CHOKES,
        group: Group::Pads,
        section: tr("Cymbals", "シンバル"),
        name: tr("Pick Up My Chokes", "自分で握ったチョークを拾う"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "When you grab a cymbal within 4 seconds of hitting it, and the chart has no choke there, the spot is remembered. After the song, the Details page of the result shows them, and you can add them to the chart (HH twice, or C).\nNeeds a drum kit that sends chokes.",
            "シンバルを叩いて 4 秒以内に握り、譜面にチョークが無い所なら、その所を覚えておきます。曲のあとの結果の 2 ページ目（詳しい結果）に出し、譜面に書き足せます（HH を 2 回か C）。\nチョークを送れる電子ドラムで使えます。",
        ),
        in_play: false,
    },
    Def {
        key: ASK_SOUND_KINDS,
        group: Group::Pads,
        section: SOUND_KIND_SECTION,
        name: tr("Ask Before Playing", "曲を始める前に聞く"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "Songs can have sounds the drum lanes don't have, like splash, china or clap. When ON, such a song asks how to handle them before it starts, until you choose \"Don't Ask Again for This Song\" for it.\nWhen OFF, no song asks. Hit HH twice on the loading screen to choose again.",
            "スプラッシュ・チャイナ・クラップなど、ドラムのレーンに無い音がある曲を始めるとき、扱いをその場で選びます。「この曲は次から聞かずに始める」にした曲は聞きません。\nOFF にすると、どの曲も聞かずに始めます。読み込みの画面で HH を 2 回叩くと選び直せます。",
        ),
        in_play: false,
    },
    sound_kind(
        "sound_splash",
        tr("Splash", "スプラッシュ"),
        false,
        CYMBAL_KIND_DESC,
    ),
    sound_kind(
        "sound_china",
        tr("China", "チャイナ"),
        false,
        CYMBAL_KIND_DESC,
    ),
    sound_kind(
        "sound_cowbell",
        tr("Cowbell", "カウベル"),
        false,
        CYMBAL_KIND_DESC,
    ),
    sound_kind("sound_clap", tr("Clap", "クラップ"), true, AUTO_KIND_DESC),
    sound_kind(
        "sound_tambourine",
        tr("Tambourine", "タンバリン"),
        true,
        AUTO_KIND_DESC,
    ),
    sound_kind(
        "sound_shaker",
        tr("Shaker", "シェイカー"),
        true,
        AUTO_KIND_DESC,
    ),
    sound_kind(
        "sound_percussion",
        tr("Other Percussion", "そのほかの打楽器"),
        true,
        AUTO_KIND_DESC,
    ),
    Def {
        key: EXTRA_LANE_COUNT,
        group: Group::Pads,
        section: EXTRA_LANE_SECTION,
        name: tr("Extra Lanes", "追加レーン"),
        kind: Kind::Choice {
            choices: choices![
                "off" => tr("Off", "使わない"),
                "1" => tr("1 Lane", "1 本"),
                "2" => tr("2 Lanes", "2 本"),
            ],
            default: 0,
        },
        desc: tr(
            "Extra lanes for special sounds like splash or cowbell, for a kit with extra pads.\nOff: special sounds stay in their lanes. 1 or 2 Lanes: choose which sounds go to each lane in Special Sounds above. A lane shows in songs that have its sounds.",
            "スプラッシュやカウベルなどの特殊な音を、いつものレーンとは別のレーンに出します。パッドを足したセット向けです。\n使わない: 特殊な音は元のレーンに出します。1 本・2 本: どの音をどのレーンに出すかは、上の「特殊な音」で選びます。その音がある曲にだけレーンが出ます。",
        ),
        in_play: false,
    },
    extra_lane_place(
        0,
        tr("Extra Lane 1 Position", "追加レーン 1 の場所"),
        tr(
            "Where Extra Lane 1 goes: at the left or right edge, or just right of a lane. Put it where its pad is on your kit.",
            "追加レーン 1 を出す場所です。左の端か右の端、または選んだレーンのすぐ右に出します。叩くパッドの場所に合わせられます。",
        ),
        0,
    ),
    extra_lane_pad(
        0,
        tr("Extra Lane 1 Pad", "追加レーン 1 のパッド"),
        tr(
            "The pad drawn under Extra Lane 1. Pick Drum for drum sounds. It doesn't change how notes are judged.",
            "追加レーン 1 の下に出すパッドの絵です。太鼓の音を出すなら太鼓にします。判定は変わりません。",
        ),
    ),
    extra_lane_place(
        1,
        tr("Extra Lane 2 Position", "追加レーン 2 の場所"),
        tr(
            "Where Extra Lane 2 goes: at the left or right edge, or just right of a lane. If both lanes are in the same place, Extra Lane 1 is on the left.",
            "追加レーン 2 を出す場所です。左の端か右の端、または選んだレーンのすぐ右に出します。1 と同じ場所なら 1 の右に出します。",
        ),
        11,
    ),
    extra_lane_pad(
        1,
        tr("Extra Lane 2 Pad", "追加レーン 2 のパッド"),
        tr(
            "The pad drawn under Extra Lane 2. Pick Drum for drum sounds. It doesn't change how notes are judged.",
            "追加レーン 2 の下に出すパッドの絵です。太鼓の音を出すなら太鼓にします。判定は変わりません。",
        ),
    ),
    Def {
        key: EXTRA_LANE_WIDTH,
        group: Group::Pads,
        section: EXTRA_LANE_SECTION,
        name: tr("Extra Lane Width", "追加レーンの幅"),
        kind: Kind::Choice {
            choices: choices![
                "fit" => tr("Fit (Narrower Lanes)", "細くして収める"),
                "wide" => tr("Full Width", "そのままの幅"),
            ],
            default: 1,
        },
        desc: tr(
            "Fit: all lanes get a little narrower so the screen layout stays the same. Full Width: lanes keep their width, and the combo and jacket on the right get smaller.",
            "細くして収める: レーンを少しずつ細くして、画面の並びはそのままにします。そのままの幅: レーンの幅は変えず、右のコンボやジャケットを小さくします。",
        ),
        in_play: false,
    },
    Def {
        key: CHART_EXTRA_LANES,
        group: Group::Pads,
        section: EXTRA_LANE_SECTION,
        name: tr("Use the Song's Extra Lanes", "曲で決めた追加レーンを使う"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "Some songs say which sounds go to the extra lanes (set in DTX Web Editor). When ON, those songs use their own extra lanes instead of the Special Sounds settings, up to the number of lanes above. Sounds set to Auto stay auto.",
            "どの音を追加レーンに出すかを決めてある曲があります（DTX Web Editor で決められます）。ON なら、その曲では「特殊な音」の設定の代わりに曲で決めた追加レーンを使います（上で選んだ本数まで）。自動にした音は自動のままです。",
        ),
        in_play: false,
    },
    kind_sound("kind_sound_splash", tr("Splash", "スプラッシュ")),
    kind_sound("kind_sound_china", tr("China", "チャイナ")),
    kind_sound("kind_sound_cowbell", tr("Cowbell", "カウベル")),
    kind_sound("kind_sound_clap", tr("Clap", "クラップ")),
    kind_sound("kind_sound_tambourine", tr("Tambourine", "タンバリン")),
    kind_sound("kind_sound_shaker", tr("Shaker", "シェイカー")),
    kind_sound(
        "kind_sound_percussion",
        tr("Other Percussion", "そのほかの打楽器"),
    ),
    volume(
        AUTO_VOLUME,
        tr("BGM Volume", "BGM の音量"),
        80,
        tr(
            "Volume of the song: the BGM plus the chart's sound effects, auto-played lanes and song previews (applied on top of Master Volume).",
            "曲の音の音量です。BGM のほか、譜面の効果音、自動で叩くレーンの音、選曲のプレビューも入ります（全体の音量にさらにかけます）。",
        ),
    ),
    volume(
        CHIP_VOLUME,
        tr("Hit Sound Volume", "叩いた音の音量"),
        100,
        tr(
            "Volume of the chart sounds played when you hit (applied on top of Master Volume). Harder hits play louder.\nIf you play with your drum module's own sounds, set Hit Sounds to OFF.",
            "叩いたときに鳴らす譜面の音の音量です（全体の音量にさらにかけます）。強く叩くほど大きく鳴ります。\n電子ドラムの音源の音で叩くなら、「叩いた音」を OFF にします。",
        ),
    ),
    volume(
        METRONOME_VOLUME,
        tr("Metronome Volume", "メトロノームの音量"),
        100,
        tr(
            "Volume of the metronome and the count-in clicks in section practice (applied on top of Master Volume).",
            "メトロノームと、区間練習のカウントのクリックの音量です（全体の音量にさらにかけます）。",
        ),
    ),
    volume(
        SE_VOLUME,
        tr("Menu Sound Volume", "効果音の音量"),
        100,
        tr(
            "Volume of menu sounds such as cursor moves, selections and the voice on the result screen (applied on top of Master Volume).\nThe chart's own sound effects follow BGM Volume.",
            "カーソルを動かす音・決定の音・結果の画面の声など、画面の効果音の音量です（全体の音量にさらにかけます）。\n譜面の効果音は BGM の音量に入ります。",
        ),
    ),
    Def {
        key: BGM_SOUND,
        group: Group::Sound,
        section: tr("Playback", "鳴らす音"),
        name: tr("Play BGM", "BGM を鳴らす"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "When OFF, the song's BGM is muted. Other sounds in the chart, such as sound effects, still play.",
            "OFF にすると、曲の BGM を鳴らしません。効果音など、譜面に入っているほかの音は鳴ります。",
        ),
        in_play: false,
    },
    Def {
        key: EVEN_SONGS,
        group: Group::Sound,
        section: tr("Playback", "鳴らす音"),
        name: tr("Normalize Song Volume", "曲ごとの音量をそろえる"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "When a song loads, measures how loud its BGM is and turns it up or down to a common level, so you don't have to change the volume for every song. The chart's drum sounds move with it, so their balance with the BGM stays the same. Song previews are evened out too.\nYour drum module's own sounds aren't changed. When OFF, songs play at their own volume.",
            "曲を読み込むときに BGM の大きさを測り、どの曲も同じくらいの大きさになるよう上げ下げします。曲を変えるたびに音量を直さなくて済みます。譜面のドラムの音も一緒に動かすので、BGM との釣り合いは変わりません。選曲のプレビューもそろえます。\n電子ドラムの音源の音は変えません。OFF にすると、曲ごとの元の大きさで鳴らします。",
        ),
        in_play: false,
    },
    Def {
        key: METRONOME,
        group: Group::Sound,
        section: tr("Playback", "鳴らす音"),
        name: tr("Metronome", "メトロノーム"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "Clicks on every beat, accented on the first beat of each measure. You can also switch it from the pause menu during play.\nSection practice uses the Metronome option in the Practice settings instead.",
            "拍ごとにクリックを鳴らします（小節の頭は強く）。演奏中も一時停止から切り替えられます。\n区間練習では、「練習」の設定の「メトロノーム」に従います。",
        ),
        in_play: true,
    },
    Def {
        key: MUTE_MODULE,
        group: Group::Sound,
        section: tr("Playback", "鳴らす音"),
        name: tr(
            "Mute Drum Module With Hit Sounds",
            "叩いた音を鳴らすあいだ電子ドラムの音を消す",
        ),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "While Hit Sounds is ON, turns your drum module's kit volume all the way down during play, so you hear only the app's sounds.",
            "「叩いた音」が ON のあいだ、演奏中は電子ドラムのキットの音量を下げきって、アプリの音だけが聞こえるようにします。",
        ),
        in_play: false,
    },
    Def {
        key: HIT_DYNAMICS,
        group: Group::Sound,
        section: HIT_DYNAMICS_SECTION,
        name: tr("Velocity Sensitivity", "叩く強さで音量を変える"),
        kind: Kind::Choice {
            choices: HIT_DYNAMICS_CHOICES,
            default: 2,
        },
        desc: tr(
            "Changes how loud the chart's drum sounds play by how hard you hit, on e-drums and pads that send velocity.\nHit at your usual strength and they play as charted; harder is louder, softer is quieter. Your usual strength is learned per device and pad from your hits. The keyboard always plays as charted.",
            "電子ドラムやパッドで叩いた強さで、叩いた音（譜面の音）の大きさを変えます。\nいつもの強さで叩くと譜面どおり、強く叩くと大きく、弱く叩くと小さく鳴ります。いつもの強さは、機器とパッドごとに叩いた音から覚えます。キーボードはいつも譜面どおりです。",
        ),
        in_play: false,
    },
    Def {
        key: CHART_DYNAMICS,
        group: Group::Sound,
        section: HIT_DYNAMICS_SECTION,
        name: tr("Ghost Note Volume", "譜面の強弱（ゴーストなど）"),
        kind: Kind::Choice {
            choices: CHART_DYNAMICS_CHOICES,
            default: 0,
        },
        desc: tr(
            "Many charts play the same sound quieter for ghost notes and soft hits.\nBy Velocity: on devices that send velocity, those notes play at the sound's normal volume and your hit sets how loud they are. As Charted: they stay quieter as the chart sets them. The keyboard and auto lanes always play as charted.",
            "譜面には、同じ音を小さい音量で鳴らす音符（ゴーストや弱い打ち）がよくあります。\n叩いた強さで: 強さが届く機器では、その音符もその音のふつうの大きさにして、大きさは叩いた強さで決めます。譜面のまま: 譜面どおり小さく鳴らします。キーボードと自動で叩くレーンは、いつも譜面どおりです。",
        ),
        in_play: false,
    },
    Def {
        key: EVEN_PARTS,
        group: Group::Sound,
        section: DRUM_MIX_SECTION,
        name: tr("Balance Drum Parts", "パートの大きさをそろえる"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "When a song loads, measures how loud each drum part (hi-hat, cymbals, toms and so on) is and brings them closer to a typical balance. The snare and bass drum stay as the song has them, so the balance with the BGM doesn't change.\nWhen OFF, the drums play at the chart's own volumes.",
            "曲を読み込むときに、ハイハット・シンバル・タムなどパートごとに音の大きさを測り、よくある釣り合いに近づけます。スネアとバスドラムは曲のままなので、BGM との釣り合いは変わりません。\nOFF にすると、譜面どおりの大きさで鳴らします。",
        ),
        in_play: false,
    },
    Def {
        key: AUDIO_OUTPUT,
        group: Group::Sound,
        section: OUTPUT_SECTION,
        name: tr("Audio Output", "音の出し方"),
        kind: Kind::Choice {
            choices: AUDIO_OUTPUT_CHOICES,
            default: 0,
        },
        desc: tr(
            "Low Latency: the game takes over your speakers or headphones so sounds come out sooner after you hit. While the game is open, other apps such as your browser or voice chat can't play sound.\nStandard: plays along with other apps.\nIf you only play with your drum module's own sounds, Standard is fine.",
            "低遅延: このゲームが音の出口を独り占めして、叩いてから音が鳴るまでを短くします。ゲームを開いているあいだは、ブラウザや通話などほかのアプリの音が鳴りません。\n標準: ほかのアプリの音と一緒に鳴らします。\n電子ドラムの音源の音だけで叩くなら、標準のままで構いません。",
        ),
        in_play: false,
    },
    Def {
        key: AUDIO_BUFFER,
        group: Group::Sound,
        section: OUTPUT_SECTION,
        name: tr("Buffer Size", "バッファの長さ"),
        kind: Kind::Number {
            min: 0,
            max: 20,
            step: 1,
            default: 0,
            unit: tr(" ms", " ms"),
            zero: Some(tr("Auto", "自動")),
        },
        desc: tr(
            "How much sound is prepared ahead in Low Latency. Shorter means less delay. If the sound crackles or cuts out, make it longer.\nAuto: the shortest length your device allows (never below 3 ms).",
            "低遅延のときに、先に用意しておく音の長さです。短いほど遅れが減ります。音がプツプツ途切れるときは長くします。\n自動: 機器が使える一番短い長さ（3 ms より短くはしません）。",
        ),
        in_play: false,
    },
    Def {
        key: BGM_ADJUST,
        group: Group::Timing,
        section: EMPTY,
        name: tr("BGM Offset", "BGM の補正"),
        kind: Kind::Number {
            min: -99,
            max: 99,
            step: 1,
            default: 0,
            unit: tr(" ms", " ms"),
            zero: None,
        },
        desc: tr(
            "Shifts when the BGM and sound effects play (positive is later). For songs whose BGM is out of step with the chart.\n-99 to 99 ms.",
            "BGM と効果音を鳴らすタイミングをずらします（プラスで遅く）。譜面と BGM が合っていない曲に使います。\n-99 〜 99 ms。",
        ),
        in_play: false,
    },
    hit_window(
        HIT_KEYS[0],
        tr("Judgment Windows", "判定の幅"),
        tr("PERFECT Window", "PERFECT の幅"),
        34,
        HIT_DESC,
    ),
    hit_window(
        HIT_KEYS[1],
        tr("Judgment Windows", "判定の幅"),
        tr("GREAT Window", "GREAT の幅"),
        67,
        HIT_DESC,
    ),
    hit_window(
        HIT_KEYS[2],
        tr("Judgment Windows", "判定の幅"),
        tr("GOOD Window", "GOOD の幅"),
        84,
        HIT_DESC,
    ),
    hit_window(
        HIT_KEYS[3],
        tr("Judgment Windows", "判定の幅"),
        tr("OK Window", "OK の幅"),
        117,
        HIT_DESC,
    ),
    hit_window(
        PEDAL_HIT_KEYS[0],
        tr("Judgment Windows (Pedals)", "判定の幅（ペダル）"),
        tr("PERFECT Window", "PERFECT の幅"),
        34,
        PEDAL_HIT_DESC,
    ),
    hit_window(
        PEDAL_HIT_KEYS[1],
        tr("Judgment Windows (Pedals)", "判定の幅（ペダル）"),
        tr("GREAT Window", "GREAT の幅"),
        67,
        PEDAL_HIT_DESC,
    ),
    hit_window(
        PEDAL_HIT_KEYS[2],
        tr("Judgment Windows (Pedals)", "判定の幅（ペダル）"),
        tr("GOOD Window", "GOOD の幅"),
        84,
        PEDAL_HIT_DESC,
    ),
    hit_window(
        PEDAL_HIT_KEYS[3],
        tr("Judgment Windows (Pedals)", "判定の幅（ペダル）"),
        tr("OK Window", "OK の幅"),
        117,
        PEDAL_HIT_DESC,
    ),
    Def {
        key: MENU_FIRMNESS,
        group: Group::Input,
        section: tr("Menus", "メニューの操作"),
        name: tr("Menu Hit Strength", "決定・戻るに必要な強さ"),
        kind: Kind::Choice {
            choices: MENU_FIRMNESS_CHOICES,
            default: 2,
        },
        desc: tr(
            "How hard you need to hit to select, go back or open something in the menus. Brushing a cymbal won't switch the screen.\nMeasured against your usual strength on each pad. Scrolling works however softly you hit.",
            "メニューで、決定や戻るなどのパッドが効くのに必要な強さです。シンバルに触れただけで画面が変わるのを防ぎます。\nパッドごとの「いつもの強さ」（演奏で叩いた打撃から覚えます）と比べます。曲や項目を送るパッドは、弱く叩いても効きます。",
        ),
        in_play: false,
    },
    Def {
        key: DEMO_SONG,
        group: Group::Songs,
        section: SONG_FOLDERS,
        name: tr("Included Demo Song", "最初から入っている曲"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "Shows “Neon Skyline”, the song that comes with the game, in your song list. It has four difficulties.\nTurn it OFF once you have songs of your own. Your records on it are kept.",
            "ゲームに付いている曲「Neon Skyline」を、曲の一覧に出します。難易度は 4 つあります。\n自分の曲を追加したら、OFF にすると一覧から消せます。遊んだ記録は残ります。",
        ),
        in_play: false,
    },
    Def {
        key: SMALL_UPDATES,
        group: Group::App,
        section: EMPTY,
        name: tr("Include Small Updates", "小さなアップデートも知らせる"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "When ON, you're also told about small updates that only change the last number (like 0.15.3 → 0.15.4). With Automatic, they're downloaded.\nWhen OFF, only bigger ones (like 0.15 → 0.16).\nCheck for Updates always includes small updates.",
            "ON にすると、最後の数だけが上がる小さなアップデート（0.15.3 → 0.15.4 など）も知らせます（「自動」ならダウンロードします）。\nOFF なら、1 つ目か 2 つ目の数が上がる大きなアップデート（0.15 → 0.16 など）だけを知らせます。\n「アップデートを確認」では、いつも小さなものも探します。",
        ),
        in_play: false,
    },
    Def {
        key: DISCORD,
        group: Group::App,
        section: tr("Discord", "Discord"),
        name: tr("Show Song on Discord", "Discord に遊んでいる曲を出す"),
        kind: Kind::Toggle { default: false },
        desc: tr(
            "When ON, your Discord profile shows the song and difficulty you're playing and the time left. Scores and records are never shared.\nIt works while the Discord app is open on this PC (not Discord in a browser).",
            "ON にすると、Discord のプロフィールやフレンドの一覧に、遊んでいる曲名と難易度、残り時間が出ます。スコアや記録は出しません。\nこの PC で Discord のアプリを開いているときに出ます（ブラウザの Discord では出ません）。",
        ),
        in_play: false,
    },
    Def {
        key: CRASH_ASK,
        group: Group::App,
        // Discord の見出しの下に入らないように、間を空けて置く
        section: tr(" ", " "),
        name: tr("Ask to Report Errors", "エラーで終了したら報告するか聞く"),
        kind: Kind::Toggle { default: true },
        desc: tr(
            "If the game quits because of an error, it asks on the next start whether you want to report it to the developer.\nNothing is sent on its own. You read the report on GitHub and submit it yourself.",
            "エラーで終了したとき、次に起動したときに、開発者に知らせるかどうかを聞きます。\n勝手に送ることはありません。GitHub の画面で内容を確かめて、自分で送ります。",
        ),
        in_play: false,
    },
];

/// キーの項目。表に無いキーはプログラムの誤り
pub fn def(key: &str) -> &'static Def {
    ALL.iter()
        .find(|d| d.key == key)
        .unwrap_or_else(|| panic!("no setting named {key}"))
}

/// 分類 `group` の項目（表の並び。この OS で使えないものは除く）
pub fn in_group(group: Group) -> impl Iterator<Item = &'static Def> {
    ALL.iter().filter(move |d| d.group == group && available(d))
}

/// この OS で使える項目か（音の出し方は Windows だけ）
pub fn available(d: &Def) -> bool {
    cfg!(windows) || !matches!(d.key, AUDIO_OUTPUT | AUDIO_BUFFER)
}

/// 既定の値（[`Values::raw`] と同じ形）。まとめての項目は、ほかの既定が全部同じならその値
pub fn default_raw(key: &str) -> Option<i64> {
    match def(key).kind {
        Kind::Toggle { default } => Some(i64::from(default)),
        Kind::Choice { default, .. } => Some(default as i64),
        Kind::Number { default, .. } => Some(default),
        Kind::All { members } => {
            let first = default_raw(members.first()?)?;
            members
                .iter()
                .all(|m| default_raw(m) == Some(first))
                .then_some(first)
        }
    }
}

/// 項目の値（config.toml の `[settings]`）。書いていないキーは既定の値
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Values(BTreeMap<String, toml::Value>);

impl Values {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 値を書いてあるか（書いていなければ既定の値になる）
    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// ON / OFF の値。まとめての項目は、全部 ON なら true
    pub fn flag(&self, key: &str) -> bool {
        match def(key).kind {
            Kind::Toggle { default } => self
                .0
                .get(key)
                .and_then(toml::Value::as_bool)
                .unwrap_or(default),
            Kind::All { members } => members.iter().all(|m| self.flag(m)),
            _ => false,
        }
    }

    /// 数の値（範囲に収め、刻みにそろえる）
    pub fn number(&self, key: &str) -> i64 {
        let Kind::Number {
            min,
            max,
            step,
            default,
            ..
        } = def(key).kind
        else {
            return 0;
        };
        let v = self
            .0
            .get(key)
            .and_then(toml::Value::as_integer)
            .unwrap_or(default);
        snap(v, min, max, step)
    }

    /// 選択肢の何番目か（読めない名前なら既定）
    pub fn choice(&self, key: &str) -> usize {
        let Kind::Choice { choices, default } = def(key).kind else {
            return 0;
        };
        self.0
            .get(key)
            .and_then(toml::Value::as_str)
            .and_then(|s| choices.iter().position(|c| c.key == s))
            .unwrap_or(default)
    }

    /// 画面に出す値
    pub fn label(&self, key: &str) -> String {
        let on_off = |b: bool| (if b { "ON" } else { "OFF" }).to_owned();
        match def(key).kind {
            Kind::Toggle { .. } => on_off(self.flag(key)),
            Kind::Choice { choices, .. } => choices[self.choice(key)].label.get().to_owned(),
            Kind::Number { unit, zero, .. } => match (self.number(key), zero) {
                (0, Some(z)) => z.get().to_owned(),
                (n, _) => format!("{n}{}", unit.get()),
            },
            Kind::All { members } => {
                let on = members.iter().filter(|m| self.flag(m)).count();
                if on == members.len() {
                    on_off(true)
                } else if on == 0 {
                    on_off(false)
                } else {
                    "-".to_owned()
                }
            }
        }
    }

    /// 設定の画面で扱う形の値。ON / OFF は 1 と 0、選択肢は何番目か、数はそのまま。
    /// まとめての項目は全部 ON なら 1、全部 OFF なら 0、混ざっていれば `None`
    pub fn raw(&self, key: &str) -> Option<i64> {
        match def(key).kind {
            Kind::Toggle { .. } => Some(i64::from(self.flag(key))),
            Kind::Choice { .. } => Some(self.choice(key) as i64),
            Kind::Number { .. } => Some(self.number(key)),
            Kind::All { members } => {
                let on = members.iter().filter(|m| self.flag(m)).count();
                match on {
                    0 => Some(0),
                    n if n == members.len() => Some(1),
                    _ => None,
                }
            }
        }
    }

    /// [`Values::raw`] の形で値を決める（範囲の外は端に、数は刻みにそろえる）。
    /// まとめての項目は、ほかの ON / OFF をすべて同じにする
    pub fn set_raw(&mut self, key: &str, v: i64) {
        match def(key).kind {
            Kind::Toggle { .. } => self.set(key, toml::Value::Boolean(v != 0)),
            Kind::Choice { choices, .. } => {
                let i = v.clamp(0, choices.len() as i64 - 1) as usize;
                self.set(key, toml::Value::String(choices[i].key.to_owned()));
                if key == DARK {
                    self.apply_dark(i);
                }
                if key == EXTRA_LANE_COUNT {
                    self.fill_extra_lanes();
                }
            }
            Kind::Number { min, max, step, .. } => {
                self.set(key, toml::Value::Integer(snap(v, min, max, step)));
            }
            Kind::All { members } => {
                for m in members {
                    self.set(m, toml::Value::Boolean(v != 0));
                }
            }
        }
    }

    /// Dark を選んだら、レーンと小節線・判定ライン・レーンの光をそろえる（上流の設定画面と同じ）
    fn apply_dark(&mut self, dark: usize) {
        let (lanes, lines) = match dark {
            2 => (3, false),
            1 => (1, true),
            _ => (0, true),
        };
        self.set(
            LANE_DISP,
            toml::Value::String(LANE_DISP_CHOICES[lanes].key.to_owned()),
        );
        self.set(JUDGE_LINE_DISP, toml::Value::Boolean(lines));
        self.set(LANE_FLUSH, toml::Value::Boolean(lines));
    }

    /// Dark が FULL（進み具合のバーも消す）
    pub fn dark_full(&self) -> bool {
        self.choice(DARK) == 2
    }

    /// 画面の出し方
    pub fn display_mode(&self) -> DisplayMode {
        DisplayMode::ALL[self.choice(DISPLAY_MODE)]
    }

    pub fn set_display_mode(&mut self, mode: DisplayMode) {
        self.set_raw(DISPLAY_MODE, mode as i64);
    }

    /// 前の版のキーを今のキーに写す（読んだときに 1 回）。写したら true
    ///
    /// - 0.4.2 までの `fullscreen = true` は、画面の出し方の「全画面」
    /// - 0.8 までの `vsync = true / false` は、垂直同期の「ON」「OFF」
    pub fn upgrade(&mut self) -> bool {
        let mut changed = false;
        if let Some(old) = self.0.remove(OLD_FULLSCREEN) {
            if !self.0.contains_key(DISPLAY_MODE) && old.as_bool() == Some(true) {
                self.set_display_mode(DisplayMode::Fullscreen);
            }
            changed = true;
        }
        if let Some(on) = self.0.get(VSYNC).and_then(toml::Value::as_bool) {
            self.set_vsync(if on { Vsync::On } else { Vsync::Off });
            changed = true;
        }
        if self.0.remove(OLD_ASK_SOUND_KINDS).is_some() {
            changed = true;
        }
        // 0.21 までは、音を追加レーンにした数だけ追加レーンを出していた（使う・使わないの設定は 0.22 から）
        if !self.0.contains_key(EXTRA_LANE_COUNT) {
            let used = SoundKind::ALL
                .into_iter()
                .filter_map(|k| match self.kind_place(k) {
                    KindPlace::Lane(i) => Some(i + 1),
                    _ => None,
                })
                .max();
            if let Some(n) = used {
                self.set(
                    EXTRA_LANE_COUNT,
                    toml::Value::String(n.min(dtx::EXTRA_LANES).to_string()),
                );
                changed = true;
            }
        }
        changed
    }

    /// 音の出し方
    pub fn audio_output(&self) -> crate::output::OutputMode {
        crate::output::OutputMode::ALL
            .get(self.choice(AUDIO_OUTPUT))
            .copied()
            .unwrap_or_default()
    }

    /// 低遅延のときのバッファの長さ（ミリ秒。0 は自動）
    pub fn audio_buffer_ms(&self) -> u32 {
        self.number(AUDIO_BUFFER).clamp(0, 20) as u32
    }

    /// 追加レーンを使い始めたとき、どの種類も使う追加レーンに出していなければ、よく使う種類を出す
    /// （ON にしたのに何も出ない、にならないように。設定の画面で、すぐ上の音ごとの扱いに見える）
    fn fill_extra_lanes(&mut self) {
        let lanes = self.extra_lane_count();
        if lanes == 0 || !self.kind_places().extra_lanes().is_empty() {
            return;
        }
        for (i, kind) in EXTRA_LANE_STARTERS.into_iter().enumerate() {
            if self.kind_place(kind) == KindPlace::Auto {
                continue;
            }
            // 2 本ならシンバル（スプラッシュ・チャイナ）を 1 本目、カウベルを 2 本目
            let lane = if lanes >= 2 && i == 2 { 1 } else { 0 };
            self.set_kind_place(kind, KindPlace::Lane(lane));
        }
    }

    /// 使う追加レーンの数（0〜2。設定の「追加レーン」）
    pub fn extra_lane_count(&self) -> usize {
        self.choice(EXTRA_LANE_COUNT)
    }

    /// 垂直同期
    pub fn vsync(&self) -> Vsync {
        Vsync::ALL[self.choice(VSYNC)]
    }

    pub fn set_vsync(&mut self, v: Vsync) {
        self.set_raw(VSYNC, v as i64);
    }

    /// ウィンドウの大きさ（窓の中、ドット）。前回のままなら `None`
    pub fn window_size(&self) -> Option<(u32, u32)> {
        self.choice(WINDOW_SIZE)
            .checked_sub(1)
            .map(|i| WINDOW_SIZES[i])
    }

    /// 1 秒に描く回数の上限（無制限なら `None`）
    pub fn fps_limit(&self) -> Option<u32> {
        self.choice(FPS_LIMIT).checked_sub(1).map(|i| FPS_LIMITS[i])
    }

    /// ほかの窓を使っているあいだ、描く回数を下げる
    pub fn background_low(&self) -> bool {
        self.choice(BACKGROUND_FPS) == 1
    }

    fn set(&mut self, key: &str, v: toml::Value) {
        self.0.insert(key.to_owned(), v);
    }

    /// LP の右に左バスドラムのレーンを足す（出し方の 2 つめ）
    pub fn left_bass_lane(&self) -> bool {
        self.choice(LBD_GRAPHICS) == 1
    }

    /// 左バスドラムを LP と分けて出す（BD のレーンか、足したレーン）。分けないのは NX の 2 つ
    pub fn left_bass_apart(&self) -> bool {
        self.choice(LBD_GRAPHICS) <= 1
    }

    /// 叩き分け（上流の HH / FT / CY / BD Group と CymbalFree）
    pub fn lane_groups(&self) -> LaneGroups {
        LaneGroups {
            hh: match self.choice(HH_GROUP) {
                1 => HhGroup::HiHatOnly,
                2 => HhGroup::LeftCymbalOnly,
                3 => HhGroup::Common,
                _ => HhGroup::Separate,
            },
            ft: match self.choice(FT_GROUP) {
                1 => FtGroup::Common,
                _ => FtGroup::Separate,
            },
            cy: match self.choice(CY_GROUP) {
                1 => CyGroup::Common,
                _ => CyGroup::Separate,
            },
            bd: match self.choice(BD_GROUP) {
                1 => BdGroup::BassDrumsCommon,
                2 => BdGroup::LeftPedalsCommon,
                3 => BdGroup::Common,
                _ => BdGroup::Separate,
            },
            cymbal_free: self.flag(CYMBAL_FREE),
        }
    }

    /// 叩き分けを共通にしたとき、叩いたパッドの音を先にするか（ハイハット・フロアタム・シンバルの順）
    pub fn pad_sound_first(&self) -> [bool; 3] {
        [HH_PRIORITY, FT_PRIORITY, CY_PRIORITY].map(|k| self.choice(k) == 1)
    }

    /// 叩く強さで叩いた音の大きさを変える度合い
    pub fn hit_dynamics(&self) -> crate::touch::Response {
        crate::touch::Response::ALL[self.choice(HIT_DYNAMICS)]
    }

    /// メニューで決定や戻るに必要な、叩く強さ
    pub fn menu_firmness(&self) -> crate::menu_pads::Firmness {
        crate::menu_pads::Firmness::ALL[self.choice(MENU_FIRMNESS)]
    }

    /// 強さが届く機器で、譜面の小さい音量の音符（ゴーストなど）を叩いた強さに任せる
    pub fn dynamics_by_touch(&self) -> bool {
        self.choice(CHART_DYNAMICS) == 0
    }

    /// MISS のゲージの減りにかける数
    pub fn damage_factor(&self) -> f64 {
        DAMAGE_FACTORS[self.choice(DAMAGE_LEVEL)]
    }

    /// 判定の幅。`pedal` ならバスドラム・左ペダル・左バスドラムの幅
    pub fn hit_windows(&self, pedal: bool) -> HitWindows {
        let keys = if pedal { PEDAL_HIT_KEYS } else { HIT_KEYS };
        let [perfect, great, good, poor] = keys.map(|k| self.number(k) as f64);
        HitWindows {
            perfect,
            great,
            good,
            poor,
        }
        .ordered()
    }

    /// 自動で叩くレーン
    pub fn auto_lanes(&self) -> Vec<DrumLane> {
        AUTO_LANES
            .iter()
            .filter(|(key, _)| self.flag(key))
            .flat_map(|(_, lanes)| lanes.iter().copied())
            .collect()
    }

    /// 自動で鳴らす特殊な音の種類（特殊な音で「自動」にしたもの）
    pub fn auto_kinds(&self) -> Vec<SoundKind> {
        self.kind_places().auto_kinds()
    }

    /// 特殊な音の種類 `kind` の扱い
    pub fn kind_place(&self, kind: SoundKind) -> KindPlace {
        KindPlace::from_index(self.choice(sound_kind_key(kind)))
    }

    /// 特殊な音の種類 `kind` の扱いを決める（画面からは設定の表の行で変える。[`Values::set_kind_choice`]）
    pub fn set_kind_place(&mut self, kind: SoundKind, place: KindPlace) {
        self.set_raw(sound_kind_key(kind), place.index() as i64);
    }

    /// 叩いたら譜面の音を鳴らす特殊な音の種類（特殊な音を叩いたときの音で「譜面の音」にしたもの）
    pub fn chart_sound_kinds(&self) -> KindSet {
        SoundKind::ALL
            .into_iter()
            .filter(|&k| self.choice(kind_sound_key(k)) == 1)
            .fold(KindSet::EMPTY, |s, k| s.union(KindSet::one(k)))
    }

    /// 特殊な音の種類ごとの扱い（全部の曲の設定）。使わない追加レーンにした種類は、元のレーンで叩く
    pub fn kind_places(&self) -> KindPlaces {
        KindPlaces(SoundKind::ALL.map(|k| self.kind_place(k))).within(self.extra_lane_count())
    }

    /// 特殊な音の種類 `kind` の扱いを、設定の画面の選択肢（[`KindPlace::choices`]。使う追加レーンだけ）の
    /// `i` 番目にする
    pub fn set_kind_choice(&mut self, kind: SoundKind, i: usize) {
        let choices = KindPlace::choices(self.extra_lane_count());
        if let Some(&p) = choices.get(i) {
            self.set_kind_place(kind, p);
        }
    }

    /// 特殊な音の追加レーン 1 本目・2 本目を差し込む所
    pub fn extra_lane_places(&self) -> [crate::lane_layout::ExtraPlace; 2] {
        EXTRA_LANE_PLACES.map(|k| crate::lane_layout::ExtraPlace::from_index(self.choice(k)))
    }

    /// 特殊な音の追加レーン 1 本目・2 本目のパッドの絵
    pub fn extra_lane_pads(&self) -> [crate::lane_layout::ExtraPad; 2] {
        EXTRA_LANE_PADS.map(|k| match self.choice(k) {
            1 => crate::lane_layout::ExtraPad::Drum,
            _ => crate::lane_layout::ExtraPad::Cymbal,
        })
    }
}

/// `v` を `min`〜`max` に収め、`min` からの `step` 刻みにそろえる
fn snap(v: i64, min: i64, max: i64, step: i64) -> i64 {
    let step = step.max(1);
    let v = v.clamp(min, max);
    min + (v - min) / step * step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_members_exist() {
        for (i, d) in ALL.iter().enumerate() {
            assert!(
                ALL[..i].iter().all(|e| e.key != d.key),
                "duplicate key {}",
                d.key
            );
            if let Kind::All { members } = d.kind {
                for m in members {
                    assert!(matches!(def(m).kind, Kind::Toggle { .. }), "{m}");
                }
            }
            if let Kind::Choice { choices, default } = d.kind {
                assert!(default < choices.len(), "{}", d.key);
            }
            if let Kind::Number {
                min, max, default, ..
            } = d.kind
            {
                assert!((min..=max).contains(&default), "{}", d.key);
            }
        }
        for (key, _) in AUTO_LANES {
            def(key);
        }
    }

    #[test]
    fn auto_all_switches_every_lane() {
        let mut v = Values::default();
        assert!(v.auto_lanes().is_empty());
        assert_eq!(v.label(AUTO_ALL), "OFF");
        assert_eq!(v.raw(AUTO_ALL), Some(0));
        assert_eq!(default_raw(AUTO_ALL), Some(0));
        v.set_raw("auto_bd", 1);
        assert_eq!(v.auto_lanes(), vec![DrumLane::BD]);
        assert_eq!(v.label(AUTO_ALL), "-");
        assert_eq!(v.raw(AUTO_ALL), None);
        v.set_raw(AUTO_ALL, 1);
        assert_eq!(v.label(AUTO_ALL), "ON");
        assert_eq!(v.auto_lanes().len(), 12);
        v.set_raw(AUTO_ALL, 0);
        assert!(v.auto_lanes().is_empty());
        v.set_raw("auto_hh", 1);
        assert_eq!(v.auto_lanes(), vec![DrumLane::HH, DrumLane::HHO]);
    }

    #[test]
    fn values_round_trip_through_toml() {
        let mut v = Values::default();
        v.set_raw("auto_sd", 1);
        let text = toml::to_string(&v).unwrap();
        assert_eq!(text.trim(), "auto_sd = true");
        let back: Values = toml::from_str(&text).unwrap();
        assert_eq!(back, v);
        // 型の違う値は既定に
        let odd: Values = toml::from_str("auto_sd = 3\n").unwrap();
        assert!(!odd.flag("auto_sd"));
    }

    #[test]
    fn skip_width_steps_by_a_second() {
        let mut v = Values::default();
        assert_eq!(v.number(SKIP_MS), 5000);
        assert_eq!(v.label(SKIP_MS), "5000 ms");
        v.set_raw(SKIP_MS, 7400);
        assert_eq!(v.number(SKIP_MS), 7000);
        v.set_raw(SKIP_MS, -100);
        assert_eq!(v.number(SKIP_MS), 1000);
    }

    #[test]
    fn rules_default_to_upstream() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut v = Values::default();
        assert_eq!(v.damage_factor(), 0.5);
        assert_eq!(v.label(DAMAGE_LEVEL), "ふつう");
        v.set_raw(DAMAGE_LEVEL, 2);
        assert_eq!(v.damage_factor(), 0.75);
        // 端で止まる
        v.set_raw(DAMAGE_LEVEL, 3);
        assert_eq!(v.damage_factor(), 0.75);
        assert_eq!(v.label(RISKY), "OFF");
        v.set_raw(RISKY, 3);
        assert_eq!(v.label(RISKY), "3 回");
        assert!(!v.flag(HAZARD) && !v.flag(TIGHT));
    }

    #[test]
    fn hit_windows_come_from_the_table_in_order() {
        let mut v = Values::default();
        assert_eq!(v.hit_windows(false), HitWindows::default());
        assert_eq!(v.hit_windows(true), HitWindows::default());
        // ペダルの GREAT を PERFECT より狭くしても、PERFECT までは広げる
        v.set_raw(PEDAL_HIT_KEYS[0], 44);
        v.set_raw(PEDAL_HIT_KEYS[1], 27);
        let w = v.hit_windows(true);
        assert_eq!((w.perfect, w.great), (44.0, 44.0));
        assert_eq!(v.hit_windows(false), HitWindows::default());
    }

    #[test]
    fn dark_sets_the_lane_parts() {
        let mut v = Values::default();
        assert!(v.flag(JUDGE_LINE_DISP) && v.flag(LANE_FLUSH));
        assert_eq!(v.number(MIN_COMBO), 10);
        v.set_raw(DARK, 2);
        assert!(v.dark_full());
        assert_eq!(v.choice(LANE_DISP), 3);
        assert!(!v.flag(JUDGE_LINE_DISP) && !v.flag(LANE_FLUSH));
        // あとから 1 つずつ変えられる
        v.set_raw(LANE_FLUSH, 1);
        assert!(v.flag(LANE_FLUSH));
        v.set_raw(DARK, 1);
        assert_eq!(v.choice(LANE_DISP), 1);
        assert!(v.flag(JUDGE_LINE_DISP));
        v.set_raw(DARK, 0);
        assert_eq!(v.choice(LANE_DISP), 0);
    }

    #[test]
    fn lane_groups_follow_the_upstream_order() {
        let mut v = Values::default();
        assert_eq!(v.lane_groups(), LaneGroups::default());
        assert_eq!(v.pad_sound_first(), [false; 3]);
        assert!(v.flag(MUTING_LP));
        v.set_raw(HH_GROUP, 1);
        v.set_raw(BD_GROUP, 1);
        v.set_raw(CYMBAL_FREE, 1);
        v.set_raw(CY_PRIORITY, 1);
        let g = v.lane_groups();
        // HH-1 は左シンバルとハイハットが共通、BD-1 は左バスドラムとバスドラムが共通
        assert_eq!(g.hh, HhGroup::HiHatOnly);
        assert_eq!(g.bd, BdGroup::BassDrumsCommon);
        assert!(g.cymbal_free);
        assert_eq!(v.pad_sound_first(), [false, false, true]);
        v.set_raw(BD_GROUP, 2);
        assert_eq!(v.lane_groups().bd, BdGroup::LeftPedalsCommon);
    }

    #[test]
    fn sound_settings_default_to_upstream() {
        let mut v = Values::default();
        assert_eq!(v.number(CHIP_VOLUME), 100);
        assert_eq!(v.label(AUTO_VOLUME), "80 %");
        assert!(v.flag(BGM_SOUND) && !v.flag(METRONOME));
        v.set_raw(BGM_ADJUST, -150);
        assert_eq!(v.number(BGM_ADJUST), -99);
    }

    #[test]
    fn brushing_a_pad_is_ignored_in_the_menus_by_default() {
        use crate::menu_pads::Firmness;
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut v = Values::default();
        assert_eq!(v.menu_firmness(), Firmness::Normal);
        for (i, (label, needed)) in [
            ("どの強さでも", 0.0),
            ("弱め", 0.15),
            ("ふつう", 0.25),
            ("強め", 0.4),
        ]
        .into_iter()
        .enumerate()
        {
            v.set_raw(MENU_FIRMNESS, i as i64);
            assert_eq!(v.label(MENU_FIRMNESS), label);
            assert_eq!(v.menu_firmness().needed(), needed);
        }
    }

    #[test]
    fn the_mixer_has_a_volume_per_bus() {
        let mut v = Values::default();
        // BGM は NX と同じ 80 %、ほかは 100 %
        let all: Vec<i64> = VOLUMES.iter().map(|k| v.number(k)).collect();
        assert_eq!(all, vec![80, 100, 100, 100]);
        // 音の分類の「音量」の小見出しに、この順で並ぶ
        let in_mixer: Vec<&str> = in_group(Group::Sound)
            .filter(|d| d.section.ja == "音量")
            .map(|d| d.key)
            .collect();
        assert_eq!(in_mixer, VOLUMES);
        // 5 % 刻みで 0〜100（刻みの間は下へそろえる）
        v.set_raw(SE_VOLUME, 33);
        assert_eq!(v.label(SE_VOLUME), "30 %");
        v.set_raw(METRONOME_VOLUME, 140);
        assert_eq!(v.number(METRONOME_VOLUME), 100);
    }

    #[test]
    fn old_fullscreen_becomes_the_display_mode() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut v: Values = toml::from_str("fullscreen = true\nvsync = false\n").unwrap();
        assert!(v.upgrade());
        assert_eq!(v.display_mode(), DisplayMode::Fullscreen);
        assert_eq!(v.label(DISPLAY_MODE), "フルスクリーン");
        assert_eq!(v.vsync(), Vsync::Off);
        let text = toml::to_string(&v).unwrap();
        assert!(!text.contains("fullscreen ="), "{text}");
        assert!(text.contains("display_mode = \"fullscreen\""), "{text}");
        // 2 回目は何もしない
        assert!(!v.upgrade());

        // 前の「曲を始める前に聞く」は読まずに消し、どの曲も聞き直す
        let mut ask: Values = toml::from_str("ask_sound_kinds = false\n").unwrap();
        assert!(ask.upgrade());
        assert!(ask.flag(ASK_SOUND_KINDS));
        assert!(ask.is_empty());

        let mut off: Values = toml::from_str("fullscreen = false\n").unwrap();
        assert!(off.upgrade());
        assert_eq!(off.display_mode(), DisplayMode::Window);
        assert!(off.is_empty());

        // 新しいキーがあればそちらのまま
        let mut both: Values =
            toml::from_str("fullscreen = true\ndisplay_mode = \"borderless\"\n").unwrap();
        assert!(both.upgrade());
        assert_eq!(both.display_mode(), DisplayMode::Borderless);
    }

    #[test]
    fn extra_lanes_are_switched_on_and_off() {
        use SoundKind::*;
        let mut v = Values::default();
        // 既定は使わない。追加レーンにしていた種類も、元のレーンで叩く
        assert_eq!(v.extra_lane_count(), 0);
        v.set_kind_place(Splash, KindPlace::Lane(1));
        assert_eq!(v.kind_places().get(Splash), KindPlace::Play);
        assert!(v.kind_places().extra_lanes().is_empty());
        // 1 本にすると、どの種類も使う追加レーンに無い（2 本目のスプラッシュは元のレーン）ので、
        // よく使う種類を 1 本目に入れる（自動の種類はそのまま）
        v.set_raw(EXTRA_LANE_COUNT, 1);
        assert_eq!(
            [Splash, China, Cowbell, Clap].map(|k| v.kind_places().get(k)),
            [
                KindPlace::Lane(0),
                KindPlace::Lane(0),
                KindPlace::Lane(0),
                KindPlace::Auto
            ]
        );
        // 使わないに戻して 2 本にしても、選んだ扱いはそのまま
        v.set_raw(EXTRA_LANE_COUNT, 0);
        v.set_raw(EXTRA_LANE_COUNT, 2);
        assert_eq!(v.kind_places().get(Cowbell), KindPlace::Lane(0));
        // 何も入れていない設定から 2 本なら、シンバルが 1 本目、カウベルが 2 本目
        let mut fresh = Values::default();
        fresh.set_raw(EXTRA_LANE_COUNT, 2);
        assert_eq!(
            [Splash, China, Cowbell].map(|k| fresh.kind_places().get(k)),
            [KindPlace::Lane(0), KindPlace::Lane(0), KindPlace::Lane(1)]
        );
        // 設定の画面の選択肢は、使う追加レーンだけ（使わないなら 叩く・自動）
        let mut off = Values::default();
        off.set_kind_choice(Splash, 1);
        assert_eq!(off.kind_place(Splash), KindPlace::Auto);
        fresh.set_kind_choice(Clap, 2);
        assert_eq!(fresh.kind_place(Clap), KindPlace::Lane(1));
    }

    #[test]
    fn old_extra_lane_kinds_switch_the_lanes_on() {
        // 0.21 までに音を追加レーンにしていたら、その本数で使う
        let mut two: Values =
            toml::from_str("sound_splash = \"lane1\"\nsound_cowbell = \"lane2\"\n").unwrap();
        assert!(two.upgrade());
        assert_eq!(two.extra_lane_count(), 2);
        assert!(!two.upgrade());
        let mut one: Values = toml::from_str("sound_china = \"lane1\"\n").unwrap();
        assert!(one.upgrade());
        assert_eq!(one.extra_lane_count(), 1);
        // 追加レーンにしていなければ使わない（キーも書かない）
        let mut none: Values = toml::from_str("sound_clap = \"play\"\n").unwrap();
        assert!(!none.upgrade());
        assert_eq!(none.extra_lane_count(), 0);
        // 新しいキーがあればそのまま
        let mut set: Values =
            toml::from_str("extra_lanes = \"off\"\nsound_splash = \"lane1\"\n").unwrap();
        assert!(!set.upgrade());
        assert_eq!(set.extra_lane_count(), 0);
    }

    #[test]
    fn old_vsync_flag_becomes_the_vsync_choice() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut on: Values = toml::from_str("vsync = true\n").unwrap();
        assert!(on.upgrade());
        assert_eq!(on.vsync(), Vsync::On);
        assert!(toml::to_string(&on).unwrap().contains("vsync = \"on\""));
        assert!(!on.upgrade());
        let mut off: Values = toml::from_str("vsync = false\n").unwrap();
        assert!(off.upgrade());
        assert_eq!(off.vsync(), Vsync::Off);
        // 書いていなければ ON（前と同じ既定）
        assert_eq!(Values::default().vsync(), Vsync::On);
        let mut v = Values::default();
        v.set_vsync(Vsync::LowLatency);
        assert_eq!(v.vsync(), Vsync::LowLatency);
        assert_eq!(v.label(VSYNC), "低遅延（ティアリングなし）");
    }

    #[test]
    fn graphics_choices_read_as_numbers() {
        let mut v = Values::default();
        assert_eq!(v.window_size(), None);
        assert_eq!(v.fps_limit(), None);
        assert!(!v.background_low());
        v.set_raw(WINDOW_SIZE, 3);
        v.set_raw(FPS_LIMIT, 3);
        v.set_raw(BACKGROUND_FPS, 1);
        assert_eq!(v.window_size(), Some((1920, 1080)));
        assert_eq!(v.fps_limit(), Some(144));
        assert!(v.background_low());
        assert_eq!(WINDOW_SIZE_CHOICES.len(), WINDOW_SIZES.len() + 1);
        assert_eq!(FPS_LIMIT_CHOICES.len(), FPS_LIMITS.len() + 1);
        for (c, n) in FPS_LIMIT_CHOICES[1..].iter().zip(FPS_LIMITS) {
            assert_eq!(c.key, n.to_string());
        }
        for (c, (w, h)) in WINDOW_SIZE_CHOICES[1..].iter().zip(WINDOW_SIZES) {
            assert_eq!(c.key, format!("{w}x{h}"));
        }
    }

    #[test]
    fn display_modes_match_their_choices() {
        let mut v = Values::default();
        assert_eq!(v.display_mode(), DisplayMode::Window);
        for m in DisplayMode::ALL {
            v.set_display_mode(m);
            assert_eq!(v.display_mode(), m);
            assert_eq!(DisplayMode::from_name(m.name()), Some(m));
        }
        assert_eq!(DisplayMode::from_name("exclusive"), None);
    }

    #[test]
    fn numbers_snap_to_their_steps() {
        assert_eq!(snap(17, 0, 100, 5), 15);
        assert_eq!(snap(-3, 0, 100, 5), 0);
        assert_eq!(snap(130, 0, 100, 5), 100);
        assert_eq!(snap(7, 1, 9, 2), 7);
    }
}
