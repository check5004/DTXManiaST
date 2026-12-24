//! DTXManiaST 本体。
//!
//! - 曲のフォルダを探して選曲し、BGM を鳴らし、落ちてくる音符を叩いて判定する
//! - 曲の区間（小節の範囲）を選んで繰り返し練習できる。遊んだ記録から苦手な小節を出す
//! - 判定は MIDI の時刻と音の再生位置で行い、画面のフレームには左右されない
//! - 電子ドラムが無いときはキーボードで叩ける
//! - 設定（曲のフォルダ・補正値など）は config.toml に残す
//! - 画面は DTXManiaNX と同じ画像と配置で描く。画像と音はアプリに入れた NX のスキン（`assets/skin`）
//! - 起動するとタイトル。そこから選曲と設定へ進む
//! - Setup.exe で入れたときは、起動したときに GitHub のリリースから新しい版を落とし、終えるときに入れ替える
//! - Windows のリリース版はコンソールの窓を出さない。ログは設定のフォルダの dtxmaniast.log にも書く（`logging`）

// 開発中（debug）は、ログが見えるようにコンソールを残す
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_dirs;
mod app_icon;
mod audio;
mod awake;
mod backup;
mod band;
mod bell_look;
mod capture;
mod chart_picture;
mod chart_sound;
mod choke_look;
mod choke_pick;
mod choke_review;
mod config;
mod config_view;
mod crash;
mod credits;
mod demo_song;
mod dev_report;
mod dev_view;
mod discord;
mod drill;
mod drill_hud;
mod drill_menu;
mod drop_view;
mod drum_mix;
mod editor;
mod fonts;
mod frames;
mod game;
mod gamepad;
mod gfx;
mod highlight;
mod history;
mod input_gate;
mod inputs;
mod jobs;
mod kind_board;
mod kind_look;
mod kit_demo;
mod kit_phrase;
mod kit_view;
mod lag_view;
mod lane_layout;
mod loading;
mod logging;
mod medley;
mod menu_pads;
mod midi;
mod mix_demo;
mod mixer_view;
mod model_check;
mod module_kits;
mod module_link;
mod module_probe;
mod movie;
mod no_songs;
mod note_colors;
mod nx_import;
mod output;
mod pad_guard;
mod pad_mute;
mod pause_care;
mod perf;
mod play_view;
mod practice;
mod practice_hud;
mod practice_menu;
mod privacy;
mod progress;
mod ranking_view;
mod reader;
mod records_view;
mod replay;
mod replay_view;
mod result_compare;
mod result_detail;
mod result_drill;
mod result_training;
mod result_view;
mod ride_bell;
mod rim_look;
mod rollback;
mod search_box;
mod section_sound;
mod select;
mod select_hud;
mod settings;
mod settings_ui;
mod sfx;
mod shutter;
mod skin;
mod song_adder;
mod song_audio;
mod song_level;
mod songs;
mod sound_kinds;
mod stretch;
mod sync_view;
mod takeover;
mod tempo_hud;
mod text;
mod text_field;
mod time;
mod title_view;
mod today;
mod touch;
mod ui;
mod update;
mod update_view;
mod version;
mod welcome;
mod whats_new;
mod window_mode;
mod xa;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use dtx::DrumLane;
use engine::input::{InputEvent, MidiMessage, MidiProfile, Normalizer, PedalHold, Target};
use engine::stroke::SnareRule;
use i18n::{t, tf};
use inputs::MidiMonitor;
use library::SortKind;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::chart_sound::AutoMix;
use crate::config::Config;
use crate::config_view::{
    ConfigAction, ConfigInfo, ConfigInput, ConfigView, Drill, ItemId, PlayPos, Row, Setting,
};
use crate::game::{GaugeRule, HitSoundRule, Outcome, Play, Rules};
use crate::gfx::{Canvas, Gfx, Pointer, Press};
use crate::history::History;
use crate::input_gate::{InputGate, Scene};
use crate::kind_board::{BoardInput, BoardResult};
use crate::lag_view::LagResult;
use crate::loading::{Job, Loading};
use crate::menu_pads::{MenuHit, MenuPads, Verdict};
use crate::midi::MidiIn;
use crate::mixer_view::MixerInput;
use crate::pad_guard::PadGuard;
use crate::play_view::PlayView;
use crate::practice::{PracticeOptions, PracticeSetup};
use crate::practice_menu::{Done, Finished, MenuInput, PracticeMenu, Spot};
use crate::ranking_view::{RankInput, Ranking};
use crate::reader::Reader;
use crate::records_view::{RecordsAction, RecordsInput, RecordsView};
use crate::replay_view::{Back, ReplayRun};
use crate::result_compare::Compare;
use crate::result_detail::Detail;
use crate::result_view::{Page, ResultInfo, ResultView};
use crate::section_sound::SectionAudio;
use crate::select::{PREVIEW_WAIT, SelectView};
use crate::settings::{DisplayMode, Vsync};
use crate::sfx::{Se, Sfx};
use crate::shutter::Shutter;
use crate::songs::SongList;
use crate::time::host_us;
use crate::title_view::{Ending, TitleItem, TitleView};
use crate::update_view::Corner;
use crate::welcome::WelcomeView;
use crate::window_mode::MonitorPick;

struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    egui_renderer: egui_wgpu::Renderer,
    /// 描く画像を続けて受け取れなかった回数
    timeouts: u32,
    /// 前のフレームで、描く画像（画面の空き）を待った時間
    waited: Duration,
    /// 次に描く画面を PNG にして残す先（F12 と、記録を更新した結果の画面）
    capture: Option<PathBuf>,
    /// この GPU と窓で使える出し方（垂直同期の低遅延が使えるか）
    present_modes: Vec<wgpu::PresentMode>,
}

/// 描く画像をこの回数続けて受け取れなければ、画面への出力を作り直す
/// （1 回は 1 秒待つ。そのままにすると画面が止まったまま遊びだけ進む）
const TIMEOUTS_BEFORE_RECONFIGURE: u32 = 3;

impl Gpu {
    fn new(window: Arc<Window>, vsync: Vsync) -> Result<Self> {
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone()).context(t(
            "Cannot prepare the window for drawing (surface)",
            "ウィンドウに描画する準備（サーフェス）ができません",
        ))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context(t("No usable GPU found", "使える GPU が見つかりません"))?;
        log::info!("GPU: {:?}", adapter.get_info().name);
        // NX のスキンには縦 4080 の画像などがあるので、GPU が扱える一番大きい画像の大きさを使う
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .context(t("Cannot set up the GPU", "GPU を初期化できません"))?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context(t(
                "This GPU cannot draw to the window",
                "この GPU ではウィンドウに描画できません",
            ))?;
        // egui は sRGB でない形式を前提に色を作るので、選べるならそちらにする
        let caps = surface.get_capabilities(&adapter);
        if let Some(f) = caps.formats.iter().find(|f| !f.is_srgb()) {
            config.format = *f;
        }
        // 遅れを小さくするため、待ち行列の深さを最小にする
        config.desired_maximum_frame_latency = 1;
        config.present_mode = present_mode(vsync, &caps.present_modes);
        log::info!("present modes: {:?}", caps.present_modes);
        surface.configure(&device, &config);
        let egui_renderer = egui_wgpu::Renderer::new(
            &device,
            config.format,
            egui_wgpu::RendererOptions::default(),
        );
        Ok(Self {
            surface,
            device,
            queue,
            config,
            egui_renderer,
            timeouts: 0,
            waited: Duration::ZERO,
            capture: None,
            present_modes: caps.present_modes,
        })
    }

    /// 垂直同期（上流の VSyncWait）を切り替える
    fn set_vsync(&mut self, vsync: Vsync) {
        let mode = present_mode(vsync, &self.present_modes);
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// 描く。画面を残したら、その先を返す
    fn render(&mut self, ctx: &egui::Context, mut output: egui::FullOutput) -> Option<PathBuf> {
        // 字形などのテクスチャは、画面を描けないフレームでも必ず反映する（捨てると文字が出ない）
        let mut textures = std::mem::take(&mut output.textures_delta);
        for (id, deltas) in textures.set.drain() {
            for delta in &deltas {
                self.egui_renderer
                    .update_texture(&self.device, &self.queue, id, delta);
            }
        }
        let free: Vec<egui::TextureId> = textures.free.drain().collect();
        let saved = self.draw(ctx, output.shapes, output.pixels_per_point);
        for id in &free {
            self.egui_renderer.free_texture(id);
        }
        saved
    }

    fn draw(
        &mut self,
        ctx: &egui::Context,
        shapes: Vec<egui::epaint::ClippedShape>,
        ppp: f32,
    ) -> Option<PathBuf> {
        let asked = Instant::now();
        let got = self.surface.get_current_texture();
        self.waited = asked.elapsed();
        let frame = match got {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.surface.configure(&self.device, &self.config);
                frame
            }
            wgpu::CurrentSurfaceTexture::Occluded => return None,
            wgpu::CurrentSurfaceTexture::Timeout => {
                self.timeouts += 1;
                if self.timeouts >= TIMEOUTS_BEFORE_RECONFIGURE {
                    log::warn!("no frame for {} tries; reconfiguring", self.timeouts);
                    self.surface.configure(&self.device, &self.config);
                    self.timeouts = 0;
                }
                return None;
            }
            other => {
                log::warn!("skip frame: {other:?}");
                self.surface.configure(&self.device, &self.config);
                return None;
            }
        };
        self.timeouts = 0;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: ppp,
        };
        let jobs = ctx.tessellate(shapes, ppp);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let extra = self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &jobs,
            &screen,
        );
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.02,
                            g: 0.02,
                            b: 0.05,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let mut pass = pass.forget_lifetime();
            self.egui_renderer.render(&mut pass, &jobs, &screen);
        }
        // 画面を残すときは、同じ絵を読み出せる画像にも描く（窓の画像は読み出せないことがある）
        let capture = self.capture.take().map(|path| {
            let shot = capture::Shot::new(
                &self.device,
                self.config.format,
                self.config.width,
                self.config.height,
            );
            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("capture"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: shot.view(),
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                let mut pass = pass.forget_lifetime();
                self.egui_renderer.render(&mut pass, &jobs, &screen);
            }
            shot.copy(&mut encoder);
            (shot, path)
        });
        self.queue
            .submit(extra.into_iter().chain([encoder.finish()]));
        self.queue.present(frame);
        let (shot, path) = capture?;
        shot.save(&self.device, path.clone());
        Some(path)
    }
}

/// 垂直同期の選び方に当たる出し方（選べなければ wgpu が近いものにする）。
/// 低遅延は Mailbox（モニターに合わせたまま、待たずに一番新しい絵を出す）で、使えなければ ON と同じ
fn present_mode(vsync: Vsync, available: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    match vsync {
        Vsync::LowLatency if available.contains(&wgpu::PresentMode::Mailbox) => {
            wgpu::PresentMode::Mailbox
        }
        Vsync::On | Vsync::LowLatency => wgpu::PresentMode::AutoVsync,
        Vsync::Off => wgpu::PresentMode::AutoNoVsync,
    }
}

/// 曲を読むのに使う設定。読むスレッドへ渡せるように、設定から写しておく
struct LoadSettings {
    input_offset_ms: f64,
    /// この曲の補正（記録から）
    song_offset_ms: f64,
    drum_sounds: bool,
    /// 自動で叩くレーン、判定の幅、ゲージの決まりなど
    rules: Rules,
    /// MIDI のポートごとの名前と割り当て（[`MidiIn::ports`] と同じ並び）
    inputs: Vec<(String, MidiProfile)>,
}

impl LoadSettings {
    /// 曲を読む（時間がかかる）。`practice` があれば区間の練習
    fn load(self, path: &std::path::Path, practice: Option<PracticeOptions>) -> Result<Play> {
        let started = Instant::now();
        let mut p = match practice {
            Some(o) => {
                Play::load_practice(path, self.input_offset_ms, self.drum_sounds, &self.rules, o)?
            }
            None => Play::load(path, self.input_offset_ms, self.drum_sounds, &self.rules)?,
        };
        p.set_inputs(self.inputs);
        p.song_offset_ms = self.song_offset_ms;
        // 「叩いても音が出ない」と言われたとき、ログで分かるように
        log::info!(
            "loaded in {:.0}ms (hit sounds {})",
            started.elapsed().as_secs_f64() * 1000.0,
            if self.drum_sounds { "on" } else { "off" }
        );
        Ok(p)
    }
}

/// 補正の行に出す、この曲の補正とおすすめ（簡易設定・一時停止・設定の画面を開いたときに記録から出す）
struct SongTiming {
    /// この曲の譜面（難易度すべて）。曲を選んでいなければ空
    charts: Vec<PathBuf>,
    /// この曲の補正（ミリ秒）
    offset_ms: f64,
    advice: engine::lag::Advice,
    /// この曲で音源を切り替えるキット（`kit_for` の機種の）
    kit: Option<u16>,
    /// `kit` を読んだときにつないでいた機種（変わったら読み直す）
    kit_for: Option<&'static str>,
}

impl SongTiming {
    fn info(&self) -> config_view::TimingInfo {
        config_view::TimingInfo {
            song_ms: (!self.charts.is_empty()).then(|| self.offset_ms.round() as i64),
            advice: self.advice,
        }
    }
}

/// いまの画面
enum Screen {
    /// タイトル（動きは App の `title` に持つ。カーソルを覚えておくため）
    Title,
    /// 設定。`true` なら出たら選曲へ（F1 で開いたとき）、でなければタイトルへ
    Config(Box<ConfigView>, bool),
    /// 終わる前の画面
    End(Ending),
    /// 選曲（練習メニューは App の `menu`）
    Select,
    /// 曲を読み込んでいる
    Loading(Box<Loading>),
    /// 遊んでいる（練習中も）。NX の演奏画面の動きと一緒に持つ
    Play(Box<Play>, Box<PlayView>),
    /// 結果。NX の結果の画面の動きと一緒に持つ
    Result(Box<Outcome>, Box<ResultView>),
    /// 記録したプレイのリプレイ
    Replay(Box<ReplayRun>),
    /// 基礎練習の画面（タイトルの Drills から）
    Drills(Box<drill_menu::DrillMenu>),
    /// 上達の記録
    Records(Box<RecordsView>),
    /// 開発者メニュー。`true` なら設定へ戻ったあと、出たら選曲へ
    Dev(Box<dev_view::DevView>, bool),
    /// 遅れを合わせる画面。`true` なら設定へ戻ったあと、出たら選曲へ
    Sync(Box<sync_view::SyncView>, bool),
    /// 初めての案内と、開いた所
    Welcome(Box<WelcomeView>, GuideFrom),
}

/// 初めての案内を開いた所
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GuideFrom {
    /// 初めて起動したとき（終えたらタイトルへ）
    Start,
    /// 設定の「全般」（終えたらそこへ戻る。`true` なら、設定を出たら選曲へ）
    Config(bool),
}

/// パッドでは 2 回叩いて確かめてから動く操作（`pad_guard`）。キーボードの近道はすぐ動く
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Guarded {
    /// 結果の画面のもう一度（SD。キーボードは R）
    Retry,
    /// 結果の画面から練習メニューへ（RD。キーボードは P）
    Practice,
    /// 結果の画面から今のプレイのリプレイ（HH。キーボードは V）
    Replay,
    /// 結果の画面の補正のおすすめ（1 ページ目の FT。キーボードは O）
    Advice,
    /// 結果の画面で、拾ったチョークを確かめる画面を開く・書き足したものを元に戻す（2 ページ目の HH。
    /// キーボードは C）。開くのは確かめを出さずに 2 回目で開く
    Chokes,
    /// 拾ったチョークを確かめる画面で、譜面に書き足す（CY。キーボードは C）
    WriteChokes,
    /// 基礎練習の画面のやり方（HH。キーボードは Tab）
    DrillWay,
    /// 基礎練習の画面の手順（RD。キーボードは H）
    DrillLead,
    /// リプレイで見ている所を区間練習（RD。キーボードは P）
    ReplayPractice,
    /// 選曲のランキングの記録（セッションの番号）を消す（キーボードとマウスだけ）
    DeletePlay(i64),
}

impl Guarded {
    /// 1 回目を叩いたときに出す名前（「続けて SD を叩くと『もう一度』」）
    fn label(self) -> &'static str {
        match self {
            Guarded::Retry => t("Play Again", "もう一度"),
            Guarded::Practice | Guarded::ReplayPractice => t("Practice a Section", "区間練習"),
            Guarded::Replay => t("Replay", "リプレイ"),
            Guarded::Advice => t("Offset", "補正"),
            Guarded::Chokes => t("Chokes", "チョーク"),
            Guarded::WriteChokes => t("Write to Chart", "譜面に書く"),
            Guarded::DrillWay => t("Mode", "やり方"),
            Guarded::DrillLead => t("Lead Hand", "手順"),
            Guarded::DeletePlay(_) => t("Delete Record", "記録を消す"),
        }
    }
}

/// 開いている確かめ。開いた画面から離れたら閉じる
struct Confirm {
    action: Guarded,
    screen: std::mem::Discriminant<Screen>,
    question: String,
    /// 問いの下に小さく出す説明（無ければ空）
    note: String,
}

struct App {
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    midi: Option<MidiIn>,
    screen: Screen,
    /// 初めての案内の途中でほかの画面（遅れを合わせる、引き継ぎ）を開いているあいだの、案内
    guide: Option<(Box<WelcomeView>, GuideFrom)>,
    /// 前回エラーで終わっていて、知らせるかをまだ聞いていない（タイトルに板を出して聞く）
    crash: Option<(crash::Crash, crash::CrashView)>,
    songs: SongList,
    config: Config,
    /// プレイの記録
    history: History,
    /// 起動の引数で渡された譜面（ウィンドウができてから始める）
    pending: Option<PathBuf>,
    message: Option<String>,
    /// 選曲や結果の画面で、電子ドラムで操作するための入力（MIDI のポートごと）
    menu_inputs: Vec<Normalizer>,
    /// キーボードの割り当て（設定から作る）
    keys: Vec<(KeyCode, DrumLane)>,
    /// ハイハットのペダルを踏んでいるか（MIDI のポートごと。演奏の画面で左ペダルの絵を沈めたままにする）
    pedals: Vec<PedalHold>,
    /// 押しているキー（LP のキーを押している間は、左ペダルの絵を沈めたままにする）
    held_keys: HashSet<KeyCode>,
    /// 遊んでいる間は画面を消さないよう OS に頼む（MIDI は OS の「触った」に数えられないため）
    awake: awake::Awake,
    /// 起動したときに取ったバックアップ（設定の「バックアップから戻す」の一覧。設定を開くたびに読み直す）
    backups: Vec<backup::Item>,
    /// 終えたあとで起動し直す（記録と設定を戻すとき）
    relaunch: bool,
    /// 前のバージョンに戻す係（設定の「前のバージョンに戻す」を開いたときに一覧を読む）
    rollback: rollback::Rollback,
    /// 届いた MIDI の見張り（設定の画面に出す最後の打撃と、ログ）
    monitor: MidiMonitor,
    /// MIDI の機器がつながったか外れたかを最後に調べた時刻
    ports_checked: Instant,
    /// MIDI の機器がつながったか外れたかを調べる係
    port_watch: midi::PortWatch,
    /// 起動してから叩いたことのある機器の名前
    played_ports: HashSet<String>,
    /// 演奏中に外れた、叩いていた機器の名前（つなぎ直すのを待っている）
    lost_ports: Vec<String>,
    /// つなぎ直した機器を開けなかったので、もう一度開いてみる残りの回数
    reopen_tries: u32,
    /// 演奏中に外れた音源をつなぎ直したら、パッドの音を消す用意をやり直す
    pads_again: bool,
    /// 選曲の画面で最後に HH を叩いた時刻（2 回で難易度を変える）
    last_hh_us: Option<i64>,
    /// 簡易設定を開いたときに数えた、選んでいる曲の特殊な音
    song_kinds: Vec<sound_kinds::KindCount>,
    /// 選んでいる曲の特殊な音の扱いが、全部の曲の設定と違えば（この曲だけの扱いか、譜面の追加レーン）その扱い
    song_places: Option<sound_kinds::KindPlaces>,
    /// 選んでいる曲に自分の扱いが無いときの扱い（全部の曲の設定と譜面の追加レーン）
    song_base: Option<sound_kinds::KindPlaces>,
    /// 簡易設定を開いたとき選んでいた譜面が決めている追加レーン（`#EXLANE1`・`#EXLANE2`）
    song_lanes: Option<dtx::ExtraLanes>,
    /// 前のフレームで、拾ったチョークを確かめる画面を開いていた（閉じずに画面が変わったら試聴の音を止める）
    reviewing_chokes: bool,
    /// 選んでいる曲を、特殊な音の扱いを聞かずに始める曲にしている
    song_quiet: bool,
    /// 選んでいる曲のドラムの音のバランスを、この曲だけ変えている（簡易設定の行）
    song_mixed: bool,
    /// ドラムの音のバランスの画面（簡易設定か設定の画面の上に重ねる）
    mixer: Option<Box<mixer_view::MixerView>>,
    /// 読むための板（アップデートの変更点。タイトルか設定の画面の上に重ねる）
    reader: Option<Box<Reader>>,
    /// 最後に LC を叩いた時刻（間違えて始めた曲から 2 回で戻る）
    last_lc_us: Option<i64>,
    /// 場面（画面と、重ねている練習メニュー・板）が変わった直後は、パッドと Esc を少しのあいだ受け付けない
    gate: InputGate<std::mem::Discriminant<Screen>>,
    /// メニューの画面に届いた打撃（触れただけの弱い決定や、振動で一緒に鳴った隣のパッドを除く）
    menu_pads: MenuPads,
    /// 1 打では戻しにくい操作（結果のもう一度など）は、同じパッドを続けて 2 回叩いてから確かめる
    guard: PadGuard<Guarded>,
    /// 開いている確かめ（「もう一度遊びますか？」。CY ではい、LC でいいえ）
    confirm: Option<Confirm>,
    gfx: Gfx,
    /// 選曲画面の動き
    view: SelectView,
    /// 画面の効果音
    sfx: Sfx,
    /// タイトル画面の動き
    title: TitleView,
    /// 終わる（次のイベントでループを抜ける）
    quit: bool,
    /// 曲ごとの音源のキット（V51）
    kits: module_kits::Kits,
    /// 簡易設定で V51 のキットを選んで、V51 を切り替えている（簡易設定を閉じたら前のキットに戻す）
    auditioning: bool,
    /// 譜面の音で鳴らすパッドの用意を音源に頼んだ。答えを待っている
    pad_wait: Option<PadWait>,
    /// 最後に頼んだ番号
    pad_ticket: u64,
    /// 音源のパッドの音を消すことがある演奏をしている（終わったら戻す）
    pads_live: bool,
    /// キットを選ぶあいだに流す、曲の見せ場
    kit_demo: kit_demo::KitDemo,
    /// 選曲で選んでいる譜面と、その曲に決めた V51 のキット（譜面が変わったら読み直す）
    select_kit: (Option<(Option<PathBuf>, &'static str)>, Option<u16>),
    /// 起動できなかったわけ（ループを抜けてから知らせる）
    startup_error: Option<anyhow::Error>,
    /// 画面の切り替えのシャッター（NX v2.0 `GitaDoraTransition`）
    shutter: Shutter,
    /// シャッターを閉じ終えたら移る先（閉じているあいだは操作を受け付けない）
    after_close: Option<AfterClose>,
    /// 始めた今日のメニュー（その日のうちは中身を変えない）
    today: Option<today::Progress>,
    /// 今日のメニューの曲（日ごとに 1 回だけ記録から選ぶ）
    today_song: Option<(chrono::NaiveDate, Option<today::SongPick>)>,
    /// 選曲画面に重ねる、練習メニュー
    menu: Option<Box<PracticeMenu>>,
    /// 練習メニューに出した曲と苦手な所（練習から戻ったとき、同じ並びで出す）
    menu_spots: Option<(PathBuf, Vec<Spot>)>,
    /// 練習メニューで選んでいる所の音と、その具合（メニューに出す）
    section_audio: SectionAudio,
    menu_sound: Option<practice_menu::Sound>,
    /// 選曲の簡易設定か、演奏中の一時停止の板（設定の画面と同じ行）
    quick: Option<Box<ConfigView>>,
    /// 選曲の左上の、選んでいる譜面のスコアのランキング（リプレイの入口）
    ranking: Ranking,
    /// 補正の行に出す、この曲の補正とおすすめ
    timing: Option<SongTiming>,
    /// マウスホイールの、まだ 1 行に満たない分
    wheel: f32,
    /// 最後に押した ◀▶ と、その場所（[`Self::press_here`]）
    stepping: Option<(egui::Pos2, Press)>,
    /// 演奏中に設定と入力の情報を出す（I で切り替え）
    show_play_info: bool,
    /// 演奏中の短い知らせ（消す時刻）
    toast: Option<(String, Instant)>,
    /// ドロップされた zip や曲のフォルダを、曲のフォルダへ写す係
    adder: song_adder::Adder,
    /// 続けてドロップされた分の結果（全部終わったら 1 つの知らせにまとめ、曲を探し直す）
    added: Vec<song_adder::Outcome>,
    /// 探し直したあと選曲で移る、追加した曲（譜面か曲のフォルダ）
    jump_to: Option<PathBuf>,
    /// 追加したあとの探し直しを頼んだ（探し終えたら `reveal_ready`）
    rescanning_for_add: bool,
    /// 追加したあとの探し直しが終わった。選曲（かタイトル）にいれば `jump_to` へ移る
    reveal_ready: bool,
    /// ウィンドウに重ねているファイル（ドロップする前。重ねているあいだ画面に案内を出す）
    drop_hover: Vec<PathBuf>,
    /// 音符をすべて自動で叩く（開発用。`DTXMANIAST_AUTOPLAY=1`。設定の自動演奏より優先）
    autoplay: bool,
    /// キーボードで叩いた音に強さを付ける（開発用。`DTXMANIAST_KEY_VELOCITY=1`。Shift を押していれば強く）。
    /// 電子ドラムの無い所で、アクセントと強さの表示を確かめるため
    key_velocity: bool,
    /// 新しい版を確かめ、頼まれたら落とし、終えるときか再起動で入れ替える
    updater: update::Updater,
    /// 更新して起動し直したときの、前の版（分からなければ空）。タイトルから、そのあとの変更点を読める
    updated_from: String,
    /// 変更点を見せた新しい版（落とし終えたあとの再起動では、もう見せない）
    news_seen: Option<String>,
    /// 「再起動して入れ替える」を選んだ（入れ替える版と時刻）。「更新しています」を出してから閉じる
    applying: Option<(String, Instant)>,
    /// 更新の印の回る輪の起点
    update_since: Instant,
    /// FPS と遅延の表示（設定か F9）
    perf: perf::PerfView,
    /// 押している Alt などのキー（Alt+Enter で全画面）
    modifiers: winit::keyboard::ModifiersState,
    /// 窓に当てた画面の出し方・垂直同期・出すモニター・ウィンドウの大きさ（変わったら当て直す）
    applied_window: Option<WindowWant>,
    /// ウィンドウのときの位置と大きさ（全画面やボーダーレスから戻るときに使う）
    window_placement: Option<window_mode::Placement>,
    /// ボーダーレスの窓をモニターに合わせ直す（DPI の違うモニターへ移ると、winit が窓の大きさを変えるので）
    refit_window: bool,
    /// つながっているモニター（設定の画面の「出すモニター」の選択肢。設定の画面にいるあいだ時々調べ直す）
    monitor_list: Vec<window_mode::MonitorInfo>,
    monitors_checked: Instant,
    /// 窓がキーボードを受けている（ほかの窓を見ているあいだ描く回数を下げるか決める）
    focused: bool,
    /// フレームレートに上限があるとき、次に描く時刻
    next_frame: Instant,
    /// 他の DTXMania からの引き継ぎ（見つけたもの、読んだ設定）
    import: takeover::Import,
    /// 機種の表のとおりか叩いて確かめているところ（終わったあとも、結果を送るまで持っておく）
    model_check: Option<model_check::Check>,
    /// 設定の「バージョン」を続けて決定した回数（7 回で開発者モード）
    dev_taps: dev_report::Taps,
    /// Discord に遊んでいる曲を出す（設定で ON のときだけ）
    discord: discord::Discord,
    /// 最後に Discord に出すことを調べた時刻
    discord_at: Instant,
}

/// 窓に当てる設定
#[derive(Debug, Clone, PartialEq)]
struct WindowWant {
    mode: DisplayMode,
    vsync: Vsync,
    monitor: Option<MonitorPick>,
    /// ウィンドウの大きさ（前回のままなら `None`）
    size: Option<(u32, u32)>,
}

impl WindowWant {
    fn of(config: &Config) -> Self {
        let v = &config.settings;
        Self {
            mode: v.display_mode(),
            vsync: v.vsync(),
            monitor: config.monitor.clone(),
            size: v.window_size(),
        }
    }
}

/// ほかの窓を見ているあいだ（下げる設定のとき）の、1 秒に描く回数
const BACKGROUND_FPS: u32 = 30;

/// 1 フレームの間（上限が無ければ `None`）。設定の上限 `limit` と、ほかの窓を見ているあいだ下げるとき
/// （`background`。演奏と練習の最中は呼ぶ側で false にする）の低い方
fn frame_interval(limit: Option<u32>, background: bool) -> Option<Duration> {
    let fps = match (limit, background) {
        (Some(f), true) => Some(f.min(BACKGROUND_FPS)),
        (None, true) => Some(BACKGROUND_FPS),
        (f, false) => f,
    };
    fps.map(|f| Duration::from_secs_f64(1.0 / f64::from(f.max(1))))
}

/// 演奏の画面が数えたスコアを、記録に残す形にする
fn play_score(f: &play_view::Finish, cleared: bool) -> records::PlayScore {
    records::PlayScore {
        score: f.score,
        rate: f.rate,
        progress: f.progress.clone(),
        cleared,
    }
}

/// 読み込みの画面を出しておく一番短い時間
const MIN_LOADING: Duration = Duration::from_millis(1500);

/// 演奏中の知らせを出しておく時間
const TOAST_FOR: Duration = Duration::from_millis(1500);
/// 音の出力の知らせを出す長さ（読む文が長いので長め）
const OUTPUT_TOAST_FOR: Duration = Duration::from_secs(5);
/// 曲を追加した（できなかった）知らせを出しておく時間
const ADD_TOAST_FOR: Duration = Duration::from_secs(5);
/// 譜面の音を切っているときに、演奏の始めに知らせを出しておく時間
const HIT_SOUND_NOTICE_FOR: Duration = Duration::from_secs(4);

/// 曲の音が見つからないときに、演奏の始めに知らせを出しておく時間
const LOST_BGM_NOTICE_FOR: Duration = Duration::from_secs(6);

/// 遊んでいるあいだ、マウスをこれだけ（秒）動かさなければ矢印を隠す
const POINTER_HIDE_S: f32 = 2.0;
/// ホイールを勢いよく回しても、1 回の描画のあいだに送る行の数
const WHEEL_STEPS_MAX: usize = 10;
/// 続けて押したあいだにこれだけ（NX の座標）動いても、マウスは止まっていると見なす
const STILL: f32 = 4.0;

/// 演奏中に譜面の音（叩いた音）を切り替えるキー。キーボードで叩くキー（A〜L、Q、Z）から離しておく
/// （前の M は J・K のすぐ下で、叩くつもりで押すと気づかないうちに切れてしまう）
const HIT_SOUND_KEY: KeyCode = KeyCode::F2;
/// [`HIT_SOUND_KEY`] の表示の名前
const HIT_SOUND_KEY_NAME: &str = "F2";

/// FPS と遅延の表示を切り替えるキー（どの画面でも。出さない → 小さく → 詳しく）
const MONITOR_KEY: KeyCode = KeyCode::F9;

/// 譜面の音で鳴らすパッドの、音源への頼み（[`App::prepare_pads`]）
struct PadWait {
    /// 頼みの番号（前の曲の答えと取り違えない）
    ticket: u64,
    /// 音源の MIDI 入力の割り当て
    targets: BTreeMap<u8, engine::input::Target>,
    /// 頼んだ時刻
    asked: Instant,
    /// 届いた答え（演奏の画面で予定を立てるまで置いておく）
    units: Option<pad_mute::Units>,
    /// 遅れていることをログに書いた
    late_logged: bool,
}

/// 音源のパッドの用意がこれより遅れたらログに書く
const PAD_LATE: Duration = Duration::from_secs(5);

/// シャッターを閉じ終えたら移る先
enum AfterClose {
    Select,
    Title,
    /// 設定。`true` なら出たら選曲へ
    Config(bool),
    /// 練習か基礎練習をやめた（一時停止の板の「練習をやめる」「やめて結果へ」か、セットの合間の「やめる」）。
    /// 結果の画面へ（数はやめた時刻の曲の時刻 `at_ms` までで）
    Result {
        at_ms: f64,
    },
    /// 結果の画面や一時停止の板から練習メニューへ（選曲画面に開く）。今の決めごとと、終えた練習
    Setup(PathBuf, Option<PracticeOptions>, Option<Finished>),
    /// 結果の画面かプレイの一覧から、記録したプレイ（セッションの番号）のリプレイへ
    Replay(i64),
    /// リプレイを閉じて、来た画面へ
    LeaveReplay,
    /// 基礎練習の画面へ
    Drills,
    /// 基礎練習の画面の、今日のメニューの列へ
    TodayMenu,
    /// 基礎練習を始める
    Drill(engine::drill::Run),
    /// 区間の練習を始める（今日のメニューの曲）
    Practice(PathBuf, PracticeOptions),
    /// 上達の記録へ。どこから開いたかと、選んでおく譜面
    Records(Option<PathBuf>),
    /// 開発者メニューへ。`true` なら設定を選曲から開いていた
    Dev(bool),
    /// 設定の「全般」の、この項目の行へ戻る（開発者メニュー、初めての案内から。`true` なら、設定を出たら選曲へ）
    AppRow(bool, ItemId),
    /// 遅れを合わせる画面へ。`true` なら設定を選曲から開いていた
    Sync(bool),
    /// 遅れを合わせる画面から設定の「タイミング」へ戻る（案内から開いていれば案内へ）。`Some` なら、その補正にする
    SyncBack(bool, Option<engine::tap::Offsets>),
    /// 初めての案内を開く
    Guide(GuideFrom),
    /// 案内の途中で開いた画面から、案内へ戻る
    GuideBack,
    /// 案内の途中で、他の DTXMania から引き継ぐ画面を開く
    GuideImport,
    /// 選曲から、他の DTXMania から引き継ぐ画面を開く（戻ると選曲）
    Import,
}

/// Discord に出すことを調べる間（変わっていなければ送らない）
const DISCORD_EVERY: Duration = Duration::from_millis(500);

/// 選曲のランキングに読む記録の数
const RANKING_LIMIT: usize = 50;
/// 選曲で曲を止めてからランキングを読むまでの待ち（速く送っているあいだは記録を読まない）
const RANKING_WAIT: Duration = Duration::from_millis(150);

/// シャッターを開き始めるまでの待ち（v2 はフレームで数える。60 で割った時間にする）。
/// 選曲は 20 フレーム、設定は 2 フレーム、設定から出てタイトルへは 150 ミリ秒
const SELECT_OPEN_DELAY: Duration = Duration::from_millis(333);
const CONFIG_OPEN_DELAY: Duration = Duration::from_millis(33);
const CONFIG_LEAVE_OPEN_DELAY: Duration = Duration::from_millis(150);
/// 読み込みを Esc でやめてから閉じ始めるまで（v2：10 フレーム）
const LOADING_CANCEL_CLOSE_DELAY: Duration = Duration::from_millis(167);

/// 音源 `model` の MIDI 入力の割り当て（レーンごとのノート番号）。その音源の入力を開いていなければ空。
/// キットを選ぶときに流す曲の見せ場で、レーンを鳴らすパッドを選ぶのに使う（[`kit_demo::pads`]）
fn module_lane_notes(
    ports: &[midi::PortInfo],
    inputs: &[Normalizer],
    model: Option<drum_module::vseries::Model>,
) -> BTreeMap<DrumLane, Vec<u8>> {
    let Some(model) = model else {
        return BTreeMap::new();
    };
    ports
        .iter()
        .zip(inputs)
        .find(|(p, _)| p.open && module_link::port_model(&p.name) == Some(model))
        .map(|(_, n)| n.profile().lane_notes())
        .unwrap_or_default()
}

/// MIDI の機器を開く（使わない設定にした機器は開かない）
fn open_midi(config: &Config) -> Option<MidiIn> {
    MidiIn::open(|ports| inputs::ports_to_open(config, ports))
        .map_err(|e| log::warn!("MIDI is off: {e:#}"))
        .ok()
}

/// 「再起動して入れ替える」を選んでから閉じるまで、「更新しています」を出しておく時間
const APPLY_SHOW: Duration = Duration::from_millis(1500);

/// MIDI の機器がつながったか外れたかを調べる間（と、演奏しているとき。外れたら早く止める）
const PORT_CHECK_EVERY: Duration = Duration::from_secs(2);
const PLAY_PORT_CHECK_EVERY: Duration = Duration::from_secs(1);
/// つなぎ直した機器を開けなかったときに、もう一度開いてみる回数
const REOPEN_TRIES: u32 = 5;
/// 機器がつながったと知らせる時間
const PORT_TOAST_FOR: Duration = Duration::from_secs(3);

/// 知らせに出す機器の名前（「V51」「V51、FGDP-30」）
fn port_names(ports: &[String]) -> Option<String> {
    let names: Vec<&str> = ports.iter().map(|p| midi::base_name(p)).collect();
    (!names.is_empty()).then(|| names.join(t(", ", "、")))
}
/// 初めての案内を終えたとき・戻ったときの知らせを出しておく時間（シャッターが開くまでを含む）
const GUIDE_TOAST_FOR: Duration = Duration::from_secs(6);
/// 前回のエラーの板に答えたあとの知らせを出しておく時間
const CRASH_TOAST_FOR: Duration = Duration::from_secs(6);
/// 今日のメニューの曲を選ぶのに見る、最近遊んだ曲の数
const TODAY_SONG_CANDIDATES: usize = 4;

/// 設定の画面にいるあいだ、モニターがつながったか外れたかを調べる間
const MONITOR_CHECK_EVERY: Duration = Duration::from_secs(2);

/// 届いた MIDI の最初のノートオン（ポートとノート番号）
fn first_note(received: &[(midi::RawMidi, Vec<MidiMessage>)]) -> Option<(usize, u8)> {
    received.iter().find_map(|(raw, msgs)| {
        msgs.iter().find_map(|m| match *m {
            MidiMessage::NoteOn { note, .. } => Some((raw.port, note)),
            _ => None,
        })
    })
}

/// 曲を探し直す（曲のフォルダと、出すことにしていれば最初から入っている曲）
fn rescan_songs(songs: &mut SongList, config: &Config) {
    let (dirs, demo) = config.song_sources();
    songs.rescan(dirs, demo);
}

/// 設定の音量（全体と、ミキサーの系統ごと）を出力に渡す。鳴っている音にもすぐ効く
fn apply_volumes(config: &Config) {
    audio::set_master_volume(config.master_volume());
    for (bus, key) in audio::Bus::ALL.into_iter().zip(settings::VOLUMES) {
        audio::set_bus_volume(bus, config.settings.number(key) as u8);
    }
    touch::set(
        config.settings.hit_dynamics(),
        config.settings.dynamics_by_touch(),
    );
    song_level::set_previews(config.settings.flag(settings::EVEN_SONGS));
}

/// 2 回叩きと見なす間（上流と同じ 0.5 秒）
const DOUBLE_HIT_US: i64 = 500_000;

impl App {
    fn new(arg: Option<PathBuf>) -> Self {
        // 前回、記録の置き場所を変えるよう選んでいたら、記録を開く前に移す
        let moved = app_dirs::apply_move();
        // 前回、記録と設定を戻すよう選んでいたら、設定を読む前に戻す
        let restored = backup::apply_pending();
        let mut config = Config::load();
        i18n::set_lang(config.lang());
        if config.take_over_nx() {
            config.save();
        }
        // ゲームパッドを見始める（MIDI の機器と並べて開く）
        gamepad::start();
        let midi = open_midi(&config);
        // 最初の音（タイトルの音）から設定の音量で鳴らす
        apply_volumes(&config);
        touch::seed(&config.usual_velocities());
        let mut pending = None;
        // 引数がフォルダなら曲のフォルダに足し、譜面ならすぐ遊ぶ
        if let Some(p) = arg {
            if p.is_dir() {
                if config.add_song_dir(p) {
                    config.save();
                }
            } else {
                pending = Some(p);
            }
        }
        config.settle_demo_song();
        let mut songs = SongList::new(
            config.level,
            SortKind::from_key(&config.select_sort).unwrap_or_default(),
            Some(PathBuf::from(&config.select_chart)).filter(|p| !p.as_os_str().is_empty()),
        );
        rescan_songs(&mut songs, &config);
        let egui_ctx = egui::Context::default();
        let gfx = Gfx::new(&egui_ctx);
        // 画面の音を開く前に、出口の出し方を決めておく
        output::set_output(output_want(&config));
        let mut sfx = Sfx::new();
        sfx.load();
        let ports = midi.as_ref().map_or(&[][..], |m| m.ports.as_slice());
        let menu_inputs = inputs::normalizers(&config, ports);
        let keys = inputs::keyboard_map(&config);
        // 記録を開く（アップデートなら形を書き換える）前に、記録と設定のバックアップを取る
        backup::on_start();
        let history = History::open();
        songs.set_stats(history.chart_stats());
        let updater = update::Updater::start(
            config.update_mode(),
            config.settings.flag(settings::SMALL_UPDATES),
        );
        let mut title = TitleView::new();
        // 前と違う版で起動したら（更新したら）、タイトルで知らせ、変更点の行を出す
        let mut updated_from = String::new();
        if let Some(previous) = config.remember_version(version::CURRENT) {
            config.save_unless_broken();
            updated_from.clone_from(&previous);
            if !whats_new::since(&previous, version::CURRENT).is_empty() {
                title.set_news(true);
            }
            title.set_updated(version::CURRENT, previous);
        }
        // 前回エラーで終わっていたら、タイトルで知らせるかを聞く
        let crash = if config.settings.flag(settings::CRASH_ASK) {
            crash::last().map(|c| (c, crash::CrashView::default()))
        } else {
            crash::forget_last();
            None
        };
        // 初めて起動したら、案内から（譜面を開いて起動したときは、先にその曲を。案内は次の起動で出す）
        let screen = if config.welcome && pending.is_none() {
            Screen::Welcome(Box::new(WelcomeView::new(false)), GuideFrom::Start)
        } else {
            Screen::Title
        };
        Self {
            window: None,
            gpu: None,
            egui_ctx,
            egui_state: None,
            midi,
            screen,
            guide: None,
            crash,
            songs,
            config,
            history,
            pending,
            // 記録を移したり戻したりして起動し直したら、タイトルで知らせる
            message: startup_message(moved, restored.is_some()),
            menu_inputs,
            keys,
            pedals: Vec::new(),
            held_keys: HashSet::new(),
            awake: awake::Awake::new(),
            backups: Vec::new(),
            relaunch: false,
            rollback: rollback::Rollback::new(),
            monitor: MidiMonitor::default(),
            ports_checked: Instant::now(),
            port_watch: midi::PortWatch::start(),
            played_ports: HashSet::new(),
            lost_ports: Vec::new(),
            reopen_tries: 0,
            pads_again: false,
            last_hh_us: None,
            song_kinds: Vec::new(),
            song_places: None,
            song_base: None,
            song_lanes: None,
            reviewing_chokes: false,
            song_quiet: false,
            song_mixed: false,
            mixer: None,
            reader: None,
            last_lc_us: None,
            gate: InputGate::new(Instant::now()),
            menu_pads: MenuPads::default(),
            guard: PadGuard::default(),
            confirm: None,
            gfx,
            view: SelectView::new(),
            sfx,
            title,
            quit: false,
            kits: module_kits::Kits::start(),
            auditioning: false,
            pad_wait: None,
            pad_ticket: 0,
            pads_live: false,
            kit_demo: kit_demo::KitDemo::default(),
            select_kit: (None, None),
            startup_error: None,
            shutter: Shutter::new(),
            after_close: None,
            today: None,
            today_song: None,
            menu: None,
            menu_spots: None,
            section_audio: SectionAudio::default(),
            menu_sound: None,
            quick: None,
            ranking: Ranking::default(),
            timing: None,
            wheel: 0.0,
            stepping: None,
            show_play_info: false,
            toast: None,
            adder: song_adder::Adder::default(),
            added: Vec::new(),
            jump_to: None,
            rescanning_for_add: false,
            reveal_ready: false,
            drop_hover: Vec::new(),
            autoplay: std::env::var_os("DTXMANIAST_AUTOPLAY").is_some_and(|v| v == "1"),
            key_velocity: std::env::var_os("DTXMANIAST_KEY_VELOCITY").is_some_and(|v| v == "1"),
            updater,
            updated_from,
            news_seen: None,
            applying: None,
            update_since: Instant::now(),
            perf: perf::PerfView::default(),
            modifiers: winit::keyboard::ModifiersState::empty(),
            applied_window: None,
            window_placement: None,
            refit_window: false,
            monitor_list: Vec::new(),
            monitors_checked: Instant::now(),
            focused: true,
            next_frame: Instant::now(),
            import: takeover::Import::start(),
            model_check: None,
            dev_taps: dev_report::Taps::default(),
            discord: discord::Discord::new(),
            discord_at: Instant::now(),
        }
    }

    /// FPS と遅延の表示を次の大きさにし、設定に残す（F9）
    fn cycle_monitor(&mut self) {
        let next = perf::Mode::from_index(self.config.settings.choice(settings::MONITOR)).next();
        self.config
            .settings
            .set_raw(settings::MONITOR, next.index() as i64);
        self.config.save();
        self.perf.set_mode(next);
        log::info!("monitor: {next:?}");
    }

    /// FPS と遅延の表示へ、今の音の出力の遅れと、演奏で叩いた時刻を渡す
    fn feed_perf(&mut self) {
        let (output, hits) = match &mut self.screen {
            Screen::Play(play, _) => (
                play.audio.as_ref().and_then(audio::AudioOut::latency),
                play.take_hit_timings(),
            ),
            _ => (self.sfx.latency(), Vec::new()),
        };
        self.perf.feed(output, hits);
    }

    /// 画面の出し方・垂直同期・出すモニター・ウィンドウの大きさを設定に合わせる（設定の画面で変えたときも、ここで当てる）
    fn apply_window_settings(&mut self) {
        let want = WindowWant::of(&self.config);
        if self.applied_window.as_ref() == Some(&want) && !self.refit_window {
            return;
        }
        if let Some(w) = &self.window {
            let target = window_mode::target(w, want.monitor.as_ref());
            match &self.applied_window {
                // 出し方は同じで、モニターが変わったか、DPI が変わって合わせ直す
                Some(a) if a.mode == want.mode => {
                    if a.monitor != want.monitor || self.refit_window {
                        window_mode::move_to(w, want.mode, target.as_ref());
                    }
                }
                applied => window_mode::apply(
                    w,
                    applied.as_ref().map(|a| a.mode),
                    want.mode,
                    &mut self.window_placement,
                    target.as_ref(),
                ),
            }
            // ウィンドウの大きさを選んだ。ウィンドウならその場で、ほかはウィンドウに戻ったときに
            let resized = self
                .applied_window
                .as_ref()
                .is_some_and(|a| a.size != want.size);
            if let (true, Some(size)) = (resized, want.size) {
                if want.mode == DisplayMode::Window {
                    window_mode::resize(w, size);
                } else if let Some(p) = &mut self.window_placement {
                    (p.w, p.h, p.maximized) = (size.0, size.1, false);
                }
            }
        }
        self.refit_window = false;
        if let Some(gpu) = &mut self.gpu {
            gpu.set_vsync(want.vsync);
        }
        let mode = want.mode;
        self.applied_window = Some(want);
        if self.config.remember_full_mode(mode) {
            self.config.save();
        }
    }

    /// ウィンドウの位置と大きさを、次に起動したときのために残す（終わるとき）
    fn remember_window(&mut self) {
        let Some(w) = &self.window else {
            return;
        };
        let now = if self.config.settings.display_mode() == DisplayMode::Window {
            window_mode::Placement::of(w)
        } else {
            self.window_placement
        };
        if let Some(p) = now
            && self.config.window != Some(p)
        {
            self.config.window = Some(p);
            self.config.save();
        }
    }

    /// 今の 1 フレームの間（上限が無ければ `None`）
    fn frame_interval(&self) -> Option<Duration> {
        let v = &self.config.settings;
        let playing = matches!(
            self.screen,
            Screen::Play(..) | Screen::Loading(..) | Screen::Replay(_)
        );
        frame_interval(
            v.fps_limit(),
            !self.focused && !playing && v.background_low(),
        )
    }

    /// 描き終えた。上限があれば次に描く時刻を決め、無ければすぐ次を頼む
    fn after_frame(&mut self) {
        match self.frame_interval() {
            None => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            Some(iv) => {
                let now = Instant::now();
                let next = self.next_frame + iv;
                // 遅れたら追いつこうとせず、今から数え直す
                self.next_frame = if next > now { next } else { now };
            }
        }
    }

    /// つながっているモニターを調べ直す（設定の画面の選択肢。`now` でなければ間をあける）
    fn refresh_monitors(&mut self, now: bool) {
        if !now && self.monitors_checked.elapsed() < MONITOR_CHECK_EVERY {
            return;
        }
        self.monitors_checked = Instant::now();
        // 音を出す機器も（設定の画面の選択肢。別のスレッドで調べる）
        output::refresh_devices();
        if let Some(w) = &self.window {
            self.monitor_list = window_mode::monitors(w);
        }
    }

    /// Alt+Enter と F11：ウィンドウと、最後に使った全画面の出し方（全画面かボーダーレス）を行き来して、
    /// 設定にも残す（上流と同じく次に開いたときもそのまま）
    fn toggle_fullscreen(&mut self) {
        let next = match self.config.settings.display_mode() {
            DisplayMode::Window => self.config.full_mode(),
            _ => DisplayMode::Window,
        };
        self.config.settings.set_display_mode(next);
        self.config.save();
        self.apply_window_settings();
    }

    /// F12：次に描く画面を「ピクチャ」に残す（上流の Capture キー）
    fn request_screenshot(&mut self) {
        let (Some(gpu), Some(path)) = (&mut self.gpu, capture::screenshot_path()) else {
            return;
        };
        gpu.capture = Some(path);
    }

    /// 記録を更新した結果の画面を、譜面の隣に残す（上流の AutoSaveResult）
    fn capture_new_record(&mut self) {
        let Screen::Result(o, view) = &mut self.screen else {
            return;
        };
        if !self.config.settings.flag(settings::AUTO_SAVE_RESULT) {
            return;
        }
        if let (Some(rank), Some(gpu)) = (view.record_capture_due(), &mut self.gpu) {
            gpu.capture = Some(capture::result_path(&o.path, rank));
        }
    }

    /// 選曲画面に戻る。v2 と同じく、入るたびにシャッターを開く（閉じていなければ閉じた形から）
    fn go_to_select(&mut self) {
        self.sfx.stop_title();
        self.menu = None;
        self.quick = None;
        // 遊んだあとは記録が増えている（リプレイから戻ったときは選んでいた行のまま）
        self.ranking.invalidate();
        // 曲のために切り替えた V51 のキットを前のキットに戻す
        self.kits.apply(None);
        self.screen = Screen::Select;
        self.view.enter();
        self.shutter.open(SELECT_OPEN_DELAY);
    }

    /// タイトルへ（白からのフェードから）
    fn go_to_title(&mut self) {
        self.remember_place();
        self.close_search();
        self.message = None;
        self.screen = Screen::Title;
        self.title.enter();
    }

    /// 設定の画面を開く。`from_select` なら出たら選曲へ戻る。v2 と同じくシャッターを開いて入る
    fn open_config(&mut self, from_select: bool) {
        self.sfx.preview(None);
        self.quick = None;
        let chart = if from_select {
            self.songs.selected_chart()
        } else {
            None
        };
        self.load_timing(chart.as_deref());
        self.refresh_monitors(true);
        self.backups = backup::items();
        // タイトルの「見つかりました」の知らせは、それを見て設定を開いたら消す（もう出さない）。
        // 設定はいつも「よく使う」から開く（引き継ぐ画面へ飛ばすと、探し終えた時刻しだいで
        // 2 回目以降に急に飛ぶことがあり、いつ飛ぶのか分からなかった）
        if !from_select && self.title.found() {
            self.title.set_found(None);
            self.config.import_offered = true;
            self.config.save();
        }
        self.screen = Screen::Config(Box::default(), from_select);
        self.shutter.open(CONFIG_OPEN_DELAY);
    }

    /// 設定の画面を、他の DTXMania から引き継ぐページだけで開く（戻ると、設定の一覧でなく元の画面へ）
    fn open_import(&mut self, from_select: bool) {
        self.open_config(from_select);
        let cursor = self.app_row(ItemId::Import);
        if let Screen::Config(v, _) = &mut self.screen {
            **v = ConfigView::single(config_view::Cat::App, cursor, config_view::Page::Import);
        }
    }

    /// 設定の「アプリ」の一覧で `id` の行が何行目か（無ければ 0）
    fn app_row(&self, id: ItemId) -> usize {
        let mut info = config_info(
            &self.config,
            &self.midi,
            &self.monitor,
            &self.songs,
            &self.monitor_list,
            &self.updater,
            &self.kits,
        );
        info.import = Some(self.import.info());
        info.check = self.model_check.as_ref();
        info.backups = &self.backups;
        info.rollback = self.rollback.supported().then_some(&self.rollback);
        config_view::rows(config_view::Page::Cat(config_view::Cat::App), &info)
            .iter()
            .position(|r| r.id == Some(id))
            .unwrap_or(0)
    }

    /// 他の DTXMania の設定を読んで、引き継ぐ項目の一覧を開く
    fn import_open(&mut self, source: &nx::Source) {
        log::info!(
            "read {} ({:?}) at {}",
            source.title(),
            source.family,
            source.found.config.display()
        );
        let plan = takeover::plan(source, &self.config, self.ports());
        self.import.plan = Some(plan);
        self.import.error = None;
        if let Screen::Config(view, _) = &mut self.screen {
            view.open_page(config_view::Page::ImportItems);
        }
    }

    /// 指定したもの（ショートカット・exe・フォルダ・設定のファイル）から読む
    fn import_from_path(&mut self, path: &std::path::Path) {
        match takeover::open(path) {
            Ok(source) => self.import_open(&source),
            Err(e) => {
                log::info!("cannot import from {}: {e}", path.display());
                self.import.error = Some(e);
                if let Screen::Config(view, _) = &mut self.screen
                    && view.page() != config_view::Page::Import
                {
                    view.open_page(config_view::Page::Import);
                }
            }
        }
    }

    /// 選んだ項目を引き継ぐ（前の設定を残してから）
    fn import_apply(&mut self) {
        let Some(plan) = self.import.plan.take() else {
            return;
        };
        if plan.selected() == 0 {
            self.import.plan = Some(plan);
            self.config_toast(t("Nothing is checked", "引き継ぐ項目を選んでいません").to_owned());
            return;
        }
        if !takeover::save_backup(&self.config) {
            self.import.plan = Some(plan);
            self.config_toast(
                t(
                    "Couldn't save your current settings, so nothing was imported",
                    "今の設定を保存できなかったため、引き継ぎを中止しました",
                )
                .to_owned(),
            );
            return;
        }
        let ports = self.ports().to_vec();
        let applied = takeover::apply(&plan, &mut self.config, &ports);
        self.config.import_offered = true;
        self.config.save();
        log::info!("imported {} items from {}", applied.count, plan.title);
        apply_volumes(&self.config);
        if applied.pads {
            self.reopen_midi();
        }
        if applied.songs {
            rescan_songs(&mut self.songs, &self.config);
        }
        self.import.backup = takeover::backup_time();
        let text = tf!(
            "Imported {} items from {}",
            "{1} から {0} 項目を引き継ぎました",
            applied.count,
            plan.product
        );
        // 初めての案内から開いていたら、案内に戻って知らせる
        if self.guide.is_some() {
            self.toast_for(text, GUIDE_TOAST_FOR);
            self.close_then(AfterClose::GuideBack, Duration::ZERO);
            return;
        }
        let cursor = self.app_row(ItemId::ImportUndo);
        if let Screen::Config(view, _) = &mut self.screen {
            view.back_to_category(cursor);
        }
        self.config_toast(text);
    }

    /// 引き継ぐ前の設定に戻す
    fn import_undo(&mut self) {
        let Some(before) = takeover::load_backup() else {
            self.import.backup = None;
            self.config_toast(
                t(
                    "Couldn't read the settings from before the import",
                    "引き継ぐ前の設定を読めませんでした",
                )
                .to_owned(),
            );
            return;
        };
        let songs_before = self.config.song_sources();
        // 窓の位置と大きさは今のまま（引き継ぎでは変えないので、戻すと窓の覚えだけが古くなる）
        let window = self.config.window;
        self.config = before;
        self.config.window = window;
        self.config.import_offered = true;
        self.config.settle_demo_song();
        self.config.save();
        takeover::remove_backup();
        self.import.backup = None;
        i18n::set_lang(self.config.lang());
        apply_volumes(&self.config);
        self.apply_output();
        self.updater.set_mode(self.config.update_mode());
        self.updater
            .set_small(self.config.settings.flag(settings::SMALL_UPDATES));
        self.reopen_midi();
        if self.config.song_sources() != songs_before {
            rescan_songs(&mut self.songs, &self.config);
        }
        self.config_toast(
            t(
                "Put your settings back to before the import",
                "引き継ぐ前の設定に戻しました",
            )
            .to_owned(),
        );
    }

    /// 設定をすべて初めに戻す（記録・曲のフォルダ・言語・割り当ては残す）。前の設定は別のファイルに残す
    /// 記録と設定を ZIP に書き出す（保存する場所は OS のダイアログで選ぶ）
    fn export_records(&mut self) {
        let name = format!(
            "DTXManiaST-records-{}.zip",
            chrono::Local::now().format("%Y-%m-%d")
        );
        let Some(dest) = ui::save_file(
            t("Export Records & Settings", "記録と設定を書き出す"),
            (t("ZIP file", "ZIP ファイル"), &["zip"]),
            &name,
        ) else {
            return;
        };
        let text = match backup::export(&dest) {
            Ok(()) => {
                log::info!("backup: exported to {}", dest.display());
                tf!(
                    "Saved {}",
                    "{} に保存しました",
                    dest.file_name().unwrap_or_default().to_string_lossy()
                )
            }
            Err(e) => {
                log::warn!("backup: could not export: {e:#}");
                tf!("Could not save: {e:#}", "保存できませんでした: {e:#}")
            }
        };
        self.config_toast(text);
    }

    /// 書き出した ZIP を選んで、その記録と設定に戻す（起動し直す）
    fn import_records(&mut self) {
        let Some(zip) = ui::pick_file(
            t("Import Records & Settings", "記録と設定を読み込む"),
            (t("ZIP file", "ZIP ファイル"), &["zip"]),
        ) else {
            return;
        };
        match backup::stage_import(&zip) {
            Ok(dir) => self.restore_from(&dir),
            Err(e) => {
                log::warn!("backup: could not import {}: {e:#}", zip.display());
                self.config_toast(tf!(
                    "This file has no DTXManiaST records or settings: {e:#}",
                    "この ZIP ファイルには DTXManiaST の記録と設定が入っていません: {e:#}"
                ));
            }
        }
    }

    /// `dir` の記録と設定に戻すよう印を残して、起動し直す（記録を閉じてからでないと入れ替えられないため）
    fn restore_from(&mut self, dir: &Path) {
        if let Err(e) = backup::request_restore(dir) {
            log::warn!("backup: could not restore from {}: {e:#}", dir.display());
            self.config_toast(tf!("Could not restore: {e:#}", "戻せませんでした: {e:#}"));
            return;
        }
        // 入れ替える更新を落としてあれば、更新を入れたあと Velopack が起動し直す
        if self.updater.request_restart().is_none() {
            self.relaunch = true;
        }
        self.quit = true;
    }

    /// 記録の置き場所を選ぶ。選んだフォルダの中の DTXManiaST に移す（選んだのがそのフォルダなら、そこに）
    fn choose_records_folder(&mut self) {
        let Some(picked) = ui::pick_folder(t(
            "Choose Where to Keep Your Records",
            "記録を置くフォルダを選ぶ",
        )) else {
            return;
        };
        let dest = if picked.file_name().is_some_and(|n| n == app_dirs::NAME) {
            picked
        } else {
            picked.join(app_dirs::NAME)
        };
        if app_dirs::data().is_some_and(|d| d == dest) {
            self.config_toast(
                t(
                    "Your records are already there",
                    "記録はもうそのフォルダにあります",
                )
                .to_owned(),
            );
            return;
        }
        self.move_records(Some(&dest));
    }

    /// 記録を `dest`（None なら既定の場所）へ移すよう頼んで、起動し直す
    fn move_records(&mut self, dest: Option<&Path>) {
        if let Err(e) = app_dirs::request_move(dest) {
            log::warn!("cannot ask to move the records: {e:#}");
            self.config_toast(tf!("Could not move: {e:#}", "移せませんでした: {e:#}"));
            return;
        }
        if self.updater.request_restart().is_none() {
            self.relaunch = true;
        }
        self.quit = true;
    }

    fn reset_settings(&mut self) {
        if let Some(path) = Config::before_reset_path()
            && let Err(e) = self.config.save_copy(&path)
        {
            log::warn!("cannot save {}: {e:#}", path.display());
            self.config_toast(
                t(
                    "Couldn't save your current settings, so nothing was reset",
                    "今の設定を保存できなかったため、戻すのをやめました",
                )
                .to_owned(),
            );
            return;
        }
        self.config = self.config.reset_settings();
        self.config.save();
        log::info!("settings reset");
        apply_volumes(&self.config);
        self.updater.set_mode(self.config.update_mode());
        self.updater
            .set_small(self.config.settings.flag(settings::SMALL_UPDATES));
        self.refresh_pads();
        self.config_toast(t("All settings were reset", "設定をすべて初めに戻しました").to_owned());
    }

    /// シャッターを閉じ、閉じ終えたら `next` へ移る（閉じているあいだは操作を受け付けない）
    fn close_then(&mut self, next: AfterClose, delay: Duration) {
        if self.after_close.is_none() {
            self.after_close = Some(next);
            self.shutter.close(delay);
        }
    }

    /// シャッターを閉じ終えたので、決めておいた画面へ移る
    fn closed(&mut self, next: AfterClose) {
        match next {
            AfterClose::Select => {
                self.save_unfinished();
                self.close_menu();
                self.go_to_select();
            }
            AfterClose::Title => {
                self.go_to_title();
                self.shutter.open(CONFIG_LEAVE_OPEN_DELAY);
            }
            AfterClose::Config(from_select) => self.open_config(from_select),
            AfterClose::Result { at_ms } => {
                self.finish_play(Some(at_ms));
                self.shutter.open(shutter::OPEN_DELAY);
            }
            AfterClose::Setup(path, previous, finished) => {
                self.open_setup(path, previous, finished)
            }
            AfterClose::Replay(session) => self.open_replay(session),
            AfterClose::LeaveReplay => self.leave_replay(),
            AfterClose::Records(focus) => self.open_records(focus.as_deref()),
            AfterClose::Dev(from_select) => self.open_dev(from_select),
            AfterClose::AppRow(from_select, id) => {
                self.open_config(from_select);
                let cursor = self.app_row(id);
                let mut view = ConfigView::starting_at(
                    config_view::Cat::App,
                    cursor,
                    config_view::Page::Cat(config_view::Cat::App),
                );
                view.back_to_category(cursor);
                if let Screen::Config(v, _) = &mut self.screen {
                    **v = view;
                }
            }
            AfterClose::Sync(from_select) => self.open_sync(from_select),
            AfterClose::SyncBack(from_select, offsets) => self.leave_sync(from_select, offsets),
            AfterClose::Guide(from) => self.open_guide(from),
            AfterClose::GuideBack => self.resume_guide(),
            AfterClose::GuideImport => {
                self.keep_guide();
                self.open_import(false);
            }
            AfterClose::Import => self.open_import(true),
            AfterClose::Drills => self.open_drills(),
            AfterClose::TodayMenu => self.open_drills_at(true),
            AfterClose::Drill(run) => {
                self.start_drill(run);
                self.shutter.open(shutter::OPEN_DELAY);
            }
            AfterClose::Practice(path, options) => {
                self.start_practice(path, options);
                self.shutter.open(shutter::OPEN_DELAY);
            }
        }
    }

    /// 開発者メニューを開く（環境の情報は開いたときの設定と機器から作る）
    fn open_dev(&mut self, from_select: bool) {
        let ports: Vec<String> = self.ports().iter().map(|p| p.name.clone()).collect();
        let view = dev_view::DevView::new(self.dev_environment(), ports, Config::dir());
        self.screen = Screen::Dev(Box::new(view), from_select);
        self.shutter.open(CONFIG_OPEN_DELAY);
    }

    /// 初めての案内を開く
    fn open_guide(&mut self, from: GuideFrom) {
        self.sfx.stop_title();
        self.sfx.preview(None);
        let view = WelcomeView::new(from != GuideFrom::Start);
        self.screen = Screen::Welcome(Box::new(view), from);
        self.shutter.open(CONFIG_OPEN_DELAY);
    }

    /// 案内からほかの画面へ移るとき、戻ってくるまで案内を取っておく
    fn keep_guide(&mut self) {
        if matches!(self.screen, Screen::Welcome(..))
            && let Screen::Welcome(view, from) = std::mem::replace(&mut self.screen, Screen::Title)
        {
            self.guide = Some((view, from));
        }
    }

    /// 案内の途中で開いた画面（遅れを合わせる、引き継ぎ）から、案内へ戻る
    fn resume_guide(&mut self) {
        let Some((mut view, from)) = self.guide.take() else {
            return self.go_to_title();
        };
        view.refreshed();
        self.screen = Screen::Welcome(view, from);
        self.shutter.open(CONFIG_OPEN_DELAY);
    }

    /// 案内に出す、今のようす
    fn guide_info(&self) -> welcome::Info {
        let ports = self.ports();
        let devices = ports
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let device = inputs::device(&self.config, ports, i);
                let preset = inputs::preset_for(device, &p.name);
                welcome::Device {
                    name: midi::base_name(&p.name).to_owned(),
                    model: preset.label(),
                    known: preset.model().is_some(),
                    beta: preset.beta(),
                    custom: !device
                        .map_or(&self.config.pad_notes, |d| &d.notes)
                        .is_empty(),
                    open: p.error.is_none(),
                }
            })
            .collect();
        let mut keys: Vec<(DrumLane, String)> = Vec::new();
        for (code, lane) in &self.keys {
            let key = inputs::key_label(*code);
            match keys.iter_mut().find(|(l, _)| l == lane) {
                Some((_, names)) => {
                    names.push(' ');
                    names.push_str(&key);
                }
                None => keys.push((*lane, key)),
            }
        }
        // 一度引き継いだら、もうすすめない
        let import = match &self.import.backup {
            None => self.import.sources().first().map(nx::Source::title),
            Some(_) => None,
        };
        welcome::Info {
            devices,
            keys,
            songs: self.songs.own_songs(),
            demo: self.songs.library.songs > self.songs.own_songs(),
            scanning: self.songs.scanning().map(|p| p.songs),
            folders: self
                .config
                .song_dirs
                .iter()
                .map(|d| d.display().to_string())
                .collect(),
            import,
            offsets: (self.config.input_offset_ms, self.config.visual_offset_ms),
            calibrated: self.config.calibrated_at.is_some(),
        }
    }

    /// 案内の操作（シャッターが開ききるまでは受け付けない）
    fn guide_input(&mut self, input: welcome::Input) {
        if self.shutter.animating() {
            return;
        }
        let info = self.guide_info();
        let Screen::Welcome(view, from) = &mut self.screen else {
            return;
        };
        let from = *from;
        let r = view.input(input, &info);
        if let Some(se) = r.se {
            self.sfx.play(se);
        }
        let Some(act) = r.act else {
            return;
        };
        match act {
            welcome::Act::SetLang(lang) => {
                let at = i18n::Lang::ALL.iter().position(|&l| l == lang);
                self.config_set(ItemId::Value(Setting::Language), at.unwrap_or(0) as i64);
            }
            welcome::Act::OtherModel(port) => {
                let page = config_view::Page::DeviceModel(port);
                self.quick = Some(Box::new(ConfigView::panel(page)));
            }
            welcome::Act::AssignPads => {
                self.quick = Some(Box::new(ConfigView::assign_panel()));
            }
            welcome::Act::AddFolder => self.config_run(ItemId::AddSongDir),
            welcome::Act::Import => self.close_then(AfterClose::GuideImport, Duration::ZERO),
            welcome::Act::Measure => self.close_then(AfterClose::Sync(false), Duration::ZERO),
            welcome::Act::Finish => self.finish_guide(from),
            welcome::Act::Leave => self.leave_guide(from),
        }
    }

    /// 案内を最後まで進んだ（次の起動からは出さない）
    fn finish_guide(&mut self, from: GuideFrom) {
        if std::mem::take(&mut self.config.welcome) {
            self.config.save();
        }
        if from == GuideFrom::Start {
            let text = if self.songs.library.songs > 0 {
                t(
                    "You're all set. Choose Start to pick a song",
                    "準備ができました。Start で曲を選べます",
                )
            } else {
                t(
                    "You're all set. Drills is ready to play without any songs",
                    "準備ができました。曲が無くても、Drills（基礎練習）はすぐに遊べます",
                )
            };
            self.toast_for(text.to_owned(), GUIDE_TOAST_FOR);
        }
        self.leave_guide(from);
    }

    /// 案内を出る。初めて起動したときは、案内のあいだにドロップした曲があれば選曲でその曲を選び、無ければタイトルへ
    fn leave_guide(&mut self, from: GuideFrom) {
        let next = match from {
            GuideFrom::Config(from_select) => AfterClose::AppRow(from_select, ItemId::Guide),
            GuideFrom::Start if self.jump_to.is_some() => AfterClose::Select,
            GuideFrom::Start => AfterClose::Title,
        };
        self.close_then(next, Duration::ZERO);
    }

    /// 案内の電子ドラムの段で、叩かれた機器を見つける。見つけたら true（その打撃では行を選ばない）
    fn hear_guide(&mut self, received: &[(midi::RawMidi, Vec<MidiMessage>)]) -> bool {
        if self.quick.is_some() {
            return false;
        }
        let Screen::Welcome(view, _) = &mut self.screen else {
            return false;
        };
        let mut found = false;
        for (raw, msgs) in received {
            for m in msgs {
                let MidiMessage::NoteOn { note, velocity, .. } = *m else {
                    continue;
                };
                if velocity == 0 {
                    continue;
                }
                let target = self
                    .menu_inputs
                    .get(raw.port)
                    .and_then(|n| n.profile().note_target(note));
                let (lane, pad) = match target {
                    Some(Target::Lane(l)) => (Some(l), l.name().to_owned()),
                    Some(other) => (None, inputs::target_label(other)),
                    None => (
                        None,
                        tf!(
                            "a pad with no mapping (note {note})",
                            "割り当ての無いパッド（ノート {note}）"
                        ),
                    ),
                };
                found |= view.struck(raw.port, lane, pad);
            }
        }
        if found {
            self.sfx.play(Se::Decide);
        }
        found
    }

    /// 案内に重ねた、機種の一覧と順に叩く割り当てのキー
    fn guide_panel_key(&mut self, code: KeyCode) {
        if let Some(r) = self.quick.as_mut().and_then(|q| q.key_hit(code)) {
            self.config_response(r);
            return;
        }
        let input = match code {
            KeyCode::ArrowUp => ConfigInput::Up,
            KeyCode::ArrowDown => ConfigInput::Down,
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => ConfigInput::Decide,
            KeyCode::Escape | KeyCode::Backspace => ConfigInput::Cancel,
            _ => return,
        };
        self.quick_input(input);
    }

    /// 順に叩く割り当てが終わったら、板を閉じて案内に戻る
    fn settle_guide_panel(&mut self) {
        let Screen::Welcome(view, _) = &mut self.screen else {
            return;
        };
        if let Some(q) = self.quick.as_mut()
            && q.page() == config_view::Page::Lanes
            && !q.wants_raw()
        {
            let done = q.take_toast();
            view.refreshed();
            self.quick = None;
            if let Some(text) = done {
                self.toast(text);
            }
        }
    }

    /// 遅れを合わせる画面を開く
    fn open_sync(&mut self, from_select: bool) {
        self.keep_guide();
        self.sfx.stop_title();
        self.sfx.preview(None);
        let now = engine::tap::Offsets {
            input: self.config.input_offset_ms.round() as i64,
            visual: self.config.visual_offset_ms.round() as i64,
        };
        let silent = self.config.master_volume() == 0
            || self.config.settings.number(settings::METRONOME_VOLUME) == 0;
        match sync_view::SyncView::open(now, silent) {
            Ok(view) => {
                self.screen = Screen::Sync(Box::new(view), from_select);
                self.shutter.open(CONFIG_OPEN_DELAY);
            }
            Err(e) => {
                log::error!("calibration: {e:#}");
                self.leave_sync(from_select, None);
                let text = tf!(
                    "Could not play sound: {e:#}",
                    "音を鳴らせませんでした: {e:#}"
                );
                if matches!(self.screen, Screen::Welcome(..)) {
                    self.toast(text);
                } else {
                    self.config_toast(text);
                }
            }
        }
    }

    /// 遅れを合わせる画面から、設定の「タイミング」の一番上へ戻る（案内から開いていれば、案内へ）。
    /// `offsets` があれば、その補正にする
    fn leave_sync(&mut self, from_select: bool, offsets: Option<engine::tap::Offsets>) {
        // 測っていた音を止めてから
        if self.guide.is_some() {
            self.resume_guide();
        } else {
            self.open_config(from_select);
        }
        if let Screen::Config(v, _) = &mut self.screen {
            **v = ConfigView::starting_at(
                config_view::Cat::Timing,
                0,
                config_view::Page::Cat(config_view::Cat::Timing),
            );
            v.back_to_category(0);
        }
        let Some(o) = offsets else {
            return;
        };
        let (input, visual) = (o.input as f64, o.visual as f64);
        let same = self.config.input_offset_ms == input && self.config.visual_offset_ms == visual;
        self.config.visual_offset_ms = visual;
        self.config.calibrated_at = Some(history::unix_now());
        self.config.save();
        let song = self.timing.as_ref().map_or(0.0, |t| t.offset_ms);
        self.set_offsets(input, song);
        if !same {
            self.config_toast(tf!(
                "Input Offset {:+} ms, Visual Offset {:+} ms",
                "入力の補正を {:+} ms、表示の補正を {:+} ms にしました",
                o.input,
                o.visual
            ));
        }
    }

    /// 遅れを合わせる画面の操作
    fn sync_input(&mut self, input: sync_view::Input) {
        self.sync_do(|view| view.input(input));
    }

    /// 遅れを合わせる画面を動かす（シャッターが開ききるまでは受け付けない）
    fn sync_do(&mut self, f: impl FnOnce(&mut sync_view::SyncView) -> sync_view::Response) {
        if self.shutter.animating() {
            return;
        }
        let Screen::Sync(view, from_select) = &mut self.screen else {
            return;
        };
        let from_select = *from_select;
        let r = f(view);
        if let Some(se) = r.se {
            self.sfx.play(se);
        }
        let offsets = match r.done {
            Some(sync_view::Done::Set(o)) => Some(o),
            Some(sync_view::Done::Leave) => None,
            None => return,
        };
        self.close_then(AfterClose::SyncBack(from_select, offsets), Duration::ZERO);
    }

    /// 開発者メニューの報告に付ける環境の情報
    fn dev_environment(&self) -> dev_report::Environment {
        let mut rows: Vec<(String, String)> = vec![
            (
                "DTXManiaST".to_owned(),
                format!(
                    "{}{}",
                    version::current(),
                    if cfg!(debug_assertions) {
                        " (debug)"
                    } else {
                        ""
                    }
                ),
            ),
            (
                "OS".to_owned(),
                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            ),
            (
                t("Language", "言語").to_owned(),
                i18n::lang().code().to_owned(),
            ),
            (
                t("Display", "画面").to_owned(),
                format!(
                    "{:?}, {:?}",
                    self.config.settings.display_mode(),
                    self.config.settings.vsync()
                ),
            ),
        ];
        let sound = match self.sfx.latency() {
            Some(l) => format!(
                "{} Hz, {} {:.1} ms, {} {:.1} ms",
                l.rate,
                t("latency", "遅延"),
                l.latency_ms,
                t("buffer", "バッファ"),
                l.buffer_ms
            ),
            None => t("No output", "出力なし").to_owned(),
        };
        rows.push((t("Sound Output", "音の出力").to_owned(), sound));
        rows.push((
            t("Hit Sounds", "叩いた音").to_owned(),
            if self.config.drum_sounds { "ON" } else { "OFF" }.to_owned(),
        ));
        rows.push((
            t("Input Offset", "入力の補正").to_owned(),
            format!("{:+.0} ms", self.config.input_offset_ms),
        ));
        let info = config_info(
            &self.config,
            &self.midi,
            &self.monitor,
            &self.songs,
            &self.monitor_list,
            &self.updater,
            &self.kits,
        );
        if info.devices.is_empty() {
            rows.push(("MIDI".to_owned(), t("No devices", "機器なし").to_owned()));
        }
        for (i, d) in info.devices.iter().enumerate() {
            let state = match (&d.error, d.open, d.disabled) {
                (Some(e), _, _) => tf!("can't open: {e}", "開けない: {e}"),
                (None, _, true) => t("not used", "使わない").to_owned(),
                (None, true, _) => t("open", "開いている").to_owned(),
                (None, false, _) => t("closed", "閉じている").to_owned(),
            };
            let channel = if d.channel == 0 {
                t("all channels", "全チャンネル").to_owned()
            } else {
                format!("ch{}", d.channel)
            };
            rows.push((
                format!("MIDI {}", i + 1),
                format!(
                    "{} ({state}, {}, {channel}, {} {})",
                    d.name,
                    d.preset.label(),
                    t("min velocity", "最小ベロシティ"),
                    d.min_velocity
                ),
            ));
        }
        dev_report::Environment { rows }
    }

    /// 開発者メニューの操作
    fn dev_input(&mut self, input: dev_view::DevInput) {
        self.dev_do(|view| view.input(input));
    }

    /// 開発者メニューを動かす（シャッターが開ききるまでは受け付けない）
    fn dev_do(&mut self, f: impl FnOnce(&mut dev_view::DevView) -> dev_view::DevResponse) {
        if self.shutter.animating() {
            return;
        }
        let Screen::Dev(view, from_select) = &mut self.screen else {
            return;
        };
        let from_select = *from_select;
        let r = f(view);
        if let Some(se) = r.se {
            self.sfx.play(se);
        }
        if r.back {
            self.close_then(
                AfterClose::AppRow(from_select, ItemId::DevMenu),
                Duration::ZERO,
            );
        }
    }

    /// 上達の記録の画面を開く（v2 の設定と同じく、シャッターを開いて入る）
    fn open_records(&mut self, focus: Option<&Path>) {
        self.sfx.preview(None);
        self.quick = None;
        self.close_menu();
        let data = self.history.progress();
        let view = RecordsView::new(data, &self.songs, focus);
        self.screen = Screen::Records(Box::new(view));
        self.shutter.open(CONFIG_OPEN_DELAY);
    }

    /// 上達の記録の画面の操作
    fn records_input(&mut self, input: RecordsInput) {
        self.records_do(|view| view.input(input));
    }

    /// 上達の記録の画面を動かす（シャッターが開ききるまでは受け付けない）
    fn records_do(&mut self, f: impl FnOnce(&mut RecordsView) -> RecordsAction) {
        if self.shutter.animating() {
            return;
        }
        let Screen::Records(view) = &mut self.screen else {
            return;
        };
        match f(view) {
            RecordsAction::None => {}
            RecordsAction::Moved => self.sfx.play(Se::Move),
            RecordsAction::Changed => self.sfx.play(Se::Change),
            RecordsAction::Pick(path) => {
                // 選曲で、この譜面の曲と難易度を選んでおく（一覧に無ければ今の場所のまま）
                self.sfx.play(Se::Decide);
                if !self.songs.reveal(&path) {
                    log::info!("not in the song list: {}", path.display());
                }
                self.close_then(AfterClose::Select, Duration::ZERO);
            }
            RecordsAction::Back => {
                self.sfx.play(Se::Cancel);
                self.close_then(AfterClose::Select, Duration::ZERO);
            }
        }
    }

    /// 基礎練習の画面を開く（遊んでいる途中なら、そこまでの記録を残してから）。カーソルとテンポは前のまま
    fn open_drills(&mut self) {
        self.open_drills_at(false);
    }

    /// 基礎練習の画面を開く。`today` なら今日のメニューの列を開いておく
    fn open_drills_at(&mut self, today: bool) {
        self.save_unfinished();
        self.sfx.stop_title();
        self.sfx.preview(None);
        self.quick = None;
        self.message = None;
        let day = progress::today();
        // 日が変わったら、始めたメニューは捨てる
        if self.today.as_ref().is_some_and(|p| p.plan.day != day) {
            self.today = None;
        }
        if let Some(p) = self.today.as_mut() {
            p.current = None;
        }
        let setup = drill_menu::TodaySetup {
            day,
            song: self.today_song(day),
            progress: self.today.clone(),
            done_today: self.config.drill_today_done == day.to_string(),
            open: today,
        };
        let menu = drill_menu::DrillMenu::new(
            &self.config.drill_prefs(),
            self.history.drill_records(),
            setup,
        );
        self.screen = Screen::Drills(Box::new(menu));
        self.shutter.open(CONFIG_OPEN_DELAY);
    }

    /// 今日のメニューの曲。最近遊んだ曲から、記録に苦手な所があるものを日ごとに回して選ぶ（その日のうちは同じ）
    fn today_song(&mut self, day: chrono::NaiveDate) -> Option<today::SongPick> {
        if let Some((d, pick)) = &self.today_song
            && *d == day
        {
            return pick.clone();
        }
        let started = Instant::now();
        let prefs = self.config.practice_prefs();
        let picks: Vec<today::SongPick> = self
            .history
            .recent_charts(TODAY_SONG_CANDIDATES)
            .into_iter()
            .filter_map(|path| {
                let s = PracticeSetup::load(&path, &self.history, None, prefs).ok()?;
                let phrase = s.weak.phrases.first()?;
                Some(today::SongPick {
                    title: s.title,
                    artist: s.artist,
                    section: engine::practice::Section::new(phrase.first, phrase.last),
                    weakness: s.weak.weakness,
                    path,
                })
            })
            .collect();
        let seed = chrono::Datelike::num_days_from_ce(&day).unsigned_abs() as usize;
        let pick = (!picks.is_empty()).then(|| picks[seed % picks.len()].clone());
        log::info!(
            "today's song: {:?} ({} candidates, {:.0?})",
            pick.as_ref().map(|p| &p.title),
            picks.len(),
            started.elapsed()
        );
        self.today_song = Some((day, pick.clone()));
        pick
    }

    /// 今日のメニューの `index` 番目を始める（叩き終えたら結果の画面で止まる）
    fn start_today_step(&mut self, index: usize) {
        let Some(p) = self.today.as_mut() else {
            return;
        };
        let Some(step) = p.plan.steps.get(index) else {
            return;
        };
        p.current = Some(index);
        let after = match step.task.clone() {
            today::Task::Drill(run) => AfterClose::Drill(run),
            today::Task::Song { pick, seconds } => {
                let mut options = self.practice_options(pick.section);
                options.time_box_s = Some(seconds);
                // 今日のメニューの曲は、いつも段をのぼる
                options.way = engine::practice_way::Way::Climb;
                AfterClose::Practice(pick.path, options)
            }
        };
        self.close_then(after, Duration::ZERO);
    }

    /// 結果の画面の CY（今日のメニュー）：次へ。全部終えたら基礎練習の画面の今日のメニューへ
    fn today_next(&mut self) {
        let Some(p) = self.today.as_mut() else {
            return;
        };
        let at = p.current.unwrap_or(0);
        self.sfx.play(Se::Decide);
        match p.next_after(at) {
            Some(k) => self.start_today_step(k),
            None => {
                p.current = None;
                if p.complete() {
                    self.config.drill_today_done = p.plan.day.to_string();
                    self.config.save();
                }
                self.close_then(AfterClose::TodayMenu, Duration::ZERO);
            }
        }
    }

    /// 基礎練習の画面の操作
    fn drills_input(&mut self, input: drill_menu::Input) {
        self.drills_do(|m| m.input(input));
    }

    fn drills_do(&mut self, f: impl FnOnce(&mut drill_menu::DrillMenu) -> drill_menu::Response) {
        let Screen::Drills(m) = &mut self.screen else {
            return;
        };
        let r = f(m);
        let prefs = r.changed.then(|| m.prefs());
        if let Some(se) = r.se {
            self.sfx.play(se);
        }
        if let Some(p) = prefs {
            self.config.set_drill_prefs(p);
            self.config.save();
        }
        match r.done {
            Some(drill_menu::Done::Start(run)) => {
                self.close_then(AfterClose::Drill(run), Duration::ZERO);
            }
            Some(drill_menu::Done::Today(progress, from)) => {
                self.today = Some(*progress);
                self.start_today_step(from);
            }
            Some(drill_menu::Done::Back) => self.close_then(AfterClose::Title, Duration::ZERO),
            None => {}
        }
    }

    /// 基礎練習の譜面を作る（すぐできるので、読み込みの画面は出さない）
    fn load_drill(&self, run: engine::drill::Run) -> Result<Play> {
        let path = drill::chart_path(run.drill);
        let s = self.load_settings(&path);
        let mut p = Play::load_drill(run, s.input_offset_ms, s.drum_sounds, &s.rules)?;
        p.set_inputs(s.inputs);
        Ok(p)
    }

    /// 基礎練習を始める（やり直しも）。遊んでいる途中なら、そこまでの記録を残す
    fn start_drill(&mut self, run: engine::drill::Run) {
        self.save_unfinished();
        self.quick = None;
        // 前の演奏の音を止めてから作る
        self.screen = Screen::Title;
        match self.load_drill(run) {
            Ok(p) => self.enter_play(p),
            Err(e) => {
                log::error!("{e:#}");
                self.open_drills();
                self.message = Some(tf!("Could not start: {e:#}", "始められませんでした: {e:#}"));
            }
        }
    }

    /// 演奏中の曲（練習と基礎練習も）を、同じ決めごとではじめからやり直す
    fn restart_current(&mut self) {
        let Screen::Play(play, _) = &self.screen else {
            return;
        };
        if let Some(d) = &play.drill {
            let run = d.run.clone();
            self.start_drill(run);
            return;
        }
        let path = play.path.clone();
        let practice = play.practice_options();
        self.restart(path, practice);
    }

    /// 終わる前の画面を出す（終わりの音が鳴り終えたら閉じる）
    fn begin_end(&mut self) {
        let wait = self.sfx.play_end();
        self.screen = Screen::End(Ending::new(wait));
    }

    /// 割り当てが変わったので、メニューの操作に使う割り当てとキーボードの割り当てを作り直す
    fn refresh_pads(&mut self) {
        self.menu_inputs = inputs::normalizers(&self.config, self.ports());
        self.keys = inputs::keyboard_map(&self.config);
        // ポートの並びや割り当てが変わったかもしれないので、ペダルは次に動いたときから読み直す
        self.pedals.clear();
    }

    /// 左ペダルを踏み続けているか（ハイハットのペダルを踏んでいる機器がある、LP のキーを押している）
    fn lp_held(&self) -> bool {
        self.pedals.iter().any(PedalHold::down)
            || self
                .held_keys
                .iter()
                .any(|&k| self.key_lane(k) == Some(DrumLane::LP))
    }

    /// MIDI のポート（開いていないものも）
    fn ports(&self) -> &[midi::PortInfo] {
        self.midi.as_ref().map_or(&[][..], |m| m.ports.as_slice())
    }

    /// MIDI の機器を開き直す（つないだ機器や、使う設定を変えた機器を反映する）
    fn reopen_midi(&mut self) {
        // 先に閉じてから開き直す（同じポートを二重に開かない）
        self.midi = None;
        self.midi = open_midi(&self.config);
        self.port_watch.reopened();
        self.monitor.reset();
        self.refresh_pads();
        // 機器の番号が変わるので、確かめていたものは捨てる
        self.model_check = None;
        match &mut self.screen {
            Screen::Config(view, _) => view.devices_changed(),
            // 重ねている機種の一覧や割り当ても閉じる
            Screen::Welcome(view, _) => {
                view.devices_changed();
                self.quick = None;
            }
            _ => {}
        }
    }

    /// MIDI の機器がつながったか外れたかを時々調べ、変わっていれば開き直す。演奏中は、叩いていた機器が外れたら
    /// 一時停止し、つなぎ直したら続けられるようにする。
    /// MIDI そのものが使えないとき（OS の MIDI を開けなかった）は調べない。設定の「Rescan Devices」で開き直せる
    fn check_ports(&mut self) {
        let playing = matches!(&self.screen, Screen::Play(p, _) if p.replay().is_none());
        if !playing {
            self.lost_ports.clear();
        }
        let every = if playing {
            PLAY_PORT_CHECK_EVERY
        } else {
            PORT_CHECK_EVERY
        };
        if self.midi.is_some()
            && self.ports_checked.elapsed() >= every
            && (playing
                || matches!(
                    self.screen,
                    Screen::Title
                        | Screen::Config(..)
                        | Screen::Select
                        | Screen::Result(..)
                        | Screen::Records(_)
                        | Screen::Drills(_)
                        | Screen::Welcome(..)
                ))
        {
            self.ports_checked = Instant::now();
            self.port_watch.ask();
        }
        let Some(now) = self.port_watch.poll() else {
            return;
        };
        let Some(midi) = &self.midi else { return };
        if playing {
            // 叩いていない機器が外れただけなら、止めずに続ける
            let mut gone = midi.gone(&now);
            gone.retain(|n| self.played_ports.contains(n));
            let back = self
                .lost_ports
                .iter()
                .any(|l| !midi.is_open(l) && now.iter().any(|(n, _)| n == l));
            self.play_ports_changed(gone, back, midi.changed(&now));
        } else if midi.changed(&now) {
            log::info!("MIDI devices changed");
            self.reopen_midi();
            // 音源をつないだ・外した・ほかの機種にした
            self.kits.check();
        }
    }

    /// 演奏中に調べた MIDI の機器のようす。`gone` は外れた、叩いていた機器、`back` は外れていた機器がまた見える、
    /// `changed` はそのほかも含めて並びが変わった
    fn play_ports_changed(&mut self, gone: Vec<String>, back: bool, changed: bool) {
        let paused = matches!(&self.screen, Screen::Play(p, _) if p.paused());
        let reopen = if changed {
            // 使っていない機器をつないだだけなら、開き直すあいだの打撃を落とさないよう、止めたときまで待つ
            self.reopen_tries = REOPEN_TRIES;
            paused || back || !gone.is_empty()
        } else {
            // つなぎ直した機器を開けなかった（OS の用意がまだなど）なら、何度か開いてみる
            back && self.reopen_tries > 0
        };
        if !reopen {
            return;
        }
        self.reopen_tries = self.reopen_tries.saturating_sub(1);
        log::info!("MIDI devices changed during play");
        self.pads_again |= self.pads_live || self.pad_wait.is_some();
        self.reopen_midi();
        self.kits.check();
        let inputs = self.play_inputs();
        if let Screen::Play(play, _) = &mut self.screen {
            play.set_inputs(inputs);
        }
        if !gone.is_empty() {
            log::info!("lost {gone:?} during play");
            self.lost_ports.extend(gone);
            if self.can_auto_pause() {
                self.open_pause();
            }
        }
        // つなぎ直して開けたもの
        let midi = &self.midi;
        let (again, lost) = std::mem::take(&mut self.lost_ports)
            .into_iter()
            .partition(|l| midi.as_ref().is_some_and(|m| m.is_open(l)));
        self.lost_ports = lost;
        if let Some(names) = port_names(&again) {
            self.toast_for(
                tf!("{names} connected", "{names} がつながりました"),
                PORT_TOAST_FOR,
            );
        }
    }

    /// MIDI のポートごとの名前と割り当て（演奏に渡す）
    fn play_inputs(&self) -> Vec<(String, MidiProfile)> {
        self.ports()
            .iter()
            .map(|p| p.name.clone())
            .zip(inputs::profiles(&self.config, self.ports()))
            .collect()
    }

    /// レーンを叩くキー
    fn key_lane(&self, code: KeyCode) -> Option<DrumLane> {
        self.keys.iter().find(|(k, _)| *k == code).map(|(_, l)| *l)
    }

    /// カーソルを動かす（帯が動いて、半分を過ぎたところでカーソルが動く。音は送ったときに鳴らす）
    fn move_cursor(&mut self, delta: isize) {
        if self.songs.len() == 0 {
            return;
        }
        let delta = self.view.within_ends(delta, &self.songs);
        if self.view.push(delta) {
            self.sfx.play(Se::Move);
        }
    }

    /// 曲を始める。読み込みの画面から（特殊な音がある曲なら、設定に従って扱いを聞く）
    fn start(&mut self, path: PathBuf) {
        self.open_loading(path, None, true);
    }

    /// 読み込みの画面を開く。`practice` があれば区間の練習。
    /// 練習でなければ特殊な音を数え、`ask_kinds` で、全体の設定が聞き、この曲を「次から聞かずに」にしていなければ、
    /// 扱いを選ぶ板を出す（もう一度では聞かない）
    fn open_loading(&mut self, path: PathBuf, practice: Option<PracticeOptions>, ask_kinds: bool) {
        self.remember_place();
        self.save_unfinished();
        // 選曲で HH を叩いていた続きで、特殊な音の板を開き直さないように
        self.last_hh_us = None;
        let kinds = practice.is_none().then(|| {
            let asks = self.config.settings.flag(settings::ASK_SOUND_KINDS);
            let quiet = self.history.song_sound_kinds_quiet(&path);
            loading::KindAsk {
                ask: ask_kinds && asks && !quiet,
                dont_ask: asks.then_some(quiet),
                global: self.config.settings.kind_places(),
                song: self.history.song_sound_kinds(&path),
                use_chart: self.config.settings.flag(settings::CHART_EXTRA_LANES),
                look: kind_look::KindLook::from_choice(
                    self.config.settings.choice(settings::SPECIAL_NOTES),
                ),
                lanes: self.config.settings.extra_lane_count(),
            }
        });
        let difficulty = self.songs.difficulty_row(&path);
        // 音が無いときも、読み込みの画面が一瞬で消えないように少しは出す
        let wait = self.sfx.play_loading().max(MIN_LOADING);
        // 曲は別のスレッドで読む（画面のスレッドを止めない。読み込み中も Esc がすぐ効く）
        let settings = self.load_settings(&path);
        let job = {
            let path = path.clone();
            Job::spawn("chart loader", move || settings.load(&path, practice))
        };
        let mut loading = Loading::new(&path, difficulty, wait, job, kinds);
        loading.kit = self.switch_kit_for(&path);
        self.screen = Screen::Loading(Box::new(loading));
    }

    /// つないでいる音源の、この曲のキットを決めていれば、切り替え始める。読み込みの画面に出す
    /// 機種の名前とキットの名前を返す。決めていなければ、選んでいたあいだに切り替えたキットを前のキットに戻す
    fn switch_kit_for(&mut self, path: &std::path::Path) -> Option<(String, String)> {
        // 簡易設定で選んでいたキットは、ここで曲のキットか前のキットにする
        self.auditioning = false;
        let model = self.kits.model();
        let kit = model.and_then(|m| self.history.song_kit(path, m.key));
        let (Some(model), Some(kit)) = (model, kit) else {
            self.kits.apply(None);
            return None;
        };
        let name = module_kits::label(kit, self.kits.state().name(kit));
        self.kits.apply(Some(kit));
        Some((model.name.to_owned(), name))
    }

    /// 曲を読むのに使う設定（読むスレッドへ渡す）
    fn load_settings(&self, path: &std::path::Path) -> LoadSettings {
        LoadSettings {
            input_offset_ms: self.config.input_offset_ms,
            song_offset_ms: self.history.song_offset(path),
            drum_sounds: self.config.drum_sounds,
            rules: self.song_rules(path),
            inputs: self.play_inputs(),
        }
    }

    /// 譜面 `path` を遊ぶときの判定の決まり。読み込みの画面でこの曲に覚えた特殊な音の扱いがあればそれにする
    /// （そのときは譜面が決めた追加レーンより強い）
    fn song_rules(&self, path: &std::path::Path) -> Rules {
        let mut rules = self.rules();
        rules.auto_mix.faders =
            drum_mix::with_song(&rules.auto_mix.faders, &self.history.song_mix(path));
        let song = self.history.song_sound_kinds(path);
        if !song.is_empty() {
            let v = &self.config.settings;
            let places =
                sound_kinds::song_places(v.kind_places(), &song, None, false, v.extra_lane_count());
            rules.auto_kinds = places.auto_kinds();
            rules.extra_lanes = places.extra_lanes();
            rules.chart_extra_lanes = false;
        }
        rules
    }

    /// 譜面 `path` で使う特殊な音の扱い（この曲だけの扱い ＞ 譜面が決めた追加レーン `chart` ＞ 全部の曲の設定）
    fn song_kind_places(
        &self,
        path: &std::path::Path,
        chart: Option<dtx::ExtraLanes>,
    ) -> sound_kinds::KindPlaces {
        let v = &self.config.settings;
        sound_kinds::song_places(
            v.kind_places(),
            &self.history.song_sound_kinds(path),
            chart,
            v.flag(settings::CHART_EXTRA_LANES),
            v.extra_lane_count(),
        )
    }

    /// 判定の決まり（設定の表から）
    fn rules(&self) -> Rules {
        let v = &self.config.settings;
        Rules {
            // 開発用の DTXMANIAST_AUTOPLAY=1 なら全部
            auto: if self.autoplay {
                DrumLane::ALL.to_vec()
            } else {
                v.auto_lanes()
            },
            auto_kinds: v.auto_kinds(),
            extra_lanes: v.kind_places().extra_lanes(),
            chart_extra_lanes: v.flag(settings::CHART_EXTRA_LANES),
            extra_lane_count: v.extra_lane_count(),
            windows: v.hit_windows(false),
            pedal_windows: v.hit_windows(true),
            tight: v.flag(settings::TIGHT),
            gauge: GaugeRule {
                miss_factor: v.damage_factor(),
                risky: v.number(settings::RISKY) as u32,
                hazard: v.flag(settings::HAZARD),
            },
            // 左バスドラムに入力が無ければ、バスドラムで取れるように
            groups: v.lane_groups().for_inputs(
                inputs::lane_sources(&self.config, self.ports()).contains_key(&DrumLane::LBD),
            ),
            hit_sounds: HitSoundRule {
                pad_first: v.pad_sound_first(),
                muting_lp: v.flag(settings::MUTING_LP),
            },
            auto_mix: AutoMix {
                bgm: v.flag(settings::BGM_SOUND),
                shift_ms: v.number(settings::BGM_ADJUST) as f64,
                even_parts: v.flag(settings::EVEN_PARTS),
                even_song: v.flag(settings::EVEN_SONGS),
                faders: self.config.drum_faders(),
            },
            metronome: v.flag(settings::METRONOME),
            retake: true,
            snare: SnareRule {
                split: rim_look::RimLook::from_choice(v.choice(settings::RIM_GRAPHICS)).splits(),
                cross_rim_ok: v.flag(settings::CROSS_RIM_OK),
            },
            choke: game::ChokeMode::from_choice(v.choice(settings::CHOKE)),
            pick_chokes: v.flag(settings::PICK_CHOKES),
            ride_bell: bell_look::BellLook::from_choice(v.choice(settings::RIDE_BELL)).shows(),
        }
    }

    /// 曲をこのスレッドで読む（時間がかかる。演奏中のやり直しで使う）
    fn load_play(&self, path: &std::path::Path, practice: Option<PracticeOptions>) -> Result<Play> {
        let mut p = self.load_settings(path).load(path, practice)?;
        self.add_weak_band(&mut p);
        Ok(p)
    }

    /// 練習なら、苦手な小節の帯を記録から付ける（記録は画面のスレッドで読む）
    fn add_weak_band(&self, p: &mut Play) {
        if p.practice.is_none() {
            return;
        }
        let band = self
            .history
            .weak_map(&p.path, p.notes_per_measure(), None)
            .weakness;
        if let Some(pr) = p.practice.as_mut() {
            pr.band = band;
        }
    }

    /// 読み込んだ曲を鳴らし始め、演奏の画面にする
    fn enter_play(&mut self, mut play: Play) {
        // 読んでいるあいだに機器をつないだか外したかもしれない
        play.set_inputs(self.play_inputs());
        let difficulty = self.songs.difficulty_row(&play.path);
        play.set_chart_kinds(self.config.settings.chart_sound_kinds());
        self.prepare_pads(&play);
        play.begin();
        let lag = play_view::LagDigits::from_config(&self.config);
        let looks = play_view::Looks::from_settings(&self.config.settings);
        let mut view = PlayView::new(&play, difficulty, lag, looks);
        view.player.clone_from(&self.config.player_name);
        self.message = None;
        self.quick = None;
        // 譜面の音を切ったままだと、叩いても音が出ないわけが分からない。始めにしばらく知らせる
        if !play.drum_sounds {
            self.toast_for(
                tf!(
                    "Hit sounds: off ({HIT_SOUND_KEY_NAME} to toggle)",
                    "叩いた音: 鳴らさない（{HIT_SOUND_KEY_NAME} で切り替え）"
                ),
                HIT_SOUND_NOTICE_FOR,
            );
        }
        // 曲が鳴らないほうが困るので、上の知らせより先に
        if let Some(lost) = &play.lost_bgm {
            self.toast_for(lost_bgm_text(lost), LOST_BGM_NOTICE_FOR);
        }
        self.screen = Screen::Play(Box::new(play), Box::new(view));
    }

    /// 譜面の音で鳴らす特殊な音の音符があり、対応している音源をつないでいれば、その音符を叩くパッドの音を
    /// 消せるよう音源に用意を頼む（音量を読んで覚える）。用意ができたら [`Self::pump_pad_mute`] で予定を立てる
    fn prepare_pads(&mut self, play: &Play) {
        self.pad_wait = None;
        if std::mem::take(&mut self.pads_live) {
            self.kits.release_pads();
        }
        if play.replay().is_some() || !play.has_chart_kinds() {
            return;
        }
        let Some(model) = self.kits.model() else {
            return;
        };
        // 音源の MIDI 入力のポート（機種の名前のポート）の割り当て
        let ports = self.ports();
        let Some(i) = ports
            .iter()
            .position(|p| p.open && module_link::port_model(&p.name) == Some(model))
        else {
            log::info!("chart sounds: no MIDI input from the {}", model.name);
            return;
        };
        let profile = &inputs::profiles(&self.config, ports)[i];
        let targets: BTreeMap<u8, engine::input::Target> = profile
            .notes
            .keys()
            .filter_map(|&n| Some((n, profile.note_target(n)?)))
            .collect();
        let needed = play.chart_pad_notes(&targets);
        if needed.is_empty() {
            log::info!("chart sounds: no {} pad plays those notes", model.name);
            return;
        }
        self.pad_ticket += 1;
        log::info!(
            "chart sounds: asking the {} to get pads {needed:?} ready (request {})",
            model.name,
            self.pad_ticket
        );
        self.kits
            .prepare_pads(self.pad_ticket, targets.keys().copied().collect(), needed);
        self.pad_wait = Some(PadWait {
            ticket: self.pad_ticket,
            targets,
            asked: Instant::now(),
            units: None,
            late_logged: false,
        });
    }

    /// 演奏しているあいだ、譜面の音で鳴らす音符の前後で音源のパッドの音を消す・戻す（画面のフレームごと）。
    /// 演奏の画面でなくなったら全部戻す
    fn pump_pad_mute(&mut self) {
        // 演奏中に外れた音源をつなぎ直した
        if self.pads_again && self.kits.model().is_some() {
            self.pads_again = false;
            let screen = std::mem::replace(&mut self.screen, Screen::Select);
            if let Screen::Play(play, _) = &screen {
                self.prepare_pads(play);
            }
            self.screen = screen;
        }
        // 音源から届いた答え（前の曲に頼んだものは使わない）
        for (ticket, units) in self.kits.ready_pads() {
            match &mut self.pad_wait {
                Some(w) if w.ticket == ticket => w.units = Some(units),
                _ => log::info!(
                    "chart sounds: pads for an earlier play (request {ticket}) are not used"
                ),
            }
        }
        let Screen::Play(play, _) = &mut self.screen else {
            let waiting = self.pad_wait.take();
            if let Some(w) = &waiting
                && w.units.is_none()
            {
                log::info!(
                    "chart sounds: left the play before the pads were ready (request {})",
                    w.ticket
                );
            }
            if std::mem::take(&mut self.pads_live) || waiting.is_some() {
                self.kits.release_pads();
            }
            return;
        };
        if let Some(w) = &mut self.pad_wait {
            if w.units.is_some() {
                if let Some(PadWait {
                    targets,
                    units: Some(units),
                    ..
                }) = self.pad_wait.take()
                {
                    play.set_pad_units(targets, units);
                    self.pads_live = true;
                }
            } else if !w.late_logged && w.asked.elapsed() >= PAD_LATE {
                w.late_logged = true;
                log::warn!(
                    "chart sounds: the pads are not ready after {} s (request {})",
                    PAD_LATE.as_secs(),
                    w.ticket
                );
            }
        }
        if self.pads_live {
            self.kits.mute_pads(play.pad_changes());
        }
    }

    /// 叩いた音を鳴らして演奏しているあいだは、つないでいる音源のキット全体の音を消す（設定で選んでいれば）。
    /// 止めたとき・曲が終わったとき・演奏の画面を離れたときは戻す（音源へは変わったときだけ送る）
    fn pump_kit_mute(&mut self) {
        let on = match &self.screen {
            // 基礎練習は譜面の音が無い（叩いた音はいつも音源の音）
            Screen::Play(play, _) => {
                play.drum_sounds
                    && play.drill.is_none()
                    && play.replay().is_none()
                    && !play.paused()
                    && !play.finished()
                    && self.config.settings.flag(settings::MUTE_MODULE)
                    && self.kits.model().is_some()
            }
            _ => false,
        };
        self.kits.mute_kit(on);
    }

    /// 演奏中のやり直し。読み込みの画面を出さずにすぐ始める
    fn restart(&mut self, path: PathBuf, practice: Option<PracticeOptions>) {
        self.save_unfinished();
        // 前の曲の音を止めてから読む
        self.screen = Screen::Select;
        match self.load_play(&path, practice) {
            Ok(p) => self.enter_play(p),
            Err(e) => self.load_failed(&e),
        }
    }

    fn load_failed(&mut self, e: &anyhow::Error) {
        log::error!("{e:#}");
        self.sfx.stop_loading();
        self.message = Some(tf!("Could not load: {e:#}", "読み込めませんでした: {e:#}"));
        self.go_to_select();
    }

    /// 読み込みの画面を進める。読み終えた曲を受け取り、音が鳴り終えたら演奏へ
    fn pump_loading(&mut self) {
        // Esc でやめてシャッターを閉じているあいだは、読み終えても演奏へ移らない
        if self.after_close.is_some() {
            return;
        }
        let Screen::Loading(l) = &mut self.screen else {
            return;
        };
        let was_open = l.board_open();
        l.pump_kinds();
        if !was_open && l.board_open() {
            // 選ぶ板が出たら、少しのあいだパッドを受け付けない（読み込みの前に叩いた続きで決めないように）
            self.track_scene();
        }
        let Screen::Loading(l) = &mut self.screen else {
            return;
        };
        match l.take_result() {
            Some(Ok(mut p)) => {
                self.add_weak_band(&mut p);
                if let Screen::Loading(l) = &mut self.screen {
                    l.play = Some(Box::new(p));
                }
            }
            Some(Err(e)) => {
                self.load_failed(&e);
                return;
            }
            None => {}
        }
        // V51 のキットを切り替えていれば、鳴る音が変わるまで待つ（長くても MAX_WAIT まで）
        let kit_ready = |l: &Loading| {
            l.kit.is_none() || l.elapsed() >= module_kits::MAX_WAIT || self.kits.state().settled()
        };
        if let Screen::Loading(l) = &self.screen
            && l.done()
            && kit_ready(l)
            && let Screen::Loading(l) = &mut self.screen
            && let Some(mut p) = l.play.take()
        {
            // 読み込みの画面の板で選んだ扱いか、この曲で使う扱いにする（変えていなければ何もしない）
            let chosen = l.chosen.take();
            let places = match chosen {
                Some(c) => {
                    let v = &self.config.settings;
                    sound_kinds::song_places(v.kind_places(), &c, None, false, v.extra_lane_count())
                }
                None => self.song_kind_places(&p.path, p.chart_extra_lanes),
            };
            p.set_kind_places(&places.auto_kinds(), places.extra_lanes());
            self.enter_play(*p);
        }
    }

    /// ゲージが尽きたら途中で終わるか（設定に無ければ上流と同じく終わる）
    fn stage_failed_enabled(&self) -> bool {
        self.config.stage_failed()
    }

    /// 演奏中に設定を変えたことを知らせる
    fn toast(&mut self, text: String) {
        self.toast_for(text, TOAST_FOR);
    }

    /// 演奏中に `time` のあいだ知らせを出す
    fn toast_for(&mut self, text: String, time: Duration) {
        self.toast = Some((text, Instant::now() + time));
    }

    /// 練習メニューを選曲画面に開く。`previous` があればその区間とつなぎ方を選んでおく。
    /// `finished` は今終えた練習（クリアしたら次の苦手な所を選んでおく）
    fn open_setup(
        &mut self,
        path: PathBuf,
        previous: Option<PracticeOptions>,
        finished: Option<Finished>,
    ) {
        if !matches!(self.screen, Screen::Select) {
            self.save_unfinished();
            self.go_to_select();
        }
        match PracticeSetup::load(&path, &self.history, previous, self.config.practice_prefs()) {
            Ok(s) => {
                self.message = None;
                // 同じ曲の練習から戻ってきたなら、苦手な所は前と同じ並びで出す
                let spots = self
                    .menu_spots
                    .take()
                    .filter(|(p, _)| *p == path)
                    .map(|(_, v)| v);
                let menu = PracticeMenu::new(s, spots, finished);
                self.menu_spots = Some((path.clone(), menu.spots().to_vec()));
                self.menu = Some(Box::new(menu));
                self.sfx.preview(None);
                let auto = self.song_rules(&path).auto_mix;
                self.section_audio.prepare(&path, self.sfx.rate(), auto);
            }
            Err(e) => {
                log::error!("{e:#}");
                self.message = Some(tf!("Could not load: {e:#}", "読み込めませんでした: {e:#}"));
            }
        }
    }

    /// 練習メニューを操作する
    fn menu_input(&mut self, input: MenuInput) {
        let Some(m) = &mut self.menu else {
            return;
        };
        let r = m.input(input);
        self.menu_response(r);
    }

    /// 練習メニューの操作の結果：音を鳴らし、決めごとを覚え、閉じるか練習を始める
    fn menu_response(&mut self, r: practice_menu::Response) {
        let Some(m) = &self.menu else {
            return;
        };
        if let Some(se) = r.se {
            self.sfx.play(se);
        }
        // 区間のほかの決めごとは次の練習でも使う
        let prefs = m.setup.prefs();
        if prefs != self.config.practice_prefs() {
            self.config.set_practice_prefs(prefs);
            self.config.save();
        }
        match r.done {
            Some(Done::Start(o)) => {
                let path = m.setup.path.clone();
                self.menu = None;
                // 曲の音は残す（練習から戻ったら、すぐ流せるように）
                self.section_audio.stop(&mut self.sfx);
                self.start_practice(path, o);
            }
            Some(Done::Close) => self.close_menu(),
            None => {}
        }
    }

    /// 練習メニューを閉じて選曲に戻る
    fn close_menu(&mut self) {
        self.menu = None;
        self.menu_spots = None;
        self.section_audio.forget(&mut self.sfx);
    }

    /// 結果の画面の HH（キーボードは V）：今遊んだプレイのリプレイへ
    fn result_replay(&mut self) {
        if self.after_close.is_some() {
            return;
        }
        let Screen::Result(o, _) = &self.screen else {
            return;
        };
        let Some(session) = o.session_id.filter(|_| o.plain()) else {
            return;
        };
        self.sfx.play(Se::Decide);
        self.close_then(AfterClose::Replay(session), Duration::ZERO);
    }

    /// 選曲のランキングを、選んでいる譜面のものにする（曲を止めて少し待ってから記録を読む）
    fn refresh_ranking(&mut self) {
        let chart = self.songs.selected_chart();
        if self.ranking.is_for(chart.as_deref()) {
            return;
        }
        if !self.view.settled_for(&self.songs, RANKING_WAIT) {
            self.ranking.moving();
            return;
        }
        let (entries, hash, level) = match &chart {
            Some(path) => {
                // 今回のプレイが下の方の順位でも、そこまでは読む（ランキングの一番下の枠に出す）
                let latest = self.ranking.latest();
                let place = latest.and_then(|id| self.history.ranking_place(path, id));
                (
                    self.history
                        .ranking(path, RANKING_LIMIT.max(place.unwrap_or(0))),
                    std::fs::read(path).ok().map(|b| records::chart_hash(&b)),
                    self.songs.chart_label(path),
                )
            }
            None => (Vec::new(), None, String::new()),
        };
        self.ranking.load(chart, level, entries, hash);
    }

    /// 選曲で選んでいる曲に、つないでいる音源で決めたキット（機種の名前と、キットの番号と名前）。
    /// 決めていないか、対応している音源をつないでいなければ None
    fn select_kit_label(&mut self) -> Option<(&'static str, String)> {
        let model = self.kits.model()?;
        let chart = self.songs.selected_chart();
        let key = (chart, model.key);
        if self.select_kit.0.as_ref() != Some(&key) {
            let kit = key
                .0
                .as_deref()
                .and_then(|p| self.history.song_kit(p, model.key));
            self.select_kit = (Some(key), kit);
        }
        let kit = self.select_kit.1?;
        let label = module_kits::label(kit, self.kits.state().name(kit));
        Some((model.name, label))
    }

    /// ランキングで選んだ記録の音を鳴らし、リプレイを開く（リプレイの無い記録なら、わけを知らせる）
    fn ranking_done(&mut self, se: Option<Se>, picked: Option<ranking_view::Picked>) {
        use ranking_view::Picked;
        if let Some(se) = se {
            self.sfx.play(se);
        }
        match picked {
            Some(Picked::Replay(session)) => {
                self.sfx.preview(None);
                self.close_then(AfterClose::Replay(session), Duration::ZERO);
            }
            Some(Picked::ScoreOnly) => self.toast_for(
                t(
                    "Imported records are scores only, so there's no replay to watch",
                    "引き継いだ記録はスコアだけなので、リプレイはありません",
                )
                .to_owned(),
                Duration::from_secs(3),
            ),
            Some(Picked::Delete(session)) => {
                let Some(what) = self.ranking.describe(session) else {
                    return;
                };
                self.sfx.play(Se::Change);
                self.confirm = Some(Confirm {
                    action: Guarded::DeletePlay(session),
                    screen: std::mem::discriminant(&self.screen),
                    question: t("Delete this record?", "この記録を消しますか？").to_owned(),
                    note: tf!(
                        "{what}. Its replay goes too, and this can't be undone.",
                        "{what}。リプレイも消え、元には戻せません。"
                    ),
                });
            }
            None => {}
        }
    }

    /// 記録したプレイのリプレイを開く（シャッターを閉じたあと。譜面と音を読むあいだ画面は止まる）。
    /// 閉じたら、結果の画面から来たならその結果へ、一覧から来たなら一覧へ戻る
    fn open_replay(&mut self, session: i64) {
        let back = match std::mem::replace(&mut self.screen, Screen::Select) {
            Screen::Result(o, v) => Some(Back::Result(o, v)),
            other => {
                self.screen = other;
                Some(Back::Select)
            }
        };
        let Some(back) = back else {
            self.go_to_select();
            return;
        };
        match self.load_replay(session) {
            Ok((mut play, when)) => {
                let difficulty = self.songs.difficulty_row(&play.path);
                play.begin();
                let lag = play_view::LagDigits::from_config(&self.config);
                let looks = play_view::Looks::from_settings(&self.config.settings);
                let mut view = PlayView::new(&play, difficulty, lag, looks);
                view.player.clone_from(&self.config.player_name);
                self.quick = None;
                let run = ReplayRun::new(Box::new(play), Box::new(view), back, &when);
                self.screen = Screen::Replay(Box::new(run));
                self.shutter.open(shutter::OPEN_DELAY);
            }
            Err(e) => {
                log::error!("{e:#}");
                self.return_to(back);
                self.toast(tf!(
                    "Could not open the replay: {e:#}",
                    "リプレイを開けませんでした: {e:#}"
                ));
            }
        }
    }

    /// 記録から、プレイ `session` を遊んだときの決まりで読み直す。返すのは再生する曲と、遊んだ日時
    fn load_replay(&self, session: i64) -> Result<(Play, String)> {
        let rec = self.history.play_takes(session).with_context(|| {
            t(
                "This play is not in the records",
                "このプレイは記録にありません",
            )
        })?;
        let recorded = replay::RecordedRules::parse(&rec.settings);
        let path = PathBuf::from(&rec.chart_path);
        let mut rules = self.rules();
        recorded.apply(&mut rules);
        // 音の鳴らし方は今の設定（ドラムの音のバランスはこの曲のもの）
        rules.auto_mix.faders = self.song_rules(&path).auto_mix.faders;
        let play = Play::load_replay(&path, &rules, &rec)?;
        Ok((play, replay_view::when_label(rec.entry.started_at)))
    }

    /// リプレイを閉じて、来た画面へ戻る（シャッターを閉じたあと）
    fn leave_replay(&mut self) {
        match std::mem::replace(&mut self.screen, Screen::Select) {
            // 再生している曲はここで捨てる（音も止まる）
            Screen::Replay(run) => self.return_to(run.into_back()),
            other => self.screen = other,
        }
    }

    /// リプレイから戻る
    fn return_to(&mut self, back: Back) {
        match back {
            Back::Result(o, v) => {
                self.screen = Screen::Result(o, v);
                self.shutter.open(shutter::OPEN_DELAY);
            }
            Back::Select => self.go_to_select(),
        }
    }

    /// リプレイのパッドとキー
    fn replay_input(&mut self, lane: DrumLane) {
        if self.after_close.is_some() {
            return;
        }
        let Screen::Replay(run) = &mut self.screen else {
            return;
        };
        match lane {
            DrumLane::CY => run.toggle(),
            DrumLane::HT | DrumLane::LT => {
                if let Some(se) = run.step(if lane == DrumLane::HT { -1 } else { 1 }) {
                    self.sfx.play(se);
                }
            }
            // 今見ている所を区間練習（練習メニューに区間を選んでおく）
            DrumLane::RD => {
                let (path, section) = (run.play.path.clone(), run.section());
                let options = self.practice_options(section);
                self.sfx.play(Se::Decide);
                self.close_then(AfterClose::Setup(path, Some(options), None), Duration::ZERO);
            }
            DrumLane::LC => {
                self.sfx.play(Se::Cancel);
                self.close_then(AfterClose::LeaveReplay, Duration::ZERO);
            }
            _ => {}
        }
    }

    /// 区間 `section` を、設定に残したほかの決めごとで練習する。前に「曲を通して」を選んでいても、区間を選んで
    /// 練習するときは段をのぼる
    fn practice_options(&self, section: engine::practice::Section) -> PracticeOptions {
        use engine::practice_way::Way;
        let p = self.config.practice_prefs();
        PracticeOptions {
            section,
            style: p.style,
            rule: p.rule,
            speed: p.speed,
            pitch: p.pitch,
            metronome: p.metronome,
            step_laps: p.step_laps,
            time_box_s: None,
            way: match p.way {
                Way::Through => Way::Climb,
                way => way,
            },
            part: p.part,
            build: p.build,
            hide: p.hide,
            stops: engine::practice_way::Stops::default(),
        }
    }

    /// 区間の練習を始める
    fn start_practice(&mut self, path: PathBuf, options: PracticeOptions) {
        self.open_loading(path, Some(options), false);
    }

    /// 曲（練習）を終える。結果の画面へ。`at_ms`（曲の時刻）があればそこでやめたことにする
    fn finish_play(&mut self, at_ms: Option<f64>) {
        self.quick = None;
        let Screen::Play(p, view) = &self.screen else {
            return;
        };
        let end_ms = at_ms.unwrap_or_else(|| p.now_ms());
        let finish = view.finish(p, end_ms);
        let practice = p.practice.is_some();
        // 練習の「曲を通して」は普通の演奏と同じように出すが、選んだ速度の演奏どうしでだけくらべる
        let through = p.through.map(|o| o.speed.first_speed());
        let drill = p.drill.as_ref().map(|d| (d.run.drill.id, d.run.lefty));
        // 基礎練習の最高は、今回を残す前の記録（同じ手順）と比べる
        let best_before = drill.and_then(|k| self.history.drill_records().get(&k)?.best);
        // 練習を途中でやめたときも結果は出す（記録は「最後まで遊んでいない」として残す）
        let cleared = p.finished();
        let session = self
            .history
            .save(p, Some(play_score(&finish, cleared)), end_ms);
        // 叩いて分かったいつもの強さを、次にアプリを開いたときのために残す
        if self.config.set_usual_velocities(&touch::learned()) {
            self.config.save();
        }
        // 選曲に戻ったら、ランキングに今回のプレイを出す
        self.ranking.set_latest(session);
        let stats = self.history.chart_stats();
        // New Record と前回のベストのバーは、今回より前のプレイと比べる。自動で叩くレーンがあるときと、
        // 早送りか巻き戻しをしたとき、「曲を通して」では比べない
        let best = if p.has_auto() || p.skipped() || through.is_some() {
            None
        } else {
            self.history.best_score(&p.path, session)
        };
        let mut outcome = p.outcome();
        outcome.session_id = session;
        if let Some(d) = outcome.drill.as_mut() {
            d.best_before = best_before;
        }
        // 今日のメニューの 1 つなら、終えた印を付けて、結果の画面に進み具合を出す
        if let Some(tp) = self.today.as_mut()
            && let Some(i) = tp.current
        {
            let same = match &tp.plan.steps[i].task {
                today::Task::Drill(run) => outcome.drill.as_ref().is_some_and(|d| d.run == *run),
                today::Task::Song { pick, .. } => {
                    outcome.practice.is_some() && outcome.path == pick.path
                }
            };
            if same {
                let completed = match &outcome.practice {
                    Some(o) => o.cleared || o.timed_out,
                    None => cleared,
                };
                if completed {
                    tp.done[i] = true;
                }
                outcome.today = Some(tp.mark(i));
            } else {
                tp.current = None;
            }
        }
        if !practice && drill.is_none() {
            let weak = if through.is_some() {
                history::weak_in_this_play(&outcome.results, &outcome.notes_per_measure)
            } else {
                let weak = self.history.weak_map(
                    &outcome.path,
                    &outcome.notes_per_measure,
                    Some(&outcome.results),
                );
                outcome.overcome = self.history.check_overcome(
                    &outcome.path,
                    outcome.started_at,
                    &outcome.notes_per_measure,
                    &outcome.results,
                    &weak,
                );
                weak
            };
            outcome.weak = Some(weak);
            outcome.tendencies = self.history.tendencies();
            // 今回のプレイも入れて、補正のおすすめを出す
            let charts = self.songs.song_charts(&outcome.path);
            let advice = self.history.lag_advice(
                &charts,
                (self.config.input_offset_ms, p.song_offset_ms),
                self.config.calibrated_at,
            );
            outcome.lag = Some(LagResult {
                charts,
                advice,
                applied: None,
                swapped: self.config.show_lag_time_color == 1,
            });
        }
        let lag_counts = self
            .config
            .show_lag_hit_count
            .then_some(self.config.show_lag_time_color == 1);
        let whole = cleared && !practice && drill.is_none();
        let compare = match (&best, through) {
            _ if !whole => None,
            (Some(b), _) => {
                let earlier = self
                    .history
                    .cleared_rates(&p.path, session, Compare::PLAYS - 1);
                Some(Compare::new(finish.rate, b.rate, &earlier))
            }
            (None, Some(percent)) if !p.has_auto() => {
                let earlier = self.history.through_rates(&p.path, percent, session);
                Some(Compare::at_speed(percent, finish.rate, &earlier))
            }
            (None, _) => None,
        };
        let mut view = ResultView::new(ResultInfo {
            player: self.config.player_name.clone(),
            title: outcome.title.clone(),
            artist: outcome.artist.clone(),
            preimage: p.preimage.clone(),
            level: outcome.level,
            tally: outcome.tally.clone(),
            notes: outcome.notes,
            practice,
            through,
            drill: drill.is_some(),
            cleared: whole,
            finish,
            best,
            compare,
            lag_counts,
        });
        if !practice && drill.is_none() {
            let layout = lane_layout::Layout::from_settings(&self.config.settings);
            view.detail = Detail::new(&outcome, &layout);
        }
        self.screen = Screen::Result(Box::new(outcome), Box::new(view));
        self.songs.set_stats(stats);
    }

    /// 遊んでいる途中の曲があれば、最後まで行かずに終える。普通のプレイを途中でやめたら、記録には残さない
    /// （残すのは遊んだ時間だけ。スコアは最後まで遊んだときに出るもの）。STAGE FAILED で中断したプレイは、
    /// 苦手な所を出すのに使うので残す（ランキングには出さない）。区間練習と基礎練習は、叩き終えた分を残す
    fn save_unfinished(&mut self) {
        let Screen::Play(p, view) = &self.screen else {
            return;
        };
        let failed_ms = view.frozen_ms();
        let now = failed_ms.unwrap_or_else(|| p.now_ms());
        let session = if p.plain() && failed_ms.is_none() {
            self.history.save_time(p, now, None);
            None
        } else {
            let finish = view.finish(p, now);
            self.history.save(p, Some(play_score(&finish, false)), now)
        };
        self.ranking.set_latest(session);
        self.songs.set_stats(self.history.chart_stats());
    }

    fn add_song_dir(&mut self, dir: PathBuf) {
        if self.config.add_song_dir(dir) {
            self.config.save();
        }
        rescan_songs(&mut self.songs, &self.config);
    }

    /// 設定で ON なら、いましていることを Discord に出す
    fn tell_discord(&mut self) {
        if self.discord_at.elapsed() < DISCORD_EVERY {
            return;
        }
        self.discord_at = Instant::now();
        let on = self.config.settings.flag(settings::DISCORD);
        let activity = on.then(|| self.activity());
        self.discord.set(activity);
    }

    /// Discord に出す、いましていること（出すのは曲名と難易度まで）
    fn activity(&self) -> discord::Activity {
        let line = |(title, row, level): (&str, usize, Option<f64>)| {
            discord::song_line(title, play_view::difficulty_name(row), level)
        };
        let of = |play: &Play, view: &PlayView| line((&play.title, view.difficulty, play.level));
        let playing = t("Playing", "演奏中");
        let drills = t("Practicing drills", "基礎練習中");
        let (details, state, end_ms) = match &self.screen {
            Screen::Play(play, view) => {
                if let Some(d) = &play.drill {
                    (drill::name(d.run.drill).to_owned(), drills, None)
                } else if play.practice.is_some() {
                    let state = t("Practicing a section", "区間練習中");
                    (of(play, view), state, None)
                } else if play.paused() {
                    (of(play, view), t("Paused", "一時停止中"), None)
                } else {
                    let left = (play.end_ms - play.now_ms()).max(0.0) as i64;
                    let end = discord::unix_ms() + left;
                    let state = if play.through.is_some() {
                        t("Practicing the full song", "曲を通して練習中")
                    } else {
                        playing
                    };
                    (of(play, view), state, Some(end))
                }
            }
            Screen::Loading(l) => (line(l.song()), playing, None),
            Screen::Result(_, view) => match view.song() {
                Some(song) => (
                    line(song),
                    t("Checking the results", "結果を見ています"),
                    None,
                ),
                None => (String::new(), drills, None),
            },
            Screen::Replay(r) => {
                let state = t("Watching a replay", "リプレイを見ています");
                (of(&r.play, &r.view), state, None)
            }
            Screen::Drills(_) => (String::new(), drills, None),
            Screen::Select => {
                let state = t("Choosing a song", "曲を選んでいます");
                (String::new(), state, None)
            }
            // タイトルや設定では、遊んでいる時間だけ
            _ => (String::new(), "", None),
        };
        discord::Activity {
            details,
            state: state.to_owned(),
            end_ms,
        }
    }

    /// 届いた MIDI をすべて処理し、時間を進める
    fn pump(&mut self) {
        self.tell_discord();
        // ほかの DTXMania を探し終えたら、まだ引き継ぐ画面を見せていなければタイトルで知らせる
        if self.import.poll() {
            let first = self.import.sources().first().map(nx::Source::title);
            if !self.config.import_offered {
                self.title.set_found(first);
            }
        }
        // 曲を探し終えたら、譜面の隣の NX の score.ini をまだなら記録に引き継ぐ
        if self.songs.poll() {
            if self.history.import_nx_scores(&self.songs.library) > 0 {
                self.songs.set_stats(self.history.chart_stats());
            }
            if std::mem::take(&mut self.rescanning_for_add) {
                self.reveal_ready = self.jump_to.is_some();
            }
        }
        self.poll_adder();
        if self.reveal_ready && self.can_reveal() {
            self.reveal_ready = false;
            self.show_added_song();
        }
        self.check_ports();
        self.kits
            .set_quiet(matches!(self.screen, Screen::Play(..) | Screen::Loading(_)));
        // 簡易設定で選んでいたキットは、閉じたら前のキットに戻す
        if self.auditioning && self.quick.is_none() {
            self.auditioning = false;
            self.kit_demo.stop(&mut self.sfx, &self.kits);
            self.kits.end_audition();
        }
        self.pump_kit_demo();
        self.pump_pad_mute();
        self.pump_kit_mute();
        // ドラムの音のバランスの画面は、選曲（簡易設定）か設定の画面の上だけ
        if self.mixer.is_some() && !matches!(self.screen, Screen::Select | Screen::Config(..)) {
            self.close_mixer();
        }
        if let Some(m) = &mut self.mixer {
            m.update(&mut self.sfx);
        }
        if self.reader.is_some() && !matches!(self.screen, Screen::Title | Screen::Config(..)) {
            self.reader = None;
        }
        // つないでいる音源の機種が分かった・変わったら、この曲のキットをその機種のものに読み直す
        let kit_for = self.kits.model().map(|m| m.key);
        if let Some(t) = &mut self.timing
            && t.kit_for != kit_for
        {
            t.kit = kit_for
                .zip(t.charts.first())
                .and_then(|(k, p)| self.history.song_kit(p, k));
            t.kit_for = kit_for;
        }
        let mut assigned = None;
        let closing = self.after_close.is_some();
        // 届いた MIDI を読み、見張りに見せてから、いまの画面へ渡す
        let received: Vec<(midi::RawMidi, Vec<MidiMessage>)> = match &self.midi {
            Some(midi) => midi
                .drain()
                // 試しのフレーズで V51 に送ったノートが返ってきたものは、叩いたものとしない
                .filter(|raw| !module_kits::is_echo(&raw.bytes, raw.arrival_us))
                .map(|raw| {
                    let msgs = MidiMessage::parse_all(&raw.bytes);
                    for m in &msgs {
                        if matches!(m, MidiMessage::NoteOn { velocity: 1.., .. })
                            && !self.played_ports.contains(midi.name(raw.port))
                        {
                            self.played_ports.insert(midi.name(raw.port).to_owned());
                        }
                        self.monitor.observe(
                            raw.port,
                            midi.name(raw.port),
                            m,
                            self.menu_inputs.get(raw.port).map(Normalizer::profile),
                        );
                        // ハイハットのペダルは、どの画面にいても追う（踏んだまま演奏を始めても沈めて見せる）
                        if let Some(v) = self
                            .menu_inputs
                            .get(raw.port)
                            .and_then(|n| n.pedal_value(m))
                        {
                            if self.pedals.len() <= raw.port {
                                self.pedals.resize(raw.port + 1, PedalHold::default());
                            }
                            self.pedals[raw.port].feed(v);
                        }
                    }
                    (raw, msgs)
                })
                .collect(),
            None => Vec::new(),
        };
        let paused_panel = self.quick.is_some();
        // パッドを叩いている間と遊んでいる間は、画面を消さない
        let now = Instant::now();
        let hit = received.iter().any(|(_, msgs)| {
            msgs.iter()
                .any(|m| matches!(m, MidiMessage::NoteOn { velocity, .. } if *velocity > 0))
        });
        if hit {
            self.awake.hit(now);
            // 選曲の操作の説明は、最後に使ったほう（パッドかキーボード）の名前で出す
            self.view.by_pads = true;
        }
        let playing = match &self.screen {
            Screen::Play(..) => !paused_panel,
            Screen::Loading(_) | Screen::Replay(_) => true,
            _ => false,
        };
        self.awake.update(playing, now);
        self.track_scene();
        let checking = !closing && self.checking();
        if checking {
            self.feed_check(&received);
        }
        let mut early_lc: Vec<MenuHit> = Vec::new();
        // パッドで操作する画面にいる
        let mut menus = false;
        let found = !closing && self.hear_guide(&received);
        match &mut self.screen {
            // シャッターを閉じているあいだは叩いても何もしない（演奏をやめたあとの音符も数えない）
            _ if closing => {}
            // 機種の表のとおりか叩いて確かめているあいだは、パッドで設定の画面を動かさない
            _ if checking => {}
            // 初めての案内で、叩かれた機器を見つけたところ
            _ if found => {}
            // 案内に重ねて、パッドを順に叩いて割り当てているところ
            Screen::Welcome(..) if self.quick.as_ref().is_some_and(|q| q.wants_raw()) => {
                if let (Some((port, note)), Some(q)) = (first_note(&received), &mut self.quick) {
                    assigned = Some(q.pad_hit(port, note));
                }
            }
            // 一時停止の板を開いているあいだは、パッドで板を操作する
            Screen::Play(play, _) if !paused_panel => {
                // 最初の叩く音符の少し前までは、LC を 2 回で間違えて始めた曲から戻れる（back_out）
                let early = play.before_first_note();
                for (raw, msgs) in &received {
                    play.on_midi(raw, msgs);
                    let Some(input) = self.menu_inputs.get_mut(raw.port).filter(|_| early) else {
                        continue;
                    };
                    let port = self.midi.as_ref().map_or("", |m| m.name(raw.port));
                    for &m in msgs {
                        if let Some(InputEvent::Hit {
                            lane: Some(lane @ DrumLane::LC),
                            host_us,
                            pad,
                            velocity,
                            ..
                        }) = input.feed(m, raw.arrival_us)
                        {
                            early_lc.push(MenuHit::new(port, lane, pad, velocity, host_us));
                        }
                    }
                }
            }
            // 開発者メニューで MIDI を記録しているあいだは、届いたものを全部渡す（パッドで操作しない）
            Screen::Dev(view, _) if view.wants_midi() => {
                for (raw, _) in &received {
                    view.feed_midi(raw);
                }
            }
            Screen::Config(view, _) if view.wants_raw() => {
                // パッドの割り当て：叩いたノートを、叩いた機器の割り当てにする
                if let Some((port, note)) = first_note(&received) {
                    assigned = Some(view.pad_hit(port, note));
                }
            }
            _ => {
                menus = true;
                // シンバルを握った（拾ったチョークを確かめる画面で使う）
                let mut grips: Vec<(DrumLane, i64)> = Vec::new();
                for (raw, msgs) in &received {
                    let Some(input) = self.menu_inputs.get_mut(raw.port) else {
                        continue;
                    };
                    let port = self.midi.as_ref().map_or("", |m| m.name(raw.port));
                    for &m in msgs {
                        match input.feed(m, raw.arrival_us) {
                            Some(InputEvent::Hit {
                                lane: Some(lane),
                                host_us,
                                pad,
                                velocity,
                                ..
                            }) => self
                                .menu_pads
                                .push(MenuHit::new(port, lane, pad, velocity, host_us)),
                            Some(InputEvent::Choke {
                                lane: Some(lane),
                                host_us,
                                ..
                            }) => grips.push((lane, host_us)),
                            _ => {}
                        }
                    }
                }
                for (lane, at) in grips {
                    self.on_menu_grip(lane, at);
                }
            }
        }
        if menus {
            for hit in self.menu_pads.ready(host_us()) {
                self.on_menu_pad(hit);
            }
        } else {
            self.menu_pads.clear();
        }
        for hit in early_lc {
            if self.hard_enough(hit) {
                self.back_out(hit.at_us);
            }
        }
        self.tick_check();
        if let Screen::Config(view, _) = &mut self.screen
            && !closing
            && let Some(r) = view.tick()
        {
            assigned.get_or_insert(r);
        }
        if matches!(self.screen, Screen::Welcome(..))
            && let Some(r) = self.quick.as_mut().and_then(|q| q.tick())
        {
            assigned.get_or_insert(r);
        }
        if let Some(r) = assigned {
            self.config_response(r);
        }
        self.settle_guide_panel();
        if let Screen::Dev(view, _) = &mut self.screen
            && let Some(se) = view.tick()
        {
            self.sfx.play(se);
        }
        if let Screen::Sync(view, _) = &mut self.screen
            && !closing
            && let Some(se) = view.tick()
        {
            self.sfx.play(se);
        }
        self.pump_loading();
        self.pump_title();
        if let Screen::Result(_, view) = &mut self.screen {
            for se in view.due_sounds() {
                self.sfx.play(se);
            }
            if let Some(r) = &mut view.review {
                r.pump(&mut self.sfx);
            }
        }
        let reviewing = matches!(&self.screen, Screen::Result(_, v) if v.review.is_some());
        if self.reviewing_chokes && !reviewing {
            self.sfx.stop_section();
        }
        self.reviewing_chokes = reviewing;
        self.capture_new_record();
        let stage_failed = self.stage_failed_enabled();
        let mut failed_out = false;
        let mut finished = false;
        // セットの合間で「やめる」を選んだ（その時刻）
        let mut quit_at = None;
        // 練習で 1 周叩かなかった（一時停止の板を出す）
        let mut rested = false;
        let lp_held = self.lp_held();
        if let Screen::Play(play, view) = &mut self.screen
            && !closing
        {
            // 踏んでいる間は左ペダルを沈めたままにする（リプレイは記録どおりに叩くので、今の足は見せない）
            view.hold_pad(DrumLane::LP, lp_held && play.replay().is_none());
            if view.frozen_ms().is_some() {
                // STAGE FAILED の途中は譜面を進めない
                failed_out = view.failure_done();
            } else {
                // 判定の線より上に見えている時間
                play.view_ahead_ms = play_view::view_ahead_ms(self.config.scroll_px_per_ms);
                play.update();
                for e in play.take_practice_events() {
                    match e {
                        game::PracticeEvent::StepUp => self.sfx.play(Se::Decide),
                        game::PracticeEvent::Cleared => self.sfx.play(Se::StageClear),
                        game::PracticeEvent::Finished { at_ms } => quit_at = Some(at_ms),
                        game::PracticeEvent::Rest => rested = true,
                    }
                }
                view.feed(play);
                if stage_failed
                    && play.practice.is_none()
                    && play.drill.is_none()
                    && play.through.is_none()
                    && !play.skipped()
                    && view.gauge_empty()
                {
                    // 上流と同じく、音を止めて STAGE FAILED を出し、選曲に戻る
                    view.start_failure(play.view_ms(self.config.visual_offset_ms));
                    play.silence();
                    self.sfx.play(Se::StageFailed);
                } else {
                    finished = play.finished();
                }
            }
        }
        if let Screen::Replay(run) = &mut self.screen
            && !closing
        {
            run.tick(play_view::view_ahead_ms(self.config.scroll_px_per_ms));
        }
        if failed_out {
            self.save_unfinished();
            self.go_to_select();
        } else if finished {
            self.finish_play(None);
        } else if let Some(at_ms) = quit_at {
            // 一時停止の板の「練習をやめる」と同じく、シャッターを閉じてから結果へ
            self.close_then(AfterClose::Result { at_ms }, Duration::ZERO);
        } else if rested && self.quick.is_none() && self.after_close.is_none() {
            // ドラムだけで止められるように、叩くのをやめたら一時停止する（叩かなかった周は数えない）
            // 基礎練習と待ちモードは周を捨てないので、「この周は数えません」は出さない
            let drill =
                matches!(&self.screen, Screen::Play(p, _) if p.drill.is_some() || p.waits());
            self.open_pause();
            let text = if drill {
                t(
                    "Paused because you stopped playing",
                    "叩いていないので一時停止しました",
                )
            } else {
                t(
                    "Paused because you stopped playing\nThis loop won't count",
                    "叩いていないので一時停止しました\nこの周は数えません",
                )
            };
            self.toast_for(text.to_owned(), Duration::from_secs(4));
        }
        if self.shutter.is_closed()
            && let Some(next) = self.after_close.take()
        {
            self.closed(next);
        }
        // 練習メニューを開いていれば、プレビューの代わりに選んでいる所の音を流す
        self.menu_sound = match &self.menu {
            Some(m) if self.after_close.is_none() => {
                let shown = m.shown();
                Some(self.section_audio.update(&mut self.sfx, shown))
            }
            _ => {
                self.section_audio.stop(&mut self.sfx);
                None
            }
        };
        if matches!(self.screen, Screen::Select)
            && self.after_close.is_none()
            && self.menu.is_none()
            // キットを選ぶあいだは曲の見せ場を流している
            && !self.kit_demo.playing()
        {
            // 選んでから少し待ってプレビューの音を鳴らす（上流 CActSelectPresound）
            let preview = if self.view.settled_for(&self.songs, PREVIEW_WAIT) {
                self.view.preview_path(&self.songs)
            } else {
                None
            };
            self.sfx.preview(preview);
        } else {
            self.sfx.preview(None);
        }
        self.sfx.poll();
    }

    /// タイトル、設定、終わりの画面を進める
    fn pump_title(&mut self) {
        match &mut self.screen {
            Screen::Title => {
                if self.title.take_title_sound() {
                    self.sfx.play_title();
                }
            }
            Screen::End(e) if e.done() => self.quit = true,
            _ => {}
        }
    }

    /// 前回のエラーを聞く板で、行を選ぶ
    fn crash_step(&mut self, by: i32) {
        if let Some((_, view)) = &mut self.crash
            && view.step(by)
        {
            self.sfx.play(Se::Move);
        }
    }

    fn crash_decide(&mut self) {
        if let Some((_, view)) = &self.crash {
            self.answer_crash(view.answer());
        }
    }

    fn crash_cancel(&mut self) {
        if let Some((_, view)) = &self.crash {
            self.answer_crash(view.cancel());
        }
    }

    /// 前回のエラーの板で決めた
    fn answer_crash(&mut self, answer: crash::Answer) {
        match answer {
            // 板は出したままにして、もう一度開けるようにする
            crash::Answer::See | crash::Answer::Again => {
                self.sfx.play(Se::Decide);
                let env = self.dev_environment();
                let names = dev_report::Names::current();
                if let Some((crash, view)) = &mut self.crash {
                    let save = answer == crash::Answer::See;
                    view.set_opened(crash.open(&env, &names, save));
                }
            }
            crash::Answer::NotNow | crash::Answer::Close => {
                self.sfx.play(Se::Cancel);
                self.crash = None;
            }
            crash::Answer::Never => {
                self.sfx.play(Se::Decide);
                self.crash = None;
                self.config.settings.set_raw(settings::CRASH_ASK, 0);
                self.config.save();
                let text = t(
                    "The game won't ask again. You can turn it back on under General in Settings.",
                    "次からは聞きません。設定 ＞ 全般 で元に戻せます",
                );
                self.toast_for(text.to_owned(), CRASH_TOAST_FOR);
            }
        }
        crash::forget_last();
    }

    fn title_move(&mut self, delta: i32) {
        if self.title.move_by(delta) {
            self.sfx.play(Se::Move);
        }
    }

    fn title_decide(&mut self) {
        // 起動したときの知らせ（記録を移した・戻したなど）は、タイトルから先へ進んだら消す
        self.message = None;
        match self.title.decide() {
            Some(TitleItem::GameStart) => {
                // 上流と同じく、GAME START の音が無ければ決定の音
                let se = if self.sfx.has(Se::GameStart) {
                    Se::GameStart
                } else {
                    Se::Decide
                };
                self.sfx.play(se);
                // v2 と同じく、タイトルの音を止めてシャッターを閉じる
                self.sfx.stop_title();
                self.close_then(AfterClose::Select, Duration::ZERO);
            }
            Some(TitleItem::Drills) => {
                self.sfx.play(Se::Decide);
                self.sfx.stop_title();
                self.close_then(AfterClose::Drills, Duration::ZERO);
            }
            Some(TitleItem::Config) => {
                self.sfx.play(Se::Decide);
                self.sfx.stop_title();
                self.close_then(AfterClose::Config(false), Duration::ZERO);
            }
            Some(TitleItem::Exit) => {
                self.sfx.play(Se::Decide);
                self.begin_end();
            }
            Some(TitleItem::Update) => self.title_update(),
            Some(TitleItem::News) => {
                self.sfx.play(Se::Decide);
                self.title.set_news(false);
                let now = version::CURRENT;
                let notes = whats_new::since(&self.updated_from, now);
                self.read_changes(&notes, &self.updated_from.clone(), now, None);
            }
            None => {}
        }
    }

    /// タイトルの「更新」の行を決めた（変更点を見せる、落とし始める、もう一度落とす、再起動して入れ替える）
    fn title_update(&mut self) {
        if self.offer_update() || self.start_update() {
            self.sfx.play(Se::Decide);
        }
    }

    /// 見つけてある新しい版の変更点を、入れる前に見せる（板のボタンで [`Self::start_update`] に進む）。
    /// 変更点が書いてないか、見せてから落とし終えたところなら false
    fn offer_update(&mut self) -> bool {
        let (version, go) = match self.updater.status() {
            update::Status::Available(v) => (v, t("Update Now", "アップデートする")),
            update::Status::Ready(v) if self.news_seen.as_ref() != Some(v) => {
                (v, t("Restart to Update", "再起動してアップデート"))
            }
            _ => return false,
        };
        let version = version.clone();
        let notes = self.updater.notes();
        if notes.is_empty() {
            return false;
        }
        self.read_changes(&notes, version::CURRENT, &version, Some(go));
        self.news_seen = Some(version);
        true
    }

    /// `to` の変更点の板を開く。`from` は上げる前の版（分からなければ空）、`go` は板から進むボタンの文
    fn read_changes(
        &mut self,
        notes: &[whats_new::Notes],
        from: &str,
        to: &str,
        go: Option<&'static str>,
    ) {
        let v = version::label(to);
        let title = tf!("What's New in v{v}", "v{v} の変更点");
        let side = if from.is_empty() {
            String::new()
        } else {
            format!("v{from} → v{to}")
        };
        let parts = whats_new::parts(notes);
        self.reader = Some(Box::new(Reader::new(title, side, parts, go)));
    }

    /// 読むための板を操作する
    fn reader_do(&mut self, f: impl FnOnce(&mut Reader) -> (Option<Se>, Option<reader::Done>)) {
        let Some(r) = &mut self.reader else {
            return;
        };
        let (se, done) = f(r);
        if let Some(se) = se {
            self.sfx.play(se);
        }
        if done.is_some() {
            self.reader = None;
        }
        if done == Some(reader::Done::Go) {
            self.start_update();
        }
    }

    /// 見つけてある新しい版を落とし始める（落とせなかったあとなら、もう一度）。落とし終えていれば
    /// 再起動して入れ替える。何かしたら true
    fn start_update(&mut self) -> bool {
        if self.updater.download() {
            true
        } else if let Some(v) = self.updater.request_restart() {
            self.sfx.stop_title();
            self.applying = Some((v, Instant::now()));
            true
        } else {
            false
        }
    }

    /// 前のバージョンに戻す係の知らせを受け取る。一覧を開いたら読み始め、ダウンロードし終えたら
    /// 記録と設定をバックアップしてアプリを終える（終えたあと Velopack がそのバージョンを入れて起動し直す）
    fn poll_rollback(&mut self) {
        if let Screen::Config(view, _) = &self.screen
            && view.page() == config_view::Page::Versions
            && *self.rollback.state() == rollback::State::Idle
        {
            self.rollback.load();
        }
        match self.rollback.poll() {
            Some(rollback::Event::Ready(v)) => {
                backup::take_now();
                // 「自動」のままだと、戻したバージョンが終えたときに新しいバージョンを入れ直してしまう
                if self.config.update_mode() == update::UpdateMode::Auto {
                    self.config.set_update_mode(update::UpdateMode::Notify);
                    self.config.save();
                }
                log::info!("going back to {v}");
                self.sfx.stop_title();
                self.applying = Some((v, Instant::now()));
            }
            Some(rollback::Event::Failed(v)) => {
                let v = version::label(&v);
                self.config_toast(tf!(
                    "Could not download v{v}",
                    "v{v} のダウンロードに失敗しました"
                ));
            }
            None => {}
        }
    }

    /// 別のスレッドからの更新の知らせを受け取り、落とし終えたら知らせる（タイトルと演奏中は、タイトルの行だけで知らせる）
    fn poll_update(&mut self) {
        let Some(event) = self.updater.poll() else {
            return;
        };
        let text = match event {
            update::Event::Ready(v) => {
                let v = version::label(&v);
                tf!(
                    "v{v} downloaded. It will be installed when you quit.",
                    "v{v} をダウンロードしました。終了するとアップデートします"
                )
            }
            update::Event::Failed(v) => {
                let v = version::label(&v);
                tf!(
                    "Could not download v{v}",
                    "v{v} のダウンロードに失敗しました"
                )
            }
        };
        match self.screen {
            // タイトルは「更新」の行が変わるので知らせない（知らせはその行と重なる）
            Screen::Title | Screen::Play(..) | Screen::Loading(_) | Screen::Replay(_) => {}
            Screen::Config(..) => self.config_toast(text),
            _ => self.toast(text),
        }
    }

    fn on_title_key(&mut self, code: KeyCode) {
        if self.crash.is_some() {
            match code {
                KeyCode::ArrowUp => self.crash_step(-1),
                KeyCode::ArrowDown => self.crash_step(1),
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => self.crash_decide(),
                KeyCode::Escape | KeyCode::Backspace => self.crash_cancel(),
                _ => {}
            }
            return;
        }
        match code {
            KeyCode::ArrowUp => self.title_move(-1),
            KeyCode::ArrowDown => self.title_move(1),
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => self.title_decide(),
            // 上流と同じく Esc で終わる
            KeyCode::Escape => self.begin_end(),
            _ => {}
        }
    }

    /// 設定の画面の操作
    fn config_input(&mut self, input: ConfigInput) {
        self.config_do(|view, rows| view.input(input, rows));
    }

    /// 今の行を作って設定の画面に渡し、その結果を受ける（v2 と同じく、シャッターが開ききるまでは受け付けない）
    fn config_do(&mut self, f: impl FnOnce(&mut ConfigView, &[Row]) -> config_view::Response) {
        if self.shutter.animating() {
            return;
        }
        let Screen::Config(view, _) = &mut self.screen else {
            return;
        };
        let mut info = config_info(
            &self.config,
            &self.midi,
            &self.monitor,
            &self.songs,
            &self.monitor_list,
            &self.updater,
            &self.kits,
        );
        info.timing = self.timing.as_ref().map(SongTiming::info);
        info.import = Some(self.import.info());
        info.check = self.model_check.as_ref();
        info.backups = &self.backups;
        info.rollback = self.rollback.supported().then_some(&self.rollback);
        let rows = config_view::rows(view.page(), &info);
        let r = f(view, &rows);
        self.config_response(r);
    }

    fn config_response(&mut self, r: config_view::Response) {
        if let Some(se) = r.se {
            self.sfx.play(se);
        }
        if let Some(a) = r.action {
            self.config_action(a);
        }
    }

    fn config_action(&mut self, action: ConfigAction) {
        match action {
            ConfigAction::Set(id, v) => self.config_set(id, v),
            ConfigAction::Run(id) => self.config_run(id),
            ConfigAction::Name => {
                if let Screen::Config(view, _) = &mut self.screen
                    && let Some(name) = view.take_name()
                {
                    self.config.player_name = name;
                    self.config.save();
                }
            }
            ConfigAction::TogglePad(target, port, note) => {
                let ports = self.ports().to_vec();
                let added = inputs::toggle_note(&mut self.config, &ports, port, note, target);
                let device = self
                    .midi
                    .as_ref()
                    .map_or("MIDI", |m| m.name(port))
                    .to_owned();
                log::info!(
                    "{} note {note} of {device} {} {}",
                    if added { "assigned" } else { "removed" },
                    if added { "to" } else { "from" },
                    target.name()
                );
                self.config.save();
                self.refresh_pads();
                self.config_toast(if added {
                    tf!(
                        "Added note {note} to {} ({device})",
                        "ノート {note} を{}に追加しました（{device}）",
                        inputs::target_label(target)
                    )
                } else {
                    tf!(
                        "Removed note {note} from {} ({device})",
                        "ノート {note} を{}から外しました（{device}）",
                        inputs::target_label(target)
                    )
                });
            }
            ConfigAction::ToggleKey(lane, code) => {
                let added = inputs::toggle_key(&mut self.config, code, lane);
                self.config.save();
                self.refresh_pads();
                let key = inputs::key_label(code);
                self.config_toast(if added {
                    tf!(
                        "Added key {key} to {}",
                        "キー {key} を{}に追加しました",
                        inputs::lane_label(lane)
                    )
                } else {
                    tf!(
                        "Removed key {key} from {}",
                        "キー {key} を{}から外しました",
                        inputs::lane_label(lane)
                    )
                });
            }
            ConfigAction::AssignPad(lane, port, note) => {
                let ports = self.ports().to_vec();
                inputs::assign_note(&mut self.config, &ports, port, note, lane);
                log::info!(
                    "assigned note {note} of {} to {}",
                    self.midi.as_ref().map_or("MIDI", |m| m.name(port)),
                    lane.name()
                );
                self.config.save();
                self.refresh_pads();
            }
            ConfigAction::AssignKey(lane, code) => {
                inputs::set_key(&mut self.config, code, Some(lane));
                self.config.save();
                self.refresh_pads();
            }
            ConfigAction::ClearLane(target) => {
                let ports = self.ports().to_vec();
                inputs::clear_lane(&mut self.config, &ports, target);
                self.config.save();
                self.refresh_pads();
                self.config_toast(tf!(
                    "Cleared everything assigned to {}",
                    "{}の割り当てをすべて外しました",
                    inputs::target_label(target)
                ));
            }
            ConfigAction::Leave => {
                self.message = None;
                let next = if self.guide.is_some() {
                    AfterClose::GuideBack
                } else if matches!(self.screen, Screen::Config(_, true)) {
                    AfterClose::Select
                } else {
                    AfterClose::Title
                };
                self.close_then(next, Duration::ZERO);
            }
        }
    }

    /// 設定の画面の下に短い知らせを出す
    fn config_toast(&mut self, text: String) {
        if let Some(q) = &mut self.quick {
            q.toast(text);
        } else if let Screen::Config(view, _) = &mut self.screen {
            view.toast(text);
        }
    }

    /// 設定の画面で、機種の表のとおりか叩いて確かめている
    fn checking(&self) -> bool {
        matches!(self.screen, Screen::Config(..))
            && self
                .model_check
                .as_ref()
                .is_some_and(model_check::Check::running)
    }

    /// 機器 `port` を、その機種の表のとおりか叩いて確かめ始める
    fn start_check(&mut self, port: usize) {
        let Some(info) = self.ports().get(port).cloned() else {
            return;
        };
        if !info.open {
            self.config_toast(
                t(
                    "Can't receive from this device right now",
                    "この機器からは今は受け取れません",
                )
                .to_owned(),
            );
            return;
        }
        let device = inputs::device(&self.config, self.ports(), port);
        let Some(model) = inputs::preset_for(device, &info.name).model() else {
            return;
        };
        log::info!("check {} as {}", info.name, model.key);
        self.model_check = Some(model_check::Check::new(
            port,
            &info.name,
            model,
            Instant::now(),
        ));
    }

    /// 確かめているあいだに届いた MIDI を渡す
    fn feed_check(&mut self, received: &[(midi::RawMidi, Vec<MidiMessage>)]) {
        let Some(check) = &mut self.model_check else {
            return;
        };
        let now = Instant::now();
        let mut stepped = false;
        for (raw, msgs) in received {
            for &m in msgs {
                stepped |= check.feed(raw.port, m, now);
            }
        }
        if stepped {
            self.check_stepped();
        }
    }

    /// 叩かずに待つ時間を過ぎた場所を飛ばす
    fn tick_check(&mut self) {
        if self.checking()
            && let Some(check) = &mut self.model_check
            && check.tick(Instant::now())
        {
            self.check_stepped();
        }
    }

    /// 次の場所へ進んだ。終わったら結果の一覧を開く
    fn check_stepped(&mut self) {
        let Some(check) = &self.model_check else {
            return;
        };
        if check.running() {
            self.sfx.play(Se::Move);
            return;
        }
        let (ok, hit, skipped) = check.counts();
        log::info!(
            "checked {} as {}: {ok} / {hit} matched, {skipped} skipped",
            check.device,
            check.model.key
        );
        let port = check.port;
        self.sfx.play(Se::Decide);
        if let Screen::Config(view, _) = &mut self.screen {
            view.open_page(config_view::Page::CheckResult(port));
        }
    }

    /// 確かめているあいだのキー（Space・Enter で飛ばす、Esc でやめる）
    fn on_check_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter => {
                if let Some(check) = &mut self.model_check {
                    check.skip(Instant::now());
                }
                self.check_stepped();
            }
            KeyCode::Escape | KeyCode::Backspace => {
                self.model_check = None;
                self.sfx.play(Se::Cancel);
                self.config_toast(t("Stopped checking", "確かめるのをやめました").to_owned());
            }
            _ => {}
        }
    }

    /// 確かめた結果を、結果を入れたフォームをブラウザで開いて送ってもらう。
    /// ブラウザを開けないときや、フォームの欄に入りきらないときに備えて、クリップボードにも入れておく
    fn send_check(&mut self, port: usize) {
        let Some(check) = self.model_check.as_ref().filter(|c| c.port == port) else {
            return;
        };
        let copied = dev_report::copy(&check.report());
        if let Err(e) = &copied {
            log::warn!("could not copy the check result: {e}");
        }
        let text = match editor::open_url(&model_check::form_url(check)) {
            Ok(editor::Opened::Recently) => return,
            Ok(_) => t(
                "Opened the form in your browser. Check it and press Submit.",
                "ブラウザでフォームを開きました。中身を見てから「送信」を押してください",
            ),
            Err(e) => {
                log::warn!("could not open a browser: {e}");
                if copied.is_ok() {
                    t(
                        "Couldn't open a browser, so the result was copied to the clipboard",
                        "ブラウザを開けなかったので、結果をクリップボードにコピーしました",
                    )
                } else {
                    t("Couldn't open a browser", "ブラウザを開けませんでした")
                }
            }
        };
        self.config_toast(text.to_owned());
    }

    /// 簡易設定の板の項目を作るのに要るもの（選んでいる曲、演奏中なら曲の位置）
    fn quick_info(&self) -> ConfigInfo<'_> {
        let mut info = config_info(
            &self.config,
            &self.midi,
            &self.monitor,
            &self.songs,
            &self.monitor_list,
            &self.updater,
            &self.kits,
        );
        info.song = self.songs.selected_chart().is_some();
        info.song_kinds = &self.song_kinds;
        info.song_places = self.song_places;
        info.song_base = self.song_base;
        info.song_quiet = self.song_quiet;
        info.song_mixed = self.song_mixed;
        info.timing = self.timing.as_ref().map(SongTiming::info);
        if let Screen::Play(p, _) = &self.screen {
            info.play = Some(play_pos(p));
        } else {
            info.kit = self.kit_info();
        }
        info
    }

    /// 簡易設定の「（機種）のキット」の行に出すもの。曲を選んでいないか、対応している音源を
    /// つないでいなければ None（行を出さない）
    fn kit_info(&self) -> Option<config_view::KitInfo> {
        let timing = self.timing.as_ref().filter(|t| !t.charts.is_empty())?;
        let st = self.kits.state();
        let model = st.model?;
        // 機種が変わったばかりで、まだその機種のキットを読み直していない
        if timing.kit_for != Some(model.key) {
            return None;
        }
        let mut labels = Vec::with_capacity(usize::from(drum_module::vseries::KIT_COUNT) + 1);
        labels.push(t("Not Set", "決めない").to_owned());
        labels.extend(
            (1..=drum_module::vseries::KIT_COUNT).map(|k| module_kits::label(k, st.name(k))),
        );
        Some(config_view::KitInfo {
            model: model.name.to_owned(),
            at: timing.kit.unwrap_or(0),
            labels,
            status: self.kit_demo.status().line(model.name),
        })
    }

    /// この曲の、つないでいる音源のキットを決めて記録に残し、音源もそのキットにして試しのフレーズを鳴らす
    fn set_song_kit(&mut self, v: i64) {
        let Some(model) = self.kits.model() else {
            return;
        };
        let Some(t) = &mut self.timing else {
            return;
        };
        if t.charts.is_empty() || t.kit_for != Some(model.key) {
            return;
        }
        let kit = u16::try_from(v)
            .ok()
            .filter(|k| (1..=drum_module::vseries::KIT_COUNT).contains(k));
        t.kit = kit;
        self.history.set_song_kit(&t.charts, model.key, kit);
        // 選曲の札も読み直す
        self.select_kit.0 = None;
        let model = Some(model);
        let (ports, inputs) = (
            self.midi.as_ref().map_or(&[][..], |m| m.ports.as_slice()),
            &self.menu_inputs,
        );
        self.kit_demo
            .change_kit(&self.kits, kit, || module_lane_notes(ports, inputs, model));
        self.auditioning = true;
    }

    /// 簡易設定でキットの行にいるあいだは、曲の見せ場を音源で叩いて聞かせる（行に来たら用意し始める）
    fn pump_kit_demo(&mut self) {
        let model = self.kits.model();
        let on_row = matches!(self.screen, Screen::Select)
            && model.is_some()
            && self
                .quick
                .as_ref()
                .is_some_and(|q| q.focused() == Some(ItemId::SongKit));
        if on_row
            && let Some(path) = self.songs.selected_chart()
            && !self.kit_demo.is_for(&path)
        {
            let rules = self.song_rules(&path);
            let preview = self.view.preview_path(&self.songs);
            self.kit_demo.prepare(
                &path,
                preview,
                self.sfx.rate(),
                kit_demo::Options {
                    auto_lanes: rules.auto,
                    auto_kinds: rules.auto_kinds,
                    auto_mix: rules.auto_mix,
                },
            );
        }
        let kit = self.timing.as_ref().and_then(|t| t.kit);
        let (ports, inputs) = (
            self.midi.as_ref().map_or(&[][..], |m| m.ports.as_slice()),
            &self.menu_inputs,
        );
        if self
            .kit_demo
            .update(&mut self.sfx, &self.kits, on_row, kit, || {
                module_lane_notes(ports, inputs, model)
            })
        {
            self.auditioning = true;
        }
    }

    /// 選んでいる曲の特殊な音の扱い（簡易設定の行とページに出す）を、記録と設定から出し直す
    fn refresh_song_places(&mut self) {
        let chart = self.songs.selected_chart();
        let v = &self.config.settings;
        self.song_base = chart.as_ref().map(|_| {
            sound_kinds::song_places(
                v.kind_places(),
                &[],
                self.song_lanes,
                v.flag(settings::CHART_EXTRA_LANES),
                v.extra_lane_count(),
            )
        });
        self.song_places = chart.as_deref().and_then(|p| {
            let places = self.song_kind_places(p, self.song_lanes);
            (places != self.config.settings.kind_places()).then_some(places)
        });
    }

    /// 簡易設定の「この曲の特殊な音」で選んだ扱いを、この曲（難易度すべて）に覚える。
    /// 設定のままの扱いにしたら記録から外す（あとで設定を変えたらこの曲にも効くように。板と同じ）
    fn set_song_kind(&mut self, kind: dtx::SoundKind, place: sound_kinds::KindPlace) {
        let (Some(path), Some(base)) = (self.songs.selected_chart(), self.song_base) else {
            return;
        };
        for chart in &self.songs.song_charts(&path) {
            let old = self.history.song_sound_kinds(chart);
            let kinds = sound_kinds::song_places_to_keep(&old, &[(kind, place)], base);
            if kinds != old {
                self.history.set_song_sound_kinds(chart, &kinds);
            }
        }
        self.refresh_song_places();
    }

    /// 選曲の簡易設定（パッドは RD、キーボードは F2）を開く
    fn open_quick(&mut self) {
        if self.quick.is_some() || self.menu.is_some() {
            return;
        }
        self.sfx.play(Se::Decide);
        let chart = self.songs.selected_chart();
        self.load_timing(chart.as_deref());
        // この曲の特殊な音（「この曲の特殊な音」の行）。譜面を読んで数えるだけなのですぐ終わる
        let (counts, lanes) = chart
            .as_deref()
            .and_then(|p| {
                sound_kinds::count_song(p)
                    .inspect_err(|e| log::warn!("cannot count special sounds: {e:#}"))
                    .ok()
            })
            .unwrap_or_default();
        self.song_kinds = counts;
        self.song_lanes = lanes;
        self.refresh_song_places();
        self.song_quiet = chart
            .as_deref()
            .is_some_and(|p| self.history.song_sound_kinds_quiet(p));
        self.song_mixed = chart
            .as_deref()
            .is_some_and(|p| self.history.song_mix(p) != [0; drum_mix::PARTS]);
        // 起動したあとで音源をつないでいれば、ここで見つけてキットの名前を読む
        self.kits.check();
        self.quick = Some(Box::new(ConfigView::panel(config_view::Page::Quick)));
    }

    /// 補正の行に出す、この曲（`chart`）の補正とおすすめを記録から出す
    fn load_timing(&mut self, chart: Option<&std::path::Path>) {
        let kit_for = self.kits.model().map(|m| m.key);
        let (charts, offset_ms, kit) = match chart {
            Some(p) => (
                self.songs.song_charts(p),
                self.history.song_offset(p),
                kit_for.and_then(|k| self.history.song_kit(p, k)),
            ),
            None => (Vec::new(), 0.0, None),
        };
        let advice = self.history.lag_advice(
            &charts,
            (self.config.input_offset_ms, offset_ms),
            self.config.calibrated_at,
        );
        self.timing = Some(SongTiming {
            charts,
            offset_ms,
            advice,
            kit,
            kit_for,
        });
    }

    /// 補正を変えたので、おすすめを出し直す
    fn refresh_timing(&mut self) {
        if let Some(t) = &mut self.timing {
            t.advice = self.history.lag_advice(
                &t.charts,
                (self.config.input_offset_ms, t.offset_ms),
                self.config.calibrated_at,
            );
        }
    }

    /// この曲の補正を変えて記録に残す（演奏中なら演奏にも）
    fn set_song_offset(&mut self, offset_ms: f64) {
        let Some(t) = &mut self.timing else {
            return;
        };
        if t.charts.is_empty() {
            return;
        }
        t.offset_ms = offset_ms;
        self.history.set_song_offset(&t.charts, offset_ms);
        if let Screen::Play(play, _) = &mut self.screen
            && t.charts.contains(&play.path)
        {
            play.song_offset_ms = offset_ms;
        }
        self.refresh_timing();
    }

    /// 補正をおすすめの値にする。元の値（全体、この曲）を返す
    fn apply_advice(&mut self, advice: &engine::lag::Advice) -> (f64, f64) {
        let before = (
            self.config.input_offset_ms,
            self.timing.as_ref().map_or(0.0, |t| t.offset_ms),
        );
        self.set_offsets(advice.global_ms as f64, advice.song_ms as f64);
        before
    }

    /// 入力の補正（全体）とこの曲の補正を変えて残す
    fn set_offsets(&mut self, global_ms: f64, song_ms: f64) {
        if self.config.input_offset_ms != global_ms {
            self.config.input_offset_ms = global_ms;
            self.config.save();
            if let Screen::Play(play, _) = &mut self.screen {
                play.input_offset_ms = global_ms;
            }
        }
        if self.timing.as_ref().is_some_and(|t| t.offset_ms != song_ms) {
            self.set_song_offset(song_ms);
        } else {
            self.refresh_timing();
        }
    }

    /// 演奏を一時停止して、一時停止の板を開く（Esc・Space・Pause）
    fn open_pause(&mut self) {
        let Screen::Play(play, _) = &mut self.screen else {
            return;
        };
        if !play.paused() {
            play.toggle_pause();
        }
        // 基礎練習には曲が無いので、補正は全体のものだけを出す
        let path = play.drill.is_none().then(|| play.path.clone());
        self.sfx.play(Se::Decide);
        self.load_timing(path.as_deref());
        self.quick = Some(Box::new(ConfigView::panel(config_view::Page::Pause)));
    }

    /// ほかのウィンドウへ移ったときに一時停止してよいか（演奏中で、止めていなくて、STAGE FAILED でも終わりかけでもない）
    fn can_auto_pause(&self) -> bool {
        match &self.screen {
            Screen::Play(play, view) => {
                self.quick.is_none()
                    && self.after_close.is_none()
                    && !play.paused()
                    && view.frozen_ms().is_none()
            }
            _ => false,
        }
    }

    /// 一時停止の板を閉じて、演奏を続ける
    fn resume_play(&mut self) {
        self.quick = None;
        if let Screen::Play(play, _) = &mut self.screen
            && play.paused()
        {
            play.toggle_pause();
        }
    }

    /// 簡易設定の板の操作
    fn quick_input(&mut self, input: ConfigInput) {
        self.quick_do(|q, rows| q.input(input, rows));
    }

    /// 今の行を作って簡易設定の板に渡し、その結果を受ける
    fn quick_do(&mut self, f: impl FnOnce(&mut ConfigView, &[Row]) -> config_view::Response) {
        let Some(page) = self.quick.as_ref().map(|q| q.page()) else {
            return;
        };
        let rows = config_view::rows(page, &self.quick_info());
        let Some(q) = &mut self.quick else {
            return;
        };
        let r = f(q, &rows);
        if let Some(se) = r.se {
            self.sfx.play(se);
        }
        if let Some(a) = r.action {
            self.quick_action(a);
        }
    }

    fn quick_action(&mut self, action: ConfigAction) {
        match action {
            ConfigAction::Set(ItemId::Seek, v) => {
                // 上流 SkipForward / SkipBackward。飛んだプレイは記録に残さない
                if let Screen::Play(play, _) = &mut self.screen {
                    let d = v as f64 * 1000.0 - play.now_ms();
                    play.seek(d);
                }
            }
            ConfigAction::Set(ItemId::ThroughMetronome, v) => {
                self.config.practice_through_metronome = v == 0;
                self.config.save();
                if let Screen::Play(play, _) = &mut self.screen {
                    play.set_metronome(v == 0);
                }
            }
            ConfigAction::Set(id, v) => {
                self.config_set(id, v);
                // 演奏が持っている値も合わせる
                if let Screen::Play(play, view) = &mut self.screen {
                    play.input_offset_ms = self.config.input_offset_ms;
                    play.drum_sounds = self.config.drum_sounds;
                    view.set_hit_error(self.config.settings.flag(settings::HIT_ERROR_BAR));
                    // メトロノームは、練習でなければ設定の、練習なら練習の決めごとの行（一時停止の板）
                    match (id, play.practice.is_some()) {
                        (ItemId::Table(settings::METRONOME), false) => {
                            play.set_metronome(self.config.settings.flag(settings::METRONOME));
                        }
                        (ItemId::Practice(Drill::Metronome), true) => {
                            play.set_metronome(self.config.practice_metronome);
                        }
                        _ => {}
                    }
                }
            }
            ConfigAction::Run(ItemId::Resume) | ConfigAction::Leave => {
                if matches!(self.screen, Screen::Play(..)) {
                    self.resume_play();
                } else {
                    self.quick = None;
                }
            }
            ConfigAction::Run(ItemId::Retry) => {
                self.quick = None;
                self.restart_current();
            }
            ConfigAction::Run(ItemId::Quit) => {
                if let Screen::Play(play, _) = &self.screen {
                    // 普通の演奏は、途中でやめたら結果を出さずに選曲へ（ここまでの記録は残さない）。
                    // 練習の「曲を通して」も選曲へ（途中までは記録に残らない。練習メニューへ戻る行は別にある）。
                    // 練習と基礎練習は、ここまでの周や段の結果へ（結果を出さずに戻る行は別にある）。
                    // まだ何も叩き終えていなければ、中身の無い結果を出さずに始めた画面へ戻る
                    let next = if play.practice.is_none() && play.drill.is_none() {
                        AfterClose::Select
                    } else if play.nothing_to_show() {
                        if self.today.as_ref().is_some_and(|t| t.current.is_some()) {
                            AfterClose::TodayMenu
                        } else if let Some(p) = &play.practice {
                            AfterClose::Setup(play.path.clone(), Some(p.restart_options()), None)
                        } else {
                            AfterClose::Drills
                        }
                    } else {
                        AfterClose::Result {
                            at_ms: play.now_ms(),
                        }
                    };
                    self.quick = None;
                    self.close_then(next, Duration::ZERO);
                }
            }
            ConfigAction::Run(ItemId::Reselect) if matches!(&self.screen, Screen::Play(p, _) if p.drill.is_some()) =>
            {
                // 基礎練習の画面へ（ここまでの段は記録に残す。open_drills）
                self.quick = None;
                self.close_then(AfterClose::Drills, Duration::ZERO);
            }
            ConfigAction::Run(ItemId::Reselect) => {
                if let Screen::Play(play, _) = &self.screen
                    && let Some(options) = play.practice_options()
                {
                    // ここまでの周は記録に残し（open_setup）、今の決めごとを選んだ練習メニューを開く
                    let path = play.path.clone();
                    self.quick = None;
                    self.close_then(AfterClose::Setup(path, Some(options), None), Duration::ZERO);
                }
            }
            ConfigAction::Run(ItemId::PracticeSong) => {
                self.quick = None;
                self.select_action(ui::SelectAction::Practice);
            }
            ConfigAction::Run(ItemId::SongRecords) => {
                self.quick = None;
                let chart = self.songs.selected_chart();
                self.close_then(AfterClose::Records(chart), Duration::ZERO);
            }
            ConfigAction::Run(ItemId::OpenSongFolder) => {
                if let Some(chart) = self.songs.selected_chart()
                    && let Err(e) = dev_report::reveal(&chart)
                {
                    log::warn!("cannot open the folder of {}: {e}", chart.display());
                    self.toast(tf!(
                        "Couldn't open {}",
                        "{} を開けませんでした",
                        chart.parent().unwrap_or(&chart).display()
                    ));
                }
            }
            ConfigAction::Run(ItemId::AllSettings) => {
                self.quick = None;
                self.sfx.preview(None);
                self.close_then(AfterClose::Config(true), Duration::ZERO);
            }
            // 初めての案内で機種を選んだら、案内に戻る
            ConfigAction::Run(id @ ItemId::ModelChoice(..)) => {
                self.config_run(id);
                self.quick = None;
                if let Screen::Welcome(view, _) = &mut self.screen {
                    view.refreshed();
                }
            }
            ConfigAction::Run(id) => self.config_run(id),
            // 簡易設定の板には割り当ての行が無い
            _ => {}
        }
    }

    /// 簡易設定・一時停止の板を開いているときのキー
    fn on_quick_key(&mut self, code: KeyCode) {
        let paused = matches!(self.screen, Screen::Play(..));
        let input = match code {
            KeyCode::ArrowUp => ConfigInput::Up,
            KeyCode::ArrowDown => ConfigInput::Down,
            KeyCode::ArrowLeft => ConfigInput::Left,
            KeyCode::ArrowRight => ConfigInput::Right,
            // 一時停止の Esc は、選択肢などを開いていなければやめる（Esc を続けて 2 回で演奏をやめられる。
            // 普通の演奏は選曲へ、練習と基礎練習は結果へ。一時停止の「やめる」の行と同じ）
            KeyCode::Escape if paused && self.quick.as_ref().is_some_and(|q| q.at_top()) => {
                self.sfx.play(Se::Cancel);
                self.quick_action(ConfigAction::Run(ItemId::Quit));
                return;
            }
            // 開いたキー（Space・Pause）でそのまま続ける
            KeyCode::Space | KeyCode::Pause if paused => {
                self.resume_play();
                return;
            }
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => ConfigInput::Decide,
            KeyCode::Escape | KeyCode::Backspace => ConfigInput::Cancel,
            KeyCode::KeyR if paused => {
                self.quick_action(ConfigAction::Run(ItemId::Retry));
                return;
            }
            KeyCode::KeyP if !paused => {
                self.quick_action(ConfigAction::Run(ItemId::PracticeSong));
                return;
            }
            KeyCode::F1 if !paused => {
                self.sfx.play(Se::Decide);
                self.quick_action(ConfigAction::Run(ItemId::AllSettings));
                return;
            }
            _ => return,
        };
        self.quick_input(input);
    }

    /// 設定の音の出し方と機器を出口に渡す（開いている出口と違えば開き直す）
    fn apply_output(&mut self) {
        output::set_output(output_want(&self.config));
        self.sfx.check_output();
    }

    /// 出口で起きたこと（機器が外れた、切り替えた、Bluetooth）を知らせる。
    /// タイトルと読み込みの画面では知らせを出さないので、出せる画面まで取っておく
    fn output_events(&mut self) {
        if matches!(self.screen, Screen::Title | Screen::Loading(_)) {
            return;
        }
        for e in output::take_events() {
            let text = match e {
                output::Event::Switched(name) => {
                    tf!("Sound output: {name}", "音の出力を {name} に切り替えました")
                }
                output::Event::Back(name) => {
                    tf!("Sound is back: {name}", "音の出力が戻りました（{name}）")
                }
                output::Event::Lost => t(
                    "No sound output found. Sound will return when one is connected.",
                    "音を出す機器が見つかりません。つなぐと音が戻ります。",
                )
                .to_owned(),
                output::Event::Bluetooth(name) => tf!(
                    "{name} is Bluetooth, so sounds come out late. Wired headphones or speakers are better for hit sounds.",
                    "{name} は Bluetooth なので、音が遅れて鳴ります。叩いた音をパソコンで鳴らすなら、有線のイヤホンやスピーカーがおすすめです。"
                ),
            };
            match self.screen {
                Screen::Config(..) => self.config_toast(text),
                _ => self.toast_for(text, OUTPUT_TOAST_FOR),
            }
        }
    }

    /// 設定の画面で値を決めた（ON / OFF は 1 と 0、選択肢は何番目か）
    fn config_set(&mut self, id: ItemId, v: i64) {
        match id {
            ItemId::Value(s) => {
                config_view::set(s, &mut self.config, v);
                match s {
                    Setting::MasterVolume => apply_volumes(&self.config),
                    Setting::Update => self.updater.set_mode(self.config.update_mode()),
                    Setting::Language => {
                        i18n::set_lang(self.config.lang());
                        // BOX の名前（並べ替えで作るもの）を今の言語で作り直す
                        self.songs.relabel();
                    }
                    _ => {}
                }
                self.config.save();
                if s == Setting::InputAdjust {
                    self.refresh_timing();
                }
            }
            ItemId::SongOffset => {
                let r = config_view::OFFSET_RANGE;
                self.set_song_offset((v as f64).clamp(-r, r));
            }
            ItemId::SongKit => self.set_song_kit(v),
            ItemId::SongKind(kind) => {
                // 値は、使う追加レーンの分だけの選択肢の何番目か（行と同じ）
                let choices =
                    sound_kinds::KindPlace::choices(self.config.settings.extra_lane_count());
                let at = (v.max(0) as usize).min(choices.len() - 1);
                self.set_song_kind(kind, choices[at]);
            }
            ItemId::SongQuiet => {
                if let Some(path) = self.songs.selected_chart() {
                    let charts = self.songs.song_charts(&path);
                    self.history.set_song_sound_kinds_quiet(&charts, v != 0);
                    self.song_quiet = v != 0;
                }
            }
            ItemId::SongFavorite => {
                if (v != 0) != self.songs.is_favorite() {
                    self.toggle_favorite();
                }
            }
            ItemId::Table(key) => {
                // 特殊な音の扱いの選択肢は、使う追加レーンだけ（[`config_view`] の kind_row）
                match settings::SOUND_KIND_KEYS.iter().position(|&k| k == key) {
                    Some(i) => self
                        .config
                        .settings
                        .set_kind_choice(dtx::SoundKind::ALL[i], v.max(0) as usize),
                    None => self.config.settings.set_raw(key, v),
                }
                if settings::VOLUMES.contains(&key)
                    || [settings::HIT_DYNAMICS, settings::CHART_DYNAMICS].contains(&key)
                {
                    apply_volumes(&self.config);
                }
                if key == settings::AUDIO_OUTPUT || key == settings::AUDIO_BUFFER {
                    self.apply_output();
                }
                if key == settings::SMALL_UPDATES {
                    self.updater
                        .set_small(self.config.settings.flag(settings::SMALL_UPDATES));
                }
                if key == settings::DEMO_SONG {
                    rescan_songs(&mut self.songs, &self.config);
                }
                self.config.save();
            }
            ItemId::Practice(d) => {
                config_view::set_drill(d, &mut self.config, v);
                self.config.save();
            }
            ItemId::AudioDevice => {
                if config_view::set_audio_device(&mut self.config, &output::devices(), v) {
                    self.config.save();
                    self.apply_output();
                }
            }
            ItemId::Monitor => {
                // 窓はこのあとのフレームで移す（apply_window_settings）
                if config_view::set_monitor(&mut self.config, &self.monitor_list, v) {
                    self.config.save();
                }
            }
            ItemId::DeviceUse(port) => {
                let ports = self.ports().to_vec();
                if let Some(d) = inputs::device_mut(&mut self.config, &ports, port) {
                    d.disabled = v == 0;
                    self.config.save();
                    self.reopen_midi();
                }
            }
            ItemId::DeviceChannel(port) => {
                let ports = self.ports().to_vec();
                if let Some(d) = inputs::device_mut(&mut self.config, &ports, port) {
                    // 0 はすべて、1〜16
                    d.channel = v.clamp(0, 16) as u8;
                    self.config.save();
                    self.refresh_pads();
                }
            }
            ItemId::DeviceMinVelocity(port) => {
                let ports = self.ports().to_vec();
                if let Some(d) = inputs::device_mut(&mut self.config, &ports, port) {
                    d.min_velocity = v.clamp(0, 127) as u8;
                    self.config.save();
                    self.refresh_pads();
                }
            }
            ItemId::DeviceRetrigger(port) => {
                let ports = self.ports().to_vec();
                if let Some(d) = inputs::device_mut(&mut self.config, &ports, port) {
                    d.retrigger_ms = v.clamp(0, i64::from(inputs::RETRIGGER_MAX_MS)) as u8;
                    self.config.save();
                    self.refresh_pads();
                }
            }
            ItemId::ImportMidi(i) => {
                if let Some(m) = self.import.plan.as_mut().and_then(|p| p.midi.get_mut(i)) {
                    m.on = v != 0;
                }
            }
            ItemId::ImportMidiTarget(i) => {
                if let Some(p) = self.import.plan.as_mut() {
                    let last = p.targets.len().saturating_sub(1) as i64;
                    if let Some(m) = p.midi.get_mut(i) {
                        m.target = v.clamp(0, last) as usize;
                    }
                }
            }
            ItemId::ImportItem(i) => {
                if let Some(it) = self.import.plan.as_mut().and_then(|p| p.items.get_mut(i)) {
                    it.on = v != 0;
                }
            }
            _ => {}
        }
    }

    /// 設定の画面の動かす項目
    /// ドラムの音のバランスの画面を開く。簡易設定からならこの曲、設定の画面からなら全曲を変える。
    /// 選曲で曲を選んでいれば、その曲を流しながら整える
    fn open_mixer(&mut self) {
        let scope = if self.quick.is_some() {
            mixer_view::Scope::Song
        } else {
            mixer_view::Scope::All
        };
        let path = self.songs.selected_chart();
        let charts = path
            .as_deref()
            .map_or_else(Vec::new, |p| self.songs.song_charts(p));
        let song = path
            .as_deref()
            .map_or([0; drum_mix::PARTS], |p| self.history.song_mix(p));
        let auto = path
            .as_deref()
            .map_or_else(|| self.rules().auto_mix, |p| self.song_rules(p).auto_mix);
        let preview = self.view.preview_path(&self.songs);
        self.sfx.preview(None);
        self.mixer = Some(Box::new(mixer_view::MixerView::open(
            path,
            charts,
            scope,
            self.config.drum_faders(),
            song,
            self.sfx.rate(),
            preview,
            auto,
        )));
    }

    /// ドラムの音のバランスの画面の操作
    fn mixer_input(&mut self, input: MixerInput) {
        self.mixer_do(|m| m.input(input));
    }

    fn mixer_do(&mut self, f: impl FnOnce(&mut mixer_view::MixerView) -> (bool, Option<Se>)) {
        let Some(m) = &mut self.mixer else {
            return;
        };
        let (back, se) = f(m);
        if let Some(se) = se {
            self.sfx.play(se);
        }
        if back {
            self.close_mixer();
        }
    }

    /// ドラムの音のバランスの画面を閉じ、変えた値を残す（簡易設定か設定の画面に戻る）
    fn close_mixer(&mut self) {
        let Some(m) = self.mixer.take() else {
            return;
        };
        let r = m.close(&mut self.sfx);
        if let Some(all) = r.all {
            self.config.set_drum_faders(&all);
            self.config.save();
        }
        if let Some((charts, song)) = r.song {
            self.history.set_song_mix(&charts, &song);
            self.song_mixed = song != [0; drum_mix::PARTS];
        }
        // 演奏中に変えた値は使わない（曲を読み込むときに決める）ので、ほかに残すものは無い
    }

    fn config_run(&mut self, id: ItemId) {
        match id {
            ItemId::DrumMix => self.open_mixer(),
            ItemId::PlayerName => {
                if let Screen::Config(view, _) = &mut self.screen {
                    view.open_name(&self.config.player_name);
                }
            }
            ItemId::AddSongDir => {
                if let Some(dir) = ui::pick_folder(t("Choose a Song Folder", "曲のフォルダを選ぶ"))
                {
                    self.add_song_dir(dir);
                }
            }
            ItemId::SongDir(i) => {
                if i < self.config.song_dirs.len() {
                    self.config.song_dirs.remove(i);
                    self.config.save();
                    rescan_songs(&mut self.songs, &self.config);
                    self.config_toast(
                        t(
                            "Removed the song folder from the list",
                            "曲のフォルダを一覧から外しました",
                        )
                        .to_owned(),
                    );
                }
            }
            ItemId::AddTo => {
                self.config.next_add_dest();
                self.config.save();
            }
            ItemId::Rescan => rescan_songs(&mut self.songs, &self.config),
            ItemId::ReconnectMidi => self.reopen_midi(),
            ItemId::OpenEditor => match editor::open() {
                Ok(editor::Opened::Opened) => {
                    log::info!("opened the chart editor: {}", editor::URL);
                    self.config_toast(
                        t(
                            "Opened the chart editor in your browser",
                            "ブラウザで譜面エディタを開きました",
                        )
                        .to_owned(),
                    );
                }
                Ok(editor::Opened::Recently) => {}
                Err(e) => {
                    log::warn!("could not open the chart editor: {e}");
                    self.config_toast(tf!(
                        "Couldn't open a browser. Please open {} yourself.",
                        "ブラウザを開けませんでした。{} を開いてください",
                        editor::URL
                    ));
                }
            },
            ItemId::OpenCredits => match credits::open() {
                Ok(editor::Opened::Opened) => {
                    log::info!("opened the credits: {}", credits::url());
                    self.config_toast(
                        t(
                            "Opened the credits in your browser",
                            "ブラウザでクレジットを開きました",
                        )
                        .to_owned(),
                    );
                }
                Ok(editor::Opened::Recently) => {}
                Err(e) => {
                    log::warn!("could not open the credits: {e}");
                    self.config_toast(tf!(
                        "Couldn't open a browser. Please open {} yourself.",
                        "ブラウザを開けませんでした。{} を開いてください",
                        credits::url()
                    ));
                }
            },
            ItemId::OpenPrivacy => match privacy::open() {
                Ok(editor::Opened::Opened) => {
                    log::info!("opened the privacy policy: {}", privacy::url());
                    self.config_toast(
                        t(
                            "Opened the privacy policy in your browser",
                            "ブラウザでプライバシーポリシーを開きました",
                        )
                        .to_owned(),
                    );
                }
                Ok(editor::Opened::Recently) => {}
                Err(e) => {
                    log::warn!("could not open the privacy policy: {e}");
                    self.config_toast(tf!(
                        "Couldn't open a browser. Please open {} yourself.",
                        "ブラウザを開けませんでした。{} を開いてください",
                        privacy::url()
                    ));
                }
            },
            // 新しい版が無ければ確かめ、見つけてあれば落とし、落とし終えていれば再起動して入れ替える
            ItemId::CheckUpdate => {
                if self.updater.status() == &update::Status::Idle {
                    self.updater.check_now();
                } else if !self.offer_update() {
                    self.start_update();
                }
            }
            ItemId::WhatsNew => {
                let title = t("What's New", "変更点").to_owned();
                let side = tf!("Now v{}", "今のバージョン v{}", version::current());
                let parts = whats_new::parts(&whats_new::all());
                self.reader = Some(Box::new(Reader::new(title, side, parts, None)));
            }
            ItemId::Version => {
                if self.config.developer {
                    self.config_toast(
                        t(
                            "Developer mode is already ON",
                            "開発者モードはすでに ON です",
                        )
                        .to_owned(),
                    );
                    return;
                }
                let n = self.dev_taps.tap(Instant::now());
                if n >= dev_report::TAPS_TO_UNLOCK {
                    self.config.developer = true;
                    self.config.save();
                    log::info!("developer mode on");
                    self.config_toast(
                        t(
                            "Developer mode is ON. The Developer Menu is now below.",
                            "開発者モードになりました。下に開発者メニューが出ます",
                        )
                        .to_owned(),
                    );
                } else if n >= 3 {
                    let left = dev_report::TAPS_TO_UNLOCK - n;
                    self.config_toast(tf!(
                        "{left} more to turn on developer mode",
                        "あと {left} 回で開発者モードになります"
                    ));
                }
            }
            ItemId::Sync => {
                let from_select = matches!(self.screen, Screen::Config(_, true));
                self.close_then(AfterClose::Sync(from_select), Duration::ZERO);
            }
            ItemId::Guide => {
                let from_select = matches!(self.screen, Screen::Config(_, true));
                let from = GuideFrom::Config(from_select);
                self.close_then(AfterClose::Guide(from), Duration::ZERO);
            }
            ItemId::DevMenu => {
                let from_select = matches!(self.screen, Screen::Config(_, true));
                self.close_then(AfterClose::Dev(from_select), Duration::ZERO);
            }
            ItemId::DevOff => {
                self.config.developer = false;
                self.config.save();
                log::info!("developer mode off");
                self.config_toast(
                    t("Developer mode is OFF", "開発者モードを OFF にしました").to_owned(),
                );
            }
            ItemId::ApplyAdvice => {
                // 設定の画面はどの曲のことか出ないので、入力の補正（全体）だけ変える（行もそう出している）
                let settings_screen = matches!(self.screen, Screen::Config(..));
                if let Some(a) = self.timing.as_ref().map(|t| {
                    if settings_screen {
                        config_view::global_only(&t.advice)
                    } else {
                        t.advice
                    }
                }) && a.changes()
                {
                    if a.song_ms == a.song_now {
                        // この曲の補正は丸めずにそのまま
                        let song = self.timing.as_ref().map_or(0.0, |t| t.offset_ms);
                        self.set_offsets(a.global_ms as f64, song);
                    } else {
                        self.apply_advice(&a);
                    }
                    self.config_toast(if a.song_ms == a.song_now {
                        tf!(
                            "Set the global input offset to the suggested {:+} ms",
                            "入力の補正（全体）をおすすめの {:+} ms にしました",
                            a.global_ms
                        )
                    } else {
                        tf!(
                            "Applied the suggested offset (global {:+} ms, this song {:+} ms)",
                            "おすすめの補正にしました（全体 {:+} ms、この曲 {:+} ms）",
                            a.global_ms,
                            a.song_ms
                        )
                    });
                }
            }
            ItemId::ImportSource(i) => {
                if let Some(source) = self.import.sources().get(i).cloned() {
                    // 探したときから変わっているかもしれないので読み直す
                    match nx::source::read(&source.found) {
                        Ok(s) => self.import_open(&s),
                        Err(_) => self.import_from_path(&source.found.config.clone()),
                    }
                }
            }
            ItemId::ImportPickFile => {
                if let Some(path) = ui::pick_file(
                    t(
                        "Choose a DTXMania Shortcut, exe, or Config.ini",
                        "DTXMania のショートカット・exe・Config.ini を選ぶ",
                    ),
                    ("DTXMania", &["lnk", "exe", "ini", "xml", "desktop"]),
                ) {
                    self.import_from_path(&path);
                }
            }
            ItemId::ImportPickFolder => {
                if let Some(dir) =
                    ui::pick_folder(t("Choose the DTXMania Folder", "DTXMania のフォルダを選ぶ"))
                {
                    self.import_from_path(&dir);
                }
            }
            ItemId::ImportSearch => {
                self.import.error = None;
                self.import.search = Some(takeover::Search::start());
                // 自分で探し直したので、タイトルで知らせなくてよい
                if !self.config.import_offered {
                    self.config.import_offered = true;
                    self.config.save();
                }
            }
            ItemId::ImportApply => self.import_apply(),
            ItemId::ImportUndo => self.import_undo(),
            ItemId::ResetSettings => self.reset_settings(),
            ItemId::ExportRecords => self.export_records(),
            ItemId::ImportRecords => self.import_records(),
            ItemId::RestoreBackup(i) => {
                if let Some(b) = self.backups.get(i) {
                    let dir = b.dir.clone();
                    self.restore_from(&dir);
                }
            }
            ItemId::RecordsFolder => self.choose_records_folder(),
            ItemId::RecordsFolderDefault => self.move_records(None),
            ItemId::VersionsReload => self.rollback.load(),
            ItemId::Rollback(i) => {
                if !self.rollback.download(i)
                    && matches!(self.rollback.state(), rollback::State::Downloading { .. })
                {
                    self.config_toast(
                        t(
                            "Already downloading. Please wait.",
                            "ダウンロード中です。終わるまでお待ちください",
                        )
                        .to_owned(),
                    );
                }
            }
            ItemId::ResetPads => {
                inputs::reset_all(&mut self.config);
                self.config.save();
                self.refresh_pads();
                self.config_toast(
                    t("Mappings reset to default", "割り当てを既定に戻しました").to_owned(),
                );
            }
            ItemId::ModelChoice(port, k) => {
                let ports = self.ports().to_vec();
                if let Some(preset) = engine::input::Preset::all().get(k).copied()
                    && let Some(d) = inputs::device_mut(&mut self.config, &ports, port)
                {
                    d.preset = preset.name().to_owned();
                    self.config.save();
                    self.refresh_pads();
                }
            }
            ItemId::CheckModel(port) => self.start_check(port),
            ItemId::SendCheck(port) => self.send_check(port),
            ItemId::DeviceReset(port) => {
                let ports = self.ports().to_vec();
                inputs::reset_device(&mut self.config, &ports, port);
                self.config.save();
                self.refresh_pads();
                self.config_toast(
                    t(
                        "This device's mappings were reset to its model's mapping",
                        "この機器の割り当てを機種の割り当てに戻しました",
                    )
                    .to_owned(),
                );
            }
            _ => {}
        }
    }

    /// 押し続けたときの繰り返しも受けるキー。行や値を続けて動かす矢印と PageUp・PageDown だけで、
    /// 決定や戻るは 1 回押すごとに 1 回
    fn key_repeats(&self, code: KeyCode) -> bool {
        use KeyCode as K;
        let up_down = matches!(code, K::ArrowUp | K::ArrowDown | K::PageUp | K::PageDown);
        if !up_down && !matches!(code, K::ArrowLeft | K::ArrowRight) {
            return false;
        }
        // 簡易設定・一時停止・ドラムの音のバランスは、設定の画面と同じ。
        // キットの行の ← → は、変えるたびに音源で試し打ちが鳴るので 1 つずつ
        if self.mixer.is_some() {
            return true;
        }
        if self.reader.is_some() {
            return up_down;
        }
        if let Some(q) = &self.quick {
            return up_down || q.focused() != Some(ItemId::SongKit);
        }
        match &self.screen {
            Screen::Config(..) | Screen::Drills(_) | Screen::Records(_) => true,
            // 選曲の ← → は並べ替え（変えるたびに名前を読み上げる）なので 1 つずつ
            Screen::Select => self.menu.is_some() || up_down,
            Screen::Result(_, view) => up_down && (view.review.is_some() || view.choosing()),
            _ => false,
        }
    }

    fn on_key(&mut self, code: KeyCode) {
        self.view.by_pads = false;
        self.stepping = None;
        if self.after_close.is_some() || self.applying.is_some() {
            return;
        }
        self.track_scene();
        // 場面が変わった直後の Esc は受け付けない（連打しても 1 画面ずつしか戻らない）
        if code == KeyCode::Escape && !self.gate.esc(Instant::now()) {
            return;
        }
        // 確かめを開いていれば Enter ではい、Esc でいいえ
        if self.confirm.is_some() {
            match code {
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => self.answer_confirm(true),
                KeyCode::Escape | KeyCode::Backspace => self.answer_confirm(false),
                _ => {}
            }
            return;
        }
        if self.checking() {
            self.on_check_key(code);
            return;
        }
        if self.mixer.is_some() {
            let input = match code {
                KeyCode::ArrowUp => MixerInput::Up,
                KeyCode::ArrowDown => MixerInput::Down,
                KeyCode::ArrowLeft => MixerInput::Left,
                KeyCode::ArrowRight => MixerInput::Right,
                KeyCode::Tab => MixerInput::Switch,
                KeyCode::Delete => MixerInput::Reset,
                KeyCode::Escape | KeyCode::Backspace => MixerInput::Back,
                _ => return,
            };
            self.mixer_input(input);
            return;
        }
        if self.reader.is_some() {
            let input = match code {
                KeyCode::ArrowUp => reader::Input::Up,
                KeyCode::ArrowDown => reader::Input::Down,
                KeyCode::PageUp => reader::Input::PageUp,
                KeyCode::PageDown => reader::Input::PageDown,
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => reader::Input::Decide,
                KeyCode::Escape | KeyCode::Backspace => reader::Input::Cancel,
                _ => return,
            };
            self.reader_do(|r| r.input(input));
            return;
        }
        let at = host_us();
        let lane = self.key_lane(code);
        match &mut self.screen {
            Screen::Title => self.on_title_key(code),
            Screen::Config(view, _) => {
                if let Some(r) = view.key_hit(code) {
                    self.config_response(r);
                    return;
                }
                // 名前を打っているあいだは、Space や矢印も欄のもの（字は feed_text が受け取る）
                if view.typing()
                    && !matches!(
                        code,
                        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape
                    )
                {
                    return;
                }
                let input = match code {
                    KeyCode::ArrowUp => ConfigInput::Up,
                    KeyCode::ArrowDown => ConfigInput::Down,
                    KeyCode::ArrowLeft => ConfigInput::Left,
                    KeyCode::ArrowRight => ConfigInput::Right,
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => ConfigInput::Decide,
                    KeyCode::Escape | KeyCode::Backspace => ConfigInput::Cancel,
                    _ => return,
                };
                self.config_input(input);
            }
            Screen::End(_) => {}
            Screen::Loading(l) => {
                // 上流と同じく Esc で読み込みをやめて選曲に戻る（v2：少し待ってシャッターを閉じる）
                if code == KeyCode::Escape {
                    self.sfx.stop_loading();
                    self.close_then(AfterClose::Select, LOADING_CANCEL_CLOSE_DELAY);
                    return;
                }
                // 特殊な音の板（矢印・Enter）と、出し直す Tab
                if l.board_open() {
                    let input = match code {
                        KeyCode::ArrowUp => BoardInput::Up,
                        KeyCode::ArrowDown => BoardInput::Down,
                        KeyCode::ArrowLeft => BoardInput::Left,
                        KeyCode::ArrowRight => BoardInput::Right,
                        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                            BoardInput::Decide
                        }
                        _ => return,
                    };
                    self.board_input(input);
                } else if code == KeyCode::Tab {
                    self.reopen_kind_board();
                }
            }
            Screen::Play(..) if self.quick.is_some() => self.on_quick_key(code),
            Screen::Play(play, _) => {
                if let Some(lane) = lane {
                    if self.key_velocity {
                        play.on_dev_key(lane, at, self.modifiers.shift_key());
                    } else {
                        play.on_key(lane, at);
                    }
                    return;
                }
                self.on_play_key(code);
            }
            Screen::Select => self.on_select_key(code),
            Screen::Drills(_) => {
                let input = match code {
                    KeyCode::ArrowUp => drill_menu::Input::Up,
                    KeyCode::ArrowDown => drill_menu::Input::Down,
                    KeyCode::ArrowLeft => drill_menu::Input::Left,
                    KeyCode::ArrowRight => drill_menu::Input::Right,
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                        drill_menu::Input::Decide
                    }
                    KeyCode::Escape | KeyCode::Backspace => drill_menu::Input::Cancel,
                    KeyCode::Tab => drill_menu::Input::Way,
                    KeyCode::KeyH => drill_menu::Input::Lead,
                    _ => return,
                };
                self.drills_input(input);
            }
            Screen::Records(_) => {
                let input = match code {
                    KeyCode::ArrowUp => RecordsInput::Up,
                    KeyCode::ArrowDown => RecordsInput::Down,
                    KeyCode::ArrowLeft => RecordsInput::Left,
                    KeyCode::ArrowRight => RecordsInput::Right,
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => RecordsInput::Decide,
                    KeyCode::Escape | KeyCode::Backspace => RecordsInput::Cancel,
                    _ => return,
                };
                self.records_input(input);
            }
            Screen::Dev(..) => {
                let input = match code {
                    KeyCode::ArrowUp => dev_view::DevInput::Up,
                    KeyCode::ArrowDown => dev_view::DevInput::Down,
                    KeyCode::ArrowLeft => dev_view::DevInput::Left,
                    KeyCode::ArrowRight => dev_view::DevInput::Right,
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                        dev_view::DevInput::Decide
                    }
                    KeyCode::Escape | KeyCode::Backspace => dev_view::DevInput::Cancel,
                    _ => return,
                };
                self.dev_input(input);
            }
            Screen::Sync(view, _) => {
                // 測っているあいだは、Space とパッドに割り当てたキーで叩ける
                if view.tapping() && (code == KeyCode::Space || lane.is_some()) {
                    view.hit(at);
                    return;
                }
                let input = match code {
                    KeyCode::ArrowUp => sync_view::Input::Up,
                    KeyCode::ArrowDown => sync_view::Input::Down,
                    // Space は叩くキーなので、測り終えたあと叩き続けても決めない
                    KeyCode::Enter | KeyCode::NumpadEnter => sync_view::Input::Decide,
                    KeyCode::Escape | KeyCode::Backspace => sync_view::Input::Cancel,
                    _ => return,
                };
                self.sync_input(input);
            }
            Screen::Welcome(..) => {
                if self.quick.is_some() {
                    self.guide_panel_key(code);
                    return;
                }
                let input = match code {
                    KeyCode::ArrowUp => welcome::Input::Up,
                    KeyCode::ArrowDown => welcome::Input::Down,
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                        welcome::Input::Decide
                    }
                    KeyCode::Escape | KeyCode::Backspace => welcome::Input::Cancel,
                    KeyCode::KeyS => welcome::Input::Skip,
                    _ => return,
                };
                self.guide_input(input);
            }
            // 拾ったチョークを確かめる画面
            Screen::Result(_, view) if view.review.is_some() => {
                use choke_review::Input as R;
                let input = match code {
                    KeyCode::ArrowUp => R::Up,
                    KeyCode::ArrowDown => R::Down,
                    KeyCode::ArrowLeft => R::Shift(-1),
                    KeyCode::ArrowRight => R::Shift(1),
                    KeyCode::KeyG => R::NextGrid,
                    KeyCode::Space => R::Toggle,
                    KeyCode::KeyC => {
                        self.write_reviewed_chokes();
                        return;
                    }
                    KeyCode::Escape | KeyCode::Backspace => {
                        self.close_choke_review();
                        return;
                    }
                    _ => return,
                };
                self.review_input(input);
            }
            Screen::Result(o, view) => match code {
                // 今日のメニューの結果では Enter で次へ
                KeyCode::Enter | KeyCode::NumpadEnter if o.today.is_some() => {
                    self.result_action(ui::ResultAction::Next);
                }
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape => {
                    self.result_action(ui::ResultAction::Back);
                }
                KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                    view.turn();
                    self.sfx.play(Se::Change);
                }
                KeyCode::ArrowUp => self.choose_spot(-1),
                KeyCode::ArrowDown => self.choose_spot(1),
                KeyCode::KeyR => self.result_action(ui::ResultAction::Retry),
                KeyCode::KeyP => {
                    let spot = view.spot();
                    self.result_action(ui::ResultAction::Practice(spot));
                }
                KeyCode::KeyO => self.toggle_result_advice(),
                KeyCode::KeyC => self.toggle_picked_chokes(),
                KeyCode::KeyV => self.result_replay(),
                _ => {}
            },
            Screen::Replay(_) => {
                let lane = match code {
                    KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Pause => {
                        DrumLane::CY
                    }
                    KeyCode::ArrowLeft | KeyCode::ArrowUp => DrumLane::HT,
                    KeyCode::ArrowRight | KeyCode::ArrowDown => DrumLane::LT,
                    KeyCode::KeyP => DrumLane::RD,
                    KeyCode::Escape | KeyCode::Backspace => DrumLane::LC,
                    _ => return,
                };
                self.replay_input(lane);
            }
        }
    }

    fn on_play_key(&mut self, code: KeyCode) {
        let Screen::Play(play, view) = &mut self.screen else {
            return;
        };
        let failing = view.frozen_ms().is_some();
        let toast = match code {
            // 一時停止して、一時停止の板を開く（上流 Pause。やめるのは板の「演奏をやめる」から）。
            // STAGE FAILED を出しているあいだは止めない（出し終えると選曲に戻る）
            KeyCode::Escape | KeyCode::Space | KeyCode::Pause => {
                if !failing {
                    self.open_pause();
                }
                return;
            }
            KeyCode::KeyR => {
                self.restart_current();
                return;
            }
            KeyCode::ArrowLeft | KeyCode::ArrowRight if play.practice.is_some() => {
                // 区間を 1 小節ずらして始め直す（めぐるやり方は所が決まっているので動かさない）
                let d = if code == KeyCode::ArrowLeft { -1 } else { 1 };
                let path = play.path.clone();
                if let Some(mut o) = play
                    .practice
                    .as_ref()
                    .map(|p| p.restart_options())
                    .filter(|o| !o.way.tours())
                {
                    o.section = o.section.shifted(d, play.notes_per_measure().len());
                    self.restart(path, Some(o));
                }
                return;
            }
            KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                // 上流 SkipForward / SkipBackward
                let width = self.config.settings.number(settings::SKIP_MS) as f64;
                let d = if code == KeyCode::ArrowLeft {
                    -width
                } else {
                    width
                };
                let Some(to) = play.seek(d) else {
                    return;
                };
                tf!(
                    "{} to {:.0} s (this play won't be recorded)",
                    "{} {:.0} 秒へ（このプレイは記録に残しません）",
                    if d < 0.0 {
                        t("Rewind", "巻き戻し")
                    } else {
                        t("Skip", "早送り")
                    },
                    to.max(0.0) / 1000.0
                )
            }
            KeyCode::Comma | KeyCode::Period if play.practice.is_some() => {
                play.nudge_speed(if code == KeyCode::Comma { -1 } else { 1 });
                let speed = play.practice.as_ref().map_or(100, |p| p.speed());
                tf!(
                    "Speed {speed}% (from the next loop; this step starts over from loop 1)",
                    "速度 {speed}%（次の周から。この段は 1 周目から数え直します）"
                )
            }
            HIT_SOUND_KEY => {
                play.drum_sounds = !play.drum_sounds;
                self.config.drum_sounds = play.drum_sounds;
                self.config.save();
                if play.drum_sounds {
                    t("Hit sounds on", "叩いた音を鳴らす")
                } else {
                    t("Hit sounds off", "叩いた音を鳴らさない")
                }
                .to_owned()
            }
            KeyCode::Minus | KeyCode::Equal => {
                let d = if code == KeyCode::Minus { -1.0 } else { 1.0 };
                play.input_offset_ms += d;
                self.config.input_offset_ms = play.input_offset_ms;
                self.config.save();
                // 全部の曲の補正（設定の「入力の補正（全体）」）。この曲の補正とは別
                tf!(
                    "Input offset (global) {:+.0} ms",
                    "入力の補正（全体） {:+.0} ms",
                    play.input_offset_ms
                )
            }
            KeyCode::BracketLeft | KeyCode::BracketRight => {
                let d = if code == KeyCode::BracketLeft {
                    -1.0
                } else {
                    1.0
                };
                self.config.visual_offset_ms += d;
                self.config.save();
                tf!(
                    "Visual offset {:+.0} ms",
                    "表示の補正 {:+.0}ms",
                    self.config.visual_offset_ms
                )
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                let d = if code == KeyCode::ArrowUp { 1 } else { -1 };
                self.config.set_scroll_step(self.config.scroll_step() + d);
                self.config.save();
                tf!(
                    "Scroll speed {}",
                    "譜面の速さ {}",
                    config::scroll_text(self.config.scroll_step())
                )
            }
            KeyCode::KeyI => {
                self.show_play_info = !self.show_play_info;
                return;
            }
            _ => return,
        };
        self.toast(toast);
    }

    /// 選曲画面のマウス：ホイールで動かし、曲バーを押すとそこへ動く（選んでいる曲なら決める）
    fn select_mouse(&mut self, m: Pointer) {
        if !matches!(self.screen, Screen::Select)
            || self.after_close.is_some()
            || self.quick.is_some()
            || self.confirm.is_some()
        {
            return;
        }
        if self.menu.is_some() {
            let m = self.settled(m);
            if let Some(menu) = &mut self.menu {
                let r = menu.mouse(m);
                self.menu_response(r);
            }
            return;
        }
        // 曲が 1 つも無いときは、案内の行だけ（[`Self::press_screen`]）
        if self.songs.none_found() {
            return;
        }
        // 左上のランキング：行を押すと再生し、上でホイールを回すと順位を送る
        let over_ranking = m.hover.is_some_and(|p| self.ranking.contains(p));
        let (se, picked) = self.ranking.mouse(m.hover, m.clicked);
        if se.is_some() || picked.is_some() {
            self.ranking_done(se, picked);
            return;
        }
        if m.clicked.is_some() {
            self.ranking.focus = false;
        }
        self.wheel += m.wheel;
        let steps = self.wheel.trunc();
        if steps != 0.0 {
            self.wheel -= steps;
            if over_ranking {
                self.ranking.scroll(steps as i32);
            } else {
                // 上へ回すと前の曲
                self.move_cursor(-steps as isize);
            }
        }
        match m.clicked.and_then(|p| self.view.row_at(p)) {
            // BOX をダブルクリックしても、2 回目で中の曲を始めない
            Some(0) => {
                if self.gate.click(Instant::now()) {
                    self.select_action(ui::SelectAction::Enter);
                }
            }
            // 端の先の空いた所を押しても動かない
            Some(d) if self.songs.has_row(d) => {
                self.view.push_to(d);
                self.sfx.play(Se::Move);
            }
            _ => {}
        }
        if let Some(d) = m.clicked.and_then(SelectView::sort_at) {
            self.change_sort(d);
        }
    }

    fn on_select_key(&mut self, code: KeyCode) {
        if self.quick.is_some() {
            self.on_quick_key(code);
            return;
        }
        if self.ranking.focus {
            let input = match code {
                KeyCode::ArrowUp => RankInput::Up,
                KeyCode::ArrowDown => RankInput::Down,
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => RankInput::Decide,
                KeyCode::Delete => RankInput::Delete,
                KeyCode::Escape | KeyCode::Backspace | KeyCode::KeyV => RankInput::Cancel,
                _ => return,
            };
            let (se, picked) = self.ranking.input(input);
            self.ranking_done(se, picked);
            return;
        }
        if self.menu.is_some() {
            self.on_menu_key(code);
            return;
        }
        // 簡易設定（パッドなら RD）
        if code == KeyCode::F2 {
            self.open_quick();
            return;
        }
        if code == KeyCode::F1 {
            self.sfx.play(Se::Decide);
            self.sfx.preview(None);
            self.close_then(AfterClose::Config(true), Duration::ZERO);
            return;
        }
        if self.songs.none_found() {
            match code {
                KeyCode::ArrowUp => self.no_songs_input(no_songs::Input::Up),
                KeyCode::ArrowDown => self.no_songs_input(no_songs::Input::Down),
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                    self.no_songs_input(no_songs::Input::Decide)
                }
                KeyCode::Escape | KeyCode::Backspace => self.select_cancel(),
                KeyCode::F5 => self.select_action(ui::SelectAction::Rescan),
                _ => {}
            }
            return;
        }
        let delta = match code {
            KeyCode::ArrowUp => -1,
            KeyCode::ArrowDown => 1,
            KeyCode::PageUp => -10,
            KeyCode::PageDown => 10,
            _ => 0,
        };
        if delta != 0 {
            self.move_cursor(delta);
            return;
        }
        if self.view.search.is_some() {
            self.on_search_key(code);
            return;
        }
        let command = self.modifiers.control_key() || self.modifiers.super_key();
        if code == KeyCode::F3 || (code == KeyCode::KeyF && command) {
            self.open_search();
            return;
        }
        match code {
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                self.select_action(ui::SelectAction::Enter)
            }
            KeyCode::Backspace => self.select_action(ui::SelectAction::Back),
            KeyCode::Escape => self.select_cancel(),
            // v2 と同じく ← → で並べ替え、R でランダムに選ぶ。難易度は Tab（パッドの HH 2 回）
            KeyCode::ArrowLeft => self.change_sort(-1),
            KeyCode::ArrowRight => self.change_sort(1),
            KeyCode::KeyR => self.pick_random(),
            KeyCode::KeyF => {
                if let Some(on) = self.toggle_favorite() {
                    self.sfx.play(if on { Se::Change } else { Se::Cancel });
                    self.toast(
                        if on {
                            t("Added to Favorites", "お気に入りに追加しました")
                        } else {
                            t("Removed from Favorites", "お気に入りから外しました")
                        }
                        .to_owned(),
                    );
                }
            }
            KeyCode::Tab => self.cycle_level(),
            KeyCode::F5 => self.select_action(ui::SelectAction::Rescan),
            KeyCode::KeyP => self.select_action(ui::SelectAction::Practice),
            // 左上のランキングに入る（↑↓ と Enter で選ぶ。パッドでは操作しない）
            KeyCode::KeyV => {
                if let Some(se) = self.ranking.toggle_focus() {
                    self.sfx.play(se);
                }
            }
            _ => {}
        }
    }

    /// 検索の欄を開く
    fn open_search(&mut self) {
        if self.view.search.is_none() {
            self.view.search = Some(search_box::SearchBox::new());
            self.songs.open_search();
            self.sfx.play(Se::Change);
        }
    }

    /// 検索をやめて元の並びへ（選んでいた曲はそのまま）
    fn close_search(&mut self) {
        self.view.search = None;
        self.songs.close_search();
        self.view.jumped();
    }

    /// 検索の欄に打った字を渡し、言葉が変わったら探し直す
    fn feed_search(&mut self, events: &[egui::Event]) {
        let Some(search) = &mut self.view.search else {
            return;
        };
        if !search.feed(events) {
            return;
        }
        let word = search.word();
        // 変換の途中で 1 曲も合わないときは、その前の結果のままにする（1 打ごとに一覧が消えないように）
        if search.composing() && !self.songs.finds(&word) {
            return;
        }
        self.songs.set_search(&word);
        self.view.jumped();
    }

    /// 検索の欄を開いているときのキー（字と Backspace は [`Self::feed_search`]）
    fn on_search_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Enter | KeyCode::NumpadEnter if self.songs.len() > 0 => {
                self.select_action(ui::SelectAction::Enter);
            }
            KeyCode::Tab => self.cycle_level(),
            KeyCode::F5 => self.select_action(ui::SelectAction::Rescan),
            KeyCode::Escape | KeyCode::F3 => self.select_cancel(),
            // 何も打っていなければ、戻るキーとして
            KeyCode::Backspace if self.view.search.as_ref().is_some_and(|s| s.is_empty()) => {
                self.select_cancel();
            }
            _ => {}
        }
    }

    /// 曲が 1 つも無いときの案内の操作
    fn no_songs_input(&mut self, input: no_songs::Input) {
        let done = self.view.no_songs.input(input);
        self.no_songs_done(done);
    }

    fn no_songs_done(&mut self, (se, choice): (Option<Se>, Option<no_songs::Choice>)) {
        if let Some(se) = se {
            self.sfx.play(se);
        }
        match choice {
            Some(no_songs::Choice::Folder) => self.config_run(ItemId::AddSongDir),
            Some(no_songs::Choice::Import) => self.close_then(AfterClose::Import, Duration::ZERO),
            Some(no_songs::Choice::Drills) => self.close_then(AfterClose::Drills, Duration::ZERO),
            Some(no_songs::Choice::Title) => self.go_to_title(),
            None => {}
        }
    }

    /// 選曲の「戻る」（Esc と LC。v2 の ActionCancel）。BOX の中なら 1 つ上へ出て、
    /// 一番上ならタイトルへ（v2 はすぐ切り替え、タイトルが白から出る）
    fn select_cancel(&mut self) {
        self.sfx.play(Se::Cancel);
        if self.view.search.is_some() {
            self.close_search();
        } else if self.songs.back() {
            self.view.jumped();
            // 続けて叩いた LC で、タイトルまで戻らない
            self.gate.hold_acts(Instant::now());
        } else {
            self.sfx.preview(None);
            self.go_to_title();
        }
    }

    /// 練習メニューを開いているときのキー
    fn on_menu_key(&mut self, code: KeyCode) {
        let input = match code {
            KeyCode::ArrowUp => MenuInput::Up,
            KeyCode::ArrowDown => MenuInput::Down,
            KeyCode::ArrowLeft => MenuInput::Left,
            KeyCode::ArrowRight => MenuInput::Right,
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => MenuInput::Decide,
            KeyCode::Escape | KeyCode::Backspace => MenuInput::Cancel,
            KeyCode::Comma | KeyCode::Period => {
                if let Some(m) = &mut self.menu {
                    m.setup
                        .nudge_speed(if code == KeyCode::Comma { -1 } else { 1 });
                    self.menu_response(practice_menu::Response {
                        se: Some(Se::Move),
                        done: None,
                    });
                }
                return;
            }
            _ => return,
        };
        self.menu_input(input);
    }

    /// 今の画面の中の、今いる段（設定の左の列と一覧、練習メニューの設定、結果のページなど）
    fn depth(&self) -> u32 {
        if let Some(q) = &self.quick {
            return q.depth();
        }
        if let Some(m) = &self.menu {
            return u32::from(m.in_settings());
        }
        match &self.screen {
            Screen::Config(v, _) => v.depth(),
            Screen::Drills(v) => v.column(),
            Screen::Result(_, v) => v.page as u32,
            Screen::Select => u32::from(self.view.search.is_some()),
            _ => 0,
        }
    }

    /// 今の場面を門に見せる（変わっていれば、少しのあいだパッドと Esc を受け付けない。`input_gate`）
    fn track_scene(&mut self) {
        let screen = std::mem::discriminant(&self.screen);
        // 確かめは開いた画面でだけ（画面が変わったら閉じ、1 回目も忘れる）
        if self.confirm.as_ref().is_some_and(|c| c.screen != screen) {
            self.confirm = None;
            self.guard.clear();
        }
        let scene = Scene {
            screen,
            menu: self.menu.is_some(),
            // 読み込みの画面の特殊な音の板も、簡易設定の板と同じく開け閉めで少し止める
            quick: self.quick.is_some()
                || matches!(&self.screen, Screen::Loading(l) if l.board_open())
                // 拾ったチョークを確かめる画面も、開け閉めで少し止める（開いた FT の続きでずらさない）
                || matches!(&self.screen, Screen::Result(_, v) if v.review.is_some())
                // 遅れを測り終えて結果を出した直後も（叩いた続きで選ばないように）
                || matches!(&self.screen, Screen::Sync(v, _) if !v.tapping()),
            mixer: self.mixer.is_some() || self.reader.is_some(),
            confirm: self.confirm.is_some(),
            result: matches!(self.screen, Screen::Result(..)),
            // パッドの割り当てを待っているあいだも（割り当て終えた打撃の続きで動かさない）
            check: self.checking()
                || matches!(&self.screen, Screen::Config(v, _) if v.wants_raw())
                || self.quick.as_ref().is_some_and(|q| q.wants_raw()),
            step: match &self.screen {
                Screen::Welcome(v, _) => v.scene(),
                Screen::Title => match &self.crash {
                    None => 0,
                    Some((_, view)) => 1 + usize::from(view.opened()),
                },
                _ => 0,
            },
            level: self.depth(),
        };
        if self
            .gate
            .observe(scene, self.shutter.covers(), Instant::now())
        {
            self.stepping = None;
        }
    }

    /// パッド `lane` が、今の画面で曲や項目を送るだけの操作か（ほかは決定・戻る・並べ替え・ページの切り替えなど）。
    /// 送るパッドは速く続けて叩くので、弱い打撃もそのまま受ける
    fn only_steps(&self, lane: DrumLane) -> bool {
        let up_down = matches!(lane, DrumLane::HT | DrumLane::LT);
        let sideways = matches!(lane, DrumLane::SD | DrumLane::FT);
        if self.confirm.is_some() {
            return false;
        }
        if self.mixer.is_some() {
            return up_down || sideways;
        }
        if self.reader.is_some() {
            return up_down;
        }
        if let Some(q) = &self.quick {
            return up_down || sideways && q.steps_sideways();
        }
        match &self.screen {
            Screen::Config(v, _) => up_down || sideways && v.steps_sideways(),
            Screen::Drills(v) => up_down || sideways && v.steps_sideways(),
            // 選曲の SD・FT は並べ替え。練習メニューでは値を変える
            Screen::Select => up_down || sideways && self.menu.is_some(),
            Screen::Records(_) | Screen::Dev(..) | Screen::Loading(_) => up_down || sideways,
            // 結果の 1 ページ目の HT・LT はページの切り替え、SD・FT はもう一度と補正
            Screen::Result(_, v) if v.review.is_some() => up_down || sideways,
            Screen::Result(_, v) => up_down && v.choosing(),
            _ => up_down,
        }
    }

    /// 決定や戻るなどとして受ける強さで叩いたか（二度打ちの 2 つ目も受けない）
    fn hard_enough(&mut self, hit: MenuHit) -> bool {
        let needed = self.config.settings.menu_firmness().needed();
        self.menu_pads.judge(hit, needed, Instant::now()) == Verdict::Take
    }

    /// パッドの 1 打を、今の画面で受けるか。場面が変わった直後と、そのあと叩き続けているあいだは受けない
    /// （前の画面で叩いた続きが効かないように）。決定や戻るなどは、触れただけの弱い打撃も受けない
    fn takes_pad(&mut self, hit: MenuHit) -> bool {
        let now = Instant::now();
        if hit.clicked {
            // 画面の行や下の説明を押した分。送るだけのものは、開いた直後でもすぐ動かす
            return if self.only_steps(hit.lane) {
                self.gate.scroll(now)
            } else {
                self.gate.click(now)
            };
        }
        if self.only_steps(hit.lane) {
            return self.gate.step(now);
        }
        // 触れただけの打撃では、受けない時間を延ばさない
        let soft = hit.strength < self.config.settings.menu_firmness().needed();
        if soft {
            return self.gate.open(now) && self.hard_enough(hit);
        }
        self.gate.act(now) && self.hard_enough(hit)
    }

    /// パッド `lane` が 2 回叩いて確かめる操作なら、それ（結果の SD・RD・HH と 1 ページ目の FT、
    /// 基礎練習の HH・RD、リプレイの RD）
    fn guarded_for(&self, lane: DrumLane) -> Option<Guarded> {
        if self.quick.is_some() || self.menu.is_some() {
            return None;
        }
        // 拾ったチョークを確かめる画面では、CY で書くだけ
        if let Screen::Result(_, view) = &self.screen
            && view.review.is_some()
        {
            return (lane == DrumLane::CY).then_some(Guarded::WriteChokes);
        }
        match (&self.screen, lane) {
            (Screen::Result(..), DrumLane::SD) => Some(Guarded::Retry),
            // 練習・基礎練習の結果の RD は戻るだけ（練習メニュー・基礎練習の画面へ）
            (Screen::Result(o, _), DrumLane::RD) if o.practice.is_none() && o.drill.is_none() => {
                Some(Guarded::Practice)
            }
            // 詳しい結果では、拾ったチョークがあればそれを確かめる
            (Screen::Result(o, view), DrumLane::HH | DrumLane::HHO)
                if view.page == Page::Analysis && o.picked_chokes.is_some() =>
            {
                Some(Guarded::Chokes)
            }
            (Screen::Result(..), DrumLane::HH | DrumLane::HHO) => Some(Guarded::Replay),
            // 詳しい結果の FT は 1 ページ目に戻る
            (Screen::Result(_, view), DrumLane::FT) if view.page == Page::Summary => {
                Some(Guarded::Advice)
            }
            (Screen::Drills(_), DrumLane::HH | DrumLane::HHO) => Some(Guarded::DrillWay),
            (Screen::Drills(_), DrumLane::RD) => Some(Guarded::DrillLead),
            (Screen::Replay(_), DrumLane::RD) => Some(Guarded::ReplayPractice),
            _ => None,
        }
    }

    /// 確かめの文。今は効かない操作（おすすめの補正が無い、リプレイが無いなど）なら None
    fn guard_question(&self, action: Guarded) -> Option<String> {
        let q = match (&self.screen, action) {
            (Screen::Result(o, _), Guarded::Retry) => {
                if o.drill.is_some() {
                    t("Run this drill again?", "このドリルをもう一度しますか？")
                } else if o.practice_options().is_some() {
                    t(
                        "Practice again with the same settings?",
                        "同じ設定でもう一度練習しますか？",
                    )
                } else {
                    t("Play this song again?", "この曲をもう一度遊びますか？")
                }
            }
            (Screen::Result(o, view), Guarded::Practice) if o.today.is_none() => {
                if let Some(s) = view.spot() {
                    let label = practice::section_label(s);
                    return Some(tf!("Practice {label}?", "{label} を練習しますか？"));
                }
                t(
                    "Open the practice menu for this song?",
                    "この曲の練習メニューを開きますか？",
                )
            }
            (Screen::Result(o, _), Guarded::Replay) if o.session_id.is_some() && o.plain() => t(
                "Watch the replay of this play?",
                "今のプレイのリプレイを見ますか？",
            ),
            (Screen::Result(o, view), Guarded::Advice) if view.page == Page::Summary => {
                let lag = o.lag.as_ref()?;
                if lag.applied.is_some() {
                    t("Undo the suggested offset?", "補正を元に戻しますか？")
                } else if lag.advice.changes() {
                    t("Use the suggested offset?", "おすすめの補正にしますか？")
                } else {
                    return None;
                }
            }
            (Screen::Result(o, view), Guarded::Chokes) if view.page == Page::Analysis => {
                let picked = o.picked_chokes.as_ref()?;
                if picked.written.is_some() {
                    t(
                        "Remove the chokes you added to the chart?",
                        "譜面に書き足したチョークを元に戻しますか？",
                    )
                } else {
                    return Some(tf!(
                        "Add the {} chokes you played to the chart?",
                        "拾ったチョーク {} か所を譜面に書き足しますか？",
                        picked.list.len()
                    ));
                }
            }
            (Screen::Result(_, view), Guarded::WriteChokes) => {
                let k = view.review.as_ref()?.chosen();
                if k == 0 {
                    return None;
                }
                return Some(tf!(
                    "Write the {k} chokes to the chart?",
                    "チョーク {k} か所を譜面に書き足しますか？"
                ));
            }
            (Screen::Drills(m), Guarded::DrillWay) if m.can_change_way() => {
                return Some(tf!(
                    "Change the mode to {}?",
                    "やり方を「{}」に変えますか？",
                    m.next_way_name()
                ));
            }
            (Screen::Drills(m), Guarded::DrillLead) if m.can_change_way() => {
                return Some(tf!(
                    "Switch to {}?",
                    "手順を「{}」に変えますか？",
                    m.other_lead_name()
                ));
            }
            (Screen::Replay(_), Guarded::ReplayPractice) => t(
                "Practice these 2 measures?",
                "この 2 小節を区間練習しますか？",
            ),
            _ => return None,
        };
        Some(q.to_owned())
    }

    /// 2 回叩いて確かめる操作のパッド。1 回目は画面の下に知らせるだけ、続けて 2 回目で確かめを出す
    fn guarded_pad(&mut self, lane: DrumLane, action: Guarded, at_us: i64) {
        let Some(question) = self.guard_question(action) else {
            self.guard.clear();
            return;
        };
        if !self.guard.hit(lane, action, at_us, Instant::now()) {
            return;
        }
        // 確かめる画面を開くだけなら、確かめを出さずに開く（書くのはその画面で確かめてから）
        if action == Guarded::Chokes
            && matches!(&self.screen, Screen::Result(o, _)
                if o.picked_chokes.as_ref().is_some_and(|p| p.written.is_none()))
        {
            self.guard.clear();
            self.open_choke_review();
            return;
        }
        self.sfx.play(Se::Change);
        self.confirm = Some(Confirm {
            action,
            screen: std::mem::discriminant(&self.screen),
            question,
            note: String::new(),
        });
    }

    /// 確かめに答えた（`yes` ならその操作をする）
    fn answer_confirm(&mut self, yes: bool) {
        let Some(c) = self.confirm.take() else {
            return;
        };
        self.guard.clear();
        if !yes {
            self.sfx.play(Se::Cancel);
            return;
        }
        match c.action {
            Guarded::Retry => self.result_action(ui::ResultAction::Retry),
            Guarded::Practice => {
                let spot = match &self.screen {
                    Screen::Result(_, view) => view.spot(),
                    _ => None,
                };
                self.result_action(ui::ResultAction::Practice(spot));
            }
            Guarded::Replay => self.result_replay(),
            Guarded::Advice => self.toggle_result_advice(),
            Guarded::Chokes => self.toggle_picked_chokes(),
            Guarded::WriteChokes => self.write_reviewed_chokes(),
            Guarded::DrillWay => self.drills_input(drill_menu::Input::Way),
            Guarded::DrillLead => self.drills_input(drill_menu::Input::Lead),
            Guarded::ReplayPractice => self.replay_input(DrumLane::RD),
            Guarded::DeletePlay(session) => self.delete_play(session),
        }
    }

    /// ランキングの記録を消す（確かめたあと）
    fn delete_play(&mut self, session: i64) {
        if !self.history.delete_play(session) {
            self.sfx.play(Se::Cancel);
            self.toast(t("Couldn't delete the record", "記録を消せませんでした").to_owned());
            return;
        }
        self.sfx.play(Se::Change);
        // ベストの達成率やランクも、残った記録で出し直す
        self.songs.set_stats(self.history.chart_stats());
        self.ranking.invalidate();
        self.toast(t("Record deleted", "記録を消しました").to_owned());
    }

    /// 間違えて始めた曲から戻る（読み込み中と、最初の叩く音符の少し前まで、LC を続けて 2 回）。
    /// 記録には残さず、始めた所（選曲・練習メニュー・基礎練習の画面・今日のメニュー）へ戻る
    fn back_out(&mut self, at_us: i64) {
        if self.after_close.is_some() {
            return;
        }
        let double = self.last_lc_us.is_some_and(|t| at_us - t <= DOUBLE_HIT_US);
        self.last_lc_us = (!double).then_some(at_us);
        if !double {
            return;
        }
        let today = self.today.as_ref().is_some_and(|p| p.current.is_some());
        let (next, delay) = match &mut self.screen {
            Screen::Loading(_) => {
                self.sfx.stop_loading();
                (AfterClose::Select, LOADING_CANCEL_CLOSE_DELAY)
            }
            Screen::Play(play, _) if play.before_first_note() => {
                play.discard();
                play.silence();
                let next = if today && (play.drill.is_some() || play.practice.is_some()) {
                    AfterClose::TodayMenu
                } else if play.drill.is_some() {
                    AfterClose::Drills
                } else if let Some(o) = play.practice_options() {
                    AfterClose::Setup(play.path.clone(), Some(o), None)
                } else {
                    AfterClose::Select
                };
                (next, Duration::ZERO)
            }
            _ => return,
        };
        log::info!("backed out of a play before the first note");
        self.sfx.play(Se::Cancel);
        self.close_then(next, delay);
    }

    /// 読み込みの画面のパッド。特殊な音の板を出していれば HT 上・LT 下・SD/FT と CY/RD で切り替えか始める、
    /// 出していなければ HH 2 回で出し直す
    fn loading_pad(&mut self, lane: DrumLane, at_us: i64) {
        let Screen::Loading(l) = &mut self.screen else {
            return;
        };
        if l.board_open() {
            let input = match lane {
                DrumLane::HT => BoardInput::Up,
                DrumLane::LT => BoardInput::Down,
                DrumLane::SD => BoardInput::Left,
                DrumLane::FT => BoardInput::Right,
                DrumLane::CY | DrumLane::RD => BoardInput::Decide,
                _ => return,
            };
            self.board_input(input);
            return;
        }
        if !matches!(lane, DrumLane::HH | DrumLane::HHO) || !l.has_kind_line() {
            return;
        }
        if self.last_hh_us.is_some_and(|t| at_us - t <= DOUBLE_HIT_US) {
            self.last_hh_us = None;
            self.reopen_kind_board();
        } else {
            self.last_hh_us = Some(at_us);
        }
    }

    /// 特殊な音の板の操作
    fn board_input(&mut self, input: BoardInput) {
        self.board_do(|l| l.board_input(input));
    }

    /// 特殊な音の板を動かす。「この設定で始める」なら選んだ扱いをこの曲（難易度すべて）に覚える。
    /// 全部の曲の扱いは設定の画面で変える
    fn board_do(&mut self, f: impl FnOnce(&mut Loading) -> Option<BoardResult>) {
        let Screen::Loading(l) = &mut self.screen else {
            return;
        };
        match f(l) {
            Some(BoardResult::Moved) => self.sfx.play(Se::Move),
            Some(BoardResult::Changed) => self.sfx.play(Se::Change),
            Some(BoardResult::Start(choice)) => {
                self.sfx.play(Se::Decide);
                let path = l.path().to_owned();
                let base = l.base_places();
                let charts = self.songs.song_charts(&path);
                // 設定のままの種類は覚えない（あとで設定を変えたらこの曲にも効く）。ほかの難易度で選んだ種類は残す
                for chart in &charts {
                    let old = self.history.song_sound_kinds(chart);
                    let kinds = sound_kinds::song_places_to_keep(&old, &choice.kinds, base);
                    if kinds != old {
                        self.history.set_song_sound_kinds(chart, &kinds);
                    }
                }
                // 「この曲は次から聞かずに」はこの曲だけ（決めていない曲は今までどおり聞く）
                if let Some(quiet) = choice.dont_ask {
                    self.history.set_song_sound_kinds_quiet(&charts, quiet);
                }
                self.track_scene();
            }
            None => {}
        }
    }

    /// 聞かずに始める曲で、特殊な音の板を出し直す（HH 2 回・Tab）
    fn reopen_kind_board(&mut self) {
        if let Screen::Loading(l) = &mut self.screen
            && l.reopen_board()
        {
            self.sfx.play(Se::Decide);
            self.track_scene();
        }
    }

    /// メニューの画面での電子ドラムの操作（上流の割り当てがもと）。
    /// HT で上、LT で下、CY か RD で決定、LC で戻る。選曲は HH を 2 回で難易度、RD で簡易設定（決定は CY だけ）。
    /// 結果は SD でもう一度、RD で区間練習、CY か LC で選曲へ（練習の結果なら CY・RD・LC で練習メニューへ）。
    /// 足で踏むパッド（BD・LP・LBD）は演奏の合間に踏んでしまうので、メニューの操作には使わない
    fn on_menu_pad(&mut self, hit: MenuHit) {
        if self.after_close.is_some() || self.applying.is_some() {
            return;
        }
        let MenuHit { lane, at_us, .. } = hit;
        self.stepping = None;
        self.track_scene();
        // 読み込み中は、間違えて始めた曲から LC 2 回で戻る（叩き続けていても効く）。
        // ほかのパッドは特殊な音の板の操作と、HH 2 回で板を出し直すことだけ
        if matches!(self.screen, Screen::Loading(_)) {
            if lane == DrumLane::LC {
                if self.hard_enough(hit) {
                    self.back_out(at_us);
                }
            } else if self.takes_pad(hit) {
                self.loading_pad(lane, at_us);
            }
            return;
        }
        // 遅れを合わせる画面で測っているあいだは、叩いた時刻をそのまま渡す（LC だけは「やめる」）
        if let Screen::Sync(view, _) = &mut self.screen
            && view.tapping()
            && lane != DrumLane::LC
        {
            if !matches!(lane, DrumLane::BD | DrumLane::LP | DrumLane::LBD) {
                view.hit(at_us);
            }
            return;
        }
        if !self.takes_pad(hit) {
            return;
        }
        // 確かめを開いていれば、CY ではい、LC でいいえ。ほかのパッドは効かない
        if self.confirm.is_some() {
            match lane {
                DrumLane::CY => self.answer_confirm(true),
                DrumLane::LC => self.answer_confirm(false),
                _ => {}
            }
            return;
        }
        // 1 打では戻しにくい操作は、同じパッドを続けて 2 回叩いてから確かめる
        if let Some(action) = self.guarded_for(lane) {
            self.guarded_pad(lane, action, at_us);
            return;
        }
        self.guard.clear();
        // ドラムの音のバランスの画面（足のパッドは使わない）
        if self.mixer.is_some() {
            let input = match lane {
                DrumLane::HT => MixerInput::Up,
                DrumLane::LT => MixerInput::Down,
                DrumLane::SD => MixerInput::Left,
                DrumLane::FT => MixerInput::Right,
                DrumLane::CY | DrumLane::RD => MixerInput::Switch,
                DrumLane::LC => MixerInput::Back,
                _ => return,
            };
            self.mixer_input(input);
            return;
        }
        if self.reader.is_some() {
            let input = match lane {
                DrumLane::HT => reader::Input::Up,
                DrumLane::LT => reader::Input::Down,
                DrumLane::CY | DrumLane::RD => reader::Input::Decide,
                DrumLane::LC => reader::Input::Cancel,
                _ => return,
            };
            self.reader_do(|r| r.input(input));
            return;
        }
        if self.quick.is_some()
            && matches!(
                self.screen,
                Screen::Select | Screen::Play(..) | Screen::Welcome(..)
            )
        {
            // 設定の画面と同じパッドの役目
            let input = match lane {
                DrumLane::HT => ConfigInput::Up,
                DrumLane::LT => ConfigInput::Down,
                DrumLane::SD => ConfigInput::Left,
                DrumLane::FT => ConfigInput::Right,
                DrumLane::CY | DrumLane::RD => ConfigInput::Decide,
                DrumLane::LC => ConfigInput::Cancel,
                _ => return,
            };
            self.quick_input(input);
            return;
        }
        match &self.screen {
            Screen::Title if self.crash.is_some() => match lane {
                DrumLane::HT => self.crash_step(-1),
                DrumLane::LT => self.crash_step(1),
                DrumLane::CY | DrumLane::RD => self.crash_decide(),
                DrumLane::LC => self.crash_cancel(),
                _ => {}
            },
            Screen::Title => match lane {
                DrumLane::HT => self.title_move(-1),
                DrumLane::LT => self.title_move(1),
                DrumLane::CY | DrumLane::RD => self.title_decide(),
                _ => {}
            },
            Screen::Config(..) => {
                // パッドの役目は設定の画面の下に出す（HT 上、LT 下、SD 左、FT 右、CY・RD 決定、LC 戻る）
                let input = match lane {
                    DrumLane::HT => ConfigInput::Up,
                    DrumLane::LT => ConfigInput::Down,
                    DrumLane::SD => ConfigInput::Left,
                    DrumLane::FT => ConfigInput::Right,
                    DrumLane::CY | DrumLane::RD => ConfigInput::Decide,
                    DrumLane::LC => ConfigInput::Cancel,
                    _ => return,
                };
                self.config_input(input);
            }
            Screen::End(_) => {}
            // 画面の下の帯に出す役目（`RecordsView::hints`）。足のパッドは使わない
            Screen::Records(_) => {
                let input = match lane {
                    DrumLane::HT => RecordsInput::Up,
                    DrumLane::LT => RecordsInput::Down,
                    DrumLane::SD => RecordsInput::Left,
                    DrumLane::FT => RecordsInput::Right,
                    DrumLane::CY => RecordsInput::Decide,
                    DrumLane::LC => RecordsInput::Cancel,
                    _ => return,
                };
                self.records_input(input);
            }
            // 画面の下の帯に出す役目（`DevView::hints`）。MIDI を記録しているあいだは届かない
            Screen::Dev(..) => {
                let input = match lane {
                    DrumLane::HT => dev_view::DevInput::Up,
                    DrumLane::LT => dev_view::DevInput::Down,
                    DrumLane::SD => dev_view::DevInput::Left,
                    DrumLane::FT => dev_view::DevInput::Right,
                    DrumLane::CY => dev_view::DevInput::Decide,
                    DrumLane::LC => dev_view::DevInput::Cancel,
                    _ => return,
                };
                self.dev_input(input);
            }
            // 画面の下の帯に出す役目。測っているあいだの打撃は、ここまで来ない
            Screen::Sync(..) => {
                let input = match lane {
                    DrumLane::HT => sync_view::Input::Up,
                    DrumLane::LT => sync_view::Input::Down,
                    DrumLane::CY | DrumLane::RD => sync_view::Input::Decide,
                    DrumLane::LC => sync_view::Input::Cancel,
                    _ => return,
                };
                self.sync_input(input);
            }
            Screen::Welcome(..) => {
                let input = match lane {
                    DrumLane::HT => welcome::Input::Up,
                    DrumLane::LT => welcome::Input::Down,
                    DrumLane::CY | DrumLane::RD => welcome::Input::Decide,
                    DrumLane::LC => welcome::Input::Cancel,
                    _ => return,
                };
                self.guide_input(input);
            }
            Screen::Select => {
                // ランキングはキーボードとマウスだけ。パッドを叩いたら板から出て、いつもの選曲の操作にする
                self.ranking.focus = false;
                if self.menu.is_some() {
                    // 設定の画面と同じパッドの役目（SD・FT で区間や値をその場で変える）
                    let input = match lane {
                        DrumLane::HT => MenuInput::Up,
                        DrumLane::LT => MenuInput::Down,
                        DrumLane::SD => MenuInput::Left,
                        DrumLane::FT => MenuInput::Right,
                        DrumLane::CY | DrumLane::RD => MenuInput::Decide,
                        DrumLane::LC => MenuInput::Cancel,
                        _ => return,
                    };
                    self.menu_input(input);
                    return;
                }
                if self.songs.none_found() {
                    match lane {
                        DrumLane::HT => self.no_songs_input(no_songs::Input::Up),
                        DrumLane::LT => self.no_songs_input(no_songs::Input::Down),
                        DrumLane::CY | DrumLane::RD => self.no_songs_input(no_songs::Input::Decide),
                        DrumLane::LC => self.select_cancel(),
                        _ => {}
                    }
                    return;
                }
                match lane {
                    DrumLane::HT | DrumLane::LT => {
                        self.move_cursor(if lane == DrumLane::HT { -1 } else { 1 });
                    }
                    // v2 と同じく SD と FT で並べ替え
                    DrumLane::SD => self.change_sort(-1),
                    DrumLane::FT => self.change_sort(1),
                    DrumLane::CY => self.select_action(ui::SelectAction::Enter),
                    // 簡易設定（v2 は BD 2 回だが、足は演奏の合間に踏んでしまうので手で叩く RD にした）
                    DrumLane::RD => self.open_quick(),
                    // v2 と同じく LC は Esc と同じ（BOX の中なら出て、一番上ならタイトルへ）
                    DrumLane::LC => self.select_cancel(),
                    DrumLane::HH | DrumLane::HHO => {
                        if self.last_hh_us.is_some_and(|t| at_us - t <= DOUBLE_HIT_US) {
                            self.last_hh_us = None;
                            self.cycle_level();
                        } else {
                            self.last_hh_us = Some(at_us);
                        }
                    }
                    _ => {}
                }
            }
            // 拾ったチョークを確かめる画面（CY で書くのは `guarded_for`）
            Screen::Result(_, view) if view.review.is_some() => {
                use choke_review::Input as R;
                let input = match lane {
                    DrumLane::HT => R::Up,
                    DrumLane::LT => R::Down,
                    DrumLane::SD => R::Shift(-1),
                    DrumLane::FT => R::Shift(1),
                    DrumLane::HH | DrumLane::HHO => R::NextGrid,
                    DrumLane::RD => R::Toggle,
                    DrumLane::LC => {
                        self.close_choke_review();
                        return;
                    }
                    _ => return,
                };
                self.review_input(input);
            }
            // 画面の下の帯に出す役目（`ResultView::hints`）
            Screen::Result(o, _) => match lane {
                // 今日のメニューの結果では CY で次へ
                DrumLane::CY if o.today.is_some() => self.result_action(ui::ResultAction::Next),
                DrumLane::CY | DrumLane::LC => self.result_action(ui::ResultAction::Back),
                // 練習・基礎練習の結果の RD は戻る（練習メニュー・基礎練習の画面へ）。
                // もう一度の SD、区間練習の RD、リプレイの HH、補正の FT は 2 回叩いて確かめる（`guarded_for`）
                DrumLane::RD => self.result_action(ui::ResultAction::Practice(None)),
                // 選曲と同じく HT と LT で動かす
                DrumLane::HT => self.result_up_down(-1),
                DrumLane::LT => self.result_up_down(1),
                // 詳しい結果から 1 ページ目へ（1 ページ目の FT は補正のおすすめで、上の `guarded_for` が受ける）
                DrumLane::FT => self.turn_result(),
                _ => {}
            },
            Screen::Replay(_) => self.replay_input(lane),
            // 設定の画面と同じパッドの役目（SD・FT でテンポ）
            Screen::Drills(_) => {
                let input = match lane {
                    DrumLane::HT => drill_menu::Input::Up,
                    DrumLane::LT => drill_menu::Input::Down,
                    DrumLane::SD => drill_menu::Input::Left,
                    DrumLane::FT => drill_menu::Input::Right,
                    DrumLane::CY => drill_menu::Input::Decide,
                    // やり方（HH）と手順（RD）は 2 回叩いて確かめる（`guarded_for`）
                    DrumLane::LC => drill_menu::Input::Cancel,
                    _ => return,
                };
                self.drills_input(input);
            }
            Screen::Loading(_) | Screen::Play(..) => {}
        }
    }

    /// 結果の画面の「ずれ」の板のおすすめにする。もうしていれば、もとに戻す
    fn toggle_result_advice(&mut self) {
        // 板は 1 ページ目だけに出す
        let Screen::Result(o, view) = &self.screen else {
            return;
        };
        if view.page != Page::Summary {
            return;
        }
        let Some(lag) = &o.lag else {
            return;
        };
        let (advice, applied) = (lag.advice, lag.applied);
        if applied.is_none() && !advice.changes() {
            return;
        }
        let charts = lag.charts.clone();
        let offset_ms = charts.first().map_or(0.0, |p| self.history.song_offset(p));
        self.timing = Some(SongTiming {
            charts,
            offset_ms,
            advice,
            kit: None,
            kit_for: None,
        });
        let applied = match applied {
            Some((global, song)) => {
                self.set_offsets(global, song);
                self.sfx.play(Se::Cancel);
                None
            }
            None => {
                let before = self.apply_advice(&advice);
                self.sfx.play(Se::Decide);
                Some(before)
            }
        };
        if let Screen::Result(o, _) = &mut self.screen
            && let Some(lag) = &mut o.lag
        {
            lag.applied = applied;
        }
    }

    /// 結果の画面の 2 ページ目で、自分で握って拾ったチョークを確かめる画面を開く。書き足した直後なら元に戻す
    fn toggle_picked_chokes(&mut self) {
        let Screen::Result(o, view) = &self.screen else {
            return;
        };
        if view.page != Page::Analysis || view.review.is_some() {
            return;
        }
        let Some(picked) = &o.picked_chokes else {
            return;
        };
        let Some(w) = &picked.written else {
            self.open_choke_review();
            return;
        };
        let path = o.path.clone();
        match choke_pick::undo(&path, w) {
            Ok(true) => {
                self.sfx.play(Se::Cancel);
                self.toast(
                    t(
                        "Removed the added chokes.",
                        "書き足したチョークを元に戻しました。",
                    )
                    .to_owned(),
                );
            }
            Ok(false) => {
                self.sfx.play(Se::Cancel);
                self.toast(
                    t(
                        "The chart was changed after adding, so it was left as it is.",
                        "書き足したあとに譜面が変わっていたので、そのままにしました。",
                    )
                    .to_owned(),
                );
                return;
            }
            Err(e) => {
                self.toast(tf!(
                    "Could not change the chart: {e}",
                    "譜面を書き換えられませんでした: {e}"
                ));
                return;
            }
        }
        if let Screen::Result(o, _) = &mut self.screen
            && let Some(p) = &mut o.picked_chokes
        {
            p.written = None;
        }
    }

    /// 拾ったチョークを確かめる画面を開く（結果の 2 ページ目から。まだ譜面に書いていないとき）
    fn open_choke_review(&mut self) {
        let Screen::Result(o, view) = &self.screen else {
            return;
        };
        let Some(picked) = o.picked_chokes.as_ref().filter(|p| p.written.is_none()) else {
            return;
        };
        if view.review.is_some() {
            return;
        }
        let looks = play_view::Looks::from_settings(&self.config.settings);
        let auto = self.rules().auto_mix;
        let opened = choke_review::ChokeReview::open(
            &o.path,
            &o.title,
            &picked.list,
            looks,
            self.sfx.rate(),
            auto,
        );
        match opened {
            Ok(r) => {
                self.sfx.play(Se::Decide);
                if let Screen::Result(_, view) = &mut self.screen {
                    view.review = Some(Box::new(r));
                }
            }
            Err(e) => {
                log::warn!("チョークを確かめる画面を開けませんでした: {e:#}");
                self.toast(tf!(
                    "Could not read the chart: {e}",
                    "譜面を読めませんでした: {e}"
                ));
            }
        }
    }

    /// 拾ったチョークを確かめる画面を閉じて結果の 2 ページ目に戻る（直したものは覚えておく）
    fn close_choke_review(&mut self) {
        let Screen::Result(o, view) = &mut self.screen else {
            return;
        };
        let Some(mut r) = view.review.take() else {
            return;
        };
        r.close(&mut self.sfx);
        if let Some(p) = &mut o.picked_chokes {
            p.list = r.list;
        }
        self.sfx.play(Se::Cancel);
    }

    /// 確かめる画面で書くことにしたチョークを譜面に書き足し、結果の 2 ページ目に戻る
    fn write_reviewed_chokes(&mut self) {
        let Screen::Result(o, view) = &mut self.screen else {
            return;
        };
        let Some(r) = &view.review else {
            return;
        };
        let k = r.chosen();
        if k == 0 {
            self.toast(
                t(
                    "No chokes are chosen to add.",
                    "書くことにしたチョークがありません。",
                )
                .to_owned(),
            );
            return;
        }
        let list = r.list.clone();
        let path = o.path.clone();
        let backups = Config::dir().map_or_else(
            || std::env::temp_dir().join("DTXManiaST-chart-backups"),
            |d| d.join("chart-backups"),
        );
        match choke_pick::write(&path, &list, &backups) {
            Ok(w) => {
                if let Screen::Result(o, view) = &mut self.screen {
                    if let Some(mut r) = view.review.take() {
                        r.close(&mut self.sfx);
                    }
                    if let Some(p) = &mut o.picked_chokes {
                        p.list = list;
                        p.written = Some(w);
                    }
                }
                self.sfx.play(Se::Decide);
                self.toast(tf!(
                    "Added {k} chokes to the chart. They're judged from the next play.",
                    "チョークを {k} か所、譜面に書き足しました。次から判定されます。"
                ));
            }
            Err(e) => {
                self.toast(tf!(
                    "Could not change the chart: {e}",
                    "譜面を書き換えられませんでした: {e}"
                ));
            }
        }
    }

    /// 拾ったチョークを確かめる画面の操作
    fn review_input(&mut self, input: choke_review::Input) {
        let Screen::Result(_, view) = &mut self.screen else {
            return;
        };
        let Some(r) = &mut view.review else {
            return;
        };
        if let Some(se) = r.input(input, &mut self.sfx) {
            self.sfx.play(se);
        }
    }

    /// シンバルのパッドを握った（メニューの画面で）。拾ったチョークを確かめる画面なら、試聴している所を置き直す
    fn on_menu_grip(&mut self, lane: DrumLane, at_us: i64) {
        let Screen::Result(o, view) = &self.screen else {
            return;
        };
        if view.review.is_none() || self.confirm.is_some() || self.after_close.is_some() {
            return;
        }
        let offset = self.config.input_offset_ms + self.history.song_offset(&o.path);
        let groups = self.rules().groups;
        let Screen::Result(_, view) = &mut self.screen else {
            return;
        };
        if let Some(r) = &mut view.review
            && let Some(se) = r.grip(lane, at_us, offset, &groups, &mut self.sfx)
        {
            self.sfx.play(se);
        }
    }

    /// 結果の画面の HT（-1）と LT（1）。詳しい結果では練習する所を選び、ほかではページを切り替える
    fn result_up_down(&mut self, by: i32) {
        match &self.screen {
            Screen::Result(_, view) if view.choosing() => self.choose_spot(by),
            _ => self.turn_result(),
        }
    }

    /// 結果の画面のページを切り替える
    fn turn_result(&mut self) {
        if let Screen::Result(_, view) = &mut self.screen {
            view.turn();
            self.sfx.play(Se::Change);
        }
    }

    /// 詳しい結果で、練習する所を上（-1）か下（1）へ選び直す（端では何もしない）
    fn choose_spot(&mut self, by: i32) {
        if let Screen::Result(_, view) = &mut self.screen
            && view.choosing()
            && view.detail.step(by)
        {
            self.sfx.play(Se::Move);
        }
    }

    /// 難易度をひとつ上へ（v2 と同じく、BASIC〜MASTER はそれぞれの声で知らせる）
    fn cycle_level(&mut self) {
        let before = self.songs.level;
        self.songs.cycle_level();
        if self.songs.level != before {
            self.sfx.play(Se::level(self.songs.level));
        }
        self.remember_level();
    }

    /// 難易度のパネルを押した。その難易度の譜面があれば選ぶ
    fn pick_level(&mut self, level: usize) {
        if self.songs.pick_level(level) {
            self.sfx.play(Se::level(level));
            self.remember_level();
        }
    }

    /// 並べ替えを `delta` 個となりへ（v2 の ← → とパッドの SD・FT、アイコンを押す）
    fn change_sort(&mut self, delta: isize) {
        // 検索しているあいだは、並べ替えの帯を出していない
        if delta == 0 || self.view.search.is_some() {
            return;
        }
        let kind = self.songs.sort().step(delta);
        self.songs.set_sort(kind);
        self.view.sorted(delta);
        self.sfx.play(Se::Move);
        self.sfx.play(Se::Sort(kind));
    }

    /// 選んでいる曲をお気に入りにするか、外す（難易度はまとめて）。変えたら、お気に入りにしたかを返す
    fn toggle_favorite(&mut self) -> Option<bool> {
        let chart = self.songs.selected_chart()?;
        let charts = self.songs.song_charts(&chart);
        let on = !self.songs.is_favorite();
        let at = self.history.set_favorite(&charts, on)?;
        self.songs.set_favorite(&charts, on.then_some(at));
        Some(on)
    }

    /// 今いる BOX の中から 1 つを選ぶ（v2 の R）
    fn pick_random(&mut self) {
        if self.songs.len() == 0 {
            return;
        }
        self.songs.pick_random();
        self.view.jumped();
        self.sfx.play(Se::Move);
    }

    /// 選曲の並べ替えと選んでいる曲を、次に起動したときのために残す（曲を選んでいなければ、前に残した曲のまま）
    fn remember_place(&mut self) {
        let sort = match self.songs.sort() {
            SortKind::Default => "",
            kind => kind.key(),
        };
        let mut changed = false;
        if self.config.select_sort != sort {
            sort.clone_into(&mut self.config.select_sort);
            changed = true;
        }
        // 設定のファイルに書けない名前（UTF-8 でない）のファイルは残さない
        if let Some(chart) = self.songs.selected_chart()
            && let Some(chart) = chart.to_str()
            && self.config.select_chart != chart
        {
            chart.clone_into(&mut self.config.select_chart);
            changed = true;
        }
        if changed {
            self.config.save();
        }
    }

    fn remember_level(&mut self) {
        if self.config.level != self.songs.level {
            self.config.level = self.songs.level;
            self.config.save();
        }
    }

    fn select_action(&mut self, action: ui::SelectAction) {
        use ui::SelectAction as A;
        match action {
            A::Enter => {
                if self.no_drums_here() {
                    return;
                }
                let depth = self.songs.breadcrumbs().len();
                match self.songs.enter() {
                    Some(path) => {
                        // v2 と同じく、すぐ読み込みの画面へ切り替える
                        self.sfx.play(Se::Decide);
                        self.sfx.preview(None);
                        self.start(path);
                    }
                    None => {
                        self.view.jumped();
                        self.gate.hold_acts(Instant::now());
                        let left = self.songs.breadcrumbs().len() < depth;
                        self.sfx.play(if left { Se::Cancel } else { Se::Decide });
                    }
                }
            }
            A::Back => {
                if self.songs.back() {
                    self.view.jumped();
                    self.sfx.play(Se::Cancel);
                }
            }
            A::Rescan => rescan_songs(&mut self.songs, &self.config),
            A::Practice => {
                if self.no_drums_here() {
                    return;
                }
                // 上流のソートのポップアップと同じく、選曲画面の上に開く
                if let Some(path) = self.songs.selected_chart() {
                    self.sfx.play(Se::Decide);
                    self.open_setup(path, None, None);
                }
            }
        }
    }

    /// 選んでいる曲（ランダムなら、ここにある曲のどれも）にドラムの譜面が無ければ、そう知らせて `true`。
    /// 始めても音符が 1 つも流れてこないので、始めさせない
    fn no_drums_here(&mut self) -> bool {
        if !self.songs.no_drums_here() {
            return false;
        }
        self.sfx.play(Se::Cancel);
        let text = if self.songs.selected_song().is_some() {
            t(
                "This song has no drum chart",
                "この曲には、ドラムの譜面がありません",
            )
        } else {
            t(
                "No songs with a drum chart here",
                "ドラムの譜面がある曲が、ここにはありません",
            )
        };
        self.toast(text.into());
        true
    }

    fn result_action(&mut self, action: ui::ResultAction) {
        if self.after_close.is_some() {
            return;
        }
        let Screen::Result(o, _) = &self.screen else {
            return;
        };
        // 今日のメニューの結果からは、CY で次へ、LC で今日のメニューへ（もう一度はいつもどおり）
        if o.today.is_some() {
            match action {
                ui::ResultAction::Next => {
                    self.today_next();
                    return;
                }
                ui::ResultAction::Back => {
                    self.sfx.play(Se::Cancel);
                    self.close_then(AfterClose::TodayMenu, Duration::ZERO);
                    return;
                }
                ui::ResultAction::Retry => {}
                ui::ResultAction::Practice(_) => return,
            }
        } else if action == ui::ResultAction::Next {
            return;
        }
        // 基礎練習の結果からは、もう一度か基礎練習の画面へ
        if let Some(d) = &o.drill {
            let run = d.run.clone();
            match action {
                ui::ResultAction::Retry => {
                    self.sfx.play(Se::Decide);
                    self.close_then(AfterClose::Drill(run), Duration::ZERO);
                }
                _ => {
                    self.sfx.play(Se::Cancel);
                    self.close_then(AfterClose::Drills, Duration::ZERO);
                }
            }
            return;
        }
        let path = o.path.clone();
        let options = o.practice_options();
        let finished = o.practice.as_ref().map(|p| Finished {
            section: p.options.section,
            cleared: p.cleared,
            speed: p.options.speed.goal(),
        });
        match action {
            // 練習の結果からは、選曲でなく練習メニューへ戻る（次の苦手な所を選べるように。「曲を通して」は速度を）
            ui::ResultAction::Back | ui::ResultAction::Practice(None) if options.is_some() => {
                self.sfx.play(Se::Decide);
                self.close_then(AfterClose::Setup(path, options, finished), Duration::ZERO);
            }
            ui::ResultAction::Back => {
                // 上流と同じく戻る音を鳴らして選曲へ（v2：シャッターを閉じてから）
                self.sfx.play(Se::Cancel);
                self.close_then(AfterClose::Select, Duration::ZERO);
            }
            // 次へは今日のメニューの結果だけ
            ui::ResultAction::Next => {}
            // もう一度は特殊な音の扱いを聞かない（読み込みの画面の 1 行から HH 2 回で選び直せる）
            ui::ResultAction::Retry => match options {
                Some(o) => self.start_practice(path, o),
                None => self.open_loading(path, None, false),
            },
            ui::ResultAction::Practice(section) => {
                let previous = match section {
                    Some(section) => Some(self.practice_options(section)),
                    None => options,
                };
                self.close_then(AfterClose::Setup(path, previous, None), Duration::ZERO);
            }
        }
    }

    /// ファイルをウィンドウにドロップされた。譜面ならすぐ遊び、zip や曲のフォルダなら曲のフォルダへ写す
    fn on_drop(&mut self, path: PathBuf) {
        self.drop_hover.clear();
        if ui::is_chart_file(&path) {
            // シャッターを閉じているあいだは次の画面が決まっているので、曲を始めない
            if self.after_close.is_none() {
                self.start(path);
            }
            return;
        }
        // 他の DTXMania から引き継ぐ画面なら、ショートカットやフォルダから読む
        if self.on_import_page() {
            self.import_from_path(&path);
            return;
        }
        log::info!("dropped: {}", path.display());
        self.adder
            .add(path, self.config.add_dest(), self.config.song_dirs.clone());
    }

    /// 他の DTXMania から引き継ぐページを開いている（ドロップは曲の追加でなく設定を読む）
    fn on_import_page(&self) -> bool {
        matches!(&self.screen, Screen::Config(view, _) if matches!(
            view.page(),
            config_view::Page::Import | config_view::Page::ImportItems
        ))
    }

    /// 写し終えたものを受け取る。全部終わったら曲を探し直し、知らせを出す
    fn poll_adder(&mut self) {
        let done = self.adder.poll();
        if done.is_empty() {
            return;
        }
        for o in done {
            match &o {
                song_adder::Outcome::Added { dest, added, .. } => {
                    // 曲のフォルダが無かったときの写す先（ドキュメントの Songs）を曲のフォルダにする
                    if self.config.add_song_dir(dest.clone()) {
                        self.config.save();
                    }
                    if !added.already {
                        self.view.fresh.push(added.dir.clone());
                    }
                    if self.jump_to.is_none() {
                        self.jump_to = o.first_chart().map(std::path::Path::to_owned);
                    }
                }
                song_adder::Outcome::InLibrary { dir } => {
                    self.jump_to.get_or_insert_with(|| dir.clone());
                }
                song_adder::Outcome::Register { dir } => {
                    if self.config.add_song_dir(dir.clone()) {
                        self.config.save();
                    }
                    self.jump_to.get_or_insert_with(|| dir.clone());
                }
                song_adder::Outcome::Failed { .. } => {}
            }
            self.added.push(o);
        }
        if self.adder.busy() {
            return;
        }
        let batch = std::mem::take(&mut self.added);
        if let Some(text) = song_adder::summary(&batch) {
            self.toast_for(text, ADD_TOAST_FOR);
        }
        if batch
            .iter()
            .any(|o| !matches!(o, song_adder::Outcome::Failed { .. }))
        {
            rescan_songs(&mut self.songs, &self.config);
            self.rescanning_for_add = true;
        }
    }

    /// 追加した曲へ移ってよいか。選曲（練習メニューや簡易設定を開いていない）かタイトルにいるときだけ。
    /// 演奏や設定の途中では選んでいる曲を変えず、選曲に戻ってから移る
    fn can_reveal(&self) -> bool {
        self.after_close.is_none()
            && match self.screen {
                Screen::Title => true,
                Screen::Select => self.menu.is_none() && self.quick.is_none(),
                _ => false,
            }
    }

    /// 追加した曲を選曲で選ぶ。タイトルにいれば選曲へ移る
    fn show_added_song(&mut self) {
        let Some(target) = self.jump_to.take() else {
            return;
        };
        if !self.songs.reveal(&target) {
            return;
        }
        self.view.jumped();
        if matches!(self.screen, Screen::Title) {
            self.sfx.stop_title();
            self.close_then(AfterClose::Select, Duration::ZERO);
        }
    }

    fn redraw(&mut self) {
        if matches!(self.screen, Screen::Config(..)) {
            self.refresh_monitors(false);
        }
        self.sfx.check_output();
        self.output_events();
        let (Some(window), Some(state)) = (self.window.clone(), &mut self.egui_state) else {
            return;
        };
        self.perf.set_mode(perf::Mode::from_index(
            self.config.settings.choice(settings::MONITOR),
        ));
        self.perf.frames.begin();
        let input = state.take_egui_input(&window);
        let ports = self
            .midi
            .as_ref()
            .map(MidiIn::open_names)
            .unwrap_or_default();
        let mut pointer = Pointer::default();
        let toast = self
            .toast
            .as_ref()
            .filter(|(_, until)| Instant::now() < *until)
            .map(|(t, _)| t.clone())
            // 読み込めなかったなど、次に何かするまで出しておく知らせ
            .or_else(|| {
                let shown = matches!(
                    self.screen,
                    Screen::Title | Screen::Select | Screen::Drills(_) | Screen::Config(..)
                );
                self.message.clone().filter(|_| shown)
            });
        let scanning = self.songs.scanning().is_some();
        self.feed_perf();
        let paused_panel = self.quick.is_some() && matches!(self.screen, Screen::Play(..));
        // 叩いていた機器が外れて止めているあいだは、つなぎ直すまで出しておく
        let toast = toast.or_else(|| {
            let names = port_names(&self.lost_ports).filter(|_| paused_panel)?;
            Some(tf!(
                "{names} was disconnected\nPlug it back in to keep playing",
                "{names} の接続が切れました\nつなぎ直すと、続きから演奏できます"
            ))
        });
        let lanes_shown = matches!(
            self.screen,
            Screen::Play(..) | Screen::Loading(_) | Screen::Replay(_)
        );
        let on_title = matches!(self.screen, Screen::Title);
        self.poll_update();
        self.poll_rollback();
        self.title.set_update(self.updater.status());
        // 「更新しています」を少し見せてから閉じる（閉じたあと入れ替えて起動し直す）
        if self
            .applying
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= APPLY_SHOW)
        {
            self.quit = true;
        }
        self.shutter.update(Instant::now());
        let egui_ctx = self.egui_ctx.clone();
        let hide_pointer = self.quick.is_none()
            && self.confirm.is_none()
            && matches!(
                self.screen,
                Screen::Play(..) | Screen::Loading(_) | Screen::Replay(_)
            );
        let output = egui_ctx.run_ui(input, |ui| {
            self.draw_screen(ui, &ports, scanning);
            let ctx = ui.ctx().clone();
            // 2 回叩いて確かめる操作の「続けて叩くと」と、確かめ
            self.draw_guard(&Canvas::overlay(
                &ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("guard"),
                )),
                ctx.content_rect(),
            ));
            // 短い知らせはどの画面でも（F12 で画面を残したときなど）
            if let Some(t) = &toast {
                let (pos, pivot, w) = if paused_panel {
                    // 一時停止の板を開いているときは、板と下の帯にかからないよう、レーンの見えている所に
                    ((468.0, 300.0), egui::Align2::CENTER_TOP, 600.0)
                } else if lanes_shown {
                    ((574.0, 676.0), egui::Align2::CENTER_TOP, 600.0)
                } else if on_title {
                    // タイトルの下のほうには、メニューと「更新」の行と左下の知らせがある
                    ((640.0, 40.0), egui::Align2::CENTER_TOP, 900.0)
                } else {
                    // 操作の説明（画面の一番下）に重ねない
                    ((640.0, 684.0), egui::Align2::CENTER_BOTTOM, 900.0)
                };
                let at = ui::ToastAt { pos, pivot, w };
                ui::play_toast(
                    &ctx,
                    &Canvas::overlay(
                        &ctx.layer_painter(egui::LayerId::background()),
                        ctx.content_rect(),
                    ),
                    t,
                    at,
                );
            }
            // 更新のようす（落としている間の隅の印、「更新しています」）
            self.draw_update(&Canvas::overlay(
                &ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("update"),
                )),
                ctx.content_rect(),
            ));
            // ドロップで曲を追加するようす（重ねているあいだの案内、写している途中の札）
            self.draw_adding(&Canvas::overlay(
                &ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("adding"),
                )),
                ctx.content_rect(),
            ));
            // シャッターはどの画面のどの窓よりも上に
            let top = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Debug,
                egui::Id::unique("shutter"),
            ));
            self.shutter
                .draw(&Canvas::overlay(&top, ctx.content_rect()), &mut self.gfx);
            let c = Canvas::overlay(&top, ctx.content_rect());
            self.perf.draw(&c);
            pointer = Pointer::read(&ctx, &c);
            // 遊んでいるあいだは、しばらく動かしていないマウスの矢印を隠す（動かすか一時停止すると出る）。
            // 押せる物の上では、矢印を指の形にする
            let still = ctx.input(|i| i.pointer.time_since_last_movement()) > POINTER_HIDE_S;
            let over = pointer.hover.and_then(|p| self.gfx.press_at(p));
            if hide_pointer && still {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            } else if over.is_some_and(Press::acts) {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        });
        self.perf.frames.built();
        if let Some(state) = &mut self.egui_state {
            state.handle_platform_output(&window, output.platform_output.clone());
        }
        self.apply_window_settings();
        let saved = self
            .gpu
            .as_mut()
            .and_then(|gpu| gpu.render(&self.egui_ctx, output));
        if let Some(gpu) = &self.gpu {
            self.perf.frames.end(gpu.waited);
        }
        // 残した画面に知らせが写らないように、知らせは残したあとに出す
        if let Some(path) = saved {
            self.toast(tf!(
                "Screenshot saved ({})",
                "スクリーンショットを保存しました（{}）",
                path.display()
            ));
        }
        self.on_pointer(pointer);
    }

    /// この描画のあいだにあったマウスの操作を、今の画面に渡す
    fn on_pointer(&mut self, m: Pointer) {
        let press = m.clicked.and_then(|p| self.press_here(p));
        // 自分で場所を見る画面（選曲の一覧とランキング、練習メニュー、つまみ）を先に。
        // 板を閉じたクリックが、その下の一覧にも効かないように
        self.select_mouse(m);
        if self.mixer.is_some() {
            let m = self.settled(m);
            self.mixer_do(|v| v.mouse(m));
        }
        if let Some(press) = press {
            self.press(press);
        }
        self.on_wheel(m);
    }

    /// `p` にあるもの。◀ の場所は値の長さで動くので、マウスを動かさずに続けて押しているあいだは、
    /// 初めに押した ◀▶ のまま送る（値の文字に当たって、選ぶ窓が開かないように）
    fn press_here(&mut self, p: egui::Pos2) -> Option<Press> {
        if let Some((_, step)) = self.stepping.filter(|(at, _)| at.distance(p) < STILL) {
            // 左の列から一覧に移ったばかりでも、続けて送れる
            self.gate.scroll(Instant::now());
            return Some(step);
        }
        let press = self.gfx.press_at(p);
        self.stepping = press
            .filter(|x| matches!(x, Press::Step(..)))
            .map(|x| (p, x));
        press
    }

    /// 場面が変わった直後なら、押したことを除く（ダブルクリックの 2 回目が、開いたばかりの板に効かないように）
    fn settled(&mut self, m: Pointer) -> Pointer {
        self.track_scene();
        if self.gate.click(Instant::now()) {
            return m;
        }
        Pointer {
            pressed: None,
            clicked: None,
            ..m
        }
    }

    /// マウスで押した。操作の説明の印なら、そのパッドを叩くかキーを押すのと同じ。
    /// 確かめを開いているあいだは、その「はい・いいえ」だけ
    fn press(&mut self, press: Press) {
        match press {
            Press::Answer(yes) => self.answer_confirm(yes),
            _ if self.confirm.is_some() => {}
            Press::Pad(pad) => self.on_menu_pad(MenuHit::click(pad.lane(), host_us())),
            Press::Key(code) => self.on_key(code),
            Press::Own | Press::Nothing => {}
            _ => self.press_screen(press),
        }
    }

    /// 今の画面の中の行やボタンを押した。場面が変わった直後は受けない（ダブルクリックの 2 回目が、移った先に効かないように）
    fn press_screen(&mut self, press: Press) {
        if self.after_close.is_some() || self.applying.is_some() {
            return;
        }
        self.track_scene();
        if !self.gate.click(Instant::now()) {
            return;
        }
        self.guard.clear();
        if self.mixer.is_some() {
            self.mixer_do(|m| m.press(press));
            return;
        }
        if self.reader.is_some() {
            self.reader_do(|r| r.press(press));
            return;
        }
        if self.quick.is_some() {
            self.quick_do(|q, rows| q.press(press, rows));
            return;
        }
        if let Some(m) = &mut self.menu {
            let r = m.press(press);
            self.menu_response(r);
            return;
        }
        match (&mut self.screen, press) {
            (Screen::Title, Press::Row(i)) => match &mut self.crash {
                Some((_, view)) => {
                    view.pick(i);
                    self.crash_decide();
                }
                None => {
                    if self.title.pick(i) {
                        self.title_decide();
                    }
                }
            },
            (Screen::Welcome(..), Press::Row(i)) => self.guide_input(welcome::Input::Pick(i)),
            (Screen::Config(..), _) => self.config_do(|view, rows| view.press(press, rows)),
            (Screen::Drills(_), _) => self.drills_do(|m| m.press(press)),
            (Screen::Records(_), _) => self.records_do(|v| v.press(press)),
            (Screen::Dev(..), _) => self.dev_do(|v| v.click(press)),
            (Screen::Sync(..), Press::Row(i)) => self.sync_input(sync_view::Input::Pick(i)),
            (Screen::Loading(_), _) => self.board_do(|l| l.board_press(press)),
            (Screen::Select, Press::Row(i)) if self.songs.none_found() => {
                self.no_songs_input(no_songs::Input::Pick(i));
            }
            (Screen::Select, Press::Row(i)) if self.songs.wants_more() => {
                self.no_songs_done((Some(Se::Decide), no_songs::MORE.get(i).copied()));
            }
            (Screen::Select, Press::Chip(_, level)) => self.pick_level(level),
            // 拾ったチョークを確かめる画面
            (Screen::Result(_, view), Press::Row(i)) if view.review.is_some() => {
                if let Some(input) = view.review.as_ref().and_then(|r| r.spot(i)) {
                    self.review_input(input);
                }
            }
            // 詳しい結果の練習するとよい所。1 回目で選び、選んでいる行をもう一度押すと練習メニューへ
            (Screen::Result(_, view), Press::Row(i)) if view.choosing() => {
                if view.detail.pick(i) {
                    let spot = view.spot();
                    self.result_action(ui::ResultAction::Practice(spot));
                } else {
                    self.sfx.play(Se::Move);
                }
            }
            _ => {}
        }
    }

    /// ホイールを 1 段回すごとに、上へなら HT、下へなら LT を叩いたように送る
    /// （選曲の曲の一覧とランキングは [`Self::select_mouse`] が受ける）
    fn on_wheel(&mut self, m: Pointer) {
        if matches!(self.screen, Screen::Select)
            && self.quick.is_none()
            && self.menu.is_none()
            && !self.songs.none_found()
        {
            return;
        }
        if !self.takes_wheel() {
            self.wheel = 0.0;
            return;
        }
        self.wheel += m.wheel;
        let steps = self.wheel.trunc();
        if steps == 0.0 {
            return;
        }
        self.wheel -= steps;
        self.stepping = None;
        // 列の分かれた画面では、指している列を動かす
        if let Some(p) = m.hover {
            if let Some(v) = &mut self.mixer {
                v.point_at(p);
            } else if self.quick.is_none() && self.reader.is_none() {
                match &mut self.screen {
                    Screen::Config(view, _) => view.point_at(p),
                    Screen::Drills(view) => view.point_at(p),
                    _ => {}
                }
            }
        }
        let up = steps > 0.0;
        for _ in 0..(steps.abs() as usize).min(WHEEL_STEPS_MAX) {
            if matches!(&self.screen, Screen::Result(_, v) if v.review.is_none()) {
                self.result_wheel(up);
            } else {
                let lane = if up { DrumLane::HT } else { DrumLane::LT };
                self.on_menu_pad(MenuHit::click(lane, host_us()));
            }
        }
    }

    /// ホイールで上下に送るところか。演奏しているあいだと、叩くのや文字を打つのを待っているあいだは使わない
    fn takes_wheel(&self) -> bool {
        let busy = self.after_close.is_some() || self.applying.is_some() || self.confirm.is_some();
        if busy || self.checking() {
            return false;
        }
        if let Some(q) = &self.quick {
            return !q.waiting();
        }
        match &self.screen {
            Screen::Play(..) | Screen::End(_) => false,
            Screen::Sync(view, _) => !view.tapping(),
            Screen::Config(view, _) => !view.waiting(),
            _ => true,
        }
    }

    /// 結果の画面のホイール。下へ回すと 1 ページ目から 2 ページ目へ進んで練習する所を順に選び、
    /// 上へ回すと一番上から 1 ページ目に戻る
    fn result_wheel(&mut self, up: bool) {
        self.track_scene();
        if !self.gate.click(Instant::now()) {
            return;
        }
        let Screen::Result(_, view) = &self.screen else {
            return;
        };
        let top = !view.choosing() || view.detail.at_top();
        match (view.page, up) {
            (Page::Summary, false) => self.turn_result(),
            (Page::Analysis, true) if top => self.turn_result(),
            (Page::Analysis, _) => self.choose_spot(if up { -1 } else { 1 }),
            _ => {}
        }
    }

    /// 2 回叩いて確かめる操作の、1 回目のあとの「続けて叩くと」と、開いている確かめ
    fn draw_guard(&mut self, c: &Canvas) {
        if let Some(confirm) = &self.confirm {
            pad_guard::draw_confirm(c, &mut self.gfx, &confirm.question, &confirm.note);
        } else if let Some((lane, action)) = self.guard.armed(Instant::now()) {
            pad_guard::draw_armed(c, &mut self.gfx, lane, action.label());
        } else if let Some(lane) = self.menu_pads.hint(Instant::now()) {
            pad_guard::draw_soft(c, &mut self.gfx, lane);
        }
    }

    /// 更新のようすを画面に重ねる。落としている間は隅に小さな印（タイトルは版の下に自分で描く。演奏中は出さない）、
    /// 終わる画面では入れ替えることを、「再起動して入れ替える」を選んだら「更新しています」を出す
    fn draw_update(&mut self, c: &Canvas) {
        let since = self.update_since;
        if let Some((v, at)) = &self.applying {
            update_view::applying(c, &mut self.gfx, version::CURRENT, v, *at);
            return;
        }
        if let Screen::End(_) = self.screen {
            if let Some(v) = self.updater.pending_on_exit() {
                let v = version::label(v);
                let text = tf!(
                    "v{v} will be installed after you quit",
                    "終了後に v{v} にアップデートします"
                );
                update_view::chip(
                    c,
                    &mut self.gfx,
                    &text,
                    None,
                    Corner::BottomRight(1264.0, 704.0),
                    since,
                );
            }
            return;
        }
        let corner = match self.screen {
            // 設定は右下の帯の端、選曲は右下に操作の説明があるのでその上、結果は右下に案内があるので右上
            Screen::Config(..) | Screen::Welcome(..) => Corner::BottomRight(1264.0, 717.0),
            Screen::Select => Corner::BottomRight(1264.0, 684.0),
            Screen::Result(..) => Corner::TopRight(1264.0, 16.0),
            _ => return,
        };
        if let update::Status::Downloading {
            version: v,
            percent,
        } = self.updater.status()
        {
            let v = version::label(v);
            let text = tf!(
                "Downloading v{v}… {percent}%",
                "v{v} をダウンロード中 {percent}%"
            );
            let p = f32::from(*percent) / 100.0;
            update_view::chip(c, &mut self.gfx, &text, Some(p), corner, since);
        }
    }

    /// ドロップで曲を追加するようすを重ねる。ファイルを重ねているあいだは案内を、写しているあいだは隅に札を
    /// （演奏中と読み込み中は札を出さない。終わったら知らせる）
    fn draw_adding(&mut self, c: &Canvas) {
        if !self.drop_hover.is_empty() {
            if self.on_import_page() {
                drop_view::hover_import(c, &mut self.gfx, &self.drop_hover);
            } else {
                drop_view::hover(c, &mut self.gfx, &self.drop_hover, &self.config.add_dest());
            }
            return;
        }
        let Some(w) = self.adder.working().cloned() else {
            return;
        };
        let updating = matches!(self.updater.status(), update::Status::Downloading { .. });
        let corner = match self.screen {
            // 更新の印と同じ所。両方あれば上に重ねる
            Screen::Config(..) | Screen::Welcome(..) => {
                Corner::BottomRight(1264.0, if updating { 683.0 } else { 717.0 })
            }
            Screen::Select => Corner::BottomRight(1264.0, if updating { 650.0 } else { 684.0 }),
            Screen::Result(..) => Corner::TopRight(1264.0, if updating { 50.0 } else { 16.0 }),
            // 記録と基礎練習の画面は更新の印を出さないので、いつも帯の端
            Screen::Records(_) | Screen::Drills(_) | Screen::Dev(..) => {
                Corner::BottomRight(1264.0, 717.0)
            }
            Screen::Title | Screen::End(_) => Corner::BottomRight(1264.0, 704.0),
            // 遅れを測っているあいだは、叩くのに集中できるよう出さない
            Screen::Loading(_) | Screen::Play(..) | Screen::Replay(_) | Screen::Sync(..) => return,
        };
        drop_view::adding_chip(c, &mut self.gfx, &w, corner);
    }

    /// 今の画面を描く
    fn draw_screen(&mut self, ui: &mut egui::Ui, ports: &[String], scanning: bool) {
        let guide = matches!(self.screen, Screen::Welcome(..)).then(|| self.guide_info());
        match &mut self.screen {
            Screen::Title => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                let covered = self.crash.is_some() || self.reader.is_some();
                self.title.draw(&c, &mut self.gfx, scanning, covered);
                if let Some((_, view)) = &self.crash {
                    view.draw(&c, &mut self.gfx);
                }
                if let Some(r) = &mut self.reader {
                    r.draw(&c, &mut self.gfx);
                }
            }
            Screen::Drills(m) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                m.draw(&c, &mut self.gfx);
            }
            Screen::Config(view, _) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                let mut info = config_info(
                    &self.config,
                    &self.midi,
                    &self.monitor,
                    &self.songs,
                    &self.monitor_list,
                    &self.updater,
                    &self.kits,
                );
                info.timing = self.timing.as_ref().map(SongTiming::info);
                info.import = Some(self.import.info());
                info.check = self.model_check.as_ref();
                info.backups = &self.backups;
                info.rollback = self.rollback.supported().then_some(&self.rollback);
                info.last_hit = self.menu_pads.seen();
                let rows = config_view::rows(view.page(), &info);
                ctx.input(|i| view.feed_text(&i.events));
                let covered = self.mixer.is_some() || self.reader.is_some();
                view.draw(&c, &mut self.gfx, &rows, &info, covered);
                if let Some(ime) = view.ime() {
                    ctx.output_mut(|o| o.ime = Some(ime));
                }
                if let Some(m) = &self.mixer {
                    m.draw(&c, &mut self.gfx);
                }
                if let Some(r) = &mut self.reader {
                    r.draw(&c, &mut self.gfx);
                }
            }
            Screen::End(e) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                e.draw(&c, &mut self.gfx);
            }
            Screen::Records(view) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                view.draw(&c, &mut self.gfx);
            }
            Screen::Dev(view, _) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                view.draw(&c, &mut self.gfx);
            }
            Screen::Sync(view, _) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                view.draw(&c, &mut self.gfx);
            }
            Screen::Welcome(view, _) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                let covered = self.quick.is_some();
                view.draw(&c, &mut self.gfx, &guide.unwrap_or_default(), covered);
                if let Some(q) = &mut self.quick {
                    let info = config_info(
                        &self.config,
                        &self.midi,
                        &self.monitor,
                        &self.songs,
                        &self.monitor_list,
                        &self.updater,
                        &self.kits,
                    );
                    let rows = config_view::rows(q.page(), &info);
                    q.draw_panel(&c, &mut self.gfx, &rows, &info);
                }
            }
            Screen::Select => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                self.view.covered = self.quick.is_some() || self.menu.is_some();
                if !self.view.covered && self.after_close.is_none() {
                    ctx.input(|i| self.feed_search(&i.events));
                }
                self.view.update(&mut self.songs);
                self.view.left_bass_apart = self.config.settings.left_bass_apart();
                self.view.monitored = self.config.settings.choice(settings::MONITOR) > 0;
                self.view.draw(&c, &mut self.gfx, &self.songs);
                // 検索の欄を開いているあいだだけ、日本語入力を使えるようにする
                if let Some(cursor) = self.view.search_cursor.filter(|_| !self.view.covered) {
                    ctx.output_mut(|o| o.ime = Some(search_box::ime(&c, cursor)));
                }
                self.refresh_ranking();
                self.ranking.draw(&c, &mut self.gfx);
                if let Some((model, label)) = self.select_kit_label() {
                    kit_view::draw_tag(&c, &mut self.gfx, model, &label);
                }
                if let Some(m) = &self.menu {
                    let sound = self.menu_sound.unwrap_or(practice_menu::Sound::Off);
                    m.draw(&c, &mut self.gfx, sound);
                }
                let kit_info = self.quick.as_ref().and_then(|_| self.kit_info());
                if let Some(q) = &mut self.quick {
                    let mut info = config_info(
                        &self.config,
                        &self.midi,
                        &self.monitor,
                        &self.songs,
                        &self.monitor_list,
                        &self.updater,
                        &self.kits,
                    );
                    info.song = self.songs.selected_chart().is_some();
                    info.song_kinds = &self.song_kinds;
                    info.song_places = self.song_places;
                    info.song_base = self.song_base;
                    info.song_quiet = self.song_quiet;
                    info.song_mixed = self.song_mixed;
                    info.timing = self.timing.as_ref().map(SongTiming::info);
                    info.kit = kit_info;
                    let rows = config_view::rows(q.page(), &info);
                    if let Some(m) = &self.mixer {
                        m.draw(&c, &mut self.gfx);
                    } else {
                        q.draw_panel(&c, &mut self.gfx, &rows, &info);
                    }
                }
            }
            Screen::Loading(l) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                l.draw(&c, &mut self.gfx);
            }
            Screen::Play(play, view) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                let now = view
                    .frozen_ms()
                    .unwrap_or_else(|| play.view_ms(self.config.visual_offset_ms));
                view.draw(&c, &mut self.gfx, play, now, self.config.scroll_px_per_ms);
                ui::draw_play_overlay(
                    &ctx,
                    &c,
                    &ui::PlayOverlay {
                        play,
                        config: &self.config,
                        midi_ports: ports,
                        show_info: self.show_play_info,
                    },
                );
                if let Some(q) = &mut self.quick {
                    let mut info = config_info(
                        &self.config,
                        &self.midi,
                        &self.monitor,
                        &self.songs,
                        &self.monitor_list,
                        &self.updater,
                        &self.kits,
                    );
                    info.play = Some(play_pos(play));
                    info.timing = self.timing.as_ref().map(SongTiming::info);
                    let rows = config_view::rows(q.page(), &info);
                    q.draw_panel(&c, &mut self.gfx, &rows, &info);
                }
            }
            Screen::Replay(run) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                run.draw(
                    &c,
                    &mut self.gfx,
                    self.config.scroll_px_per_ms,
                    self.config.visual_offset_ms,
                );
            }
            Screen::Result(o, view) => {
                let ctx = ui.ctx().clone();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = Canvas::new(&painter, ctx.content_rect());
                self.gfx.begin(&c, ctx.pixels_per_point());
                view.draw_background(&c, &mut self.gfx);
                if let Some(r) = &mut view.review {
                    // 拾ったチョークを確かめる画面（結果の代わりに出す）
                    r.draw(&c, &mut self.gfx, &self.sfx, self.config.scroll_px_per_ms);
                } else {
                    match view.page {
                        Page::Summary => view.draw_summary(&c, &mut self.gfx, o),
                        Page::Analysis => match &o.practice {
                            Some(p) => view.draw_practice_laps(&c, &mut self.gfx, p),
                            None => view.draw_detail(&c, &mut self.gfx, o),
                        },
                    }
                    view.draw_legend(&c, &mut self.gfx, o);
                }
                // フェードは egui の窓より上に
                let top = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("result fade"),
                ));
                view.draw_fade(&Canvas::overlay(&top, ctx.content_rect()));
            }
        }
    }
}

/// 曲の音が鳴らないわけ
fn lost_bgm_text(lost: &game::LostSound) -> String {
    let file = &lost.file;
    if lost.missing {
        tf!(
            "Song audio not found: {file}\nCheck that it's in the same folder as the chart",
            "曲の音が見つかりません（{file}）\n譜面と同じフォルダにあるか確かめてください"
        )
    } else {
        tf!(
            "Can't play the song audio: {file}\nThe file is damaged or its format isn't supported",
            "曲の音を再生できません（{file}）\nファイルが壊れているか、対応していない形式です"
        )
    }
}

/// 一時停止の板に出す、演奏しているところ
fn play_pos(play: &Play) -> PlayPos {
    PlayPos {
        practice: play.practice.is_some(),
        through: play.through.is_some(),
        drill: play.drill.is_some(),
        at_ms: play.now_ms(),
        end_ms: play.end_ms,
        metronome: play.metronome(),
    }
}

/// 設定の音の出し方と機器（[`output::Want`]）
fn output_want(config: &Config) -> output::Want {
    output::Want {
        mode: config.settings.audio_output(),
        buffer_ms: config.settings.audio_buffer_ms(),
        device: config.audio_device.as_ref().map(|d| d.id.clone()),
    }
}

/// 設定の画面の項目を作るのに要るもの
fn config_info<'a>(
    config: &'a Config,
    midi: &Option<MidiIn>,
    monitor: &MidiMonitor,
    songs: &SongList,
    monitors: &'a [window_mode::MonitorInfo],
    updater: &update::Updater,
    kits: &module_kits::Kits,
) -> ConfigInfo<'a> {
    let ports = midi.as_ref().map_or(&[][..], |m| m.ports.as_slice());
    let profiles = inputs::profiles(config, ports);
    let devices = ports
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let d = inputs::device(config, ports, i);
            config_view::DeviceRow {
                name: p.name.clone(),
                id: p.id.clone(),
                open: p.open,
                error: p.error.clone(),
                disabled: d.is_some_and(|d| d.disabled),
                preset: inputs::preset_for(d, &p.name),
                default_preset: engine::input::Preset::detect(midi::base_name(&p.name)),
                channel: profiles[i].channel.map_or(0, |c| c + 1),
                min_velocity: profiles[i].min_velocity,
                retrigger_ms: d.map_or(0, |d| d.retrigger_ms),
                changes: d.map_or(config.pad_notes.len(), |d| d.notes.len()),
                last: monitor.last(i).map(str::to_owned),
            }
        })
        .collect();
    ConfigInfo {
        config,
        lanes: inputs::lane_sources(config, ports),
        kinds: inputs::kind_sources(config, ports),
        all_kinds: inputs::kind_set_sources(config, ports, dtx::KindSet::ALL),
        extras: [0, 1].map(|i| inputs::extra_sources(config, ports, i)),
        devices,
        scanning: songs.scanning(),
        song_count: songs.library.songs,
        song: false,
        play: None,
        timing: None,
        monitors,
        import: None,
        kit: None,
        module: kits.model().map(|m| m.name.to_owned()),
        update: updater.view(),
        check: None,
        song_kinds: &[],
        backups: &[],
        rollback: None,
        song_places: None,
        song_base: None,
        song_quiet: false,
        song_mixed: false,
        song_favorite: songs.is_favorite(),
        last_hit: None,
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let want = WindowWant::of(&self.config);
        let mode = want.mode;
        // 選んだモニター（無ければ、外れていれば OS が決める）
        let target = window_mode::target_in(
            event_loop.available_monitors(),
            event_loop.primary_monitor(),
            want.monitor.as_ref(),
        );
        // ウィンドウの位置と大きさ（前回の位置、設定の大きさ。選んだモニターに無ければその真ん中）。
        // 全画面やボーダーレスで開いたときは、ウィンドウに戻るときに使う
        let all = window_mode::monitors_in(
            event_loop.available_monitors(),
            event_loop.primary_monitor(),
        );
        let opening = window_mode::opening(
            self.config.window.as_ref(),
            want.size,
            &all,
            want.monitor
                .as_ref()
                .and_then(|p| window_mode::find(p, &all)),
        );
        // ボーダーレスは普通の窓で開いてから広げる（Windows では広げるまで隠しておく）
        let hide = mode == DisplayMode::Borderless && cfg!(windows);
        let mut attrs = Window::default_attributes()
            .with_title(version::app_name())
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0))
            .with_visible(!hide)
            .with_fullscreen(
                (mode == DisplayMode::Fullscreen).then(|| Fullscreen::Borderless(target.clone())),
            );
        match (mode, opening, &target) {
            (DisplayMode::Window, Some(o), _) => {
                attrs = attrs.with_position(o.pos()).with_inner_size(o.size());
            }
            // ボーダーレスと、前回の無いウィンドウは、選んだモニターの真ん中に開く
            (DisplayMode::Window | DisplayMode::Borderless, _, Some(t)) => {
                attrs = attrs.with_position(window_mode::centered(t));
            }
            _ => {}
        }
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.startup_error = Some(
                    anyhow::Error::new(e)
                        .context(t("Cannot open the window", "ウィンドウを開けません")),
                );
                event_loop.exit();
                return;
            }
        };
        app_icon::apply(&window);
        let opened = match mode {
            DisplayMode::Fullscreen => DisplayMode::Fullscreen,
            _ => DisplayMode::Window,
        };
        // ボーダーレスへ広げる前の窓の位置ではなく、前回のウィンドウの位置へ戻れるように
        let mut opened_at = None;
        window_mode::apply(&window, Some(opened), mode, &mut opened_at, target.as_ref());
        self.window_placement = opening.or(opened_at);
        if mode == DisplayMode::Window && opening.is_some_and(|o| o.maximized) {
            window.set_maximized(true);
        }
        if hide {
            window.set_visible(true);
        }
        match Gpu::new(window.clone(), want.vsync) {
            Ok(gpu) => self.gpu = Some(gpu),
            Err(e) => {
                self.startup_error =
                    Some(e.context(t("Cannot start the GPU", "GPU を初期化できません")));
                event_loop.exit();
                return;
            }
        }
        fonts::install_japanese(&self.egui_ctx);
        let max_texture_side = self
            .gpu
            .as_ref()
            .map(|g| g.device.limits().max_texture_dimension_2d as usize);
        self.egui_state = Some(egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            max_texture_side,
        ));
        window.request_redraw();
        self.window = Some(window);
        self.applied_window = Some(want);
        if let Some(path) = self.pending.take() {
            self.start(path);
        }
        if matches!(self.screen, Screen::Welcome(..)) {
            self.shutter.open(CONFIG_OPEN_DELAY);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let (Some(window), Some(state)) = (&self.window, &mut self.egui_state) {
            let _ = state.on_window_event(window, &event);
        }
        match event {
            WindowEvent::CloseRequested => {
                self.save_unfinished();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(size.width, size.height);
                }
            }
            // ボーダーレスのまま DPI の違うモニターへ移ると、winit が窓の大きさを DPI に合わせて変えてしまうので、
            // 次のフレームでモニターに合わせ直す
            WindowEvent::ScaleFactorChanged { .. }
                if cfg!(windows)
                    && self.config.settings.display_mode() == DisplayMode::Borderless =>
            {
                self.refit_window = true;
            }
            WindowEvent::DroppedFile(path) => self.on_drop(path),
            WindowEvent::HoveredFile(path) => {
                if !self.drop_hover.contains(&path) {
                    self.drop_hover.push(path);
                }
            }
            WindowEvent::HoveredFileCancelled => self.drop_hover.clear(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                // 押しているキー（LP のキーを押している間は、左ペダルの絵を沈めたままにする）
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => self.held_keys.insert(code),
                        ElementState::Released => self.held_keys.remove(&code),
                    };
                }
                // ウィンドウに移ってきたときに押したままのキー（起動に使った Enter や、Alt+Tab の Tab）は、
                // winit が押したことにして送ってくる。押し直すまでは使わない
                // （日本語入力が使ったキーも、Windows では Process として届くので使わない）
                if event.state == ElementState::Pressed
                    && !is_synthetic
                    && event.logical_key != Key::Named(NamedKey::Process)
                    && let PhysicalKey::Code(code) = event.physical_key
                {
                    if code == MONITOR_KEY {
                        if !event.repeat {
                            self.cycle_monitor();
                        }
                        return;
                    }
                    // どの画面でも効くキー（上流の Alt+Enter と Capture キー）
                    let alt_enter = self.modifiers.alt_key()
                        && matches!(code, KeyCode::Enter | KeyCode::NumpadEnter);
                    if !event.repeat && (alt_enter || code == KeyCode::F11) {
                        self.toggle_fullscreen();
                        return;
                    }
                    if code == KeyCode::F12 {
                        if !event.repeat {
                            self.request_screenshot();
                        }
                        return;
                    }
                    if !event.repeat || self.key_repeats(code) {
                        self.on_key(code);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.pump();
                self.redraw();
                self.after_frame();
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                // ほかの窓へ移ると、離したキーが届かないことがある
                if !focused {
                    self.held_keys.clear();
                    // 設定で選んでいれば一時停止する（MIDI は裏でも届くので、既定は止めない）
                    if self.config.settings.flag(settings::PAUSE_ON_BLUR) && self.can_auto_pause() {
                        self.open_pause();
                    }
                }
            }
            _ => {}
        }
        if self.quit {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // 叩いた音をすぐ鳴らすため、描画を待たずに MIDI を処理する（上限で眠っていても、MIDI が届くと起きてここに来る）
        self.pump();
        // 描画の頼みはここでも出す。描画の中で次を頼むだけだと、描画の知らせが 1 度でも来なかったとき
        // 画面が止まったまま遊びだけ進む（頼みが重なっても描画は 1 回）。上限があれば、次に描く時刻まで眠る
        let now = Instant::now();
        let (draw, flow) = match self.frame_interval() {
            None => (true, ControlFlow::Poll),
            Some(iv) if now >= self.next_frame => (true, ControlFlow::WaitUntil(now + iv)),
            Some(_) => (false, ControlFlow::WaitUntil(self.next_frame)),
        };
        if draw && let Some(w) = &self.window {
            w.request_redraw();
        }
        event_loop.set_control_flow(flow);
        if self.quit {
            event_loop.exit();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.remember_place();
        self.remember_window();
    }
}

fn main() -> ExitCode {
    // インストールなどで Velopack から呼ばれたときは、ここで仕事をして終わる
    // （ログのファイルより先に。前回の遊んだときのログを押し出さないように）
    update::run_hooks();
    let log = logging::init();
    crash::start();
    // 主のスレッドの panic は、ログに書いたうえで（`logging`）ここで受け、終わることを知らせる
    let error = match std::panic::catch_unwind(run) {
        Ok(Ok(())) => {
            crash::clear();
            return ExitCode::SUCCESS;
        }
        Ok(Err(e)) => {
            log::error!("{e:#}");
            crash::note_error(&e);
            format!("{e:#}")
        }
        Err(_) => logging::main_panic().unwrap_or_else(|| "panic".to_owned()),
    };
    logging::tell_user(&error, log.as_deref());
    ExitCode::FAILURE
}

fn run() -> Result<()> {
    let _ = host_us();
    let arg = std::env::args_os().nth(1).map(PathBuf::from);
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    // MIDI が届いたら主のループを起こす（フレームレートの上限で眠っているときも、叩いた音をすぐ鳴らす）
    let proxy = std::sync::Mutex::new(event_loop.create_proxy());
    midi::set_waker(move || {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(());
        }
    });
    let mut app = App::new(arg);
    // 前に V51 の値を書き換えたまま終わっていたら（落ちたなど）、ここで書き戻す
    module_link::restore_on_start();
    event_loop.run_app(&mut app)?;
    // 曲のために切り替えた V51 のキットを前のキットに戻す
    app.kits.finish();
    // 開発者メニューの道具が動いていたら、後片付け（音源の設定を戻すなど）を待ってから終える
    dev_view::shutdown(Duration::from_secs(10));
    // 前のバージョンに戻すなら、新しいバージョンのアップデートは入れない
    if !app.rollback.apply_on_exit() {
        app.updater.apply_on_exit();
    }
    let relaunch = app.relaunch;
    let error = app.startup_error.take();
    // 記録を閉じてから起動し直す（次の起動で記録を入れ替えるため）
    drop(app);
    if relaunch {
        relaunch_self();
    }
    match error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// 起動したときにタイトルで知らせること（記録を移した・戻した、記録の置き場所が見つからない）
fn startup_message(moved: Option<app_dirs::Moved>, restored: bool) -> Option<String> {
    if let Some(m) = moved {
        return Some(match m {
            app_dirs::Moved::Copied(dir) => tf!(
                "Your records were moved to {}",
                "記録を {} に移しました",
                dir.display()
            ),
            app_dirs::Moved::UsedExisting(dir) => tf!(
                "Now using the records already in {}. The ones in the old place are left as they were.",
                "{} にあった記録を使います。前の場所の記録はそのまま残しています。",
                dir.display()
            ),
            app_dirs::Moved::Failed(e) => tf!(
                "Couldn't move your records ({e}). They're still in the same place.",
                "記録を移せませんでした（{e}）。今までの場所のままです。"
            ),
        });
    }
    if restored {
        return Some(
            t(
                "Records and settings restored. Your previous ones are in the backups.",
                "記録と設定を戻しました。戻す前の分もバックアップにあります。",
            )
            .to_owned(),
        );
    }
    app_dirs::missing_data().map(|dir| {
        tf!(
            "Your records folder ({}) wasn't found, so records are kept in the default folder for now.",
            "記録の置き場所（{}）が見つからないため、今は既定の場所に記録しています。",
            dir.display()
        )
    })
}

/// このアプリをもう一度起動する（記録と設定を戻すとき）
fn relaunch_self() {
    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn()) {
        Ok(_) => log::info!("restarting"),
        Err(e) => log::warn!("cannot restart: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_interval_takes_the_lower_of_the_limit_and_the_background() {
        assert_eq!(frame_interval(None, false), None);
        let ms =
            |d: Option<Duration>| d.map(|d| (d.as_secs_f64() * 1000.0 * 100.0).round() / 100.0);
        assert_eq!(ms(frame_interval(Some(144), false)), Some(6.94));
        // ほかの窓を見ているあいだは 30 回（上限がもっと低ければそちら）
        assert_eq!(ms(frame_interval(None, true)), Some(33.33));
        assert_eq!(ms(frame_interval(Some(240), true)), Some(33.33));
        assert_eq!(ms(frame_interval(Some(20), true)), Some(50.0));
    }

    #[test]
    fn low_latency_needs_mailbox() {
        use wgpu::PresentMode::*;
        assert_eq!(present_mode(Vsync::On, &[Fifo, Mailbox]), AutoVsync);
        assert_eq!(present_mode(Vsync::LowLatency, &[Fifo, Mailbox]), Mailbox);
        assert_eq!(present_mode(Vsync::LowLatency, &[Fifo]), AutoVsync);
        assert_eq!(present_mode(Vsync::Off, &[Fifo]), AutoNoVsync);
    }
}
