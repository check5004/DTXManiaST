//! 設定の画面（2026-11-22 に作り直した。見本から選んだ案 2「3 列」）。
//! 左に分類、真ん中に項目の一覧、右に説明と見本を出す。背景と上下の帯はスキンの画像（4_ の画像）で、
//! 行や板は絵を足さずにコードで描く（[`crate::settings_ui`]）。
//!
//! パッドの役目は固定して、画面の下に出す。HT 上、LT 下、SD 左、FT 右、CY / RD 決定、LC 戻る
//! （キーボードは矢印、Enter、Esc）。
//! - 値は左右（◀▶）でその場で変える（値を変える状態は無い）。4 つのパッドだけで操作するときは、決定で選択肢の一覧か
//!   数を選ぶ窓を開き、上下で変えて決定で閉じる（戻るなら元に戻す）
//! - 一覧は端で回らず、「3 / 12」と何番目かを出す
//! - 割り当ては「順に叩いて割り当てる」か、レーンを決定してから叩く（そのレーンに割り当て済みなら外す）。
//!   叩かずに 5 秒たてば取りやめ
//! - 取り消せない操作（割り当てを戻す、曲のフォルダを外す）は確かめる
//! - マウスは 1 回のクリックで動く（行を押すと、選んで決める。◀▶ はその場で値を変える）。描いた所を
//!   [`Gfx::clickable`] で覚えておき、押したら [`ConfigView::press`] に来る
//!
//! 項目の多くは設定の表（[`crate::settings`]）から作る。表に足した項目は、分類と小見出しのとおりにここへ出る。
//! 出入りは NX v2.0 と同じくシャッター（`shutter`）。

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use dtx::{DrumLane, KindSet, SoundKind};
use egui::{Color32, Pos2, Rect};
use engine::input::{Preset, Target};
use engine::practice::{
    LoopStyle, PassRule, SPEED_MAX, SPEED_MIN, SPEED_STEP, STEP_LAPS_CHOICES, STEP_SPEED,
    SpeedPlan, snap_speed,
};
use library::Progress;
use winit::keyboard::KeyCode;

use crate::config::{
    Config, MASTER_VOLUME_STEP, PLAYER_NAME_MAX, SCROLL_STEPS, scroll_step, scroll_text,
};
use crate::gfx::{Canvas, Gfx, Opt, Press};
use crate::input_gate::LEVEL_SETTLE;
use crate::inputs::{LaneSource, keyboard, lane_label, target_label};
use crate::model_check::{self, Check, Outcome};
use crate::settings::{self, Group, Kind};
use crate::settings_ui::{self as ui, Icon, Pad};
use crate::sfx::Se;
use crate::sound_kinds::{self, KindCount};
use crate::stretch::Pitch;
use crate::takeover::{self, Part};
use crate::text::Style;
use crate::text_field::{self, TextField};
use crate::title_view::draw_scanning;
use crate::update::{self, Asked, UpdateMode};
use crate::version;
use crate::window_mode::{self, MonitorInfo};
use i18n::{Lang, Tr, count, t, tf, tr};

/// 補正の値の範囲（ミリ秒）
pub const OFFSET_RANGE: f64 = 200.0;

/// レーンを決定してから叩くのを待つ時間
const WAIT_FOR: Duration = Duration::from_secs(5);
/// 順に割り当てるとき、叩かなければ次のレーンへ飛ばすまで
const FLOW_STEP: Duration = Duration::from_secs(4);
/// 割り当てるとき、決定するか 1 つ割り当ててから、次の打撃を受けるまで（1 回の打撃でノートが 2 つ届く機器があるので）
const FLOW_GUARD: Duration = Duration::from_millis(300);
/// 画面の下の短い知らせを出しておく時間
const TOAST_FOR: Duration = Duration::from_millis(2500);

/// 分類（左の列）。NX v2.0 と同じく「システム」と「ドラム」の 2 段に分け、中は普通のゲームの名前で小分けにする
/// （2026-11-22 ユーザーが見本 https://claude.ai/artifact/YbxwgG4eTJDfHoxcAUbGN8 から案 A を選んだ）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cat {
    /// よく使う（選曲の簡易設定と同じ並び）
    Fav,
    Display,
    Sound,
    Play,
    Songs,
    App,
    View,
    Pads,
    Timing,
    Input,
    Practice,
}

/// 左の列の並び
pub const CATS: [Cat; 11] = [
    Cat::Fav,
    Cat::Display,
    Cat::Sound,
    Cat::Play,
    Cat::Songs,
    Cat::App,
    Cat::View,
    Cat::Pads,
    Cat::Timing,
    Cat::Input,
    Cat::Practice,
];

impl Cat {
    /// 設定の表の分類（よく使うは表に無い）
    fn group(self) -> Option<Group> {
        match self {
            Cat::Fav => None,
            Cat::Display => Some(Group::Display),
            Cat::Sound => Some(Group::Sound),
            Cat::Play => Some(Group::Play),
            Cat::Songs => Some(Group::Songs),
            Cat::App => Some(Group::App),
            Cat::View => Some(Group::View),
            Cat::Pads => Some(Group::Pads),
            Cat::Timing => Some(Group::Timing),
            Cat::Input => Some(Group::Input),
            Cat::Practice => Some(Group::Practice),
        }
    }

    pub fn name(self) -> &'static str {
        self.group().map_or(t("Common", "よく使う"), Group::label)
    }

    /// 左の列でこの分類の上に出す見出し（`Some("")` は線だけ）
    pub fn heading(self) -> Option<&'static str> {
        match self {
            Cat::Display => Some(t("System", "システム")),
            Cat::View => Some(t("Drums", "ドラム")),
            Cat::Practice => Some(""),
            _ => None,
        }
    }

    /// 見出しの下の分類（左の列で少し右に寄せる）
    fn indented(self) -> bool {
        !matches!(self, Cat::Fav | Cat::Practice)
    }

    pub fn desc(self) -> &'static str {
        match self {
            Cat::Fav => t(
                "The settings you change most. Same list as All Songs in the Quick Settings you open by hitting RD on song select.",
                "よく変える項目です。選曲で RD を叩いて開く簡易設定の「全部の曲」と同じ並びです。",
            ),
            Cat::Display => t(
                "Display mode, performance, and background video.",
                "画面モード、パフォーマンス、背景動画。",
            ),
            Cat::Sound => t("Volume and which sounds play.", "音量と、鳴らす音。"),
            Cat::Play => t(
                "Rules (such as Fail on Empty Gauge), judgment windows, timing display, and records.",
                "ルール（ゲージ切れで中断など）、判定の幅、ずれの表示、記録。",
            ),
            Cat::Songs => t(
                "Song folders, rescanning, and the chart editor.",
                "曲のフォルダ、曲の再読み込み、譜面エディタ。",
            ),
            Cat::App => t(
                "Language, player name, updates, credits, and importing from other DTXMania.",
                "言語、プレイヤー名、アップデート、クレジット、他の DTXMania からの引き継ぎ。",
            ),
            Cat::View => t(
                "Scroll speed and direction, note hiding, lanes and notes, and screen elements.",
                "譜面の速さと流れ方、音符を隠す、レーンと音符、画面の表示。",
            ),
            Cat::Pads => t(
                "Auto play, pad grouping, which sound plays when pads are grouped, and special sounds like splash and clap.",
                "自動演奏、叩き分け、叩き分けないときに鳴らす音、スプラッシュやクラップなどの特殊な音。",
            ),
            Cat::Timing => t(
                "Offsets for input, display, and BGM.",
                "叩いたタイミング・表示・BGM の補正。",
            ),
            Cat::Input => t(
                "Pad and key mapping, and per-device MIDI settings.",
                "パッドとキーの割り当てと、MIDI 機器ごとの設定。",
            ),
            Cat::Practice => t(
                "Settings for section practice. Changes you make in the practice menu are saved here too.",
                "区間練習の設定です。練習メニューで変えた内容も、ここに保存されます。",
            ),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Cat::Fav => Icon::Star,
            Cat::Display => Icon::Monitor,
            Cat::Sound => Icon::Speaker,
            Cat::Play => Icon::Flag,
            Cat::Songs => Icon::Folder,
            Cat::App => Icon::Gear,
            Cat::View => Icon::Lanes,
            Cat::Pads => Icon::Stick,
            Cat::Timing => Icon::Metronome,
            Cat::Input => Icon::Midi,
            Cat::Practice => Icon::Loop,
        }
    }
}

/// 一覧（分類の一覧か、その中で開いた一覧）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Cat(Cat),
    /// パッドとキーの割り当て
    Lanes,
    /// MIDI の機器（ポートの何番目か）
    Device(usize),
    /// MIDI の機器（ポートの何番目か）の割り当てのもとにする機種を選ぶ
    DeviceModel(usize),
    /// 叩いて確かめた結果（ポートの何番目か）
    CheckResult(usize),
    /// 選曲で RD を叩いて（キーボードは F2）開く簡易設定（よく使う項目と、練習・すべての設定へ）
    Quick,
    /// 演奏中の一時停止（演奏に戻る・やり直す・演奏中に変えてよい項目・やめる）
    Pause,
    /// 音量ミキサー（全体と系統ごとの音量。よく使う・簡易設定・一時停止から開く）
    Mixer,
    /// 選んでいる曲の特殊な音（スプラッシュ・クラップなど）の扱い（簡易設定から開く）
    SongSounds,
    /// 他の DTXMania から引き継ぐ: どの DTXMania から（見つけたものと、自分で選ぶ）
    Import,
    /// 他の DTXMania から引き継ぐ: 引き継ぐ項目を選ぶ
    ImportItems,
    /// 起動したときに取ったバックアップの一覧（選ぶとその時の記録と設定に戻す）
    Backups,
    /// 前のバージョンに戻す（GitHub のリリースから戻せるバージョンの一覧）
    Versions,
}

/// 値を変えられる設定（`Config` の欄）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    MasterVolume,
    InputAdjust,
    VisualAdjust,
    ScrollSpeed,
    StageFailed,
    HitSound,
    ShowLagTime,
    ShowLagTimeColor,
    ShowLagHitCount,
    Update,
    /// 画面の言語
    Language,
}

/// 練習の決めごと（練習のポップアップと同じ項目。区間のほか）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drill {
    Style,
    Rule,
    /// 1 段の周の数
    StepLaps,
    /// 速度の決め方（段階アップか固定か）
    Ladder,
    Speed,
    Target,
    Pitch,
    /// 区間のあいだ拍ごとのクリック
    Metronome,
}

/// 一覧の項目
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemId {
    Value(Setting),
    /// 設定の表（[`crate::settings`]）の項目（キー）
    Table(&'static str),
    /// 練習の決めごとの既定
    Practice(Drill),
    /// 練習の「曲を通して」のメトロノーム（その演奏の一時停止だけに出す）
    ThroughMetronome,
    AddSongDir,
    SongDir(usize),
    /// ドロップした曲を写す先（決定で次の曲のフォルダへ）
    AddTo,
    Rescan,
    /// パッドとキーの割り当ての一覧へ
    Lanes,
    /// 音量ミキサーへ
    Mixer,
    /// ドラムの音のバランス（パートごとのつまみ）の画面へ。簡易設定ならこの曲、設定の画面なら全曲
    DrumMix,
    /// 順に叩いて割り当てる
    AssignAll,
    Lane(DrumLane),
    /// 特殊な音（スプラッシュなど）を叩くパッド
    Kind(SoundKind),
    /// 特殊な音をすべて叩くパッド（追加のパッド 1 枚にまとめる）
    AllKinds,
    /// 特殊な音の追加レーン（0 が 1 本目）を叩くパッド
    ExtraLane(u8),
    ResetPads,
    /// MIDI の機器（ポートの何番目か）の一覧へ
    Device(usize),
    DeviceState(usize),
    DeviceUse(usize),
    /// 機種を選ぶ一覧へ
    DeviceModel(usize),
    /// 機種を決める（ポートの何番目か、[`Preset::all`] の何番目か）
    ModelChoice(usize, usize),
    /// 機種の表のとおりに届くか、叩いて確かめる（ポートの何番目か）
    CheckModel(usize),
    /// 叩いて確かめた結果を送る
    SendCheck(usize),
    /// 叩いて確かめた結果の 1 行（見るだけ）
    CheckStep(usize),
    DeviceChannel(usize),
    DeviceMinVelocity(usize),
    /// 同じパッドの二度打ちを無視する間（ミリ秒）
    DeviceRetrigger(usize),
    DeviceReset(usize),
    /// MIDI の機器を探し直す
    ReconnectMidi,
    /// 譜面エディタ（Web アプリ）をブラウザで開く
    OpenEditor,
    /// クレジットの一覧をブラウザで開く
    OpenCredits,
    /// プライバシーポリシーをブラウザで開く
    OpenPrivacy,
    /// 使い方のページをブラウザで開く
    OpenHelp,
    /// キーとパッドの一覧を開く
    Controls,
    /// 新しい版を自分で確かめる（見つけたら落とし、落とし終えたら再起動して入れ替える）
    CheckUpdate,
    /// アップデートの変更点を読む
    WhatsNew,
    /// アプリの版（7 回続けて決定すると開発者モード）
    Version,
    /// 開発者メニューを開く（開発者モードのときだけ）
    DevMenu,
    /// 音と光に合わせて叩いて、入力の補正と表示の補正を測る画面を開く
    Sync,
    /// 初めての案内（言語・電子ドラム・曲・遅れ）をもう一度開く
    Guide,
    /// 演奏と結果の画面に出すプレイヤー名（決定で打つ欄を開く）
    PlayerName,
    /// 開発者モードを OFF にする
    DevOff,
    /// 簡易設定から、選んでいる曲の区間練習へ
    PracticeSong,
    /// 簡易設定から、選んでいる曲の上達の記録へ
    SongRecords,
    /// 選んでいる曲（難易度すべて）をお気に入りにする
    SongFavorite,
    /// 選んでいる曲のフォルダを開く
    OpenSongFolder,
    /// 簡易設定から、選んでいる曲の特殊な音の扱いへ
    SongSounds,
    /// 選んでいる曲（難易度すべて）の、特殊な音の種類ごとの扱い（全部の曲の設定は変えない）
    SongKind(SoundKind),
    /// 選んでいる曲を、特殊な音の扱いを聞かずに始める曲にする
    SongQuiet,
    /// 簡易設定から、設定の画面へ
    AllSettings,
    /// 一時停止をやめて演奏に戻る
    Resume,
    /// はじめからやり直す
    Retry,
    /// 演奏をやめる（普通の演奏は選曲へ、練習と基礎練習は結果へ）
    Quit,
    /// 練習をやめて、区間と速度を選ぶ板へ（今の決めごとを選んでおく）
    Reselect,
    /// 曲の位置（秒。◀▶ で早送り・巻き戻し）
    Seek,
    /// この曲の補正（ミリ秒。入力の補正（全体）に足す）
    SongOffset,
    /// この曲で音源を切り替えるキット（0 は決めない、1〜200 はキットの番号）
    SongKit,
    /// 補正をおすすめの値にする（全体とこの曲）
    ApplyAdvice,
    /// 全画面とボーダーレスを出すモニター（0 は窓のあるモニター、1 からはつながっているモニターの並び）
    Monitor,
    /// 音を出す機器（0 は既定の機器、1 からは [`crate::output::devices`] の並び）
    AudioDevice,
    /// 他の DTXMania から引き継ぐ（どの DTXMania からの一覧へ）
    Import,
    /// 引き継ぐ前の設定に戻す
    ImportUndo,
    /// 設定をすべて初めに戻す（記録・曲のフォルダ・言語・割り当ては残す）
    ResetSettings,
    /// 記録と設定を ZIP に書き出す
    ExportRecords,
    /// 書き出した ZIP を読み込む（今の記録と設定はバックアップに残し、再起動して入れ替える）
    ImportRecords,
    /// バックアップの一覧へ
    Backups,
    /// バックアップ（新しい順の何番目か）の記録と設定に戻す（再起動して入れ替える）
    RestoreBackup(usize),
    /// 記録の置き場所を選ぶ（フォルダを選ぶと、記録を移して起動し直す）
    RecordsFolder,
    /// 記録の置き場所を既定の場所に戻す
    RecordsFolderDefault,
    /// 前のバージョンに戻す一覧へ
    Versions,
    /// 一覧の何番目のバージョンに戻す（ダウンロードし終えたら起動し直して入れ替える）
    Rollback(usize),
    /// 戻せるバージョンを読めなかったので、もう一度読む（読んでいる間の行も同じ）
    VersionsReload,
    /// 見つけた DTXMania（何番目か）を読む
    ImportSource(usize),
    /// ショートカット・exe・設定のファイルを選んで読む
    ImportPickFile,
    /// フォルダを選んで読む
    ImportPickFolder,
    /// もう一度探す
    ImportSearch,
    /// 見るだけの行（探しているところ、読めなかったわけ）
    ImportNote,
    /// 選んだ項目を引き継ぐ
    ImportApply,
    /// DTXMania の MIDI の機器（[`crate::takeover::Plan::midi`] の何番目か）を引き継ぐか
    ImportMidi(usize),
    /// その機器の割り当てを写す先
    ImportMidiTarget(usize),
    /// 項目（[`crate::takeover::Plan::items`] の何番目か）を引き継ぐか
    ImportItem(usize),
    /// 引き継げないもの（見るだけ）
    ImportRejected(usize),
}

/// 数の見せ方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    /// 譜面の速さの段（[`crate::config::scroll_text`]）
    Speed,
    /// 符号つきのミリ秒
    Ms,
    /// 0 は「すべて」（MIDI のチャンネル）
    Channel,
    /// 0 は OFF
    OffZero,
    /// 分と秒（曲の位置）
    Clock,
    /// 単位をつける。0 のときに名前があればその名前（Risky の「OFF」など）
    Unit(Tr, Option<Tr>),
    /// 音量（0〜100 %）。一覧では値の下に横のバーも出す
    Volume,
}

impl Fmt {
    pub fn show(self, v: i64) -> String {
        match self {
            Fmt::Speed => scroll_text(v),
            Fmt::Ms => format!("{v:+} ms"),
            Fmt::Channel if v == 0 => t("All", "すべて").to_owned(),
            Fmt::OffZero if v == 0 => "OFF".to_owned(),
            Fmt::Channel | Fmt::OffZero => v.to_string(),
            Fmt::Clock => clock(v),
            Fmt::Unit(_, Some(zero)) if v == 0 => zero.get().to_owned(),
            Fmt::Unit(u, _) => format!("{v}{}", u.get()),
            Fmt::Volume => format!("{v} %"),
        }
    }
}

/// 行の操作のしかた
#[derive(Debug, Clone, PartialEq)]
pub enum Ctl {
    /// 小見出し（選べない）。名前が空なら隙間だけ
    Heading,
    /// ON / OFF（左が ON、右が OFF）。`None` は混ざっている（まとめて切り替える項目）
    Toggle {
        on: Option<bool>,
        default: Option<bool>,
    },
    /// 選択肢から 1 つ
    Choice {
        labels: Vec<Cow<'static, str>>,
        at: usize,
        default: Option<usize>,
    },
    /// 数
    Number {
        at: i64,
        min: i64,
        max: i64,
        step: i64,
        default: Option<i64>,
        fmt: Fmt,
    },
    /// 決定で一覧を開く
    Page(Page),
    /// 決定で動く（確かめる文があれば先に聞く）
    Action { confirm: Option<String> },
    /// レーンか特殊な音の割り当て（決定してから叩いて足す・外す）
    Lane(Target),
    /// するかしないかの印（左右と決定で切り替える。他の DTXMania から引き継ぐ項目）
    Check { on: bool },
    /// 見るだけ
    Info,
}

/// 行の色
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    /// 勧める操作（順に叩いて割り当てる）
    Strong,
    /// 取り消せない操作
    Danger,
}

/// 一覧の 1 行
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// 小見出しは `None`
    pub id: Option<ItemId>,
    pub name: String,
    /// 一覧に出す値（開く一覧なら今の様子）
    pub value: String,
    pub desc: String,
    pub ctl: Ctl,
    pub tone: Tone,
    /// 実機で確かめていない機種の印を付ける所
    pub beta: Beta,
    /// 今使っているもの（一覧を開いたときにここを選ぶ）
    pub current: bool,
}

/// 実機で確かめていない機種の BETA の印を、行のどこに付けるか
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Beta {
    #[default]
    None,
    /// 名前の後ろ（機種の一覧）
    Name,
    /// 値の前（値が機種の名前の行）
    Value,
}

impl Row {
    pub fn selectable(&self) -> bool {
        self.id.is_some()
    }

    /// 左右で値を変えられる
    pub fn editable(&self) -> bool {
        matches!(
            self.ctl,
            Ctl::Toggle { .. } | Ctl::Choice { .. } | Ctl::Number { .. } | Ctl::Check { .. }
        )
    }

    /// 既定から変えている
    pub fn changed(&self) -> bool {
        match &self.ctl {
            Ctl::Toggle { on, default } => default.is_some() && on != default,
            Ctl::Choice { at, default, .. } => default.is_some_and(|d| d != *at),
            Ctl::Number { at, default, .. } => default.is_some_and(|d| d != *at),
            _ => false,
        }
    }

    /// 既定の値の表示
    pub fn default_label(&self) -> Option<String> {
        match &self.ctl {
            Ctl::Toggle { default, .. } => default.map(on_off),
            Ctl::Choice {
                labels, default, ..
            } => default.and_then(|d| labels.get(d)).map(|s| s.to_string()),
            Ctl::Number { default, fmt, .. } => default.map(|d| fmt.show(d)),
            _ => None,
        }
    }

    /// 選択肢の名前と、今は何番目か（ON / OFF も 2 つの選択肢。混ざっていれば何番目でもない）
    pub fn options(&self) -> Option<(Vec<Cow<'static, str>>, Option<usize>)> {
        match &self.ctl {
            Ctl::Toggle { on, .. } => Some((
                vec!["ON".into(), "OFF".into()],
                on.map(|b| if b { 0 } else { 1 }),
            )),
            Ctl::Choice { labels, at, .. } => Some((labels.clone(), Some(*at))),
            _ => None,
        }
    }
}

fn on_off(b: bool) -> String {
    (if b { "ON" } else { "OFF" }).to_owned()
}

fn heading(name: &str) -> Row {
    Row {
        id: None,
        name: name.to_owned(),
        value: String::new(),
        desc: String::new(),
        ctl: Ctl::Heading,
        tone: Tone::Normal,
        beta: Beta::None,
        current: false,
    }
}

fn row(id: ItemId, name: &str, value: String, desc: String, ctl: Ctl) -> Row {
    Row {
        id: Some(id),
        name: name.to_owned(),
        value,
        desc,
        ctl,
        tone: Tone::Normal,
        beta: Beta::None,
        current: false,
    }
}

fn toggle(id: ItemId, name: &str, on: bool, default: bool, desc: &str) -> Row {
    row(
        id,
        name,
        on_off(on),
        desc.to_owned(),
        Ctl::Toggle {
            on: Some(on),
            default: Some(default),
        },
    )
}

fn choice(
    id: ItemId,
    name: &str,
    labels: &[&'static str],
    at: usize,
    default: Option<usize>,
    desc: &str,
) -> Row {
    let at = at.min(labels.len().saturating_sub(1));
    row(
        id,
        name,
        labels.get(at).copied().unwrap_or("").to_owned(),
        desc.to_owned(),
        Ctl::Choice {
            labels: labels.iter().map(|&l| Cow::Borrowed(l)).collect(),
            at,
            default,
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn number(
    id: ItemId,
    name: &str,
    at: i64,
    (min, max, step): (i64, i64, i64),
    default: Option<i64>,
    fmt: Fmt,
    desc: String,
) -> Row {
    row(
        id,
        name,
        fmt.show(at),
        desc,
        Ctl::Number {
            at,
            min,
            max,
            step,
            default,
            fmt,
        },
    )
}

fn page_row(id: ItemId, name: &str, p: Page, summary: String, desc: String) -> Row {
    row(id, name, summary, desc, Ctl::Page(p))
}

fn action(id: ItemId, name: &str, value: String, desc: String, confirm: Option<String>) -> Row {
    let tone = if confirm.is_some() {
        Tone::Danger
    } else {
        Tone::Normal
    };
    Row {
        tone,
        ..row(id, name, value, desc, Ctl::Action { confirm })
    }
}

/// 設定の値を一覧の数にする（ON / OFF は 1 と 0、選択肢は何番目か、譜面の速さは段）
pub fn get(s: Setting, c: &Config) -> i64 {
    match s {
        Setting::MasterVolume => i64::from(c.master_volume()),
        Setting::InputAdjust => c.input_offset_ms.round() as i64,
        Setting::VisualAdjust => c.visual_offset_ms.round() as i64,
        Setting::ScrollSpeed => c.scroll_step(),
        Setting::StageFailed => i64::from(c.stage_failed()),
        Setting::HitSound => i64::from(c.drum_sounds),
        Setting::ShowLagTime => i64::from(c.show_lag_time.min(2)),
        Setting::ShowLagTimeColor => i64::from(c.show_lag_time_color.min(1)),
        Setting::ShowLagHitCount => i64::from(c.show_lag_hit_count),
        Setting::Update => UpdateMode::ALL
            .iter()
            .position(|&m| m == c.update_mode())
            .unwrap_or(0) as i64,
        Setting::Language => Lang::ALL.iter().position(|&l| l == c.lang()).unwrap_or(0) as i64,
    }
}

/// [`get`] の形の値を設定に書く（範囲の外は端に）
pub fn set(s: Setting, c: &mut Config, v: i64) {
    let r = OFFSET_RANGE as i64;
    match s {
        Setting::MasterVolume => c.set_master_volume(v),
        Setting::InputAdjust => c.input_offset_ms = v.clamp(-r, r) as f64,
        Setting::VisualAdjust => c.visual_offset_ms = v.clamp(-r, r) as f64,
        Setting::ScrollSpeed => c.set_scroll_step(v),
        Setting::StageFailed => c.stage_failed = Some(v != 0),
        Setting::HitSound => c.drum_sounds = v != 0,
        Setting::ShowLagTime => c.show_lag_time = v.clamp(0, 2) as u8,
        Setting::ShowLagTimeColor => c.show_lag_time_color = v.clamp(0, 1) as u8,
        Setting::ShowLagHitCount => c.show_lag_hit_count = v != 0,
        Setting::Update => c.set_update_mode(
            UpdateMode::ALL[v.clamp(0, UpdateMode::ALL.len() as i64 - 1) as usize],
        ),
        Setting::Language => c.set_lang(Lang::ALL[v.clamp(0, Lang::ALL.len() as i64 - 1) as usize]),
    }
}

/// `Config` の欄の項目の名前、値の見せ方、説明（他の DTXMania からの引き継ぎに出す）
pub fn value_text(s: Setting, c: &Config) -> (String, String, String) {
    let r = value_row(s, c);
    (r.name, r.value, r.desc)
}

/// `Config` の欄の項目の行
fn value_row(s: Setting, c: &Config) -> Row {
    let d = Config::default();
    let id = ItemId::Value(s);
    let at = get(s, c);
    let def = get(s, &d);
    let flag = |name: &str, desc: &str| toggle(id, name, at != 0, def != 0, desc);
    match s {
        Setting::ScrollSpeed => number(
            id,
            t("Scroll Speed", "譜面の速さ"),
            at,
            (SCROLL_STEPS.0, SCROLL_STEPS.1, 1),
            Some(def),
            Fmt::Speed,
            t("How fast notes scroll. Higher is faster, with more space between notes.\nYou can also change it with ↑↓ during play.", "音符の流れる速さです。大きいほど速く流れ、音符の間が広がります。\n演奏中は ↑↓ キーでも変えられます。")
                .to_owned(),
        ),
        Setting::InputAdjust => number(
            id,
            t("Input Offset (Global)", "入力の補正（全体）"),
            at,
            (-(OFFSET_RANGE as i64), OFFSET_RANGE as i64, 1),
            Some(def),
            Fmt::Ms,
            t("Adjusts hit timing for every song. Raise it if you're always late, lower it if you're always early (- and = during play).\nNot sure? Use Calibrate Timing in Settings > Timing.", "すべての曲の、叩いた時刻の補正です。ずれがいつも遅めなら大きく、早めなら小さくします（演奏中は - と = キー）。\n分からなければ、設定 ＞ タイミング の「遅れを合わせる」で測れます。")
                .to_owned(),
        ),
        Setting::VisualAdjust => number(
            id,
            t("Visual Offset", "表示の補正"),
            at,
            (-(OFFSET_RANGE as i64), OFFSET_RANGE as i64, 1),
            Some(def),
            Fmt::Ms,
            t("Shifts where notes are drawn. Use it when notes look out of sync with the music. Judgment isn't affected.\nYou can also change it with [ and ] during play.\nNot sure? Use Calibrate Timing in Settings > Timing.", "譜面の表示の補正です。音と見た目がずれて見えるときに直します。判定は変わりません。\n演奏中は [ と ] キーでも変えられます。\n分からなければ、設定 ＞ タイミング の「遅れを合わせる」で測れます。")
                .to_owned(),
        ),
        Setting::MasterVolume => number(
            id,
            t("Master Volume", "全体の音量"),
            at,
            (0, 100, i64::from(MASTER_VOLUME_STEP)),
            Some(def),
            Fmt::Volume,
            tf!(
                "Volume for all sound, in steps of {MASTER_VOLUME_STEP}%. 0 is silent.\nThe BGM, hit sound, metronome, and menu sound volumes are applied on top of this.",
                "すべての音にかける音量です。{MASTER_VOLUME_STEP} % ずつ変わり、0 で無音になります。\nBGM・叩いた音・メトロノーム・効果音の音量は、これにさらにかけます。"
            ),
        ),
        Setting::HitSound => flag(
            t("Hit Sounds", "叩いた音"),
            &tf!(
                "Plays the chart's sounds when you hit. Turn this OFF if you use your drum module's own sounds.\nYou can also toggle it with {} during play.",
                "叩いたときに譜面の音を鳴らします。電子ドラムの音源の音を使うなら OFF にします。\n演奏中は {} キーでも切り替えられます。",
                crate::HIT_SOUND_KEY_NAME
            ),
        ),
        Setting::StageFailed => flag(
            t("Fail on Empty Gauge", "ゲージ切れで中断"),
            t("When ON, running out of gauge ends the song with STAGE FAILED. Practice never stops this way.", "ON にすると、ゲージがなくなったときに STAGE FAILED（演奏失敗）となり、演奏が中断されます。練習では中断しません。"),
        ),
        Setting::ShowLagTime => choice(
            id,
            t("Timing Display", "ずれの表示"),
            &["OFF", "ON", t("Non-PERFECT", "PERFECT 以外")],
            at as usize,
            Some(def as usize),
            t("Shows how early or late each hit was (in ms) under the judgment.\nNon-PERFECT shows it only when a hit isn't PERFECT.", "判定の下に、ちょうどの時刻からのずれ（ms）を出します。\n「PERFECT 以外」は PERFECT でなかったときだけ出します。"),
        ),
        Setting::ShowLagTimeColor => choice(
            id,
            t("Timing Colors", "ずれの色"),
            &[t("Early = Blue", "早いと青"), t("Early = Red", "早いと赤")],
            at as usize,
            Some(def as usize),
            t("Colors for the timing numbers.\nEarly = Blue: early hits are blue, late hits are red.\nEarly = Red: early hits are red, late hits are blue.", "ずれの数字の色です。\n早いと青: 早いときは青、遅いときは赤。\n早いと赤: 早いときは赤、遅いときは青。"),
        ),
        Setting::ShowLagHitCount => flag(
            t("Early/Late Counts", "早い・遅いの数"),
            t("When ON, the results screen shows how many hits were early and how many were late.", "ON にすると、結果の画面に早かった数と遅かった数を出します。"),
        ),
        Setting::Update => choice(
            id,
            t("Updates", "アップデート"),
            &UpdateMode::ALL.map(UpdateMode::label),
            at as usize,
            Some(def as usize),
            t("How new versions are handled. Only works if you installed with Setup.exe.\nNotify: checks at startup and shows it under the title menu. You decide when to update.\nAutomatic: downloads at startup and installs when you quit.\nOff: never checks for new versions.", "新しいバージョンが出たときの扱いです。Setup.exe でインストールしたときだけ使えます。\nお知らせ: 起動時に確認し、新しいバージョンがあればタイトル画面のメニューの下に表示します。アップデートするかは自分で選べます。\n自動: 起動時にダウンロードし、終了するときにインストールします。\n確認しない: 新しいバージョンを確認しません。"),
        ),        Setting::Language => choice(
            id,
            // 読めない言語にしてしまっても見つけられるように、日本語の画面でも英語の名前を添える
            t("Language", "言語（Language）"),
            &Lang::ALL.map(Lang::native_name),
            at as usize,
            None,
            t(
                "The language of menus and messages. Song titles and text drawn in the skin's artwork stay as they are.",
                "メニューや知らせの文の言語です。曲名や、スキンの絵に描かれた文字は変わりません。",
            ),
        ),
    }
}

/// 練習の決めごとを一覧の数にする（選択肢は何番目か。段階アップは 0、固定は 1）
pub fn get_drill(d: Drill, c: &Config) -> i64 {
    let at = |i: Option<usize>| i.unwrap_or(0) as i64;
    match d {
        Drill::Style => at(LoopStyle::ALL.iter().position(|&s| s == c.loop_style())),
        Drill::Rule => at(PassRule::ALL.iter().position(|&r| r == c.pass_rule())),
        Drill::StepLaps => at(STEP_LAPS_CHOICES.iter().position(|&n| n == c.step_laps())),
        Drill::Ladder => i64::from(!c.practice_ladder),
        Drill::Speed => i64::from(snap_speed(i64::from(c.practice_speed))),
        Drill::Target => at(SpeedPlan::TARGETS
            .iter()
            .position(|&t| t == snap_speed(i64::from(c.practice_target)))),
        Drill::Pitch => at(Pitch::ALL.iter().position(|&p| p == c.pitch())),
        Drill::Metronome => i64::from(!c.practice_metronome),
    }
}

/// [`get_drill`] の形の値を設定に書く
pub fn set_drill(d: Drill, c: &mut Config, v: i64) {
    let pick = |n: usize| v.clamp(0, n as i64 - 1) as usize;
    match d {
        Drill::Style => c.practice_style = LoopStyle::ALL[pick(2)].name().to_owned(),
        Drill::Rule => c.practice_rule = PassRule::ALL[pick(3)].name().to_owned(),
        Drill::StepLaps => c.practice_step_laps = STEP_LAPS_CHOICES[pick(STEP_LAPS_CHOICES.len())],
        Drill::Ladder => c.practice_ladder = v == 0,
        Drill::Speed => c.practice_speed = snap_speed(v),
        Drill::Target => {
            c.practice_target = SpeedPlan::TARGETS[pick(SpeedPlan::TARGETS.len())];
        }
        Drill::Pitch => c.practice_pitch = Pitch::ALL[pick(2)].name().to_owned(),
        Drill::Metronome => c.practice_metronome = v == 0,
    }
}

/// 練習の決めごとの行
fn drill_row(d: Drill, c: &Config) -> Row {
    drill_row_at(d, c, get_drill(d, c))
}

/// 練習の決めごとの行。値は [`get_drill`] の形の `at`（一時停止の板では、この練習の値）
fn drill_row_at(d: Drill, c: &Config, at: i64) -> Row {
    let id = ItemId::Practice(d);
    let def = Some(get_drill(d, &Config::default()));
    let pick = |name: &str, labels: &[&'static str], desc: &str| {
        choice(id, name, labels, at as usize, def.map(|v| v as usize), desc)
    };
    match d {
        Drill::Style => pick(
            t("Looping", "くり返し方"),
            &[t("Seamless", "切れ目なく"), t("Restart Each Loop", "毎回区切る")],
            t("Seamless: goes straight from the end of the section back to the start (good for beats).\nRestart Each Loop: play through the first beat of the next measure, then start over from the lead-in (good for fills).", "切れ目なく: 区間の終わりから切れ目なく頭へ戻ります（ビート向き）。\n毎回区切る: 次の小節の頭の 1 打まで叩き、助走からやり直します（フィル向き）。"),
        ),
        Drill::Rule => pick(
            t("Pass Rule", "合格の基準"),
            &[t("Lenient", "ゆるい"), t("Normal", "ふつう"), t("Strict", "きびしい")],
            t("How many misses on the same beat (OK or MISS) in one step send you back to play it again. Misses on different beats don't add up.\nLenient: 3.\nNormal: 2.\nStrict: just 1.", "1 つの段で、同じ拍を何回ミス（OK か MISS）したら、その段をもう一度やるかです。違う拍のミスは合わせて数えません。\nゆるい: 3 回。\nふつう: 2 回。\nきびしい: 1 回でも。"),
        ),
        Drill::StepLaps => pick(
            t("Loops per Step", "1 段の周回数"),
            &[t("3 loops", "3 周"), t("4 loops", "4 周"), t("6 loops", "6 周"), t("8 loops", "8 周")],
            t("How many loops you play at each step. Get through them without missing the same beat repeatedly to move up.", "1 つの段で叩く周回数です。叩き終えたときに、同じ拍のミスが重なっていなければ次の段へ進みます。"),
        ),
        Drill::Ladder => pick(
            t("Speed Mode", "速度の決め方"),
            &[t("Step Up", "段階アップ"), t("Fixed", "固定")],
            &tf!(
                "Step Up: climbs from the start speed to the target speed in {STEP_SPEED}% steps. Pass the target step to clear. Fail a step twice in a row and you drop down one.\nFixed: a single step at that speed. Pass it to clear (you can still change speed in 5% steps with , and . while practicing).",
                "段階アップ: 始めの速度から目標の速度まで、{STEP_SPEED}% ずつ段をのぼります。目標の速度の段を越えたらクリアです。「もう一度」が 2 回続くと 1 段下がります。\n固定: その速度の 1 段だけです。越えたらクリアです（練習中も , と . キーで 5% ずつ変えられます）。"
            ),
        ),
        Drill::Speed => number(
            id,
            if c.practice_ladder {
                t("Start Speed", "始めの速度")
            } else {
                t("Speed", "速度")
            },
            at,
            (
                i64::from(SPEED_MIN),
                i64::from(SPEED_MAX),
                i64::from(SPEED_STEP),
            ),
            def,
            Fmt::Unit(tr("%", "%"), None),
            t("Practice speed, as a percentage of the song's speed. With Step Up, this is the speed of the first loop.", "練習の速度です（曲の速さの何 % か）。段階アップなら 1 周目の速度です。").to_owned(),
        ),
        Drill::Target => pick(
            t("Target Speed", "目標の速度"),
            &["100%", "105%", "110%"],
            t("The speed Step Up climbs to. Going above 100% gives you some headroom for the real song. Not used with Fixed.", "段階アップの目標の速度です。100% より上にすると、本番に余裕ができます。固定のときは使いません。"),
        ),
        Drill::Pitch => pick(
            t("Pitch When Slowed", "遅くしたときの音程"),
            &[t("Keep", "保つ"), t("Lower", "一緒に下げる")],
            t("Keep: slows down without changing pitch.\nLower: pitch drops along with the speed, like a tape.", "保つ: 音程を保ったまま遅くします。\n一緒に下げる: 音程ごと遅くします（テープと同じ）。"),
        ),
        Drill::Metronome => pick(
            t("Metronome", "メトロノーム"),
            &["ON", "OFF"],
            t("ON: plays a click on every beat during the section (higher on the first beat of each measure).\nThe 4-beat count-in at the start of each step plays even when OFF. To change how loud it is, use Metronome under Volume.", "ON: 区間のあいだ、拍ごとにクリックを鳴らします（小節の頭は高い音）。\n各段の始めの 4 拍のカウントは、OFF でも鳴ります。大きさは「音量」の「メトロノーム」で変えられます。"),
        ),
    }
}

/// 設定の表の項目の行
fn table_row(d: &'static settings::Def, v: &settings::Values) -> Row {
    let id = ItemId::Table(d.key);
    let at = v.raw(d.key);
    let def = match d.key {
        // 最初の値は、入れたときに曲があったかで変わる（変えていないのに「変更あり」と出さない）
        settings::DEMO_SONG => None,
        key => settings::default_raw(key),
    };
    let ctl = match d.kind {
        Kind::Toggle { .. } | Kind::All { .. } => Ctl::Toggle {
            on: at.map(|a| a != 0),
            default: def.map(|a| a != 0),
        },
        Kind::Choice { choices, .. } => Ctl::Choice {
            labels: choices
                .iter()
                .map(|c| Cow::Borrowed(c.label.get()))
                .collect(),
            at: at.unwrap_or(0) as usize,
            default: def.map(|a| a as usize),
        },
        Kind::Number {
            min,
            max,
            step,
            unit,
            zero,
            ..
        } => Ctl::Number {
            at: at.unwrap_or(0),
            min,
            max,
            step,
            default: def,
            fmt: if settings::VOLUMES.contains(&d.key) {
                Fmt::Volume
            } else {
                Fmt::Unit(unit, zero)
            },
        },
    };
    row(
        id,
        d.name.get(),
        v.label(d.key),
        d.desc.get().to_owned(),
        ctl,
    )
}

/// 特殊な音の種類 `kind` の扱いの行。選択肢は使う追加レーンだけ（設定の「追加レーン」が使わないなら 叩く・自動）
fn kind_row(kind: SoundKind, v: &settings::Values) -> Row {
    use crate::sound_kinds::KindPlace;
    let key = settings::sound_kind_key(kind);
    let lanes = v.extra_lane_count();
    let choices = KindPlace::choices(lanes);
    let index = |p: KindPlace| choices.iter().position(|&c| c == p.within(lanes));
    let at = index(v.kind_place(kind)).unwrap_or(0);
    let default = settings::default_raw(key).and_then(|d| index(KindPlace::from_index(d as usize)));
    let d = settings::def(key);
    let label = |p: KindPlace| settings::SOUND_KIND_CHOICES[p.index()].label.get();
    row(
        ItemId::Table(key),
        d.name.get(),
        label(choices[at]).to_owned(),
        d.desc.get().to_owned(),
        Ctl::Choice {
            labels: choices.iter().map(|&p| Cow::Borrowed(label(p))).collect(),
            at,
            default,
        },
    )
}

/// 設定の表の項目 `d` を出すか（追加レーンの設定は、使う追加レーンの分だけ）
fn table_shown(d: &settings::Def, v: &settings::Values) -> bool {
    let lanes = v.extra_lane_count();
    if let Some(i) = settings::EXTRA_LANE_PLACES
        .iter()
        .chain(&settings::EXTRA_LANE_PADS)
        .position(|&k| k == d.key)
    {
        return i % settings::EXTRA_LANE_PLACES.len() < lanes;
    }
    match d.key {
        // 幅が変わるのは 2 本のときだけ（1 本なら右の列は小さくならない）
        settings::EXTRA_LANE_WIDTH => lanes >= 2,
        // 音源をつないでいるときだけ、叩いた音のすぐ下に機種の名前で出す（module_mute_row）
        settings::MUTE_MODULE => false,
        settings::CHART_EXTRA_LANES => lanes > 0,
        _ => true,
    }
}

/// 「叩いた音を鳴らすあいだ（機種）の音を消す」の行
fn module_mute_row(model: &str, v: &settings::Values) -> Row {
    let mut r = table_row(settings::def(settings::MUTE_MODULE), v);
    r.name = tf!(
        "Mute {model} With Hit Sounds",
        "叩いた音を鳴らすあいだ {model} の音を消す"
    );
    r.desc = tf!(
        "While Hit Sounds is ON, the app turns your {model}'s kit volume all the way down during play, so you hear only the app's sounds.\nIt turns the volume back when you pause, when the song ends, and when you quit. If the app closes unexpectedly or the {model} is unplugged or turned off, it turns the volume back the next time it finds your {model}.",
        "「叩いた音」が ON のあいだ、演奏中は {model} のキットの音量を下げきって、アプリの音だけが聞こえるようにします。\n一時停止・曲の終わり・アプリを閉じたときに元の音量に戻します。アプリが途中で落ちたときや、{model} の USB を抜いた・電源を切ったときは、次に {model} とつながったときに戻します。"
    );
    r
}

/// 「アップデートを確認」の行。新しい版を見つけたら、決定でダウンロード、ダウンロードし終えたら再起動して
/// アップデートする行になる（タイトルの「アップデート」の行と同じ）
fn check_update_row(u: &update::View) -> Row {
    let now = version::current();
    // 見つけた新しい版（画面に出す形）
    let v = u.status.version().map(version::label).unwrap_or_default();
    let (name, value, desc) = match &u.status {
        update::Status::Available(_) => (
            tf!("Update to v{v}", "v{v} にアップデート"),
            t("New Version", "新しいバージョン").to_owned(),
            tf!(
                "Downloads v{v}. You can keep playing while it downloads.\nWhen it's done, restart from here or the title screen, or just quit, to install it.",
                "v{v} をダウンロードします。ダウンロード中も遊べます。\n終わったら、ここかタイトル画面から再起動するか、終了したときにアップデートします。"
            ),
        ),
        update::Status::Downloading { percent, .. } => (
            t("Downloading", "ダウンロード中").to_owned(),
            format!("{percent}%"),
            tf!(
                "Downloading v{v}. You can keep playing while it downloads.",
                "v{v} をダウンロードしています。ダウンロード中も遊べます。"
            ),
        ),
        update::Status::Ready(_) => (
            t("Restart to Update", "再起動してアップデート").to_owned(),
            format!("v{v}"),
            tf!(
                "v{v} is downloaded. Select to close the game, install it, and start the new version.\nIt is also installed when you quit.",
                "v{v} のダウンロードが終わりました。決定すると、いったん終了してアップデートし、新しいバージョンを起動します。\n終了したときにもアップデートします。"
            ),
        ),
        update::Status::Failed(_) => (
            t("Retry Download", "もう一度ダウンロード").to_owned(),
            t("Failed", "失敗しました").to_owned(),
            tf!(
                "Couldn't download v{v}. Select to try again.",
                "v{v} をダウンロードできませんでした。決定すると、もう一度ダウンロードします。"
            ),
        ),
        update::Status::Idle => {
            let (value, note) = match u.asked {
                Asked::No | Asked::Found => (String::new(), None),
                Asked::Checking => (t("Checking…", "確認中…").to_owned(), None),
                Asked::Latest => (
                    t("Up to Date", "最新です").to_owned(),
                    Some(tf!(
                        "v{now} is the newest version.",
                        "v{now} は最新のバージョンです。"
                    )),
                ),
                Asked::Failed => (
                    t("Couldn't Check", "確認できませんでした").to_owned(),
                    Some(
                        t(
                            "Couldn't reach GitHub. Check your internet connection and try again.",
                            "GitHub につながりませんでした。インターネットにつながっているか確かめて、もう一度決定してください。",
                        )
                        .to_owned(),
                    ),
                ),
                Asked::NotInstalled => (
                    t("Unavailable", "使えません").to_owned(),
                    Some(
                        t(
                            "This copy wasn't installed with Setup.exe, so it can't update itself. Download the new version from the GitHub releases page.",
                            "Setup.exe でインストールしていないので、アップデートを確認できません。新しいバージョンは GitHub のリリースのページからダウンロードしてください。",
                        )
                        .to_owned(),
                    ),
                ),
            };
            let about = t(
                "Looks for the newest version now, small updates included. If there is one, select again to download it.\nOnly works if you installed with Setup.exe.",
                "今すぐ最新のバージョンを確認します。小さなアップデートも探します。見つかったら、もう一度決定するとダウンロードします。\nSetup.exe でインストールしたときだけ使えます。",
            );
            let desc = match note {
                // Setup.exe で入れていなければ、確かめ方の説明は要らない
                Some(n) if u.asked == Asked::NotInstalled => n,
                Some(n) => format!("{n}\n{about}"),
                None => about.to_owned(),
            };
            (
                t("Check for Updates", "アップデートを確認").to_owned(),
                value,
                desc,
            )
        }
    };
    action(ItemId::CheckUpdate, &name, value, desc, None)
}

/// 音量ミキサーの行（全体の音量と、系統ごとの音量）
fn volume_rows(c: &Config) -> Vec<Row> {
    let mut r = vec![value_row(Setting::MasterVolume, c)];
    r.extend(
        settings::VOLUMES
            .iter()
            .map(|k| table_row(settings::def(k), &c.settings)),
    );
    r
}

/// 音量ミキサーを開く行（よく使う・簡易設定・一時停止）
fn mixer_row(c: &Config) -> Row {
    page_row(
        ItemId::Mixer,
        t("Volume", "音量"),
        Page::Mixer,
        tf!("Master {}%", "全体 {} %", c.master_volume()),
        t("Set the master, BGM, hit sound, metronome, and menu sound volumes one by one.\nYou can also change them from the pause menu during play, and they apply right away.", "全体・BGM・叩いた音・メトロノーム・効果音の音量を、1 つずつ変えます。\n演奏中も一時停止から変えられ、すぐに効きます。")
            .to_owned(),
    )
}

/// 小見出しごとに行を集める（同じ小見出しの行は、後から足しても同じ所に入る）
#[derive(Default)]
struct Sections(Vec<(&'static str, Vec<Row>)>);

impl Sections {
    fn at(&mut self, section: &'static str) -> &mut Vec<Row> {
        let i = match self.0.iter().position(|(s, _)| *s == section) {
            Some(i) => i,
            None => {
                self.0.push((section, Vec::new()));
                self.0.len() - 1
            }
        };
        &mut self.0[i].1
    }

    /// 設定の表の分類 `group` の項目を、それぞれの小見出しへ
    fn table(&mut self, group: Group, v: &settings::Values) {
        for d in settings::in_group(group).filter(|d| table_shown(d, v)) {
            let row = match settings::SOUND_KIND_KEYS.iter().position(|&k| k == d.key) {
                Some(i) => kind_row(SoundKind::ALL[i], v),
                None => table_row(d, v),
            };
            self.at(d.section.get()).push(row);
        }
    }

    fn rows(self) -> Vec<Row> {
        let mut out = Vec::new();
        for (i, (name, rows)) in self.0.into_iter().enumerate() {
            if rows.is_empty() {
                continue;
            }
            // 先頭の小見出しの無い組には隙間も入れない
            if i > 0 || !name.is_empty() {
                out.push(heading(name));
            }
            out.extend(rows);
        }
        out
    }
}

/// MIDI の機器 1 つ（OS が見せるポート）の様子
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub name: String,
    /// OS のポートの ID
    pub id: String,
    pub open: bool,
    /// 開けなかったわけ
    pub error: Option<String>,
    /// 使わない設定
    pub disabled: bool,
    pub preset: Preset,
    /// 名前から選ぶ出発点（既定）
    pub default_preset: Preset,
    /// 受けるチャンネル（1〜16、0 はすべて）
    pub channel: u8,
    /// これより弱い打撃は捨てる（0 は捨てない）
    pub min_velocity: u8,
    /// 同じパッドの二度打ちを無視する間（ミリ秒、0 は無視しない）
    pub retrigger_ms: u8,
    /// 出発点から変えた割り当ての数
    pub changes: usize,
    /// 最後に届いた打撃
    pub last: Option<String>,
}

/// 項目を作るのに要るもの
pub struct ConfigInfo<'a> {
    pub config: &'a Config,
    /// レーンを叩ける入力（機器ごと）
    pub lanes: BTreeMap<DrumLane, Vec<LaneSource>>,
    /// 特殊な音（スプラッシュなど）を叩けるパッド（機器ごと）
    pub kinds: BTreeMap<SoundKind, Vec<LaneSource>>,
    /// 特殊な音をすべて叩けるパッド（機器ごと。追加のパッド 1 枚にまとめたとき）
    pub all_kinds: Vec<LaneSource>,
    /// 特殊な音の追加レーンを叩けるパッド（1 本目・2 本目。機器ごと）
    pub extras: [Vec<LaneSource>; 2],
    /// MIDI の機器（OS が見せるポートの並び）
    pub devices: Vec<DeviceRow>,
    pub scanning: Option<Progress>,
    pub song_count: usize,
    /// 選曲で曲を選んでいる（BOX でない。簡易設定の「この曲を区間練習」）
    pub song: bool,
    /// 演奏中（一時停止の一覧に出す、曲の位置）
    pub play: Option<PlayPos>,
    /// 補正とおすすめ（簡易設定・一時停止・設定の画面を開いたときに記録から出す）
    pub timing: Option<TimingInfo>,
    /// つながっているモニター（出すモニターの選択肢。左から）
    pub monitors: &'a [MonitorInfo],
    /// 他の DTXMania からの引き継ぎ（設定の画面だけ）
    pub import: Option<ImportInfo<'a>>,
    /// 曲ごとの音源のキット（簡易設定だけ。対応している音源をつないでいなければ None）
    pub kit: Option<KitInfo>,
    /// つないでいる、パッドの音を消せる音源の機種の名前（`V51`。つないでいなければ None）
    pub module: Option<String>,
    /// 更新のようす（「アップデートを確認」の行）
    pub update: update::View,
    /// 叩いて確かめているところか、その結果（設定の画面だけ）
    pub check: Option<&'a Check>,
    /// 選んでいる曲にある特殊な音（簡易設定だけ。開いたときに譜面から数える）
    pub song_kinds: &'a [KindCount],
    /// 起動したときに取ったバックアップ（新しい順。設定の画面だけ）
    pub backups: &'a [crate::backup::Item],
    /// 前のバージョンに戻す係（Setup.exe で入れたときだけ。設定の画面だけ）
    pub rollback: Option<&'a crate::rollback::Rollback>,
    /// 選んでいる曲の特殊な音の扱いが全部の曲の設定と違えば、その扱い（この曲だけの扱いか、譜面の追加レーン）
    pub song_places: Option<crate::sound_kinds::KindPlaces>,
    /// 選んでいる曲に自分の扱いが無いときの扱い（全部の曲の設定と譜面の追加レーン）
    pub song_base: Option<crate::sound_kinds::KindPlaces>,
    /// 選んでいる曲を、特殊な音の扱いを聞かずに始める曲にしている（読み込みの画面の板で決めたもの）
    pub song_quiet: bool,
    /// 選んでいる曲のドラムの音のバランスを、この曲だけ変えている
    pub song_mixed: bool,
    /// 選んでいる曲がお気に入り
    pub song_favorite: bool,
    /// メニューで最後に叩いたパッドと、いつもの強さに対する割合（設定の画面だけ）
    pub last_hit: Option<(DrumLane, f32)>,
}

/// 曲ごとの音源のキット（簡易設定の行に出すもの）
#[derive(Debug, Clone, PartialEq)]
pub struct KitInfo {
    /// つないでいる音源の機種の名前（`V51`）
    pub model: String,
    /// この曲に決めているキット（0 は決めていない）
    pub at: u16,
    /// 選択肢（0 は「決めない」、1〜200 はキットの番号と名前）
    pub labels: Vec<String>,
    /// 流している曲の見せ場の様子（説明の終わりに足す 1 行。流していなければ None）
    pub status: Option<String>,
}

/// 他の DTXMania からの引き継ぎ（設定の画面に出すもの）
pub struct ImportInfo<'a> {
    /// 見つけて読めた DTXMania
    pub sources: &'a [nx::Source],
    /// まだ探している
    pub searching: bool,
    /// 読んだ設定から作った項目
    pub plan: Option<&'a takeover::Plan>,
    /// 読めなかったわけ
    pub error: Option<&'a str>,
    /// 引き継ぐ前の設定を残した日時（「引き継ぐ前に戻す」を出す）
    pub backup: Option<&'a str>,
}

/// 出すモニターの選択肢の、窓のあるモニター（選んでいない）の名前
const MONITOR_AUTO: Tr = tr("Auto (current monitor)", "自動（今のモニター）");
/// 選んだモニターが外れているときの選択肢の名前
const MONITOR_GONE: Tr = tr("Chosen monitor (disconnected)", "選んだモニター（未接続）");

/// 出すモニターの行。選択肢は「自動」、つながっているモニター、選んだモニターが外れていればその印
fn monitor_row(c: &Config, monitors: &[MonitorInfo]) -> Row {
    let mut labels: Vec<Cow<'static, str>> = vec![MONITOR_AUTO.get().into()];
    labels.extend(
        monitors
            .iter()
            .enumerate()
            .map(|(i, m)| Cow::Owned(m.label(i, monitors))),
    );
    let at = match &c.monitor {
        None => 0,
        Some(pick) => match window_mode::find(pick, monitors) {
            Some(i) => i + 1,
            None => {
                labels.push(MONITOR_GONE.get().into());
                labels.len() - 1
            }
        },
    };
    row(
        ItemId::Monitor,
        t("Monitor", "表示するモニター"),
        labels[at].to_string(),
        t("The monitor used for Fullscreen and Borderless. It moves as soon as you pick it. In windowed mode, the window also opens on this monitor at startup.\nWith Auto, or if the chosen monitor is disconnected, the monitor the window is on is used.", "フルスクリーンとボーダーレスで使うモニターです。選ぶとすぐに移ります。ウィンドウモードでも、起動したときはこのモニターに開きます。\n「自動」のときと、選んだモニターがつながっていないときは、ウィンドウのあるモニターを使います。")
            .to_owned(),
        Ctl::Choice {
            labels,
            at,
            default: Some(0),
        },
    )
}

/// 一覧の「出すモニター」の値（[`monitor_row`] の何番目か）を設定にする。外れている前の選びはそのまま（変えたら true）
pub fn set_monitor(c: &mut Config, monitors: &[MonitorInfo], v: i64) -> bool {
    let pick = match v {
        0 => None,
        v if v >= 1 && v as usize <= monitors.len() => Some(monitors[v as usize - 1].pick()),
        _ => return false,
    };
    if c.monitor == pick {
        return false;
    }
    c.monitor = pick;
    true
}

/// 音を出す機器の行。選択肢は「既定」、見つかった機器、選んだ機器が外れていればその印
fn audio_device_row(c: &Config, devices: &crate::output::Devices) -> Row {
    let default = match &devices.default {
        Some(name) => tf!("Default ({name})", "既定（{name}）"),
        None => t("Default", "既定").to_owned(),
    };
    let mut labels: Vec<Cow<'static, str>> = vec![default.into()];
    labels.extend(devices.list.iter().map(|d| Cow::Owned(d.name.clone())));
    let at = match &c.audio_device {
        None => 0,
        Some(pick) => match devices.list.iter().position(|d| d.id == pick.id) {
            Some(i) => i + 1,
            None => {
                // まだ調べていなければ名前だけ（調べ終えるまで「未接続」と出さない）
                let name = &pick.name;
                labels.push(if devices.list.is_empty() {
                    name.clone().into()
                } else {
                    tf!("{name} (not connected)", "{name}（未接続）").into()
                });
                labels.len() - 1
            }
        },
    };
    row(
        ItemId::AudioDevice,
        t("Output Device", "出力デバイス"),
        labels[at].to_string(),
        t(
            "Where the game's sound comes out. Default uses the device picked in your computer's sound settings and follows it when that changes.\nIf the chosen device is unplugged, the default device is used until it's back.",
            "ゲームの音を出す機器です。「既定」は、パソコンのサウンドの設定で選んでいる機器を使い、そちらを変えるとついていきます。\n選んだ機器を外したときは、つなぎ直すまで既定の機器で鳴らします。",
        )
        .to_owned(),
        Ctl::Choice {
            labels,
            at,
            default: Some(0),
        },
    )
}

/// 一覧の「出力デバイス」の値（[`audio_device_row`] の何番目か）を設定にする。外れている前の選びはそのまま（変えたら true）
pub fn set_audio_device(c: &mut Config, devices: &crate::output::Devices, v: i64) -> bool {
    let pick = match v {
        0 => None,
        v if v >= 1 && v as usize <= devices.list.len() => {
            let d = &devices.list[v as usize - 1];
            Some(crate::config::AudioDevicePick {
                id: d.id.clone(),
                name: d.name.clone(),
            })
        }
        _ => return false,
    };
    if c.audio_device == pick {
        return false;
    }
    c.audio_device = pick;
    true
}

/// 補正とおすすめ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingInfo {
    /// この曲の補正（ミリ秒）。曲を選んでいなければ None（全体のおすすめだけ）
    pub song_ms: Option<i64>,
    pub advice: engine::lag::Advice,
}

/// 簡易設定の、この曲の項目の見出し
fn this_song_heading() -> &'static str {
    t("This Song", "この曲")
}

/// 簡易設定の、全部の曲の項目（よく使う設定）の見出し
fn all_songs_heading() -> &'static str {
    t("All Songs", "全部の曲")
}

/// おすすめのうち、入力の補正（全体）だけ（この曲の補正は今のまま）。
/// 設定の画面はどの曲のことか出ないので、この曲の補正は変えない
pub fn global_only(a: &engine::lag::Advice) -> engine::lag::Advice {
    engine::lag::Advice {
        song_ms: a.song_now,
        ..*a
    }
}

/// 入力の補正（全体）の行の説明に全体のおすすめを書き、この曲の補正とおすすめの行を足す。
/// 簡易設定では、この曲の補正はこの曲の組の終わりに置き、おすすめは全体も変えるなら入力の補正（全体）の
/// うしろ、この曲だけならこの曲の補正のうしろに置く（この曲の見出しの下で全部の曲が変わらないように）。
/// 一時停止では入力の補正（全体）のうしろに続けて置く。設定の画面（`Page::Cat`）は全部の曲の設定だけなので、
/// この曲の補正は出さず、おすすめも全体だけにする
fn add_timing_rows(rows: &mut Vec<Row>, t: &TimingInfo, global_ms: i64, page: Page) {
    let Some(i) = rows
        .iter()
        .position(|r| r.id == Some(ItemId::Value(Setting::InputAdjust)))
    else {
        return;
    };
    let settings_screen = matches!(page, Page::Cat(_));
    let a = &if settings_screen {
        global_only(&t.advice)
    } else {
        t.advice
    };
    if let Some((_, n)) = a.global {
        let songs = count(n, "song", "songs", "曲");
        rows[i].desc.push_str(&if a.global_ms != a.global_now {
            tf!(
                " Suggested: {:+} ms (based on your last {songs}).",
                "おすすめは {:+} ms（直近 {songs}のずれから）。",
                a.global_ms
            )
        } else {
            tf!(
                " Based on your last {songs}, the current value looks right.",
                "直近 {songs}のずれからは、今のままでよさそうです。"
            )
        });
    }
    let song_row = t.song_ms.filter(|_| !settings_screen).map(|at| {
        let r = OFFSET_RANGE as i64;
        let mut desc = tf!(
            "Offset for this song only (shared by all difficulties). It's added to the global offset and only shifts judgment. Now {global_ms:+} + {at:+} = {:+} ms.",
            "この曲だけの補正です（どの難易度にも効きます）。全体の補正に足して、判定だけをずらします。今は {global_ms:+} + {at:+} = {:+} ms。",
            global_ms + at
        );
        match a.song {
            Some(l) if l.enough() && a.song_ms != a.song_now => desc.push_str(&tf!(
                " Suggested: {:+} ms (based on {}).",
                "おすすめは {:+} ms（直近 {}から）。",
                a.song_ms,
                count(l.sessions, "play", "plays", "回")
            )),
            Some(l) if l.enough() => desc.push_str(&tf!(
                " Based on {}, the current value looks right.",
                "直近 {}からは今のままでよさそうです。",
                count(l.sessions, "play", "plays", "回")
            )),
            _ => {}
        }
        number(
            ItemId::SongOffset,
            i18n::t("Song Offset", "この曲の補正"),
            at,
            (-r, r, 1),
            Some(0),
            Fmt::Ms,
            desc,
        )
    });
    let global_changes = a.global_ms != a.global_now;
    let advice_row = crate::lag_view::advice_text(a).map(|text| {
        let desc = match (global_changes, a.song_ms != a.song_now) {
            (true, false) => i18n::t(
                "Sets the global input offset to the median timing of your recent songs.",
                "入力の補正（全体）を、最近の曲のずれの真ん中の値にします。",
            ),
            (false, _) => i18n::t(
                "Sets this song's offset to the gap between this song's timing and the global offset.",
                "この曲の補正を、この曲のずれと全体の補正との差にします。",
            ),
            (true, true) => i18n::t(
                "Sets the offsets suggested by your recorded timing. Global uses the median of your recent songs; this song uses the gap between this song's timing and the global value.",
                "記録したずれから出した値にします。全体は最近の曲のずれの中央値、この曲はこの曲のずれと全体との差です。",
            ),
        };
        Row {
            tone: Tone::Strong,
            ..action(
                ItemId::ApplyAdvice,
                i18n::t("Apply Suggestion", "おすすめにする"),
                text,
                desc.to_owned(),
                None,
            )
        }
    });
    // 簡易設定でこの曲を選んでいれば、この曲の補正はこの曲の組の終わり（全部の曲の見出しの前）に
    let song_end = song_rows_end(rows).filter(|&end| page == Page::Quick && end < i);
    match (song_end, song_row) {
        (Some(end), Some(song_row)) => {
            // うしろから入れる（前に入れると i がずれる）
            let mut song = vec![song_row];
            match advice_row {
                Some(r) if global_changes => rows.insert(i + 1, r),
                Some(r) => song.push(r),
                None => {}
            }
            rows.splice(end..end, song);
        }
        (_, song_row) => {
            rows.splice(i + 1..i + 1, song_row.into_iter().chain(advice_row));
        }
    }
}

/// この曲の音源のキットの行（項目名と説明はつないでいる機種の名前）。選んでいるあいだは音源もそのキットにする
fn kit_row(k: &KitInfo) -> Row {
    let at = usize::from(k.at).min(k.labels.len().saturating_sub(1));
    let m = &k.model;
    // 説明の欄は 2 行。2 行目は、この行にいるあいだに流しているもの
    let mut desc = i18n::tf!(
        "Uses this kit on the {m} for this song, and switches back after.",
        "この曲を始めるときに {m} をこのキットにし、選曲に戻ると元のキットに戻します。"
    );
    if let Some(s) = &k.status {
        desc.push('\n');
        desc.push_str(s);
    }
    row(
        ItemId::SongKit,
        &i18n::tf!("{m} Kit", "{m} のキット"),
        k.labels.get(at).cloned().unwrap_or_default(),
        desc,
        Ctl::Choice {
            labels: k.labels.iter().map(|l| Cow::Owned(l.clone())).collect(),
            at,
            default: Some(0),
        },
    )
}

/// 一時停止しているところ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayPos {
    /// 区間の練習
    pub practice: bool,
    /// 練習の「曲を通して」（普通の演奏と同じように流れるが、飛ばせず、最後まで叩いたときだけ記録に残る）
    pub through: bool,
    /// 基礎練習（決まった長さで終わる。位置を飛ばさず、クリックは切らない）
    pub drill: bool,
    /// 曲の時刻（ミリ秒）
    pub at_ms: f64,
    /// 曲の終わり（ミリ秒）
    pub end_ms: f64,
    /// メトロノームを鳴らしている（練習なら練習の決めごとのメトロノーム）
    pub metronome: bool,
}

/// 順に叩いて割り当てるレーン（上流 `tSetupItemList_KeyAssignDrums` の並び）。左バスドラムは別のパッドを
/// 持つ人だけが使うので聞かない（キックを踏んで、バスドラムのノートを左バスドラムに取られないように）
pub const PADS: [DrumLane; 11] = [
    DrumLane::LC,
    DrumLane::HH,
    DrumLane::HHO,
    DrumLane::SD,
    DrumLane::BD,
    DrumLane::HT,
    DrumLane::LT,
    DrumLane::FT,
    DrumLane::CY,
    DrumLane::RD,
    DrumLane::LP,
];

/// 割り当ての一覧と配置図に出すレーン（[`PADS`] と左バスドラム）
pub const LANES: [DrumLane; 12] = {
    let mut lanes = [DrumLane::LBD; 12];
    let mut i = 0;
    while i < PADS.len() {
        lanes[i] = PADS[i];
        i += 1;
    }
    lanes
};

/// 「バージョン」の行の説明。1.0 になるまでは BETA の意味も書く
fn version_help(developer: bool) -> String {
    let mut lines = vec![t(
        "The version of DTXManiaST.",
        "DTXManiaST のバージョンです。",
    )];
    if version::current_is_beta() {
        lines.push(t(
            "It's a beta until version 1.0, so things may still change.",
            "1.0 になるまではベータ版で、内容はこれからも変わることがあります。",
        ));
    }
    if developer {
        lines.push(t("Developer mode is ON.", "開発者モードは ON です。"));
    }
    lines.join("\n")
}

fn folder_name(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// 機器の一覧の値（出発点か、使っていないわけ）
fn device_state(d: &DeviceRow) -> String {
    if d.disabled {
        t("Disabled", "無効").to_owned()
    } else if !d.open {
        t("Can't Open", "開けません").to_owned()
    } else {
        d.preset.label().to_owned()
    }
}

/// 機器の機種に BETA の印を付けるか（使っていて開けている機器だけ。値に機種の名前を出すとき）
fn device_beta(d: &DeviceRow) -> bool {
    !d.disabled && d.open && d.preset.beta()
}

/// 機器の一覧での説明（機種が BETA なら、そのわけも）
fn device_desc(d: &DeviceRow) -> String {
    if device_beta(d) {
        format!("{}\n{}", device_summary(d), beta_note(d.preset))
    } else {
        device_summary(d)
    }
}

/// BETA の印のわけ
fn beta_note(p: Preset) -> &'static str {
    if p.model().is_some_and(|m| m.is_gamepad()) {
        return t(
            "BETA: Gamepad support hasn't been tested on real controllers yet.",
            "BETA: ゲームパッドへの対応は、実機ではまだ確かめていません。",
        );
    }
    t(
        "BETA: This model's mapping was made from the maker's official documents and hasn't been tested on a real kit yet.",
        "BETA: この機種の割り当ては公式の資料から作ったもので、実機ではまだ確かめていません。",
    )
}

/// 機種を選ぶ一覧（メーカーごとの小見出しの下に機種。最後に General MIDI と「なし」）
fn model_rows(s: &mut Sections, port: usize, d: &DeviceRow) {
    for (k, p) in Preset::all().into_iter().enumerate() {
        let current = p == d.preset;
        let value = if current {
            t("In Use", "使用中")
        } else if p == d.default_preset {
            t("Default", "既定")
        } else {
            ""
        };
        let (section, name) = match p.model() {
            // ゲームパッドはメーカーでないので「そのほか」に（General MIDI・なしの前）
            Some(m) if m.is_gamepad() => (t("Other", "そのほか"), m.label()),
            Some(m) if !m.name.is_empty() => (m.maker, m.name.to_owned()),
            Some(m) => (m.maker, m.maker.to_owned()),
            None => (t("Other", "そのほか"), p.label()),
        };
        s.at(section).push(Row {
            beta: if p.beta() { Beta::Name } else { Beta::None },
            current,
            ..action(
                ItemId::ModelChoice(port, k),
                &name,
                value.to_owned(),
                model_desc(p),
                None,
            )
        });
    }
}

/// 機種の説明（使っているセット、もとにした資料、実機で確かめたか）
fn model_desc(p: Preset) -> String {
    let Some(m) = p.model() else {
        return match p {
            Preset::GeneralMidi => t(
                "General MIDI drum note numbers. For devices not in this list.",
                "General MIDI のドラムのノート番号です。この一覧に無い機器に。",
            ),
            _ => t(
                "Nothing assigned. Set every lane yourself in Pad & Key Mapping.",
                "何も割り当てません。「パッドとキーの割り当て」で、全部のレーンを自分で決めます。",
            ),
        }
        .to_owned();
    };
    if m.is_gamepad() {
        return format!(
            "{}\n\n{}",
            t(
                "For Xbox and PlayStation controllers, and USB drum controllers for game consoles. D-pad: HT, LT, SD, FT (menu up, down, left, right). A/×: SD, B/○: FT, X/□: HH, Y/△: CY (Select), LB/L1: LC (Back), RB/R1: RD, LT/L2: Hi-Hat Pedal, RT/R2: BD.",
                "Xbox・PlayStation のコントローラーや、ゲーム機用の USB のドラムコントローラーに。十字キー: HT・LT・SD・FT（メニューの上・下・左・右）、A・×: SD、B・○: FT、X・□: HH、Y・△: CY（決定）、LB・L1: LC（戻る）、RB・R1: RD、LT・L2: ハイハットのペダル、RT・R2: BD。",
            ),
            beta_note(p)
        );
    }
    let mut lines = Vec::new();
    if m.kits.is_empty() {
        lines.push(tf!(
            "The standard mapping for {} modules not in this list.",
            "この一覧に無い {} の音源用の、標準の割り当てです。",
            m.maker
        ));
    } else {
        lines.push(tf!("Kits: {}", "セット: {}", m.kits.join(", ")));
    }
    let docs: Vec<&str> = m.sources.iter().map(|s| s.title).collect();
    lines.push(tf!("Based on: {}", "もとにした資料: {}", docs.join(" / ")));
    lines.push(String::new());
    lines.push(
        if m.beta() {
            beta_note(p)
        } else {
            t("Tested on a real kit.", "実機で確かめた割り当てです。")
        }
        .to_owned(),
    );
    lines.join("\n")
}

/// 叩いて確かめた結果の一覧（送る、場所ごとの結果、ペダルの値の幅、もう一度）
fn check_rows(s: &mut Sections, c: &Check) {
    let (ok, hit, skipped) = c.counts();
    let model = c.model.label();
    let contents = tf!(
        "It contains the model ({model}), the device name, the notes and velocities that arrived for each part, the hi-hat pedal range and the app version. It doesn't include folder paths or your PC's name.",
        "入るもの: 機種（{model}）、機器の名前、叩いた所ごとに届いたノート番号とベロシティ、ハイハットのペダルの値の幅、アプリのバージョン。フォルダの場所や PC の名前は入れません。"
    );
    s.at("").push(Row {
        tone: Tone::Strong,
        ..action(
            ItemId::SendCheck(c.port),
            t("Send the Result", "結果を送る"),
            String::new(),
            tf!(
                "Opens a form in your browser with the result filled in. Check it and press Submit. No sign-in needed.\n{contents}",
                "結果を入れたフォームをブラウザで開きます。中身を見てから「送信」を押してください。ログインは要りません。\n{contents}"
            ),
            None,
        )
    });
    let summary = if skipped == 0 {
        tf!(
            "{ok} of {hit} Matched the Table",
            "叩いた {hit} か所のうち {ok} か所が表のとおり"
        )
    } else {
        tf!(
            "{ok} of {hit} Matched ({skipped} Skipped)",
            "叩いた {hit} か所のうち {ok} か所が表のとおり（{skipped} か所は飛ばした）"
        )
    };
    let r = s.at("");
    r.push(heading(&summary));
    for (i, step) in c.steps.iter().enumerate() {
        let expected = model_check::notes_text(&step.notes);
        let (value, desc, tone) = match c.outcome(i) {
            Outcome::Match { note, velocity } => (
                format!("{note} ✓"),
                tf!(
                    "Note {note} (velocity {velocity}) arrived, as in the table.",
                    "表のとおり、ノート {note}（ベロシティ {velocity}）が届きました。"
                ),
                Tone::Normal,
            ),
            Outcome::Other { note, velocity } => (
                tf!(
                    "Got {note} (Table: {expected})",
                    "届いたのは {note}（表は {expected}）"
                ),
                tf!(
                    "Note {note} (velocity {velocity}) arrived, but the table says {expected}. The kit's settings may have changed it, or the table may be wrong. Sending the result helps either way.",
                    "ノート {note}（ベロシティ {velocity}）が届きましたが、表では {expected} です。音源の設定で変えてあるか、表が違っている可能性があります。どちらでも、結果を送ってもらえると助かります。"
                ),
                Tone::Danger,
            ),
            Outcome::Skipped => (
                t("Skipped", "飛ばした").to_owned(),
                tf!(
                    "Not hit. The table says {expected}.",
                    "叩いていません。表では {expected} です。"
                ),
                Tone::Normal,
            ),
        };
        r.push(Row {
            tone,
            ..row(ItemId::CheckStep(i), &step.label(), value, desc, Ctl::Info)
        });
    }
    r.push(row(
        ItemId::CheckStep(c.steps.len()),
        &tf!(
            "Hi-Hat Pedal (CC {})",
            "ハイハットのペダル（CC {}）",
            c.model.hh_pedal_cc
        ),
        match c.pedal {
            Some((lo, hi)) => tf!("{lo} to {hi}", "{lo}〜{hi}"),
            None => t("Nothing Arrived", "届いていません").to_owned(),
        },
        t(
            "The range of hi-hat pedal values that arrived while checking (open to closed).",
            "確かめている間に届いた、ハイハットのペダルの値の幅です（開き〜閉じ）。",
        )
        .to_owned(),
        Ctl::Info,
    ));
    s.at(" ").push(action(
        ItemId::CheckModel(c.port),
        t("Check Again", "もう一度確かめる"),
        String::new(),
        t(
            "Starts checking from the first part again.",
            "はじめの場所から、もう一度確かめます。",
        )
        .to_owned(),
        None,
    ));
}

/// 一覧を開いたばかり（[`ConfigView::sync`] で、今使っているものを選ぶ）
const FRESH: usize = usize::MAX;

/// 機器の様子の説明
fn device_summary(d: &DeviceRow) -> String {
    if d.disabled {
        t("This device is disabled.", "この機器は無効にしています。").to_owned()
    } else if let Some(e) = &d.error {
        tf!(
            "Can't open it (another app may be using it): {e}",
            "開けません（ほかのアプリが使っている可能性があります）: {e}"
        )
    } else {
        let channel = Fmt::Channel.show(i64::from(d.channel));
        if i18n::is_ja() {
            format!(
                "{} / チャンネル {channel} / 変更 {} 件",
                d.preset.label(),
                d.changes
            )
        } else {
            format!(
                "{} / Channel {channel} / {}",
                d.preset.label(),
                count(d.changes, "change", "changes", "")
            )
        }
    }
}

/// レーンに割り当てた入力（機器ごと。キーボードは「キー」）
pub fn lane_value(sources: &[LaneSource]) -> String {
    if sources.is_empty() {
        return "-".to_owned();
    }
    sources
        .iter()
        .map(|s| {
            if s.source == keyboard() {
                tf!("Key {}", "キー {}", s.inputs.join(" "))
            } else {
                s.inputs.join(" ")
            }
        })
        .collect::<Vec<_>>()
        .join("　")
}

/// [`lane_value`] を、レーンの丸の中に収まるように短くしたもの（同じ番号は 1 つにまとめ、パッドがあればキーは省く）
fn lane_brief(sources: &[LaneSource]) -> String {
    const SHOWN: usize = 3;
    let mut pads: Vec<&str> = Vec::new();
    for s in sources.iter().filter(|s| s.source != keyboard()) {
        for i in &s.inputs {
            if !pads.contains(&i.as_str()) {
                pads.push(i);
            }
        }
    }
    if pads.is_empty() {
        return lane_value(sources);
    }
    let more = if pads.len() > SHOWN { "…" } else { "" };
    pads.truncate(SHOWN);
    pads.join(" ") + more
}

/// 一覧の行
pub fn rows(page: Page, info: &ConfigInfo<'_>) -> Vec<Row> {
    let c = info.config;
    let v = &c.settings;
    let mut s = Sections::default();
    match page {
        Page::Cat(Cat::Fav) => s.at("").extend(favorites(c)),
        Page::Quick => {
            // この曲の項目と全部の曲の項目は見出しで分ける（曲の画面で全部の曲が変わると気づけないので）。
            // 曲を選んでいなければ全部の曲の項目だけなので見出しは出さない
            // 区間練習は一番上（ドラムなら RD で開いて CY で決めるだけ）
            if info.song {
                let r = s.at(this_song_heading());
                let mut practice = action(
                    ItemId::PracticeSong,
                    t("Practice This Song", "この曲を区間練習"),
                    String::new(),
                    t(
                        "Opens the practice menu for this song, where you choose a section and speed (P on the keyboard).",
                        "選んでいる曲の練習メニューを開きます。区間と速度を選んで練習できます（キーボードなら P）。",
                    )
                    .to_owned(),
                    None,
                );
                practice.tone = Tone::Strong;
                r.push(practice);
                r.push(action(
                    ItemId::SongRecords,
                    t("This Song's Records", "この曲の記録"),
                    String::new(),
                    t(
                        "Shows how your accuracy on this chart has changed, and your practice time.",
                        "選んでいる譜面の達成率の移り変わりと、練習した時間を見ます。",
                    )
                    .to_owned(),
                    None,
                ));
                r.push(toggle(
                    ItemId::SongFavorite,
                    t("Favorite", "お気に入り"),
                    info.song_favorite,
                    false,
                    t(
                        "Puts a heart on this song and adds it to the Favorites sort (F on the keyboard).",
                        "ジャケットにハートの印が付き、並べ替えの Favorites にまとまります（キーボードなら F）。",
                    ),
                ));
                if !info.song_kinds.is_empty() {
                    r.push(page_row(
                        ItemId::SongSounds,
                        t("This Song's Special Sounds", "この曲の特殊な音"),
                        Page::SongSounds,
                        sound_kinds::summary(
                            info.song_kinds,
                            &info.song_places.unwrap_or_else(|| c.settings.kind_places()),
                        ),
                        t(
                            "How this song (every difficulty) handles splash, china, clap and similar sounds. For other songs, use Settings > Auto & Grouping > Special Sounds.",
                            "この曲（どの難易度も）のスプラッシュ・チャイナ・クラップなどの扱いです。ほかの曲は 設定 ＞ 自動・叩き分け ＞ 特殊な音 で変えます。",
                        )
                        .to_owned(),
                    ));
                }
                // シンバルのチョークは全部の曲の設定なので、ここには置かない（設定 ＞ パッド ＞ シンバル）
                if let Some(k) = &info.kit {
                    r.push(kit_row(k));
                }
                r.push(action(
                    ItemId::DrumMix,
                    t("Drum Mix", "ドラムの音のバランス"),
                    if info.song_mixed {
                        t("Set for This Song", "この曲で調整")
                    } else {
                        t("Same as All Songs", "全曲と同じ")
                    }
                    .to_owned(),
                    t(
                        "Adjust how loud each part (BGM, hi-hat, snare…) plays in this song while it plays.\nThe change is used the next time you play this song, on every difficulty.",
                        "この曲の音を流しながら、パート（BGM・ハイハット・スネア…）ごとの大きさを整えます。\n変えた値は、この曲を次に遊ぶときに使います（難易度はまとめて）。",
                    )
                    .to_owned(),
                    None,
                ));
                // この曲の補正とおすすめは、このあと add_timing_rows がこの組の終わりに足す
            }
            s.at(if info.song { all_songs_heading() } else { "" })
                .extend(favorites(c));
            s.at(" ").push(action(
                ItemId::AllSettings,
                t("All Settings", "すべての設定へ"),
                String::new(),
                t("Opens the full settings screen (F1 on the keyboard). Closing it brings you back to song select.", "設定の画面を開きます（キーボードなら F1）。閉じると選曲に戻ります。").to_owned(),
                None,
            ));
        }
        Page::Pause if info.play.is_some_and(|p| p.drill) => drill_pause(&mut s, c),
        Page::Pause => {
            let practice = info.play.is_some_and(|p| p.practice);
            let through = info.play.is_some_and(|p| p.through);
            let r = s.at("");
            let mut resume = action(
                ItemId::Resume,
                if practice {
                    t("Resume Practice", "練習に戻る")
                } else {
                    t("Resume", "演奏に戻る")
                },
                String::new(),
                if practice {
                    t(
                        "Unpause and continue from where you stopped (Space works too).",
                        "一時停止をやめて、止めたところから続けます（Space でも戻ります）。",
                    )
                } else {
                    t(
                        "Counts 4-3-2-1 from a little before where you stopped, then continues \
                         (Space works too).",
                        "止めた所の少し前から流して、4・3・2・1 と数えてから続けます（Space でも戻ります）。",
                    )
                }
                .to_owned(),
                None,
            );
            resume.tone = Tone::Strong;
            r.push(resume);
            r.push(action(
                ItemId::Retry,
                if practice {
                    t("Restart Section", "区間のはじめから")
                } else {
                    t("Restart", "はじめからやり直す")
                },
                String::new(),
                if practice {
                    t(
                        "Restarts the current section from one measure before it (R on the keyboard).",
                        "今の区間を、1 小節前からやり直します（キーボードなら R）。",
                    )
                } else {
                    t(
                        "Restarts the song from the beginning (R on the keyboard).",
                        "曲をはじめからやり直します（キーボードなら R）。",
                    )
                }
                .to_owned(),
                None,
            ));
            // やめる行はやり直すのすぐ下に置く（設定の行の下だと遠い。ドラムなら LT 数回で届く）。
            // 練習は練習メニューへ戻る方をよく使うので、そちらを先に
            if practice || through {
                r.push(action(
                    ItemId::Reselect,
                    t("Practice Menu", "練習メニューへ"),
                    String::new(),
                    if practice {
                        t(
                            "Stops practice and goes back to the practice menu, where you can pick another spot or speed. Loops so far stay in your records.",
                            "練習をやめて練習メニューに戻ります。ほかの所や速度を選べます。ここまでの周は記録に残します。",
                        )
                    } else {
                        t(
                            "Stops here and goes back to the practice menu, where you can change the speed or mode. An unfinished play isn't saved.",
                            "ここでやめて練習メニューに戻ります。速度ややり方を選び直せます。途中までの演奏は記録に残しません。",
                        )
                    }
                    .to_owned(),
                    None,
                ));
            }
            r.push(quit_row(practice, through));
            let r = s.at(t("Change During Play", "演奏中に変えられる設定"));
            if let Some(p) = info.play.filter(|p| !p.practice && !p.through) {
                r.push(seek_row(p, v.number(settings::SKIP_MS)));
            }
            for x in [
                Setting::ScrollSpeed,
                Setting::InputAdjust,
                Setting::VisualAdjust,
                Setting::HitSound,
            ] {
                r.push(value_row(x, c));
            }
            r.push(mixer_row(c));
            // メトロノームは、練習なら練習の決めごとの（この練習で鳴らしているかを出す）
            r.push(match info.play {
                Some(p) if p.practice => drill_row_at(Drill::Metronome, c, i64::from(!p.metronome)),
                Some(p) if p.through => through_metronome_row(p.metronome),
                _ => table_row(settings::def(settings::METRONOME), v),
            });
            r.push(value_row(Setting::ShowLagTime, c));
            for d in settings::ALL
                .iter()
                .filter(|d| d.in_play && d.key != settings::SKIP_MS && d.key != settings::METRONOME)
            {
                r.push(table_row(d, v));
            }
        }
        Page::Cat(Cat::Display) => {
            s.table(Group::Display, v);
            // 画面の出し方のすぐ下に、出すモニター（つながっているモニターで選択肢が変わるので表に無い）
            let r = s.at("");
            let at = r
                .iter()
                .position(|r| r.id == Some(ItemId::Table(settings::DISPLAY_MODE)))
                .map_or(0, |i| i + 1);
            r.insert(at, monitor_row(c, info.monitors));
        }
        Page::Cat(Cat::Play) => {
            s.at(t("Rules", "ルール"))
                .push(value_row(Setting::StageFailed, c));
            // 小見出しの並びを先に決めておく（表の並びは分類ごとではないので）
            for sec in [
                t("Judgment Windows", "判定の幅"),
                t("Judgment Windows (Pedals)", "判定の幅（ペダル）"),
            ] {
                s.at(sec);
            }
            let lag = s.at(t("Timing Display", "ずれの表示"));
            lag.push(value_row(Setting::ShowLagTime, c));
            lag.push(value_row(Setting::ShowLagTimeColor, c));
            s.at(t("Records", "記録"));
            s.table(Group::Play, v);
            s.at(t("Timing Display", "ずれの表示"))
                .push(value_row(Setting::ShowLagHitCount, c));
        }
        Page::Cat(Cat::View) => {
            s.at(t("Scrolling", "流れ方"))
                .push(value_row(Setting::ScrollSpeed, c));
            s.at(t("Note Hiding", "音符を隠す"));
            s.table(Group::View, v);
        }
        Page::Cat(Cat::Pads) => {
            s.table(Group::Pads, v);
            // 特殊な音を叩いたときの音は、つないでいる音源ならアプリがパッドの音を消す
            if let Some(m) = &info.module {
                for r in s.at(settings::kind_sound_section()) {
                    r.desc = tf!(
                        "The sound when you hit this kind of note.\nDrum Module: your {m}'s own sound.\nChart: the app plays the chart's sound and mutes that pad on your {m} just around these notes, then turns it back.\nWith Hit Sounds ON, the chart's sound plays either way.",
                        "この音の音符を叩いたときの音です。\n電子ドラム: {m} の音のままです。\n譜面の音: アプリが譜面の音を鳴らし、{m} のそのパッドの音をこの音符の前後だけ消します（終わったら戻します）。\n「叩いた音」が ON なら、どちらでも譜面の音が鳴ります。"
                    );
                }
            }
        }
        Page::Cat(Cat::Timing) => {
            let r = s.at("");
            r.push(action(
                ItemId::Sync,
                t("Calibrate Timing", "遅れを合わせる"),
                t("Hit and Measure", "叩いて測る").to_owned(),
                t(
                    "Hit along with a click, then with a light on the screen, 16 times each. The game works out the input and visual offsets for you. Takes about a minute.\nDo it when you first set up, and again when you change your speakers, display or drums.",
                    "カチッという音と画面の光に合わせて 16 回ずつ叩くと、入力の補正と表示の補正のちょうどよい値が分かります（1 分ほど）。\n初めて遊ぶときと、スピーカー・モニター・電子ドラムを替えたときに。",
                )
                .to_owned(),
                None,
            ));
            r.push(value_row(Setting::InputAdjust, c));
            r.push(value_row(Setting::VisualAdjust, c));
            s.table(Group::Timing, v);
        }
        Page::Cat(Cat::Sound) => {
            // 音量ミキサーの行（全体のあとに、表の系統ごとの音量が続く）を先頭に
            s.at(t("Volume", "音量"))
                .push(value_row(Setting::MasterVolume, c));
            s.at(t("Playback", "鳴らす音"))
                .push(value_row(Setting::HitSound, c));
            // 叩いた音を鳴らすあいだ音源の音を消す（対応している音源をつないでいるときだけ、機種の名前で）
            if let Some(m) = &info.module {
                s.at(t("Playback", "鳴らす音")).push(module_mute_row(m, v));
            }
            s.table(Group::Sound, v);
            // ドラムの音のバランスの画面へ（「パートの大きさをそろえる」の上）
            let changed = c.drum_faders().iter().filter(|&&f| f != 100).count();
            s.at(t("Drum Mix", "ドラムの音のバランス")).insert(
                0,
                action(
                    ItemId::DrumMix,
                    t("Part Levels", "パートごとの大きさ"),
                    if changed == 0 {
                        t("As Is", "そのまま").to_owned()
                    } else {
                        tf!("{changed} Changed", "{changed} パートを変更")
                    },
                    t(
                        "Adjust how loud each part (BGM, hi-hat, snare…) plays, for every song. If a song is picked in song select, it plays while you adjust.\nTo change one song only, use Drum Mix in the quick settings (RD) in song select.",
                        "パート（BGM・ハイハット・スネア…）ごとの大きさを、全部の曲について整えます。選曲で曲を選んでいれば、その曲を流しながら整えられます。\n1 曲だけ変えるときは、選曲の簡易設定（RD）の「ドラムの音のバランス」から。",
                    )
                    .to_owned(),
                    None,
                ),
            );
            // 出力の小見出しの先頭に、音を出す機器（つないでいる機器で選択肢が変わるので表に無い）
            s.at(settings::OUTPUT_SECTION.get())
                .insert(0, audio_device_row(c, &crate::output::devices()));
        }
        Page::Mixer => s.at("").extend(volume_rows(c)),
        Page::SongSounds => {
            // この曲（難易度すべて）の扱いだけを変える。全部の曲の扱いと「曲を始める前に聞く」は設定の画面で
            let r = s.at("");
            let global = c.settings.kind_places();
            let places = info.song_places.unwrap_or(global);
            let base = info.song_base.unwrap_or(global);
            // 選べるのは、使う追加レーンの分だけ（設定の画面の行と同じ）
            let lanes = c.settings.extra_lane_count();
            let choices = sound_kinds::KindPlace::choices(lanes);
            let labels: Vec<&'static str> = choices
                .iter()
                .map(|p| settings::SOUND_KIND_CHOICES[p.index()].label.get())
                .collect();
            let index = |p: sound_kinds::KindPlace| {
                choices
                    .iter()
                    .position(|&c| c == p.within(lanes))
                    .unwrap_or(0)
            };
            // 説明は板の下の 2 行に収まるよう、設定の画面より短く（この曲のどこにいくつあるかも）
            for k in info.song_kinds {
                let at = sound_kinds::where_text(k);
                let desc = if lanes > 0 {
                    tf!(
                        "{at}. Play: hit them in their lane. Extra Lane: they get their own lane. Auto: they play by themselves and don't count.",
                        "{at}。叩く: 元のレーンで叩きます。追加レーン: 追加レーンに出します。自動: 音だけ鳴らし、判定に入れません。"
                    )
                } else {
                    tf!(
                        "{at}. Play: hit them in their lane. Auto: they play by themselves and don't count.",
                        "{at}。叩く: 元のレーンで叩きます。自動: 音だけ鳴らし、判定に入れません。"
                    )
                };
                r.push(choice(
                    ItemId::SongKind(k.kind),
                    sound_kinds::label(k.kind),
                    &labels,
                    index(places.get(k.kind)),
                    Some(index(base.get(k.kind))),
                    &desc,
                ));
            }
            // 聞かない設定なら、この曲だけ聞かない行は意味が無いので出さない
            if c.settings.flag(settings::ASK_SOUND_KINDS) {
                r.push(toggle(
                    ItemId::SongQuiet,
                    crate::kind_board::dont_ask_name(),
                    info.song_quiet,
                    false,
                    crate::kind_board::dont_ask_desc(),
                ));
            }
        }
        Page::Cat(Cat::Input) => {
            let assigned = PADS.iter().filter(|l| info.lanes.contains_key(l)).count();
            s.at("").push(page_row(
                ItemId::Lanes,
                t("Pad & Key Mapping", "パッドとキーの割り当て"),
                Page::Lanes,
                tf!("{assigned} / {} lanes", "{assigned} / {} レーン", PADS.len()),
                t("Choose the pad (MIDI note number) and keyboard key for each lane.\nAssign by Hitting sets up every lane in one go.", "レーンごとに、叩くパッド（MIDI のノート番号）とキーボードのキーを決めます。\n「順に叩いて割り当てる」で、全部のレーンをまとめて決められます。")
                    .to_owned(),
            ));
            let devices = s.at(t("MIDI Devices", "MIDI 機器"));
            for (i, d) in info.devices.iter().enumerate() {
                devices.push(Row {
                    beta: if device_beta(d) {
                        Beta::Value
                    } else {
                        Beta::None
                    },
                    ..page_row(
                        ItemId::Device(i),
                        &d.name,
                        Page::Device(i),
                        device_state(d),
                        tf!(
                            "{}\nSelect to open this device's settings (enabled, model, channel, minimum velocity).",
                            "{}\n決定でこの機器の設定（使うか、機種、チャンネル、最小ベロシティ）を開きます。",
                            device_desc(d)
                        ),
                    )
                });
            }
            devices.push(action(
                ItemId::ReconnectMidi,
                t("Rescan Devices", "機器を探し直す"),
                if info.devices.is_empty() {
                    t("None Found", "見つかりません").to_owned()
                } else {
                    count(info.devices.len(), "device", "devices", "台")
                },
                t("Searches for MIDI devices again and reopens them. Devices you plug in later are also found automatically while this screen is open.", "MIDI 機器を探し直して、開き直します。あとからつないだ機器も、この画面を開いていれば自動で見つかります。")
                    .to_owned(),
                None,
            ));
            s.table(Group::Input, v);
        }
        Page::Cat(Cat::Songs) => {
            let dirs = s.at(settings::SONG_FOLDERS.get());
            for (i, d) in c.song_dirs.iter().enumerate() {
                let name = folder_name(d);
                dirs.push(action(
                    ItemId::SongDir(i),
                    &tf!("Folder {}", "フォルダ {}", i + 1),
                    name.clone(),
                    tf!(
                        "{}\nSelect to remove it from the list (no files are deleted).",
                        "{}\n決定で一覧から外します（ファイルは消しません）。",
                        d.display()
                    ),
                    Some(tf!(
                        "Remove the song folder \"{name}\" from the list?\nThe files in it won't be deleted.",
                        "曲のフォルダ「{name}」を一覧から外しますか？\nフォルダの中のファイルは消しません。"
                    )),
                ));
            }
            dirs.push(action(
                ItemId::AddSongDir,
                t("Add Folder", "フォルダを追加"),
                String::new(),
                t("Adds a song folder where it is. Select to open a folder picker (use the mouse).\nA folder you drop onto the window is copied into the Add Songs To folder instead (a folder with more than 50 songs is added where it is).", "曲のフォルダを、今ある場所のまま追加します。決定するとフォルダを選ぶ画面が開きます（マウスで選びます）。\nウィンドウにドロップしたフォルダは、「曲の追加先」にコピーして追加します（50 曲より多いフォルダは、今ある場所のまま追加します）。")
                    .to_owned(),
                None,
            ));
            let dest = c.add_dest();
            dirs.push(action(
                ItemId::AddTo,
                t("Add Songs To", "曲の追加先"),
                folder_name(&dest),
                tf!(
                    "{}\nZip files and song folders you drop onto the window are copied here, then the song is selected. Select to switch to the next song folder.",
                    "{}\nウィンドウにドロップした zip ファイルや曲のフォルダを、ここにコピーして追加します。決定で次の曲のフォルダに変えます。",
                    dest.display()
                ),
                None,
            ));
            s.at(" ").push(action(
                ItemId::Rescan,
                t("Rescan Songs", "曲を再読み込み"),
                match info.scanning {
                    Some(p) => format!("{}…", count(p.songs, "song", "songs", "曲")),
                    None => count(info.song_count, "song", "songs", "曲"),
                },
                t(
                    "Scans the song folders again and rebuilds the song list.",
                    "曲のフォルダを読み込み直して、曲の一覧を作り直します。",
                )
                .to_owned(),
                None,
            ));
            s.at(t("Chart Editor", "譜面エディタ")).push(action(
                ItemId::OpenEditor,
                t("Open Chart Editor", "譜面エディタを開く"),
                t("Browser", "ブラウザ").to_owned(),
                tf!(
                    "Opens DTX Web Editor in your browser. It's a free editor for making and fixing charts while listening to the original song (Chrome or Edge recommended).\nIt can also sync song folders across PCs through Google Drive.\nRun Rescan Songs to see edited charts and new songs in the list.\n{}",
                    "DTX Web Editor をブラウザで開きます。原曲を聴きながら譜面を作ったり直したりできる、無料のエディタです（Chrome か Edge がおすすめ）。\nGoogle Drive で、複数の PC の曲のフォルダを同期することもできます。\n編集した譜面や追加した曲は、「曲を再読み込み」で一覧に出ます。\n{}",
                    crate::editor::URL
                ),
                None,
            ));
            s.table(Group::Songs, v);
        }
        Page::Cat(Cat::Practice) => {
            let r = s.at("");
            for d in [
                Drill::Style,
                Drill::Rule,
                Drill::StepLaps,
                Drill::Ladder,
                Drill::Speed,
                Drill::Target,
                Drill::Pitch,
                Drill::Metronome,
            ] {
                r.push(drill_row(d, c));
            }
            s.table(Group::Practice, v);
        }
        Page::Cat(Cat::App) => {
            s.at("").push(value_row(Setting::Language, c));
            s.at("").push(action(
                ItemId::PlayerName,
                player_name_label(),
                if c.player_name.is_empty() {
                    t("None", "なし").to_owned()
                } else {
                    c.player_name.clone()
                },
                t(
                    "Your name at the top of the left panel on the play and results screens. Leave it blank to show nothing.\nIt stays on this computer and is never sent anywhere.",
                    "演奏と結果の画面の、左のパネルのいちばん上に出す名前です。空にすると、何も出ません。\nこのパソコンの中だけで使い、どこにも送りません。",
                )
                .to_owned(),
                None,
            ));
            s.at("").push(value_row(Setting::Update, c));
            s.table(Group::App, v);
            s.at("").push(check_update_row(&info.update));
            s.at("").push(action(
                ItemId::WhatsNew,
                t("What's New", "変更点"),
                t("Read", "読む").to_owned(),
                t(
                    "What changed in this version and the ones before it.",
                    "今のバージョンと、これまでのバージョンで変わったところを読めます。",
                )
                .to_owned(),
                None,
            ));
            if let Some(rb) = info.rollback {
                s.at("").push(versions_row(rb));
            }
            let help = s.at(t("Help", "ヘルプ"));
            help.push(action(
                ItemId::Controls,
                t("Controls", "キーとパッドの一覧"),
                t("Show", "見る").to_owned(),
                t(
                    "Every key and drum pad you can use on each screen.",
                    "画面ごとに、使えるキーと電子ドラムのパッドを一覧で見られます。",
                )
                .to_owned(),
                None,
            ));
            help.push(action(
                ItemId::OpenHelp,
                t("How to Play", "使い方"),
                t("Browser", "ブラウザ").to_owned(),
                t(
                    "Setting up, practicing, and answers to common questions, with pictures.\nSelect to open the page in your browser.",
                    "始めかた、練習のしかた、よくある質問を、絵つきで説明したページです。\n決定で、ブラウザで開きます。",
                )
                .to_owned(),
                None,
            ));
            help.push(action(
                ItemId::Guide,
                t("Getting Started Guide", "はじめの案内"),
                t("Show Again", "もう一度見る").to_owned(),
                t(
                    "Goes through the first setup again: language, e-drums, songs, and timing.\nNothing changes unless you choose something new.",
                    "言語、電子ドラム、曲、遅れの合わせ方を、もう一度順に案内します。\n選び直さなければ、今の設定は変わりません。",
                )
                .to_owned(),
                None,
            ));
            let about = s.at(t("About", "このアプリについて"));
            about.push(action(
                ItemId::OpenCredits,
                t("Credits", "クレジット"),
                crate::credits::VOICE.to_owned(),
                tf!(
                    "An unofficial fan project. Thanks to the makers of DTXMania (FROM), DTXManiaNX (limyz, fisyher) and DTXManiaNX v2.0 (BocuD).\nVoice: {}\nMusic: made with Google Lyria 3\nSkin art and sounds, demo song: DTXManiaST (CC BY 4.0)\nDemo song drums: Big Rusty Drums by Karoryfer Samples (CC0)\nSelect to open the credits and rights in your browser.",
                    "非公式のファンメイド作品です。DTXMania（FROM）、DTXManiaNX（limyz・fisyher）、DTXManiaNX v2.0（BocuD）を作ってきた皆さんに感謝します。\n声: {}\n曲: Google の Lyria 3 で作成\nスキンの絵と音、デモ曲: DTXManiaST（CC BY 4.0）\nデモ曲のドラムの音: Karoryfer Samples の Big Rusty Drums（CC0）\n決定で、詳しい一覧をブラウザで開きます。",
                    crate::credits::VOICE
                ),
                None,
            ));
            about.push(action(
                ItemId::OpenPrivacy,
                t("Privacy Policy", "プライバシーポリシー"),
                t("Browser", "ブラウザ").to_owned(),
                t(
                    "What the app saves on your PC and what it sends over the internet.\nSelect to open the page in your browser.",
                    "アプリが PC に保存するものと、インターネットに送るものの説明です。\n決定で、ブラウザで開きます。",
                )
                .to_owned(),
                None,
            ));
            about.push(action(
                ItemId::Version,
                t("Version", "バージョン"),
                version::current().to_owned(),
                version_help(c.developer),
                None,
            ));
            if c.developer {
                let r = s.at(t("Developer", "開発者"));
                r.push(Row {
                    tone: Tone::Strong,
                    ..action(
                        ItemId::DevMenu,
                        t("Developer Menu", "開発者メニュー"),
                        String::new(),
                        t(
                            "Records MIDI, gathers the log and environment, and runs test tools. The result becomes a draft GitHub issue you can check and send from the browser.",
                            "MIDI の記録、ログや環境の情報の収集、テスト用のツールを使えます。結果は GitHub の issue の下書きになり、中身を確かめてからブラウザで送れます。",
                        )
                        .to_owned(),
                        None,
                    )
                });
                r.push(action(
                    ItemId::DevOff,
                    t("Turn Off Developer Mode", "開発者モードを OFF にする"),
                    String::new(),
                    t(
                        "Hides the developer menu. Select Version 7 times in a row to turn it on again.",
                        "開発者メニューを隠します。もう一度 ON にするには「バージョン」を 7 回続けて決定します。",
                    )
                    .to_owned(),
                    None,
                ));
            }
            let r = s.at(t("Import", "引き継ぎ"));
            r.push(page_row(
                ItemId::Import,
                t("Import from Other DTXMania", "他の DTXMania から引き継ぐ"),
                Page::Import,
                t("Pads & Settings", "パッド・設定").to_owned(),
                t("Reads the pad mapping (MIDI and keyboard), song folders, and judgment and chart settings you used in another DTXMania, such as DTXManiaNX.\nAfter reading, you choose what to bring over.", "DTXManiaNX など、ほかの DTXMania で使っていたパッドの割り当て（MIDI・キーボード）、曲のフォルダ、判定や譜面の見た目の設定を読み込みます。\n読んだあとで、引き継ぐものを選べます。")
                    .to_owned(),
            ));
            if let Some(when) = info.import.as_ref().and_then(|i| i.backup) {
                r.push(action(
                    ItemId::ImportUndo,
                    t("Undo Import", "引き継ぐ前に戻す"),
                    when.to_owned(),
                    t("Puts your settings back to how they were before the last import. Settings you changed after importing are put back too.\nThe earlier settings are kept in config.before-import.toml.", "最後に引き継ぐ前の設定に戻します。引き継いだあとに変えた設定も戻ります。\n引き継ぐ前の設定は config.before-import.toml に残してあります。")
                        .to_owned(),
                    Some(
                        t("Put your settings back to how they were before the import?\nChanges made after the import are undone too.", "引き継ぐ前の設定に戻しますか？\n引き継いだあとに変えた設定も戻ります。")
                            .to_owned(),
                    ),
                ));
            }
            let r = s.at(t("Records & Backups", "記録とバックアップ"));
            r.push(action(
                ItemId::ExportRecords,
                t("Export Records & Settings", "記録と設定を書き出す"),
                "ZIP".to_owned(),
                t("Saves your play records and settings as one ZIP file.\nUse it to move to another PC or to keep a copy yourself.", "遊んだ記録と設定を 1 つの ZIP ファイルに保存します。\n別の PC に移すときや、自分で取っておきたいときに。")
                    .to_owned(),
                None,
            ));
            r.push(action(
                ItemId::ImportRecords,
                t("Import Records & Settings", "記録と設定を読み込む"),
                String::new(),
                t("Loads a ZIP file saved with Export Records & Settings, then restarts the game.\nYour current records and settings are kept as a backup first.", "「記録と設定を書き出す」で保存した ZIP ファイルを読み込んで、ゲームを起動し直します。\n今の記録と設定は、先にバックアップに残します。")
                    .to_owned(),
                Some(
                    t("Replace your records and settings with the ones in a ZIP file and restart?\nYour current ones are kept as a backup.", "ZIP ファイルの記録と設定に置き換えて、起動し直しますか？\n今の記録と設定はバックアップに残します。")
                        .to_owned(),
                ),
            ));
            records_folder_rows(r);
            r.push(page_row(
                ItemId::Backups,
                t("Restore from Backup", "バックアップから戻す"),
                Page::Backups,
                match info.backups.first() {
                    Some(b) => tf!(
                        "{n} · Latest {}",
                        "{n} 個・最新 {}",
                        b.when,
                        n = info.backups.len()
                    ),
                    None => t("None Yet", "まだありません").to_owned(),
                },
                tf!(
                    "The game backs up your records and settings when you start it (once a day, and after each update) and keeps the newest {}.\nChoose one to go back to how things were then.",
                    "ゲームを起動したとき（1 日 1 回と、アップデートのあと）に、記録と設定をバックアップして、新しいほうから {} 個残しています。\n選ぶと、その時の記録と設定に戻せます。",
                    crate::backup::KEEP
                ),
            ));
            s.at(t("Reset", "初めに戻す")).push(action(
                ItemId::ResetSettings,
                t("Reset All Settings", "設定をすべて初めに戻す"),
                String::new(),
                t(
                    "Puts every setting back to how it was when you first installed the app. Your records, song folders, language, and pad and key mappings stay as they are.\nYour current settings are kept in config.before-reset.toml.",
                    "設定をすべて、入れたばかりの状態に戻します。記録、曲のフォルダ、言語、パッドとキーの割り当ては残ります。\n今の設定は config.before-reset.toml に残します。",
                )
                .to_owned(),
                Some(
                    t(
                        "Reset all settings?\nYour records, song folders, language and pad mappings are kept.",
                        "設定をすべて初めに戻しますか？\n記録、曲のフォルダ、言語、パッドの割り当ては残ります。",
                    )
                    .to_owned(),
                ),
            ));
        }
        Page::Import => import_sources(&mut s, info),
        Page::Backups => backup_rows(&mut s, info),
        Page::Versions => version_rows(&mut s, info),
        Page::ImportItems => import_items(&mut s, info),
        Page::Lanes => {
            s.at("").push(Row {
                tone: Tone::Strong,
                ..action(
                    ItemId::AssignAll,
                    t("Assign by Hitting", "順に叩いて割り当てる"),
                    String::new(),
                    t("Hit the pad for each lane as it comes up, from Left Cymbal to Left Pedal. The mapping goes to whichever device you hit.\nAfter 4 seconds without a hit, it skips to the next lane. Add the left bass drum from the list below.", "左シンバルから左ペダルまで、画面に出たレーンのパッドを順に叩いて割り当てます。叩いた機器に割り当てます。\n4 秒叩かないと、次のレーンへ進みます。左バスドラムは下の一覧から追加します。")
                        .to_owned(),
                    None,
                )
            });
            let lanes = s.at(t("Lanes", "レーン"));
            for lane in LANES {
                let sources = info.lanes.get(&lane).map_or(&[][..], Vec::as_slice);
                let mut desc: String = sources
                    .iter()
                    .map(|s| format!("{}: {}\n", s.source, s.inputs.join(", ")))
                    .collect();
                if lane == DrumLane::LBD {
                    desc.push_str(if sources.is_empty() {
                        t("Nothing is assigned, so the bass drum also hits left bass drum notes (the left pedal does if Pedal Grouping is BD-2). Only add one if you play it with a separate pad or key.\n", "割り当てが無いので、バスドラムで左バスドラムの音符も取れます（ペダルの叩き分けが BD-2 なら左ペダルで）。別のパッドやキーで踏むときだけ追加します。\n")
                    } else {
                        t("Whether the bass drum also hits left bass drum notes is set in Drums > Auto & Grouping > Pedal Grouping.\n", "左バスドラムの音符をバスドラムでも取るかは、「自動・叩き分け」の「ペダルの叩き分け」で決めます。\n")
                    });
                } else if sources.is_empty() {
                    desc.push_str(t("Nothing assigned.\n", "割り当てがありません。\n"));
                }
                desc.push_str(
                    t("Select, then hit a pad or press a key to add it. If it's already assigned to this lane, it's removed.", "決定してからパッドを叩くかキーを押すと追加します。このレーンに割り当て済みなら外します。"),
                );
                lanes.push(row(
                    ItemId::Lane(lane),
                    lane_label(lane),
                    lane_value(sources),
                    desc,
                    Ctl::Lane(Target::Lane(lane)),
                ));
            }
            // スプラッシュなど、ドラムのレーンに無い音を叩く追加のパッド
            let kinds = s.at(t("Special Sounds", "特殊な音"));
            let mut desc: String = info
                .all_kinds
                .iter()
                .map(|s| format!("{}: {}\n", s.source, s.inputs.join(", ")))
                .collect();
            desc.push_str(t(
                "For one extra pad that plays every special sound below. Select, then hit the pad to add it to all of them. If it's already on all of them, it's removed from all.\nThat pad hits only these sounds' notes, in any lane. To use a sound on a different pad, remove it from this pad in its own row.",
                "追加のパッド 1 枚で、下の特殊な音をすべて叩くときに。決定してからパッドを叩くと、すべての音に追加します。すべてに割り当て済みのパッドなら、すべてから外します。\nこのパッドは、特殊な音の音符だけを、どのレーンにあっても取ります。一部の音だけ別のパッドにするときは、その音の行で外します。",
            ));
            kinds.push(row(
                ItemId::AllKinds,
                t("All Special Sounds", "特殊な音すべて"),
                lane_value(&info.all_kinds),
                desc,
                Ctl::Lane(Target::Kinds(KindSet::ALL)),
            ));
            for kind in SoundKind::ALL {
                let sources = info.kinds.get(&kind).map_or(&[][..], Vec::as_slice);
                let mut desc: String = sources
                    .iter()
                    .map(|s| format!("{}: {}\n", s.source, s.inputs.join(", ")))
                    .collect();
                desc.push_str(if sources.is_empty() {
                    t("Nothing assigned. These notes can still be hit on the pad of the lane they're in.\n", "割り当てがありません。この音の音符は、置かれたレーンのパッドで取れます。\n")
                } else {
                    t("This pad hits only notes of this sound, in any lane. The pad of the note's lane works too.\n", "このパッドは、この音の音符だけを、どのレーンにあっても取ります。置かれたレーンのパッドでも取れます。\n")
                });
                desc.push_str(
                    t("For an extra pad, like a splash cymbal. Select, then hit the pad to add it. If it's already assigned to this sound, it's removed.\nOne pad can be added to several sounds, and to an extra lane too.", "スプラッシュ用のシンバルなど、追加のパッドに。決定してからパッドを叩くと追加します。この音に割り当て済みなら外します。\n1 つのパッドを、いくつもの音と追加レーンに一緒に割り当てられます。"),
                );
                kinds.push(row(
                    ItemId::Kind(kind),
                    crate::sound_kinds::label(kind),
                    lane_value(sources),
                    desc,
                    Ctl::Lane(Target::kind(kind)),
                ));
            }
            // 特殊な音の追加レーンを叩くパッド（どの音を取るかは、その曲で追加レーンに出している音で決まる）
            // 使う追加レーンの分だけ（設定の「追加レーン」が使わないなら出さない）
            let extras = s.at(t("Extra Lanes", "追加レーン"));
            let lanes = c.settings.extra_lane_count();
            for (i, sources) in info.extras.iter().enumerate().take(lanes) {
                let mut desc: String = sources
                    .iter()
                    .map(|s| format!("{}: {}\n", s.source, s.inputs.join(", ")))
                    .collect();
                desc.push_str(t(
                    "For an extra pad placed where this lane is. It hits whatever sounds the song shows in this lane. In songs without this lane, it hits special sounds in their own lanes.\nSelect, then hit the pad to add it. A pad on the special sounds above keeps them too. If it's already on this lane, it's removed.",
                    "追加レーンの位置に置いたパッドに。曲ごとにこのレーンに出している音を取ります。このレーンを出さない曲では、元のレーンにある特殊な音を取ります。\n決定してからパッドを叩くと追加します。上の特殊な音に割り当てたパッドも、そのまま両方に使えます。このレーンに割り当て済みなら外します。",
                ));
                let label = if i == 0 {
                    t("Extra Lane 1", "追加レーン 1")
                } else {
                    t("Extra Lane 2", "追加レーン 2")
                };
                extras.push(row(
                    ItemId::ExtraLane(i as u8),
                    label,
                    lane_value(sources),
                    desc,
                    Ctl::Lane(Target::Extra(i as u8)),
                ));
            }
            let changed = c.has_custom_assignments();
            s.at(" ").push(action(
                ItemId::ResetPads,
                t("Reset All Mappings", "割り当てをすべて既定に戻す"),
                String::new(),
                tf!(
                    "Clears every mapping you changed here and goes back to each device's model defaults and the keyboard defaults.{}",
                    "ここで変えた割り当てを全部消して、機器ごとの機種の割り当てとキーボードの既定に戻します。{}",
                    if changed { "" } else { t("\n(Nothing has been changed.)", "\n（まだ何も変えていません）") }
                ),
                Some(
                    t("Reset pad and key mapping to the defaults for all devices?\nMappings you changed here will be lost.", "パッドとキーの割り当てを、すべての機器で既定に戻しますか？\nここで変えた割り当ては消えます。")
                        .to_owned(),
                ),
            ));
        }
        Page::Device(i) => {
            let Some(d) = info.devices.get(i) else {
                return Vec::new();
            };
            let r = s.at("");
            r.push(row(
                ItemId::DeviceState(i),
                t("Status", "状態"),
                if d.disabled {
                    t("Disabled", "無効").to_owned()
                } else if d.open {
                    t("Connected", "接続中").to_owned()
                } else {
                    t("Can't Open", "開けません").to_owned()
                },
                format!("{}\n{}", d.name, device_summary(d)),
                Ctl::Info,
            ));
            r.push(toggle(
                ItemId::DeviceUse(i),
                t("Enabled", "この機器を使う"),
                !d.disabled,
                true,
                t("When OFF, the app won't open this device (for example, when another app needs it).", "OFF にすると、このアプリはこの機器を開きません（ほかのアプリで使うときなど）。"),
            ));
            r.push(Row {
                beta: if d.preset.beta() {
                    Beta::Value
                } else {
                    Beta::None
                },
                ..page_row(
                    ItemId::DeviceModel(i),
                    t("Model", "機種"),
                    Page::DeviceModel(i),
                    d.preset.label(),
                    t("The drum module or pad this device's mapping is based on (note numbers for rims, edges and the hi-hat too). It's chosen from the device name when you first connect it.\n\nModels marked BETA were mapped from the maker's official documents and haven't been tested on a real kit yet.", "この機器の割り当てのもとにする機種です（リムやエッジ、ハイハットのノート番号も）。はじめてつないだとき、機器の名前から選びます。\n\nBETA の印の機種は、メーカーの公式の資料から割り当てを作りましたが、実機ではまだ確かめていません。")
                        .to_owned(),
                )
            });
            if let Some(m) = d.preset.model() {
                let done = info.check.filter(|c| c.port == i && !c.running());
                r.push(action(
                    ItemId::CheckModel(i),
                    t("Check by Hitting", "叩いて確かめる"),
                    done.map_or_else(String::new, |c| {
                        let (ok, hit, _) = c.counts();
                        tf!("{ok} / {hit} OK", "{ok} / {hit} が表のとおり")
                    }),
                    tf!(
                        "Hit each part of the kit in turn and check that the notes match the {} table (pad, rim, edge, open and closed hi-hat…). Hitting doesn't change your mapping.\nIf you send the result, it helps us remove the BETA mark.",
                        "パッドの場所と叩き方（リム、エッジ、ハイハットの開け閉めなど）を 1 か所ずつ叩き、{} の表のとおりのノートが届くかを確かめます。叩いても割り当ては変わりません。\n結果を送ってもらえると、BETA の印を外す助けになります。",
                        m.label()
                    ),
                    None,
                ));
            }
            r.push(number(
                ItemId::DeviceChannel(i),
                t("Channel", "チャンネル"),
                i64::from(d.channel),
                (0, 16, 1),
                Some(0),
                Fmt::Channel,
                t(
                    "The MIDI channel to listen on. All accepts every channel.",
                    "受ける MIDI のチャンネルです。「すべて」ならどのチャンネルでも受けます。",
                )
                .to_owned(),
            ));
            r.push(number(
                ItemId::DeviceMinVelocity(i),
                t("Minimum Velocity", "最小ベロシティ"),
                i64::from(d.min_velocity),
                (0, 127, 1),
                Some(0),
                Fmt::OffZero,
                t("Ignores hits softer than this velocity. Filters out weak crosstalk from neighboring pads.", "これより弱い打撃（ベロシティ）を無視します。隣のパッドにつられて入る弱い信号（クロストーク）を防げます。").to_owned(),
            ));
            r.push(number(
                ItemId::DeviceRetrigger(i),
                t("Double Trigger Filter", "二度打ちを無視"),
                i64::from(d.retrigger_ms),
                (0, i64::from(crate::inputs::RETRIGGER_MAX_MS), 5),
                Some(0),
                Fmt::Unit(tr(" ms", " ms"), Some(tr("OFF", "OFF"))),
                t(
                    "Ignores a second hit on the same pad within this time. Use it if one hit sometimes counts twice. 10–20 ms is usually enough.",
                    "同じパッドにこの時間内にもう一度届いた打撃を無視します。1 回叩いたのに 2 回と数えられることがあるときに使います。ふつうは 10〜20 ms で足ります。",
                )
                .to_owned(),
            ));
            r.push(action(
                ItemId::DeviceReset(i),
                t("Reset to Model Defaults", "機種の割り当てに戻す"),
                if d.changes == 0 {
                    String::new()
                } else {
                    count(d.changes, "change", "changes", "件")
                },
                t("Clears the mapping changes for this device and goes back to its model's mapping.", "この機器で変えた割り当てを消して、機種の割り当てに戻します。").to_owned(),
                Some(tf!(
                    "Reset {} to its model's mapping?\nThe changes you made on this device ({}) will be lost.",
                    "{} の割り当てを機種の割り当てに戻しますか？\nこの機器で変えた割り当て（{} 件）は消えます。",
                    d.name, d.changes
                )),
            ));
        }
        Page::DeviceModel(i) => {
            if let Some(d) = info.devices.get(i) {
                model_rows(&mut s, i, d);
            }
        }
        Page::CheckResult(i) => {
            if let Some(c) = info.check.filter(|c| c.port == i && !c.running()) {
                check_rows(&mut s, c);
            }
        }
    }
    let mut out = s.rows();
    if let Some(t) = &info.timing
        && matches!(
            page,
            Page::Quick | Page::Pause | Page::Cat(Cat::Fav) | Page::Cat(Cat::Timing)
        )
    {
        add_timing_rows(&mut out, t, get(Setting::InputAdjust, c), page);
    }
    // この曲の組の一番下（補正の行の下）
    if page == Page::Quick
        && info.song
        && let Some(end) = song_rows_end(&out)
    {
        out.insert(end, song_folder_row());
    }
    out
}

/// 選んでいる曲のフォルダを開く行
fn song_folder_row() -> Row {
    action(
        ItemId::OpenSongFolder,
        t("Open Song Folder", "曲のフォルダを開く"),
        String::new(),
        t(
            "Shows this song's files in a file window, for when you want to check, move or delete them.",
            "この曲のファイルの入ったフォルダを開きます。中身を確かめたり、移したり消したりしたいときに使います。",
        )
        .to_owned(),
        None,
    )
}

/// 簡易設定の、この曲の組の終わり（全部の曲の見出しの前）
fn song_rows_end(rows: &[Row]) -> Option<usize> {
    rows.iter()
        .position(|r| matches!(r.ctl, Ctl::Heading) && r.name == all_songs_heading())
}

/// 基礎練習の一時停止の板。続ける・やり直す・基礎練習の画面へ・やめて結果へと、演奏中に変えられる設定。
/// 1 回は決まった長さで終わるので位置は飛ばさず、クリックが練習そのものなのでメトロノームの行は出さない
fn drill_pause(s: &mut Sections, c: &Config) {
    let v = &c.settings;
    let r = s.at("");
    let mut resume = action(
        ItemId::Resume,
        t("Resume", "続ける"),
        String::new(),
        t(
            "Unpause and keep going from where you stopped (Space works too).",
            "一時停止をやめて、止めたところから続けます（Space でも戻ります）。",
        )
        .to_owned(),
        None,
    );
    resume.tone = Tone::Strong;
    r.push(resume);
    r.push(action(
        ItemId::Retry,
        t("Restart Drill", "はじめからやり直す"),
        String::new(),
        t(
            "Starts this drill again from the count-in, at the same tempo (R on the keyboard).",
            "同じテンポで、カウントからやり直します（キーボードなら R）。",
        )
        .to_owned(),
        None,
    ));
    r.push(action(
        ItemId::Reselect,
        t("Drills Menu", "基礎練習の画面へ"),
        String::new(),
        t(
            "Stops and goes back to the drill list. The steps you finished stay in your records.",
            "やめて基礎練習の画面に戻ります。叩き終えた段は記録に残します。",
        )
        .to_owned(),
        None,
    ));
    let mut quit = action(
        ItemId::Quit,
        t("Quit Drill", "やめて結果へ"),
        String::new(),
        t(
            "Stop here and see the results for the steps so far (Esc on the keyboard).",
            "ここでやめて、ここまでの段の結果を見ます（キーボードなら Esc）。",
        )
        .to_owned(),
        None,
    );
    quit.tone = Tone::Danger;
    r.push(quit);
    let r = s.at(t("Change During Play", "演奏中に変えられる設定"));
    for x in [
        Setting::ScrollSpeed,
        Setting::InputAdjust,
        Setting::VisualAdjust,
        Setting::HitSound,
    ] {
        r.push(value_row(x, c));
    }
    r.push(mixer_row(c));
    r.push(value_row(Setting::ShowLagTime, c));
    for d in settings::ALL
        .iter()
        .filter(|d| d.in_play && d.key != settings::SKIP_MS && d.key != settings::METRONOME)
    {
        r.push(table_row(d, v));
    }
}

/// よく使う項目（設定の画面の「よく使う」と、選曲の簡易設定）
/// 他の DTXMania から引き継ぐ: どの DTXMania から
fn import_sources(s: &mut Sections, info: &ConfigInfo<'_>) {
    let Some(im) = &info.import else {
        return;
    };
    if let Some(e) = im.error {
        s.at("").push(Row {
            tone: Tone::Danger,
            ..row(
                ItemId::ImportNote,
                t("Couldn't Read", "読めませんでした"),
                String::new(),
                e.to_owned(),
                Ctl::Info,
            )
        });
    }
    let r = s.at(t("Found on This PC", "見つかった DTXMania"));
    for (i, src) in im.sources.iter().enumerate() {
        let saved = takeover::saved_at(src).unwrap_or_default();
        let file = src
            .found
            .config
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        r.push(action(
            ItemId::ImportSource(i),
            &src.title(),
            takeover::found_by(&src.found),
            tf!(
                "Folder: {}\nSettings: {} (saved {})\n\nSelect to read the settings and list what can be imported. Nothing changes yet.",
                "場所: {}\n設定: {}（{} に保存）\n\n決定で設定を読み、引き継げる項目を並べます。まだ何も変えません。",
                src.found.root.display(),
                file,
                saved
            ),
            None,
        ));
    }
    if im.searching {
        r.push(row(
            ItemId::ImportNote,
            t("Searching…", "探しています…"),
            String::new(),
            t(
                "Looking for DTXMania shortcuts on the desktop and in the Start menu, and for DTXMania folders on the desktop and in Documents and Downloads.",
                "デスクトップとスタートメニューの DTXMania のショートカットと、デスクトップ・ドキュメント・ダウンロードの DTXMania のフォルダを探しています。",
            )
            .to_owned(),
            Ctl::Info,
        ));
    } else if im.sources.is_empty() {
        r.push(row(
            ItemId::ImportNote,
            t("None Found", "見つかりませんでした"),
            String::new(),
            t(
                "No DTXMania was found in the usual places (shortcuts on the desktop and in the Start menu, folders on the desktop and in Documents and Downloads).\nChoose its shortcut, exe, or folder below.",
                "よくある場所（デスクトップとスタートメニューのショートカット、デスクトップ・ドキュメント・ダウンロードのフォルダ）には見つかりませんでした。\n下から、ショートカットか exe かフォルダを選んでください。",
            )
            .to_owned(),
            Ctl::Info,
        ));
    }
    let r = s.at(t("Choose Yourself", "自分で選ぶ"));
    r.push(action(
        ItemId::ImportPickFile,
        t("Choose a Shortcut or exe", "ショートカットか exe を選ぶ"),
        ".lnk / .exe / Config.ini".to_owned(),
        t(
            "Opens a file picker (use the mouse). Choose a DTXMania shortcut (.lnk), its exe, or its settings file (Config.ini or Config.xml).\nYou can also drag a shortcut or folder onto this screen, including a desktop icon.",
            "ファイルを選ぶ画面を開きます（マウスで操作します）。DTXMania のショートカット（.lnk）、exe、設定のファイル（Config.ini か Config.xml）を選びます。\nショートカットやフォルダをこの画面にドラッグしても読めます。デスクトップのアイコンをそのまま持ってきても読めます。",
        )
        .to_owned(),
        None,
    ));
    r.push(action(
        ItemId::ImportPickFolder,
        t("Choose a Folder", "フォルダを選ぶ"),
        t("DTXMania Folder", "DTXMania のフォルダ").to_owned(),
        t(
            "Opens a folder picker (use the mouse). Choose the folder with the DTXMania exe. If you choose a folder that holds several games, the DTXMania inside is found.",
            "フォルダを選ぶ画面を開きます（マウスで操作します）。DTXMania の exe があるフォルダを選びます。ゲームをまとめたフォルダを選んでも、中の DTXMania を探します。",
        )
        .to_owned(),
        None,
    ));
    if !im.searching {
        r.push(action(
            ItemId::ImportSearch,
            t("Search Again", "もう一度探す"),
            String::new(),
            t(
                "Searches the usual places for DTXMania again.",
                "よくある場所の DTXMania を探し直します。",
            )
            .to_owned(),
            None,
        ));
    }
}

/// 他の DTXMania から引き継ぐ: 引き継ぐ項目を選ぶ
fn import_items(s: &mut Sections, info: &ConfigInfo<'_>) {
    let Some(plan) = info.import.as_ref().and_then(|i| i.plan) else {
        return;
    };
    let n = plan.selected();
    s.at("").push(Row {
        tone: Tone::Strong,
        ..action(
            ItemId::ImportApply,
            &tf!("Import {n} Selected", "選んだ {n} 項目を引き継ぐ"),
            tf!("{n} / {}", "{n} / {}", plan.total()),
            tf!(
                "Imports the {n} checked items. Your current settings are saved first, so you can put them back with Undo Import in General.",
                "チェックした {n} 項目を引き継ぎます。今の設定は先に保存するので、「全般」の「引き継ぐ前に戻す」で戻せます。"
            ),
            None,
        )
    });
    let target_labels: Vec<Cow<'static, str>> = plan
        .targets
        .iter()
        .map(|t| Cow::Owned(t.label.clone()))
        .collect();
    for part in Part::ALL {
        let r = s.at(part.label());
        if part == Part::Pads {
            for (i, m) in plan.midi.iter().enumerate() {
                r.push(row(
                    ItemId::ImportMidi(i),
                    &tf!("MIDI Device {}", "{} 台目の MIDI 機器", m.device + 1),
                    count(m.notes.len(), "note", "notes", "ノート"),
                    tf!(
                        "The mapping {} used for its MIDI device {}. DTXMania doesn't keep device names; the number is the device's place in Windows' list.\nChoose the device that receives it in the next row. Notes in that device's model mapping that aren't listed here (rims, edges, and so on) are kept.",
                        "{} が {} 台目の MIDI 機器に使っていた割り当てです。DTXMania には機器の名前が残らず、Windows の並びの何番目かだけが分かります。\n割り当てる機器は次の行で選びます。その機器の機種の割り当てにあって、ここに無いノート（リムやエッジなど）は残します。",
                        plan.product,
                        m.device + 1
                    ),
                    Ctl::Check { on: m.on },
                ));
                if m.on {
                    let at = m.target.min(target_labels.len().saturating_sub(1));
                    r.push(row(
                        ItemId::ImportMidiTarget(i),
                        t("　→ Send To", "　→ 割り当てる機器"),
                        target_labels.get(at).map(|l| l.to_string()).unwrap_or_default(),
                        t(
                            "The device that receives this mapping. Devices are in the same order as Windows lists them, so the same-numbered device is chosen at first.\nNext Device You Connect applies it to a device you connect later.",
                            "この割り当てを使う機器です。機器は Windows と同じ並びなので、はじめは同じ番目の機器を選んでいます。\n「これからつなぐ機器」は、あとでつないだ機器に使います。",
                        )
                        .to_owned(),
                        Ctl::Choice {
                            labels: target_labels.clone(),
                            at,
                            default: None,
                        },
                    ));
                }
            }
        }
        for (i, it) in plan
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.part == part)
        {
            let value = if it.same {
                tf!("{} (no change)", "{} のまま", it.now)
            } else if part == Part::Songs {
                it.to.clone()
            } else {
                format!("{} → {}", it.now, it.to)
            };
            let mut desc = tf!(
                "Now: {}\n{}: {}",
                "今: {}\n{} の値: {}",
                it.now,
                plan.product,
                it.raw
            );
            if let Some(note) = &it.note {
                desc.push('\n');
                desc.push_str(note);
            }
            if it.same {
                desc.push('\n');
                desc.push_str(t(
                    "(Same as now, so it's unchecked.)",
                    "（今と同じなので、選んでいません）",
                ));
            } else if it.untouched {
                desc.push('\n');
                desc.push_str(t(
                    "(Still the default in that app, so it's unchecked at first.)",
                    "（前のアプリでも既定のままなので、はじめは選んでいません）",
                ));
            }
            desc.push_str("\n\n");
            desc.push_str(&it.desc);
            r.push(row(
                ItemId::ImportItem(i),
                &it.name,
                value,
                desc,
                Ctl::Check { on: it.on },
            ));
        }
    }
    let r = s.at(t("Can't Be Imported", "引き継げないもの"));
    for (i, x) in plan.rejected.iter().enumerate() {
        r.push(row(
            ItemId::ImportRejected(i),
            &x.name,
            x.reason.clone(),
            x.detail.clone(),
            Ctl::Info,
        ));
    }
}

/// 一時停止の「演奏をやめる」「練習をやめる」の行
fn quit_row(practice: bool, through: bool) -> Row {
    let mut quit = action(
        ItemId::Quit,
        if practice || through {
            t("Quit Practice", "練習をやめる")
        } else {
            t("Quit Song", "演奏をやめる")
        },
        String::new(),
        if practice {
            t(
                "Stop practicing and go to the results (Esc on the keyboard).",
                "練習をやめて、結果の画面へ（キーボードなら Esc）。",
            )
        } else if through {
            t(
                "Stop practicing and go back to song select. An unfinished play isn't saved (Esc on the keyboard).",
                "練習をやめて選曲に戻ります。途中までの演奏は記録に残しません（キーボードなら Esc）。",
            )
        } else {
            t(
                "Stop playing and go back to song select. An unfinished play isn't saved (Esc on the keyboard).",
                "演奏をやめて選曲に戻ります。途中までの演奏は記録に残しません（キーボードなら Esc）。",
            )
        }
        .to_owned(),
        None,
    );
    quit.tone = Tone::Danger;
    quit
}

/// 練習の「曲を通して」のメトロノーム（この演奏で鳴らしているか）。区間の練習のメトロノームとは別に覚える
fn through_metronome_row(on: bool) -> Row {
    let default = crate::practice::ThroughPrefs::default().metronome;
    choice(
        ItemId::ThroughMetronome,
        t("Metronome", "メトロノーム"),
        &["ON", "OFF"],
        usize::from(!on),
        Some(usize::from(!default)),
        t(
            "ON: plays a click on every beat (higher on the first beat of each measure).\nOnly for Full Song in the practice menu. To change how loud it is, use Metronome under Volume.",
            "ON: 拍ごとにクリックを鳴らします（小節の頭は高い音）。\n練習メニューの「曲を通して」だけの設定です。大きさは「音量」の「メトロノーム」で変えられます。",
        ),
    )
}

fn favorites(c: &Config) -> Vec<Row> {
    let mut r: Vec<Row> = [
        Setting::ScrollSpeed,
        Setting::InputAdjust,
        Setting::HitSound,
    ]
    .into_iter()
    .map(|x| value_row(x, c))
    .collect();
    r.push(mixer_row(c));
    r.push(table_row(settings::def(settings::METRONOME), &c.settings));
    r.extend([Setting::ShowLagTime, Setting::StageFailed].map(|x| value_row(x, c)));
    r.push(table_row(settings::def(settings::AUTO_ALL), &c.settings));
    r.push(table_row(settings::def(settings::HID_SUD), &c.settings));
    r
}

/// 分と秒（1:05）
fn clock(s: i64) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

/// 一時停止の、曲の位置の行（◀▶ で `skip_ms` ずつ飛ぶ）
fn seek_row(p: PlayPos, skip_ms: i64) -> Row {
    let at = (p.at_ms.max(0.0) / 1000.0) as i64;
    let end = (p.end_ms.max(0.0) / 1000.0).ceil() as i64;
    let step = (skip_ms / 1000).max(1);
    row(
        ItemId::Seek,
        t("Position", "曲の位置"),
        format!("{} / {}", clock(at), clock(end)),
        tf!(
            "◀▶ rewinds or skips ahead {step} s at a time (set in Gameplay > Skip Length).\nPlays with skips aren't recorded.",
            "◀▶ で {step} 秒ずつ巻き戻し・早送りします（幅は「ゲームプレイ」の「早送り・巻き戻しの幅」）。\n早送りや巻き戻しをしたプレイは記録に残しません。"
        ),
        Ctl::Number {
            at,
            min: 0,
            max: end,
            step,
            default: None,
            fmt: Fmt::Clock,
        },
    )
}

/// バックアップの一覧（新しい順）
fn backup_rows(s: &mut Sections, info: &ConfigInfo<'_>) {
    let r = s.at("");
    for (i, b) in info.backups.iter().enumerate() {
        r.push(action(
            ItemId::RestoreBackup(i),
            &b.when,
            format!("v{}", b.version),
            tf!(
                "Records and settings as of {} (version {}).\nSelect to go back to them. The game restarts, and what you have now is kept as a backup first.",
                "{}（バージョン {}）の時点の記録と設定です。\n決定でこの時に戻します。ゲームを起動し直し、今の記録と設定は先にバックアップに残します。",
                b.when,
                b.version
            ),
            Some(tf!(
                "Go back to your records and settings as of {} and restart?\nWhat you have now is kept as a backup.",
                "{} の記録と設定に戻して、起動し直しますか？\n今の記録と設定はバックアップに残します。",
                b.when
            )),
        ));
    }
    if info.backups.is_empty() {
        r.push(action(
            ItemId::Backups,
            t("No Backups Yet", "バックアップはまだありません"),
            String::new(),
            t(
                "A backup is made the next time you start the game.",
                "次にゲームを起動したときに作ります。",
            )
            .to_owned(),
            None,
        ));
    }
}

/// 「記録の置き場所」の行（変えていれば「既定の場所に戻す」も）
fn records_folder_rows(r: &mut Vec<Row>) {
    let dir = crate::app_dirs::data().unwrap_or_default();
    let chosen = crate::app_dirs::data_is_chosen();
    // 一覧には短く（フォルダの名前 2 つ分）
    let short = if chosen {
        let parts: Vec<_> = dir
            .components()
            .rev()
            .take(2)
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        parts
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(std::path::MAIN_SEPARATOR_STR)
    } else {
        t("Default", "既定の場所").to_owned()
    };
    r.push(action(
        ItemId::RecordsFolder,
        t("Records Location", "記録の置き場所"),
        short,
        tf!(
            "The folder for your play records and backups. Choose a folder (OneDrive, another drive…) to move them there; the game restarts.\nIn a OneDrive folder your records survive even if this PC breaks. Don't play on two PCs with the same folder at the same time.\nNow: {}",
            "遊んだ記録とバックアップを置くフォルダです。決定でフォルダ（OneDrive や別のドライブなど）を選ぶと、記録をそこへ移して起動し直します。\nOneDrive のフォルダにしておくと、PC が壊れても記録が残ります。同じフォルダを 2 台の PC で同時に使わないでください。\n今の場所: {}",
            dir.display()
        ),
        None,
    ));
    if chosen {
        r.push(action(
            ItemId::RecordsFolderDefault,
            t("Move Records Back to Default", "記録を既定の場所に戻す"),
            String::new(),
            tf!(
                "Moves your play records and backups back to the default folder, then restarts the game.\nDefault: {}",
                "遊んだ記録とバックアップを既定のフォルダに戻して、起動し直します。\n既定の場所: {}",
                crate::app_dirs::default_data().unwrap_or_default().display()
            ),
            Some(
                t(
                    "Move your records back to the default folder and restart?",
                    "記録を既定の場所に戻して、起動し直しますか？",
                )
                .to_owned(),
            ),
        ));
    }
}

/// 全般の「前のバージョンに戻す」の行（開くと一覧を読む）
fn versions_row(rb: &crate::rollback::Rollback) -> Row {
    use crate::rollback::State;
    let value = match rb.state() {
        State::Downloading { version, percent } => {
            tf!("{version} · {percent}%", "{version}・{percent}%")
        }
        State::Ready(version) => version.clone(),
        _ => String::new(),
    };
    page_row(
        ItemId::Versions,
        t("Roll Back to an Earlier Version", "前のバージョンに戻す"),
        Page::Versions,
        value,
        tf!(
            "If a new version doesn't work well for you, you can go back to an earlier one (from {} on).\nYour records and settings stay as they are.",
            "新しいバージョンで困ったときに、前のバージョンに戻せます（{} から）。\n記録と設定はそのまま使えます。",
            crate::rollback::OLDEST
        ),
    )
}

/// 前のバージョンに戻す一覧（新しい順。今のバージョンは選べない）
fn version_rows(s: &mut Sections, info: &ConfigInfo<'_>) {
    use crate::rollback::State;
    let r = s.at("");
    let Some(rb) = info.rollback else {
        return;
    };
    match rb.state() {
        State::Idle | State::Loading => {
            r.push(row(
                ItemId::VersionsReload,
                t("Loading…", "読み込み中…"),
                String::new(),
                t(
                    "Getting the list of versions from GitHub.",
                    "GitHub からバージョンの一覧を読んでいます。",
                )
                .to_owned(),
                Ctl::Info,
            ));
            return;
        }
        State::Failed => {
            r.push(action(
                ItemId::VersionsReload,
                t("Try Again", "もう一度読み込む"),
                t("Couldn't Load", "読み込めませんでした").to_owned(),
                t(
                    "Couldn't get the list of versions from GitHub. Check your internet connection, then select to try again.",
                    "GitHub からバージョンの一覧を読み込めませんでした。インターネットにつながっているか確かめてから、決定でもう一度読み込みます。",
                )
                .to_owned(),
                None,
            ));
            return;
        }
        State::Listed | State::Downloading { .. } | State::DownloadFailed(_) | State::Ready(_) => {}
    }
    let now = crate::version::CURRENT;
    let chosen = crate::app_dirs::data_is_chosen();
    for (i, c) in rb.choices().iter().enumerate() {
        // どれもベータなので、BETA の印は付けない
        let v = c.version.as_str();
        let size = crate::rollback::size_label(c.size);
        if !c.current && crate::rollback::loses_records_folder(v, chosen) {
            r.push(row(
                ItemId::Rollback(i),
                v,
                t("Unavailable", "戻せません").to_owned(),
                tf!(
                    "Your records are in a folder you chose, and {v} can't read records from there.\nTo go back to {v}, first use Move Records Back to Default.",
                    "記録の置き場所を変えているため、{v} には戻せません（{v} は変えた場所の記録を読めません）。\n戻すときは、先に「記録を既定の場所に戻す」をしてください。"
                ),
                Ctl::Info,
            ));
            continue;
        }
        if c.current {
            r.push(row(
                ItemId::Rollback(i),
                v,
                t("Current Version", "今のバージョン").to_owned(),
                tf!(
                    "{v} is the version you're using now.",
                    "{v} は今使っているバージョンです。"
                ),
                Ctl::Info,
            ));
            continue;
        }
        let value = match rb.state() {
            State::Downloading { version, percent } if *version == c.version => {
                tf!("Downloading {percent}%", "ダウンロード中 {percent}%")
            }
            State::DownloadFailed(version) if *version == c.version => {
                t("Download Failed", "ダウンロードに失敗しました").to_owned()
            }
            _ => size,
        };
        let newer =
            crate::update::numbers(&c.version) > crate::update::numbers(crate::version::CURRENT);
        let desc = if newer {
            tf!(
                "When the download ({}) is done, the game closes and starts {v}.\nYour records and settings stay as they are.",
                "ダウンロード（{}）が終わると、いったん終了して {v} で起動し直します。\n記録と設定はそのまま使えます。",
                crate::rollback::size_label(c.size)
            )
        } else {
            let mut d = tf!(
                "When the download ({}) is done, the game closes and starts {v}.\nYour records and settings stay as they are (a backup is made first).\nYou'll still be told about new versions, and you decide when to update, as usual.",
                "ダウンロード（{}）が終わると、いったん終了して {v} で起動し直します。\n記録と設定はそのまま使えます（先にバックアップを取ります）。\n戻したあとも新しいバージョンのお知らせは出ます。入れるかどうかは、いつもどおり自分で決められます。",
                crate::rollback::size_label(c.size)
            );
            let lost = crate::rollback::settings_lost(v);
            if !lost.is_empty() {
                let names = lost.join(t(", ", "・"));
                d.push_str("\n\n");
                d.push_str(&tf!(
                    "{v} doesn't have {names}. If you change settings in {v}, those settings are reset.",
                    "{v} には「{names}」がありません。{v} で設定を変えると、その設定は初めの値に戻ります。"
                ));
            }
            d
        };
        r.push(action(
            ItemId::Rollback(i),
            v,
            value,
            desc,
            Some(tf!(
                "Download {v} and switch from {now}?\nThe game restarts when the download is done.",
                "{v} をダウンロードして、{now} から切り替えますか？\nダウンロードが終わると起動し直します。"
            )),
        ));
    }
    if !rb.choices().iter().any(|c| !c.current) {
        r.push(row(
            ItemId::VersionsReload,
            t("No Earlier Versions", "戻せるバージョンはありません"),
            String::new(),
            tf!(
                "You can go back to versions from v{} on, from the latest 10 releases.",
                "最近の 10 個のリリースのうち、{} からのバージョンに戻せます。",
                crate::rollback::OLDEST
            ),
            Ctl::Info,
        ));
    }
}

/// 一覧の題
fn page_title(page: Page, info: &ConfigInfo<'_>) -> String {
    match page {
        Page::Cat(c) => c.name().to_owned(),
        Page::Quick => t("Quick Settings", "簡易設定").to_owned(),
        Page::Pause => t("Paused", "一時停止").to_owned(),
        Page::Mixer => t("Volume", "音量").to_owned(),
        Page::SongSounds => t("This Song's Special Sounds", "この曲の特殊な音").to_owned(),
        Page::Import => t("Import from Other DTXMania", "他の DTXMania から引き継ぐ").to_owned(),
        Page::ImportItems => match info.import.as_ref().and_then(|i| i.plan) {
            Some(p) => tf!("From {}", "{} から", p.title),
            None => t("Import from Other DTXMania", "他の DTXMania から引き継ぐ").to_owned(),
        },
        Page::Lanes => t("Pad & Key Mapping", "パッドとキーの割り当て").to_owned(),
        Page::Device(i) => info.devices.get(i).map_or_else(
            || t("MIDI Devices", "MIDI 機器").to_owned(),
            |d| d.name.clone(),
        ),
        Page::DeviceModel(i) => match info.devices.get(i) {
            Some(d) => tf!("Model for {}", "{} の機種", d.name),
            None => t("Model", "機種").to_owned(),
        },
        Page::CheckResult(_) => t("Check Result", "確かめた結果").to_owned(),
        Page::Backups => t("Restore from Backup", "バックアップから戻す").to_owned(),
        Page::Versions => t("Roll Back to an Earlier Version", "前のバージョンに戻す").to_owned(),
    }
}

/// 操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigInput {
    Up,
    Down,
    Left,
    Right,
    Decide,
    Cancel,
}

/// 画面から App に頼むこと
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConfigAction {
    /// 値を決める（ON / OFF は 1 と 0、選択肢は何番目か、数はそのまま）
    Set(ItemId, i64),
    /// 動かす（曲のフォルダを足す・外す、探し直す、割り当てを戻す）
    Run(ItemId),
    /// 打った名前（[`ConfigView::take_name`]）に決める
    Name,
    /// MIDI のポート（何番目か）のノートを、レーンか特殊な音に足す。もう割り当ててあれば外す
    TogglePad(Target, usize, u8),
    /// キーボードのキーを、レーンに足す。もう割り当ててあれば外す
    ToggleKey(DrumLane, KeyCode),
    /// MIDI のポートのノートをレーンに割り当てる（順に叩いて割り当てるとき）
    AssignPad(DrumLane, usize, u8),
    /// キーをレーンに割り当てる（順に叩いて割り当てるとき）
    AssignKey(DrumLane, KeyCode),
    /// レーンか特殊な音の割り当てを、すべての機器とキーボードから外す（待っているあいだの Delete）
    ClearLane(Target),
    /// 設定の画面を出る（App がシャッターを閉じてから移る）
    Leave,
}

/// 操作の結果（鳴らす音と、App に頼むこと）
#[derive(Debug, Default, PartialEq)]
pub struct Response {
    pub se: Option<Se>,
    pub action: Option<ConfigAction>,
}

impl Response {
    fn se(se: Se) -> Self {
        Self {
            se: Some(se),
            action: None,
        }
    }

    fn action(se: Se, action: ConfigAction) -> Self {
        Self {
            se: Some(se),
            action: Some(action),
        }
    }
}

/// 決定で開いた、選択肢か数を選ぶ窓
#[derive(Debug, Clone, Copy, PartialEq)]
struct Picker {
    id: ItemId,
    /// 開いたときの値（戻るなら戻す）
    original: i64,
}

/// 取り消せない操作の確かめ
#[derive(Debug, Clone, PartialEq)]
struct Confirm {
    id: ItemId,
    text: String,
    yes: bool,
}

/// 順に叩いて割り当てているところ
#[derive(Debug, Clone, PartialEq)]
struct Flow {
    /// 今のレーン（[`PADS`] の何番目か）
    at: usize,
    /// 今のレーンを待ち始めた時刻
    since: Instant,
    /// この時刻までの打撃は受けない
    guard: Instant,
    /// レーンごとに割り当てたもの
    got: Vec<Option<String>>,
}

/// 開いている一覧と、その中で選んでいる行
#[derive(Debug, Clone, Copy, PartialEq)]
struct Level {
    page: Page,
    cursor: usize,
}

pub struct ConfigView {
    /// 左の列の何番目か
    cat: usize,
    /// 真ん中の一覧を操作している（でなければ左の列）
    focus_list: bool,
    /// 開いている一覧（先頭は分類の一覧）
    stack: Vec<Level>,
    picker: Option<Picker>,
    confirm: Option<Confirm>,
    /// 決定してから叩くのを待っているレーンと、待ち始めた時刻
    wait: Option<(Target, Instant)>,
    flow: Option<Flow>,
    /// プレイヤー名を打っている欄
    name: Option<TextField>,
    /// その欄と、カーソルを描いた場所（日本語入力の候補を出す所）
    name_at: Option<(Rect, Rect)>,
    toast: Option<(String, Instant)>,
    entered: Instant,
    /// 出ると決めた（あとは操作を受け付けない）
    leaving: bool,
    /// 選曲や一時停止に重ねる板（左の列が無く、一番上で戻ると閉じる）
    panel: bool,
    /// 開いた一覧だけを使う（初めての案内から開いたとき。その一覧で戻ると、画面を出る）
    single: bool,
    /// カーソルのある項目（一覧を描いたか、操作したときのもの）
    focused: Option<ItemId>,
    /// カーソルのある項目は、中の一覧を開く行（◀▶ で変える値が無い）
    opens: bool,
    /// マウスで最後に押した行（一覧の何行目か、その項目、押した時刻）
    pressed: Option<(usize, Option<ItemId>, Instant)>,
}

impl Default for ConfigView {
    fn default() -> Self {
        Self::new()
    }
}

impl ConfigView {
    pub fn new() -> Self {
        Self {
            cat: 0,
            focus_list: false,
            stack: vec![Level {
                page: Page::Cat(CATS[0]),
                cursor: 0,
            }],
            picker: None,
            confirm: None,
            wait: None,
            flow: None,
            name: None,
            name_at: None,
            toast: None,
            entered: Instant::now(),
            leaving: false,
            panel: false,
            single: false,
            focused: None,
            opens: false,
            pressed: None,
        }
    }

    /// 選曲の簡易設定や、演奏中の一時停止の板（[`Page::Quick`] か [`Page::Pause`]）。
    /// 初めての案内では、機種の一覧（[`Page::DeviceModel`]。今の機種を選んでおく）
    pub fn panel(page: Page) -> Self {
        let cursor = match page {
            Page::DeviceModel(_) => FRESH,
            _ => 0,
        };
        Self {
            focus_list: true,
            stack: vec![Level { page, cursor }],
            panel: true,
            ..Self::new()
        }
    }

    /// パッドを順に叩いて割り当てるだけの板（初めての案内から）
    pub fn assign_panel() -> Self {
        let mut v = Self::panel(Page::Lanes);
        v.start_flow();
        v
    }

    /// 初めての案内から開く、`page` だけの画面（一覧の `cursor` 行目から開いた形で、戻ると画面を出る）
    pub fn single(cat: Cat, cursor: usize, page: Page) -> Self {
        Self {
            single: true,
            ..Self::starting_at(cat, cursor, page)
        }
    }

    /// 下に出している短い知らせを取り出す（板を閉じて、下の画面で出すとき）
    pub fn take_toast(&mut self) -> Option<String> {
        self.toast.take().map(|(text, _)| text)
    }

    /// パッドを順に叩いて割り当て始める
    fn start_flow(&mut self) {
        let now = Instant::now();
        self.flow = Some(Flow {
            at: 0,
            since: now,
            guard: now + FLOW_GUARD,
            got: vec![None; PADS.len()],
        });
    }

    /// 一番上の一覧にいて、選択肢・確認・割り当ての待ちを開いていない（板なら、戻ると閉じるところ）
    pub fn at_top(&self) -> bool {
        self.stack.len() == 1
            && self.picker.is_none()
            && self.confirm.is_none()
            && self.wait.is_none()
            && self.flow.is_none()
    }

    /// カーソルのある項目（選ぶ窓を開いていれば、その項目）
    pub fn focused(&self) -> Option<ItemId> {
        self.picker.map(|p| p.id).or(self.focused)
    }

    /// 真ん中に出している一覧
    pub fn page(&self) -> Page {
        self.level().page
    }

    /// App が一覧を開く（他の DTXMania の設定を読んだら、項目の一覧へ）
    pub fn open_page(&mut self, page: Page) {
        self.picker = None;
        self.confirm = None;
        self.focus_list = true;
        // 同じ一覧を重ねない（読み直したとき）
        if let Some(i) = self.stack.iter().position(|l| l.page == page) {
            self.stack.truncate(i);
        }
        self.stack.push(Level { page, cursor: 0 });
    }

    /// 開いた一覧を閉じて、分類の一覧の `cursor` 行目に戻る（引き継いだあと）
    pub fn back_to_category(&mut self, cursor: usize) {
        self.picker = None;
        self.confirm = None;
        self.stack.truncate(1);
        *self.cursor_mut() = cursor;
    }

    /// 分類 `cat` の一覧の `cursor` 行目から始め、`page` を開いた画面（開発者メニューから戻ったとき）
    pub fn starting_at(cat: Cat, cursor: usize, page: Page) -> Self {
        let mut v = Self::new();
        v.cat = CATS.iter().position(|&c| c == cat).unwrap_or(0);
        v.focus_list = true;
        v.stack = vec![
            Level {
                page: Page::Cat(cat),
                cursor,
            },
            Level { page, cursor: 0 },
        ];
        v
    }

    fn level(&self) -> Level {
        self.stack.last().copied().unwrap_or(Level {
            page: Page::Cat(CATS[self.cat]),
            cursor: 0,
        })
    }

    fn cursor_mut(&mut self) -> &mut usize {
        &mut self.stack.last_mut().expect("the category level").cursor
    }

    /// 今いる段（左の列、一覧、その中の一覧、選択肢や確かめ）。変わった直後は、決定や戻るを少し止める
    pub fn depth(&self) -> u32 {
        let open = [
            self.focus_list,
            self.picker.is_some(),
            self.confirm.is_some(),
            self.name.is_some(),
        ];
        open.iter()
            .fold(self.stack.len() as u32, |n, on| n * 2 + u32::from(*on))
    }

    /// 左右（SD・FT）は値を変えるだけ（一覧に入ったり、中の一覧を開いたりしない）
    pub fn steps_sideways(&self) -> bool {
        self.picker.is_some() || self.confirm.is_some() || (self.focus_list && !self.opens)
    }

    /// 叩いたノートやキーを、そのまま受け取りたい（割り当てを待っている）
    pub fn wants_raw(&self) -> bool {
        self.wait.is_some() || self.flow.is_some()
    }

    /// 叩くのか、文字を打つのを待っている（ホイールで一覧を送らない）
    pub fn waiting(&self) -> bool {
        self.wants_raw() || self.name.is_some()
    }

    /// 画面の下に短い知らせを出す
    pub fn toast(&mut self, text: String) {
        self.toast = Some((text, Instant::now()));
    }

    /// MIDI の機器がつながったり外れたりした（機器の番号が変わるので、機器の設定を開いていたら分類の一覧へ戻る）
    pub fn devices_changed(&mut self) {
        if self.stack.iter().any(|l| {
            matches!(
                l.page,
                Page::Device(_) | Page::DeviceModel(_) | Page::CheckResult(_)
            )
        }) {
            self.stack.truncate(1);
            self.picker = None;
            self.confirm = None;
        }
    }

    /// 選んでいる行を、選べる行に合わせる（一覧が変わったとき、開いたばかりのとき）
    fn sync(&mut self, rows: &[Row]) {
        if rows.is_empty() {
            return;
        }
        // 開いたばかりの一覧は、今使っているものを選ぶ（無ければ先頭）
        if *self.cursor_mut() == FRESH {
            *self.cursor_mut() = rows.iter().position(|r| r.current).unwrap_or(0);
        }
        let at = (*self.cursor_mut()).min(rows.len() - 1);
        let fixed = if rows[at].selectable() {
            at
        } else {
            next_selectable(rows, at, 1)
                .or_else(|| next_selectable(rows, at, -1))
                .unwrap_or(at)
        };
        *self.cursor_mut() = fixed;
        self.focused = rows[fixed].id;
        self.opens = matches!(rows[fixed].ctl, Ctl::Page(_));
    }

    /// 出る（v2 と同じく、白へは消さずに App がシャッターを閉じる）
    fn leave(&mut self, se: Se) -> Response {
        self.leaving = true;
        Response::action(se, ConfigAction::Leave)
    }

    pub fn input(&mut self, input: ConfigInput, rows: &[Row]) -> Response {
        if self.leaving {
            return Response::default();
        }
        if self.flow.is_some() {
            return match input {
                // キーボードの Esc でやめ、Enter か Space で飛ばす
                ConfigInput::Cancel => {
                    self.end_flow();
                    Response::se(Se::Cancel)
                }
                ConfigInput::Decide => {
                    self.advance_flow(None);
                    Response::se(Se::Move)
                }
                _ => Response::default(),
            };
        }
        if self.wait.is_some() {
            // 叩くのを待っているあいだは、キーボードの Esc で取りやめるだけ
            if input == ConfigInput::Cancel {
                self.wait = None;
                return Response::se(Se::Cancel);
            }
            return Response::default();
        }
        if self.confirm.is_some() {
            return self.confirm_input(input);
        }
        if let Some(f) = &self.name {
            return match input {
                // 変換を決める Enter では閉じない
                ConfigInput::Decide if !f.composing() => {
                    Response::action(Se::Decide, ConfigAction::Name)
                }
                ConfigInput::Cancel => {
                    self.name = None;
                    Response::se(Se::Cancel)
                }
                _ => Response::default(),
            };
        }
        if self.picker.is_some() {
            return self.picker_input(input, rows);
        }
        if !self.focus_list {
            return self.rail_input(input);
        }
        self.sync(rows);
        self.list_input(input, rows)
    }

    /// マウスで押した。行は、選ぶのと決めるのを 1 回で済ませる
    pub fn press(&mut self, press: Press, rows: &[Row]) -> Response {
        if self.leaving || self.flow.is_some() {
            return Response::default();
        }
        // 叩くのを待つ窓と名前の欄は、外を押すとやめる
        if self.wait.is_some() || self.name.is_some() {
            return match press {
                Press::Outside => self.input(ConfigInput::Cancel, rows),
                _ => Response::default(),
            };
        }
        if let Some(c) = &mut self.confirm {
            let Press::Row(i) = press else {
                return Response::default();
            };
            c.yes = i == 0;
            return self.confirm_input(ConfigInput::Decide);
        }
        if let Some(p) = self.picker {
            return match press {
                Press::Row(i) => {
                    let row = rows.iter().find(|r| r.id == Some(p.id));
                    let same = row.and_then(|r| r.options()?.1) == Some(i);
                    self.picker = None;
                    if same {
                        Response::se(Se::Decide)
                    } else {
                        Response::action(Se::Decide, ConfigAction::Set(p.id, i as i64))
                    }
                }
                Press::Step(_, d) if d > 0 => self.picker_input(ConfigInput::Up, rows),
                Press::Step(..) => self.picker_input(ConfigInput::Down, rows),
                // 外を押したら、出している値のまま閉じる
                Press::Outside => self.picker_input(ConfigInput::Decide, rows),
                _ => Response::default(),
            };
        }
        match press {
            Press::Side(i) if i < CATS.len() => {
                self.cat = i;
                self.stack = vec![Level {
                    page: Page::Cat(CATS[i]),
                    cursor: 0,
                }];
                self.focus_list = true;
                Response::se(Se::Decide)
            }
            Press::Row(i) | Press::Step(i, _) if rows.get(i).is_some_and(Row::selectable) => {
                // 押した行が消えて次の行が上がって来ても（「おすすめにする」など）、ダブルクリックの 2 回目を
                // その行に効かせない
                let id = rows[i].id;
                let before = self.pressed.replace((i, id, Instant::now()));
                if before
                    .is_some_and(|(at, was, t)| at == i && was != id && t.elapsed() < LEVEL_SETTLE)
                {
                    return Response::default();
                }
                self.focus_list = true;
                *self.cursor_mut() = i;
                self.sync(rows);
                let input = match press {
                    // ON / OFF は、どちらの三角を押しても切り替わる
                    Press::Step(..) if matches!(rows[i].ctl, Ctl::Toggle { .. }) => {
                        ConfigInput::Decide
                    }
                    Press::Step(_, d) if d < 0 => ConfigInput::Left,
                    Press::Step(..) => ConfigInput::Right,
                    _ => ConfigInput::Decide,
                };
                self.list_input(input, rows)
            }
            Press::Outside => self.back(),
            _ => Response::default(),
        }
    }

    /// ホイールを回す前に、マウスで指している列（左の列か一覧）へ移る
    pub fn point_at(&mut self, p: Pos2) {
        if self.panel || self.single || self.leaving || self.covered() {
            return;
        }
        let on_rail = p.x < LIST_X;
        if on_rail && self.focus_list {
            self.stack.truncate(1);
        }
        self.focus_list = !on_rail;
    }

    /// 一覧の上に何か（選ぶ窓、確かめ、叩くのを待つ窓、名前の欄）を開いている
    fn covered(&self) -> bool {
        self.picker.is_some() || self.confirm.is_some() || self.waiting()
    }

    /// プレイヤー名を打つ欄を開く
    pub fn open_name(&mut self, now: &str) {
        self.name = Some(TextField::new(now, PLAYER_NAME_MAX));
    }

    /// 名前を打っている（字のキーを操作に使わない）
    pub fn typing(&self) -> bool {
        self.name.is_some()
    }

    /// 打った字を欄に渡す
    pub fn feed_text(&mut self, events: &[egui::Event]) {
        if let Some(f) = &mut self.name {
            f.feed(events);
        }
    }

    /// 欄を閉じて、打った名前を受け取る
    pub fn take_name(&mut self) -> Option<String> {
        Some(self.name.take()?.word().trim().to_owned())
    }

    /// 名前を打っているあいだ、日本語入力の候補を出す所
    pub fn ime(&self) -> Option<egui::output::IMEOutput> {
        let (field, cursor) = self.name_at.filter(|_| self.typing())?;
        Some(text_field::ime(field, cursor))
    }

    fn rail_input(&mut self, input: ConfigInput) -> Response {
        match input {
            ConfigInput::Up | ConfigInput::Down => {
                let to = if input == ConfigInput::Up {
                    self.cat.checked_sub(1)
                } else {
                    Some(self.cat + 1).filter(|&c| c < CATS.len())
                };
                let Some(to) = to else {
                    return Response::default();
                };
                self.cat = to;
                self.stack = vec![Level {
                    page: Page::Cat(CATS[to]),
                    cursor: 0,
                }];
                Response::se(Se::Move)
            }
            ConfigInput::Decide | ConfigInput::Right => {
                self.focus_list = true;
                Response::se(Se::Decide)
            }
            ConfigInput::Left => Response::default(),
            ConfigInput::Cancel => self.leave(Se::Cancel),
        }
    }

    fn list_input(&mut self, input: ConfigInput, rows: &[Row]) -> Response {
        let at = self.level().cursor;
        let Some(r) = rows.get(at) else {
            // 何も無い一覧（機器が外れたなど）は戻るだけ
            return match input {
                ConfigInput::Cancel => self.back(),
                _ => Response::default(),
            };
        };
        let Some(id) = r.id else {
            return Response::default();
        };
        match input {
            ConfigInput::Up | ConfigInput::Down => {
                let d = if input == ConfigInput::Up { -1 } else { 1 };
                match next_selectable(rows, at, d) {
                    Some(to) => {
                        *self.cursor_mut() = to;
                        Response::se(Se::Move)
                    }
                    None => Response::default(),
                }
            }
            ConfigInput::Left | ConfigInput::Right => {
                let d = if input == ConfigInput::Left { -1 } else { 1 };
                if let Ctl::Page(p) = r.ctl {
                    return if d > 0 {
                        self.open(p)
                    } else {
                        Response::default()
                    };
                }
                match stepped(r, d) {
                    Some(v) => Response::action(Se::Move, ConfigAction::Set(id, v)),
                    None => Response::default(),
                }
            }
            ConfigInput::Decide => match &r.ctl {
                Ctl::Heading | Ctl::Info => Response::default(),
                Ctl::Check { on } => {
                    Response::action(Se::Decide, ConfigAction::Set(id, i64::from(!on)))
                }
                Ctl::Toggle { on, .. } => {
                    // 混ざっているときは全部 ON に
                    let v = i64::from(*on != Some(true));
                    Response::action(Se::Decide, ConfigAction::Set(id, v))
                }
                Ctl::Choice { at, .. } => {
                    self.picker = Some(Picker {
                        id,
                        original: *at as i64,
                    });
                    Response::se(Se::Decide)
                }
                Ctl::Number { at, .. } => {
                    self.picker = Some(Picker { id, original: *at });
                    Response::se(Se::Decide)
                }
                Ctl::Page(p) => self.open(*p),
                Ctl::Action {
                    confirm: Some(text),
                } => {
                    self.confirm = Some(Confirm {
                        id,
                        text: text.clone(),
                        yes: false,
                    });
                    Response::se(Se::Decide)
                }
                Ctl::Action { confirm: None } => {
                    if id == ItemId::AssignAll {
                        self.start_flow();
                        return Response::se(Se::Decide);
                    }
                    // 機種を決めたら、機器の設定に戻る
                    if matches!(id, ItemId::ModelChoice(..)) && self.stack.len() > 1 {
                        self.stack.pop();
                    }
                    Response::action(Se::Decide, ConfigAction::Run(id))
                }
                Ctl::Lane(target) => {
                    self.wait = Some((*target, Instant::now()));
                    Response::se(Se::Decide)
                }
            },
            ConfigInput::Cancel => self.back(),
        }
    }

    fn open(&mut self, page: Page) -> Response {
        self.stack.push(Level {
            page,
            cursor: FRESH,
        });
        Response::se(Se::Decide)
    }

    /// 一つ上の一覧へ（分類の一覧なら左の列へ。重ねた板なら閉じる）
    fn back(&mut self) -> Response {
        if self.single && self.stack.len() <= 2 {
            return self.leave(Se::Cancel);
        }
        if self.stack.len() > 1 {
            self.stack.pop();
        } else if self.panel {
            return self.leave(Se::Cancel);
        } else {
            self.focus_list = false;
        }
        Response::se(Se::Cancel)
    }

    fn picker_input(&mut self, input: ConfigInput, rows: &[Row]) -> Response {
        let Some(p) = self.picker else {
            return Response::default();
        };
        let Some(r) = rows.iter().find(|r| r.id == Some(p.id)) else {
            self.picker = None;
            return Response::default();
        };
        let number = matches!(r.ctl, Ctl::Number { .. });
        // 長い選択肢（音源のキットなど）は、左右で 10 ずつ
        let jump = if long_choice(r) { 10 } else { 1 };
        let d = match input {
            ConfigInput::Decide => {
                self.picker = None;
                return Response::se(Se::Decide);
            }
            ConfigInput::Cancel => {
                self.picker = None;
                return Response::action(Se::Cancel, ConfigAction::Set(p.id, p.original));
            }
            // 数は上で増やし、選択肢は上で前の選択肢へ（一覧の並びのとおり）
            ConfigInput::Up => {
                if number {
                    1
                } else {
                    -1
                }
            }
            ConfigInput::Down => {
                if number {
                    -1
                } else {
                    1
                }
            }
            ConfigInput::Left => -jump,
            ConfigInput::Right => jump,
        };
        match stepped(r, d) {
            Some(v) => Response::action(Se::Move, ConfigAction::Set(p.id, v)),
            None => Response::default(),
        }
    }

    fn confirm_input(&mut self, input: ConfigInput) -> Response {
        let Some(c) = &mut self.confirm else {
            return Response::default();
        };
        match input {
            ConfigInput::Up | ConfigInput::Down | ConfigInput::Left | ConfigInput::Right => {
                c.yes = !c.yes;
                Response::se(Se::Move)
            }
            ConfigInput::Decide => {
                let c = self.confirm.take().expect("confirm");
                if c.yes {
                    Response::action(Se::Decide, ConfigAction::Run(c.id))
                } else {
                    Response::se(Se::Cancel)
                }
            }
            ConfigInput::Cancel => {
                self.confirm = None;
                Response::se(Se::Cancel)
            }
        }
    }

    /// 割り当てを待っているあいだに、MIDI のポート（何番目か）のノートが届いた
    pub fn pad_hit(&mut self, port: usize, note: u8) -> Response {
        if let Some((target, since)) = self.wait {
            // 決定したパッドの振動で鳴った、隣のパッドは割り当てない
            if since.elapsed() < FLOW_GUARD {
                return Response::default();
            }
            self.wait = None;
            return Response::action(Se::Decide, ConfigAction::TogglePad(target, port, note));
        }
        if let Some(f) = &self.flow {
            if Instant::now() < f.guard {
                return Response::default();
            }
            let lane = PADS[f.at];
            self.advance_flow(Some(tf!("Note {note}", "ノート {note}")));
            return Response::action(Se::Decide, ConfigAction::AssignPad(lane, port, note));
        }
        Response::default()
    }

    /// 割り当てを待っているあいだに押したキー。割り当てられるキーなら割り当てる。
    /// 待っていなければ、またはほかのキー（Esc など）なら `None`（ふつうの操作として扱う）
    pub fn key_hit(&mut self, code: KeyCode) -> Option<Response> {
        if code == KeyCode::Delete
            && let Some((target, _)) = self.wait.take()
        {
            return Some(Response::action(
                Se::Decide,
                ConfigAction::ClearLane(target),
            ));
        }
        if !crate::inputs::assignable(code) {
            return None;
        }
        match self.wait {
            Some((Target::Lane(lane), _)) => {
                self.wait = None;
                return Some(Response::action(
                    Se::Decide,
                    ConfigAction::ToggleKey(lane, code),
                ));
            }
            // 特殊な音と追加レーンはパッドだけで叩く（キーは割り当てない）
            Some((Target::Kinds(_) | Target::Extra(_), _)) => return Some(Response::default()),
            None => {}
        }
        let lane = PADS[self.flow.as_ref()?.at];
        self.advance_flow(Some(tf!(
            "Key {}",
            "キー {}",
            crate::inputs::key_label(code)
        )));
        Some(Response::action(
            Se::Decide,
            ConfigAction::AssignKey(lane, code),
        ))
    }

    /// 待つ時間が過ぎたかを見る（毎回の処理で呼ぶ）
    pub fn tick(&mut self) -> Option<Response> {
        let now = Instant::now();
        if let Some((_, since)) = self.wait
            && now.duration_since(since) >= WAIT_FOR
        {
            self.wait = None;
            self.toast(
                t(
                    "Canceled (no hit for 5 seconds)",
                    "5 秒間叩かなかったのでキャンセルしました",
                )
                .to_owned(),
            );
            return Some(Response::se(Se::Cancel));
        }
        if let Some(f) = &self.flow
            && now.duration_since(f.since) >= FLOW_STEP
        {
            self.advance_flow(None);
            return Some(Response::se(Se::Move));
        }
        None
    }

    /// 順に割り当てるのを次のレーンへ（`got` は今のレーンに割り当てたもの。飛ばしたら `None`）
    fn advance_flow(&mut self, got: Option<String>) {
        let Some(f) = &mut self.flow else {
            return;
        };
        f.got[f.at] = got;
        f.at += 1;
        let now = Instant::now();
        f.since = now;
        f.guard = now + FLOW_GUARD;
        if f.at >= PADS.len() {
            self.end_flow();
        }
    }

    fn end_flow(&mut self) {
        if let Some(f) = self.flow.take() {
            let n = f.got.iter().flatten().count();
            self.toast(if n == 0 {
                t("No pads were changed", "割り当ては変えていません").to_owned()
            } else {
                tf!(
                    "Assigned {} by hitting",
                    "{}を割り当てました",
                    count(n, "lane", "lanes", "レーン")
                )
            });
        }
    }
}

/// `at` から `d`（-1 か 1）の向きにある、次の選べる行
fn next_selectable(rows: &[Row], at: usize, d: i64) -> Option<usize> {
    let mut i = at as i64 + d;
    while (0..rows.len() as i64).contains(&i) {
        if rows[i as usize].selectable() {
            return Some(i as usize);
        }
        i += d;
    }
    None
}

/// 行の値を `d`（-1 か 1）だけ動かした値（端で止まる。動かなければ `None`）。ON / OFF は左が ON
/// 選ぶ窓に一度に出す選択肢の数（これより多ければ、選んでいる所のまわりだけ出して送る）
const PICK_ROWS: usize = 11;

/// 選ぶ窓に入りきらない選択肢
fn long_choice(r: &Row) -> bool {
    matches!(&r.ctl, Ctl::Choice { labels, .. } if labels.len() > PICK_ROWS)
}

fn stepped(r: &Row, d: i64) -> Option<i64> {
    match &r.ctl {
        Ctl::Toggle { on, .. } => {
            let to = d < 0;
            (*on != Some(to)).then_some(i64::from(to))
        }
        Ctl::Choice { labels, at, .. } => {
            let to = (*at as i64 + d).clamp(0, labels.len() as i64 - 1);
            (to != *at as i64).then_some(to)
        }
        Ctl::Number {
            at, min, max, step, ..
        } => {
            let to = (at + d * step).clamp(*min, *max);
            (to != *at).then_some(to)
        }
        // 印は左右どちらでも切り替える
        Ctl::Check { on } => Some(i64::from(!on)),
        _ => None,
    }
}

// ここから描く

/// 一覧の板
const LIST_X: f32 = 284.0;
const LIST_Y: f32 = 104.0;
const LIST_W: f32 = 572.0;
const LIST_H: f32 = 576.0;
/// 選ぶ窓の左
const PICKER_X: f32 = 520.0;
/// 重ねる板（選曲の簡易設定、一時停止）の一覧と、その下の説明
const PANEL_X: f32 = 640.0;
const PANEL_Y: f32 = 24.0;
const PANEL_W: f32 = 616.0;
const PANEL_H: f32 = 560.0;
const PANEL_DESC_H: f32 = 86.0;
/// 説明の板
const DETAIL_X: f32 = 872.0;
const DETAIL_W: f32 = 376.0;
/// 行の高さ、小見出しの高さ、名前の無い小見出し（隙間）の高さ、題の高さ
const ROW_H: f32 = 42.0;
const HEADING_H: f32 = 30.0;
const GAP_H: f32 = 12.0;
const HEAD_H: f32 = 46.0;

/// 左の列の 1 行目の上端
const RAIL_Y: f32 = 104.0;
/// 左の列の行の間隔と、選んだ行の枠の高さ
const RAIL_STEP: f32 = 44.0;
const RAIL_BOX: f32 = 40.0;
/// 見出し（「システム」「ドラム」）と、線だけの区切りの高さ
const RAIL_HEAD_H: f32 = 26.0;
const RAIL_RULE_H: f32 = 14.0;
/// 左の列の見出しの色（NX v2.0 の設定の左のメニューの水色に寄せる）
const RAIL_HEADING: Color32 = Color32::from_rgb(110, 205, 240);

/// 左の列の 1 行
struct RailRow {
    cat: Cat,
    /// 行の上端
    y: f32,
    /// 行の上に出す見出しの名前と上端
    heading: Option<(&'static str, f32)>,
}

/// 左の列の並び
fn rail_layout() -> Vec<RailRow> {
    let mut y = RAIL_Y;
    CATS.iter()
        .map(|&cat| {
            let heading = cat.heading().map(|name| {
                let hy = y + 4.0;
                y += if name.is_empty() {
                    RAIL_RULE_H
                } else {
                    RAIL_HEAD_H
                };
                (name, hy)
            });
            let at = y;
            y += RAIL_STEP;
            RailRow {
                cat,
                y: at,
                heading,
            }
        })
        .collect()
}

fn row_height(r: &Row) -> f32 {
    match r.ctl {
        Ctl::Heading if r.name.trim().is_empty() => GAP_H,
        Ctl::Heading => HEADING_H,
        _ => ROW_H,
    }
}

/// 一覧の一番上に出す行（選んでいる行の下に 2 行半の余りが残るように）
fn first_visible(rows: &[Row], cursor: Option<usize>, avail: f32) -> usize {
    let Some(cursor) = cursor else {
        return 0;
    };
    let hs: Vec<f32> = rows.iter().map(row_height).collect();
    let bottom: f32 = hs.iter().take(cursor + 1).sum();
    let total: f32 = hs.iter().sum();
    let margin = ROW_H * 2.5;
    let mut top = 0;
    let mut cut = 0.0;
    // 終わりの行が見えたら、それより先へは動かさない
    while bottom - cut > avail - margin && top < cursor && total - cut > avail {
        cut += hs[top];
        top += 1;
    }
    top
}

/// 画面の下の案内
fn hints_for(view: &ConfigView, row: Option<&Row>) -> Vec<ui::Hint<'static>> {
    const ALL: &[Pad] = &[
        Pad::LC,
        Pad::HH,
        Pad::SD,
        Pad::HT,
        Pad::LT,
        Pad::FT,
        Pad::CY,
        Pad::RD,
        Pad::BD,
    ];
    if view.flow.is_some() {
        return vec![(
            ALL,
            t(
                "Hit to assign (skips after 4 s; on the keyboard, Space skips and Esc cancels)",
                "叩くと割り当て（4 秒で飛ばす・キーボードは Space で飛ばす / Esc でやめる）",
            ),
        )];
    }
    if view.wait.is_some() {
        return vec![(
            ALL,
            t(
                "Hit a pad to add (removes it if already assigned; cancels after 5 s; on the keyboard, Esc cancels and Delete clears all)",
                "追加するパッドを叩く（割り当て済みなら外す・5 秒でキャンセル・キーボードは Esc、Delete で全部外す）",
            ),
        )];
    }
    if view.typing() {
        return vec![
            (&[Pad::CY, Pad::RD], t("Confirm (Enter)", "決める（Enter）")),
            (&[Pad::LC], t("Cancel (Esc)", "やめる（Esc）")),
        ];
    }
    if view.confirm.is_some() {
        return vec![
            (&[Pad::HT, Pad::LT], t("Choose", "選ぶ")),
            (&[Pad::CY, Pad::RD], t("Confirm (Enter)", "決める（Enter）")),
            (&[Pad::LC], t("Cancel (Esc)", "やめる（Esc）")),
        ];
    }
    if view.picker.is_some() {
        return if row.is_some_and(|r| matches!(r.ctl, Ctl::Number { .. })) {
            vec![
                (&[Pad::HT], t("Increase", "増やす")),
                (&[Pad::LT], t("Decrease", "減らす")),
                (&[Pad::CY, Pad::RD], t("Confirm (Enter)", "決める（Enter）")),
                (&[Pad::LC], t("Cancel (Esc)", "やめて元に戻す（Esc）")),
            ]
        } else if row.is_some_and(long_choice) {
            vec![
                (&[Pad::HT], t("Up", "上")),
                (&[Pad::LT], t("Down", "下")),
                (&[Pad::SD, Pad::FT], t("Jump 10", "10 ずつ")),
                (&[Pad::CY, Pad::RD], t("Confirm (Enter)", "決める（Enter）")),
                (&[Pad::LC], t("Cancel (Esc)", "やめて元に戻す（Esc）")),
            ]
        } else {
            vec![
                (&[Pad::HT], t("Up", "上")),
                (&[Pad::LT], t("Down", "下")),
                (&[Pad::CY, Pad::RD], t("Confirm (Enter)", "決める（Enter）")),
                (&[Pad::LC], t("Cancel (Esc)", "やめて元に戻す（Esc）")),
            ]
        };
    }
    if !view.focus_list {
        return vec![
            (&[Pad::HT], t("Up", "上")),
            (&[Pad::LT], t("Down", "下")),
            (&[Pad::CY, Pad::RD], t("Open (Enter)", "開く（Enter）")),
            (&[Pad::LC], t("Exit Settings (Esc)", "設定を出る（Esc）")),
        ];
    }
    let mut v: Vec<ui::Hint<'static>> =
        vec![(&[Pad::HT], t("Up", "上")), (&[Pad::LT], t("Down", "下"))];
    let decide = match row.map(|r| &r.ctl) {
        _ if row.is_some_and(|r| matches!(r.id, Some(ItemId::ModelChoice(..)))) => {
            t("Use This Model (Enter)", "この機種にする（Enter）")
        }
        _ if row.is_some_and(|r| r.id == Some(ItemId::PlayerName)) => {
            t("Type (Enter)", "入力する（Enter）")
        }
        Some(Ctl::Toggle { .. } | Ctl::Check { .. }) => t("Toggle (Enter)", "切り替え（Enter）"),
        Some(Ctl::Choice { .. } | Ctl::Number { .. }) => t("Choose (Enter)", "選ぶ（Enter）"),
        Some(Ctl::Page(_)) => t("Open (Enter)", "開く（Enter）"),
        Some(Ctl::Lane(_)) => t("Add/Remove by Hitting (Enter)", "叩いて追加・削除（Enter）"),
        Some(Ctl::Action { .. }) => t("Select (Enter)", "実行（Enter）"),
        _ => t("Select (Enter)", "決定（Enter）"),
    };
    if row.is_some_and(|r| matches!(r.ctl, Ctl::Check { .. })) {
        v.push((&[Pad::SD, Pad::FT], t("Toggle", "切り替える")));
    } else if row.is_some_and(Row::editable) {
        v.push((&[Pad::SD, Pad::FT], t("←→ Change Value", "←→ 値を変える")));
    } else if row.is_some_and(|r| matches!(r.ctl, Ctl::Page(_))) {
        v.push((&[Pad::FT], t("→ Open", "→ 開く")));
    }
    v.push((&[Pad::CY, Pad::RD], decide));
    let top = view.panel && view.stack.len() == 1;
    let back = match (top, view.page()) {
        (true, Page::Pause) => t("Resume (Space)", "続ける（Space）"),
        (true, _) => t("Close (Esc)", "閉じる（Esc）"),
        _ => t("Back (Esc)", "戻る（Esc）"),
    };
    v.push((&[Pad::LC], back));
    // 一時停止の Esc はやめる（続けて 2 回押すと演奏をやめられる）
    if top && view.page() == Page::Pause {
        v.push((&[], t("Quit (Esc)", "やめる（Esc）")));
    }
    v
}

impl ConfigView {
    /// `covered` は、上に別の板を重ねている（下の案内は、重ねたもののほうが出す）
    pub fn draw(
        &mut self,
        c: &Canvas,
        g: &mut Gfx,
        rows: &[Row],
        info: &ConfigInfo<'_>,
        covered: bool,
    ) {
        if self.focus_list {
            self.sync(rows);
        }
        match g.skin.tex("Graphics/4_background.png") {
            Some(t) => c.draw(&t, 0.0, 0.0),
            None => c.cover(Color32::from_rgb(20, 24, 40)),
        }
        // 背景の絵を沈めて、文字を読みやすく
        c.cover(Color32::from_rgba_premultiplied(5, 3, 12, 148));
        if let Some(t) = g.skin.tex("Graphics/4_header panel.png") {
            c.draw(&t, 0.0, 0.0);
        }
        self.draw_title(c, g, info);
        self.draw_rail(c, g);
        let cursor = self.focus_list.then(|| self.level().cursor);
        self.draw_list(c, g, rows, cursor, info, (LIST_X, LIST_Y, LIST_W, LIST_H));
        let row = cursor.and_then(|i| rows.get(i));
        self.draw_detail(c, g, row, info);
        if let Some(t) = g.skin.tex("Graphics/4_footer panel.png") {
            c.draw(&t, 0.0, 720.0 - t.h);
        }
        let picked = self
            .picker
            .and_then(|p| rows.iter().find(|r| r.id == Some(p.id)));
        if let Some(r) = picked {
            draw_picker(c, g, r, PICKER_X);
        }
        if let Some(cf) = &self.confirm {
            draw_confirm(c, g, cf);
        }
        if let Some((target, since)) = self.wait {
            draw_wait(c, g, target, since, info);
        }
        if let Some(f) = &self.flow {
            draw_flow(c, g, f, info);
        }
        self.name_at = self.name.as_ref().map(|f| draw_name(c, g, f));
        let checking = info.check.filter(|ch| ch.running());
        if let Some(ch) = checking {
            draw_check(c, g, ch);
            ui::legend(c, g, &check_hints());
        } else if !covered {
            ui::legend(c, g, &hints_for(self, picked.or(row)));
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= TOAST_FOR)
        {
            self.toast = None;
        }
        if let Some((t, _)) = &self.toast {
            draw_toast(c, g, t);
        }
        if info.scanning.is_some() {
            draw_scanning(c, g, self.entered);
        }
    }

    /// 選曲や演奏の画面に重ねて描く（下の画面は描いてある）。右に一覧、その下に説明
    pub fn draw_panel(&mut self, c: &Canvas, g: &mut Gfx, rows: &[Row], info: &ConfigInfo<'_>) {
        self.sync(rows);
        c.cover(Color32::from_rgba_premultiplied(3, 2, 8, 190));
        // 一覧の高さは行に合わせ、説明はそのすぐ下に
        let total: f32 = rows.iter().map(row_height).sum();
        let h = (HEAD_H + total + 16.0).min(PANEL_H);
        let desc_y = PANEL_Y + h + 10.0;
        // 下の画面が透けて読みにくくならないよう、板の下は塗りつぶす
        let solid = Color32::from_rgb(9, 7, 17);
        c.fill(PANEL_X, PANEL_Y, PANEL_W, h, solid);
        c.fill(PANEL_X, desc_y, PANEL_W, PANEL_DESC_H, solid);
        // 板の外を押すと閉じる（一時停止は、うっかり押して演奏に戻らないように閉じない）
        let paused = self.stack.len() == 1 && self.page() == Page::Pause;
        g.block(if paused {
            Press::Nothing
        } else {
            Press::Outside
        });
        let whole = (PANEL_X, PANEL_Y, PANEL_W, h + 10.0 + PANEL_DESC_H);
        g.clickable(whole, Press::Nothing);
        let cursor = Some(self.level().cursor);
        self.draw_list(c, g, rows, cursor, info, (PANEL_X, PANEL_Y, PANEL_W, h));
        let row = cursor.and_then(|i| rows.get(i));
        draw_panel_desc(c, g, row, desc_y);
        let picked = self
            .picker
            .and_then(|p| rows.iter().find(|r| r.id == Some(p.id)));
        if let Some(r) = picked {
            draw_picker(c, g, r, PANEL_X - 330.0 - 40.0);
        }
        if let Some(cf) = &self.confirm {
            draw_confirm(c, g, cf);
        }
        if let Some(f) = &self.flow {
            draw_flow(c, g, f, info);
        }
        ui::legend(c, g, &hints_for(self, picked.or(row)));
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= TOAST_FOR)
        {
            self.toast = None;
        }
        if let Some((t, _)) = &self.toast {
            draw_toast(c, g, t);
        }
    }

    /// 上の帯の題と、今どこか
    fn draw_title(&self, c: &Canvas, g: &mut Gfx, info: &ConfigInfo<'_>) {
        let w = ui::text(
            c,
            g,
            t("Settings", "設定"),
            40.0,
            22.0,
            &ui::edged(34.0),
            200.0,
        );
        let mut x = 40.0 + w + 14.0;
        let crumb = ui::edged(20.0);
        let mut parts = vec![CATS[self.cat].name().to_owned()];
        if self.focus_list {
            parts.extend(self.stack.iter().skip(1).map(|l| page_title(l.page, info)));
        }
        for p in parts {
            ui::chevron(c, x + 4.0, 47.0, 14.0, 2.5, ui::DIM);
            x += 16.0;
            x += ui::text(c, g, &p, x, 35.0, &crumb, 400.0) + 6.0;
        }
    }

    /// 左の列（分類）。「システム」「ドラム」の見出しの下の分類は少し右に寄せる
    fn draw_rail(&self, c: &Canvas, g: &mut Gfx) {
        for (i, RailRow { cat, y, heading }) in rail_layout().into_iter().enumerate() {
            if let Some((name, hy)) = heading {
                let tw = if name.is_empty() {
                    0.0
                } else {
                    ui::text(c, g, name, 40.0, hy, &ui::bold(14.0, RAIL_HEADING), 120.0) + 10.0
                };
                c.fill(
                    40.0 + tw,
                    hy + if name.is_empty() { 4.0 } else { 9.0 },
                    224.0 - tw,
                    1.0,
                    Color32::from_rgba_unmultiplied(110, 205, 240, 90),
                );
            }
            if !self.single {
                g.clickable((32.0, y, 232.0, RAIL_BOX), Press::Side(i));
            }
            let on = i == self.cat;
            if on {
                ui::selection(
                    c,
                    32.0,
                    y,
                    232.0,
                    RAIL_BOX,
                    if self.focus_list { 0.45 } else { 1.0 },
                );
            }
            let color = if on {
                ui::YELLOW
            } else {
                Color32::from_rgb(216, 212, 230)
            };
            let x = if cat.indented() { 52.0 } else { 44.0 };
            ui::icon(c, cat.icon(), x, y + 9.0, 22.0, color);
            let style = if on {
                ui::glow(19.0)
            } else {
                Style {
                    edge: Some((Color32::BLACK, 2.0)),
                    ..ui::bold(19.0, Color32::from_rgb(233, 229, 243))
                }
            };
            ui::text(
                c,
                g,
                cat.name(),
                x + 36.0,
                y + 9.0,
                &style,
                264.0 - x - 40.0,
            );
        }
    }

    /// 真ん中の一覧
    fn draw_list(
        &self,
        c: &Canvas,
        g: &mut Gfx,
        rows: &[Row],
        cursor: Option<usize>,
        info: &ConfigInfo<'_>,
        (x, y, w, h): (f32, f32, f32, f32),
    ) {
        ui::panel(c, x, y, w, h);
        ui::text(
            c,
            g,
            &page_title(self.page(), info),
            x + 22.0,
            y + 12.0,
            &ui::bold(22.0, Color32::WHITE),
            w - 160.0,
        );
        let selectable: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].selectable()).collect();
        let count = match cursor.and_then(|at| selectable.iter().position(|&i| i == at)) {
            Some(n) => format!("{} / {}", n + 1, selectable.len()),
            None => count(selectable.len(), "item", "items", "項目"),
        };
        ui::text_right(
            c,
            g,
            &count,
            x + w - 22.0,
            y + 16.0,
            &ui::bold(15.0, ui::DIM),
            120.0,
        );
        let avail = h - HEAD_H - 12.0;
        let top = first_visible(rows, cursor, avail);
        let clip = c.with_clip(c.rect(x, y + HEAD_H - 2.0, w, avail + 4.0));
        let mut ry = y + HEAD_H;
        let bottom = y + HEAD_H + avail;
        for (i, r) in rows.iter().enumerate().skip(top) {
            if ry >= bottom {
                break;
            }
            if r.selectable() {
                let h = ROW_H.min(bottom - ry);
                g.clickable((x + 8.0, ry, w - 22.0, h), Press::Row(i));
            }
            draw_row(&clip, g, r, i, (x, ry, w), cursor == Some(i));
            ry += row_height(r);
        }
        // スクロールの位置
        let total: f32 = rows.iter().map(row_height).sum();
        if total > avail {
            let cut: f32 = rows.iter().take(top).map(row_height).sum();
            let th = (avail * avail / total).max(30.0);
            let ty = cut / total * avail;
            c.fill(
                x + w - 9.0,
                y + HEAD_H,
                3.0,
                avail,
                Color32::from_white_alpha(26),
            );
            c.fill(x + w - 9.0, y + HEAD_H + ty, 3.0, th, ui::ORANGE);
        }
    }

    /// 右の列（説明と見本）
    fn draw_detail(&self, c: &Canvas, g: &mut Gfx, row: Option<&Row>, info: &ConfigInfo<'_>) {
        let (x, y, w, h) = (DETAIL_X, LIST_Y, DETAIL_W, LIST_H);
        ui::panel(c, x, y, w, h);
        let pv = (x + 16.0, y + h - 236.0, w - 32.0, 220.0);
        let desc_style = ui::plain(16.0, Color32::from_rgb(226, 221, 239));
        let Some(r) = row else {
            let cat = CATS[self.cat];
            ui::text(
                c,
                g,
                cat.name(),
                x + 22.0,
                y + 16.0,
                &ui::bold(24.0, Color32::WHITE),
                w - 44.0,
            );
            let text = tf!(
                "{}\n\nSelect or press → to open.",
                "{}\n\n決定か → で開きます。",
                cat.desc()
            );
            ui::paragraph(
                c,
                g,
                &text,
                x + 22.0,
                y + 62.0,
                w - 44.0,
                25.0,
                pv.1 - 8.0,
                &desc_style,
            );
            preview_box(c, pv);
            ui::pad_roles(c, g, pv.0, pv.1, pv.2, pv.3);
            return;
        };
        let mut ty = ui::paragraph(
            c,
            g,
            r.name.trim_start(),
            x + 22.0,
            y + 16.0,
            w - 44.0,
            30.0,
            y + 80.0,
            &ui::bold(24.0, Color32::WHITE),
        );
        let show_value = !r.value.is_empty() && !matches!(r.ctl, Ctl::Action { .. });
        if show_value {
            ui::text(
                c,
                g,
                &r.value,
                x + 22.0,
                ty + 6.0,
                &ui::glow(30.0),
                w - 44.0,
            );
            ty += 48.0;
        }
        if r.beta != Beta::None {
            let bw = ui::beta_badge(c, g, x + 22.0, ty + 14.0);
            ui::text(
                c,
                g,
                t("Not yet tested on a real kit", "実機では未確認"),
                x + 22.0 + bw + 10.0,
                ty + 5.0,
                &ui::plain(15.0, ui::BETA),
                w - 54.0 - bw,
            );
            ty += 30.0;
        }
        if let Some(d) = r.default_label() {
            let dw = ui::text(
                c,
                g,
                &tf!("Default: {d}", "既定: {d}"),
                x + 22.0,
                ty + 4.0,
                &ui::plain(14.0, ui::DIM),
                w - 160.0,
            );
            if r.changed() {
                let chip = ui::bold(12.0, Color32::from_rgb(26, 10, 0));
                let cw = ui::text_width(g, t("Changed", "変更あり"), &chip) + 12.0;
                ui::round_fill(c, x + 22.0 + dw + 12.0, ty + 4.0, cw, 19.0, 3.0, ui::ORANGE);
                ui::text(
                    c,
                    g,
                    t("Changed", "変更あり"),
                    x + 28.0 + dw + 12.0,
                    ty + 6.0,
                    &chip,
                    cw,
                );
            }
            ty += 30.0;
        }
        ui::paragraph(
            c,
            g,
            &r.desc,
            x + 22.0,
            ty + 6.0,
            w - 44.0,
            25.0,
            pv.1 - 8.0,
            &desc_style,
        );
        preview_box(c, pv);
        draw_preview(c, g, r, info, pv, self.entered);
    }
}

/// 重ねる板の下の、選んでいる項目の説明
fn draw_panel_desc(c: &Canvas, g: &mut Gfx, row: Option<&Row>, y: f32) {
    let (x, w, h) = (PANEL_X, PANEL_W, PANEL_DESC_H);
    ui::panel(c, x, y, w, h);
    let Some(r) = row else {
        return;
    };
    let nw = ui::text(
        c,
        g,
        r.name.trim_start(),
        x + 20.0,
        y + 10.0,
        &ui::bold(17.0, Color32::WHITE),
        w - 220.0,
    );
    if let Some(d) = r.default_label() {
        let tone = if r.changed() { ui::ORANGE } else { ui::DIM };
        ui::text(
            c,
            g,
            &tf!("Default: {d}", "既定: {d}"),
            x + 20.0 + nw + 16.0,
            y + 13.0,
            &ui::plain(14.0, tone),
            w - nw - 60.0,
        );
    }
    ui::paragraph(
        c,
        g,
        &r.desc,
        x + 20.0,
        y + 38.0,
        w - 40.0,
        21.0,
        y + h - 4.0,
        &ui::plain(14.0, Color32::from_rgb(226, 221, 239)),
    );
}

/// 一覧の `i` 番目の行
fn draw_row(c: &Canvas, g: &mut Gfx, r: &Row, i: usize, (x, y, w): (f32, f32, f32), sel: bool) {
    if let Ctl::Heading = r.ctl {
        let name = r.name.trim();
        if !name.is_empty() {
            let tw = ui::text(c, g, name, x + 22.0, y + 9.0, &ui::bold(13.0, ui::MUTED), w);
            c.fill(
                x + 22.0 + tw + 10.0,
                y + 17.0,
                (w - 60.0 - tw).max(0.0),
                1.0,
                Color32::from_white_alpha(36),
            );
        }
        return;
    }
    if sel {
        ui::selection(c, x + 8.0, y + 1.0, w - 22.0, ROW_H - 2.0, 1.0);
    }
    if r.changed() {
        ui::dot(c, x + 17.0, y + ROW_H / 2.0, 3.0, ui::ORANGE);
    }
    let unchecked = matches!(r.ctl, Ctl::Check { on: false });
    let color = match (r.tone, sel) {
        (_, true) => ui::YELLOW,
        (Tone::Strong, _) => ui::STRONG,
        (Tone::Danger, _) => ui::DANGER,
        _ if unchecked => ui::DIM,
        _ => ui::TEXT,
    };
    let name_style = if sel || r.tone == Tone::Strong {
        ui::bold(18.0, color)
    } else {
        ui::plain(18.0, color)
    };
    // 印の行は、名前の前に印
    let name_x = if let Ctl::Check { on } = r.ctl {
        ui::checkbox(c, x + 28.0, y + ROW_H / 2.0, 17.0, on, sel);
        x + 54.0
    } else {
        x + 28.0
    };
    let mut name_w = ui::text(c, g, &r.name, name_x, y + 10.0, &name_style, w * 0.5);
    if r.beta == Beta::Name {
        name_w += 10.0 + ui::beta_badge(c, g, name_x + name_w + 10.0, y + ROW_H / 2.0);
    }
    let right = x + w - 30.0;
    // 値は名前に重ならない幅まで（長いときは横に縮める）
    let room = (right - name_x - name_w - 24.0).max(60.0);
    match &r.ctl {
        Ctl::Toggle { .. } | Ctl::Choice { .. } | Ctl::Number { .. } => {
            let style = if sel {
                ui::bold(18.0, ui::YELLOW)
            } else {
                ui::plain(18.0, Color32::WHITE)
            };
            let tri = if sel {
                ui::ORANGE
            } else {
                Color32::from_white_alpha(70)
            };
            // 選択肢の点は、並べきれる数のときだけ（音源のキットのような長い選択肢は出さない）
            let options = r.options().filter(|_| !long_choice(r));
            let volume = match r.ctl {
                Ctl::Number {
                    at,
                    max,
                    fmt: Fmt::Volume,
                    ..
                } => Some((at as f32 / max.max(1) as f32).clamp(0.0, 1.0)),
                _ => None,
            };
            let dy = if options.as_ref().is_some_and(|(o, _)| o.len() > 1) || volume.is_some() {
                -4.0
            } else {
                0.0
            };
            let vw = ui::text_width(g, &r.value, &style).min(170.0);
            ui::triangle(c, right - 4.0, y + ROW_H / 2.0 + dy, 9.0, 1, tri);
            ui::text_right(c, g, &r.value, right - 16.0, y + 10.0 + dy, &style, 170.0);
            ui::triangle(c, right - 28.0 - vw, y + ROW_H / 2.0 + dy, 9.0, -1, tri);
            g.clickable((right - 15.0, y, 30.0, ROW_H), Press::Step(i, 1));
            g.clickable((right - 46.0 - vw, y, 28.0, ROW_H), Press::Step(i, -1));
            if let Some((o, at)) = options
                && o.len() > 1
            {
                let n = o.len();
                for i in 0..n {
                    let color = if Some(i) == at {
                        ui::ORANGE
                    } else if sel {
                        Color32::from_white_alpha(115)
                    } else {
                        Color32::from_white_alpha(46)
                    };
                    let dx = right - 16.0 - (n - i) as f32 * 11.0 + 3.0;
                    ui::dot(c, dx + 3.0, y + ROW_H - 8.0, 3.0, color);
                }
            }
            // 音量は値の下に横のバー（ミキサーのつまみの位置）
            if let Some(v) = volume {
                let (bw, bh) = (64.0, 4.0);
                let (bx, by) = (right - 16.0 - bw, y + ROW_H - 10.0);
                let track = if sel {
                    Color32::from_white_alpha(60)
                } else {
                    Color32::from_white_alpha(34)
                };
                ui::round_fill(c, bx, by, bw, bh, 2.0, track);
                if v > 0.0 {
                    ui::round_fill(c, bx, by, bw * v, bh, 2.0, ui::ORANGE);
                }
            }
        }
        Ctl::Page(_) => {
            let style = ui::plain(15.0, ui::DIM);
            ui::text_right(c, g, &r.value, right - 16.0, y + 12.0, &style, 190.0);
            if r.beta == Beta::Value {
                let vw = ui::text_width(g, &r.value, &style).min(190.0);
                let bw = ui::beta_badge_width(g);
                ui::beta_badge(c, g, right - 16.0 - vw - 8.0 - bw, y + ROW_H / 2.0);
            }
            ui::chevron(c, right - 2.0, y + ROW_H / 2.0, 12.0, 2.0, ui::DIM);
        }
        Ctl::Lane(_) => {
            ui::text_right(
                c,
                g,
                &r.value,
                right,
                y + 11.0,
                &ui::plain(16.0, if sel { ui::YELLOW } else { Color32::WHITE }),
                240.0,
            );
        }
        Ctl::Check { on } => {
            let color = if sel {
                ui::YELLOW
            } else if *on {
                Color32::WHITE
            } else {
                ui::DIM
            };
            ui::text_right(
                c,
                g,
                &r.value,
                right,
                y + 12.0,
                &ui::plain(15.0, color),
                room,
            );
        }
        _ => {
            ui::text_right(
                c,
                g,
                &r.value,
                right,
                y + 12.0,
                &ui::plain(15.0, ui::DIM),
                room.min(250.0),
            );
        }
    }
}

/// 引き継ぐ MIDI の割り当て（レーンごとのノート）
fn preview_import_midi(
    c: &Canvas,
    g: &mut Gfx,
    info: &ConfigInfo<'_>,
    i: usize,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    let Some(m) = info
        .import
        .as_ref()
        .and_then(|im| im.plan)
        .and_then(|p| p.midi.get(i))
    else {
        return;
    };
    ui::text(
        c,
        g,
        t("Notes for Each Lane", "レーンごとのノート"),
        x + 14.0,
        y + 12.0,
        &ui::plain(13.0, ui::MUTED),
        w - 28.0,
    );
    let lanes: Vec<(DrumLane, Vec<u8>)> = DrumLane::ALL
        .iter()
        .filter_map(|&lane| {
            let notes: Vec<u8> = m
                .notes
                .iter()
                .filter(|(_, l)| *l == lane)
                .map(|(n, _)| *n)
                .collect();
            (!notes.is_empty()).then_some((lane, notes))
        })
        .collect();
    let col_w = (w - 28.0) / 2.0;
    let line_h = 28.0;
    let per_col = ((h - 44.0) / line_h).floor().max(1.0) as usize;
    for (k, (lane, notes)) in lanes.iter().enumerate() {
        let col = (k / per_col) as f32;
        let ly = y + 38.0 + (k % per_col) as f32 * line_h;
        let lx = x + 14.0 + col * col_w;
        ui::round_fill(c, lx, ly + 2.0, 40.0, 20.0, 3.0, ui::lane_color(*lane));
        ui::text_center(
            c,
            g,
            short_lane(*lane),
            lx + 20.0,
            ly + 3.0,
            &ui::bold(13.0, Color32::from_rgb(20, 20, 20)),
            38.0,
        );
        let list: Vec<String> = notes.iter().map(u8::to_string).collect();
        ui::text(
            c,
            g,
            &list.join(", "),
            lx + 48.0,
            ly + 2.0,
            &ui::plain(16.0, Color32::WHITE),
            col_w - 54.0,
        );
    }
}

fn preview_box(c: &Canvas, (x, y, w, h): (f32, f32, f32, f32)) {
    c.fill(x, y, w, h, Color32::from_rgba_premultiplied(0, 0, 0, 110));
    c.frame(x, y, w, h, Color32::from_white_alpha(26));
}

/// 説明の列の下の見本
fn draw_preview(
    c: &Canvas,
    g: &mut Gfx,
    r: &Row,
    info: &ConfigInfo<'_>,
    (x, y, w, h): (f32, f32, f32, f32),
    since: Instant,
) {
    let cfg = info.config;
    let cap = ui::plain(13.0, ui::MUTED);
    match r.id {
        Some(ItemId::Value(Setting::ScrollSpeed)) => {
            preview_scroll(c, g, cfg.scroll_px_per_ms, (x, y, w, h), since);
        }
        Some(ItemId::Value(Setting::ShowLagTime | Setting::ShowLagTimeColor)) => {
            preview_lag(c, g, cfg, (x, y, w, h));
        }
        Some(ItemId::Value(s @ (Setting::InputAdjust | Setting::VisualAdjust))) => {
            preview_offset(c, g, get(s, cfg), s == Setting::InputAdjust, (x, y, w, h));
        }
        Some(ItemId::Value(Setting::MasterVolume)) => {
            preview_mixer(c, g, cfg, Some(0), (x, y, w, h))
        }
        Some(ItemId::Table(key)) if settings::VOLUMES.contains(&key) => {
            let at = settings::VOLUMES.iter().position(|k| *k == key);
            preview_mixer(c, g, cfg, at.map(|i| i + 1), (x, y, w, h));
        }
        Some(ItemId::Mixer) => preview_mixer(c, g, cfg, None, (x, y, w, h)),
        Some(ItemId::Table(key))
            if key == settings::AUDIO_OUTPUT || key == settings::AUDIO_BUFFER =>
        {
            preview_output(c, g, crate::output::output_state(), (x, y, w, h));
        }
        Some(ItemId::AudioDevice) => {
            preview_output(c, g, crate::output::output_state(), (x, y, w, h));
        }
        Some(ItemId::Table(settings::DISCORD)) => {
            preview_discord(c, g, cfg.settings.flag(settings::DISCORD), (x, y, w, h));
        }
        Some(
            ItemId::Device(i)
            | ItemId::DeviceState(i)
            | ItemId::DeviceUse(i)
            | ItemId::DeviceModel(i)
            | ItemId::ModelChoice(i, _)
            | ItemId::DeviceChannel(i)
            | ItemId::DeviceMinVelocity(i)
            | ItemId::DeviceRetrigger(i)
            | ItemId::DeviceReset(i),
        ) => {
            let d = info.devices.get(i);
            ui::text(
                c,
                g,
                t("Last Hit Received", "最後に届いた打撃"),
                x + 14.0,
                y + 14.0,
                &cap,
                w - 28.0,
            );
            let last = d.and_then(|d| d.last.clone()).unwrap_or_else(|| {
                t(
                    "(Nothing yet. Hit a pad and it shows up here.)",
                    "（まだ届いていません。叩くとここに出ます）",
                )
                .to_owned()
            });
            ui::paragraph(
                c,
                g,
                &last,
                x + 14.0,
                y + 40.0,
                w - 28.0,
                28.0,
                y + h - 30.0,
                &ui::bold(20.0, Color32::WHITE),
            );
            if let Some(d) = d {
                ui::text(c, g, &d.name, x + 12.0, y + h - 22.0, &cap, w - 24.0);
            }
        }
        Some(ItemId::Lanes | ItemId::AssignAll | ItemId::ResetPads) => {
            preview_kit(c, g, info, None, (x, y, w, h));
        }
        Some(ItemId::Lane(lane)) => preview_kit(c, g, info, Some(lane), (x, y, w, h)),
        Some(ItemId::Kind(_) | ItemId::AllKinds | ItemId::ExtraLane(_)) => {
            preview_kit(c, g, info, None, (x, y, w, h))
        }
        Some(ItemId::ImportMidi(i) | ItemId::ImportMidiTarget(i)) => {
            preview_import_midi(c, g, info, i, (x, y, w, h));
        }
        Some(ItemId::Table(key)) if key.starts_with("auto_") => {
            preview_auto(c, g, cfg, (x, y, w, h));
        }
        Some(ItemId::Table(settings::MENU_FIRMNESS)) => {
            let needed = cfg.settings.menu_firmness().needed();
            preview_firmness(c, g, needed, info.last_hit, (x, y, w, h));
        }
        _ => ui::pad_roles(c, g, x, y, w, h),
    }
}

/// メニューで最後に叩いた強さと、決定や戻るに必要な強さ
fn preview_firmness(
    c: &Canvas,
    g: &mut Gfx,
    needed: f32,
    last: Option<(DrumLane, f32)>,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    let (left, inner) = (x + 14.0, w - 28.0);
    ui::text(
        c,
        g,
        t("Last Hit", "最後に叩いた強さ"),
        left,
        y + 12.0,
        &ui::plain(13.0, ui::MUTED),
        inner,
    );
    let Some((lane, strength)) = last else {
        ui::paragraph(
            c,
            g,
            t(
                "(Hit a pad and its strength shows up here.)",
                "（パッドを叩くと、ここに強さが出ます）",
            ),
            left,
            y + 40.0,
            inner,
            26.0,
            y + h - 30.0,
            &ui::plain(17.0, ui::DIM),
        );
        return;
    };
    let enough = strength >= needed;
    let color = if enough { ui::YELLOW } else { ui::MUTED };
    ui::pad_chip(c, g, lane, left, y + 40.0);
    ui::text(
        c,
        g,
        &tf!(
            "{}% of your usual strength",
            "いつもの強さの {} %",
            (strength * 100.0).round()
        ),
        left + 52.0,
        y + 38.0,
        &ui::bold(20.0, Color32::WHITE),
        inner - 52.0,
    );
    // 帯の右端がいつもの強さ。縦の線が必要な強さ
    let (by, bh) = (y + 80.0, 18.0);
    ui::round_fill(c, left, by, inner, bh, bh / 2.0, Color32::from_gray(40));
    let filled = (inner * strength.clamp(0.0, 1.0)).max(bh);
    ui::round_fill(c, left, by, filled, bh, bh / 2.0, color);
    if needed > 0.0 {
        let at = left + inner * needed;
        c.fill(at - 1.5, by - 6.0, 3.0, bh + 12.0, Color32::WHITE);
        ui::text_center(
            c,
            g,
            t("Needed", "必要な強さ"),
            at.max(left + 34.0),
            by + bh + 8.0,
            &ui::plain(13.0, ui::DIM),
            90.0,
        );
    }
    ui::text(
        c,
        g,
        if enough {
            t("Enough to select and go back", "決定や戻るに効く強さです")
        } else {
            t(
                "Too soft to select or go back",
                "弱いので、決定や戻るには効きません",
            )
        },
        left,
        by + bh + 30.0,
        &ui::plain(16.0, if enough { ui::TEXT } else { ui::ORANGE }),
        inner,
    );
}

/// Discord での見え方と、つながり具合
fn preview_discord(c: &Canvas, g: &mut Gfx, on: bool, (x, y, w, h): (f32, f32, f32, f32)) {
    use crate::discord::{Status, song_line, status};
    let (left, inner) = (x + 14.0, w - 28.0);
    ui::text(
        c,
        g,
        t("How It Looks on Discord", "Discord での見え方"),
        left,
        y + 10.0,
        &ui::plain(13.0, ui::MUTED),
        inner,
    );
    let (cy, ch) = (y + 32.0, 84.0);
    ui::round_fill(c, left, cy, inner, ch, 8.0, Color32::from_rgb(43, 45, 49));
    const ICON: f32 = 64.0;
    if let Some(icon) = g.skin.tex_built_in("app icon", crate::app_icon::PNG) {
        let k = ICON / icon.w;
        let o = Opt {
            sx: k,
            sy: k,
            ..Opt::default()
        };
        c.draw_opt(&icon, left + 10.0, cy + 10.0, o);
    }
    let lx = left + ICON + 24.0;
    let room = left + inner - lx - 10.0;
    let white = ui::plain(15.0, Color32::from_rgb(219, 222, 225));
    let lines = [
        ("DTXManiaST".to_owned(), ui::bold(16.0, Color32::WHITE)),
        (song_line("Neon Skyline", "MASTER", Some(7.45)), white),
        (
            t("Playing - 2:31 left", "演奏中・残り 2:31").to_owned(),
            white,
        ),
    ];
    for (i, (line, style)) in lines.iter().enumerate() {
        let ly = cy + 9.0 + i as f32 * 22.0;
        ui::text(c, g, line, lx, ly, style, room);
    }
    let (color, now) = match (on, status()) {
        (false, _) => (
            ui::MUTED,
            t("OFF: nothing is shown", "OFF なので、何も出していません"),
        ),
        (true, Status::Connected) => (
            ui::STRONG,
            t("Connected to Discord", "Discord とつながっています"),
        ),
        (true, Status::Looking) => (
            ui::YELLOW,
            t(
                "Discord isn't open on this PC",
                "この PC で Discord のアプリが開いていません",
            ),
        ),
        (true, Status::Refused) => (
            ui::ORANGE,
            t("Discord refused the connection", "Discord に断られました"),
        ),
    };
    let sy = cy + ch + 12.0;
    ui::round_fill(c, left + 2.0, sy + 6.0, 10.0, 10.0, 5.0, color);
    ui::text(
        c,
        g,
        now,
        left + 20.0,
        sy,
        &ui::bold(15.0, Color32::WHITE),
        inner - 20.0,
    );
    if on && status() == Status::Connected {
        ui::paragraph(
            c,
            g,
            t(
                "Not showing? Make sure activity sharing is on in Discord's settings.",
                "出ないときは、Discord の設定で、アクティビティの共有が ON か確かめてください。",
            ),
            left,
            sy + 26.0,
            inner,
            20.0,
            y + h - 6.0,
            &ui::plain(13.0, ui::DIM),
        );
    }
}

/// いま開いている音の出口（機器、出し方、音が鳴るまでの遅れ）
fn preview_output(
    c: &Canvas,
    g: &mut Gfx,
    state: Option<crate::output::OutputState>,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    use crate::output::{Fallback, OutputMode};
    preview_box(c, (x, y, w, h));
    let (left, inner) = (x + 14.0, w - 28.0);
    let cap = ui::plain(13.0, ui::MUTED);
    ui::text(
        c,
        g,
        t("Now Playing Through", "いまの出力"),
        left,
        y + 12.0,
        &cap,
        inner,
    );
    let Some(s) = state else {
        ui::paragraph(
            c,
            g,
            t(
                "No sound device is open.",
                "音の出力の機器を開けていません。",
            ),
            left,
            y + 40.0,
            inner,
            22.0,
            y + h - 8.0,
            &ui::plain(15.0, ui::DIM),
        );
        return;
    };
    let device = if s.lost {
        t("No device found", "機器が見つかりません")
    } else {
        &s.device
    };
    ui::text(
        c,
        g,
        device,
        left,
        y + 34.0,
        &ui::bold(20.0, Color32::WHITE),
        inner,
    );
    let mode = match s.mode {
        OutputMode::Standard => t("Standard", "標準"),
        OutputMode::LowLatency => t("Low Latency", "低遅延"),
    };
    if !s.lost {
        ui::text(
            c,
            g,
            &format!("{mode}・{}", s.format),
            left,
            y + 64.0,
            &ui::plain(15.0, ui::DIM),
            inner,
        );
    }
    let label = ui::plain(15.0, ui::DIM);
    let delay = s.latency.map(|l| l.latency_ms);
    // 色の目安は FPS と遅延の表示の「出力」と同じ（15 / 30 ms）
    let color = match delay {
        Some(ms) if ms < 15.0 => ui::STRONG,
        Some(ms) if ms < 30.0 => ui::YELLOW,
        Some(_) => ui::ORANGE,
        None => ui::DIM,
    };
    ui::text(
        c,
        g,
        t("Delay Until Sound", "音が鳴るまで"),
        left,
        y + 98.0,
        &label,
        inner,
    );
    ui::text_right(
        c,
        g,
        &delay.map_or_else(|| "-".to_owned(), |ms| format!("{ms:.1} ms")),
        x + w - 14.0,
        y + 92.0,
        &ui::bold(24.0, color),
        inner / 2.0,
    );
    let fallback = match &s.fallback {
        Some(Fallback::Busy) => Some(t(
            "Another app is using this device on its own, so Standard is used.",
            "ほかのアプリがこの機器を独り占めしているので、標準で鳴らしています。",
        )),
        Some(Fallback::NotAllowed) => Some(t(
            "Windows doesn't allow apps exclusive control of this device, so Standard is used. Turn it on in the device's Advanced tab under Sound settings.",
            "Windows の設定で、この機器の独り占めが許可されていないので、標準で鳴らしています（サウンドの設定 ＞ 機器のプロパティ ＞ 詳細設定で許可できます）。",
        )),
        Some(Fallback::Unsupported) => Some(t(
            "This device doesn't support Low Latency, so Standard is used.",
            "この機器は低遅延に対応していないので、標準で鳴らしています。",
        )),
        Some(Fallback::NoSupport | Fallback::Failed(_)) => Some(t(
            "Couldn't open Low Latency, so Standard is used.",
            "低遅延で開けなかったので、標準で鳴らしています。",
        )),
        None => None,
    };
    let notes: Vec<&str> = [
        s.lost.then(|| {
            t(
                "No sound output was found. Sound will return when one is connected.",
                "音を出す機器が見つかりません。つなぐと音が戻ります。",
            )
        }),
        s.missing.then(|| {
            t(
                "The chosen device isn't connected, so the default device is used.",
                "選んだ機器がつながっていないので、既定の機器で鳴らしています。",
            )
        }),
        fallback,
        s.bluetooth.then(|| {
            t(
                "Bluetooth devices often add another 0.1–0.3 seconds on top of this. For hit sounds, wired headphones or speakers are better.",
                "Bluetooth の機器は、この数字に加えて 0.1〜0.3 秒ほど遅れて聞こえることがよくあります。叩いた音をパソコンで鳴らすなら、有線のイヤホンやスピーカーがおすすめです。",
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    match notes.is_empty() {
        false => {
            ui::paragraph(
                c,
                g,
                &notes.join("\n"),
                left,
                y + 134.0,
                inner,
                20.0,
                y + h - 6.0,
                &ui::plain(14.0, ui::ORANGE),
            );
        }
        true => {
            if let Some(l) = s.latency {
                ui::text(
                    c,
                    g,
                    t("Buffer", "バッファ"),
                    left,
                    y + 134.0,
                    &label,
                    inner,
                );
                ui::text_right(
                    c,
                    g,
                    &format!("{:.1} ms", l.buffer_ms),
                    x + w - 14.0,
                    y + 134.0,
                    &ui::plain(15.0, ui::DIM),
                    inner / 2.0,
                );
            }
        }
    }
}

/// 音量ミキサーの見本。全体と系統ごとの音量を縦のつまみで並べ、`selected`（全体が 0、系統は 1〜）を明るくする
fn preview_mixer(
    c: &Canvas,
    g: &mut Gfx,
    cfg: &Config,
    selected: Option<usize>,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    let names = [
        t("Master", "全体"),
        "BGM",
        t("Hit Sounds", "叩いた音"),
        t("Metronome", "メトロノーム"),
        t("Menu", "効果音"),
    ];
    let mut levels = vec![i64::from(cfg.master_volume())];
    levels.extend(settings::VOLUMES.iter().map(|k| cfg.settings.number(k)));
    let col = (w - 24.0) / names.len() as f32;
    let (top, bottom) = (y + 40.0, y + h - 34.0);
    let track = bottom - top;
    for (i, (name, level)) in names.iter().zip(&levels).enumerate() {
        let cx = x + 12.0 + col * (i as f32 + 0.5);
        let sel = selected == Some(i);
        if sel {
            ui::round_fill(
                c,
                cx - col / 2.0 + 3.0,
                y + 6.0,
                col - 6.0,
                h - 12.0,
                6.0,
                Color32::from_white_alpha(18),
            );
        }
        // 全体のあとに区切り
        if i == 1 {
            c.fill(
                cx - col / 2.0,
                top,
                1.0,
                track,
                Color32::from_white_alpha(40),
            );
        }
        let v = (*level as f32 / 100.0).clamp(0.0, 1.0);
        let (fill, knob, text) = if sel {
            (ui::ORANGE, ui::YELLOW, ui::YELLOW)
        } else {
            (
                Color32::from_rgb(168, 110, 46),
                Color32::from_rgb(220, 214, 236),
                ui::DIM,
            )
        };
        ui::text_center(
            c,
            g,
            &level.to_string(),
            cx,
            y + 12.0,
            &ui::bold(16.0, text),
            col - 4.0,
        );
        ui::round_fill(
            c,
            cx - 4.0,
            top,
            8.0,
            track,
            4.0,
            Color32::from_white_alpha(30),
        );
        if v > 0.0 {
            ui::round_fill(c, cx - 4.0, bottom - track * v, 8.0, track * v, 4.0, fill);
        }
        let ky = bottom - track * v;
        ui::round_fill(c, cx - 14.0, ky - 5.0, 28.0, 10.0, 3.0, knob);
        ui::text_center(
            c,
            g,
            name,
            cx,
            bottom + 10.0,
            &ui::plain(12.0, text),
            col - 4.0,
        );
    }
}

/// 譜面の速さの見本（7 本のレーンに音符を流す）
fn preview_scroll(
    c: &Canvas,
    g: &mut Gfx,
    speed: f32,
    (x, y, w, h): (f32, f32, f32, f32),
    since: Instant,
) {
    let clip = c.with_clip(c.rect(x, y, w, h));
    let lanes = 7;
    let lw = (w - 40.0) / lanes as f32;
    let judge = y + h - 34.0;
    // 本当の速さの 3 割（見本の窓は演奏の画面より短いので）
    let px_per_ms = speed * 0.3;
    let shown = scroll_text(scroll_step(speed));
    let now = since.elapsed().as_secs_f32() * 1000.0;
    let beat = 250.0;
    for i in 0..lanes {
        let lx = x + 20.0 + i as f32 * lw;
        clip.fill(
            lx,
            y + 8.0,
            lw - 2.0,
            h - 16.0,
            Color32::from_white_alpha(10),
        );
        let color = [
            Pad::LC,
            Pad::HH,
            Pad::SD,
            Pad::BD,
            Pad::HT,
            Pad::FT,
            Pad::CY,
        ][i]
            .color();
        // レーンごとにずらした拍に音符を置く
        let phase = ((i * 37) % 8) as f32 * beat / 2.0;
        let first = ((now - phase) / (beat * 2.0)).floor() as i64;
        for k in first..first + 12 {
            let t = phase + k as f32 * beat * 2.0;
            let ny = judge - (t - now) * px_per_ms;
            if ny < y || ny > judge + 6.0 {
                continue;
            }
            clip.fill(lx + 2.0, ny - 4.0, lw - 6.0, 7.0, color);
        }
    }
    clip.fill(x + 20.0, judge, w - 40.0, 3.0, ui::YELLOW);
    ui::text(
        c,
        g,
        &tf!("Speed {shown}", "速さ {shown}"),
        x + 10.0,
        y + h - 22.0,
        &ui::plain(13.0, ui::MUTED),
        w - 20.0,
    );
}

/// ずれの表示の見本（判定の文字と、ずれの数字）
fn preview_lag(c: &Canvas, g: &mut Gfx, cfg: &Config, (x, y, w, h): (f32, f32, f32, f32)) {
    let blue = Color32::from_rgb(74, 168, 255);
    let red = Color32::from_rgb(255, 74, 74);
    let (early, late) = if cfg.show_lag_time_color == 1 {
        (red, blue)
    } else {
        (blue, red)
    };
    let samples = [
        ("PERFECT", -3, Color32::from_rgb(255, 232, 106)),
        ("GREAT", 18, Color32::from_rgb(125, 255, 156)),
        ("GOOD", -41, Color32::from_rgb(122, 215, 255)),
    ];
    for (i, (judge, lag, color)) in samples.into_iter().enumerate() {
        let cx = x + w / 6.0 + i as f32 * w / 3.0;
        ui::text_center(
            c,
            g,
            judge,
            cx,
            y + 56.0,
            &ui::bold(19.0, color),
            w / 3.0 - 6.0,
        );
        let shown = match cfg.show_lag_time {
            0 => false,
            2 => judge != "PERFECT",
            _ => true,
        };
        if shown {
            let style = ui::bold(22.0, if lag < 0 { early } else { late });
            ui::text_center(c, g, &format!("{lag:+}"), cx, y + 90.0, &style, w / 3.0);
        }
    }
    ui::text(
        c,
        g,
        t(
            "Colors for early (-) and late (+)",
            "早い（-）と遅い（+）の色",
        ),
        x + 12.0,
        y + h - 22.0,
        &ui::plain(13.0, ui::MUTED),
        w - 24.0,
    );
}

/// 補正の見本（ちょうどの線と、補正でずらした線）
fn preview_offset(
    c: &Canvas,
    g: &mut Gfx,
    ms: i64,
    input: bool,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    let cx = x + w / 2.0;
    let scale = (w / 2.0 - 30.0) / OFFSET_RANGE as f32;
    let ay = y + 100.0;
    c.fill(x + 20.0, ay, w - 40.0, 2.0, Color32::from_white_alpha(60));
    c.fill(
        cx - 1.0,
        ay - 40.0,
        2.0,
        80.0,
        Color32::from_white_alpha(140),
    );
    ui::text_center(
        c,
        g,
        t("On Time", "ちょうど"),
        cx,
        ay - 62.0,
        &ui::plain(13.0, ui::DIM),
        100.0,
    );
    let mx = cx + ms as f32 * scale;
    c.fill(mx - 2.0, ay - 30.0, 4.0, 60.0, ui::ORANGE);
    let label = if input {
        match ms {
            0 => t("No Offset", "補正なし").to_owned(),
            m if m > 0 => tf!(
                "Hits are judged {m} ms earlier",
                "叩いた時刻を {m} ms 早めて判定"
            ),
            m => tf!(
                "Hits are judged {} ms later",
                "叩いた時刻を {} ms 遅らせて判定",
                -m
            ),
        }
    } else {
        match ms {
            0 => t("No Offset", "補正なし").to_owned(),
            m if m > 0 => tf!("Notes are drawn {m} ms later", "譜面を {m} ms 遅らせて表示"),
            m => tf!(
                "Notes are drawn {} ms earlier",
                "譜面を {} ms 早めて表示",
                -m
            ),
        }
    };
    ui::text_center(
        c,
        g,
        &label,
        cx,
        ay + 44.0,
        &ui::bold(16.0, Color32::WHITE),
        w - 24.0,
    );
    ui::text(
        c,
        g,
        &tf!(
            "-{0:.0} to +{0:.0} ms",
            "-{0:.0} 〜 +{0:.0} ms",
            OFFSET_RANGE
        ),
        x + 12.0,
        y + h - 22.0,
        &ui::plain(13.0, ui::MUTED),
        w - 24.0,
    );
}

/// ドラムの配置図。`lit` のレーンを光らせ、割り当てを添える
fn preview_kit(
    c: &Canvas,
    g: &mut Gfx,
    info: &ConfigInfo<'_>,
    lit: Option<DrumLane>,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    for lane in LANES {
        let p = ui::lane_spot_in(lane, x + 30.0, y + 26.0, w - 60.0, h - 66.0);
        let sources = info.lanes.get(&lane).map_or(&[][..], Vec::as_slice);
        let notes = sources
            .iter()
            .filter(|s| s.source != keyboard())
            .flat_map(|s| s.inputs.iter().cloned())
            .collect::<Vec<_>>()
            .join(",");
        ui::pad_circle(
            c,
            g,
            p.x,
            p.y,
            19.0,
            ui::lane_color(lane),
            short_lane(lane),
            &notes,
            lit == Some(lane),
        );
    }
    ui::text(
        c,
        g,
        t(
            "Under each circle: the assigned note number",
            "丸の下は割り当てたノート番号",
        ),
        x + 12.0,
        y + h - 22.0,
        &ui::plain(13.0, ui::MUTED),
        w - 24.0,
    );
}

/// 自動演奏の見本（自動で叩くレーンを光らせる）
fn preview_auto(c: &Canvas, g: &mut Gfx, cfg: &Config, (x, y, w, h): (f32, f32, f32, f32)) {
    let auto = cfg.settings.auto_lanes();
    for lane in LANES {
        let p = ui::lane_spot_in(lane, x + 30.0, y + 26.0, w - 60.0, h - 66.0);
        let on = auto.contains(&lane);
        ui::pad_circle(
            c,
            g,
            p.x,
            p.y,
            19.0,
            ui::lane_color(lane),
            short_lane(lane),
            if on { t("Auto", "自動") } else { "" },
            on,
        );
    }
    ui::text(
        c,
        g,
        t(
            "Lit lanes are played automatically",
            "光っているレーンを自動で叩きます",
        ),
        x + 12.0,
        y + h - 22.0,
        &ui::plain(13.0, ui::MUTED),
        w - 24.0,
    );
}

/// 配置図に書くレーンの短い名前
fn short_lane(lane: DrumLane) -> &'static str {
    match lane {
        DrumLane::LC => "LC",
        DrumLane::HH => "HH",
        DrumLane::HHO => "HHO",
        DrumLane::SD => "SD",
        DrumLane::BD => "BD",
        DrumLane::HT => "HT",
        DrumLane::LT => "LT",
        DrumLane::FT => "FT",
        DrumLane::CY => "CY",
        DrumLane::RD => "RD",
        DrumLane::LP => "LP",
        DrumLane::LBD => "LBD",
    }
}

/// 選択肢か数を選ぶ窓
fn draw_picker(c: &Canvas, g: &mut Gfx, r: &Row, x: f32) {
    const Y: f32 = 200.0;
    const W: f32 = 330.0;
    c.cover(Color32::from_black_alpha(90));
    g.block(Press::Outside);
    let title = ui::bold(20.0, Color32::WHITE);
    let note = ui::plain(14.0, ui::DIM);
    if let Ctl::Number { fmt, default, .. } = &r.ctl {
        ui::pick_panel(c, x, Y, W, 210.0);
        g.clickable((x, Y, W, 210.0), Press::Nothing);
        g.clickable(
            (x + W / 2.0 - 60.0, Y + 48.0, 120.0, 36.0),
            Press::Step(0, 1),
        );
        g.clickable(
            (x + W / 2.0 - 60.0, Y + 132.0, 120.0, 36.0),
            Press::Step(0, -1),
        );
        ui::text(
            c,
            g,
            r.name.trim_start(),
            x + 20.0,
            Y + 14.0,
            &title,
            W - 40.0,
        );
        ui::triangle(c, x + W / 2.0, Y + 66.0, 18.0, -2, ui::YELLOW);
        ui::text_center(
            c,
            g,
            &r.value,
            x + W / 2.0,
            Y + 86.0,
            &ui::glow(40.0),
            W - 20.0,
        );
        ui::triangle(c, x + W / 2.0, Y + 150.0, 18.0, 2, ui::YELLOW);
        let text = match default {
            Some(d) => tf!("Default {}", "既定 {}", fmt.show(*d)),
            None => String::new(),
        };
        ui::text(c, g, &text, x + 20.0, Y + 178.0, &note, W - 40.0);
        return;
    }
    let Some((labels, at)) = r.options() else {
        return;
    };
    let default = match &r.ctl {
        Ctl::Toggle { default, .. } => default.map(|d| if d { 0 } else { 1 }),
        Ctl::Choice { default, .. } => *default,
        _ => None,
    };
    // 長い選択肢は、選んでいる所のまわりの PICK_ROWS 個だけを出し、下に何番目かを出す
    let long = labels.len() > PICK_ROWS;
    let (top, shown) = if long {
        let at = at.unwrap_or(0);
        let top = at
            .saturating_sub(PICK_ROWS / 2)
            .min(labels.len() - PICK_ROWS);
        (top, PICK_ROWS)
    } else {
        (0, labels.len())
    };
    let y0 = if long { 60.0 } else { Y };
    let h = 64.0 + shown as f32 * 38.0 + if long { 30.0 } else { 0.0 };
    ui::pick_panel(c, x, y0, W, h);
    g.clickable((x, y0, W, h), Press::Nothing);
    ui::text(
        c,
        g,
        r.name.trim_start(),
        x + 20.0,
        y0 + 14.0,
        &title,
        W - 40.0,
    );
    if long {
        let n = at.map_or(0, |a| a + 1);
        ui::text(
            c,
            g,
            &format!("{n} / {}", labels.len()),
            x + 20.0,
            y0 + h - 34.0,
            &note,
            W - 40.0,
        );
        // 送り具合の帯
        let track = shown as f32 * 38.0;
        let bar = (track * shown as f32 / labels.len() as f32).max(18.0);
        let by = (track - bar) * top as f32 / (labels.len() - shown) as f32;
        c.fill(
            x + W - 8.0,
            y0 + 54.0,
            3.0,
            track,
            Color32::from_white_alpha(20),
        );
        c.fill(x + W - 8.0, y0 + 54.0 + by, 3.0, bar, ui::ORANGE);
    }
    for (i, label) in labels.iter().enumerate().skip(top).take(shown) {
        let ly = y0 + 54.0 + (i - top) as f32 * 38.0;
        g.clickable((x + 10.0, ly - 2.0, W - 20.0, 38.0), Press::Row(i));
        let sel = Some(i) == at;
        if sel {
            ui::selection(c, x + 10.0, ly, W - 20.0, 34.0, 1.0);
        }
        let style = if sel {
            ui::bold(18.0, ui::YELLOW)
        } else {
            ui::plain(18.0, ui::TEXT)
        };
        let lw = ui::text(c, g, label, x + 26.0, ly + 6.0, &style, W - 120.0);
        if Some(i) == default {
            ui::text(
                c,
                g,
                t(" (Default)", "（既定）"),
                x + 30.0 + lw,
                ly + 9.0,
                &note,
                80.0,
            );
        }
    }
}

/// 取り消せない操作の確かめ
fn draw_confirm(c: &Canvas, g: &mut Gfx, cf: &Confirm) {
    c.cover(Color32::from_black_alpha(128));
    g.block(Press::Nothing);
    ui::pick_panel(c, 390.0, 250.0, 500.0, 190.0);
    ui::paragraph(
        c,
        g,
        &cf.text,
        416.0,
        274.0,
        448.0,
        26.0,
        366.0,
        &ui::plain(17.0, Color32::WHITE),
    );
    for (i, label) in [t("Yes", "はい"), t("No", "いいえ")]
        .into_iter()
        .enumerate()
    {
        let bx = 440.0 + i as f32 * 210.0;
        g.clickable((bx, 372.0, 180.0, 44.0), Press::Row(i));
        let sel = (i == 0) == cf.yes;
        if sel {
            ui::selection(c, bx, 372.0, 180.0, 44.0, 1.0);
        } else {
            ui::round_frame(
                c,
                bx,
                372.0,
                180.0,
                44.0,
                3.0,
                1.0,
                Color32::from_white_alpha(77),
            );
        }
        let style = if sel {
            ui::bold(18.0, ui::YELLOW)
        } else {
            ui::plain(18.0, ui::TEXT)
        };
        ui::text_center(c, g, label, bx + 90.0, 383.0, &style, 170.0);
    }
}

/// プレイヤー名を打つ欄。返すのは欄とカーソルの場所
fn draw_name(c: &Canvas, g: &mut Gfx, f: &TextField) -> (Rect, Rect) {
    const X: f32 = 410.0;
    const Y: f32 = 236.0;
    const W: f32 = 460.0;
    c.cover(Color32::from_black_alpha(140));
    ui::pick_panel(c, X - 20.0, Y, W + 40.0, 158.0);
    g.block(Press::Outside);
    g.clickable((X - 20.0, Y, W + 40.0, 158.0), Press::Nothing);
    ui::text(
        c,
        g,
        player_name_label(),
        X,
        Y + 18.0,
        &ui::bold(20.0, Color32::WHITE),
        W,
    );
    let box_y = Y + 56.0;
    TextField::draw_frame(c, X, box_y, W);
    let hint = t("Type a name", "名前を入力");
    let cursor = f.draw(c, g, (X + 16.0, box_y, W - 32.0), hint);
    ui::paragraph(
        c,
        g,
        t(
            "Type with the keyboard. Leave it blank to show no name.",
            "キーボードで入力します。空のまま決めると、名前を出しません。",
        ),
        X,
        box_y + text_field::H + 14.0,
        W,
        22.0,
        Y + 152.0,
        &ui::plain(15.0, ui::DIM),
    );
    (c.rect(X, box_y, W, text_field::H), cursor)
}

fn player_name_label() -> &'static str {
    t("Player Name", "プレイヤー名")
}

/// 残りの時間の帯
fn countdown(c: &Canvas, x: f32, y: f32, w: f32, h: f32, left: f32) {
    ui::round_fill(c, x, y, w, h, h / 2.0, Color32::from_white_alpha(30));
    if left > 0.0 {
        ui::round_fill(c, x, y, w * left.min(1.0), h, h / 2.0, ui::ORANGE);
    }
}

/// レーンを決定してから叩くのを待つ窓
fn draw_wait(c: &Canvas, g: &mut Gfx, target: Target, since: Instant, info: &ConfigInfo<'_>) {
    c.cover(Color32::from_black_alpha(140));
    ui::pick_panel(c, 390.0, 230.0, 500.0, 230.0);
    g.block(Press::Outside);
    g.clickable((390.0, 230.0, 500.0, 230.0), Press::Nothing);
    ui::text_center(
        c,
        g,
        &tf!(
            "Hit the pad to add to {}",
            "{}に追加するパッドを叩いてください",
            target_label(target)
        ),
        640.0,
        254.0,
        &ui::bold(22.0, Color32::WHITE),
        460.0,
    );
    let sources = match target {
        Target::Lane(lane) => info.lanes.get(&lane).map(Vec::as_slice),
        Target::Kinds(KindSet::ALL) => Some(info.all_kinds.as_slice()),
        Target::Kinds(kinds) => kinds
            .iter()
            .next()
            .and_then(|k| info.kinds.get(&k))
            .map(Vec::as_slice),
        Target::Extra(i) => info.extras.get(usize::from(i)).map(Vec::as_slice),
    };
    let now = lane_value(sources.unwrap_or_default());
    ui::text_center(
        c,
        g,
        &tf!("Current: {now}", "現在: {now}"),
        640.0,
        296.0,
        &ui::plain(15.0, ui::DIM),
        460.0,
    );
    ui::text_center(
        c,
        g,
        match target {
            Target::Lane(_) => t(
                "A pad or key already assigned to this lane gets removed",
                "このレーンに割り当て済みのパッドやキーなら外します",
            ),
            Target::Kinds(KindSet::ALL) => t(
                "A pad already on all of them gets removed from all",
                "すべてに割り当て済みのパッドなら、すべてから外します",
            ),
            Target::Kinds(_) => t(
                "A pad already assigned to this sound gets removed",
                "この音に割り当て済みのパッドなら外します",
            ),
            Target::Extra(_) => t(
                "A pad already assigned to this lane gets removed",
                "このレーンに割り当て済みのパッドなら外します",
            ),
        },
        640.0,
        322.0,
        &ui::plain(15.0, ui::DIM),
        460.0,
    );
    let left = 1.0 - since.elapsed().as_secs_f32() / WAIT_FOR.as_secs_f32();
    countdown(c, 450.0, 370.0, 380.0, 10.0, left);
    let secs = (left * WAIT_FOR.as_secs_f32()).ceil().max(0.0);
    ui::text_center(
        c,
        g,
        &tf!(
            "Canceling in {secs:.0} s (Esc on the keyboard)",
            "あと {secs:.0} 秒でキャンセル（キーボードは Esc）"
        ),
        640.0,
        396.0,
        &ui::plain(14.0, ui::DIM),
        460.0,
    );
}

/// 順に叩いて割り当てる画面
fn draw_flow(c: &Canvas, g: &mut Gfx, f: &Flow, info: &ConfigInfo<'_>) {
    // 下の画面は見せない（色を混ぜるのが線形なので、少しでも透かすと思ったより透ける）
    c.cover(Color32::from_rgb(6, 4, 14));
    g.block(Press::Nothing);
    let lane = PADS[f.at.min(PADS.len() - 1)];
    ui::text_center(
        c,
        g,
        &tf!(
            "Assign by Hitting   {} / {}",
            "順に叩いて割り当てる　{} / {}",
            f.at + 1,
            PADS.len()
        ),
        640.0,
        112.0,
        &ui::plain(16.0, ui::DIM),
        800.0,
    );
    ui::text_center(
        c,
        g,
        &tf!("Hit {}", "{}を叩いてください", lane_label(lane)),
        640.0,
        142.0,
        &ui::edged(40.0),
        1000.0,
    );
    for (i, l) in PADS.iter().enumerate() {
        let (px, py) = ui::lane_spot(*l);
        let sub = if i < f.at {
            f.got[i]
                .clone()
                .unwrap_or_else(|| t("Skipped", "スキップ").to_owned())
        } else if i == f.at {
            t("Now", "今ここ").to_owned()
        } else {
            lane_brief(info.lanes.get(l).map_or(&[][..], Vec::as_slice))
        };
        ui::pad_circle(
            c,
            g,
            px,
            py,
            46.0,
            ui::lane_color(*l),
            lane_label(*l),
            &sub,
            i == f.at,
        );
    }
    let left = 1.0 - f.since.elapsed().as_secs_f32() / FLOW_STEP.as_secs_f32();
    countdown(c, 490.0, 646.0, 300.0, 6.0, left);
    let secs = (left * FLOW_STEP.as_secs_f32()).ceil().max(0.0);
    ui::text_center(
        c,
        g,
        &tf!(
            "Next lane in {secs:.0} s without a hit",
            "叩かずに {secs:.0} 秒で次のレーンへ"
        ),
        640.0,
        658.0,
        &ui::plain(14.0, ui::DIM),
        600.0,
    );
}

/// 叩いて確かめているあいだの操作の案内
fn check_hints() -> Vec<ui::Hint<'static>> {
    vec![(
        &[
            Pad::LC,
            Pad::HH,
            Pad::SD,
            Pad::HT,
            Pad::LT,
            Pad::FT,
            Pad::CY,
            Pad::RD,
            Pad::BD,
        ],
        t(
            "Hit the part shown (skips after 8 s; on the keyboard, Space skips and Esc stops)",
            "言われた所を叩く（8 秒で飛ばす・キーボードは Space で飛ばす / Esc でやめる）",
        ),
    )]
}

/// 叩いて確かめているところ（叩いてもらう所、ドラムの配置図、直前の結果、待つ時間）
fn draw_check(c: &Canvas, g: &mut Gfx, ch: &Check) {
    c.cover(Color32::from_rgb(6, 4, 14));
    g.block(Press::Nothing);
    let Some(step) = ch.step() else {
        return;
    };
    ui::text_center(
        c,
        g,
        &tf!(
            "Check by Hitting ({})   {} / {}",
            "叩いて確かめる（{}）　{} / {}",
            ch.model.label(),
            ch.at + 1,
            ch.steps.len()
        ),
        640.0,
        112.0,
        &ui::plain(16.0, ui::DIM),
        900.0,
    );
    ui::text_center(c, g, &step.prompt(), 640.0, 142.0, &ui::edged(40.0), 1100.0);
    let now = step.lane();
    for lane in [
        DrumLane::LC,
        DrumLane::HHO,
        DrumLane::HH,
        DrumLane::LP,
        DrumLane::SD,
        DrumLane::HT,
        DrumLane::BD,
        DrumLane::LBD,
        DrumLane::LT,
        DrumLane::FT,
        DrumLane::CY,
        DrumLane::RD,
    ] {
        let done: Vec<Outcome> = (0..ch.at)
            .filter(|&i| ch.steps[i].lane() == Some(lane))
            .map(|i| ch.outcome(i))
            .collect();
        let sub = if Some(lane) == now {
            t("Now", "今ここ").to_owned()
        } else if done.iter().any(|o| matches!(o, Outcome::Other { .. })) {
            t("✗ Different", "✗ 表と違う").to_owned()
        } else if done.iter().any(|o| matches!(o, Outcome::Match { .. })) {
            "✓".to_owned()
        } else {
            String::new()
        };
        let (px, py) = ui::lane_spot(lane);
        ui::pad_circle(
            c,
            g,
            px,
            py,
            46.0,
            ui::lane_color(lane),
            lane_label(lane),
            &sub,
            Some(lane) == now,
        );
    }
    // 直前の場所の結果（叩いてほしい所のすぐ下）
    if let Some(i) = ch.at.checked_sub(1) {
        let last = &ch.steps[i];
        let expected = model_check::notes_text(&last.notes);
        let (text, color) = match ch.outcome(i) {
            Outcome::Match { note, .. } => (
                tf!("{}: {note} ✓", "{}: {note} ✓", last.label()),
                ui::STRONG,
            ),
            Outcome::Other { note, .. } => (
                tf!(
                    "{}: got {note} (table: {expected})",
                    "{}: 届いたのは {note}（表は {expected}）",
                    last.label()
                ),
                ui::DANGER,
            ),
            Outcome::Skipped => (tf!("{}: skipped", "{}: 飛ばした", last.label()), ui::DIM),
        };
        ui::text_center(c, g, &text, 640.0, 204.0, &ui::plain(18.0, color), 1100.0);
    }
    let left = 1.0 - ch.since.elapsed().as_secs_f32() / model_check::STEP_FOR.as_secs_f32();
    countdown(c, 490.0, 646.0, 300.0, 6.0, left);
    let secs = (left * model_check::STEP_FOR.as_secs_f32()).ceil().max(0.0);
    ui::text_center(
        c,
        g,
        &tf!(
            "Skips in {secs:.0} s without a hit",
            "叩かずに {secs:.0} 秒で次へ"
        ),
        640.0,
        658.0,
        &ui::plain(14.0, ui::DIM),
        600.0,
    );
}

/// 画面の下の短い知らせ
fn draw_toast(c: &Canvas, g: &mut Gfx, text: &str) {
    let style = ui::plain(18.0, Color32::WHITE);
    let w = ui::text_width(g, text, &style).min(900.0) + 40.0;
    let x = 640.0 - w / 2.0;
    c.fill(
        x,
        626.0,
        w,
        40.0,
        Color32::from_rgba_premultiplied(10, 8, 18, 235),
    );
    ui::round_frame(c, x, 626.0, w, 40.0, 2.0, 1.0, ui::ORANGE);
    ui::text_center(c, g, text, 640.0, 635.0, &style, 900.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(config: &Config) -> ConfigInfo<'_> {
        ConfigInfo {
            config,
            song_kinds: &[],
            backups: &[],
            rollback: None,
            song_places: None,
            song_base: None,
            song_quiet: false,
            song_mixed: false,
            song_favorite: false,
            last_hit: None,
            kinds: BTreeMap::new(),
            all_kinds: Vec::new(),
            extras: Default::default(),
            lanes: BTreeMap::from([(
                DrumLane::SD,
                vec![
                    LaneSource {
                        source: "V51".to_owned(),
                        inputs: vec!["38".to_owned(), "40".to_owned()],
                    },
                    LaneSource {
                        source: keyboard().to_owned(),
                        inputs: vec!["D".to_owned()],
                    },
                ],
            )]),
            devices: vec![
                DeviceRow {
                    name: "V51".to_owned(),
                    id: "v51".to_owned(),
                    open: true,
                    error: None,
                    disabled: false,
                    preset: Preset::detect("V51"),
                    default_preset: Preset::detect("V51"),
                    channel: 0,
                    min_velocity: 0,
                    retrigger_ms: 0,
                    changes: 0,
                    last: Some("ch10 ノート 38 ベロシティ 100 → スネア".to_owned()),
                },
                DeviceRow {
                    name: "Finger Drum Pad".to_owned(),
                    id: "fgdp".to_owned(),
                    open: true,
                    error: None,
                    disabled: false,
                    preset: Preset::GeneralMidi,
                    default_preset: Preset::GeneralMidi,
                    channel: 10,
                    min_velocity: 8,
                    retrigger_ms: 15,
                    changes: 3,
                    last: None,
                },
            ],
            scanning: None,
            song_count: 3,
            song: true,
            play: None,
            timing: None,
            monitors: &[],
            import: None,
            kit: None,
            module: None,
            update: update::View::default(),
            check: None,
        }
    }

    fn find(rows: &[Row], id: ItemId) -> usize {
        rows.iter().position(|r| r.id == Some(id)).unwrap()
    }

    /// 一覧を開いて `id` の行を選んだ画面
    fn at(page: Page, rows: &[Row], id: ItemId) -> ConfigView {
        let mut v = ConfigView::new();
        v.focus_list = true;
        let cat = match page {
            Page::Cat(c) => c,
            _ => Cat::Input,
        };
        v.cat = CATS.iter().position(|&c| c == cat).unwrap();
        v.stack = vec![Level {
            page: Page::Cat(cat),
            cursor: 0,
        }];
        if !matches!(page, Page::Cat(_)) {
            v.stack.push(Level { page, cursor: 0 });
        }
        *v.cursor_mut() = find(rows, id);
        v
    }

    fn screens() -> Vec<MonitorInfo> {
        let m = |name: &str, x: i32, w: i32, h: i32, primary: bool| MonitorInfo {
            name: name.to_owned(),
            rect: window_mode::Rect { x, y: 0, w, h },
            hz: Some(60),
            primary,
        };
        vec![
            m(r"\\.\DISPLAY1", 0, 2560, 1440, true),
            m(r"\\.\DISPLAY2", 2560, 1920, 1080, false),
        ]
    }

    #[test]
    fn notes_inside_a_circle_are_kept_short() {
        let source = |name: &str, inputs: &[&str]| LaneSource {
            source: name.to_owned(),
            inputs: inputs.iter().map(|&i| i.to_owned()).collect(),
        };
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let keys = source(keyboard(), &["J"]);
        assert_eq!(lane_brief(&[]), "-");
        assert_eq!(lane_brief(std::slice::from_ref(&keys)), "キー J");
        // 2 台で同じ番号は 1 つに。パッドがあればキーは省く
        let a = source("V51", &["41", "43"]);
        let b = source("TD-17", &["43", "58"]);
        assert_eq!(lane_brief(&[a, b, keys]), "41 43 58");
        let many = source("V51", &["39", "41", "43", "58"]);
        assert_eq!(lane_brief(&[many]), "39 41 43…");
    }

    #[test]
    fn import_pages_list_sources_and_toggle_items() {
        let c = Config::default();
        let root = std::env::temp_dir().join("nxt-import-view");
        let source = nx::Source {
            found: nx::Found {
                config: root.join("Config.ini"),
                root,
                format: nx::Format::Ini,
                exe: Some("DTXManiaNX.exe".to_owned()),
                shortcut: None,
            },
            ini: nx::Ini::parse(
                "[System]\nVersion=v2.0.0 Beta (20260121)\nDamageLevel=0\nRisky=0\nSoundDeviceType=1\n[DrumsKeyAssign]\nSD=M038,J012\n",
            ),
            family: nx::Family::NxV2,
            version: Some("v2.0.0 Beta (20260121)".to_owned()),
            saved: None,
        };
        let japanese = |s: &str| {
            s.chars()
                .any(|ch| matches!(ch, '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}'))
        };
        for lang in Lang::ALL {
            let _lang = i18n::scoped(lang);
            let plan = takeover::plan(&source, &c, &[]);
            let sources = [source.clone()];
            let mut i = info(&c);
            i.import = Some(ImportInfo {
                sources: &sources,
                searching: false,
                plan: Some(&plan),
                error: Some("x"),
                backup: Some("11/25 18:40"),
            });
            // 入口と、引き継ぐ前に戻す（確かめてから）
            let app = rows(Page::Cat(Cat::App), &i);
            assert!(app.iter().any(|r| r.id == Some(ItemId::Import)));
            assert!(app.iter().any(|r| r.id == Some(ItemId::ImportUndo)
                && matches!(r.ctl, Ctl::Action { confirm: Some(_) })));
            // どの DTXMania から
            let from = rows(Page::Import, &i);
            assert!(from.iter().any(|r| r.id == Some(ItemId::ImportSource(0))
                && r.name.starts_with("DTXManiaNX v2.0.0")));
            assert!(from.iter().any(|r| r.id == Some(ItemId::ImportPickFile)));
            assert!(from.iter().any(|r| r.id == Some(ItemId::ImportPickFolder)));
            // 引き継ぐ項目: 先頭は引き継ぐ、MIDI の機器と写す先、ゲージの減り方、引き継げないもの
            let items = rows(Page::ImportItems, &i);
            assert_eq!(items[0].id, Some(ItemId::ImportApply));
            assert!(
                items.iter().any(
                    |r| r.id == Some(ItemId::ImportMidi(0)) && r.ctl == Ctl::Check { on: true }
                )
            );
            assert!(
                items
                    .iter()
                    .any(|r| r.id == Some(ItemId::ImportMidiTarget(0)))
            );
            let k = plan
                .items
                .iter()
                .position(|it| it.raw == "DamageLevel=0")
                .unwrap();
            let damage = items
                .iter()
                .find(|r| r.id == Some(ItemId::ImportItem(k)))
                .unwrap();
            assert_eq!(damage.ctl, Ctl::Check { on: true });
            assert!(damage.value.contains('→'));
            assert!(
                items
                    .iter()
                    .any(|r| r.id == Some(ItemId::ImportRejected(0)))
            );
            if lang == Lang::En {
                for r in app.iter().chain(&from).chain(&items) {
                    for text in [&r.name, &r.value, &r.desc] {
                        let text = text.replace(crate::credits::VOICE, "");
                        assert!(!japanese(&text), "{text}");
                    }
                }
            }
            // 印は左右と決定で切り替える
            let mut view = at(Page::ImportItems, &items, ItemId::ImportItem(k));
            for input in [ConfigInput::Right, ConfigInput::Left, ConfigInput::Decide] {
                let r = view.input(input, &items);
                assert_eq!(
                    r.action,
                    Some(ConfigAction::Set(ItemId::ImportItem(k), 0)),
                    "{input:?}"
                );
            }
        }
    }

    #[test]
    fn audio_device_row_lists_devices_and_keeps_a_missing_pick() {
        use crate::output::{DeviceInfo, Devices};
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut c = Config::default();
        let devices = Devices {
            list: vec![
                DeviceInfo {
                    id: "wasapi:a".into(),
                    name: "スピーカー (X3)".into(),
                    bluetooth: false,
                },
                DeviceInfo {
                    id: "wasapi:b".into(),
                    name: "ヘッドホン (BT)".into(),
                    bluetooth: true,
                },
            ],
            default: Some("スピーカー (X3)".into()),
        };
        let r = audio_device_row(&c, &devices);
        assert_eq!(r.value, "既定（スピーカー (X3)）");
        assert!(!r.changed());
        // 2 つ目を選ぶ
        assert!(set_audio_device(&mut c, &devices, 2));
        assert!(!set_audio_device(&mut c, &devices, 2));
        assert_eq!(c.audio_device.as_ref().unwrap().id, "wasapi:b");
        let r = audio_device_row(&c, &devices);
        assert_eq!(r.value, "ヘッドホン (BT)");
        assert!(r.changed());
        // 外れたら印の選択肢を足して、選びは消さない
        let gone = Devices {
            list: devices.list[..1].to_vec(),
            default: devices.default.clone(),
        };
        let r = audio_device_row(&c, &gone);
        assert_eq!(r.value, "ヘッドホン (BT)（未接続）");
        assert_eq!(r.options().unwrap().1, Some(2));
        assert!(!set_audio_device(&mut c, &gone, 2));
        assert_eq!(c.audio_device.as_ref().unwrap().id, "wasapi:b");
        // まだ調べていなければ「未接続」と出さない
        let r = audio_device_row(&c, &Devices::default());
        assert_eq!(r.value, "ヘッドホン (BT)");
        // 既定に戻す
        assert!(set_audio_device(&mut c, &devices, 0));
        assert_eq!(c.audio_device, None);
        // 音の分類の出力の小見出しにある
        let rows = rows(Page::Cat(Cat::Sound), &info(&c));
        assert!(rows.iter().any(|r| r.id == Some(ItemId::AudioDevice)));
    }

    #[test]
    fn monitor_row_follows_display_mode_and_lists_the_screens() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut c = Config::default();
        let list = screens();
        let with_screens = ConfigInfo {
            monitors: &list,
            ..info(&c)
        };
        let rows = rows(Page::Cat(Cat::Display), &with_screens);
        let i = rows
            .iter()
            .position(|r| r.id == Some(ItemId::Table(settings::DISPLAY_MODE)))
            .unwrap();
        let r = &rows[i + 1];
        assert_eq!(r.id, Some(ItemId::Monitor));
        assert_eq!(r.value, MONITOR_AUTO.get());
        assert_eq!(
            r.options().unwrap().0,
            [
                MONITOR_AUTO.get(),
                "1：2560×1440 60Hz（メイン）",
                "2：1920×1080 60Hz（メインの右）"
            ]
        );
        assert!(!r.changed());
        // 2 枚目を選ぶ
        assert!(set_monitor(&mut c, &list, 2));
        assert!(!set_monitor(&mut c, &list, 2));
        assert_eq!(c.monitor, Some(list[1].pick()));
        let r = monitor_row(&c, &list);
        assert_eq!(r.value, "2：1920×1080 60Hz（メインの右）");
        assert!(r.changed());
        // 外れたら印の選択肢を足して、選びは消さない
        let r = monitor_row(&c, &list[..1]);
        assert_eq!(r.value, MONITOR_GONE.get());
        assert_eq!(
            r.options().unwrap(),
            (
                vec![
                    MONITOR_AUTO.get().into(),
                    "1：2560×1440 60Hz（メイン）".into(),
                    MONITOR_GONE.get().into()
                ],
                Some(2)
            )
        );
        assert!(!set_monitor(&mut c, &list[..1], 2));
        assert_eq!(c.monitor, Some(list[1].pick()));
        // 自動に戻す
        assert!(set_monitor(&mut c, &list, 0));
        assert_eq!(c.monitor, None);
    }

    #[test]
    fn every_name_follows_the_language_and_no_nx_folder() {
        let c = Config::default();
        let info = info(&c);
        let japanese = |s: &str| {
            s.chars()
                .any(|ch| matches!(ch, '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}'))
        };
        let pages = CATS.iter().map(|&cat| Page::Cat(cat)).chain([
            Page::Quick,
            Page::Pause,
            Page::Mixer,
            Page::Lanes,
        ]);
        for page in pages {
            for lang in Lang::ALL {
                let _lang = i18n::scoped(lang);
                for r in rows(page, &info) {
                    assert!(!r.name.contains("NX"), "{}", r.name);
                    // 機器の名前はそのまま
                    let device = info.devices.iter().any(|d| d.name == r.name);
                    match lang {
                        // 英字だけの名前は無い
                        Lang::Ja if r.selectable() => assert!(
                            device || !r.name.chars().all(|ch| ch.is_ascii() || ch == '　'),
                            "{}",
                            r.name
                        ),
                        Lang::En => {
                            for text in [&r.name, &r.value, &r.desc] {
                                // 声の表記は規約の書き方のまま（キャラの名前は日本語）
                                let text = text.replace(crate::credits::VOICE, "");
                                assert!(!japanese(&text), "{text}");
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn the_language_comes_first_in_general() {
        let mut c = Config::default();
        let r = &rows(Page::Cat(Cat::App), &info(&c))[0];
        assert_eq!(r.id, Some(ItemId::Value(Setting::Language)));
        assert_eq!(r.value, "English");
        // どちらの言語の画面でも、言語の名前はその言語の綴り
        c.set_lang(Lang::Ja);
        let _ja = i18n::scoped(Lang::Ja);
        let r = &rows(Page::Cat(Cat::App), &info(&c))[0];
        assert_eq!(r.value, "日本語");
        assert!(r.name.contains("Language"), "{}", r.name);
    }

    #[test]
    fn every_table_item_appears_once_with_its_label() {
        let mut c = Config::default();
        c.settings.set_raw(settings::RISKY, 0);
        // 追加レーンの行は、2 本使うときに全部出る
        c.settings.set_raw(settings::EXTRA_LANE_COUNT, 2);
        // 音源の音を消す行は、音源をつないでいるときに出る
        let info = ConfigInfo {
            module: Some("V51".to_owned()),
            ..info(&c)
        };
        for d in settings::ALL.iter().filter(|d| settings::available(d)) {
            let found: Vec<Row> = CATS
                .iter()
                .filter(|cat| **cat != Cat::Fav)
                .flat_map(|cat| rows(Page::Cat(*cat), &info))
                .filter(|r| r.id == Some(ItemId::Table(d.key)))
                .collect();
            assert_eq!(found.len(), 1, "{}", d.key);
            assert_eq!(found[0].value, c.settings.label(d.key), "{}", d.key);
        }
        // 0 に名前がある数は、既定の値も名前で出す
        let risky = rows(Page::Cat(Cat::Play), &info)
            .into_iter()
            .find(|r| r.id == Some(ItemId::Table(settings::RISKY)))
            .unwrap();
        assert_eq!(risky.value, "OFF");
        assert_eq!(risky.default_label().as_deref(), Some("OFF"));
    }

    #[test]
    fn the_song_offset_and_advice_follow_the_input_offset() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let c = Config {
            input_offset_ms: 3.0,
            ..Default::default()
        };
        let mut i = info(&c);
        i.timing = Some(TimingInfo {
            song_ms: Some(0),
            advice: engine::lag::Advice {
                global: Some((4.0, 6)),
                song: None,
                global_ms: 3,
                song_ms: 10,
                global_now: 3,
                song_now: 0,
            },
        });
        let pos = |rows: &[Row], id: ItemId| rows.iter().position(|r| r.id == Some(id));
        // 一時停止: 入力の補正（全体）のうしろに続けて
        let pause = rows(Page::Pause, &i);
        let at = pos(&pause, ItemId::Value(Setting::InputAdjust)).unwrap();
        assert_eq!(pause[at + 1].id, Some(ItemId::SongOffset));
        assert!(pause[at + 1].desc.contains("+3 + +0 = +3 ms"));
        assert_eq!(pause[at + 2].id, Some(ItemId::ApplyAdvice));
        assert_eq!(pause[at + 2].value, "この曲の補正 +0 → +10 ms");
        assert!(pause[at].desc.contains("今のままでよさそうです"));
        // 簡易設定: この曲の補正と、この曲だけを変えるおすすめは「この曲」の組の終わり（「全部の曲」の見出しの前）
        i.song = true;
        let quick = rows(Page::Quick, &i);
        assert_eq!(quick[0].name, "この曲");
        let all = quick.iter().position(|r| r.name == "全部の曲").unwrap();
        assert_eq!(quick[all - 3].id, Some(ItemId::SongOffset));
        assert_eq!(quick[all - 2].id, Some(ItemId::ApplyAdvice));
        // 曲のフォルダを開く行は、組の一番下
        assert_eq!(quick[all - 1].id, Some(ItemId::OpenSongFolder));
        let at = pos(&quick, ItemId::Value(Setting::InputAdjust)).unwrap();
        assert!(at > all);
        assert_ne!(quick[at + 1].id, Some(ItemId::SongOffset));
        // 設定の画面は全部の曲の設定だけ（どの曲のことか出ないので、この曲の補正もこの曲だけのおすすめも無い）
        for page in [Page::Cat(Cat::Fav), Page::Cat(Cat::Timing)] {
            let list = rows(page, &i);
            assert!(
                !list
                    .iter()
                    .any(|r| matches!(r.id, Some(ItemId::SongOffset | ItemId::ApplyAdvice))),
                "{page:?}"
            );
        }
        // 全体も変えるおすすめは、簡易設定では入力の補正（全体）のうしろ。設定の画面では全体の分だけ
        i.timing = Some(TimingInfo {
            song_ms: Some(0),
            advice: engine::lag::Advice {
                global: Some((12.0, 6)),
                song: None,
                global_ms: 12,
                song_ms: -4,
                global_now: 3,
                song_now: 0,
            },
        });
        let quick = rows(Page::Quick, &i);
        let at = pos(&quick, ItemId::Value(Setting::InputAdjust)).unwrap();
        assert_eq!(quick[at + 1].id, Some(ItemId::ApplyAdvice));
        assert_eq!(quick[at + 1].value, "全体 +3 → +12、この曲 +0 → -4 ms");
        let all = quick.iter().position(|r| r.name == "全部の曲").unwrap();
        assert_eq!(quick[all - 2].id, Some(ItemId::SongOffset));
        for page in [Page::Cat(Cat::Fav), Page::Cat(Cat::Timing)] {
            let list = rows(page, &i);
            assert!(pos(&list, ItemId::SongOffset).is_none(), "{page:?}");
            let at = pos(&list, ItemId::ApplyAdvice).unwrap();
            assert_eq!(list[at].value, "入力の補正（全体 +3 → +12 ms）");
        }
        // 曲を選んでいなければ全体だけ。すすめるものが無ければ行も無い
        i.timing = Some(TimingInfo {
            song_ms: None,
            advice: engine::lag::Advice {
                global: Some((4.0, 6)),
                song: None,
                global_ms: 3,
                song_ms: 0,
                global_now: 3,
                song_now: 0,
            },
        });
        let rows = rows(Page::Cat(Cat::Timing), &i);
        assert!(
            !rows
                .iter()
                .any(|r| matches!(r.id, Some(ItemId::SongOffset | ItemId::ApplyAdvice)))
        );
    }

    #[test]
    fn values_round_trip_through_the_list_numbers() {
        let mut c = Config::default();
        for (s, v) in [
            (Setting::ScrollSpeed, 14),
            (Setting::InputAdjust, -12),
            (Setting::VisualAdjust, 7),
            (Setting::MasterVolume, 35),
            (Setting::ShowLagTime, 2),
            (Setting::ShowLagTimeColor, 1),
            (Setting::StageFailed, 0),
            (Setting::HitSound, 1),
            (Setting::ShowLagHitCount, 1),
            (Setting::Update, 2),
            (Setting::Update, 1),
        ] {
            set(s, &mut c, v);
            assert_eq!(get(s, &c), v, "{s:?}");
        }
        assert_eq!(Fmt::Speed.show(get(Setting::ScrollSpeed, &c)), "7.0");
        // 範囲の外は端に
        set(Setting::InputAdjust, &mut c, 999);
        assert_eq!(c.input_offset_ms, OFFSET_RANGE);
        set(Setting::ScrollSpeed, &mut c, 0);
        assert_eq!(Fmt::Speed.show(get(Setting::ScrollSpeed, &c)), "0.5");
    }

    #[test]
    fn left_and_right_change_values_in_place_and_stop_at_the_ends() {
        let c = Config::default();
        let list = rows(Page::Cat(Cat::Fav), &info(&c));
        let speed = ItemId::Value(Setting::ScrollSpeed);
        let mut v = at(Page::Cat(Cat::Fav), &list, speed);
        assert_eq!(
            v.input(ConfigInput::Right, &list).action,
            Some(ConfigAction::Set(speed, 8))
        );
        assert_eq!(
            v.input(ConfigInput::Left, &list).action,
            Some(ConfigAction::Set(speed, 6))
        );
        // ON / OFF は左が ON。ON のまま左は何もしない
        let hit = ItemId::Value(Setting::HitSound);
        *v.cursor_mut() = find(&list, hit);
        assert_eq!(v.input(ConfigInput::Left, &list), Response::default());
        assert_eq!(
            v.input(ConfigInput::Right, &list).action,
            Some(ConfigAction::Set(hit, 0))
        );
        // 選択肢は端で止まる（回らない）
        let lag = ItemId::Value(Setting::ShowLagTime);
        *v.cursor_mut() = find(&list, lag);
        assert_eq!(
            v.input(ConfigInput::Right, &list).action,
            Some(ConfigAction::Set(lag, 2))
        );
        let c2 = Config {
            show_lag_time: 2,
            ..Config::default()
        };
        let list2 = rows(Page::Cat(Cat::Fav), &info(&c2));
        assert_eq!(v.input(ConfigInput::Right, &list2), Response::default());
    }

    #[test]
    fn a_name_is_typed_and_kept_only_when_decided() {
        let _ja = i18n::scoped(Lang::Ja);
        let mut c = Config::default();
        let list = rows(Page::Cat(Cat::App), &info(&c));
        let row = list
            .iter()
            .find(|r| r.id == Some(ItemId::PlayerName))
            .unwrap();
        assert_eq!(row.value, "なし");
        let mut v = at(Page::Cat(Cat::App), &list, ItemId::PlayerName);
        assert_eq!(
            v.input(ConfigInput::Decide, &list).action,
            Some(ConfigAction::Run(ItemId::PlayerName))
        );
        v.open_name("");
        assert!(v.typing());
        // Space で開いたときの空白は入らず、打っているあいだは一覧が動かない
        let cursor = v.level().cursor;
        for s in [" ", "T", "a", "r", "o", " "] {
            v.feed_text(&[egui::Event::Text(s.to_owned())]);
        }
        assert_eq!(v.input(ConfigInput::Down, &list), Response::default());
        assert_eq!(v.level().cursor, cursor);
        assert_eq!(
            v.input(ConfigInput::Decide, &list).action,
            Some(ConfigAction::Name)
        );
        c.player_name = v.take_name().unwrap();
        assert_eq!(c.player_name, "Taro");
        assert!(!v.typing());
        // やめれば、打った字は使わない
        v.open_name(&c.player_name);
        v.feed_text(&[egui::Event::Text("x".to_owned())]);
        assert_eq!(
            v.input(ConfigInput::Cancel, &list),
            Response::se(Se::Cancel)
        );
        assert_eq!(v.take_name(), None);
        let list = rows(Page::Cat(Cat::App), &info(&c));
        assert!(list.iter().any(|r| r.value == "Taro"));
    }

    #[test]
    fn the_list_does_not_wrap_and_skips_headings() {
        let _ja = i18n::scoped(Lang::Ja);
        let c = Config::default();
        let list = rows(Page::Cat(Cat::View), &info(&c));
        assert_eq!(list[0].ctl, Ctl::Heading);
        let mut v = at(
            Page::Cat(Cat::View),
            &list,
            ItemId::Value(Setting::ScrollSpeed),
        );
        assert_eq!(v.input(ConfigInput::Up, &list), Response::default());
        // 小見出し「見えにくくする」を飛ばす
        let heading = list.iter().position(|r| r.name == "音符を隠す").unwrap();
        assert_eq!(list[heading].ctl, Ctl::Heading);
        *v.cursor_mut() = heading - 1;
        v.input(ConfigInput::Down, &list);
        assert_eq!(
            list[v.level().cursor].id,
            Some(ItemId::Table(settings::HID_SUD))
        );
        let last = list.iter().rposition(Row::selectable).unwrap();
        *v.cursor_mut() = last;
        assert_eq!(v.input(ConfigInput::Down, &list), Response::default());
        assert_eq!(v.level().cursor, last);
    }

    fn kit_info(at: u16) -> KitInfo {
        KitInfo {
            model: "V31".to_owned(),
            at,
            labels: std::iter::once("決めない".to_owned())
                .chain((1..=200).map(|k| format!("{k} Kit")))
                .collect(),
            status: None,
        }
    }

    #[test]
    fn the_kit_row_shows_only_with_a_module() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let c = Config::default();
        let list = rows(Page::Quick, &info(&c));
        assert!(!list.iter().any(|r| r.id == Some(ItemId::SongKit)));
        let with_kit = ConfigInfo {
            kit: Some(kit_info(12)),
            ..info(&c)
        };
        let list = rows(Page::Quick, &with_kit);
        let i = find(&list, ItemId::SongKit);
        // 曲の行（区間練習・記録・お気に入り）のすぐ下
        assert_eq!(list[i - 1].id, Some(ItemId::SongFavorite));
        assert_eq!(list[i].value, "12 Kit");
        // 項目名と説明はつないでいる機種の名前
        assert_eq!(list[i].name, "V31 のキット");
        assert!(
            list[i]
                .desc
                .starts_with("この曲を始めるときに V31 をこのキットにし")
        );
        // 流している所は説明の終わりに
        let playing = ConfigInfo {
            kit: Some(KitInfo {
                status: Some(
                    "選曲で流れる所（小節 49〜56）を V31 のドラムで流しています。".to_owned(),
                ),
                ..kit_info(12)
            }),
            ..info(&c)
        };
        let list = rows(Page::Quick, &playing);
        assert!(
            list[find(&list, ItemId::SongKit)].desc.ends_with(
                "戻します。\n選曲で流れる所（小節 49〜56）を V31 のドラムで流しています。"
            )
        );
        // カーソルを置くと、その行にいると分かる
        let mut v = ConfigView::panel(Page::Quick);
        v.sync(&list);
        assert_ne!(v.focused(), Some(ItemId::SongKit));
        for _ in 0..list.len() {
            if v.focused() == Some(ItemId::SongKit) {
                break;
            }
            v.input(ConfigInput::Down, &list);
            v.sync(&list);
        }
        assert_eq!(v.focused(), Some(ItemId::SongKit));
        // 曲を選んでいなければ出さない（BOX など）
        let no_song = ConfigInfo {
            song: false,
            ..with_kit
        };
        assert!(
            !rows(Page::Quick, &no_song)
                .iter()
                .any(|r| r.id == Some(ItemId::SongKit))
        );
    }

    #[test]
    fn quick_settings_open_this_songs_special_sounds() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut c = Config::default();
        c.settings
            .set_kind_place(SoundKind::Clap, crate::sound_kinds::KindPlace::Auto);
        let kinds = [
            KindCount {
                kind: SoundKind::China,
                notes: 48,
                lanes: vec![DrumLane::CY, DrumLane::LC],
            },
            KindCount {
                kind: SoundKind::Clap,
                notes: 32,
                lanes: vec![DrumLane::HT],
            },
        ];
        // 特殊な音が無い曲には行を出さない
        let plain = ConfigInfo {
            song: true,
            ..info(&c)
        };
        assert!(!ids(&rows(Page::Quick, &plain)).contains(&ItemId::SongSounds));
        let with_kinds = ConfigInfo {
            song: true,
            song_kinds: &kinds,
            song_places: None,
            ..info(&c)
        };
        let list = rows(Page::Quick, &with_kinds);
        let i = find(&list, ItemId::SongSounds);
        // 曲の行（区間練習・記録・お気に入り）のすぐ下に、今の扱いを出す
        assert_eq!(list[i - 1].id, Some(ItemId::SongFavorite));
        assert_eq!(list[i].name, "この曲の特殊な音");
        assert_eq!(list[i].value, "チャイナ 叩く・クラップ 自動");
        // 開くと、この曲にある種類と「この曲は次から聞かずに始める」（どれもこの曲の行。全部の曲の設定の行は無い）
        let mut v = ConfigView::panel(Page::Quick);
        *v.cursor_mut() = i;
        v.input(ConfigInput::Decide, &list);
        assert_eq!(v.page(), Page::SongSounds);
        let page = rows(Page::SongSounds, &with_kinds);
        assert_eq!(
            ids(&page),
            [
                ItemId::SongKind(SoundKind::China),
                ItemId::SongKind(SoundKind::Clap),
                ItemId::SongQuiet,
            ]
        );
        assert!(
            page[0]
                .desc
                .starts_with("CY・LC に 48 個。叩く: 元のレーン")
        );
        assert_eq!(page[1].value, "自動");
        // この曲だけの扱いを使う曲は、行の値がその扱い。既定は設定と譜面のままの扱い
        let mut own = c.settings.kind_places();
        own.set(SoundKind::China, crate::sound_kinds::KindPlace::Auto);
        let with_own = ConfigInfo {
            song: true,
            song_kinds: &kinds,
            song_places: Some(own),
            song_base: Some(c.settings.kind_places()),
            ..info(&c)
        };
        let list = rows(Page::Quick, &with_own);
        let i = find(&list, ItemId::SongSounds);
        assert_eq!(list[i].value, "チャイナ 自動・クラップ 自動");
        let page = rows(Page::SongSounds, &with_own);
        assert_eq!(page[0].value, "自動");
        assert_eq!(page[0].default_label().as_deref(), Some("叩く"));
        // 「次から聞かずに始める」は、この曲の値。全部の曲で聞かない設定なら行を出さない
        let quiet = |quiet: bool, ask: bool| {
            let mut c = c.clone();
            c.settings
                .set_raw(settings::ASK_SOUND_KINDS, i64::from(ask));
            let i = ConfigInfo {
                song: true,
                song_kinds: &kinds,
                song_quiet: quiet,
                ..info(&c)
            };
            rows(Page::SongSounds, &i)
                .iter()
                .find(|r| r.id == Some(ItemId::SongQuiet))
                .map(|r| r.value.clone())
        };
        assert_eq!(quiet(true, true).as_deref(), Some("ON"));
        assert_eq!(quiet(false, true).as_deref(), Some("OFF"));
        assert_eq!(quiet(true, false), None);
        assert_eq!(
            page_title(Page::SongSounds, &with_kinds),
            "この曲の特殊な音"
        );
    }

    #[test]
    fn a_long_choice_jumps_by_ten_in_the_picker() {
        let c = Config::default();
        let with_kit = ConfigInfo {
            kit: Some(kit_info(0)),
            ..info(&c)
        };
        let list = rows(Page::Quick, &with_kit);
        let kit = ItemId::SongKit;
        let mut v = at(Page::Quick, &list, kit);
        // 一覧では左右で 1 つずつ
        assert_eq!(
            v.input(ConfigInput::Right, &list).action,
            Some(ConfigAction::Set(kit, 1))
        );
        // 選ぶ窓では左右で 10 ずつ、上下で 1 つずつ
        v.input(ConfigInput::Decide, &list);
        assert!(v.picker.is_some());
        assert_eq!(
            v.input(ConfigInput::Right, &list).action,
            Some(ConfigAction::Set(kit, 10))
        );
        assert_eq!(
            v.input(ConfigInput::Down, &list).action,
            Some(ConfigAction::Set(kit, 1))
        );
        // 端で止まる
        let last = ConfigInfo {
            kit: Some(kit_info(195)),
            ..info(&c)
        };
        let list = rows(Page::Quick, &last);
        assert_eq!(
            v.input(ConfigInput::Right, &list).action,
            Some(ConfigAction::Set(kit, 200))
        );
        // やめたら開いたときの値に
        assert_eq!(
            v.input(ConfigInput::Cancel, &list).action,
            Some(ConfigAction::Set(kit, 0))
        );
    }

    #[test]
    fn decide_opens_a_picker_that_reverts_on_back() {
        let c = Config::default();
        let list = rows(Page::Mixer, &info(&c));
        let vol = ItemId::Value(Setting::MasterVolume);
        let mut v = at(Page::Mixer, &list, vol);
        assert_eq!(v.input(ConfigInput::Decide, &list).action, None);
        assert!(v.picker.is_some());
        // 数は上で増やす（その場で変える）
        assert_eq!(
            v.input(ConfigInput::Up, &list).action,
            Some(ConfigAction::Set(vol, 55))
        );
        // 戻るなら元の値に
        assert_eq!(
            v.input(ConfigInput::Cancel, &list).action,
            Some(ConfigAction::Set(vol, 50))
        );
        assert!(v.picker.is_none() && v.focus_list);
        // 選択肢の窓は下で次の選択肢へ、決定で閉じる
        let list = rows(Page::Cat(Cat::Fav), &info(&c));
        let lag = ItemId::Value(Setting::ShowLagTime);
        let mut v = at(Page::Cat(Cat::Fav), &list, lag);
        v.input(ConfigInput::Decide, &list);
        assert_eq!(
            v.input(ConfigInput::Down, &list).action,
            Some(ConfigAction::Set(lag, 2))
        );
        assert_eq!(v.input(ConfigInput::Decide, &list).action, None);
        assert!(v.picker.is_none());
        // ON / OFF は決定で切り替える
        let hit = ItemId::Value(Setting::HitSound);
        *v.cursor_mut() = find(&list, hit);
        assert_eq!(
            v.input(ConfigInput::Decide, &list).action,
            Some(ConfigAction::Set(hit, 0))
        );
    }

    #[test]
    fn muting_the_module_is_offered_only_when_one_is_connected() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let mute = ItemId::Table(settings::MUTE_MODULE);
        let plain = rows(Page::Cat(Cat::Sound), &info(&config));
        assert!(!plain.iter().any(|r| r.id == Some(mute)));
        let with = ConfigInfo {
            module: Some("V51".to_owned()),
            ..info(&config)
        };
        let rows = rows(Page::Cat(Cat::Sound), &with);
        // 叩いた音のすぐ下に、つないでいる機種の名前で（既定 ON）
        let i = find(&rows, mute);
        assert_eq!(rows[i - 1].id, Some(ItemId::Value(Setting::HitSound)));
        assert_eq!(rows[i].name, "叩いた音を鳴らすあいだ V51 の音を消す");
        assert_eq!(rows[i].value, "ON");
        assert!(rows[i].desc.contains("次に V51 とつながったときに戻します"));
    }

    #[test]
    fn special_hit_sounds_name_the_connected_module() {
        let _ja = i18n::scoped(Lang::Ja);
        let mut config = Config::default();
        config
            .settings
            .set_raw(settings::kind_sound_key(SoundKind::China), 1);
        assert_eq!(
            config.settings.chart_sound_kinds(),
            KindSet::one(SoundKind::China)
        );
        let china = ItemId::Table(settings::kind_sound_key(SoundKind::China));
        let plain = rows(Page::Cat(Cat::Pads), &info(&config));
        let i = find(&plain, china);
        assert_eq!(plain[i].value, "譜面の音");
        assert!(plain[i].desc.contains("本体で下げてください"));
        assert!(!plain[i].desc.contains("V51"));
        // 見出しは種類の行の上
        let head = plain[..i]
            .iter()
            .rposition(|r| r.ctl == Ctl::Heading)
            .unwrap();
        assert_eq!(plain[head].name, "特殊な音を叩いたときの音");
        let with = ConfigInfo {
            module: Some("V51".to_owned()),
            ..info(&config)
        };
        let rows = rows(Page::Cat(Cat::Pads), &with);
        assert!(
            rows[find(&rows, china)]
                .desc
                .contains("V51 のそのパッドの音")
        );
    }

    #[test]
    fn auto_play_is_in_favorites_and_pads() {
        let _ja = i18n::scoped(Lang::Ja);
        let mut config = Config::default();
        let fav = rows(Page::Cat(Cat::Fav), &info(&config));
        let auto = ItemId::Table(settings::AUTO_ALL);
        let i = find(&fav, auto);
        assert_eq!(fav[i].value, "OFF");
        let play = rows(Page::Cat(Cat::Pads), &info(&config));
        let names: Vec<&str> = play.iter().map(|r| r.name.as_str()).collect();
        let at_auto = names.iter().position(|n| *n == "自動で叩く").unwrap();
        assert_eq!(play[at_auto].ctl, Ctl::Heading);
        assert_eq!(play[at_auto + 1].id, Some(auto));
        assert_eq!(names[at_auto + 2], "　左シンバル");
        // 混ざっていれば「-」で、決定で全部 ON に
        config.settings.set_raw("auto_bd", 1);
        let fav = rows(Page::Cat(Cat::Fav), &info(&config));
        assert_eq!(fav[i].value, "-");
        assert!(fav[i].changed());
        let mut v = at(Page::Cat(Cat::Fav), &fav, auto);
        assert_eq!(
            v.input(ConfigInput::Decide, &fav).action,
            Some(ConfigAction::Set(auto, 1))
        );
    }

    #[test]
    fn lanes_are_assigned_by_hitting_after_decide() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let config = Config::default();
        let info = info(&config);
        let input = rows(Page::Cat(Cat::Input), &info);
        let mut v = at(Page::Cat(Cat::Input), &input, ItemId::Lanes);
        assert_eq!(input[find(&input, ItemId::Lanes)].value, "1 / 11 レーン");
        // → でも開く
        v.input(ConfigInput::Right, &input);
        assert_eq!(v.page(), Page::Lanes);
        let lanes = rows(Page::Lanes, &info);
        let sd = &lanes[find(&lanes, ItemId::Lane(DrumLane::SD))];
        assert_eq!(sd.value, "38 40　キー D");
        assert_eq!(sd.name, "スネア");
        assert!(sd.desc.starts_with("V51: 38, 40\nキーボード: D\n"));
        *v.cursor_mut() = find(&lanes, ItemId::Lane(DrumLane::HT));
        v.input(ConfigInput::Decide, &lanes);
        assert!(v.wants_raw());
        // 待っているあいだは動かない
        assert_eq!(v.input(ConfigInput::Down, &lanes), Response::default());
        // 決定したパッドの振動で鳴った、隣のパッドは割り当てない
        assert_eq!(v.pad_hit(1, 51), Response::default());
        assert!(v.wants_raw());
        v.wait = Some((
            Target::Lane(DrumLane::HT),
            Instant::now().checked_sub(FLOW_GUARD).unwrap(),
        ));
        assert_eq!(
            v.pad_hit(1, 48).action,
            Some(ConfigAction::TogglePad(Target::Lane(DrumLane::HT), 1, 48))
        );
        assert!(!v.wants_raw());
        // キーでも。演奏の操作のキーは割り当てない
        v.input(ConfigInput::Decide, &lanes);
        assert_eq!(v.key_hit(KeyCode::KeyR), None);
        assert_eq!(
            v.key_hit(KeyCode::KeyX).and_then(|r| r.action),
            Some(ConfigAction::ToggleKey(DrumLane::HT, KeyCode::KeyX))
        );
        // Delete で全部外す
        v.input(ConfigInput::Decide, &lanes);
        assert_eq!(
            v.key_hit(KeyCode::Delete).and_then(|r| r.action),
            Some(ConfigAction::ClearLane(Target::Lane(DrumLane::HT)))
        );
        // Esc で取りやめ
        v.input(ConfigInput::Decide, &lanes);
        v.input(ConfigInput::Cancel, &lanes);
        assert!(!v.wants_raw());
        assert_eq!(v.pad_hit(0, 48).action, None);
        // 戻ると入力機器の一覧の、割り当ての行へ
        v.input(ConfigInput::Cancel, &lanes);
        assert_eq!(v.page(), Page::Cat(Cat::Input));
        assert_eq!(v.level().cursor, find(&input, ItemId::Lanes));
    }

    #[test]
    fn every_level_of_the_settings_has_its_own_depth() {
        let config = Config::default();
        let info = info(&config);
        let input = rows(Page::Cat(Cat::Input), &info);
        let mut v = ConfigView::new();
        let mut seen = vec![v.depth()];
        // 左の列では、右（FT）は一覧に入る操作
        assert!(!v.steps_sideways());
        let mut v2 = at(Page::Cat(Cat::Input), &input, ItemId::Lanes);
        v2.sync(&input);
        seen.push(v2.depth());
        // 中の一覧を開く行でも、右は開く操作。値の行では値を変えるだけ
        assert!(!v2.steps_sideways());
        *v2.cursor_mut() = find(&input, ItemId::Table(settings::MENU_FIRMNESS));
        v2.sync(&input);
        assert!(v2.steps_sideways());
        // 選択肢を開いても、深さが変わる
        v2.input(ConfigInput::Decide, &input);
        assert!(v2.picker.is_some() && v2.steps_sideways());
        seen.push(v2.depth());
        v.focus_list = true;
        v.confirm = Some(Confirm {
            id: ItemId::ResetPads,
            text: String::new(),
            yes: false,
        });
        seen.push(v.depth());
        let mut unique = seen.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), seen.len(), "{seen:?}");
    }

    #[test]
    fn assign_all_walks_every_lane_in_order() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let info = info(&config);
        let lanes = rows(Page::Lanes, &info);
        let mut v = at(Page::Lanes, &lanes, ItemId::AssignAll);
        v.input(ConfigInput::Decide, &lanes);
        assert!(v.flow.is_some());
        // 始めてすぐの打撃は受けない（決定に叩いたパッドを割り当てない）
        assert_eq!(v.pad_hit(0, 49).action, None);
        v.flow.as_mut().unwrap().guard = Instant::now();
        assert_eq!(
            v.pad_hit(0, 49).action,
            Some(ConfigAction::AssignPad(DrumLane::LC, 0, 49))
        );
        // 続けての打撃も少しのあいだ受けない
        assert_eq!(v.pad_hit(0, 49).action, None);
        // Space（決定）で飛ばす
        v.input(ConfigInput::Decide, &lanes);
        assert_eq!(v.flow.as_ref().unwrap().at, 2);
        v.flow.as_mut().unwrap().guard = Instant::now();
        assert_eq!(
            v.key_hit(KeyCode::KeyQ).and_then(|r| r.action),
            Some(ConfigAction::AssignKey(DrumLane::HHO, KeyCode::KeyQ))
        );
        // 叩かずに時間が過ぎれば次へ
        v.flow.as_mut().unwrap().since = Instant::now() - FLOW_STEP;
        assert!(v.tick().is_some());
        assert_eq!(v.flow.as_ref().unwrap().at, 4);
        // Esc でやめる
        v.input(ConfigInput::Cancel, &lanes);
        assert!(v.flow.is_none());
        assert!(v.toast.as_ref().unwrap().0.contains("2 レーン"));
    }

    #[test]
    fn extra_lane_rows_follow_the_number_of_lanes() {
        let _ja = i18n::scoped(Lang::Ja);
        let extra_rows = |c: &Config| {
            rows(Page::Lanes, &info(c))
                .iter()
                .filter(|r| matches!(r.id, Some(ItemId::ExtraLane(_))))
                .count()
        };
        let table = |c: &Config, key: &str| {
            rows(Page::Cat(Cat::Pads), &info(c))
                .into_iter()
                .find(|r| r.id == Some(ItemId::Table(settings::def(key).key)))
        };
        let labels = |r: &Row| match &r.ctl {
            Ctl::Choice { labels, at, .. } => (labels.join("・"), *at),
            _ => panic!(),
        };
        // 使わない: 音ごとの選択肢は 叩く・自動、追加レーンの行は出さない（入力の画面も）
        let mut c = Config::default();
        assert_eq!(extra_rows(&c), 0);
        assert_eq!(
            labels(&table(&c, "sound_splash").unwrap()),
            ("叩く・自動".to_owned(), 0)
        );
        assert_eq!(
            labels(&table(&c, "sound_clap").unwrap()),
            ("叩く・自動".to_owned(), 1)
        );
        for key in [
            "extra_lane1_place",
            "extra_lane2_pad",
            settings::EXTRA_LANE_WIDTH,
            settings::CHART_EXTRA_LANES,
        ] {
            assert!(table(&c, key).is_none(), "{key}");
        }
        assert_eq!(
            table(&c, settings::EXTRA_LANE_COUNT).unwrap().value,
            "使わない"
        );
        // 1 本: 1 本目の行だけ。スプラッシュは追加レーン 1 に入っている
        c.settings.set_raw(settings::EXTRA_LANE_COUNT, 1);
        assert_eq!(extra_rows(&c), 1);
        let splash = table(&c, "sound_splash").unwrap();
        assert_eq!(labels(&splash), ("叩く・追加レーン 1・自動".to_owned(), 1));
        assert_eq!(splash.value, "追加レーン 1");
        assert!(table(&c, "extra_lane1_place").is_some());
        assert!(table(&c, "extra_lane2_place").is_none());
        assert!(table(&c, settings::EXTRA_LANE_WIDTH).is_none());
        assert!(table(&c, settings::CHART_EXTRA_LANES).is_some());
        // 2 本: 全部
        c.settings.set_raw(settings::EXTRA_LANE_COUNT, 2);
        assert_eq!(extra_rows(&c), 2);
        assert_eq!(
            labels(&table(&c, "sound_clap").unwrap()),
            ("叩く・追加レーン 1・追加レーン 2・自動".to_owned(), 3)
        );
        assert!(table(&c, settings::EXTRA_LANE_WIDTH).is_some());
    }

    #[test]
    fn waiting_gives_up_after_five_seconds() {
        let config = Config::default();
        let lanes = rows(Page::Lanes, &info(&config));
        let mut v = at(Page::Lanes, &lanes, ItemId::Lane(DrumLane::SD));
        v.input(ConfigInput::Decide, &lanes);
        assert!(v.tick().is_none());
        v.wait = Some((Target::Lane(DrumLane::SD), Instant::now() - WAIT_FOR));
        assert_eq!(v.tick(), Some(Response::se(Se::Cancel)));
        assert!(!v.wants_raw());
    }

    /// 行は 1 回のクリックで選んで決め、◀▶ はその場で変える
    #[test]
    fn a_click_picks_the_row_and_decides() {
        let c = Config::default();
        // 左の列の分類を押すと、その一覧に入る
        let mut v = ConfigView::new();
        v.focus_list = false;
        let app = CATS.iter().position(|&c| c == Cat::App).unwrap();
        let r = v.press(Press::Side(app), &[]);
        assert_eq!(r, Response::se(Se::Decide));
        assert!(v.focus_list);
        assert_eq!(v.page(), Page::Cat(Cat::App));
        // ON / OFF は、行でも三角でも切り替わる
        let list = rows(Page::Cat(Cat::Fav), &info(&c));
        let hit = ItemId::Value(Setting::HitSound);
        let i = find(&list, hit);
        for press in [Press::Row(i), Press::Step(i, -1), Press::Step(i, 1)] {
            let mut v = at(
                Page::Cat(Cat::Fav),
                &list,
                ItemId::Value(Setting::ShowLagTime),
            );
            assert_eq!(
                v.press(press, &list).action,
                Some(ConfigAction::Set(hit, 0))
            );
            assert_eq!(*v.cursor_mut(), i);
        }
        // 数は三角で 1 つずつ。行を押すと選ぶ窓
        let list = rows(Page::Mixer, &info(&c));
        let vol = ItemId::Value(Setting::MasterVolume);
        let i = find(&list, vol);
        let mut v = at(Page::Mixer, &list, vol);
        assert_eq!(
            v.press(Press::Step(i, 1), &list).action,
            Some(ConfigAction::Set(vol, 55))
        );
        assert_eq!(
            v.press(Press::Step(i, -1), &list).action,
            Some(ConfigAction::Set(vol, 45))
        );
        assert_eq!(v.press(Press::Row(i), &list).action, None);
        assert!(v.picker.is_some());
        // 選ぶ窓の三角でも変わり、外を押すとその値のまま閉じる
        assert_eq!(
            v.press(Press::Step(0, 1), &list).action,
            Some(ConfigAction::Set(vol, 55))
        );
        assert_eq!(v.press(Press::Outside, &list).action, None);
        assert!(v.picker.is_none() && v.focus_list);
        // 見出しの行と、一覧に無い行は動かさない
        if let Some(h) = list.iter().position(|r| !r.selectable()) {
            assert_eq!(v.press(Press::Row(h), &list), Response::default());
        }
        assert_eq!(v.press(Press::Row(999), &list), Response::default());
        assert_eq!(*v.cursor_mut(), i);
    }

    /// 押した行が消えて次の行が詰めて来ても、ダブルクリックの 2 回目はその行に効かない
    #[test]
    fn a_double_click_does_not_reach_the_row_that_moved_up() {
        let c = Config::default();
        let list = rows(Page::Cat(Cat::Fav), &info(&c));
        let hit = ItemId::Value(Setting::HitSound);
        let i = find(&list, hit);
        let mut v = at(Page::Cat(Cat::Fav), &list, hit);
        // 1 回目で、その場所にあった別の行が消えた
        v.pressed = Some((i, Some(ItemId::Rescan), Instant::now()));
        assert_eq!(v.press(Press::Row(i), &list), Response::default());
        // 同じ行なら、続けて押せる
        for _ in 0..2 {
            assert_eq!(
                v.press(Press::Row(i), &list).action,
                Some(ConfigAction::Set(hit, 0))
            );
        }
        // 少したてば、詰めて来た行も押せる
        let long_ago = Instant::now().checked_sub(LEVEL_SETTLE).unwrap();
        v.pressed = Some((i, Some(ItemId::Rescan), long_ago));
        assert_eq!(
            v.press(Press::Row(i), &list).action,
            Some(ConfigAction::Set(hit, 0))
        );
    }

    /// 選ぶ窓では、選択肢を押すとそれに決めて閉じる
    #[test]
    fn a_click_in_the_picker_chooses_and_closes() {
        let c = Config::default();
        let list = rows(Page::Cat(Cat::Fav), &info(&c));
        let lag = ItemId::Value(Setting::ShowLagTime);
        let i = find(&list, lag);
        let mut v = at(Page::Cat(Cat::Fav), &list, lag);
        v.press(Press::Row(i), &list);
        assert!(v.picker.is_some());
        assert_eq!(
            v.press(Press::Row(2), &list),
            Response::action(Se::Decide, ConfigAction::Set(lag, 2))
        );
        assert!(v.picker.is_none());
        // 今の値を押したら、変えずに閉じる
        let now = list[i].options().and_then(|(_, at)| at).unwrap();
        v.press(Press::Row(i), &list);
        assert_eq!(v.press(Press::Row(now), &list), Response::se(Se::Decide));
        assert!(v.picker.is_none());
    }

    /// 確かめの窓は「はい」「いいえ」のどちらかを押す。外を押しても消えない
    #[test]
    fn a_click_answers_the_question() {
        let config = Config::default();
        let lanes = rows(Page::Lanes, &info(&config));
        let i = find(&lanes, ItemId::ResetPads);
        let mut v = at(Page::Lanes, &lanes, ItemId::ResetPads);
        assert_eq!(v.press(Press::Row(i), &lanes).action, None);
        assert!(v.confirm.is_some());
        assert_eq!(v.press(Press::Outside, &lanes), Response::default());
        assert!(v.confirm.is_some());
        assert_eq!(v.press(Press::Row(1), &lanes).action, None);
        assert!(v.confirm.is_none());
        v.press(Press::Row(i), &lanes);
        assert_eq!(
            v.press(Press::Row(0), &lanes).action,
            Some(ConfigAction::Run(ItemId::ResetPads))
        );
        assert!(v.confirm.is_none());
    }

    /// 叩くのを待つ窓と名前の欄は、外を押すとやめる。ホイールは、指している列を送る
    #[test]
    fn a_click_outside_closes_what_is_waiting() {
        let config = Config::default();
        let lanes = rows(Page::Lanes, &info(&config));
        let sd = ItemId::Lane(DrumLane::SD);
        let mut v = at(Page::Lanes, &lanes, sd);
        v.press(Press::Row(find(&lanes, sd)), &lanes);
        assert!(v.waiting());
        assert_eq!(v.press(Press::Row(0), &lanes), Response::default());
        assert!(v.waiting());
        v.press(Press::Outside, &lanes);
        assert!(!v.waiting());
        v.open_name("Tester");
        assert!(v.waiting());
        assert_eq!(v.press(Press::Row(0), &lanes), Response::default());
        v.press(Press::Outside, &lanes);
        assert!(!v.waiting());
        // 左の列を指すと分類へ、一覧を指すと一覧へ
        v.point_at(egui::pos2(LIST_X - 10.0, 300.0));
        assert!(!v.focus_list);
        assert_eq!(v.page(), Page::Cat(Cat::Input));
        v.point_at(egui::pos2(LIST_X + 10.0, 300.0));
        assert!(v.focus_list);
        // 窓を開いているあいだは移らない
        let list = rows(Page::Cat(Cat::Fav), &info(&config));
        let mut v = at(
            Page::Cat(Cat::Fav),
            &list,
            ItemId::Value(Setting::ShowLagTime),
        );
        v.press(
            Press::Row(find(&list, ItemId::Value(Setting::ShowLagTime))),
            &list,
        );
        v.point_at(egui::pos2(LIST_X - 10.0, 300.0));
        assert!(v.focus_list && v.picker.is_some());
    }

    #[test]
    fn irreversible_actions_ask_first() {
        let config = Config::default();
        let lanes = rows(Page::Lanes, &info(&config));
        let mut v = at(Page::Lanes, &lanes, ItemId::ResetPads);
        assert_eq!(v.input(ConfigInput::Decide, &lanes).action, None);
        // 初めは「いいえ」
        assert_eq!(v.input(ConfigInput::Decide, &lanes).action, None);
        assert!(v.confirm.is_none());
        v.input(ConfigInput::Decide, &lanes);
        v.input(ConfigInput::Left, &lanes);
        assert_eq!(
            v.input(ConfigInput::Decide, &lanes).action,
            Some(ConfigAction::Run(ItemId::ResetPads))
        );
        // 曲を探し直すのは確かめない
        let mut c = Config::default();
        c.song_dirs.push("/songs".into());
        let songs = rows(Page::Cat(Cat::Songs), &info(&c));
        let mut v = at(Page::Cat(Cat::Songs), &songs, ItemId::Rescan);
        assert_eq!(
            v.input(ConfigInput::Decide, &songs).action,
            Some(ConfigAction::Run(ItemId::Rescan))
        );
        *v.cursor_mut() = find(&songs, ItemId::SongDir(0));
        assert_eq!(v.input(ConfigInput::Decide, &songs).action, None);
        assert!(v.confirm.as_ref().unwrap().text.contains("songs"));
    }

    #[test]
    fn the_editor_opens_from_the_songs_page() {
        // 曲のフォルダが無くても出す（エディタで曲を作ってから足す人もいる）
        let c = Config::default();
        let songs = rows(Page::Cat(Cat::Songs), &info(&c));
        let i = find(&songs, ItemId::OpenEditor);
        assert!(songs[i].desc.contains(crate::editor::URL));
        let mut v = at(Page::Cat(Cat::Songs), &songs, ItemId::OpenEditor);
        // 取り消せない操作ではないので確かめない
        assert_eq!(
            v.input(ConfigInput::Decide, &songs).action,
            Some(ConfigAction::Run(ItemId::OpenEditor))
        );
    }

    #[test]
    fn the_credits_name_the_voice() {
        // 声の規約で、ユーザーが探して見つけられる場所に表記する（アプリの分類の最後）
        let c = Config::default();
        let app = rows(Page::Cat(Cat::App), &info(&c));
        let i = find(&app, ItemId::OpenCredits);
        assert_eq!(app[i].value, crate::credits::VOICE);
        assert!(app[i].desc.contains(crate::credits::VOICE));
        let mut v = at(Page::Cat(Cat::App), &app, ItemId::OpenCredits);
        assert_eq!(
            v.input(ConfigInput::Decide, &app).action,
            Some(ConfigAction::Run(ItemId::OpenCredits))
        );
    }

    #[test]
    fn the_privacy_policy_opens_from_general() {
        // Discord の開発者の規約で、アプリから見つけやすくしておく
        let c = Config::default();
        let app = rows(Page::Cat(Cat::App), &info(&c));
        let i = find(&app, ItemId::OpenPrivacy);
        assert!(i > find(&app, ItemId::OpenCredits));
        let mut v = at(Page::Cat(Cat::App), &app, ItemId::OpenPrivacy);
        // 開くだけなので確かめない
        assert_eq!(
            v.input(ConfigInput::Decide, &app).action,
            Some(ConfigAction::Run(ItemId::OpenPrivacy))
        );
    }

    #[test]
    fn help_is_at_hand_in_general() {
        let c = Config::default();
        let app = rows(Page::Cat(Cat::App), &info(&c));
        for id in [ItemId::Controls, ItemId::OpenHelp] {
            let mut v = at(Page::Cat(Cat::App), &app, id);
            assert_eq!(
                v.input(ConfigInput::Decide, &app).action,
                Some(ConfigAction::Run(id))
            );
        }
    }

    #[test]
    fn updates_can_be_checked_from_general() {
        // 「アップデート」「小さなアップデートも知らせる」「アップデートを確認」の順に並ぶ
        let c = Config::default();
        let app = rows(Page::Cat(Cat::App), &info(&c));
        let mode = find(&app, ItemId::Value(Setting::Update));
        let small = find(&app, ItemId::Table(settings::SMALL_UPDATES));
        let check = find(&app, ItemId::CheckUpdate);
        assert!(mode < small && small < check, "{mode} {small} {check}");
        // 変わったところは、そのすぐ下から読める
        assert_eq!(find(&app, ItemId::WhatsNew), check + 1);
        // 小さなアップデートは既定で知らせない
        assert_eq!(
            app[small].ctl,
            Ctl::Toggle {
                on: Some(false),
                default: Some(false)
            }
        );
        let mut v = at(Page::Cat(Cat::App), &app, ItemId::CheckUpdate);
        assert_eq!(
            v.input(ConfigInput::Decide, &app).action,
            Some(ConfigAction::Run(ItemId::CheckUpdate))
        );
        // 確かめた結果と、見つけた新しい版で行が変わる
        let row = |status: update::Status, asked: Asked| {
            let mut i = info(&c);
            i.update = update::View { status, asked };
            let app = rows(Page::Cat(Cat::App), &i);
            app[find(&app, ItemId::CheckUpdate)].clone()
        };
        let r = row(update::Status::Idle, Asked::No);
        assert!(r.value.is_empty());
        assert_ne!(row(update::Status::Idle, Asked::Checking).value, r.value);
        assert_ne!(row(update::Status::Idle, Asked::Latest).value, r.value);
        let found = row(update::Status::Available("9.0.0".to_owned()), Asked::Found);
        assert!(found.name.contains("v9.0.0"), "{}", found.name);
        let ready = row(update::Status::Ready("9.0.0".to_owned()), Asked::Found);
        assert_ne!(ready.name, found.name);
        assert_ne!(ready.name, r.name);
    }

    #[test]
    fn the_developer_menu_shows_only_in_developer_mode() {
        // ふだんは版の行だけで、開発者メニューは出さない
        let mut c = Config::default();
        let app = rows(Page::Cat(Cat::App), &info(&c));
        let i = find(&app, ItemId::Version);
        assert_eq!(app[i].value, version::current());
        assert!(app.iter().all(|r| r.id != Some(ItemId::DevMenu)));
        let mut v = at(Page::Cat(Cat::App), &app, ItemId::Version);
        assert_eq!(
            v.input(ConfigInput::Decide, &app).action,
            Some(ConfigAction::Run(ItemId::Version))
        );
        c.developer = true;
        let app = rows(Page::Cat(Cat::App), &info(&c));
        let i = find(&app, ItemId::DevMenu);
        let mut v = at(Page::Cat(Cat::App), &app, ItemId::DevMenu);
        assert_eq!(app[i].tone, Tone::Strong);
        assert_eq!(
            v.input(ConfigInput::Decide, &app).action,
            Some(ConfigAction::Run(ItemId::DevMenu))
        );
        find(&app, ItemId::DevOff);
    }

    #[test]
    fn backups_are_listed_newest_first_and_ask_before_restoring() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let items = [
            crate::backup::Item {
                dir: "b2".into(),
                when: "12/03 09:00".to_owned(),
                version: "0.19.0".to_owned(),
            },
            crate::backup::Item {
                dir: "b1".into(),
                when: "12/02 21:14".to_owned(),
                version: "0.18.0".to_owned(),
            },
        ];
        let with = ConfigInfo {
            backups: &items,
            ..info(&config)
        };
        let app = rows(Page::Cat(Cat::App), &with);
        let b = find(&app, ItemId::Backups);
        assert_eq!(app[b].value, "2 個・最新 12/03 09:00");
        for id in [
            ItemId::ExportRecords,
            ItemId::ImportRecords,
            ItemId::RecordsFolder,
        ] {
            find(&app, id);
        }
        let list = rows(Page::Backups, &with);
        let names: Vec<&str> = list.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["12/03 09:00", "12/02 21:14"]);
        assert_eq!(list[1].value, "v0.18.0");
        assert!(matches!(list[1].ctl, Ctl::Action { confirm: Some(_) }));
        assert_eq!(list[1].id, Some(ItemId::RestoreBackup(1)));
        // まだ無ければ、そう出す
        let none = rows(Page::Backups, &info(&config));
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].name, "バックアップはまだありません");
        assert_eq!(
            rows(Page::Cat(Cat::App), &info(&config))[find(&app, ItemId::Backups)].value,
            "まだありません"
        );
    }

    #[test]
    fn earlier_versions_are_listed_and_ask_before_switching() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let config = Config::default();
        let choice = |v: &str, current| crate::rollback::Choice {
            version: v.to_owned(),
            size: 27_897_602,
            current,
        };
        let rb = crate::rollback::Rollback::listed(vec![
            choice(crate::version::CURRENT, true),
            choice(crate::rollback::OLDEST, false),
        ]);
        // Setup.exe で入れていなければ、行を出さない
        let app = rows(Page::Cat(Cat::App), &info(&config));
        assert!(!app.iter().any(|r| r.id == Some(ItemId::Versions)));
        let with = ConfigInfo {
            rollback: Some(&rb),
            ..info(&config)
        };
        find(&rows(Page::Cat(Cat::App), &with), ItemId::Versions);
        let list = rows(Page::Versions, &with);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].value, "今のバージョン");
        assert!(matches!(list[0].ctl, Ctl::Info));
        assert_eq!(list[1].value, "約 28 MB");
        assert!(matches!(list[1].ctl, Ctl::Action { confirm: Some(_) }));
        assert_eq!(list[1].id, Some(ItemId::Rollback(1)));
        // 今のバージョンしか無ければ、そう出す
        let only = crate::rollback::Rollback::listed(vec![choice(crate::version::CURRENT, true)]);
        let list = rows(
            Page::Versions,
            &ConfigInfo {
                rollback: Some(&only),
                ..info(&config)
            },
        );
        assert_eq!(list.last().unwrap().name, "戻せるバージョンはありません");
    }

    #[test]
    fn devices_have_their_own_page() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let info = info(&config);
        let input = rows(Page::Cat(Cat::Input), &info);
        let fgdp = find(&input, ItemId::Device(1));
        assert_eq!(input[fgdp].name, "Finger Drum Pad");
        assert_eq!(input[fgdp].value, "General MIDI");
        let mut v = at(Page::Cat(Cat::Input), &input, ItemId::Device(1));
        v.input(ConfigInput::Decide, &input);
        assert_eq!(v.page(), Page::Device(1));
        let dev = rows(Page::Device(1), &info);
        let names: Vec<&str> = dev.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "状態",
                "この機器を使う",
                "機種",
                "チャンネル",
                "最小ベロシティ",
                "二度打ちを無視",
                "機種の割り当てに戻す"
            ]
        );
        assert_eq!(dev[2].value, "General MIDI");
        assert_eq!(dev[3].value, "10");
        assert!(dev[3].changed());
        assert_eq!(dev[4].value, "8");
        // 「状態」は選べるが動かない。下へ動くと「使う」
        v.sync(&dev);
        assert_eq!(v.input(ConfigInput::Decide, &dev), Response::default());
        v.input(ConfigInput::Down, &dev);
        v.input(ConfigInput::Down, &dev);
        // 機種は一覧を開いて選ぶ（左右では替えない）
        assert_eq!(v.input(ConfigInput::Left, &dev).action, None);
        assert_eq!(dev[2].beta, Beta::None);
        v.input(ConfigInput::Down, &dev);
        assert_eq!(
            v.input(ConfigInput::Left, &dev).action,
            Some(ConfigAction::Set(ItemId::DeviceChannel(1), 9))
        );
        // つながる機器が変わったら、機器の一覧から出る
        v.devices_changed();
        assert_eq!(v.page(), Page::Cat(Cat::Input));
    }

    #[test]
    fn a_finished_check_lists_each_part_and_offers_the_result() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let mut info = info(&config);
        info.devices[0].name = "TD-17".to_owned();
        info.devices[0].preset = Preset::detect("TD-17");
        let model = info.devices[0].preset.model().unwrap();
        // 機種のある機器には「叩いて確かめる」。まだ確かめていなければ値は空
        let dev = rows(Page::Device(0), &info);
        assert_eq!(dev[find(&dev, ItemId::CheckModel(0))].value, "");
        // キックは表のとおり、スネアは違うノート、あとは飛ばした
        let t0 = Instant::now();
        let mut check = Check::new(0, "TD-17", model, t0);
        let on = |note| engine::input::MidiMessage::NoteOn {
            channel: 9,
            note,
            velocity: 100,
        };
        assert!(check.feed(0, on(36), t0 + Duration::from_secs(1)));
        assert!(check.feed(0, on(40), t0 + Duration::from_secs(2)));
        while check.running() {
            check.skip(t0 + Duration::from_secs(3));
        }
        info.check = Some(&check);
        let dev = rows(Page::Device(0), &info);
        assert_eq!(
            dev[find(&dev, ItemId::CheckModel(0))].value,
            "1 / 2 が表のとおり"
        );
        // 結果の一覧: 送る、まとめ、場所ごと、ペダル、もう一度
        let list = rows(Page::CheckResult(0), &info);
        assert_eq!(list[0].id, Some(ItemId::SendCheck(0)));
        assert_eq!(list[0].name, "結果を送る");
        assert!(list.iter().any(|r| r.ctl == Ctl::Heading
            && r.name == "叩いた 2 か所のうち 1 か所が表のとおり（24 か所は飛ばした）"));
        let kick = &list[find(&list, ItemId::CheckStep(0))];
        assert_eq!(
            (kick.name.as_str(), kick.value.as_str()),
            ("バスドラム", "36 ✓")
        );
        let snare = &list[find(&list, ItemId::CheckStep(1))];
        assert_eq!(snare.value, "届いたのは 40（表は 38）");
        assert_eq!(snare.tone, Tone::Danger);
        let pedal = &list[find(&list, ItemId::CheckStep(check.steps.len()))];
        assert_eq!(pedal.value, "届いていません");
        assert_eq!(list.last().unwrap().id, Some(ItemId::CheckModel(0)));
        // 別の機器を開いても、この結果は出さない
        assert!(rows(Page::CheckResult(1), &info).is_empty());
    }

    #[test]
    fn models_are_listed_by_maker_and_marked_beta() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let mut info = info(&config);
        info.devices[0].name = "TD-17".to_owned();
        info.devices[0].preset = Preset::detect("TD-17");
        info.devices[0].default_preset = Preset::detect("TD-17");
        // 機器の一覧: 実機で確かめていない機種は、値の前に BETA
        let input = rows(Page::Cat(Cat::Input), &info);
        let td17 = &input[find(&input, ItemId::Device(0))];
        assert_eq!(td17.value, "Roland TD-17");
        assert_eq!(td17.beta, Beta::Value);
        assert!(td17.desc.contains("BETA"));
        let fgdp = &input[find(&input, ItemId::Device(1))];
        assert_eq!(fgdp.beta, Beta::None);
        // 機器の設定の「機種」から一覧を開くと、今の機種を選んでいる
        let dev = rows(Page::Device(0), &info);
        let model = find(&dev, ItemId::DeviceModel(0));
        assert_eq!(dev[model].beta, Beta::Value);
        let mut v = at(Page::Device(0), &dev, ItemId::DeviceModel(0));
        v.input(ConfigInput::Decide, &dev);
        assert_eq!(v.page(), Page::DeviceModel(0));
        let list = rows(Page::DeviceModel(0), &info);
        v.sync(&list);
        let here = &list[v.level().cursor];
        assert_eq!(here.name, "TD-17");
        assert_eq!(here.value, "使用中");
        assert_eq!(here.beta, Beta::Name);
        assert!(here.desc.contains("TD-17 MIDI Implementation"));
        // メーカーの小見出しの下に機種、最後に GM と「なし」
        let headings: Vec<&str> = list
            .iter()
            .filter(|r| r.ctl == Ctl::Heading)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(
            headings,
            [
                "Roland",
                "YAMAHA",
                "Alesis",
                "EFNOTE",
                "Millenium",
                "Simmons",
                "GEWA",
                "そのほか"
            ]
        );
        let v51 = list.iter().find(|r| r.name == "V51").unwrap();
        assert_eq!(v51.beta, Beta::None);
        let last: Vec<&str> = list.iter().rev().take(3).map(|r| r.name.as_str()).collect();
        assert_eq!(last, ["なし", "General MIDI", "ゲームパッド"]);
        // 決めると機器の設定に戻る
        let gm = find(&list, ItemId::ModelChoice(0, Preset::all().len() - 2));
        *v.cursor_mut() = gm;
        assert_eq!(
            v.input(ConfigInput::Decide, &list).action,
            Some(ConfigAction::Run(ItemId::ModelChoice(
                0,
                Preset::all().len() - 2
            )))
        );
        assert_eq!(v.page(), Page::Device(0));
    }

    #[test]
    fn rail_moves_categories_and_escape_leaves() {
        let config = Config::default();
        let info = info(&config);
        let mut v = ConfigView::new();
        let list = rows(v.page(), &info);
        assert_eq!(v.input(ConfigInput::Up, &list), Response::default());
        v.input(ConfigInput::Down, &list);
        assert_eq!(v.page(), Page::Cat(Cat::Display));
        v.input(ConfigInput::Right, &list);
        assert!(v.focus_list);
        let list = rows(v.page(), &info);
        v.input(ConfigInput::Cancel, &list);
        assert!(!v.focus_list);
        assert_eq!(
            v.input(ConfigInput::Cancel, &list),
            Response::action(Se::Cancel, ConfigAction::Leave)
        );
        // 出ると決めたあとは動かない
        assert_eq!(v.input(ConfigInput::Down, &list), Response::default());
    }

    #[test]
    fn categories_follow_nx_system_and_drums() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let info = info(&config);
        let in_cat =
            |cat: Cat, id: ItemId| rows(Page::Cat(cat), &info).iter().any(|r| r.id == Some(id));
        // 普通のゲームと同じく、全画面と垂直同期は「画面」に
        assert!(in_cat(Cat::Display, ItemId::Table(settings::DISPLAY_MODE)));
        assert!(in_cat(Cat::Display, ItemId::Table(settings::VSYNC)));
        // NX の Drums の叩き分けと、共通にしたときの音は隣どうし
        assert!(in_cat(Cat::Pads, ItemId::Table(settings::HH_GROUP)));
        assert!(in_cat(Cat::Pads, ItemId::Table(settings::HH_PRIORITY)));
        assert!(in_cat(Cat::Pads, ItemId::Table(settings::MUTING_LP)));
        // ずれの設定はゲームプレイにまとめる
        for id in [
            ItemId::Value(Setting::ShowLagTime),
            ItemId::Value(Setting::ShowLagHitCount),
            ItemId::Table(settings::HIT_ERROR_BAR),
        ] {
            assert!(in_cat(Cat::Play, id), "{id:?}");
        }
        // 音は音量が先頭
        let sound = rows(Page::Cat(Cat::Sound), &info);
        assert_eq!(sound[0].name, "音量");
        assert_eq!(sound[1].id, Some(ItemId::Value(Setting::MasterVolume)));
        // 左の列は システム（画面〜アプリ）、ドラム（譜面〜入力）、線、練習
        let heads: Vec<(Cat, &str)> = CATS
            .iter()
            .filter_map(|&c| c.heading().map(|h| (c, h)))
            .collect();
        assert_eq!(
            heads,
            [
                (Cat::Display, "システム"),
                (Cat::View, "ドラム"),
                (Cat::Practice, "")
            ]
        );
        // 左の列は下の帯にかからない
        let last = rail_layout().last().unwrap().y;
        assert!(last + RAIL_BOX <= LIST_Y + LIST_H, "{last}");
    }

    fn ids(rows: &[Row]) -> Vec<ItemId> {
        rows.iter().filter_map(|r| r.id).collect()
    }

    #[test]
    fn the_mixer_opens_from_favorites_quick_and_pause() {
        let _ja = i18n::scoped(Lang::Ja);
        let mut config = Config::default();
        config.settings.set_raw(settings::AUTO_VOLUME, 60);
        let mut info = info(&config);
        info.play = Some(PlayPos {
            practice: false,
            through: false,
            drill: false,
            at_ms: 0.0,
            end_ms: 1000.0,
            metronome: false,
        });
        // 全体の音量の 1 行の代わりに「音量」の 1 行
        for page in [Page::Cat(Cat::Fav), Page::Quick, Page::Pause] {
            let list = rows(page, &info);
            let all = ids(&list);
            assert!(all.contains(&ItemId::Mixer), "{page:?}");
            assert!(!all.contains(&ItemId::Value(Setting::MasterVolume)));
            let m = &list[find(&list, ItemId::Mixer)];
            assert_eq!((m.name.as_str(), m.value.as_str()), ("音量", "全体 50 %"));
        }
        // 一時停止から開いて、その場で変え、戻ると一時停止の一覧へ（閉じない）
        let pause = rows(Page::Pause, &info);
        let mut v = ConfigView::panel(Page::Pause);
        *v.cursor_mut() = find(&pause, ItemId::Mixer);
        v.input(ConfigInput::Decide, &pause);
        assert_eq!(v.page(), Page::Mixer);
        let mixer = rows(Page::Mixer, &info);
        assert_eq!(
            ids(&mixer),
            [
                ItemId::Value(Setting::MasterVolume),
                ItemId::Table(settings::AUTO_VOLUME),
                ItemId::Table(settings::CHIP_VOLUME),
                ItemId::Table(settings::METRONOME_VOLUME),
                ItemId::Table(settings::SE_VOLUME),
            ]
        );
        assert_eq!(page_title(Page::Mixer, &info), "音量");
        v.input(ConfigInput::Down, &mixer);
        assert_eq!(
            v.input(ConfigInput::Left, &mixer),
            Response::action(
                Se::Move,
                ConfigAction::Set(ItemId::Table(settings::AUTO_VOLUME), 55)
            )
        );
        // 音量は「%」で、既定から変えた印がつく
        assert_eq!(mixer[1].value, "60 %");
        assert!(mixer[1].changed() && !mixer[2].changed());
        assert_eq!(mixer[0].value, "50 %");
        assert_eq!(v.input(ConfigInput::Cancel, &mixer).action, None);
        assert_eq!(v.page(), Page::Pause);
    }

    #[test]
    fn the_sound_category_starts_with_the_mixer() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let list = rows(Page::Cat(Cat::Sound), &info(&config));
        assert_eq!(
            (list[0].name.as_str(), &list[0].ctl),
            ("音量", &Ctl::Heading)
        );
        let mixer = rows(Page::Mixer, &info(&config));
        assert_eq!(ids(&list[1..6]), ids(&mixer));
        assert_eq!(
            (list[6].name.as_str(), &list[6].ctl),
            ("鳴らす音", &Ctl::Heading)
        );
        assert_eq!(list[7].id, Some(ItemId::Value(Setting::HitSound)));
        // ほかの行は表のまま（重ねて出さない）
        let all = ids(&list);
        for k in settings::VOLUMES {
            assert_eq!(all.iter().filter(|&&i| i == ItemId::Table(k)).count(), 1);
        }
    }

    #[test]
    fn quick_settings_are_practice_then_the_favorites_and_all_settings() {
        let config = Config::default();
        let mut info = info(&config);
        let fav = ids(&rows(Page::Cat(Cat::Fav), &info));
        let quick = ids(&rows(Page::Quick, &info));
        // 区間練習が一番上（開いたときに選んでいる）、その下に記録・お気に入り・この曲の音のバランス
        assert_eq!(
            quick[..5],
            [
                ItemId::PracticeSong,
                ItemId::SongRecords,
                ItemId::SongFavorite,
                ItemId::DrumMix,
                ItemId::OpenSongFolder
            ]
        );
        assert_eq!(quick[5..fav.len() + 5], fav[..]);
        assert_eq!(quick[fav.len() + 5..], [ItemId::AllSettings]);
        let list = rows(Page::Quick, &info);
        let mut v = ConfigView::panel(Page::Quick);
        assert_eq!(
            v.input(ConfigInput::Decide, &list),
            Response::action(Se::Decide, ConfigAction::Run(ItemId::PracticeSong))
        );
        // BOX を選んでいるときは区間練習もリプレイも記録も無い
        info.song = false;
        let quick = ids(&rows(Page::Quick, &info));
        assert_eq!(quick[..fav.len()], fav[..]);
        assert_eq!(quick[fav.len()..], [ItemId::AllSettings]);
        // 値の行は設定の画面と同じに動く（◀▶ でその場で変える）
        let list = rows(Page::Quick, &info);
        let mut v = ConfigView::panel(Page::Quick);
        assert_eq!(
            v.input(ConfigInput::Right, &list),
            Response::action(
                Se::Move,
                ConfigAction::Set(ItemId::Value(Setting::ScrollSpeed), 8)
            )
        );
        v.input(ConfigInput::Decide, &list);
        assert!(v.picker.is_some());
        v.input(ConfigInput::Cancel, &list);
        // 一番上で戻ると閉じる（左の列は無い）
        assert_eq!(
            v.input(ConfigInput::Cancel, &list),
            Response::action(Se::Cancel, ConfigAction::Leave)
        );
    }

    #[test]
    fn the_metronome_switches_from_quick_and_pause() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let mut info = info(&config);
        // 選曲の簡易設定と、よく使うは設定のメトロノーム（音量の次）
        for page in [Page::Cat(Cat::Fav), Page::Quick] {
            let list = rows(page, &info);
            let at = find(&list, ItemId::Table(settings::METRONOME));
            assert_eq!(list[at - 1].id, Some(ItemId::Mixer), "{page:?}");
            assert_eq!(list[at].value, "OFF");
        }
        // 演奏の一時停止も設定のメトロノーム（1 行だけ）
        info.play = Some(PlayPos {
            practice: false,
            through: false,
            drill: false,
            at_ms: 0.0,
            end_ms: 1000.0,
            metronome: false,
        });
        let list = rows(Page::Pause, &info);
        let all = ids(&list);
        let metronome = ItemId::Table(settings::METRONOME);
        assert_eq!(all.iter().filter(|&&i| i == metronome).count(), 1);
        assert!(!all.contains(&ItemId::Practice(Drill::Metronome)));
        let mut v = ConfigView::panel(Page::Pause);
        *v.cursor_mut() = find(&list, metronome);
        // ON / OFF は左が ON
        assert_eq!(
            v.input(ConfigInput::Left, &list).action,
            Some(ConfigAction::Set(metronome, 1))
        );
        // 練習の一時停止は、練習の決めごとのメトロノーム。この練習で鳴らしているかを出す
        info.play = Some(PlayPos {
            practice: true,
            through: false,
            drill: false,
            at_ms: 0.0,
            end_ms: 1000.0,
            metronome: false,
        });
        let list = rows(Page::Pause, &info);
        let all = ids(&list);
        assert!(!all.contains(&metronome));
        let row = &list[find(&list, ItemId::Practice(Drill::Metronome))];
        assert_eq!(
            (row.name.as_str(), row.value.as_str()),
            ("メトロノーム", "OFF")
        );
    }

    #[test]
    fn pause_starts_on_resume_and_seeks_with_left_and_right() {
        let _ja = i18n::scoped(Lang::Ja);
        let config = Config::default();
        let mut info = info(&config);
        info.play = Some(PlayPos {
            practice: false,
            through: false,
            drill: false,
            at_ms: 83_400.0,
            end_ms: 200_000.0,
            metronome: false,
        });
        let list = rows(Page::Pause, &info);
        let all = ids(&list);
        // やめる行はやり直すのすぐ下（一番下だと遠い）。設定の行はその下から
        assert_eq!(
            all[..4],
            [ItemId::Resume, ItemId::Retry, ItemId::Quit, ItemId::Seek]
        );
        assert_eq!(all.iter().filter(|&&i| i == ItemId::Quit).count(), 1);
        assert_eq!(list[find(&list, ItemId::Quit)].name, "演奏をやめる");
        // 演奏の前にしか効かない項目は出さない
        assert!(!all.contains(&ItemId::Value(Setting::StageFailed)));
        assert!(!all.contains(&ItemId::Table(settings::AUTO_ALL)));
        let seek = &list[find(&list, ItemId::Seek)];
        assert_eq!(seek.value, "1:23 / 3:20");
        let mut v = ConfigView::panel(Page::Pause);
        assert_eq!(
            v.input(ConfigInput::Decide, &list),
            Response::action(Se::Decide, ConfigAction::Run(ItemId::Resume))
        );
        let mut v = ConfigView::panel(Page::Pause);
        v.input(ConfigInput::Down, &list);
        v.input(ConfigInput::Down, &list);
        assert_eq!(
            v.input(ConfigInput::Decide, &list),
            Response::action(Se::Decide, ConfigAction::Run(ItemId::Quit))
        );
        let mut v = ConfigView::panel(Page::Pause);
        for _ in 0..3 {
            v.input(ConfigInput::Down, &list);
        }
        assert_eq!(
            v.input(ConfigInput::Left, &list),
            Response::action(Se::Move, ConfigAction::Set(ItemId::Seek, 78))
        );
        assert_eq!(
            v.input(ConfigInput::Cancel, &list),
            Response::action(Se::Cancel, ConfigAction::Leave)
        );
        // 練習では曲の位置の行が無い（←→ は区間をずらすキー）
        info.play = Some(PlayPos {
            practice: true,
            through: false,
            drill: false,
            at_ms: 0.0,
            end_ms: 1000.0,
            metronome: false,
        });
        let list = rows(Page::Pause, &info);
        assert!(!ids(&list).contains(&ItemId::Seek));
        assert_eq!(list[0].name, "練習に戻る");
        // 練習は、選び直す・やめるも上に（ドラムで LT 3 回まで）
        assert_eq!(
            ids(&list)[..4],
            [
                ItemId::Resume,
                ItemId::Retry,
                ItemId::Reselect,
                ItemId::Quit
            ]
        );
        assert_eq!(ids(&list).iter().filter(|&&i| i == ItemId::Quit).count(), 1);
        // 「曲を通して」は普通の演奏の言い方で、位置を飛ばす行が無く、練習メニューへ戻れる
        info.play = Some(PlayPos {
            practice: false,
            through: true,
            drill: false,
            at_ms: 0.0,
            end_ms: 1000.0,
            metronome: false,
        });
        let list = rows(Page::Pause, &info);
        let all = ids(&list);
        assert_eq!(
            all[..4],
            [
                ItemId::Resume,
                ItemId::Retry,
                ItemId::Reselect,
                ItemId::Quit
            ]
        );
        assert_eq!(list[0].name, "演奏に戻る");
        assert_eq!(list[3].name, "練習をやめる");
        assert!(list[3].desc.contains("記録に残しません"));
        assert!(!all.contains(&ItemId::Seek));
        assert!(!all.contains(&ItemId::Table(settings::METRONOME)));
        let row = &list[find(&list, ItemId::ThroughMetronome)];
        assert_eq!(
            (row.name.as_str(), row.value.as_str()),
            ("メトロノーム", "OFF")
        );
        // 基礎練習は決まった長さで終わるので位置を飛ばさず、クリックが練習そのものなのでメトロノームも出さない
        info.play = Some(PlayPos {
            practice: false,
            through: false,
            drill: true,
            at_ms: 0.0,
            end_ms: 1000.0,
            metronome: true,
        });
        let list = rows(Page::Pause, &info);
        let all = ids(&list);
        assert_eq!(
            all[..4],
            [
                ItemId::Resume,
                ItemId::Retry,
                ItemId::Reselect,
                ItemId::Quit
            ]
        );
        assert_eq!(list[2].name, "基礎練習の画面へ");
        assert!(!all.contains(&ItemId::Seek));
        assert!(!all.contains(&ItemId::Table(settings::METRONOME)));
        assert!(!all.contains(&ItemId::Practice(Drill::Metronome)));
    }

    #[test]
    fn the_list_scrolls_to_keep_the_cursor_visible() {
        let rows: Vec<Row> = (0..30)
            .map(|i| {
                row(
                    ItemId::SongDir(i),
                    "x",
                    String::new(),
                    String::new(),
                    Ctl::Info,
                )
            })
            .collect();
        assert_eq!(first_visible(&rows, Some(0), 500.0), 0);
        assert_eq!(first_visible(&rows, None, 500.0), 0);
        let top = first_visible(&rows, Some(20), 500.0);
        let below: f32 = (top..=20).map(|_| ROW_H).sum();
        assert!(below <= 500.0 - ROW_H * 2.5 + 0.1 && top > 0);
        // 終わりの行を選んでも、下に空きを作らない
        let top = first_visible(&rows, Some(29), 500.0);
        let shown: f32 = (top..30).map(|_| ROW_H).sum();
        assert!(shown <= 500.0 + ROW_H && shown > 500.0 - ROW_H, "{top}");
    }
}
