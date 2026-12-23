//! 遅れを合わせる画面（見本の案 A「専用の画面で、音と光を別々に」。2026-12-23 ユーザーが選んだ）。
//!
//! 1. 「カチッ」という音に合わせて 16 回叩く（画面は見なくてよい）
//! 2. 音を止めて、円に重なる輪に合わせて 16 回叩く
//! 3. 入力の補正（全体）と表示の補正の値を出す。決めるまで設定は変えない
//!
//! 計算は [`engine::tap`]。拍は鳴っている音の位置、叩いた時刻は MIDI の時刻で見る（演奏と同じ時計）。
//! 1 のあいだは、拍に合わせて動くものを画面に出さない（音でなく画面に合わせて叩いてしまうため）。
//! 音は叩き始めるまで鳴らし続けるので、「始める」を押す手順は無い。

use std::time::{Duration, Instant};

use anyhow::Result;
use egui::{Color32, Stroke};
use engine::lag::lean;
use engine::tap::{BEAT_MS, HITS, Offsets, Reading, Taps, fit};
use i18n::{t, tf};

use crate::audio::{self, AudioOut, Bus, Sound, click_gain};
use crate::config_view::OFFSET_RANGE;
use crate::gfx::{Canvas, Gfx, Press};
use crate::lag_view::lean_title;
use crate::settings_ui::{self as ui, Pad, bold, plain};
use crate::sfx::Se;
use crate::time::host_us;

/// 最初のカチッまで（画面が開いて、文を読み始めるまでの間）
const LEAD_MS: f64 = 1500.0;
/// 先に出力へ渡しておくカチッの長さ
const AHEAD_MS: f64 = 1000.0;
/// 音に合わせ終えてから、光を出すまで（叩き続けた分を数えず、次の説明を読む間）
const TURN: Duration = Duration::from_millis(2200);
/// これだけ 1 回も叩かれなければ、つなぎ方の案内を出す
const LOST: Duration = Duration::from_secs(9);
/// 叩いたときに円が沈む長さ（秒）
const PRESS_S: f32 = 0.13;
/// 小節の拍の数（頭のカチッだけ高い）
const BAR: i64 = 4;

/// 左の板と右の板
const LEFT: Rect = (40.0, 126.0, 720.0, 540.0);
const RIGHT: Rect = (780.0, 126.0, 460.0, 540.0);
/// 叩く円の真ん中と半径
const CIRCLE: (f32, f32, f32) = (400.0, 396.0, 70.0);
/// 輪が縮み始める半径（1 拍で円まで縮む）
const RING_FAR: f32 = 330.0;

const GRAY: Color32 = Color32::from_rgb(92, 90, 104);

type Rect = (f32, f32, f32, f32);

/// 操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Up,
    Down,
    Decide,
    Cancel,
    /// マウスで押した行に決める
    Pick(usize),
}

/// 画面を出るとき、どうするか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// この補正にして戻る（今のままで合っていたときは、今の補正）
    Set(Offsets),
    /// 変えずに戻る
    Leave,
}

/// 操作の結果
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Response {
    pub se: Option<Se>,
    pub done: Option<Done>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// 音に合わせて叩く
    Sound,
    /// 音のほうを叩き終えた。少し待って光へ
    Turn,
    /// 光に合わせて叩く
    Light,
    Result,
}

/// 測った結果の言い方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// 変えるとちょうどになる
    Better,
    /// 今の補正で合っている
    Same,
    /// ばらつきが大きく、当てにならない
    Shaky,
    /// 補正できる範囲を超えている
    TooFar,
}

/// 結果の画面で選べること
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// 出た補正にする
    Set,
    /// 今の補正で合っていたので、そのまま戻る（合わせたことは覚えておく）
    Keep,
    Again,
    /// 測ったことを使わずに戻る
    Leave,
}

/// 測った結果
#[derive(Debug, Clone, PartialEq)]
struct Found {
    sound: Reading,
    light: Reading,
    /// すすめる補正
    fit: Offsets,
    verdict: Verdict,
}

impl Found {
    fn new(now: Offsets, sound: Reading, light: Reading) -> Self {
        let fit = fit(now, &sound, &light);
        let far = |v: i64| v.abs() as f64 > OFFSET_RANGE;
        let verdict = if far(fit.input) || far(fit.visual) {
            Verdict::TooFar
        } else if sound.wide() || light.wide() {
            Verdict::Shaky
        } else if fit == now {
            Verdict::Same
        } else {
            Verdict::Better
        };
        Self {
            sound,
            light,
            fit,
            verdict,
        }
    }

    /// 選べること（先頭がおすすめ）
    fn choices(&self, now: Offsets) -> &'static [Choice] {
        match self.verdict {
            Verdict::Better => &[Choice::Set, Choice::Again, Choice::Leave],
            Verdict::Same => &[Choice::Keep, Choice::Again],
            Verdict::Shaky if self.fit != now => &[Choice::Again, Choice::Set, Choice::Leave],
            Verdict::Shaky | Verdict::TooFar => &[Choice::Again, Choice::Leave],
        }
    }
}

/// 拍の音と、その時計
struct Clicks {
    audio: AudioOut,
    /// ふつうの拍と、小節の頭
    sounds: [Sound; 2],
    /// 次に渡す拍
    next: i64,
}

impl Clicks {
    fn open() -> Result<Self> {
        let audio = AudioOut::open(-LEAD_MS)?;
        let rate = audio.rate();
        audio.start()?;
        Ok(Self {
            audio,
            sounds: [audio::click(rate, false), audio::click(rate, true)],
            next: 0,
        })
    }

    /// 0 番目の拍を 0 とした、ホスト時刻 `at_us` の時刻（ミリ秒）
    fn ms_at(&self, at_us: i64) -> Option<f64> {
        self.audio.song_ms_at(at_us)
    }

    /// 少し先までのカチッを出力へ渡す
    fn feed(&mut self) {
        let Some(now) = self.ms_at(host_us()) else {
            return;
        };
        while self.next as f64 * BEAT_MS < now + AHEAD_MS {
            let at = self.next as f64 * BEAT_MS;
            let head = self.next.rem_euclid(BAR) == 0;
            // 画面が止まっていて間に合わなかった拍は鳴らさない
            if at > now {
                self.audio.play_at(
                    &self.sounds[usize::from(head)],
                    at,
                    click_gain(head),
                    Bus::Click,
                );
            }
            self.next += 1;
        }
    }

    /// 渡してある、まだ鳴っていないカチッを取りやめる
    fn hush(&mut self) {
        if let Some(now) = self.ms_at(host_us()) {
            self.audio.cancel_from(now);
        }
    }
}

pub struct SyncView {
    clicks: Clicks,
    /// 今の補正。測っているあいだもかけておく（合っていれば 0 の近くに集まる）
    now: Offsets,
    stage: Stage,
    /// 今の段に入った時刻
    since: Instant,
    /// 最後に叩いた時刻
    pressed: Option<Instant>,
    sound: Taps,
    light: Taps,
    found: Option<Found>,
    row: usize,
    /// 音量が 0 で、カチッが聞こえない
    silent: bool,
}

impl SyncView {
    /// 今の補正 `now` で開く。`silent` は、音量の設定が 0 で音が出ないとき
    pub fn open(now: Offsets, silent: bool) -> Result<Self> {
        Ok(Self {
            clicks: Clicks::open()?,
            now,
            stage: Stage::Sound,
            since: Instant::now(),
            pressed: None,
            sound: Taps::default(),
            light: Taps::default(),
            found: None,
            row: 0,
            silent,
        })
    }

    /// 叩いて測っている（パッドを操作でなく打撃として渡す）
    pub fn tapping(&self) -> bool {
        self.stage != Stage::Result
    }

    fn enter(&mut self, stage: Stage) {
        self.stage = stage;
        self.since = Instant::now();
        self.pressed = None;
        self.row = 0;
    }

    /// はじめから測り直す
    fn again(&mut self) {
        self.sound = Taps::default();
        self.light = Taps::default();
        self.found = None;
        // 次の小節の頭から鳴らし直す
        if let Some(now) = self.clicks.ms_at(host_us()) {
            let beat = ((now + LEAD_MS / 2.0) / BEAT_MS).ceil() as i64;
            self.clicks.next = (beat + BAR - 1).div_euclid(BAR) * BAR;
        }
        self.enter(Stage::Sound);
    }

    /// ホスト時刻 `at_us` に叩いた
    pub fn hit(&mut self, at_us: i64) {
        let taps = match self.stage {
            Stage::Sound => &mut self.sound,
            Stage::Light => &mut self.light,
            Stage::Turn | Stage::Result => return,
        };
        let Some(ms) = self.clicks.audio.song_ms_at(at_us) else {
            return;
        };
        if taps.hit(ms - self.now.input as f64).is_some() {
            self.pressed = Some(Instant::now());
        }
    }

    /// 時間を進める。段が変わったら、知らせる音を返す
    pub fn tick(&mut self) -> Option<Se> {
        // 出口が変わって速さが合わなくなったら、開き直して今の段をやり直す
        if self.clicks.audio.stale() && self.stage != Stage::Result {
            match Clicks::open() {
                Ok(c) => {
                    self.clicks = c;
                    if self.stage == Stage::Sound {
                        self.sound = Taps::default();
                    } else {
                        self.light = Taps::default();
                    }
                }
                Err(e) => log::warn!("calibration: could not reopen the output: {e:#}"),
            }
        }
        match self.stage {
            Stage::Sound if self.sound.full() => {
                self.clicks.hush();
                self.enter(Stage::Turn);
                Some(Se::Decide)
            }
            Stage::Sound => {
                self.clicks.feed();
                None
            }
            Stage::Turn => {
                if self.since.elapsed() >= TURN {
                    self.enter(Stage::Light);
                }
                None
            }
            Stage::Light => {
                let (sound, light) = (self.sound.reading()?, self.light.reading()?);
                if !self.light.full() {
                    return None;
                }
                let found = Found::new(self.now, sound, light);
                log::info!(
                    "calibration: sound {:+.1} ms (sd {:.1}), light {:+.1} ms (sd {:.1}), \
                     input {:+} -> {:+} ms, visual {:+} -> {:+} ms, {:?}",
                    found.sound.mean_ms,
                    found.sound.sd_ms,
                    found.light.mean_ms,
                    found.light.sd_ms,
                    self.now.input,
                    found.fit.input,
                    self.now.visual,
                    found.fit.visual,
                    found.verdict,
                );
                self.found = Some(found);
                self.enter(Stage::Result);
                Some(Se::Decide)
            }
            Stage::Result => None,
        }
    }

    pub fn input(&mut self, input: Input) -> Response {
        let leave = Response {
            se: Some(Se::Cancel),
            done: Some(Done::Leave),
        };
        if input == Input::Cancel {
            return leave;
        }
        let Some(found) = &self.found else {
            return Response::default();
        };
        let choices = found.choices(self.now);
        let row = match input {
            Input::Up => self.row.saturating_sub(1),
            Input::Down => (self.row + 1).min(choices.len() - 1),
            Input::Pick(i) => {
                self.row = i.min(choices.len() - 1);
                return self.input(Input::Decide);
            }
            Input::Decide => {
                return match choices[self.row] {
                    Choice::Set | Choice::Keep => Response {
                        se: Some(Se::Decide),
                        done: Some(Done::Set(found.fit)),
                    },
                    Choice::Leave => leave,
                    Choice::Again => {
                        self.again();
                        Response {
                            se: Some(Se::Decide),
                            done: None,
                        }
                    }
                };
            }
            Input::Cancel => return leave,
        };
        let moved = row != self.row;
        self.row = row;
        Response {
            se: moved.then_some(Se::Move),
            done: None,
        }
    }

    fn hints(&self) -> Vec<ui::Hint<'static>> {
        if self.tapping() {
            return vec![
                (&[Pad::SD], t("Hit (Space)", "叩く（Space）")),
                (&[Pad::LC], t("Quit (Esc)", "やめる（Esc）")),
            ];
        }
        vec![
            (&[Pad::HT], t("Up", "上")),
            (&[Pad::LT], t("Down", "下")),
            (&[Pad::CY, Pad::RD], t("Select (Enter)", "決定（Enter）")),
            (&[Pad::LC], t("Back (Esc)", "戻る（Esc）")),
        ]
    }

    pub fn draw(&self, c: &Canvas, g: &mut Gfx) {
        draw_frame(
            c,
            g,
            t("Calibrate Timing", "遅れを合わせる"),
            t("Takes about a minute", "1 分ほどで終わります"),
        );
        self.draw_tabs(c, g);
        ui::panel(c, LEFT.0, LEFT.1, LEFT.2, LEFT.3);
        ui::panel(c, RIGHT.0, RIGHT.1, RIGHT.2, RIGHT.3);
        match (&self.found, self.stage) {
            (Some(found), Stage::Result) => {
                self.draw_found(c, g, found);
                draw_readings(c, g, self, found);
            }
            _ => {
                self.draw_target(c, g);
                self.draw_timing(c, g);
            }
        }
        ui::legend(c, g, &self.hints());
    }

    /// 上に並べる 3 つの段
    fn draw_tabs(&self, c: &Canvas, g: &mut Gfx) {
        let at = match self.stage {
            Stage::Sound => 0,
            Stage::Turn | Stage::Light => 1,
            Stage::Result => 2,
        };
        let names = [
            t("Follow the Sound", "音に合わせて叩く"),
            t("Follow the Light", "光に合わせて叩く"),
            t("Results", "結果"),
        ];
        draw_steps(c, g, &names, at, 290.0);
    }

    /// 左の板：叩く円と、何回叩いたか
    fn draw_target(&self, c: &Canvas, g: &mut Gfx) {
        let (x, y, w, h) = LEFT;
        let (title, note) = match self.stage {
            Stage::Sound => (
                t(
                    "Hit SD along with the clicks",
                    "カチッという音に合わせて、SD を叩いてください",
                ),
                t(
                    "No need to watch the screen. Closing your eyes helps.",
                    "画面は見なくて大丈夫です。目を閉じて叩くと正確になります。",
                ),
            ),
            _ => (
                t(
                    "Hit SD when the ring meets the circle",
                    "輪が円に重なるときに、SD を叩いてください",
                ),
                t(
                    "No clicks this time. Just follow the ring.",
                    "今度は音が鳴りません。輪を見て叩いてください。",
                ),
            ),
        };
        let (cx, cy, r) = CIRCLE;
        let on = self.stage != Stage::Turn;
        let clip = c.with_clip(c.rect(x + 1.0, y + 4.0, w - 2.0, h - 5.0));
        let p = clip.painter();
        let k = c.scale();
        // 輪は 1 拍で円まで縮む。音符と同じく、表示の補正だけ先の時刻で描く
        let mut lit = 0.0;
        if self.stage == Stage::Light
            && let Some(now) = self.clicks.ms_at(host_us())
        {
            let part = ((now + self.now.visual as f64) / BEAT_MS).rem_euclid(1.0) as f32;
            let at = RING_FAR + (r - RING_FAR) * part;
            let ink = ui::YELLOW.gamma_multiply(0.25 + 0.75 * part * part);
            p.circle_stroke(
                clip.pos(cx, cy),
                at * k,
                Stroke::new((2.5 + 2.5 * part) * k, ink),
            );
            // 重なった瞬間から光る
            lit = (1.0 - part * 4.0).max(0.0);
        } else {
            for far in [118.0, 150.0] {
                p.circle_stroke(clip.pos(cx, cy), far * k, Stroke::new(1.5 * k, GRAY));
            }
        }
        let press = self
            .pressed
            .map_or(0.0, |at| 1.0 - at.elapsed().as_secs_f32() / PRESS_S)
            .max(0.0);
        let fill = if on {
            ui::lane_color(dtx::DrumLane::SD)
        } else {
            GRAY
        };
        let size = r * (1.0 - 0.09 * press);
        p.circle_filled(clip.pos(cx, cy), size * k, fill);
        let white = (lit * 0.55 + press * 0.45).min(1.0);
        p.circle_filled(
            clip.pos(cx, cy),
            size * k,
            Color32::from_white_alpha((white * 255.0) as u8),
        );
        ui::text_center(
            c,
            g,
            "SD",
            cx,
            cy - 25.0,
            &bold(38.0, Color32::from_rgb(20, 16, 26)),
            r * 2.0,
        );
        ui::text(
            c,
            g,
            title,
            x + 28.0,
            y + 24.0,
            &bold(23.0, ui::TEXT),
            w - 56.0,
        );
        ui::text(
            c,
            g,
            note,
            x + 28.0,
            y + 60.0,
            &plain(17.0, ui::DIM),
            w - 56.0,
        );
        let done = match self.stage {
            Stage::Sound | Stage::Turn => self.sound.len(),
            _ => self.light.len(),
        };
        const STEP: f32 = 24.0;
        for i in 0..HITS {
            let dx = cx + (i as f32 - (HITS as f32 - 1.0) / 2.0) * STEP;
            ui::dot(c, dx, 600.0, 7.0, if i < done { ui::ORANGE } else { GRAY });
        }
        ui::text_center(
            c,
            g,
            &tf!("{done} / {HITS} hits", "{done} / {HITS} 回"),
            cx,
            620.0,
            &bold(19.0, ui::TEXT),
            300.0,
        );
    }

    /// 右の板：今の段で叩いたタイミング
    fn draw_timing(&self, c: &Canvas, g: &mut Gfx) {
        let (x, y, w, _) = RIGHT;
        let (left, inner) = (x + 26.0, w - 52.0);
        let taps = match self.stage {
            Stage::Sound | Stage::Turn => &self.sound,
            _ => &self.light,
        };
        let reading = taps.reading();
        ui::text(
            c,
            g,
            t("Your Timing", "叩いたタイミング"),
            left,
            y + 24.0,
            &bold(21.0, ui::TEXT),
            inner,
        );
        plot(
            c,
            g,
            (left, y + 72.0, inner, 126.0),
            taps,
            reading.as_ref(),
            true,
        );
        let mut line = |name: &str, value: &str, at: f32, style| {
            ui::text(c, g, name, left, at + 4.0, &plain(18.0, ui::DIM), inner);
            ui::text_right(c, g, value, left + inner, at, &style, inner - 120.0);
        };
        let (mean, sd) = match &reading {
            Some(r) => (
                lean_title(lean(r.mean_ms)),
                format!("± {:.0} ms", r.sd_ms.round()),
            ),
            None => ("−".to_owned(), "−".to_owned()),
        };
        line(
            t("Average", "平均"),
            &mean,
            y + 252.0,
            bold(24.0, ui::ORANGE),
        );
        line(
            t("Spread", "ばらつき"),
            &sd,
            y + 296.0,
            plain(22.0, ui::TEXT),
        );
        c.fill(left, y + 342.0, inner, 1.0, ui::PANEL_LINE);
        let next = match self.stage {
            Stage::Sound => t(
                "After 16 hits, you'll follow a light on the screen instead. That measures the display's delay.",
                "16 回叩くと、次は画面の光に合わせて叩きます（画面の遅れを測ります）。",
            ),
            Stage::Turn => t(
                "Got it. Now watch the screen and follow the light.",
                "音のほうは測れました。次は、画面を見て光に合わせて叩きます。",
            ),
            _ => t(
                "After 16 hits, you'll see the results.",
                "16 回叩くと、結果が出ます。",
            ),
        };
        let below = ui::paragraph(
            c,
            g,
            next,
            left,
            y + 358.0,
            inner,
            26.0,
            y + 440.0,
            &plain(17.0, ui::DIM),
        );
        let warn = if self.silent && self.stage == Stage::Sound {
            t(
                "The volume is set to 0, so you can't hear the clicks. Check Settings > Sound.",
                "音量が 0 なので、カチッという音が聞こえません。設定 ＞ 音 で確かめてください。",
            )
        } else if taps.is_empty() && self.stage != Stage::Turn && self.since.elapsed() >= LOST {
            t(
                "Not counting your hits? Check your drums in Settings > Input. You can also hit Space on the keyboard.",
                "叩いても数が増えないときは、設定 ＞ 入力 で電子ドラムがつながっているか確かめてください。キーボードの Space でも叩けます。",
            )
        } else {
            return;
        };
        ui::paragraph(
            c,
            g,
            warn,
            left,
            below + 12.0,
            inner,
            25.0,
            RIGHT.1 + RIGHT.3 - 8.0,
            &plain(16.0, ui::ORANGE),
        );
    }

    /// 結果の左の板：新しい補正と、選べること
    fn draw_found(&self, c: &Canvas, g: &mut Gfx, found: &Found) {
        let (x, y, w, _) = LEFT;
        let (left, inner) = (x + 28.0, w - 56.0);
        let (title, note) = match found.verdict {
            Verdict::Better => (
                t(
                    "These offsets line everything up",
                    "この補正にすると、ちょうどよく合います",
                ),
                t(
                    "Play by ear or by sight: hits that feel right will be PERFECT.",
                    "音を聞いて叩いても、音符を見て叩いても、ぴったり叩けば PERFECT になります。",
                )
                .to_owned(),
            ),
            Verdict::Same => (
                t("Your current offsets are fine", "今の補正で合っています"),
                t(
                    "The difference is too small to matter.",
                    "ずれは小さいので、変えなくて大丈夫です。",
                )
                .to_owned(),
            ),
            Verdict::Shaky => (
                t(
                    "Your hits were a bit uneven",
                    "叩いたタイミングがばらついています",
                ),
                t(
                    "Try once more for a more reliable result.",
                    "もう一度測ると、もっと正確になります。",
                )
                .to_owned(),
            ),
            Verdict::TooFar => (
                t(
                    "The delay is too long to correct",
                    "遅れが大きすぎて、合わせきれません",
                ),
                tf!(
                    "Offsets only go up to ±{OFFSET_RANGE} ms. If you're using Bluetooth speakers or headphones, try wired ones.",
                    "補正できるのは ±{OFFSET_RANGE} ms までです。Bluetooth のスピーカーやイヤホンなら、有線のものに替えてください。"
                ),
            ),
        };
        ui::text(c, g, title, left, y + 24.0, &bold(23.0, ui::TEXT), inner);
        ui::paragraph(
            c,
            g,
            &note,
            left,
            y + 60.0,
            inner,
            25.0,
            y + 114.0,
            &plain(17.0, ui::DIM),
        );
        let cards = [
            (
                t("Input Offset (Global)", "入力の補正（全体）"),
                t(
                    "How late your hits reach the game",
                    "叩いてからゲームに届くまでの遅れ",
                ),
                self.now.input,
                found.fit.input,
            ),
            (
                t("Visual Offset", "表示の補正"),
                t(
                    "How far the display lags behind the sound",
                    "音に対する画面の遅れ",
                ),
                self.now.visual,
                found.fit.visual,
            ),
        ];
        for (i, (name, what, before, after)) in cards.into_iter().enumerate() {
            let cy = y + 122.0 + i as f32 * 86.0;
            ui::round_fill(
                c,
                left,
                cy,
                inner,
                76.0,
                5.0,
                Color32::from_rgba_premultiplied(24, 20, 36, 230),
            );
            ui::text(
                c,
                g,
                name,
                left + 18.0,
                cy + 12.0,
                &bold(19.0, ui::TEXT),
                320.0,
            );
            ui::text(
                c,
                g,
                what,
                left + 18.0,
                cy + 43.0,
                &plain(15.0, ui::MUTED),
                340.0,
            );
            let right = left + inner - 18.0;
            if before == after || found.verdict == Verdict::TooFar {
                let s = tf!("{before:+} ms (no change)", "{before:+} ms のまま");
                ui::text_right(c, g, &s, right, cy + 24.0, &plain(21.0, ui::DIM), 280.0);
            } else {
                let s = format!("{after:+} ms");
                let style = ui::glow(30.0);
                let sw = ui::text_width(g, &s, &style);
                ui::text_right(c, g, &s, right, cy + 17.0, &style, 200.0);
                let s = format!("{before:+}  →");
                ui::text_right(
                    c,
                    g,
                    &s,
                    right - sw - 14.0,
                    cy + 24.0,
                    &plain(20.0, ui::DIM),
                    140.0,
                );
            }
        }
        for (i, choice) in found.choices(self.now).iter().enumerate() {
            let ry = y + 316.0 + i as f32 * 62.0;
            g.clickable((left, ry, inner, 50.0), Press::Row(i));
            let sel = i == self.row;
            if sel {
                ui::selection(c, left, ry, inner, 50.0, 1.0);
            }
            let name = match choice {
                Choice::Set => t("Use These Offsets", "この補正にする"),
                Choice::Again => t("Measure Again", "もう一度測る"),
                Choice::Keep => t("Back", "戻る"),
                Choice::Leave => t("Back Without Changing", "変えずに戻る"),
            };
            let color = if sel { ui::YELLOW } else { ui::TEXT };
            ui::text(
                c,
                g,
                name,
                left + 18.0,
                ry + 11.0,
                &bold(20.0, color),
                420.0,
            );
            if i == 0 && matches!(found.verdict, Verdict::Better | Verdict::Shaky) {
                ui::text_right(
                    c,
                    g,
                    t("Recommended", "おすすめ"),
                    left + inner - 18.0,
                    ry + 14.0,
                    &plain(16.0, ui::DIM),
                    200.0,
                );
            }
        }
    }
}

/// 背景と、上の題と、右上に添える文（初めての案内と同じ形）
pub fn draw_frame(c: &Canvas, g: &mut Gfx, title: &str, note: &str) {
    match g.skin.tex("Graphics/4_background.png") {
        Some(t) => c.draw(&t, 0.0, 0.0),
        None => c.cover(Color32::from_rgb(20, 24, 40)),
    }
    c.cover(Color32::from_rgba_premultiplied(5, 3, 12, 190));
    ui::text(c, g, title, 44.0, 16.0, &bold(26.0, ui::TEXT), 700.0);
    ui::text_right(c, g, note, 1240.0, 24.0, &plain(17.0, ui::DIM), 700.0);
}

/// 上に並べる段の札。`at` が今の段で、前の段にはチェックを付ける（初めての案内と同じ形）
pub fn draw_steps(c: &Canvas, g: &mut Gfx, names: &[&str], at: usize, w: f32) {
    const Y: f32 = 66.0;
    const H: f32 = 44.0;
    for (i, name) in names.iter().enumerate() {
        let x = 40.0 + i as f32 * (w + 14.0);
        let (fill, line, ink) = match i.cmp(&at) {
            std::cmp::Ordering::Less => (ui::PANEL_BG, ui::STRONG.gamma_multiply(0.55), ui::DIM),
            std::cmp::Ordering::Equal => (Color32::from_rgb(52, 40, 34), ui::ORANGE, ui::TEXT),
            std::cmp::Ordering::Greater => (ui::PANEL_BG, GRAY, ui::MUTED),
        };
        ui::round_fill(c, x, Y, w, H, 6.0, fill);
        ui::round_frame(c, x, Y, w, H, 6.0, 2.0, line);
        let style = bold(18.0, ink);
        if i < at {
            // チェック
            let s = Stroke::new(3.0 * c.scale(), ui::STRONG);
            let p = c.painter();
            let (cx, cy) = (x + 23.0, Y + H / 2.0);
            p.line_segment([c.pos(cx - 7.0, cy), c.pos(cx - 2.0, cy + 6.0)], s);
            p.line_segment([c.pos(cx - 2.0, cy + 6.0), c.pos(cx + 8.0, cy - 6.0)], s);
        } else {
            ui::text(c, g, &(i + 1).to_string(), x + 17.0, Y + 10.0, &style, 20.0);
        }
        ui::text(c, g, name, x + 42.0, Y + 10.0, &style, w - 54.0);
    }
}

/// 結果の右の板：音と光、それぞれの叩いたタイミング
fn draw_readings(c: &Canvas, g: &mut Gfx, v: &SyncView, found: &Found) {
    let (x, y, w, _) = RIGHT;
    let (left, inner) = (x + 26.0, w - 52.0);
    let parts = [
        (
            t("With the Sound", "音に合わせて叩いた"),
            &v.sound,
            &found.sound,
        ),
        (
            t("With the Light", "光に合わせて叩いた"),
            &v.light,
            &found.light,
        ),
    ];
    for (i, (name, taps, r)) in parts.into_iter().enumerate() {
        let py = y + 24.0 + i as f32 * 256.0;
        ui::text(c, g, name, left, py, &bold(20.0, ui::TEXT), inner);
        plot(c, g, (left, py + 40.0, inner, 100.0), taps, Some(r), i == 1);
        let ty = py + if i == 1 { 178.0 } else { 156.0 };
        let s = lean_title(lean(r.mean_ms));
        ui::text(
            c,
            g,
            t("Average", "平均"),
            left,
            ty + 4.0,
            &plain(17.0, ui::DIM),
            120.0,
        );
        let used = ui::text_width(g, t("Average", "平均"), &plain(17.0, ui::DIM));
        ui::text(
            c,
            g,
            &s,
            left + used + 14.0,
            ty,
            &bold(21.0, ui::ORANGE),
            200.0,
        );
        ui::text_right(
            c,
            g,
            &tf!("Spread ± {:.0} ms", "ばらつき ± {:.0} ms", r.sd_ms.round()),
            left + inner,
            ty + 4.0,
            &plain(17.0, if r.wide() { ui::ORANGE } else { ui::DIM }),
            180.0,
        );
    }
}

/// 図の端のずれ（ミリ秒）。全部の打撃が入る、いちばん狭いもの
fn plot_range(taps: &Taps) -> f64 {
    let most = taps.offs().fold(0.0_f64, |m, x| m.max(x.abs()));
    [60.0, 100.0, 150.0, 200.0]
        .into_iter()
        .find(|r| most <= *r)
        .unwrap_or(BEAT_MS / 2.0)
}

/// 叩いたずれの図。横が早い・遅い、縦は叩いた順に少しずつずらす。`labels` なら下に向きを書く
fn plot(
    c: &Canvas,
    g: &mut Gfx,
    (x, y, w, h): Rect,
    taps: &Taps,
    reading: Option<&Reading>,
    labels: bool,
) {
    let range = plot_range(taps);
    let mid = x + w / 2.0;
    let at = |off: f64| mid + (off / range) as f32 * (w / 2.0 - 10.0);
    ui::round_fill(
        c,
        x,
        y,
        w,
        h,
        4.0,
        Color32::from_rgba_premultiplied(14, 12, 22, 220),
    );
    // ちょうどから ±5 ms（変えなくてよい幅）
    let near = at(engine::lag::MIN_CHANGE_MS as f64) - mid;
    c.fill(
        mid - near,
        y,
        near * 2.0,
        h,
        ui::STRONG.gamma_multiply(0.18),
    );
    c.fill(mid - 0.75, y, 1.5, h, ui::DIM);
    const ROWS: usize = 6;
    for (i, off) in taps.offs().enumerate() {
        let used = reading.is_none_or(|r| r.used.get(i).copied().unwrap_or(true));
        let py = y + h * (0.12 + 0.76 * (i % ROWS) as f32 / (ROWS as f32 - 1.0));
        ui::dot(c, at(off), py, 6.0, if used { ui::YELLOW } else { GRAY });
    }
    if let Some(r) = reading {
        c.fill(at(r.mean_ms) - 1.5, y - 6.0, 3.0, h + 12.0, ui::ORANGE);
    }
    if labels {
        let style = plain(15.0, ui::MUTED);
        let ly = y + h + 8.0;
        ui::text(c, g, t("← Early", "← 早い"), x, ly, &style, w / 3.0);
        ui::text_center(c, g, t("On Time", "ちょうど"), mid, ly, &style, w / 3.0);
        ui::text_right(c, g, t("Late →", "遅い →"), x + w, ly, &style, w / 3.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZERO: Offsets = Offsets {
        input: 0,
        visual: 0,
    };

    /// 平均 `mean` のまわりに `spread` だけ左右に散らして叩く
    fn reading(mean: f64, spread: f64) -> Reading {
        let mut taps = Taps::default();
        for i in 0..HITS {
            let side = if i % 2 == 0 { spread } else { -spread };
            taps.hit(i as f64 * BEAT_MS + mean + side);
        }
        taps.reading().unwrap()
    }

    #[test]
    fn a_clear_delay_offers_the_new_offsets_first() {
        let f = Found::new(ZERO, reading(18.0, 8.0), reading(40.0, 10.0));
        assert_eq!(f.verdict, Verdict::Better);
        assert_eq!(
            f.fit,
            Offsets {
                input: 18,
                visual: 22
            }
        );
        assert_eq!(f.choices(ZERO)[0], Choice::Set);
    }

    #[test]
    fn already_right_offers_to_go_back() {
        let f = Found::new(ZERO, reading(2.0, 8.0), reading(-1.0, 10.0));
        assert_eq!(f.verdict, Verdict::Same);
        assert_eq!(f.choices(ZERO), [Choice::Keep, Choice::Again]);
    }

    #[test]
    fn uneven_hits_ask_to_measure_again() {
        let f = Found::new(ZERO, reading(30.0, 60.0), reading(30.0, 10.0));
        assert_eq!(f.verdict, Verdict::Shaky);
        assert_eq!(f.choices(ZERO)[0], Choice::Again);
        // 変える値が出ていなければ、選べるものに入れない
        let f = Found::new(ZERO, reading(0.0, 60.0), reading(0.0, 60.0));
        assert!(!f.choices(ZERO).contains(&Choice::Set));
    }

    #[test]
    fn too_long_a_delay_is_not_applied() {
        let f = Found::new(ZERO, reading(250.0, 10.0), reading(250.0, 10.0));
        assert_eq!(f.verdict, Verdict::TooFar);
        assert!(!f.choices(ZERO).contains(&Choice::Set));
    }

    #[test]
    fn the_plot_widens_until_every_hit_fits() {
        let mut taps = Taps::default();
        assert_eq!(plot_range(&taps), 60.0);
        taps.hit(-90.0);
        assert_eq!(plot_range(&taps), 100.0);
        taps.hit(BEAT_MS + 260.0);
        assert_eq!(plot_range(&taps), 300.0);
    }
}
