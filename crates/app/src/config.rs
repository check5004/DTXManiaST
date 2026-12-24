//! 設定。OS の設定のフォルダ（Windows は %APPDATA%\DTXManiaST）の config.toml に置く。
//! 読めないときは既定の値で始め、ファイルは壊さない（書くのは値を変えたときだけ）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dtx::DrumLane;
use engine::input::{MidiProfile, Target};
use engine::practice::{LoopStyle, PassRule, STEP_LAPS, STEP_LAPS_CHOICES, SpeedPlan, snap_speed};
use engine::practice_way::{Build, Hide, Part, Way};
use i18n::Lang;
use serde::{Deserialize, Serialize};

use crate::practice::{PracticePrefs, ThroughPrefs};
use crate::settings::{self, DisplayMode, Values};
use crate::stretch::Pitch;
use crate::update::UpdateMode;
use crate::window_mode::{MonitorPick, Placement};

/// 設定の画面で全体の音量を 1 回で変える幅（%）
pub const MASTER_VOLUME_STEP: u8 = 5;

/// プレイヤー名の長さの上限（字）
pub const PLAYER_NAME_MAX: usize = 20;

/// 譜面の速さの 1 段で、1 ミリ秒あたりに落ちるピクセル。1 段は、DTXMania の数え方の 0.5
const SCROLL_STEP_PX: f32 = 0.089_375;
/// 譜面の速さの段の範囲（0.5〜16.5）。演奏の画面のアイコン（`7_panel_icons.jpg`）の絵も、この段数だけある
pub const SCROLL_STEPS: (i64, i64) = (1, 33);

/// 譜面の速さ（1 ミリ秒あたりに落ちるピクセル）に、いちばん近い段。
/// 段の間の速さが書いてあっても（0.23 までは細かく変えられた）、そのままの速さで流し、数だけ近い段で見せる
pub fn scroll_step(px_per_ms: f32) -> i64 {
    ((px_per_ms / SCROLL_STEP_PX).round() as i64).clamp(SCROLL_STEPS.0, SCROLL_STEPS.1)
}

/// 段の速さ（1 ミリ秒あたりに落ちるピクセル）
pub fn scroll_px_per_ms(step: i64) -> f32 {
    step.clamp(SCROLL_STEPS.0, SCROLL_STEPS.1) as f32 * SCROLL_STEP_PX
}

/// 譜面の速さの見せ方。どの画面でも、DTXMania で見慣れた 0.5 刻みの数（「3.5」）
pub fn scroll_text(step: i64) -> String {
    format!("{:.1}", step as f64 * 0.5)
}

/// config.toml。画面の設定はなるべく `settings`（`[settings]` の表）に足す。ここにじかに項目を足したら、
/// [`crate::rollback::LATER_SETTINGS`] にも足す（前のバージョンに戻して設定を保存すると、知らない項目は消えるため）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 0.1 の設定で選んでいた DTXManiaNX のフォルダ。読むだけで書かない
    /// （起動したときにその NX の設定を一度だけ引き継ぐ。[`Config::take_over_nx`]）
    #[serde(skip_serializing)]
    pub nx_dir: Option<PathBuf>,
    /// 曲のフォルダ
    pub song_dirs: Vec<PathBuf>,
    /// ウィンドウにドロップした曲（zip や曲のフォルダ）を写す先。曲のフォルダのどれか。
    /// 書いていないか、一覧から外したフォルダなら 1 つ目（[`Config::add_dest`]）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add_songs_to: Option<PathBuf>,
    /// 入力の遅れの補正（ミリ秒）。叩いた時刻からこの分を引く
    pub input_offset_ms: f64,
    /// 表示の遅れの補正（ミリ秒）
    pub visual_offset_ms: f64,
    /// 1 ミリ秒あたりに落ちるピクセル
    pub scroll_px_per_ms: f32,
    /// 演奏と結果の画面に出すプレイヤー名（空なら何も出さない）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub player_name: String,
    /// 叩いたときに譜面の音を鳴らす（モジュールの音を使うなら切る）
    pub drum_sounds: bool,
    /// 全体の音量（0〜100 %、上流 `MasterVolume`）。書いていなければ 50。
    /// NX の Config.ini からは引き継がない（NX の既定の 100 だと大きすぎる）
    pub master_volume: u8,
    /// 最後に選んだ難易度（0〜4）
    pub level: usize,
    /// 最後に使っていた選曲の並べ替え（[`library::SortKind::key`]。空ならフォルダのまま）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub select_sort: String,
    /// 最後に選曲で選んでいた譜面のファイル。次に起動したら、選曲をこの曲から始める
    #[serde(skip_serializing_if = "String::is_empty")]
    pub select_chart: String,
    /// 練習の周のつなぎ方（"connect" か "restart"）
    pub practice_style: String,
    /// 練習の段の越え方（"easy"、"normal"、"strict"。同じ拍を 3・2・1 回落としたら「もう一度」）
    pub practice_rule: String,
    /// 練習の速度を段階アップで上げる（false なら固定）
    pub practice_ladder: bool,
    /// 練習の速度（%）。段階アップなら始めの速度
    pub practice_speed: u32,
    /// 段階アップの目標の速度（%）
    pub practice_target: u32,
    /// 遅くするときの音程（"keep" は保つ、"tape" は音程ごと遅く）
    pub practice_pitch: String,
    /// 練習でメトロノームを鳴らす（区間の拍ごとに、カウントと同じ大きさで鳴る）
    pub practice_metronome: bool,
    /// 練習の 1 段の周の数（0.5 の 1 セットの周の数 practice_set_laps とは別。そちらは読まない）
    pub practice_step_laps: u32,
    /// 曲の練習のやり方（[`engine::practice_way::Way::key`]。空なら段をのぼる）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub practice_way: String,
    /// パート練習で叩くパート（[`engine::practice_way::Part::key`]。空なら手）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub practice_part: String,
    /// 積み上げの向き（[`engine::practice_way::Build::key`]。空なら前から）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub practice_build: String,
    /// 音符を隠すで隠す音符（[`engine::practice_way::Hide::key`]。空なら全部）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub practice_hide: String,
    /// 「曲を通して」の速度（%）とメトロノーム。区間の練習のものとは分けて覚える
    pub practice_through_speed: u32,
    pub practice_through_metronome: bool,
    /// 基礎練習で最後に選んだドリル（[`engine::drill::Drill::id`]）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub drill: String,
    /// 基礎練習の 1 段ごとのテンポの上げ幅（0・5・10・15）
    pub drill_rise: u32,
    /// 基礎練習のやり方（[`engine::drill::Way::key`]。空ならテンポを上げる）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub drill_way: String,
    /// 基礎練習の手順を左からにする
    pub drill_lefty: bool,
    /// 基礎練習のドリルごとの目標のテンポ（既定から変えたものだけ）
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub drill_bpm: std::collections::BTreeMap<String, u32>,
    /// 今日のメニューの長さ（分。5・10・15）
    pub drill_today_minutes: u32,
    /// 基礎練習の画面を、最後に今日のメニューの行で閉じた
    pub drill_on_today: bool,
    /// 今日のメニューを最後までやった日（YYYY-MM-DD。朝 4 時で区切る）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub drill_today_done: String,
    /// ゲージが尽きたら途中で終わる（STAGE FAILED）。書いていなければ ON（上流の既定）
    pub stage_failed: Option<bool>,
    /// 判定の下のずれの数字（0 は出さない、1 は出す、2 は PERFECT 以外だけ。上流 `ShowLagTime`）
    pub show_lag_time: u8,
    /// ずれの数字の色（0 は TYPE-A：早いを青・遅いを赤、1 は TYPE-B：早いを赤・遅いを青。上流 `ShowLagTimeColor`）
    pub show_lag_time_color: u8,
    /// 結果の画面に早かった数と遅かった数を出す（上流 `ShowLagHitCount`）
    pub show_lag_hit_count: bool,
    /// 前の版（0.2 まで）の、機器を区別しないパッドの割り当て。まだ設定の無い MIDI の機器に重ね、
    /// その機器の設定を作るときに写す（[`crate::inputs`]）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pad_notes: Vec<PadNote>,
    /// MIDI の入力機器ごとの設定
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub midi_devices: Vec<MidiDevice>,
    /// PC のキーボードの割り当てのうち、既定から変えたもの（順に重ねる）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<KeyBind>,
    /// 0.5.0 までの自動更新の ON/OFF。読むだけで書かない（OFF にしていたら `update` を「確かめない」にする）
    #[serde(skip_serializing)]
    pub auto_update: Option<bool>,
    /// 新しい版の扱い（"notify"、"auto"、"off"。[`crate::update::UpdateMode`]）。書いていなければ知らせる
    #[serde(skip_serializing_if = "String::is_empty")]
    pub update: String,
    /// 最後に起動した版（更新のあとに「新しい版になりました」を出す）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub last_version: String,
    /// 最後に使った全画面の出し方（"borderless" か "fullscreen"）。Alt+Enter と F11 でウィンドウから戻る先
    #[serde(skip_serializing_if = "String::is_empty")]
    pub last_full_mode: String,
    /// 画面の言語（"en" か "ja"。[`i18n::Lang::code`]）。新しく入れた人は英語。
    /// 書いていない設定のファイルは英語版の前からの人なので日本語にする（[`Config::load`]、2026-11-22 ユーザーが選んだ）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    /// 他の DTXMania から引き継ぐ画面を一度見せた（タイトルの「見つかりました」の知らせを出さない）
    #[serde(skip_serializing_if = "is_false")]
    pub import_offered: bool,
    /// 開発者モード（設定 ＞ アプリ の「バージョン」を 7 回続けて決定すると ON。開発者メニューが出る）
    #[serde(skip_serializing_if = "is_false")]
    pub developer: bool,
    /// 全画面とボーダーレスを出すモニター（`None` なら窓のあるモニター）。ウィンドウのときは、起動したときにこの真ん中に開く
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitor: Option<MonitorPick>,
    /// 前回終えたときのウィンドウの位置と大きさ（全画面やボーダーレスなら、その前のウィンドウの）。次に起動したときに使う
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<Placement>,
    /// ドラムの音のバランスの全曲のつまみ（パートの名前 → %。[`crate::drum_mix::Part::key`]）。100 のパートは書かない
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub drum_mix: BTreeMap<String, u8>,
    /// 音を出す機器（`None` なら OS の既定の機器で、既定が変わったらついていく）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_device: Option<AudioDevicePick>,
    /// 遅れを合わせる画面で補正を決めた時刻（UNIX 秒）。補正のおすすめは、これより後のプレイだけから出す
    /// （前の機材で遊んだ記録から、決めたばかりの補正を戻すようすすめないように）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calibrated_at: Option<i64>,
    /// 初めての案内を出す（初めて起動したときから、最後まで進むまで）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub welcome: bool,
    /// 設定の表（[`crate::settings`]）の項目の値（config.toml の `[settings]`）。書いていないものは既定
    #[serde(skip_serializing_if = "Values::is_empty")]
    pub settings: Values,
}

/// 選んだ音を出す機器（config.toml の `[audio_device]`）。ID で探し、名前は外れているときに見せる
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevicePick {
    /// [`crate::output::DeviceInfo::id`]
    pub id: String,
    pub name: String,
}

/// パッドの割り当て 1 つ（ノート番号 → レーン）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadNote {
    pub note: u8,
    /// レーンの名前（HH、SD など）か、ドラムのレーンに無い音の種類（splash など。[`Target`]）。
    /// [`UNASSIGNED`] なら割り当てを外す
    pub lane: String,
}

/// 割り当てを外したことを表すレーンの名前
pub const UNASSIGNED: &str = "-";

/// MIDI の入力機器（ポート）1 つの設定。ポートの名前で探し、同じ名前が何台もあれば OS の ID で見分ける
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MidiDevice {
    /// ポートの名前（同じ機種の 2 台目に OS が付ける印は除く。[`crate::midi::base_name`]）
    pub name: String,
    /// OS のポートの ID（Windows はデバイスのパス、macOS は CoreMIDI の番号、Linux は client:port）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// 割り当ての出発点（"roland"、"gm"、"empty"）
    pub preset: String,
    /// 受けるチャンネル（1〜16）。0 ならすべて
    #[serde(skip_serializing_if = "is_zero")]
    pub channel: u8,
    /// これより弱い打撃は捨てる（隣のパッドにつられて鳴る弱い音を除く）。0 なら捨てない
    #[serde(skip_serializing_if = "is_zero")]
    pub min_velocity: u8,
    /// 同じパッドがこれより短い間（ミリ秒）でもう一度届いたら捨てる（パッドの揺れで 2 回届く二度打ちを除く）。0 なら捨てない
    #[serde(skip_serializing_if = "is_zero")]
    pub retrigger_ms: u8,
    /// 開かない（ほかのアプリに使わせるときなど）
    #[serde(skip_serializing_if = "is_false")]
    pub disabled: bool,
    /// 出発点から変えた割り当て（順に重ねる）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<PadNote>,
    /// パッドごとのいつもの強さ（パッドの名前 → 強さ）。叩いて覚え、叩いた音の大きさの基準にする（[`crate::touch`]）
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub usual_velocity: BTreeMap<String, u8>,
}

/// キーボードの割り当て 1 つ（キー → レーン）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyBind {
    /// キーの名前（winit の `KeyCode` の名前。KeyZ、Digit1 など）
    pub key: String,
    /// レーンの名前。[`UNASSIGNED`] なら割り当てを外す
    pub lane: String,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Default for Config {
    fn default() -> Self {
        Self {
            nx_dir: None,
            song_dirs: Vec::new(),
            add_songs_to: None,
            input_offset_ms: 0.0,
            visual_offset_ms: 0.0,
            scroll_px_per_ms: scroll_px_per_ms(7),
            player_name: String::new(),
            drum_sounds: true,
            master_volume: crate::audio::DEFAULT_MASTER_VOLUME,
            level: 2,
            select_sort: String::new(),
            select_chart: String::new(),
            practice_style: LoopStyle::default().name().to_owned(),
            practice_rule: PassRule::default().name().to_owned(),
            practice_ladder: true,
            practice_speed: SpeedPlan::DEFAULT_START,
            practice_target: SpeedPlan::DEFAULT_TARGET,
            practice_pitch: Pitch::default().name().to_owned(),
            practice_metronome: true,
            practice_step_laps: STEP_LAPS,
            practice_way: String::new(),
            practice_part: String::new(),
            practice_build: String::new(),
            practice_hide: String::new(),
            practice_through_speed: ThroughPrefs::DEFAULT_SPEED,
            practice_through_metronome: false,
            drill: String::new(),
            drill_rise: engine::drill::DEFAULT_RISE,
            drill_way: String::new(),
            drill_lefty: false,
            drill_bpm: std::collections::BTreeMap::new(),
            drill_today_minutes: crate::today::DEFAULT_LENGTH,
            drill_on_today: false,
            drill_today_done: String::new(),
            stage_failed: None,
            show_lag_time: 1,
            show_lag_time_color: 0,
            show_lag_hit_count: false,
            pad_notes: Vec::new(),
            midi_devices: Vec::new(),
            keys: Vec::new(),
            auto_update: None,
            update: String::new(),
            last_version: String::new(),
            last_full_mode: String::new(),
            language: String::new(),
            monitor: None,
            window: None,
            audio_device: None,
            import_offered: false,
            developer: false,
            drum_mix: BTreeMap::new(),
            calibrated_at: None,
            welcome: false,
            settings: Values::default(),
        }
    }
}

impl Config {
    /// 設定のフォルダ（Windows は %APPDATA%\DTXManiaST。前の名前のフォルダの引き継ぎは [`crate::app_dirs`]）
    pub fn dir() -> Option<PathBuf> {
        crate::app_dirs::config()
    }

    pub fn path() -> Option<PathBuf> {
        Some(Self::dir()?.join("config.toml"))
    }

    /// 0.1 で DTXManiaNX のフォルダを選んでいたら、その NX のパッドの割り当てと表示の設定を一度だけ引き継ぐ
    /// （曲のフォルダは 0.1 が `song_dirs` に足してある）。0.1 が設定のフォルダの `nx` へ写した NX のスキンと
    /// Config.ini は、もう使わないので消す。引き継いだら true（保存は呼ぶ側で）
    pub fn take_over_nx(&mut self) -> bool {
        let Some(nx_dir) = self.nx_dir.take() else {
            return false;
        };
        let copy = Self::dir()
            .map(|d| d.join("nx"))
            .filter(|d| nx::is_install(d));
        let install = copy
            .as_deref()
            .and_then(nx::Install::open)
            .or_else(|| nx::Install::open(&nx_dir));
        if let Some(i) = &install {
            self.adopt_nx(&i.config);
            log::info!(
                "took over the settings of DTXManiaNX ({})",
                i.root.display()
            );
        }
        if let Some(c) = copy
            && let Err(e) = std::fs::remove_dir_all(&c)
        {
            log::warn!("cannot remove {}: {e}", c.display());
        }
        true
    }

    /// NX の Config.ini のパッドの割り当てと表示の設定を引き継ぐ。
    /// パッドは Roland の既定と違うものだけ足し、この設定の画面で変えた割り当てをそのまま優先する
    fn adopt_nx(&mut self, nx: &nx::NxConfig) {
        let roland = MidiProfile::roland_vdrums().lane_notes();
        let mut pads: Vec<PadNote> = nx
            .midi_notes()
            .into_iter()
            .filter(|&(note, lane)| {
                lane != DrumLane::LBD
                    && !self.pad_notes.iter().any(|p| p.note == note)
                    && !roland.get(&lane).is_some_and(|n| n.contains(&note))
            })
            .map(|(note, lane)| PadNote {
                note,
                lane: lane.name().to_owned(),
            })
            .collect();
        pads.append(&mut self.pad_notes);
        self.pad_notes = pads;
        if self.stage_failed.is_none() {
            self.stage_failed = nx.stage_failed;
        }
        // NX で書いていなければ上流の既定（出さない）
        self.show_lag_time = nx.show_lag_time.unwrap_or(0);
        self.show_lag_time_color = u8::from(nx.lag_color_swapped);
        self.show_lag_hit_count = nx.show_lag_hit_count;
    }

    /// ドラムの音のバランスの全曲のつまみ
    pub fn drum_faders(&self) -> crate::drum_mix::Faders {
        let mut out = crate::drum_mix::UNITY;
        for (key, &v) in &self.drum_mix {
            if let Some(p) = crate::drum_mix::Part::from_key(key) {
                out[p.index()] = v.min(crate::drum_mix::FADER_MAX);
            }
        }
        out
    }

    /// ドラムの音のバランスの全曲のつまみを変える（100 のパートは書かない）
    pub fn set_drum_faders(&mut self, faders: &crate::drum_mix::Faders) {
        self.drum_mix = crate::drum_mix::Part::ALL
            .iter()
            .filter(|p| faders[p.index()] != 100)
            .map(|p| (p.key().to_owned(), faders[p.index()]))
            .collect();
    }

    /// 機器ごとのいつもの強さ（機器の名前 → パッドの名前 → 強さ。[`crate::touch`]）
    pub fn usual_velocities(&self) -> BTreeMap<String, BTreeMap<String, u8>> {
        self.midi_devices
            .iter()
            .filter(|d| !d.usual_velocity.is_empty())
            .map(|d| (d.name.clone(), d.usual_velocity.clone()))
            .collect()
    }

    /// 叩いて分かったいつもの強さ `learned` を、機器の設定に残す（設定に無い機器は残さない）。変わったら true
    pub fn set_usual_velocities(
        &mut self,
        learned: &BTreeMap<String, BTreeMap<String, u8>>,
    ) -> bool {
        let mut changed = false;
        for d in &mut self.midi_devices {
            let Some(pads) = learned.get(&d.name) else {
                continue;
            };
            for (pad, &v) in pads {
                if d.usual_velocity.get(pad) != Some(&v) {
                    d.usual_velocity.insert(pad.clone(), v);
                    changed = true;
                }
            }
        }
        changed
    }

    /// 譜面の速さの段（[`scroll_step`]）
    pub fn scroll_step(&self) -> i64 {
        scroll_step(self.scroll_px_per_ms)
    }

    /// 譜面の速さを段で決める（範囲の外は端に）
    pub fn set_scroll_step(&mut self, step: i64) {
        self.scroll_px_per_ms = scroll_px_per_ms(step);
    }

    /// 全体の音量（%）。ファイルに 100 より大きく書いてあれば 100
    pub fn master_volume(&self) -> u8 {
        self.master_volume.min(100)
    }

    /// 全体の音量を決める（0〜100 に収め、1 段 5 % の刻みにそろえる）
    pub fn set_master_volume(&mut self, v: i64) {
        let step = i64::from(MASTER_VOLUME_STEP);
        self.master_volume = ((v.clamp(0, 100) + step / 2) / step * step).min(100) as u8;
    }

    /// STAGE FAILED にする（書いていなければ ON）
    pub fn stage_failed(&self) -> bool {
        self.stage_failed.unwrap_or(true)
    }

    /// Alt+Enter と F11 でウィンドウから切り替える先（最後に使った方。初めは全画面）
    pub fn full_mode(&self) -> DisplayMode {
        DisplayMode::from_name(&self.last_full_mode)
            .filter(|m| *m != DisplayMode::Window)
            .unwrap_or(DisplayMode::Fullscreen)
    }

    /// 全画面の出し方を使ったら覚える。覚え直したら true
    pub fn remember_full_mode(&mut self, mode: DisplayMode) -> bool {
        if mode == DisplayMode::Window || self.last_full_mode == mode.name() {
            return false;
        }
        mode.name().clone_into(&mut self.last_full_mode);
        true
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::first_run();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Self>(&text) {
                Ok(mut c) => {
                    c.upgrade_update();
                    c.upgrade_language();
                    // 前の版のキーを写したら書き直す
                    if c.settings.upgrade() {
                        c.save();
                    }
                    c
                }
                Err(e) => {
                    log::warn!("{}: {e}", path.display());
                    // 読めなくてもファイルはあるので、英語版の前からの人として日本語で
                    let mut c = Self::default();
                    c.upgrade_language();
                    c
                }
            },
            Err(_) => Self::first_run(),
        }
    }

    /// 設定のファイルが無いとき（初めての起動）。英語で始め、次に書くときに言語も残す。初めての案内を出す。
    /// 難易度は一番やさしいものから（最初から入っている曲を、いきなり難しい譜面で始めないように）
    fn first_run() -> Self {
        Self {
            language: Lang::En.code().to_owned(),
            welcome: true,
            level: 0,
            ..Self::default()
        }
    }

    /// 最初から入っている曲を出すかを、まだ決めていなければ決める。曲のフォルダがまだ無い人にだけ出す
    /// （もう曲のある人の一覧には、勝手に足さない）。一度決めたら、曲を追加しても、設定で変えるまでそのまま
    pub fn settle_demo_song(&mut self) {
        if !self.settings.has(settings::DEMO_SONG) {
            let on = self.song_dirs.is_empty();
            self.settings.set_raw(settings::DEMO_SONG, i64::from(on));
        }
    }

    /// 曲を探す所（曲のフォルダと、最初から入っている曲を出すか）
    pub fn song_sources(&self) -> (Vec<PathBuf>, bool) {
        (
            self.song_dirs.clone(),
            self.settings.flag(settings::DEMO_SONG),
        )
    }

    /// 言語を書いていない設定のファイルは、英語版より前（日本語だけの版）から使っている人なので日本語のままにする
    fn upgrade_language(&mut self) {
        if self.language.is_empty() {
            Lang::Ja.code().clone_into(&mut self.language);
        }
    }

    /// 設定に書いた言語（読めない値なら英語）
    pub fn lang(&self) -> Lang {
        Lang::from_code(&self.language).unwrap_or_default()
    }

    pub fn set_lang(&mut self, lang: Lang) {
        lang.code().clone_into(&mut self.language);
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        let result = (|| -> anyhow::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // 途中で落ちても前のファイルが残るように、別の名前に書いてから置き換える
            let tmp = path.with_extension("toml.tmp");
            std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
            std::fs::rename(&tmp, &path)?;
            Ok(())
        })();
        if let Err(e) = result {
            log::warn!("cannot save {}: {e:#}", path.display());
        }
    }

    /// 設定を入れたばかりの状態に戻したもの（設定の画面の「設定をすべて初めに戻す」）。
    /// 曲のフォルダ（最初から入っている曲を出すかも）、言語、パッドとキーの割り当て（MIDI の機器ごとの設定も）、
    /// 選んでいた曲と難易度、基礎練習の進み具合と、アプリが覚えておくこと（前のバージョン、引き継ぎを勧めたか、
    /// 開発者モード、ウィンドウの位置）は残す
    pub fn reset_settings(&self) -> Self {
        let mut settings = Values::default();
        settings.set_raw(
            settings::DEMO_SONG,
            i64::from(self.settings.flag(settings::DEMO_SONG)),
        );
        Self {
            settings,
            song_dirs: self.song_dirs.clone(),
            add_songs_to: self.add_songs_to.clone(),
            language: self.language.clone(),
            pad_notes: self.pad_notes.clone(),
            midi_devices: self.midi_devices.clone(),
            keys: self.keys.clone(),
            level: self.level,
            select_sort: self.select_sort.clone(),
            select_chart: self.select_chart.clone(),
            drill: self.drill.clone(),
            drill_bpm: self.drill_bpm.clone(),
            drill_today_done: self.drill_today_done.clone(),
            last_version: self.last_version.clone(),
            last_full_mode: self.last_full_mode.clone(),
            import_offered: self.import_offered,
            developer: self.developer,
            window: self.window,
            ..Self::default()
        }
    }

    /// 設定を初めに戻す前の設定を残すファイル
    pub fn before_reset_path() -> Option<PathBuf> {
        Some(Self::dir()?.join("config.before-reset.toml"))
    }

    /// 今の設定を `path` に書く（戻す前の写し）
    pub fn save_copy(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
    }

    /// 0.5.0 までの自動更新を OFF にしていたら、新しい版の扱いを「確かめない」にする（次に書くときに残る）
    fn upgrade_update(&mut self) {
        if self.update.is_empty() && self.auto_update == Some(false) {
            self.update = UpdateMode::Off.name().to_owned();
        }
    }

    /// 新しい版の扱い（読めない値なら既定の「知らせる」）
    pub fn update_mode(&self) -> UpdateMode {
        UpdateMode::from_name(&self.update).unwrap_or_default()
    }

    pub fn set_update_mode(&mut self, mode: UpdateMode) {
        mode.name().clone_into(&mut self.update);
    }

    /// 起動した版を覚える。前と違う版なら、前の版（分かれば）を返す（呼ぶ側が知らせて保存する）。
    /// 初めての起動なら何も返さない。0.5.0 までの設定（前の版を覚えていない）なら空の文字を返す
    pub fn remember_version(&mut self, current: &str) -> Option<String> {
        if self.last_version == current {
            return None;
        }
        let previous = std::mem::replace(&mut self.last_version, current.to_owned());
        (!previous.is_empty() || self.auto_update.is_some()).then_some(previous)
    }

    /// 書いてあるファイルが読める（または無い）ときだけ保存する。起動しただけで書くときに使い、
    /// 読めないファイルを既定の値で上書きしない
    pub fn save_unless_broken(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Ok(text) = std::fs::read_to_string(&path)
            && toml::from_str::<Self>(&text).is_err()
        {
            return;
        }
        self.save();
    }

    /// 練習の周のつなぎ方（読めない値なら既定）
    pub fn loop_style(&self) -> LoopStyle {
        LoopStyle::from_name(&self.practice_style).unwrap_or_default()
    }

    /// 練習の苦手の見方（読めない値なら既定）
    pub fn pass_rule(&self) -> PassRule {
        PassRule::from_name(&self.practice_rule).unwrap_or_default()
    }

    /// 練習の速度の決め方
    pub fn speed_plan(&self) -> SpeedPlan {
        let speed = snap_speed(i64::from(self.practice_speed));
        if self.practice_ladder {
            SpeedPlan::Ladder {
                start: speed,
                target: snap_speed(i64::from(self.practice_target)),
            }
        } else {
            SpeedPlan::Fixed(speed)
        }
    }

    /// 遅くするときの音程（読めない値なら既定）
    pub fn pitch(&self) -> Pitch {
        Pitch::from_name(&self.practice_pitch).unwrap_or_default()
    }

    /// 練習の決めごと（区間のほか）
    pub fn practice_prefs(&self) -> PracticePrefs {
        PracticePrefs {
            style: self.loop_style(),
            rule: self.pass_rule(),
            speed: self.speed_plan(),
            pitch: self.pitch(),
            metronome: self.practice_metronome,
            step_laps: self.step_laps(),
            way: Way::from_key(&self.practice_way).unwrap_or_default(),
            part: Part::from_key(&self.practice_part).unwrap_or_default(),
            build: Build::from_key(&self.practice_build).unwrap_or_default(),
            hide: Hide::from_key(&self.practice_hide).unwrap_or_default(),
            through: ThroughPrefs {
                speed: snap_speed(i64::from(self.practice_through_speed)),
                metronome: self.practice_through_metronome,
            },
        }
    }

    /// 練習の決めごとを残す（次の練習でも使う）
    /// 基礎練習の画面で覚えておく値
    pub fn drill_prefs(&self) -> crate::drill_menu::Prefs {
        let way =
            engine::drill::Way::from_key(&self.drill_way).unwrap_or(engine::drill::Way::Climb);
        crate::drill_menu::Prefs {
            last: self.drill.clone(),
            rise: self.drill_rise,
            bpm: self.drill_bpm.clone(),
            way: way.key(),
            lefty: self.drill_lefty,
            today_minutes: self.drill_today_minutes,
            on_today: self.drill_on_today,
        }
    }

    pub fn set_drill_prefs(&mut self, p: crate::drill_menu::Prefs) {
        self.drill = p.last;
        self.drill_rise = p.rise;
        self.drill_bpm = p.bpm;
        self.drill_way = p.way;
        self.drill_lefty = p.lefty;
        self.drill_today_minutes = p.today_minutes;
        self.drill_on_today = p.on_today;
    }

    pub fn set_practice_prefs(&mut self, p: PracticePrefs) {
        self.practice_style = p.style.name().to_owned();
        self.practice_rule = p.rule.name().to_owned();
        match p.speed {
            SpeedPlan::Fixed(s) => {
                self.practice_ladder = false;
                self.practice_speed = s;
            }
            SpeedPlan::Ladder { start, target } => {
                self.practice_ladder = true;
                self.practice_speed = start;
                self.practice_target = target;
            }
        }
        self.practice_pitch = p.pitch.name().to_owned();
        self.practice_metronome = p.metronome;
        self.practice_step_laps = p.step_laps;
        // 既定の値は書かない（今までの設定のファイルと同じに見えるように）
        let key = |k: &str, default: &str| {
            if k == default {
                String::new()
            } else {
                k.to_owned()
            }
        };
        self.practice_way = key(p.way.key(), Way::default().key());
        self.practice_part = key(p.part.key(), Part::default().key());
        self.practice_build = key(p.build.key(), Build::default().key());
        self.practice_hide = key(p.hide.key(), Hide::default().key());
        self.practice_through_speed = p.through.speed;
        self.practice_through_metronome = p.through.metronome;
    }

    /// 練習の 1 段の周の数（選べる数のうち一番近いもの）
    pub fn step_laps(&self) -> u32 {
        STEP_LAPS_CHOICES
            .into_iter()
            .min_by_key(|&n| n.abs_diff(self.practice_step_laps))
            .unwrap_or(STEP_LAPS)
    }

    /// 前の版の、機器を区別しないパッドの割り当て（読めないレーンの名前は飛ばす）
    pub fn pad_overrides(&self) -> Vec<(u8, Option<Target>)> {
        note_overrides(&self.pad_notes)
    }

    /// 設定の画面で変えた割り当てがあるか
    pub fn has_custom_assignments(&self) -> bool {
        !self.pad_notes.is_empty()
            || !self.keys.is_empty()
            || self.midi_devices.iter().any(|d| !d.notes.is_empty())
    }

    /// 曲のフォルダを足す（同じものは足さない）。足したら true
    pub fn add_song_dir(&mut self, dir: PathBuf) -> bool {
        if self.song_dirs.contains(&dir) {
            return false;
        }
        self.song_dirs.push(dir);
        true
    }

    /// ドロップした曲を写す先。選んだ曲のフォルダ、無ければ 1 つ目、曲のフォルダが 1 つも無ければ
    /// ドキュメントの DTXManiaST\Songs（写したときに曲のフォルダに足す）
    pub fn add_dest(&self) -> PathBuf {
        self.add_songs_to
            .as_ref()
            .filter(|d| self.song_dirs.contains(d))
            .or(self.song_dirs.first())
            .cloned()
            .unwrap_or_else(default_add_dir)
    }

    /// 写す先を次の曲のフォルダにする（1 つしか無ければそのまま）
    pub fn next_add_dest(&mut self) {
        let n = self.song_dirs.len();
        if n == 0 {
            return;
        }
        let now = self.add_dest();
        let i = self.song_dirs.iter().position(|d| *d == now).unwrap_or(0);
        self.add_songs_to = Some(self.song_dirs[(i + 1) % n].clone());
    }
}

/// 曲のフォルダが無いときにドロップした曲を写す先（ドキュメントの DTXManiaST\Songs。
/// ドキュメントのフォルダが分からなければ設定のフォルダの Songs）
fn default_add_dir() -> PathBuf {
    dirs::document_dir()
        .map(|d| d.join(crate::app_dirs::NAME))
        .or_else(Config::dir)
        .map_or_else(|| PathBuf::from("Songs"), |d| d.join("Songs"))
}

/// 割り当ての並び（ノート → レーン、`None` は外す）。読めないレーンの名前は飛ばす
pub fn note_overrides(notes: &[PadNote]) -> Vec<(u8, Option<Target>)> {
    notes
        .iter()
        .filter_map(|p| {
            if p.lane == UNASSIGNED {
                Some((p.note, None))
            } else {
                Some((p.note, Some(Target::from_name(&p.lane)?)))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_players_start_in_english_and_earlier_players_keep_japanese() {
        // 初めての起動は英語で、書くときに言語も残す（次の起動で日本語と取り違えない）
        let first = Config::first_run();
        assert_eq!(first.lang(), Lang::En);
        let text = toml::to_string_pretty(&first).unwrap();
        let mut again: Config = toml::from_str(&text).unwrap();
        again.upgrade_language();
        assert_eq!(again.lang(), Lang::En);
        // 英語版より前の設定（言語が無い）は日本語のまま
        let mut earlier: Config = toml::from_str("level = 3\n").unwrap();
        earlier.upgrade_language();
        assert_eq!(earlier.lang(), Lang::Ja);
        // 選んだ言語はそのまま
        let mut chosen: Config = toml::from_str("language = \"en\"\n").unwrap();
        chosen.upgrade_language();
        assert_eq!(chosen.lang(), Lang::En);
        chosen.set_lang(Lang::Ja);
        assert!(
            toml::to_string_pretty(&chosen)
                .unwrap()
                .contains("language = \"ja\"")
        );
    }

    #[test]
    fn the_guide_shows_until_it_is_finished_and_only_on_a_new_install() {
        let mut first = Config::first_run();
        assert!(first.welcome);
        // 途中で閉じても、次の起動でまた出す
        let text = toml::to_string_pretty(&first).unwrap();
        assert!(toml::from_str::<Config>(&text).unwrap().welcome);
        // 終えたら書かない。前から使っている人（項目が無い）にも出さない
        first.welcome = false;
        let text = toml::to_string_pretty(&first).unwrap();
        assert!(!text.contains("welcome"));
        assert!(!toml::from_str::<Config>(&text).unwrap().welcome);
        // 設定を初めに戻しても、もう一度は出さない
        assert!(!Config::first_run().reset_settings().welcome);
    }

    #[test]
    fn the_included_song_is_only_shown_to_people_without_songs() {
        // 初めての人には出し、曲のフォルダを追加しても出したまま（消すのは設定で）
        let mut c = Config::first_run();
        c.settle_demo_song();
        assert_eq!(c.song_sources(), (vec![], true));
        c.song_dirs.push(PathBuf::from("a"));
        let mut c: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        c.settle_demo_song();
        assert_eq!(c.song_sources(), (vec![PathBuf::from("a")], true));
        // もう曲のある人の一覧には、勝手に足さない。設定を初めに戻しても出てこない
        let mut old: Config = toml::from_str("song_dirs = [\"a\"]").unwrap();
        old.settle_demo_song();
        assert!(!old.song_sources().1);
        assert!(!old.reset_settings().song_sources().1);
    }

    #[test]
    fn the_scroll_speed_is_counted_by_halves() {
        // 前からの設定（0.6 が初めの値だった）は、同じ速さのまま、いちばん近い数で見せる
        let mut c: Config = toml::from_str("scroll_px_per_ms = 0.6\n").unwrap();
        assert_eq!(c.scroll_px_per_ms, 0.6);
        assert_eq!(scroll_text(c.scroll_step()), "3.5");
        // 1 段で 0.5 ずつ変わる
        c.set_scroll_step(c.scroll_step() + 1);
        assert_eq!(scroll_text(c.scroll_step()), "4.0");
        assert!((c.scroll_px_per_ms - 0.715).abs() < 1e-6);
        // どの段も、速さにして戻すと同じ段
        for n in SCROLL_STEPS.0..=SCROLL_STEPS.1 {
            assert_eq!(scroll_step(scroll_px_per_ms(n)), n);
        }
        // 端で止まる
        c.set_scroll_step(0);
        assert_eq!(scroll_text(c.scroll_step()), "0.5");
        c.set_scroll_step(99);
        assert_eq!(scroll_text(c.scroll_step()), "16.5");
        assert_eq!(scroll_text(scroll_step(3.0)), "16.5");
    }

    #[test]
    fn missing_keys_use_defaults() {
        let c: Config = toml::from_str("input_offset_ms = 12.0\n").unwrap();
        assert_eq!(c.input_offset_ms, 12.0);
        assert_eq!(scroll_text(c.scroll_step()), "3.5");
        assert!(c.drum_sounds);
        // 前の版の設定（音量の項目が無い）でも 50 % で鳴らす
        assert_eq!(c.master_volume(), 50);
        assert_eq!(c.loop_style(), LoopStyle::Connect);
        assert_eq!(c.pass_rule(), PassRule::Normal);
        assert_eq!(c.speed_plan(), SpeedPlan::default());
        assert_eq!(c.pitch(), Pitch::Keep);
    }

    #[test]
    fn drill_prefs_round_trip_through_the_file() {
        let mut c = Config::default();
        assert_eq!(c.drill_prefs().rise, engine::drill::DEFAULT_RISE);
        let mut p = c.drill_prefs();
        p.last = "paradiddle".into();
        p.rise = 5;
        p.bpm.insert("paradiddle".into(), 135);
        p.way = engine::drill::Way::Endurance(2).key();
        p.lefty = true;
        p.today_minutes = 15;
        p.on_today = true;
        c.set_drill_prefs(p.clone());
        // 表（[drill_bpm]）があっても、あとの項目と一緒に書ける
        c.language = "ja".into();
        let text = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.drill_prefs(), p);
        assert_eq!(back.language, "ja");
        // 書いていなければ既定
        let old: Config = toml::from_str("level = 3\n").unwrap();
        assert_eq!(old.drill_prefs(), crate::drill_menu::Prefs::default());
    }

    #[test]
    fn practice_prefs_round_trip() {
        let mut c = Config::default();
        let p = PracticePrefs {
            style: LoopStyle::Restart,
            rule: PassRule::Strict,
            speed: SpeedPlan::Fixed(85),
            pitch: Pitch::Tape,
            metronome: false,
            step_laps: 6,
            way: Way::Part,
            part: Part::Toms,
            build: Build::Backward,
            hide: Hide::Part(Part::Feet),
            through: ThroughPrefs {
                speed: 65,
                metronome: true,
            },
        };
        c.set_practice_prefs(p);
        assert_eq!(c.practice_prefs(), p);
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(back.practice_prefs(), p);
        // 段階アップに戻しても目標は前の値のまま
        c.practice_ladder = true;
        assert_eq!(
            c.speed_plan(),
            SpeedPlan::Ladder {
                start: 85,
                target: 100
            }
        );
        // 刻みに合わない速度は直す
        c.practice_speed = 7;
        assert_eq!(c.speed_plan().first_speed(), 25);
    }

    #[test]
    fn unknown_practice_names_fall_back() {
        let c: Config =
            toml::from_str("practice_style = \"loop\"\npractice_rule = \"strict\"\n").unwrap();
        assert_eq!(c.loop_style(), LoopStyle::Connect);
        assert_eq!(c.pass_rule(), PassRule::Strict);
    }

    #[test]
    fn pad_notes_skip_unknown_lanes() {
        let c: Config = toml::from_str(
            "[[pad_notes]]\nnote = 1\nlane = \"XX\"\n[[pad_notes]]\nnote = 2\nlane = \"-\"\n",
        )
        .unwrap();
        assert_eq!(c.pad_overrides(), vec![(2, None)]);
    }

    #[test]
    fn devices_and_keys_are_saved() {
        let text = "\
[[midi_devices]]
name = \"Finger Drum Pad\"
id = \"usb-1\"
preset = \"empty\"
channel = 10

[[midi_devices.notes]]
note = 3
lane = \"FT\"

[[midi_devices]]
name = \"V51\"
preset = \"roland\"
disabled = true

[[keys]]
key = \"KeyX\"
lane = \"LP\"
";
        let c: Config = toml::from_str(text).unwrap();
        assert_eq!(c.midi_devices.len(), 2);
        assert_eq!(c.midi_devices[0].channel, 10);
        assert_eq!(
            note_overrides(&c.midi_devices[0].notes),
            vec![(3, Some(Target::Lane(DrumLane::FT)))]
        );
        assert!(c.midi_devices[1].disabled);
        assert!(c.midi_devices[1].id.is_empty());
        assert!(c.has_custom_assignments());
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        // 書いていない項目は既定（すべてのチャンネル、使う）で、書き出しにも出さない
        let out = toml::to_string_pretty(&c).unwrap();
        assert_eq!(out.matches("channel").count(), 1);
        assert_eq!(out.matches("disabled").count(), 1);
    }

    #[test]
    fn takes_over_nx_settings_once() {
        // 0.1 の設定：NX のフォルダは読むが、書き戻さない
        let mut c: Config =
            toml::from_str("nx_dir = \"/nx\"\n[[pad_notes]]\nnote = 50\nlane = \"FT\"\n").unwrap();
        assert_eq!(c.nx_dir.as_deref(), Some(std::path::Path::new("/nx")));
        assert!(!toml::to_string_pretty(&c).unwrap().contains("nx_dir"));
        let nx = nx::NxConfig::parse(
            "[System]\nStageFailed=0\nShowLagTime=2\nShowLagTimeColor=1\nShowLagHitCount=1\n\
             [DrumsKeyAssign]\nSD=M038,M040,M099\nHT=M050\nLBD=M033\n",
        );
        c.adopt_nx(&nx);
        // 38 と 40 は Roland の既定と同じなので足さない。50 はここで変えたほうを残す。LBD は扱わない
        assert_eq!(
            c.pad_overrides(),
            vec![
                (99, Some(Target::Lane(DrumLane::SD))),
                (50, Some(Target::Lane(DrumLane::FT)))
            ]
        );
        assert!(!c.stage_failed());
        assert_eq!(c.show_lag_time, 2);
        assert_eq!(c.show_lag_time_color, 1);
        assert!(c.show_lag_hit_count);
        // ここで決めた STAGE FAILED は NX より優先する
        let mut c = Config {
            stage_failed: Some(true),
            ..Config::default()
        };
        c.adopt_nx(&nx);
        assert!(c.stage_failed());
    }

    #[test]
    fn master_volume_defaults_to_half_and_moves_in_steps() {
        let mut c = Config::default();
        assert_eq!(c.master_volume(), 50);
        c.set_master_volume(35);
        assert_eq!(c.master_volume(), 35);
        c.set_master_volume(-100);
        assert_eq!(c.master_volume(), 0);
        c.set_master_volume(300);
        assert_eq!(c.master_volume(), 100);
        // ファイルに書いた半端な値から 1 段動かすと、刻みに合わせて直す
        let mut c: Config = toml::from_str("master_volume = 42\n").unwrap();
        c.set_master_volume(i64::from(c.master_volume()) + 5);
        assert_eq!(c.master_volume(), 45);
        let mut c: Config = toml::from_str("master_volume = 200\n").unwrap();
        assert_eq!(c.master_volume(), 100);
        c.set_master_volume(i64::from(c.master_volume()) - 5);
        assert_eq!(c.master_volume(), 95);
    }

    #[test]
    fn master_volume_is_kept_for_the_next_version() {
        // 一度下げた音量は保存して読み直しても同じ（版を上げても設定のファイルは同じ所）
        let mut c = Config::default();
        c.set_master_volume(20);
        let text = toml::to_string_pretty(&c).unwrap();
        assert!(text.contains("master_volume = 20"));
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.master_volume(), 20);
        // NX の設定を引き継いでも音量は変わらない
        let mut c = back;
        c.adopt_nx(&nx::NxConfig::parse("[System]\nMasterVolume=100\n"));
        assert_eq!(c.master_volume(), 20);
    }

    #[test]
    fn f11_returns_to_the_last_full_mode() {
        let mut c = Config::default();
        assert_eq!(c.full_mode(), DisplayMode::Fullscreen);
        assert!(!c.remember_full_mode(DisplayMode::Window));
        assert!(c.remember_full_mode(DisplayMode::Borderless));
        assert!(!c.remember_full_mode(DisplayMode::Borderless));
        assert_eq!(c.full_mode(), DisplayMode::Borderless);
        let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.full_mode(), DisplayMode::Borderless);
        // 読めない名前やウィンドウは全画面に
        c.last_full_mode = "window".into();
        assert_eq!(c.full_mode(), DisplayMode::Fullscreen);
    }

    #[test]
    fn picked_monitor_round_trips() {
        let mut c = Config::default();
        assert!(!toml::to_string(&c).unwrap().contains("monitor"));
        c.monitor = Some(MonitorPick {
            name: r"\\.\DISPLAY2".into(),
            x: 2560,
            y: -120,
        });
        // 表（[settings]）と並んでも読み書きできる
        c.settings.set_display_mode(DisplayMode::Borderless);
        let text = toml::to_string(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.monitor, c.monitor, "{text}");
        assert_eq!(back.settings.display_mode(), DisplayMode::Borderless);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.song_dirs.push(PathBuf::from("曲"));
        c.level = 4;
        c.master_volume = 70;
        c.stage_failed = Some(false);
        c.show_lag_time = 2;
        c.show_lag_time_color = 1;
        c.show_lag_hit_count = true;
        c.pad_notes.push(PadNote {
            note: 60,
            lane: "HT".to_owned(),
        });
        c.keys.push(KeyBind {
            key: "KeyX".to_owned(),
            lane: "LP".to_owned(),
        });
        c.midi_devices.push(MidiDevice {
            name: "TD-27".to_owned(),
            preset: "roland".to_owned(),
            ..MidiDevice::default()
        });
        c.set_update_mode(UpdateMode::Auto);
        c.last_version = "0.5.0".to_owned();
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn auto_update_off_becomes_no_checks() {
        let mut c: Config = toml::from_str("auto_update = false").unwrap();
        c.upgrade_update();
        assert_eq!(c.update_mode(), UpdateMode::Off);
        // 書くのは新しいキーだけ
        let text = toml::to_string_pretty(&c).unwrap();
        assert!(text.contains("update = \"off\""), "{text}");
        assert!(!text.contains("auto_update"), "{text}");
        // ON のままだった人は、勝手に入れ替えない「知らせる」になる
        let mut c: Config = toml::from_str("auto_update = true").unwrap();
        c.upgrade_update();
        assert_eq!(c.update_mode(), UpdateMode::Notify);
        // 読めない値は既定
        let c: Config = toml::from_str("update = \"later\"").unwrap();
        assert_eq!(c.update_mode(), UpdateMode::Notify);
    }

    #[test]
    fn a_new_version_is_noticed_once() {
        // 初めての起動
        let mut c = Config::default();
        assert_eq!(c.remember_version("0.5.1"), None);
        assert_eq!(c.remember_version("0.5.1"), None);
        assert_eq!(c.remember_version("0.5.2"), Some("0.5.1".to_owned()));
        assert_eq!(c.last_version, "0.5.2");
        // 0.5.0 までの設定（自動更新のキーはあるが、前の版を覚えていない）
        let mut c: Config = toml::from_str("auto_update = true").unwrap();
        assert_eq!(c.remember_version("0.5.1"), Some(String::new()));
    }

    #[test]
    fn dropped_songs_go_to_the_chosen_song_folder() {
        let mut c = Config::default();
        // 曲のフォルダが無ければドキュメントか設定のフォルダの Songs
        assert!(c.add_dest().ends_with("Songs"));
        c.next_add_dest();
        assert_eq!(c.add_songs_to, None);
        c.song_dirs = vec![PathBuf::from("a"), PathBuf::from("b")];
        assert_eq!(c.add_dest(), PathBuf::from("a"));
        c.next_add_dest();
        assert_eq!(c.add_dest(), PathBuf::from("b"));
        let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.add_dest(), PathBuf::from("b"));
        c.next_add_dest();
        assert_eq!(c.add_dest(), PathBuf::from("a"));
        // 一覧から外したフォルダは選べない（1 つ目に戻る）
        c.add_songs_to = Some(PathBuf::from("gone"));
        assert_eq!(c.add_dest(), PathBuf::from("a"));
        assert!(
            !toml::to_string(&Config::default())
                .unwrap()
                .contains("add_songs_to")
        );
    }

    #[test]
    fn reset_keeps_songs_language_and_pads() {
        let mut c = Config::first_run();
        c.set_lang(Lang::Ja);
        c.song_dirs = vec![PathBuf::from("songs")];
        c.input_offset_ms = 25.0;
        c.master_volume = 30;
        c.keys = vec![KeyBind {
            key: "KeyZ".to_owned(),
            lane: "BD".to_owned(),
        }];
        c.midi_devices = vec![MidiDevice {
            name: "V51".to_owned(),
            min_velocity: 8,
            ..MidiDevice::default()
        }];
        c.settings.set_raw(crate::settings::REVERSE, 1);
        c.last_version = "0.19.0".to_owned();
        let r = c.reset_settings();
        assert_eq!(r.lang(), Lang::Ja);
        assert_eq!(r.song_dirs, c.song_dirs);
        assert_eq!(r.keys, c.keys);
        assert_eq!(r.midi_devices, c.midi_devices);
        assert_eq!(r.last_version, "0.19.0");
        assert_eq!(r.input_offset_ms, 0.0);
        assert_eq!(r.master_volume, Config::default().master_volume);
        assert!(!r.settings.flag(crate::settings::REVERSE));
    }
}
