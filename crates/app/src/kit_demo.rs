//! キットを選ぶときに、その曲の見せ場を音源（V71・V51・V31）で叩いて聞かせる。
//!
//! - 見せ場は [`crate::highlight`] で探す（選曲で流れる音が曲のどこに当たるか。見つからなければ音符の多い所）
//! - 見せ場の小節（最大 8 小節）の BGM をアプリからすき間なくくり返し流し、ドラムの音符はノートにして
//!   音源へ送る（[`crate::module_kits`] のスレッドが、くり返しの頭の時刻に合わせて送る）
//! - キットを切り替えても BGM は止めない。ドラムだけ、切り替えて鳴る音が変わるまで休み、次の小節の頭から戻る
//! - 自動で叩くレーンと、自動にした特殊な音（クラップなど）は、演奏と同じくアプリが譜面の音で鳴らす
//! - 曲の音を読めないときや、ドラムの音符が無いときは、今までの 8 ビートとタム回し（[`crate::kit_phrase`]）
//!
//! 簡易設定のキットの行に少しとどまると流し始め、行を離れるとやめる（キットは簡易設定を閉じるまでそのまま）。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use drum_module::vseries::{self, Field, Unit};
use dtx::{Chart, DrumLane, SoundKind, TempoMap};

use crate::audio::{Sound, load_sound};
use crate::chart_sound::{AutoMix, AutoVoice, ChartSounds};
use crate::highlight::{self, Bars, ChromaBuilder};
use crate::kit_phrase::{self, Event};
use crate::loading::Job;
use crate::module_kits::{Kits, Sample};
use crate::sfx::Sfx;
use crate::stretch::mix_bgm;

/// キットの行にこれだけとどまったら流し始める（行を通り過ぎただけでは流さない）
const DWELL: Duration = Duration::from_millis(500);
/// 曲の音を一度に作る長さ（見せ場を探すとき）
const CHUNK_MS: f64 = 10_000.0;
/// 選曲で流れる所でも、音源で叩く音符がこれより少なければ、音符の多い所にする
const MIN_HITS: usize = 8;
/// くり返しのつなぎ目のぷつっという音を消すフェード（秒）
const EDGE_FADE: f64 = 0.003;
/// 音の強さ（`#VOLUME` が 100 のとき 110、0 のとき 20）
const VELOCITY_BASE: f32 = 20.0;
const VELOCITY_RANGE: f32 = 90.0;
/// シンバルの音符の重み（音符の多い所を選ぶとき。盛り上がる所はシンバルが多い）
const CYMBAL_WEIGHT: f32 = 2.0;

/// 見せ場をどう決めたか
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// 選曲で流れる所
    Preview,
    /// 選曲で流れる所が見つからないので、音符の多い所
    Busiest,
}

/// 音源で叩く 1 打
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// くり返しの頭からのミリ秒
    pub at_ms: f64,
    pub lane: DrumLane,
    pub velocity: u8,
    /// スネアのリム（リムショット・クロススティック）
    pub rim: bool,
}

/// 音源で叩く楽譜（くり返し 1 回分）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Score {
    /// くり返し 1 回の長さ（ミリ秒）
    pub len_ms: f64,
    /// 時刻の順
    pub hits: Vec<Hit>,
    /// 小節の頭（くり返しの頭からのミリ秒。最初は 0）。キットを替えたあとはここからドラムを戻す
    pub bars_ms: Vec<f64>,
}

/// 用意した見せ場
pub struct Demo {
    /// くり返す BGM（見せ場の小節の頭から終わりまで）
    pub sound: Sound,
    pub score: Arc<Score>,
    pub bars: Bars,
    pub how: How,
}

/// 見せ場を用意するのに要る、演奏の設定
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// 自動で叩くレーン（アプリが譜面の音で鳴らす）
    pub auto_lanes: Vec<DrumLane>,
    /// 自動にした特殊な音の種類（アプリが譜面の音で鳴らす）
    pub auto_kinds: Vec<SoundKind>,
    pub auto_mix: AutoMix,
}

/// 譜面 `path` の見せ場を用意する（時間がかかる。別のスレッドで呼ぶ）。`preview` は選曲で流れる音のファイル
pub fn prepare(path: &Path, preview: Option<&Path>, rate: u32, opts: &Options) -> Result<Demo> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let chart = dtx::load(&bytes);
    let tempo = TempoMap::build(&chart);
    let notes = tempo.drum_notes(&chart);
    let kinds = chart.sound_kinds(&notes);
    let dir = path.parent().unwrap_or(Path::new("."));
    // 響きがクロススティックのスネアの音（音源のリムで叩く）
    let rims = crate::game::cross_stick_wavs(
        &chart,
        &crate::game::snare_sound_counts(&notes, &kinds),
        &HashMap::new(),
        None,
        dir,
    );
    // 自動で鳴らす音符はアプリが鳴らし、ほかは音源で叩く
    let (auto_notes, played): (Vec<_>, Vec<_>) = notes.into_iter().partition(|n| {
        opts.auto_lanes.contains(&n.lane)
            || kinds
                .get(&(n.wav, n.lane))
                .is_some_and(|k| opts.auto_kinds.contains(k))
    });
    if played.is_empty() {
        return Err(anyhow!("no drum notes to play on the module"));
    }
    let mut chart_sounds = ChartSounds::mixed(&chart, &tempo, opts.auto_mix);
    chart_sounds.add_auto_notes(auto_notes.iter().map(|n| (n.ms, n.wav, n.lane)));
    chart_sounds.mute_hats();
    let voices = chart_sounds.auto;
    let sounds = load_wavs(&chart, voices.iter().map(|v| v.wav), dir, rate);
    let bar_ms: Vec<f64> = (0..=tempo.measure_count())
        .map(|m| tempo.measure_start_ms(m))
        .collect();
    let in_bars = |b: Bars| {
        let (from, to) = (bar_ms[b.first], bar_ms[b.first + b.count]);
        played.iter().filter(|n| (from..to).contains(&n.ms)).count()
    };
    let found = preview.and_then(|p| match find_preview(p, &voices, &sounds, rate) {
        Ok(f) => {
            log::info!(
                "kit demo: {} の選曲の音は {:.0} ms から（一致 {:.2}、長さ {:.0} ms）",
                path.display(),
                f.at_ms,
                f.score,
                f.len_ms
            );
            (f.score >= highlight::MIN_SCORE)
                .then(|| highlight::snap(&bar_ms, f.at_ms, f.len_ms))
                .flatten()
        }
        Err(e) => {
            log::warn!("kit demo: {}: {e:#}", p.display());
            None
        }
    });
    let (bars, how) = match found.filter(|&b| in_bars(b) >= MIN_HITS) {
        Some(b) => (b, How::Preview),
        None => {
            let weights: Vec<(f64, f32)> = played
                .iter()
                .map(|n| {
                    let w = if matches!(n.lane, DrumLane::CY | DrumLane::LC) {
                        CYMBAL_WEIGHT
                    } else {
                        1.0
                    };
                    (n.ms, w)
                })
                .collect();
            let b = highlight::busiest(&bar_ms, &weights).ok_or_else(|| anyhow!("no measures"))?;
            (b, How::Busiest)
        }
    };
    let (from, to) = (bar_ms[bars.first], bar_ms[bars.first + bars.count]);
    let mut samples = mix_bgm(&voices, &sounds, rate, from, to);
    fade_edges(&mut samples, (f64::from(rate) * EDGE_FADE) as usize);
    let hits = played
        .iter()
        .filter(|n| (from..to).contains(&n.ms))
        .map(|n| Hit {
            at_ms: n.ms - from,
            lane: n.lane,
            velocity: velocity(chart.wav_volume(n.wav)),
            rim: n.lane == DrumLane::SD && rims.contains(&n.wav),
        })
        .collect();
    let score = Score {
        len_ms: to - from,
        hits,
        bars_ms: bar_ms[bars.first..bars.first + bars.count]
            .iter()
            .map(|ms| ms - from)
            .collect(),
    };
    log::info!(
        "kit demo: {} は小節 {}〜{} を流す（{how:?}、音源で叩く音符 {}）",
        path.display(),
        bars.first,
        bars.last(),
        score.hits.len()
    );
    Ok(Demo {
        sound: Sound::from_samples(samples),
        score: Arc::new(score),
        bars,
        how,
    })
}

/// `#VOLUME`（0〜100）から音の強さ
fn velocity(volume: u8) -> u8 {
    (VELOCITY_BASE + VELOCITY_RANGE * f32::from(volume.min(100)) / 100.0)
        .round()
        .clamp(1.0, 127.0) as u8
}

/// 選曲の音 `preview` が、曲の音（自動で鳴らす音 `voices`）のどこに当たるか
fn find_preview(
    preview: &Path,
    voices: &[AutoVoice],
    sounds: &HashMap<u16, Sound>,
    rate: u32,
) -> Result<highlight::Found> {
    let sound = load_sound(preview, rate)?;
    let mut p = ChromaBuilder::new(rate);
    p.push_stereo(sound.samples());
    drop(sound);
    let per_ms = f64::from(rate) / 1000.0;
    let end = voices
        .iter()
        .filter_map(|v| {
            let s = sounds.get(&v.wav)?;
            let len = v.len_ms.unwrap_or(f64::INFINITY);
            Some(v.ms + (s.frames() as f64 / per_ms).min(len))
        })
        .fold(0.0, f64::max);
    let mut s = ChromaBuilder::new(rate);
    let mut at = 0.0;
    while at < end {
        let to = (at + CHUNK_MS).min(end);
        s.push_stereo(&mix_bgm(voices, sounds, rate, at, to));
        at = to;
    }
    highlight::locate(&p.finish(), &s.finish())
        .ok_or_else(|| anyhow!("the preview is too short or silent to compare"))
}

/// 音 `ids` を読む（読めない音は飛ばす）
fn load_wavs(
    chart: &Chart,
    ids: impl Iterator<Item = u16>,
    dir: &Path,
    rate: u32,
) -> HashMap<u16, Sound> {
    let ids: HashSet<u16> = ids.collect();
    let mut out = HashMap::new();
    for id in ids {
        let Some(name) = chart.wav(id) else { continue };
        let path = dir.join(name.replace('\\', "/"));
        match load_sound(&path, rate) {
            Ok(s) => {
                out.insert(id, s);
            }
            Err(e) => log::warn!("sound {}: {e:#}", path.display()),
        }
    }
    out
}

/// ステレオの音の頭と終わりに短いフェードをかける
fn fade_edges(samples: &mut [f32], frames: usize) {
    let total = samples.len() / 2;
    let n = frames.min(total / 2);
    for i in 0..n {
        let g = i as f32 / n as f32;
        for c in 0..2 {
            samples[i * 2 + c] *= g;
            samples[(total - 1 - i) * 2 + c] *= g;
        }
    }
}

/// キットの [KitMidi] で、レーンを鳴らすノート（チャンネル 0〜15 とノート番号）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pads {
    lanes: HashMap<DrumLane, (u8, u8)>,
    /// スネアのリム
    rim: Option<(u8, u8)>,
    /// ハイハットのチャンネル（ペダルの CC を送る）
    hh: u8,
}

/// 叩く面のパッド（ほかのレーンのノートを探す順。面を先に）
const HEADS: [Unit; 13] = [
    Unit::Kick,
    Unit::SnareHead,
    Unit::Tom1Head,
    Unit::Tom2Head,
    Unit::Tom3Head,
    Unit::Tom4Head,
    Unit::Crash1Head,
    Unit::Crash2Head,
    Unit::RideHead,
    Unit::Aux1Head,
    Unit::Aux2Head,
    Unit::Aux3Head,
    Unit::Aux4Head,
];
const RIMS: [Unit; 12] = [
    Unit::SnareRim,
    Unit::Tom1Rim,
    Unit::Tom2Rim,
    Unit::Tom3Rim,
    Unit::Tom4Rim,
    Unit::Crash1Rim,
    Unit::Crash2Rim,
    Unit::RideEdge,
    Unit::RideBell,
    Unit::Aux1Rim,
    Unit::Aux2Rim,
    Unit::Aux3Rim,
];

/// レーンを鳴らすパッド（割り当てに無いときに使う順。OFF なら次）
fn lane_units(lane: DrumLane) -> &'static [Unit] {
    match lane {
        DrumLane::SD => &[Unit::SnareHead],
        DrumLane::BD | DrumLane::LBD => &[Unit::Kick],
        DrumLane::HT => &[Unit::Tom1Head],
        DrumLane::LT => &[Unit::Tom2Head],
        DrumLane::FT => &[Unit::Tom3Head, Unit::Tom4Head],
        // アプリの Roland の割り当てと同じく、左のシンバルがクラッシュ 1、右がクラッシュ 2
        DrumLane::CY => &[Unit::Crash2Head, Unit::Crash1Head],
        DrumLane::LC => &[Unit::Crash1Head, Unit::Crash2Head],
        DrumLane::RD => &[Unit::RideHead, Unit::RideEdge],
        DrumLane::HH | DrumLane::HHO | DrumLane::LP => &[],
    }
}

/// キットの [KitMidi] の塊 `midi` と、この音源の入力の割り当て `user`（レーンごとのノート番号）から、
/// レーンを鳴らすノートを決める。割り当てのノートを鳴らすパッドがキットにあればそれ（シンバルが 1 枚で
/// 右と左のシンバルを同じパッドにしている人には、そのパッドの音）、無ければレーンの決まりのパッド。
/// ハイハットは試しのフレーズと同じく、閉じた・開いた・ペダルのノートとペダルの CC で鳴らす
pub fn pads(midi: &[u8], user: &BTreeMap<DrumLane, Vec<u8>>) -> Pads {
    let note = |field: Field, unit: Unit| -> Option<(u8, u8)> {
        let n = field.read(midi).filter(|n| (0..128).contains(n))?;
        Some((kit_phrase::channel(midi, unit), n as u8))
    };
    let unit_pad = |u: Unit| note(u.note_field(), u);
    let mut lanes = HashMap::new();
    for lane in DrumLane::ALL {
        let pad = match lane {
            DrumLane::HH => note(vseries::HH_CLOSE_NOTE, Unit::HiHatHead),
            DrumLane::HHO => unit_pad(Unit::HiHatHead),
            DrumLane::LP => note(vseries::HH_PEDAL_NOTE, Unit::HiHatHead),
            _ => {
                let mine = user.get(&lane).map_or(&[][..], Vec::as_slice);
                lane_units(lane)
                    .iter()
                    .chain(&HEADS)
                    .chain(&RIMS)
                    .find_map(|&u| unit_pad(u).filter(|&(_, n)| mine.contains(&n)))
                    .or_else(|| lane_units(lane).iter().find_map(|&u| unit_pad(u)))
            }
        };
        if let Some(p) = pad {
            lanes.insert(lane, p);
        }
    }
    Pads {
        lanes,
        rim: unit_pad(Unit::SnareRim),
        hh: kit_phrase::channel(midi, Unit::HiHatHead),
    }
}

/// 楽譜 `score` を、キットのノート `pads` で送るメッセージにする（くり返しの頭からの時刻の順）
pub fn events(score: &Score, pads: &Pads) -> Vec<Event> {
    let control = |at, value| Event {
        at,
        bytes: [0xB0 | pads.hh, vseries::HH_PEDAL_CC, value],
    };
    let mut out = Vec::new();
    let mut pedal = None;
    for h in &score.hits {
        let at = Duration::from_secs_f64(h.at_ms.max(0.0) / 1000.0);
        let want = match h.lane {
            DrumLane::HHO => Some(kit_phrase::PEDAL_OPEN),
            DrumLane::HH | DrumLane::LP => Some(kit_phrase::PEDAL_CLOSED),
            _ => None,
        };
        // ペダルの位置はノートより先に
        if let Some(v) = want
            && pedal != Some(v)
        {
            out.push(control(at, v));
            pedal = Some(v);
        }
        let lane_pad = pads.lanes.get(&h.lane).copied();
        let pad = if h.rim {
            pads.rim.or(lane_pad)
        } else {
            lane_pad
        };
        if let Some((ch, note)) = pad {
            out.push(Event {
                at,
                bytes: [0x90 | ch, note, h.velocity.clamp(1, 127)],
            });
        }
    }
    out
}

/// `events` のうち `from` 以後のもの。途中から始めるときは、その前の最後のペダルの位置を頭で送る
/// （キットを替えたあと、小節の途中から戻るとき）
pub fn events_from(events: &[Event], from: Duration) -> Vec<Event> {
    let cut = events.partition_point(|e| e.at < from);
    let pedal = events[..cut]
        .iter()
        .rev()
        .find(|e| e.bytes[0] & 0xF0 == 0xB0 && e.bytes[1] == vseries::HH_PEDAL_CC)
        .map(|e| Event {
            at: from,
            bytes: e.bytes,
        });
    pedal
        .into_iter()
        .chain(events[cut..].iter().copied())
        .collect()
}

/// 途中でやめたときに送るもの（受けたハイハットのペダルの位置を最初に戻す）
pub fn reset(pads: &Pads) -> [u8; 3] {
    [0xB0 | pads.hh, kit_phrase::RESET_ALL_CONTROLLERS, 0]
}

/// 今の様子（キットの行の説明に出す）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 流していない
    Idle,
    /// 曲の音を用意している
    Loading,
    /// 見せ場を流している
    Playing { bars: Bars, how: How },
    /// 曲の音を使えないので、8 ビートとタム回しを鳴らす
    Phrase,
}

impl Status {
    /// キットの行の説明に足す 1 行（流していなければ None）。`model` はつないでいる音源の機種の名前
    pub fn line(self, model: &str) -> Option<String> {
        match self {
            Status::Idle => None,
            Status::Loading => {
                Some(i18n::t("Getting the song ready…", "曲の音を用意しています…").to_owned())
            }
            Status::Playing { bars, how } => {
                let (a, b) = (bars.first, bars.last());
                Some(match how {
                    How::Preview => i18n::tf!(
                        "Playing the preview section (measures {a}–{b}) on the {model}.",
                        "選曲で流れる所（小節 {a}〜{b}）を {model} のドラムで流しています。"
                    ),
                    How::Busiest => i18n::tf!(
                        "Preview section not found, so playing the busiest section (measures {a}–{b}).",
                        "選曲で流れる所が見つからず、音符の多い所（小節 {a}〜{b}）を流しています。"
                    ),
                })
            }
            Status::Phrase => Some(
                i18n::t(
                    "Couldn't use this song's audio, so playing a short beat with a tom fill.",
                    "曲の音を使えないので、8 ビートとタム回しを鳴らします。",
                )
                .to_owned(),
            ),
        }
    }
}

/// 見せ場の用意から、流すまでを受け持つ（画面のスレッドで使う）
#[derive(Default)]
pub struct KitDemo {
    /// 用意している（した）曲の譜面
    path: Option<PathBuf>,
    job: Option<Job<Demo>>,
    demo: Option<Arc<Demo>>,
    /// 用意できなかった
    failed: bool,
    /// キットの行に来た時刻
    arrived: Option<Instant>,
    /// 音源に鳴らすよう頼んでいる
    active: bool,
    /// 頼んでいるキット（None は切り替える前のキット）
    kit: Option<u16>,
    /// 見せ場を頼んだ（用意できる前に頼んだら、用意できてから頼み直す）
    asked_demo: bool,
    /// BGM をくり返している
    looping: bool,
    /// この音源の入力の割り当て（レーンごとのノート番号）
    user: Arc<BTreeMap<DrumLane, Vec<u8>>>,
}

impl KitDemo {
    /// 譜面 `path` の見せ場を別のスレッドで用意し始める（同じ譜面なら何もしない）
    pub fn prepare(
        &mut self,
        path: &Path,
        preview: Option<PathBuf>,
        rate: Option<u32>,
        opts: Options,
    ) {
        if self.is_for(path) {
            return;
        }
        self.path = Some(path.to_owned());
        self.job = None;
        self.demo = None;
        self.failed = false;
        let Some(rate) = rate else {
            self.failed = true;
            return;
        };
        let path = path.to_owned();
        self.job = Some(Job::spawn("kit demo", move || {
            prepare(&path, preview.as_deref(), rate, &opts)
        }));
    }

    /// 譜面 `path` の見せ場を用意している（した）
    pub fn is_for(&self, path: &Path) -> bool {
        self.path.as_deref() == Some(path)
    }

    /// BGM をくり返している（選曲の音は止める）
    pub fn playing(&self) -> bool {
        self.looping
    }

    /// 今の様子
    pub fn status(&self) -> Status {
        if !self.active {
            Status::Idle
        } else if let Some(d) = &self.demo {
            Status::Playing {
                bars: d.bars,
                how: d.how,
            }
        } else if self.failed {
            Status::Phrase
        } else {
            Status::Loading
        }
    }

    /// 毎フレーム呼ぶ。`on_row` は簡易設定でキットの行にいるか、`kit` はこの曲に決めたキット、
    /// `user` はこの音源の入力の割り当て。流し始めたら true（簡易設定を閉じたら前のキットに戻す）
    pub fn update(
        &mut self,
        sfx: &mut Sfx,
        kits: &Kits,
        on_row: bool,
        kit: Option<u16>,
        user: impl FnOnce() -> BTreeMap<DrumLane, Vec<u8>>,
    ) -> bool {
        if let Some(job) = &self.job
            && let Some(r) = job.poll()
        {
            self.job = None;
            match r {
                Ok(d) => self.demo = Some(Arc::new(d)),
                Err(e) => {
                    log::warn!("kit demo: {e:#}");
                    self.failed = true;
                }
            }
            // 用意できる前に頼んでいたら、頼み直す
            if self.active {
                self.ask(kits);
            }
        }
        if !on_row {
            self.arrived = None;
            if self.active {
                self.stop(sfx, kits);
            }
            return false;
        }
        let mut started = false;
        if !self.active && self.arrived.get_or_insert_with(Instant::now).elapsed() >= DWELL {
            self.user = Arc::new(user());
            self.start(kits, kit);
            started = true;
        }
        if self.active
            && self.asked_demo
            && !self.looping
            && let Some(d) = &self.demo
            && kits.state().settled()
        {
            sfx.play_loop(d.sound.clone());
            self.looping = true;
        }
        if self.looping {
            for at in sfx.take_loop_starts() {
                kits.demo_loop(at);
            }
        }
        started
    }

    /// キットを `kit` に替えた（簡易設定で選んだ）。流していなければ流し始める（`user` は [`KitDemo::update`] と同じ）
    pub fn change_kit(
        &mut self,
        kits: &Kits,
        kit: Option<u16>,
        user: impl FnOnce() -> BTreeMap<DrumLane, Vec<u8>>,
    ) {
        if self.active {
            self.kit = kit;
            self.ask(kits);
        } else {
            self.user = Arc::new(user());
            self.start(kits, kit);
        }
    }

    fn start(&mut self, kits: &Kits, kit: Option<u16>) {
        self.active = true;
        self.kit = kit;
        self.ask(kits);
    }

    /// 音源に、今のキットと鳴らすものを頼む
    fn ask(&mut self, kits: &Kits) {
        let sample = if let Some(d) = &self.demo {
            self.asked_demo = true;
            Sample::Demo {
                score: d.score.clone(),
                user: self.user.clone(),
            }
        } else if self.failed {
            Sample::Phrase
        } else {
            // 用意できたら頼み直す。それまではキットだけ切り替えておく
            Sample::Silent
        };
        kits.audition_with(self.kit, sample);
    }

    /// 流すのをやめる（キットは戻さない。簡易設定を閉じたときに戻す）
    pub fn stop(&mut self, sfx: &mut Sfx, kits: &Kits) {
        if self.looping {
            sfx.stop_loop();
        }
        if self.active {
            kits.stop_demo();
        }
        self.active = false;
        self.asked_demo = false;
        self.looping = false;
        self.arrived = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 工場出荷に近いキット（チャンネルは全部 GLOBAL）
    fn kit_midi() -> Vec<u8> {
        let mut midi = vec![0u8; vseries::kit_midi(1).size as usize];
        let mut set = |field: Field, note: i32| {
            let at = field.offset as usize;
            midi[at..at + 4].copy_from_slice(&field.encode(note));
        };
        for (u, n) in [
            (Unit::Kick, 36),
            (Unit::SnareHead, 38),
            (Unit::SnareRim, 40),
            (Unit::Tom1Head, 48),
            (Unit::Tom1Rim, 50),
            (Unit::Tom2Head, 45),
            (Unit::Tom2Rim, 47),
            (Unit::Tom3Head, 43),
            (Unit::Tom3Rim, 58),
            (Unit::Tom4Head, vseries::NOTE_OFF),
            (Unit::HiHatHead, 46),
            (Unit::Crash1Head, 49),
            (Unit::Crash1Rim, 55),
            (Unit::Crash2Head, 57),
            (Unit::Crash2Rim, 52),
            (Unit::RideHead, 51),
            (Unit::RideEdge, 59),
            (Unit::RideBell, 53),
        ] {
            set(u.note_field(), n);
        }
        set(vseries::HH_CLOSE_NOTE, 42);
        set(vseries::HH_PEDAL_NOTE, 44);
        for u in Unit::ALL {
            midi[u.channel_field().offset as usize] = vseries::CHANNEL_GLOBAL as u8;
        }
        midi
    }

    fn hit(at_ms: f64, lane: DrumLane) -> Hit {
        Hit {
            at_ms,
            lane,
            velocity: 100,
            rim: false,
        }
    }

    #[test]
    fn lanes_use_the_kit_notes() {
        let p = pads(&kit_midi(), &BTreeMap::new());
        let at = |l| p.lanes.get(&l).copied();
        assert_eq!(at(DrumLane::HH), Some((9, 42)));
        assert_eq!(at(DrumLane::HHO), Some((9, 46)));
        assert_eq!(at(DrumLane::LP), Some((9, 44)));
        assert_eq!(at(DrumLane::SD), Some((9, 38)));
        assert_eq!(at(DrumLane::BD), Some((9, 36)));
        assert_eq!(at(DrumLane::LBD), Some((9, 36)));
        assert_eq!(at(DrumLane::HT), Some((9, 48)));
        assert_eq!(at(DrumLane::LT), Some((9, 45)));
        assert_eq!(at(DrumLane::FT), Some((9, 43)));
        // 左のシンバルはクラッシュ 1、右はクラッシュ 2
        assert_eq!(at(DrumLane::LC), Some((9, 49)));
        assert_eq!(at(DrumLane::CY), Some((9, 57)));
        assert_eq!(at(DrumLane::RD), Some((9, 51)));
        assert_eq!(p.rim, Some((9, 40)));
    }

    #[test]
    fn the_players_mapping_picks_the_pad() {
        // シンバルが 1 枚で、右も左もクラッシュ 1（49）にしている。ライドはエッジのノートだけ
        let user = BTreeMap::from([
            (DrumLane::CY, vec![49]),
            (DrumLane::LC, vec![49]),
            (DrumLane::RD, vec![59]),
            // キットに無いノートは使えないので、決まりのパッド
            (DrumLane::SD, vec![99]),
        ]);
        let p = pads(&kit_midi(), &user);
        assert_eq!(p.lanes.get(&DrumLane::CY), Some(&(9, 49)));
        assert_eq!(p.lanes.get(&DrumLane::LC), Some(&(9, 49)));
        assert_eq!(p.lanes.get(&DrumLane::RD), Some(&(9, 59)));
        assert_eq!(p.lanes.get(&DrumLane::SD), Some(&(9, 38)));
    }

    #[test]
    fn off_pads_fall_back_or_are_left_out() {
        let mut midi = kit_midi();
        let set = |midi: &mut Vec<u8>, field: Field, note: i32| {
            let at = field.offset as usize;
            midi[at..at + 4].copy_from_slice(&field.encode(note));
        };
        // クラッシュ 2 が OFF なら右のシンバルもクラッシュ 1。タム 3 も 4 も OFF ならフロアタムは鳴らさない
        set(&mut midi, Unit::Crash2Head.note_field(), vseries::NOTE_OFF);
        set(&mut midi, Unit::Tom3Head.note_field(), vseries::NOTE_OFF);
        // タム 1 だけ 3 ch
        midi[Unit::Tom1Head.channel_field().offset as usize] = 2;
        let p = pads(&midi, &BTreeMap::new());
        assert_eq!(p.lanes.get(&DrumLane::CY), Some(&(9, 49)));
        assert_eq!(p.lanes.get(&DrumLane::FT), None);
        assert_eq!(p.lanes.get(&DrumLane::HT), Some(&(2, 48)));
    }

    #[test]
    fn events_follow_the_score_with_the_pedal() {
        let score = Score {
            len_ms: 2000.0,
            hits: vec![
                hit(0.0, DrumLane::BD),
                hit(0.0, DrumLane::HH),
                Hit {
                    rim: true,
                    velocity: 80,
                    ..hit(500.0, DrumLane::SD)
                },
                hit(500.0, DrumLane::HH),
                hit(1000.0, DrumLane::HHO),
                hit(1500.0, DrumLane::LP),
                hit(1500.0, DrumLane::FT),
            ],
            bars_ms: vec![0.0],
        };
        let mut midi = kit_midi();
        midi[Unit::HiHatHead.channel_field().offset as usize] = 0;
        let ev = events(&score, &pads(&midi, &BTreeMap::new()));
        let bytes: Vec<[u8; 3]> = ev.iter().map(|e| e.bytes).collect();
        assert_eq!(
            bytes,
            vec![
                [0x99, 36, 100],
                // 閉じたハイハットの前にペダルを閉じる（ハイハットは 1 ch）
                [0xB0, 4, 127],
                [0x90, 42, 100],
                // リムはリムのノート
                [0x99, 40, 80],
                [0x90, 42, 100],
                [0xB0, 4, 0],
                [0x90, 46, 100],
                [0xB0, 4, 127],
                [0x90, 44, 100],
                [0x99, 43, 100],
            ]
        );
        assert_eq!(ev[5].at, Duration::from_millis(1000));
        assert_eq!(reset(&pads(&midi, &BTreeMap::new())), [0xB0, 121, 0]);
    }

    #[test]
    fn resuming_midway_sends_the_last_pedal_first() {
        let score = Score {
            len_ms: 2000.0,
            hits: vec![
                hit(0.0, DrumLane::HHO),
                hit(250.0, DrumLane::SD),
                hit(1000.0, DrumLane::BD),
                hit(1500.0, DrumLane::HH),
            ],
            bars_ms: vec![0.0, 1000.0],
        };
        let ev = events(&score, &pads(&kit_midi(), &BTreeMap::new()));
        let from = events_from(&ev, Duration::from_millis(1000));
        let bytes: Vec<[u8; 3]> = from.iter().map(|e| e.bytes).collect();
        assert_eq!(
            bytes,
            vec![
                [0xB9, 4, 0],
                [0x99, 36, 100],
                [0xB9, 4, 127],
                [0x99, 42, 100]
            ]
        );
        assert_eq!(from[0].at, Duration::from_millis(1000));
        // 頭からならそのまま
        assert_eq!(events_from(&ev, Duration::ZERO), ev);
    }

    #[test]
    fn velocity_follows_the_volume() {
        assert_eq!(velocity(100), 110);
        assert_eq!(velocity(50), 65);
        assert_eq!(velocity(0), 20);
    }

    #[test]
    fn edges_fade_in_and_out() {
        let mut s = vec![1.0f32; 200];
        fade_edges(&mut s, 10);
        assert_eq!(s[0], 0.0);
        assert_eq!(s[199], 0.0);
        assert_eq!(s[100], 1.0);
        assert!(s[2] > 0.0 && s[2] < 1.0);
    }

    /// BPM 120、4/4 の 12 小節。小節 0〜7 は 4 分の BD、小節 8〜11 は 8 分の HH と 4 分の BD と CY。
    /// BGM と選曲の音は無い
    fn chart_text() -> String {
        let mut t = String::from("#BPM: 120\n#WAV01: bd.wav\n#WAV02: hh.wav\n#WAV03: cy.wav\n");
        for m in 0..12 {
            t.push_str(&format!("#{m:03}13: 01010101\n"));
            if m >= 8 {
                t.push_str(&format!("#{m:03}11: 0202020202020202\n#{m:03}16: 03\n"));
            }
        }
        t
    }

    #[test]
    fn without_a_preview_the_busiest_bars_play() {
        let dir = std::env::temp_dir().join(format!("nxt-kit-demo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chart.dtx");
        std::fs::write(&path, chart_text()).unwrap();
        let opts = Options {
            auto_lanes: vec![DrumLane::BD],
            auto_kinds: Vec::new(),
            auto_mix: AutoMix::default(),
        };
        let d = prepare(&path, None, 1000, &opts).unwrap();
        // 8 小節の窓のうち、HH と CY が多い小節 8〜11 を含むいちばん早いもの（小節 4〜11）
        assert_eq!(d.bars, Bars { first: 4, count: 8 });
        assert_eq!(d.how, How::Busiest);
        let s = &d.score;
        assert_eq!(s.len_ms, 16_000.0);
        assert_eq!(s.bars_ms.len(), 8);
        assert_eq!(s.bars_ms[1], 2000.0);
        // 自動にした BD は音源で叩かない。HH 8 × 4、CY 4
        assert!(s.hits.iter().all(|h| h.lane != DrumLane::BD));
        assert_eq!(s.hits.len(), 36);
        assert_eq!(s.hits[0].at_ms, 8000.0);
        // 音の無い BGM（読めない音は飛ばす）は 16 秒の無音
        assert_eq!(d.sound.frames(), 16_000);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn idle_until_asked() {
        let demo = KitDemo::default();
        assert_eq!(demo.status(), Status::Idle);
        assert_eq!(Status::Idle.line("V51"), None);
        assert!(Status::Loading.line("V51").is_some());
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let playing = Status::Playing {
            bars: Bars {
                first: 49,
                count: 8,
            },
            how: How::Preview,
        };
        assert_eq!(
            playing.line("V51").unwrap(),
            "選曲で流れる所（小節 49〜56）を V51 のドラムで流しています。"
        );
        assert!(!demo.playing());
    }
}
