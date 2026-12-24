//! ドラムの音のバランス（ミキサー）の画面。選曲の簡易設定（この曲）と、設定 ＞ 音（全曲）から開く。
//!
//! 縦のつまみを 12 本（BGM とドラムの 11 パート）並べ、曲の 3 か所ほどをつないだ音を流しながら整える
//! （[`crate::mix_demo`]）。つまみはすぐ音に効く（[`crate::audio::set_part_gains`]）。
//! 2026-12-08 ユーザーが見本の案 B（つまみを並べる）を選んだ。
//!
//! - HT・LT で上げ下げ（5 % ずつ、0〜150 %）、SD・FT でとなりのつまみへ、CY・RD で「この曲」と「全曲」を切り替え、
//!   LC で戻る。キーボードは ↑↓・←→・Tab・Esc、Delete で選んでいるつまみを元に戻す
//! - 全曲の値が土台で、この曲で変えた分は差として覚える（[`crate::drum_mix::with_song`]）
//! - つまみの 100 % は、パートの大きさをそろえた釣り合い（設定「パートの大きさをそろえる」）
//! - この曲で鳴らないパートは暗く出す。つまみの右の印は、そのパートの音が鳴ると光る

use std::collections::VecDeque;
use std::path::PathBuf;

use egui::{Color32, Pos2};
use i18n::{t, tf};

use crate::chart_sound::AutoMix;
use crate::drum_mix::{self, FADER_MAX, FADER_STEP, Faders, PARTS, Part};
use crate::gfx::{Canvas, Gfx, Pointer, Press};
use crate::loading::Job;
use crate::mix_demo::{self, MixDemo};
use crate::settings_ui::{
    self as sui, DIM, Hint, MUTED, ORANGE, Pad, TEXT, YELLOW, bold, plain, round_fill, round_frame,
    text, text_center,
};
use crate::sfx::{Se, Sfx};

/// どちらの値を変えているか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// この曲だけ（全曲の値からの差として覚える）
    Song,
    /// 全曲
    All,
}

/// 画面の操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerInput {
    Up,
    Down,
    Left,
    Right,
    /// この曲と全曲を切り替える
    Switch,
    /// 選んでいるつまみを元に戻す（この曲なら全曲の値、全曲なら 100 %）
    Reset,
    Back,
}

/// 閉じたときに残す値
#[derive(Debug, Clone, PartialEq)]
pub struct MixerResult {
    /// 全曲のつまみ（変えていなければ None）
    pub all: Option<Faders>,
    /// この曲の譜面（難易度すべて）と、全曲の値からの差（変えていなければ None）
    pub song: Option<(Vec<PathBuf>, [i16; PARTS])>,
}

/// 板の位置（1280×720）。選曲の右半分に重ねる
const PANEL_X: f32 = 640.0;
const PANEL_Y: f32 = 22.0;
const PANEL_W: f32 = 616.0;
const PANEL_H: f32 = 550.0;
const DESC_Y: f32 = 580.0;
const DESC_H: f32 = 102.0;
/// つまみの並び
const COL_X: f32 = 682.0;
const COL_DX: f32 = 48.5;
const TRACK_TOP: f32 = 112.0;
const TRACK_H: f32 = 280.0;
/// 鳴ると光る印の段の数と、光が消えるまで（ミリ秒）
const METER_STEPS: usize = 8;
const METER_FADE_MS: f64 = 260.0;

/// 画面の状態
pub struct MixerView {
    /// 流している（流す）譜面
    path: Option<PathBuf>,
    /// この曲の譜面（難易度すべて。この曲の値の保存先。曲を選んでいなければ空）
    charts: Vec<PathBuf>,
    scope: Scope,
    all: Faders,
    song: [i16; PARTS],
    /// 開いたときの値（変えたかどうか）
    first: (Faders, [i16; PARTS]),
    cursor: usize,
    /// 選んでいるつまみを、マウスで押したまま動かしている
    dragging: bool,
    loading: Option<Job<MixDemo>>,
    demo: Option<MixDemo>,
    /// 曲の音を流せない（読めない・出力が無い）
    failed: bool,
    /// パートの大きさをそろえる倍率（試聴を用意するまでは 1）
    level: drum_mix::Gains,
    /// 曲の音量をそろえる倍率（試聴を用意するまでは 1）
    song_gain: f32,
    /// くり返しの回の頭（ホスト時刻、マイクロ秒）
    starts: VecDeque<i64>,
    /// パートごとの、くり返しの中で鳴る時刻と大きさ（光る印）
    beats: Vec<Vec<(f64, f32)>>,
}

impl MixerView {
    /// 開く。`path` は流す譜面（無ければ流さない）、`charts` はこの曲の譜面（空なら全曲だけ）。
    /// `preview` は選曲で流れる音、`auto` は譜面の音の鳴らし方（パートの大きさをそろえるか）
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        path: Option<PathBuf>,
        charts: Vec<PathBuf>,
        scope: Scope,
        all: Faders,
        song: [i16; PARTS],
        rate: Option<u32>,
        preview: Option<PathBuf>,
        auto: AutoMix,
    ) -> Self {
        let scope = if charts.is_empty() { Scope::All } else { scope };
        let loading = match (&path, rate) {
            (Some(p), Some(rate)) => {
                let p = p.clone();
                Some(Job::spawn("mix demo", move || {
                    mix_demo::prepare(&p, preview.as_deref(), rate, auto)
                }))
            }
            _ => None,
        };
        let failed = path.is_some() && loading.is_none();
        Self {
            path,
            charts,
            scope,
            all,
            song,
            first: (all, song),
            cursor: Part::Sd.index(),
            dragging: false,
            loading,
            demo: None,
            failed,
            level: drum_mix::FLAT,
            song_gain: 1.0,
            starts: VecDeque::new(),
            beats: vec![Vec::new(); PARTS],
        }
    }

    /// 鳴らすつまみ（全曲の値に、この曲の差を乗せたもの）
    fn faders(&self) -> Faders {
        drum_mix::with_song(&self.all, &self.song)
    }

    /// パートごとの音量（そろえた釣り合いとつまみに、曲の音量をそろえる倍率を掛けたもの）
    fn gains(&self) -> drum_mix::Gains {
        drum_mix::gains(&self.level, &self.faders()).map(|g| g * self.song_gain)
    }

    /// 試聴にパートの音量をかける
    fn apply(&self) {
        crate::audio::set_part_gains(&self.gains());
    }

    /// 毎フレーム呼ぶ。試聴を用意できたら流し始める
    pub fn update(&mut self, sfx: &mut Sfx) {
        if let Some(job) = &self.loading
            && let Some(r) = job.poll()
        {
            self.loading = None;
            match r {
                Ok(demo) => {
                    self.level = demo.level;
                    self.song_gain = demo.song;
                    self.beats = vec![Vec::new(); PARTS];
                    for h in demo.drums.iter() {
                        self.beats[h.part.index()].push((h.at_ms, h.gain));
                    }
                    self.apply();
                    sfx.play_mix_loop(demo.bgm.clone(), demo.drums.clone());
                    self.demo = Some(demo);
                }
                Err(e) => {
                    log::warn!("ドラムの音のバランスの試聴を用意できませんでした: {e:#}");
                    self.failed = true;
                }
            }
        }
        if self.demo.is_some() {
            self.starts.extend(sfx.take_loop_starts());
            while self.starts.len() > 4 {
                self.starts.pop_front();
            }
        }
    }

    /// 閉じる（流すのをやめる）。変えた値を返す
    pub fn close(self, sfx: &mut Sfx) -> MixerResult {
        if self.demo.is_some() {
            sfx.stop_loop();
        }
        self.result()
    }

    /// 変えた値
    fn result(self) -> MixerResult {
        MixerResult {
            all: (self.all != self.first.0).then_some(self.all),
            song: (self.song != self.first.1 && !self.charts.is_empty())
                .then_some((self.charts, self.song)),
        }
    }

    /// 操作する。戻るなら true。鳴らす効果音も返す
    pub fn input(&mut self, input: MixerInput) -> (bool, Option<Se>) {
        let p = self.cursor;
        let se = match input {
            MixerInput::Back => return (true, Some(Se::Cancel)),
            MixerInput::Left => {
                self.cursor = (self.cursor + PARTS - 1) % PARTS;
                Some(Se::Move)
            }
            MixerInput::Right => {
                self.cursor = (self.cursor + 1) % PARTS;
                Some(Se::Move)
            }
            MixerInput::Switch if self.charts.is_empty() => None,
            MixerInput::Switch => {
                self.scope = match self.scope {
                    Scope::Song => Scope::All,
                    Scope::All => Scope::Song,
                };
                Some(Se::Change)
            }
            MixerInput::Up | MixerInput::Down => {
                let step = i16::from(FADER_STEP);
                let delta = if input == MixerInput::Up { step } else { -step };
                let now = i16::from(self.shown(p));
                // 5 % の刻みにそろえる
                let next = ((now + delta).div_euclid(step) * step).clamp(0, i16::from(FADER_MAX));
                if next == now {
                    None
                } else {
                    self.set(p, next as u8);
                    Some(Se::Change)
                }
            }
            MixerInput::Reset => {
                match self.scope {
                    Scope::Song => self.song[p] = 0,
                    Scope::All => self.all[p] = 100,
                }
                self.apply();
                Some(Se::Change)
            }
        };
        (false, se)
    }

    /// マウスで押した。右上の「この曲」「全曲」と、板の外（閉じる）。つまみは [`Self::mouse`]
    pub fn press(&mut self, press: Press) -> (bool, Option<Se>) {
        match press {
            Press::Chip(_, i) if (i == 1) != (self.scope == Scope::All) => {
                self.input(MixerInput::Switch)
            }
            Press::Outside => self.input(MixerInput::Back),
            _ => (false, None),
        }
    }

    /// マウスでつまみを動かす。溝を押すとそこまで動き、押したまま上下に動かせる
    pub fn mouse(&mut self, m: Pointer) -> (bool, Option<Se>) {
        if let Some((p, at)) = m.pressed.and_then(|at| Some((column_at(at)?, at))) {
            // 数字や札を押したときは、選ぶだけ
            let track = TRACK_TOP - 12.0..TRACK_TOP + TRACK_H + 12.0;
            self.dragging = track.contains(&at.y);
            let se = (self.cursor != p && !self.dragging).then_some(Se::Move);
            self.cursor = p;
            if !self.dragging {
                return (false, se);
            }
        }
        let at = m.hover.filter(|_| self.dragging);
        self.dragging &= m.down;
        let Some(at) = at else {
            return (false, None);
        };
        let ratio = 1.0 - (at.y - TRACK_TOP) / TRACK_H;
        let steps = (ratio * f32::from(FADER_MAX) / f32::from(FADER_STEP)).round() as i32;
        let value = (steps * i32::from(FADER_STEP)).clamp(0, i32::from(FADER_MAX)) as u8;
        if value == self.shown(self.cursor) {
            return (false, None);
        }
        self.set(self.cursor, value);
        (false, None)
    }

    /// ホイールを回す前に、マウスで指しているつまみを選ぶ
    pub fn point_at(&mut self, p: Pos2) {
        if let Some(i) = column_at(p).filter(|_| !self.dragging) {
            self.cursor = i;
        }
    }

    /// つまみ `p` に出す値
    fn shown(&self, p: usize) -> u8 {
        match self.scope {
            Scope::Song => self.faders()[p],
            Scope::All => self.all[p],
        }
    }

    fn set(&mut self, p: usize, value: u8) {
        match self.scope {
            Scope::Song => self.song[p] = i16::from(value) - i16::from(self.all[p]),
            Scope::All => self.all[p] = value,
        }
        self.apply();
    }

    /// くり返しの中の今の時刻（ミリ秒。流していなければ None）
    fn loop_ms(&self) -> Option<f64> {
        let demo = self.demo.as_ref()?;
        let now = crate::time::host_us();
        let start = self.starts.iter().rev().find(|&&s| s <= now)?;
        Some(((now - start) as f64 / 1000.0).min(demo.len_ms))
    }

    /// パート `p` の光る印の高さ（0〜1。dB で目盛る）
    fn meter(&self, p: usize, at: f64) -> f32 {
        let gain = self.gains()[p];
        let amp = if p == Part::Bgm.index() {
            // BGM は流している音の大きさ（少しの間の山）
            let Some(demo) = &self.demo else { return 0.0 };
            let i = (at / mix_demo::ENVELOPE_MS) as usize;
            let k = (METER_FADE_MS / mix_demo::ENVELOPE_MS / 2.0) as usize;
            demo.bgm_peaks
                .get(i.saturating_sub(k)..=i.min(demo.bgm_peaks.len().saturating_sub(1)))
                .map_or(0.0, |w| w.iter().fold(0.0f32, |m, &v| m.max(v)))
        } else {
            self.beats[p]
                .iter()
                .filter(|(ms, _)| *ms <= at && at - ms < METER_FADE_MS)
                .map(|(ms, g)| g * (1.0 - ((at - ms) / METER_FADE_MS) as f32))
                .fold(0.0, f32::max)
        };
        meter_height(amp * gain)
    }

    /// 画面の下の案内
    pub fn hints(&self) -> Vec<Hint<'static>> {
        let mut h: Vec<Hint<'static>> = vec![
            (&[Pad::HT], t("Up", "上げる")),
            (&[Pad::LT], t("Down", "下げる")),
            (&[Pad::SD, Pad::FT], t("Next Slider", "となりへ")),
        ];
        if !self.charts.is_empty() {
            h.push((
                &[Pad::CY, Pad::RD],
                t("This Song / All Songs", "この曲 / 全曲"),
            ));
        }
        h.push((&[Pad::LC], t("Back (Esc)", "戻る（Esc）")));
        h.push((&[], t("Del: Reset", "Del で元に戻す")));
        h
    }

    /// 下の画面（選曲や設定）の上に重ねて描く
    pub fn draw(&self, c: &Canvas, g: &mut Gfx) {
        c.cover(Color32::from_rgba_premultiplied(3, 2, 8, 150));
        g.block(Press::Outside);
        let whole = DESC_Y + DESC_H - PANEL_Y;
        g.clickable((PANEL_X, PANEL_Y, PANEL_W, whole), Press::Nothing);
        let solid = Color32::from_rgb(9, 7, 17);
        c.fill(PANEL_X, PANEL_Y, PANEL_W, PANEL_H, solid);
        c.fill(PANEL_X, PANEL_Y, PANEL_W, 3.0, sui::MAGENTA);
        c.fill(PANEL_X, DESC_Y, PANEL_W, DESC_H, solid);
        c.fill(PANEL_X, DESC_Y, PANEL_W, 3.0, sui::MAGENTA);
        text(
            c,
            g,
            t("Drum Mix", "ドラムの音のバランス"),
            PANEL_X + 22.0,
            PANEL_Y + 12.0,
            &bold(22.0, TEXT),
            360.0,
        );
        self.draw_scope(c, g);
        let at = self.loop_ms();
        // BGM とドラムの間の区切り
        c.fill(COL_X + COL_DX / 2.0, 72.0, 1.0, 380.0, sui::PANEL_LINE);
        for p in Part::ALL {
            self.draw_column(c, g, p, at);
        }
        self.draw_strip(c, g, at);
        self.draw_key(c, g);
        self.draw_desc(c, g);
        sui::legend(c, g, &self.hints());
    }

    /// 右上の「この曲」「全曲」
    fn draw_scope(&self, c: &Canvas, g: &mut Gfx) {
        let right = PANEL_X + PANEL_W - 22.0;
        let items = [
            (Scope::Song, t("This Song", "この曲")),
            (Scope::All, t("All Songs", "全曲")),
        ];
        let style = bold(14.0, TEXT);
        let mut x = right;
        for (scope, label) in items.iter().rev() {
            if *scope == Scope::Song && self.charts.is_empty() {
                continue;
            }
            let w = sui::text_width(g, label, &style) + 22.0;
            x -= w;
            let on = self.scope == *scope;
            let (bg, fg) = if on {
                (ORANGE, Color32::BLACK)
            } else {
                (Color32::from_rgb(40, 36, 56), DIM)
            };
            round_fill(c, x, PANEL_Y + 14.0, w, 24.0, 12.0, bg);
            let i = usize::from(*scope == Scope::All);
            g.clickable((x, PANEL_Y + 10.0, w, 32.0), Press::Chip(0, i));
            text(c, g, label, x + 11.0, PANEL_Y + 17.0, &bold(14.0, fg), w);
            x -= 6.0;
        }
    }

    /// つまみ 1 本
    fn draw_column(&self, c: &Canvas, g: &mut Gfx, part: Part, at: Option<f64>) {
        let p = part.index();
        let cx = COL_X + COL_DX * p as f32;
        g.clickable((cx - 21.0, 70.0, 42.0, 376.0), Press::Own);
        let used = self
            .demo
            .as_ref()
            .is_none_or(|d| d.notes[p] > 0 || part == Part::Bgm);
        let sel = p == self.cursor;
        let color = part_color(part);
        let color = if used {
            color
        } else {
            color.gamma_multiply(0.3)
        };
        if sel {
            round_fill(
                c,
                cx - 21.0,
                70.0,
                42.0,
                376.0,
                6.0,
                Color32::from_rgba_premultiplied(60, 40, 10, 120),
            );
            round_frame(c, cx - 21.0, 70.0, 42.0, 376.0, 6.0, 2.0, ORANGE);
        }
        let value = self.shown(p);
        let value_style = if sel {
            bold(15.0, YELLOW)
        } else if used {
            bold(15.0, TEXT)
        } else {
            bold(15.0, MUTED)
        };
        text_center(c, g, &value.to_string(), cx, 78.0, &value_style, 44.0);
        // この曲だけ変えたつまみの点
        if self.song[p] != 0 {
            c.painter()
                .circle_filled(c.pos(cx, 102.0), 3.5 * c.scale(), ORANGE);
        }
        let y_of = |v: u8| TRACK_TOP + TRACK_H * (1.0 - f32::from(v) / f32::from(FADER_MAX));
        // 溝と、下からつまみまでの色
        round_fill(
            c,
            cx - 3.0,
            TRACK_TOP,
            6.0,
            TRACK_H,
            3.0,
            Color32::from_rgb(38, 34, 52),
        );
        let y = y_of(value);
        round_fill(c, cx - 3.0, y, 6.0, TRACK_TOP + TRACK_H - y, 3.0, color);
        // 100 % の目盛り
        c.fill(cx - 14.0, y_of(100), 5.0, 1.0, MUTED);
        // この曲を変えているときは、全曲の値の印
        if self.scope == Scope::Song && self.song[p] != 0 {
            let ay = y_of(self.all[p]);
            let s = c.scale();
            c.painter().add(egui::Shape::convex_polygon(
                vec![
                    c.pos(cx + 9.0, ay),
                    c.pos(cx + 15.0, ay - 4.0),
                    c.pos(cx + 15.0, ay + 4.0),
                ],
                TEXT,
                egui::Stroke::new(0.0 * s, TEXT),
            ));
        }
        // つまみ
        round_fill(
            c,
            cx - 13.0,
            y - 5.0,
            26.0,
            10.0,
            3.0,
            Color32::from_rgb(236, 232, 246),
        );
        c.fill(cx - 9.0, y - 0.5, 18.0, 1.5, color);
        // 鳴ると光る印
        let lit = at.map_or(0.0, |ms| self.meter(p, ms));
        let steps = (lit * METER_STEPS as f32).ceil() as usize;
        for k in 0..METER_STEPS {
            let sy = TRACK_TOP + TRACK_H - 9.0 * (k as f32 + 1.0);
            let on = k < steps;
            let col = if !on {
                Color32::from_rgb(34, 30, 46)
            } else if k >= METER_STEPS - 1 {
                Color32::from_rgb(255, 92, 72)
            } else if k >= METER_STEPS - 3 {
                ORANGE
            } else {
                Color32::from_rgb(110, 230, 120)
            };
            c.fill(cx + 10.0, sy, 4.0, 7.0, col);
        }
        // 札
        let label = part_label(part);
        let style = bold(12.0, Color32::BLACK);
        let w = sui::text_width(g, label, &style).max(18.0) + 14.0;
        round_fill(c, cx - w / 2.0, 408.0, w, 22.0, 11.0, color);
        text_center(c, g, label, cx, 411.0, &style, w);
    }

    /// 流している所（つないだ区間の帯と、今の位置）
    fn draw_strip(&self, c: &Canvas, g: &mut Gfx, at: Option<f64>) {
        let (x, y, w) = (PANEL_X + 24.0, 486.0, PANEL_W - 48.0);
        let head = plain(14.0, DIM);
        let Some(demo) = &self.demo else {
            let msg = if self.failed {
                t(
                    "Can't play this song's sounds here.",
                    "この曲の音は流せません。",
                )
            } else if self.path.is_none() {
                t(
                    "Pick a song in song select to hear it while you adjust.",
                    "選曲で曲を選ぶと、曲を流しながら整えられます。",
                )
            } else {
                t("Getting the song ready…", "曲の音を用意しています…")
            };
            text(c, g, msg, x, y - 20.0, &head, w);
            return;
        };
        let n = demo.pieces.len();
        let head_text = if n > 1 {
            tf!(
                "Now playing ({n} parts of the song, looped)",
                "流している所（{n} か所をつないでくり返し）"
            )
        } else {
            t("Now playing (looped)", "流している所（くり返し）").to_owned()
        };
        text(c, g, &head_text, x, y - 20.0, &head, w);
        let len = demo.len_ms.max(1.0);
        let now = at.unwrap_or(-1.0);
        for piece in &demo.pieces {
            let px = x + w * (piece.at_ms / len) as f32;
            let pw = w * ((piece.to_ms - piece.from_ms) / len) as f32 - 3.0;
            let playing = (piece.at_ms..piece.at_ms + piece.to_ms - piece.from_ms).contains(&now);
            let (bg, fg) = if playing {
                (Color32::from_rgb(110, 66, 10), YELLOW)
            } else {
                (Color32::from_rgb(36, 32, 50), DIM)
            };
            round_fill(c, px, y, pw, 22.0, 3.0, bg);
            if playing {
                round_frame(c, px, y, pw, 22.0, 3.0, 1.0, ORANGE);
            }
            let (a, b) = (piece.bars.first, piece.bars.last());
            let label = tf!("Measures {a}–{b}", "{a}〜{b} 小節");
            text_center(
                c,
                g,
                &label,
                px + pw / 2.0,
                y + 3.0,
                &plain(13.0, fg),
                pw - 6.0,
            );
        }
        if at.is_some() {
            let hx = x + w * (now / len) as f32;
            c.fill(hx - 1.0, y - 4.0, 2.0, 30.0, Color32::WHITE);
        }
    }

    /// 印の見方
    fn draw_key(&self, c: &Canvas, g: &mut Gfx) {
        let y = 530.0;
        let style = plain(13.0, MUTED);
        let mut x = PANEL_X + 24.0;
        if self.scope == Scope::Song {
            c.painter().add(egui::Shape::convex_polygon(
                vec![
                    c.pos(x, y + 8.0),
                    c.pos(x + 6.0, y + 4.0),
                    c.pos(x + 6.0, y + 12.0),
                ],
                TEXT,
                egui::Stroke::NONE,
            ));
            x += 12.0;
            x += text(c, g, t("All-songs value", "全曲の値"), x, y, &style, 200.0) + 18.0;
        }
        c.painter()
            .circle_filled(c.pos(x + 3.0, y + 8.0), 3.5 * c.scale(), ORANGE);
        x += 12.0;
        x += text(
            c,
            g,
            t("Changed for this song", "この曲だけ変えたつまみ"),
            x,
            y,
            &style,
            220.0,
        ) + 18.0;
        c.fill(x, y + 3.0, 4.0, 5.0, Color32::from_rgb(110, 230, 120));
        c.fill(x, y + 9.0, 4.0, 5.0, Color32::from_rgb(110, 230, 120));
        x += 10.0;
        text(
            c,
            g,
            t("Lights when it sounds", "音が鳴ると光る"),
            x,
            y,
            &style,
            200.0,
        );
    }

    /// 下の説明
    fn draw_desc(&self, c: &Canvas, g: &mut Gfx) {
        let part = Part::ALL[self.cursor];
        let p = self.cursor;
        let x = PANEL_X + 22.0;
        let mut hx =
            x + text(
                c,
                g,
                part_name(part),
                x,
                DESC_Y + 14.0,
                &bold(18.0, TEXT),
                260.0,
            ) + 14.0;
        if !self.charts.is_empty() {
            let song = tf!("This song {}%", "この曲 {} %", self.faders()[p]);
            hx += text(c, g, &song, hx, DESC_Y + 17.0, &bold(14.0, ORANGE), 200.0) + 12.0;
        }
        let all = tf!("All songs {}%", "全曲 {} %", self.all[p]);
        text(c, g, &all, hx, DESC_Y + 17.0, &bold(14.0, ORANGE), 200.0);
        let used = self
            .demo
            .as_ref()
            .is_none_or(|d| d.notes[p] > 0 || part == Part::Bgm);
        let mut body = match (self.scope, part) {
            (Scope::Song, Part::Bgm) => t(
                "How loud this song's BGM and sound effects play. You hear the change right away, and it's used the next time you play this song.",
                "この曲の BGM と効果音の大きさです。曲を流しながら変えられ、次からこの曲を遊ぶときに使われます。",
            )
            .to_owned(),
            (Scope::All, Part::Bgm) => t(
                "How loud the BGM and sound effects play in every song. Songs you changed on their own keep their difference on top.",
                "全部の曲の BGM と効果音の大きさです。この曲だけ変えた曲は、その差を上に乗せます。",
            )
            .to_owned(),
            (Scope::Song, _) => tf!(
                "How loud the {} plays in this song. You hear the change right away, and it's used the next time you play this song. The marks next to the slider light up when it sounds.",
                "この曲で鳴らす{}の大きさです。曲を流しながら変えられ、次からこの曲を遊ぶときに使われます。つまみの右の印は、音が鳴ると光ります。",
                part_name(part)
            ),
            (Scope::All, _) => tf!(
                "How loud the {} plays in every song. Songs you changed on their own keep their difference on top. 100% is the evened-out balance.",
                "全部の曲で鳴らす{}の大きさです。この曲だけ変えた曲は、その差を上に乗せます。100 % はパートの大きさをそろえた釣り合いです。",
                part_name(part)
            ),
        };
        if !used {
            body.push_str(t(
                " It doesn't sound in this song.",
                "この曲では鳴りません。",
            ));
        }
        sui::paragraph(
            c,
            g,
            &body,
            x,
            DESC_Y + 44.0,
            PANEL_W - 44.0,
            20.0,
            DESC_Y + DESC_H,
            &plain(14.0, DIM),
        );
    }
}

/// 光る印の下の端（dB）。これより小さい音は光らない
const METER_FLOOR_DB: f32 = -36.0;

/// 大きさ（1 が出力の上限）を光る印の高さ（0〜1）に
fn meter_height(amp: f32) -> f32 {
    if amp <= 0.0 {
        return 0.0;
    }
    ((20.0 * amp.log10() - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0)
}

/// つまみの札（短く）
fn part_label(part: Part) -> &'static str {
    match part {
        Part::Bgm => t("BGM", "曲"),
        Part::Lc => "LC",
        Part::Hh => "HH",
        Part::Lp => "LP",
        Part::Sd => "SD",
        Part::Ht => "HT",
        Part::Bd => "BD",
        Part::Lt => "LT",
        Part::Ft => "FT",
        Part::Cy => "CY",
        Part::Rd => "RD",
        Part::Special => t("Extra", "特殊"),
    }
}

/// 点（NX の座標）にあるつまみの列
fn column_at(p: Pos2) -> Option<usize> {
    let i = ((p.x - COL_X) / COL_DX).round();
    let inside = (0.0..PARTS as f32).contains(&i) && (70.0..446.0).contains(&p.y);
    inside.then_some(i as usize)
}

/// パートの名前（説明の欄）
fn part_name(part: Part) -> &'static str {
    match part {
        Part::Bgm => t("BGM", "曲の音"),
        Part::Lc => t("Left Crash", "クラッシュ（左）"),
        Part::Hh => t("Hi-Hat", "ハイハット"),
        Part::Lp => t("Hi-Hat Pedal", "左ペダル"),
        Part::Sd => t("Snare", "スネア"),
        Part::Ht => t("High Tom", "タム 1"),
        Part::Bd => t("Bass Drum", "バスドラム"),
        Part::Lt => t("Low Tom", "タム 2"),
        Part::Ft => t("Floor Tom", "フロアタム"),
        Part::Cy => t("Right Crash", "クラッシュ（右）"),
        Part::Rd => t("Ride", "ライド"),
        Part::Special => t(
            "Extra Sounds (Splash, Clap…)",
            "特殊な音（スプラッシュ・クラップなど）",
        ),
    }
}

/// つまみの色（操作の案内のパッドと同じ）
fn part_color(part: Part) -> Color32 {
    use dtx::DrumLane;
    match part {
        Part::Bgm => Color32::from_rgb(200, 198, 212),
        Part::Lc => sui::lane_color(DrumLane::LC),
        Part::Hh => sui::lane_color(DrumLane::HH),
        Part::Lp => sui::lane_color(DrumLane::LP),
        Part::Sd => sui::lane_color(DrumLane::SD),
        Part::Ht => sui::lane_color(DrumLane::HT),
        Part::Bd => sui::lane_color(DrumLane::BD),
        Part::Lt => sui::lane_color(DrumLane::LT),
        Part::Ft => sui::lane_color(DrumLane::FT),
        Part::Cy => sui::lane_color(DrumLane::CY),
        Part::Rd => sui::lane_color(DrumLane::RD),
        Part::Special => Color32::from_rgb(222, 220, 232),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(charts: Vec<PathBuf>) -> MixerView {
        MixerView::open(
            None,
            charts,
            Scope::Song,
            drum_mix::UNITY,
            [0; PARTS],
            None,
            None,
            AutoMix::default(),
        )
    }

    #[test]
    fn this_song_keeps_its_difference_from_all_songs() {
        let mut v = view(vec![PathBuf::from("a/bas.dtx"), PathBuf::from("a/mas.dtx")]);
        assert_eq!(v.cursor, Part::Sd.index());
        // スネアを 2 回下げる → この曲だけ 90 %
        v.input(MixerInput::Down);
        v.input(MixerInput::Down);
        assert_eq!(v.shown(Part::Sd.index()), 90);
        // 全曲に切り替えて、ハイハットを 1 つ上げる
        v.input(MixerInput::Switch);
        assert_eq!(v.scope, Scope::All);
        v.input(MixerInput::Left);
        v.input(MixerInput::Left);
        v.input(MixerInput::Up);
        assert_eq!(v.all[Part::Hh.index()], 105);
        // この曲のスネアは差のまま（全曲を 100 → 90 に下げても、この曲は 80）
        v.cursor = Part::Sd.index();
        v.input(MixerInput::Down);
        v.input(MixerInput::Down);
        assert_eq!(v.faders()[Part::Sd.index()], 80);
        let r = v.result();
        let mut all = drum_mix::UNITY;
        all[Part::Hh.index()] = 105;
        all[Part::Sd.index()] = 90;
        assert_eq!(r.all, Some(all));
        let (charts, song) = r.song.unwrap();
        assert_eq!(charts.len(), 2);
        assert_eq!(song[Part::Sd.index()], -10);
    }

    /// 列 `part` の、つまみの溝の上から `ratio`（0 が上の端）の所
    fn track(part: Part, ratio: f32) -> Pos2 {
        Pos2::new(
            COL_X + part.index() as f32 * COL_DX,
            TRACK_TOP + TRACK_H * ratio,
        )
    }

    #[test]
    fn dragging_moves_the_fader_in_steps_of_five() {
        let mut v = view(vec![PathBuf::from("a/bas.dtx")]);
        let hold = |at: Pos2| Pointer {
            down: true,
            hover: Some(at),
            ..Default::default()
        };
        // 溝を押すと、そこまで動く
        let top = track(Part::Hh, 0.0);
        v.mouse(Pointer {
            pressed: Some(top),
            ..hold(top)
        });
        assert_eq!(v.cursor, Part::Hh.index());
        assert_eq!(v.shown(Part::Hh.index()), FADER_MAX);
        // 押したまま動かすと、5 ずつ付いてくる。隣の列へずれても、つかんだつまみのまま
        v.mouse(hold(track(Part::Sd, 0.51)));
        let now = v.shown(Part::Hh.index());
        assert!(now.is_multiple_of(FADER_STEP) && now < FADER_MAX, "{now}");
        assert_eq!(v.shown(Part::Sd.index()), 100);
        v.mouse(hold(track(Part::Hh, 1.5)));
        assert_eq!(v.shown(Part::Hh.index()), 0);
        // 離したあとは動かない
        v.mouse(Pointer {
            hover: Some(track(Part::Hh, 1.5)),
            ..Default::default()
        });
        v.mouse(Pointer {
            hover: Some(top),
            ..Default::default()
        });
        assert_eq!(v.shown(Part::Hh.index()), 0);
        // 溝の下（名前と数字）を押すと、選ぶだけ
        let below = Pos2::new(track(Part::Cy, 0.0).x, TRACK_TOP + TRACK_H + 30.0);
        v.mouse(Pointer {
            pressed: Some(below),
            ..hold(below)
        });
        assert_eq!(v.cursor, Part::Cy.index());
        assert_eq!(v.shown(Part::Cy.index()), 100);
        // ホイールは、指している列のつまみを動かす
        v.point_at(track(Part::Bd, 0.3));
        assert_eq!(v.cursor, Part::Bd.index());
    }

    #[test]
    fn clicking_switches_the_scope_and_closes_outside() {
        let mut v = view(vec![PathBuf::from("a/bas.dtx")]);
        assert_eq!(v.press(Press::Chip(0, 0)), (false, None));
        assert_eq!(v.scope, Scope::Song);
        v.press(Press::Chip(0, 1));
        assert_eq!(v.scope, Scope::All);
        assert_eq!(v.press(Press::Own), (false, None));
        assert!(v.press(Press::Outside).0);
    }

    #[test]
    fn values_stay_on_the_grid_and_in_range() {
        let mut v = view(vec![PathBuf::from("a/bas.dtx")]);
        for _ in 0..40 {
            v.input(MixerInput::Up);
        }
        assert_eq!(v.shown(Part::Sd.index()), FADER_MAX);
        for _ in 0..40 {
            v.input(MixerInput::Down);
        }
        assert_eq!(v.shown(Part::Sd.index()), 0);
        v.input(MixerInput::Reset);
        assert_eq!(v.shown(Part::Sd.index()), 100);
        // 何も変えずに閉じたら残さない
        let r = view(vec![PathBuf::from("a/bas.dtx")]).result();
        assert_eq!(
            r,
            MixerResult {
                all: None,
                song: None
            }
        );
    }

    #[test]
    fn the_meter_reads_in_decibels() {
        assert_eq!(meter_height(0.0), 0.0);
        assert_eq!(meter_height(1.0), 1.0);
        assert_eq!(meter_height(2.0), 1.0);
        // −18 dB で半分
        assert!((meter_height(10f32.powf(-18.0 / 20.0)) - 0.5).abs() < 1e-4);
        assert_eq!(meter_height(10f32.powf(-40.0 / 20.0)), 0.0);
    }

    #[test]
    fn without_a_song_only_all_songs_can_change() {
        let mut v = view(Vec::new());
        assert_eq!(v.scope, Scope::All);
        assert_eq!(v.input(MixerInput::Switch), (false, None));
        assert_eq!(v.scope, Scope::All);
        assert!(v.input(MixerInput::Back).0);
    }
}
