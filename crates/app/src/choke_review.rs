//! 拾ったチョークを、譜面に書く前に確かめて直す画面（結果の 2 ページ目から開く。2026-12-08 の見本の案 B）。
//!
//! - 左に拾った所の一覧。行ごとに書く・書かないを選び、寄せる細かさ（[`Grid`]）のます目ずつ前後にずらせる。
//!   いちばん上の「すべての所」の行では、書くものをまとめてずらす（握るのがいつも遅い・早いとき）
//! - 右に小さなレーン（[`draw_mini_lanes`]）。拾った所の前後を、本番と同じ音（BGM とドラムの音符）で
//!   [`ROUNDS`] 回ずつ鳴らし、終わると次の所へ進む。止める所でシンバルの音が止まる
//! - 試聴中にそのシンバルを握り直すと、握った所にいちばん近います目に置き直す（[`regrip`]）
//! - レーンの薄いふちは実際に握った所、挟む三角は書く所
//!
//! 書くのは結果の画面と同じく `main.rs`（CY 2 回＋確かめ、キーボードは C）。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use dtx::{DrumLane, TempoMap};
use egui::Color32;
use engine::judge::LaneGroups;
use i18n::{t, tf};

use crate::chart_sound::AutoMix;
use crate::choke_pick::{Grid, PickedChoke, Placed, regrip, shift};
use crate::game::BeatLine;
use crate::gfx::{Canvas, Gfx, Press};
use crate::loading::Job;
use crate::play_view::{Looks, MiniChoke, draw_mini_lanes};
use crate::section_sound::SongSounds;
use crate::settings_ui::{self as ui, Pad};
use crate::sfx::{Se, Sfx};

/// 1 か所を何回鳴らしてから次へ進むか
const ROUNDS: u32 = 2;
/// 鳴らす所: 止めるシンバルの [`LEAD_BEATS`] 拍前を含む小節の頭から、止める所の [`TAIL_BEATS`] 拍後を含む
/// 小節の終わりまで（たいてい 2 小節）
const LEAD_BEATS: f64 = 1.0;
const TAIL_BEATS: f64 = 1.0;
/// 鳴らす長さの上限（ミリ秒。テンポがとても遅い曲で長くなりすぎないように）
const MAX_SPAN_MS: f64 = 12_000.0;
/// 音を出せないときに、絵だけ流すくり返しのあいだ（ミリ秒。音を流すときの区間のくり返しと同じくらい）
const SILENT_GAP_MS: f64 = 600.0;
/// 一覧に一度に出す行（「すべての所」の行も入れて）
const ROWS_SHOWN: usize = 6;
/// 一覧の行の高さ
const ROW_H: f32 = 56.0;
/// 左の列の左と幅
const LEFT_X: f32 = 44.0;
const LEFT_W: f32 = 700.0;
/// 一覧の上の端
const ROWS_Y: f32 = 172.0;
/// 右の小さなレーンの板
const LANE_BOX: (f32, f32, f32, f32) = (766.0, 30.0, 474.0, 576.0);
/// 「ずらせません」などの知らせを出しておく長さ
const NOTE_FOR: Duration = Duration::from_millis(2500);

/// 画面の操作（パッド・キーボード・マウス）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Up,
    Down,
    /// 前へ（-1）か後へ（1）ずらす
    Shift(i32),
    /// 寄せる細かさを次へ
    NextGrid,
    SetGrid(Grid),
    /// 書く・書かないを切り替える
    Toggle,
    /// 行を選ぶ（0 は「すべての所」）
    Row(usize),
    /// 行の書く・書かないを切り替える
    ToggleRow(usize),
}

/// 曲の音を読む具合
#[derive(Default)]
struct Audio {
    loading: Option<Job<SongSounds>>,
    sounds: Option<Arc<SongSounds>>,
    /// 音を出せない（出力が無い、読めなかった）
    off: bool,
}

/// 試聴している所
struct Playing {
    /// 拾ったチョークの添字
    index: usize,
    /// 鳴らしている曲の時刻
    from_ms: f64,
    to_ms: f64,
    /// 鳴らし終えた回数
    rounds: u32,
    /// 前のフレームの、鳴っている所（頭から 0〜1。くり返しのあいだは None）
    last_pos: Option<f32>,
    /// 音を流している（でなければ `clock` の絵だけ）
    sounding: bool,
    clock: Instant,
}

pub struct ChokeReview {
    title: String,
    tempo: TempoMap,
    /// 譜面の音符（時刻、レーン。時刻の順）
    notes: Vec<(f64, DrumLane)>,
    lines: Vec<BeatLine>,
    /// 譜面にもとからあるチョーク（止めるシンバルの時刻、止める時刻、レーン）
    chart_chokes: Vec<(f64, f64, DrumLane)>,
    /// 譜面の小節の数（帯に使う）
    measures: u32,
    /// 拾ったチョーク（直したもの）
    pub list: Vec<PickedChoke>,
    grid: Grid,
    /// 選んでいる行（0 は「すべての所」、1 から拾った所）
    cursor: usize,
    /// 一覧のいちばん上に出している行
    top: usize,
    looks: Looks,
    audio: Audio,
    playing: Option<Playing>,
    note: Option<(String, Instant)>,
    /// マウスで押せる所の操作（描いた順。[`Press::Row`] の番号）
    spots: Vec<Input>,
}

impl ChokeReview {
    /// 譜面 `path` の拾ったチョーク `list` を確かめる画面を開く。`rate` は音の出力のサンプリング周波数
    /// （出力が無ければ None で、絵だけ流す）。曲の音は別のスレッドで読む
    pub fn open(
        path: &Path,
        title: &str,
        list: &[PickedChoke],
        looks: Looks,
        rate: Option<u32>,
        auto: AutoMix,
    ) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        let chart = dtx::load(&bytes);
        let tempo = TempoMap::build(&chart);
        let drum = tempo.drum_notes(&chart);
        let chart_chokes = tempo
            .chokes(&chart)
            .into_iter()
            .map(|c| {
                let from = drum
                    .iter()
                    .rev()
                    .find(|n| n.lane == c.lane && n.ms < c.ms)
                    .map_or(c.ms, |n| n.ms);
                (from, c.ms, c.lane)
            })
            .collect();
        let mut audio = Audio::default();
        match rate {
            Some(rate) => {
                let path: PathBuf = path.to_owned();
                audio.loading = Some(Job::spawn("choke review sounds", move || {
                    SongSounds::load(&path, rate, auto)
                }));
            }
            None => audio.off = true,
        }
        Ok(Self {
            title: title.to_owned(),
            notes: drum.iter().map(|n| (n.ms, n.lane)).collect(),
            lines: crate::game::beat_lines(&tempo),
            measures: tempo.measure_count() as u32,
            tempo,
            chart_chokes,
            list: list.to_vec(),
            grid: Grid::default(),
            cursor: if list.is_empty() { 0 } else { 1 },
            top: 0,
            looks,
            audio,
            playing: None,
            note: None,
            spots: Vec::new(),
        })
    }

    /// 書くことにしたチョークの数
    pub fn chosen(&self) -> usize {
        self.list.iter().filter(|p| p.on).count()
    }

    /// 毎フレーム呼ぶ。曲の音を読み終えたら流し始め、1 か所を [`ROUNDS`] 回鳴らしたら次の所へ進む
    pub fn pump(&mut self, sfx: &mut Sfx) {
        if let Some(job) = &self.audio.loading
            && let Some(r) = job.poll()
        {
            self.audio.loading = None;
            match r {
                Ok(s) => {
                    self.audio.sounds = Some(Arc::new(s));
                    // 絵だけ流していたら、音を付けて頭から
                    if let Some(i) = self.playing.as_ref().map(|p| p.index) {
                        self.start(i, sfx);
                    }
                }
                Err(e) => {
                    log::warn!("チョークを確かめる画面の音を読めませんでした: {e:#}");
                    self.audio.off = true;
                }
            }
        }
        if self.list.is_empty() {
            return;
        }
        if self.playing.is_none() {
            self.start(self.cursor.saturating_sub(1), sfx);
        }
        let Some(pl) = &mut self.playing else {
            return;
        };
        let pos = position(pl, sfx);
        let wrapped = match (pl.last_pos, pos) {
            (Some(_), None) => true,
            (Some(a), Some(b)) => b + 0.5 < a,
            _ => false,
        };
        pl.last_pos = pos;
        if wrapped {
            pl.rounds += 1;
            if pl.rounds >= ROUNDS {
                let next = (pl.index + 1) % self.list.len();
                // 選んでいる所を鳴らしていたなら、選ぶ所も一緒に進める（「すべての所」の行ならそのまま）
                if self.cursor > 0 {
                    self.cursor = next + 1;
                    self.scroll();
                }
                self.start(next, sfx);
            }
        }
    }

    /// 閉じる（流している音を止める）
    pub fn close(&mut self, sfx: &mut Sfx) {
        if self.playing.take().is_some_and(|p| p.sounding) {
            sfx.stop_section();
        }
    }

    /// 拾ったチョーク `index` の前後を頭から鳴らす
    fn start(&mut self, index: usize, sfx: &mut Sfx) {
        let Some(p) = self.list.get(index) else {
            self.playing = None;
            return;
        };
        let (from_ms, to_ms) = self.span(p);
        let sounding = match &self.audio.sounds {
            Some(s) => {
                sfx.play_section(s.mix_choked(from_ms, to_ms, &self.choke_times()), &[]);
                true
            }
            None => {
                if self.playing.as_ref().is_some_and(|p| p.sounding) {
                    sfx.stop_section();
                }
                false
            }
        };
        self.playing = Some(Playing {
            index,
            from_ms,
            to_ms,
            rounds: 0,
            last_pos: None,
            sounding,
            clock: Instant::now(),
        });
    }

    /// 今鳴らしている所を、直したチョークで鳴らし直す
    fn restart(&mut self, sfx: &mut Sfx) {
        if let Some(i) = self.playing.as_ref().map(|p| p.index) {
            self.start(i, sfx);
        }
    }

    /// 鳴らす所（曲の時刻）。止めるシンバルの少し前の小節の頭から、止める所の少し後の小節の終わりまで
    fn span(&self, p: &PickedChoke) -> (f64, f64) {
        let t = &self.tempo;
        let lead = (t.ms_to_beat(p.from_ms) - LEAD_BEATS).max(0.0);
        let (_, off) = t.measure_of_beat(lead);
        let from = t.beat_to_ms(lead - off);
        let tail = t.ms_to_beat(p.ms.max(p.grip_ms)) + TAIL_BEATS;
        let (m, off) = t.measure_of_beat(tail - 1e-6);
        let to = t.beat_to_ms(tail - 1e-6 - off + t.measure_beats(m));
        let to = to.min(from + MAX_SPAN_MS).max((p.ms + 500.0).min(to));
        (from, to)
    }

    /// 鳴らす音で止めるチョーク（譜面にもとからあるものと、書くことにした拾ったもの）
    fn choke_times(&self) -> Vec<(f64, DrumLane)> {
        self.chart_chokes
            .iter()
            .map(|&(_, ms, lane)| (ms, lane))
            .chain(self.list.iter().filter(|p| p.on).map(|p| (p.ms, p.lane)))
            .collect()
    }

    /// 選んでいる行が見えるように一覧をずらす
    fn scroll(&mut self) {
        let rows = self.list.len() + 1;
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + ROWS_SHOWN {
            self.top = self.cursor + 1 - ROWS_SHOWN;
        }
        self.top = self.top.min(rows.saturating_sub(ROWS_SHOWN));
    }

    fn tell(&mut self, text: &str) {
        self.note = Some((text.to_owned(), Instant::now()));
    }

    /// 操作する。鳴らす効果音を返す
    pub fn input(&mut self, input: Input, sfx: &mut Sfx) -> Option<Se> {
        let rows = self.list.len() + 1;
        match input {
            Input::Up | Input::Down | Input::Row(_) => {
                let to = match input {
                    Input::Up => self.cursor.saturating_sub(1),
                    Input::Down => (self.cursor + 1).min(rows - 1),
                    Input::Row(r) => r.min(rows - 1),
                    _ => self.cursor,
                };
                if to == self.cursor {
                    return None;
                }
                self.cursor = to;
                self.scroll();
                // 拾った所を選んだら、その所から鳴らす
                if to > 0 {
                    self.start(to - 1, sfx);
                }
                Some(Se::Move)
            }
            Input::Shift(dir) => self.shift(dir, sfx),
            Input::NextGrid => {
                self.grid = self.grid.next();
                Some(Se::Change)
            }
            Input::SetGrid(g) => {
                if g == self.grid {
                    return None;
                }
                self.grid = g;
                Some(Se::Change)
            }
            Input::Toggle => self.toggle(self.cursor, sfx),
            Input::ToggleRow(r) => {
                if r < rows && r != self.cursor {
                    self.cursor = r;
                    self.scroll();
                }
                self.toggle(r, sfx)
            }
        }
    }

    /// 選んでいる行を前（-1）か後（1）へずらす。「すべての所」なら書くものをまとめて
    fn shift(&mut self, dir: i32, sfx: &mut Sfx) -> Option<Se> {
        if self.cursor == 0 {
            let mut moved = 0;
            for p in self.list.iter_mut().filter(|p| p.on) {
                if let Some(n) = shift(&self.tempo, p, self.grid, dir) {
                    *p = n;
                    moved += 1;
                }
            }
            if moved == 0 {
                self.tell(t(
                    "Nothing can move further that way.",
                    "これ以上はずらせません。",
                ));
                return Some(Se::Cancel);
            }
            self.restart(sfx);
            return Some(Se::Change);
        }
        let i = self.cursor - 1;
        let p = self.list.get(i)?;
        match shift(&self.tempo, p, self.grid, dir) {
            Some(n) => {
                self.list[i] = n;
                self.start(i, sfx);
                Some(Se::Change)
            }
            None => {
                self.tell(if dir < 0 {
                    t(
                        "It can't go before the cymbal it stops.",
                        "止めるシンバルより前にはずらせません。",
                    )
                } else {
                    t(
                        "It can't go past the next hit on that cymbal.",
                        "同じシンバルの次の音符より後にはずらせません。",
                    )
                });
                Some(Se::Cancel)
            }
        }
    }

    /// 行 `row` の書く・書かないを切り替える。「すべての所」なら、全部書くなら全部外し、でなければ全部書く
    fn toggle(&mut self, row: usize, sfx: &mut Sfx) -> Option<Se> {
        if row == 0 {
            let on = self.list.iter().any(|p| !p.on);
            for p in &mut self.list {
                p.on = on;
            }
        } else {
            let p = self.list.get_mut(row - 1)?;
            p.on = !p.on;
        }
        self.restart(sfx);
        Some(Se::Change)
    }

    /// シンバルのパッド（レーン `lane`）を時刻 `host_us`（ホスト時刻）に握った。鳴らしている所の
    /// チョークを握った所に置き直す。`offset_ms` は判定の補正（全体とこの曲）。置き直したら効果音を返す
    pub fn grip(
        &mut self,
        lane: DrumLane,
        host_us: i64,
        offset_ms: f64,
        groups: &LaneGroups,
        sfx: &mut Sfx,
    ) -> Option<Se> {
        let pl = self.playing.as_ref().filter(|p| p.sounding)?;
        let i = pl.index;
        let p = *self.list.get(i)?;
        if !groups.accepts(lane, p.lane) {
            return None;
        }
        let ms = pl.from_ms + sfx.section_ms_at(host_us)? - offset_ms;
        let Some(n) = regrip(&self.tempo, &p, self.grid, ms) else {
            self.tell(t(
                "Grip between that cymbal and its next hit.",
                "そのシンバルを叩いた所から、次の音符までのあいだで握ってください。",
            ));
            return None;
        };
        self.list[i] = n;
        if self.cursor > 0 {
            self.cursor = i + 1;
            self.scroll();
        }
        self.start(i, sfx);
        Some(Se::Decide)
    }

    /// マウスで押した所（描いた順の番号）の操作
    pub fn spot(&self, i: usize) -> Option<Input> {
        self.spots.get(i).copied()
    }

    /// マウスで押せる所を覚える
    fn add_spot(&mut self, g: &mut Gfx, rect: (f32, f32, f32, f32), input: Input) {
        g.clickable(rect, Press::Row(self.spots.len()));
        self.spots.push(input);
    }

    /// 画面の下に出すパッドの役目
    pub fn hints(&self) -> Vec<ui::Hint<'static>> {
        vec![
            (&[Pad::HT, Pad::LT], t("Select (↑↓)", "選ぶ（↑↓）")),
            (&[Pad::SD, Pad::FT], t("Move (← →)", "ずらす（← →）")),
            (&[Pad::HH], t("Grid (G)", "細かさ（G）")),
            (
                &[Pad::RD],
                t("Add / Skip (Space)", "書く／書かない（Space）"),
            ),
            (&[Pad::CY], t("×2 Write to Chart (C)", "×2 譜面に書く（C）")),
            (&[Pad::LC], t("Back (Esc)", "戻る（Esc）")),
        ]
    }

    /// 曲の時刻で、今レーンに出す所
    fn now_ms(&self, sfx: &Sfx) -> Option<(usize, f64)> {
        let pl = self.playing.as_ref()?;
        let pos = position(pl, sfx).unwrap_or(if pl.last_pos.is_some() { 1.0 } else { 0.0 });
        Some((
            pl.index,
            pl.from_ms + f64::from(pos) * (pl.to_ms - pl.from_ms),
        ))
    }

    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx, sfx: &Sfx, px_per_ms: f32) {
        self.spots.clear();
        ui::panel(c, 24.0, 16.0, 1232.0, 664.0);
        let n = self.list.len();
        let k = self.chosen();
        ui::text(
            c,
            g,
            t("Check Your Chokes", "拾ったチョークを確かめる"),
            LEFT_X,
            26.0,
            &ui::bold(26.0, ui::TEXT),
            LEFT_W,
        );
        ui::text(
            c,
            g,
            &tf!(
                "{} · {n} picked up ({k} to add)",
                "{} ・ 拾った {n} か所（書くのは {k} か所）",
                self.title
            ),
            LEFT_X,
            62.0,
            &ui::plain(13.0, ui::MUTED),
            LEFT_W,
        );
        self.draw_strip(c, g);
        self.draw_grid(c, g);
        let bottom = self.draw_rows(c, g);
        self.draw_notes(c, g, bottom + 14.0);
        self.draw_lane(c, g, sfx, px_per_ms);
        ui::legend(c, g, &self.hints());
    }

    /// 曲の頭から終わりまでの小節の帯と、拾った所の印。鳴らしている所は明るく
    fn draw_strip(&mut self, c: &Canvas, g: &mut Gfx) {
        let (x, y, w, h) = (LEFT_X, 92.0, LEFT_W, 18.0);
        ui::round_fill(c, x, y, w, h, 3.0, Color32::from_gray(44));
        let measures = self.measures.max(1) as f32;
        let at_of = |ms: f64| {
            let (m, off) = self.tempo.measure_of_beat(self.tempo.ms_to_beat(ms));
            m as f32 + (off / self.tempo.measure_beats(m)) as f32
        };
        let x_of = |m: f32| x + w * (m / measures).clamp(0.0, 1.0);
        if let Some(pl) = &self.playing {
            let (a, b) = (x_of(at_of(pl.from_ms)), x_of(at_of(pl.to_ms)));
            c.fill(a, y, (b - a).max(2.0), h, Color32::from_rgb(70, 72, 96));
        }
        let every = [1u32, 2, 5, 10, 20, 50, 100]
            .into_iter()
            .find(|&k| w / measures * k as f32 >= 40.0)
            .unwrap_or(200);
        let label = ui::plain(10.0, ui::MUTED);
        for m in (0..self.measures.max(1)).step_by(every as usize) {
            let mx = x_of(m as f32);
            if m > 0 {
                c.fill(mx, y, 1.5, h, Color32::from_rgb(20, 20, 24));
            }
            ui::text(c, g, &m.to_string(), mx + 2.0, y + h + 2.0, &label, 40.0);
        }
        let mut marks = Vec::new();
        for (i, p) in self.list.iter().enumerate() {
            let mx = x_of(p.at.measure as f32 + p.at.num as f32 / p.at.den.max(1) as f32);
            let color = if p.on {
                ui::lane_color(p.lane)
            } else {
                ui::MUTED
            };
            let (mw, mh) = (10.0, 14.0);
            ui::round_fill(
                c,
                mx - mw / 2.0,
                y + 2.0,
                mw,
                mh,
                3.0,
                Color32::from_rgb(16, 16, 24),
            );
            ui::round_frame(c, mx - mw / 2.0, y + 2.0, mw, mh, 3.0, 2.5, color);
            if self.cursor == i + 1 {
                ui::round_frame(c, mx - 9.0, y - 2.0, 18.0, 22.0, 4.0, 2.0, Color32::WHITE);
            }
            marks.push(((mx - 8.0, y - 4.0, 16.0, h + 8.0), Input::Row(i + 1)));
        }
        for (rect, input) in marks {
            self.add_spot(g, rect, input);
        }
    }

    /// 寄せる細かさの選択
    fn draw_grid(&mut self, c: &Canvas, g: &mut Gfx) {
        let y = 132.0;
        let w = ui::text(
            c,
            g,
            t("Snap To", "寄せる細かさ"),
            LEFT_X,
            y + 3.0,
            &ui::plain(14.0, ui::DIM),
            160.0,
        );
        let mut x = LEFT_X + w + 18.0;
        for grid in Grid::ALL {
            let label = grid.label();
            let style = if grid == self.grid {
                ui::bold(13.0, Color32::from_rgb(30, 18, 6))
            } else {
                ui::plain(13.0, ui::TEXT)
            };
            let cw = ui::text_width(g, label, &style) + 24.0;
            if grid == self.grid {
                ui::round_fill(c, x, y, cw, 24.0, 12.0, ui::ORANGE);
            } else {
                ui::round_frame(c, x, y, cw, 24.0, 12.0, 1.0, ui::MUTED);
            }
            ui::text(c, g, label, x + 12.0, y + 4.0, &style, cw);
            self.add_spot(g, (x, y, cw, 24.0), Input::SetGrid(grid));
            x += cw + 8.0;
        }
    }

    /// 一覧（「すべての所」の行と、拾った所の行）。描いた下の端を返す
    fn draw_rows(&mut self, c: &Canvas, g: &mut Gfx) -> f32 {
        let rows = self.list.len() + 1;
        let shown = (self.top..rows).take(ROWS_SHOWN);
        let mut y = ROWS_Y;
        let title = ui::bold(17.0, ui::TEXT);
        let faded = ui::bold(17.0, ui::MUTED);
        for row in shown {
            let selected = row == self.cursor;
            if selected {
                ui::selection(c, LEFT_X, y, LEFT_W, ROW_H - 6.0, 1.0);
            }
            let cy = y + (ROW_H - 6.0) / 2.0;
            let (on, color, name, sub, sub_color, lane) = if row == 0 {
                (
                    !self.list.is_empty() && self.list.iter().all(|p| p.on),
                    ui::DIM,
                    t("All Spots", "すべての所").to_owned(),
                    t(
                        "Move them all earlier or later (if you always grip late or early)",
                        "まとめて前へ・後へずらします（握るのがいつも遅い・早いとき）",
                    )
                    .to_owned(),
                    ui::MUTED,
                    None,
                )
            } else {
                let p = &self.list[row - 1];
                let (sub, sub_color) = detail(p);
                (
                    p.on,
                    if p.on {
                        ui::lane_color(p.lane)
                    } else {
                        ui::MUTED
                    },
                    p.label(),
                    sub,
                    sub_color,
                    Some(p.lane),
                )
            };
            // 「前へ」「後へ」は、行よりあとに描いて上に重ねる
            let rest = (LEFT_X + 50.0, y, LEFT_W - 50.0, ROW_H - 6.0);
            self.add_spot(g, rest, Input::Row(row));
            self.add_spot(g, (LEFT_X, y, 50.0, ROW_H - 6.0), Input::ToggleRow(row));
            ui::checkbox(c, LEFT_X + 14.0, cy, 20.0, on, selected);
            mark_icon(c, LEFT_X + 70.0, cy, color);
            let tx = LEFT_X + 102.0;
            let w = ui::text(
                c,
                g,
                &name,
                tx,
                y + 6.0,
                if on || row == 0 { &title } else { &faded },
                420.0,
            );
            if let Some(lane) = lane {
                ui::text(
                    c,
                    g,
                    lane_name(lane),
                    tx + w + 10.0,
                    y + 10.0,
                    &ui::plain(13.0, ui::DIM),
                    140.0,
                );
            }
            ui::text(
                c,
                g,
                &sub,
                tx,
                y + 30.0,
                &ui::plain(12.0, sub_color),
                LEFT_W - 110.0 - if selected { 170.0 } else { 0.0 },
            );
            if selected && !self.list.is_empty() {
                self.draw_shift_buttons(c, g, y + 13.0);
            }
            y += ROW_H;
        }
        // 隠れている行があれば、上下に小さく出す
        let more = ui::plain(12.0, ui::MUTED);
        if self.top > 0 {
            ui::triangle(c, LEFT_X + LEFT_W - 12.0, ROWS_Y - 8.0, 8.0, -2, ui::MUTED);
        }
        if self.top + ROWS_SHOWN < rows {
            ui::triangle(c, LEFT_X + LEFT_W - 12.0, y + 2.0, 8.0, 2, ui::MUTED);
            ui::text_right(
                c,
                g,
                &tf!("{} more", "ほか {} 行", rows - self.top - ROWS_SHOWN),
                LEFT_X + LEFT_W - 24.0,
                y - 4.0,
                &more,
                200.0,
            );
        }
        y
    }

    /// 選んでいる行の右の「前へ」「後へ」
    fn draw_shift_buttons(&mut self, c: &Canvas, g: &mut Gfx, y: f32) {
        let chip = ui::bold(13.0, Color32::BLACK);
        let label = ui::plain(14.0, ui::TEXT);
        let right = LEFT_X + LEFT_W - 14.0;
        let items = [
            (Pad::FT, t("Later", "後へ"), 1),
            (Pad::SD, t("Earlier", "前へ"), -1),
        ];
        let mut x = right;
        for (pad, what, dir) in items {
            let lw = ui::text_width(g, what, &label);
            let pw = ui::text_width(g, pad.name(), &chip) + 12.0;
            x -= lw;
            ui::text(c, g, what, x, y + 1.0, &label, lw);
            x -= pw + 4.0;
            ui::round_fill(c, x, y + 2.0, pw, 18.0, 9.0, pad.color());
            ui::text(c, g, pad.name(), x + 6.0, y + 3.0, &chip, pw);
            let area = (x - 4.0, y - 4.0, pw + lw + 12.0, 28.0);
            self.add_spot(g, area, Input::Shift(dir));
            x -= 14.0;
        }
    }

    /// 一覧の下の説明と、「ずらせません」などの知らせ
    fn draw_notes(&mut self, c: &Canvas, g: &mut Gfx, y: f32) {
        let style = ui::plain(13.0, ui::DIM);
        let lines = [
            t(
                "• The lane on the right plays around each spot with the song's sounds. The cymbal stops at the choke.",
                "・右のレーンで、拾った所の前後を順に本番と同じ音で鳴らします。止める所でシンバルが止まります。",
            ),
            t(
                "• Grip that cymbal while it plays to put the choke where you grip (snapped to the grid).",
                "・試聴中にそのシンバルを握り直すと、握った所に置き直します（細かさに寄せて）。",
            ),
            t(
                "• The faint outline is where you gripped. The clamp is where it will be written.",
                "・薄いふちは握った所、挟む三角は譜面に書く所です。",
            ),
            t(
                "• A copy of the chart is kept before writing, and you can undo right after.",
                "・書く前の譜面は写しを残し、書いた直後なら元に戻せます。",
            ),
        ];
        let mut ly = y;
        for line in lines {
            ui::text(c, g, line, LEFT_X, ly, &style, LEFT_W);
            ly += 24.0;
        }
        if let Some((text, at)) = &self.note {
            if at.elapsed() < NOTE_FOR {
                ui::text(
                    c,
                    g,
                    text,
                    LEFT_X,
                    ly + 8.0,
                    &ui::bold(14.0, ui::ORANGE),
                    LEFT_W,
                );
            } else {
                self.note = None;
            }
        }
    }

    /// 右の小さなレーンと、その上下の文字
    fn draw_lane(&self, c: &Canvas, g: &mut Gfx, sfx: &Sfx, px_per_ms: f32) {
        let (x, y, w, h) = LANE_BOX;
        c.fill(x, y, w, h, Color32::from_rgba_unmultiplied(0, 0, 0, 220));
        ui::round_frame(c, x, y, w, h, 2.0, 1.0, Color32::from_white_alpha(70));
        let head = ui::plain(13.0, ui::TEXT);
        let header = if self.list.is_empty() {
            String::new()
        } else if self.audio.loading.is_some() {
            t("Loading the song's sounds…", "曲の音を読んでいます…").to_owned()
        } else {
            let pl = self.playing.as_ref();
            let i = pl.map_or(0, |p| p.index);
            let (a, b) = pl.map_or((0, 0), |p| {
                let m = |ms: f64| self.tempo.measure_of_beat(self.tempo.ms_to_beat(ms)).0;
                (m(p.from_ms), m(p.to_ms - 1.0))
            });
            let n = self.list.len();
            let i = i + 1;
            let mut s = tf!(
                "▶ Playing {i} / {n} (bars {a}–{b}, twice each)",
                "▶ {i} / {n} を試聴中（小節 {a}〜{b}、2 回ずつ）"
            );
            if self.audio.off {
                s.push_str(t(" · no sound", "・音は出せません"));
            }
            s
        };
        ui::text(c, g, &header, x + 8.0, y + 6.0, &head, w - 16.0);
        let lane = (x + 6.0, y + 28.0, w - 12.0, h - 56.0);
        if let Some((index, now_ms)) = self.now_ms(sfx) {
            let notes = &self.notes;
            let mut chokes: Vec<MiniChoke> = self
                .chart_chokes
                .iter()
                .map(|&(from_ms, ms, lane)| MiniChoke {
                    lane,
                    from_ms,
                    ms: Some(ms),
                    grip_ms: None,
                })
                .collect();
            chokes.extend(self.list.iter().enumerate().map(|(i, p)| MiniChoke {
                lane: p.lane,
                from_ms: p.from_ms,
                ms: p.on.then_some(p.ms),
                // 握った所は、鳴らしている所のものと、寄せて動いたものだけ
                grip_ms: (i == index || (p.grip_ms - p.ms).abs() > 1.0).then_some(p.grip_ms),
            }));
            draw_mini_lanes(
                c,
                g,
                &self.looks,
                lane,
                notes,
                &self.lines,
                &chokes,
                now_ms,
                px_per_ms,
            );
        }
        ui::text(
            c,
            g,
            t(
                "Moves on when done. Pick a spot with HT / LT to play it.",
                "終わると次の所へ。HT・LT で選んだ所から鳴らします。",
            ),
            x + 8.0,
            y + h - 22.0,
            &ui::plain(12.0, ui::MUTED),
            w - 16.0,
        );
    }
}

/// 試聴している所の、今鳴っている所（頭から 0〜1。くり返しのあいだは None）
fn position(pl: &Playing, sfx: &Sfx) -> Option<f32> {
    if pl.sounding {
        return sfx.section_position();
    }
    let len = pl.to_ms - pl.from_ms;
    if len <= 0.0 {
        return None;
    }
    let t = (pl.clock.elapsed().as_secs_f64() * 1000.0) % (len + SILENT_GAP_MS);
    (t < len).then(|| (t / len) as f32)
}

/// 行の 2 段目（握った所との差と、直したか）と、その色
fn detail(p: &PickedChoke) -> (String, Color32) {
    if !p.on {
        return (t("Won't be added", "書かない").to_owned(), ui::MUTED);
    }
    let d = (p.grip_ms - p.ms).round();
    let gap = if d.abs() < 1.0 {
        t("Right where you gripped", "握った所のまま").to_owned()
    } else if d > 0.0 {
        tf!(
            "You gripped {} ms after this",
            "握ったのはここより {} ms 後",
            d.abs()
        )
    } else {
        tf!(
            "You gripped {} ms before this",
            "握ったのはここより {} ms 前",
            d.abs()
        )
    };
    match p.placed {
        Placed::Picked => (gap, ui::DIM),
        Placed::Moved => (tf!("Moved · {gap}", "ずらしました・{gap}"), ui::ORANGE),
        Placed::Regripped => (
            tf!("Gripped again · {gap}", "握り直しました・{gap}"),
            ui::ORANGE,
        ),
    }
}

/// チョークの印（線でつなぎ、両はしの三角で挟む形）を横にした小さな絵
fn mark_icon(c: &Canvas, cx: f32, cy: f32, color: Color32) {
    c.fill(cx - 14.0, cy - 1.5, 28.0, 3.0, color);
    ui::triangle(c, cx - 13.0, cy, 10.0, 1, color);
    ui::triangle(c, cx + 13.0, cy, 10.0, -1, color);
}

/// シンバルのレーンの名前
fn lane_name(lane: DrumLane) -> &'static str {
    match lane {
        DrumLane::LC => t("Left Cymbal", "左シンバル"),
        DrumLane::CY => t("Right Cymbal", "右シンバル"),
        DrumLane::RD => t("Ride", "ライド"),
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtx::NotePos;

    /// BPM 120（1 拍 500 ms、1 小節 2000 ms）。小節 1・2 の頭に右シンバル、小節 1 の 3 拍目に左シンバル
    const CHART: &str = "#BPM 120\n#00116: 01\n#00216: 01\n#0011A: 00000100\n";

    fn review(dir: &str) -> (ChokeReview, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("dtxst-choke-review-{dir}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.dtx");
        std::fs::write(&path, CHART).unwrap();
        let tempo = TempoMap::build(&dtx::parse(CHART));
        let picked = |lane, at: NotePos, from_ms, until_ms| PickedChoke {
            lane,
            at,
            ms: tempo.beat_to_ms(tempo.beat_of_pos(at)),
            beat: f64::from(at.num) / f64::from(at.den) * 4.0,
            grip_ms: tempo.beat_to_ms(tempo.beat_of_pos(at)) + 20.0,
            from_ms,
            until_ms,
            on: true,
            placed: Placed::Picked,
        };
        let list = [
            picked(DrumLane::CY, NotePos::new(1, 1, 4), 2000.0, Some(4000.0)),
            picked(DrumLane::LC, NotePos::new(1, 3, 4), 3000.0, None),
        ];
        let r = ChokeReview::open(
            &path,
            "Test",
            &list,
            Looks::default(),
            None,
            AutoMix::default(),
        )
        .unwrap();
        (r, dir)
    }

    #[test]
    fn spots_play_from_the_bar_before_the_cymbal_to_the_bar_after_the_choke() {
        let (r, dir) = review("span");
        // 右シンバル（2000 ms）の 1 拍前は小節 0 → 0 ms から。止めるのは 2500 ms、1 拍後を含む小節 1 の終わりまで
        assert_eq!(r.span(&r.list[0]), (0.0, 4000.0));
        // 左シンバル（3000 ms）の 1 拍前は小節 1 → 2000 ms から。止めるのは 3500 ms、1 拍後の 4000 ms は小節 2
        assert_eq!(r.span(&r.list[1]), (2000.0, 6000.0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rows_move_toggle_and_shift_together() {
        let (mut r, dir) = review("rows");
        let mut sfx = Sfx::silent();
        assert_eq!(r.cursor, 1);
        // 1 行目を後へ 16 分 1 つ
        assert_eq!(r.input(Input::Shift(1), &mut sfx), Some(Se::Change));
        assert_eq!(r.list[0].at, NotePos::new(1, 5, 16));
        assert_eq!(r.list[0].placed, Placed::Moved);
        // 外すと書く数が減る。「すべての所」で切り替えると全部書く
        assert_eq!(r.input(Input::Toggle, &mut sfx), Some(Se::Change));
        assert_eq!(r.chosen(), 1);
        r.input(Input::Up, &mut sfx);
        assert_eq!(r.cursor, 0);
        r.input(Input::Toggle, &mut sfx);
        assert_eq!(r.chosen(), 2);
        // 「すべての所」を 8 分で前へ: どちらも 8 分のます目 1 つ前
        r.input(Input::SetGrid(Grid::Eighth), &mut sfx);
        r.input(Input::Shift(-1), &mut sfx);
        assert_eq!(r.list[0].at, NotePos::new(1, 2, 8));
        assert_eq!(r.list[1].at, NotePos::new(1, 5, 8));
        // 止めるシンバルの上には動かせない（左シンバルは 3000 ms のシンバルのすぐ後で止まる）
        r.input(Input::Shift(-1), &mut sfx);
        r.input(Input::Shift(-1), &mut sfx);
        assert_eq!(r.list[0].at, NotePos::new(1, 1, 8));
        assert_eq!(r.list[1].at, NotePos::new(1, 5, 8));
        let _ = std::fs::remove_dir_all(dir);
    }
}
