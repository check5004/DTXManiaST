//! 音声出力。音を読み込んで出力の形式（ステレオ、出力のサンプルレート）にそろえ、
//! 決めたフレームに鳴らす。出力のコールバックごとに「このバッファが鳴るホスト時刻」を時計に渡す。

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow};
use engine::clock::AudioClock;
use engine::practice::Placement;
use symphonia::core::audio::sample::Sample as _;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;

use crate::drum_mix::{self, Part};
use crate::output::Device;
use crate::xa;

/// 出力の形式にそろえた音（ステレオで交互に並んだ f32）
#[derive(Clone)]
pub struct Sound(Arc<[f32]>);

impl Sound {
    /// ステレオで交互に並んだサンプルから作る
    pub fn from_samples(samples: Vec<f32>) -> Self {
        Self(Arc::from(samples))
    }

    pub fn samples(&self) -> &[f32] {
        &self.0
    }

    pub fn frames(&self) -> usize {
        self.0.len() / 2
    }
}

/// メトロノームとカウントのクリックの、小節の頭（1 拍目）の音量
pub const CLICK_BAR_GAIN: f32 = 1.0;
/// メトロノームとカウントのクリックの、ほかの拍の音量。頭は音の高さでも分かるので、少しだけ下げる
pub const CLICK_BEAT_GAIN: f32 = 0.8;

/// クリックの音量（`accent` なら小節の頭）
pub fn click_gain(accent: bool) -> f32 {
    if accent {
        CLICK_BAR_GAIN
    } else {
        CLICK_BEAT_GAIN
    }
}

/// クリックの山の高さ。曲の音と重なっても、全体の音量が 50 % なら 1 を超えにくい大きさ
const CLICK_PEAK: f64 = 0.9;
/// クリックの長さ（秒）。最後の [`CLICK_FADE_S`] で消す
const CLICK_LEN_S: f64 = 0.12;
const CLICK_FADE_S: f64 = 0.01;
/// クリックの音の減り方（秒）。短すぎると曲や叩いた音に埋もれる（前は 8 ms で、曲より 2〜12 dB 小さかった）
const CLICK_DECAY_S: f64 = 0.025;

/// メトロノームとカウントのクリック。`accent` なら高い音（小節の頭）。
/// 曲や叩いた音に埋もれないよう、耳によく届く 1.5〜2 kHz のサイン波を少し長めに鳴らし、
/// 倍音と立ち上がりの短い高い音で輪郭を付ける
pub fn click(rate: u32, accent: bool) -> Sound {
    let freq = if accent { 2093.0 } else { 1568.0 };
    let rate = f64::from(rate);
    let frames = (rate * CLICK_LEN_S) as usize;
    let tau = std::f64::consts::TAU;
    let wave = |t: f64| {
        let body = (tau * freq * t).sin() * (-t / CLICK_DECAY_S).exp();
        let overtone = 0.35 * (tau * 2.0 * freq * t).sin() * (-t / (CLICK_DECAY_S * 0.5)).exp();
        let tick = 0.35 * (tau * 4.0 * freq * t).sin() * (-t / 0.002).exp();
        let fade = ((CLICK_LEN_S - t) / CLICK_FADE_S).clamp(0.0, 1.0);
        (body + overtone + tick) * fade
    };
    let raw: Vec<f64> = (0..frames).map(|i| wave(i as f64 / rate)).collect();
    let peak = raw.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9);
    let samples: Vec<f32> = raw
        .iter()
        .flat_map(|v| {
            let v = (v / peak * CLICK_PEAK) as f32;
            [v, v]
        })
        .collect();
    Sound(Arc::from(samples))
}

/// 聞いてまねるのお手本に鳴らすドラムの音。基礎練習の譜面には音が無いので作る。
/// ねらいは本物らしさより、どのパッドを叩いたかが耳で分かること（バスドラ・スネア・タムの高さ・金物）
pub fn drum_voice(rate: u32, lane: dtx::DrumLane) -> Sound {
    use dtx::DrumLane as L;
    let r = f64::from(rate);
    let tau = std::f64::consts::TAU;
    // 決まった種の雑音（毎回同じ音になるように）
    let mut seed: u32 = 0x9E37_79B9 ^ u32::from(lane.channel()).wrapping_mul(0x85EB_CA6B);
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0
    };
    // 音の長さ（秒）、雑音の高域を通す周波数（Hz、0 なら通さない）
    let (len, cut) = match lane {
        L::BD | L::LBD => (0.45, 0.0),
        L::SD => (0.3, 1500.0),
        L::HH => (0.12, 7000.0),
        L::HHO => (0.7, 7000.0),
        L::LP => (0.08, 7000.0),
        L::HT | L::LT | L::FT => (0.5, 0.0),
        L::RD => (1.2, 5000.0),
        _ => (1.6, 4000.0),
    };
    let frames = (r * len) as usize;
    let dt = 1.0 / r;
    let hp = if cut > 0.0 {
        let rc = 1.0 / (tau * cut);
        rc / (rc + dt)
    } else {
        0.0
    };
    let (mut last_x, mut last_y) = (0.0, 0.0);
    let mut phase = 0.0;
    let tom = |base: f64, t: f64| base * (1.0 + 0.4 * (-t / 0.05).exp());
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f64 * dt;
        let x = noise();
        let y = hp * (last_y + x - last_x);
        (last_x, last_y) = (x, y);
        let v = match lane {
            L::BD | L::LBD => {
                phase += tau * (45.0 + 65.0 * (-t / 0.03).exp()) * dt;
                phase.sin() * (-t / 0.25).exp() * 0.9 + x * (-t / 0.003).exp() * 0.3
            }
            L::SD => {
                (tau * 185.0 * t).sin() * (-t / 0.06).exp() * 0.45
                    + (tau * 330.0 * t).sin() * (-t / 0.04).exp() * 0.2
                    + y * (-t / 0.12).exp() * 0.7
            }
            L::HH => y * (-t / 0.035).exp() * 0.5,
            L::HHO => y * (-t / 0.35).exp() * 0.4,
            L::LP => y * (-t / 0.02).exp() * 0.35,
            L::HT | L::LT | L::FT => {
                let base = match lane {
                    L::HT => 210.0,
                    L::LT => 150.0,
                    _ => 105.0,
                };
                phase += tau * tom(base, t) * dt;
                phase.sin() * (-t / 0.28).exp() * 0.8 + x * (-t / 0.01).exp() * 0.2
            }
            L::RD => {
                let bell: f64 = [470.0, 1150.0, 2350.0, 3650.0]
                    .iter()
                    .map(|f| (tau * f * t).sin())
                    .sum();
                bell * (-t / 0.9).exp() * 0.08 + y * (-t / 0.25).exp() * 0.15
            }
            _ => {
                let ring: f64 = [540.0, 800.0, 1230.0, 1710.0, 2620.0, 3930.0]
                    .iter()
                    .map(|f| (tau * f * t).sin().signum())
                    .sum();
                y * (-t / 0.9).exp() * 0.35 + ring * (-t / 0.7).exp() * 0.02
            }
        };
        // 頭のぷつっという音を消す
        let v = (v * (t / 0.001).min(1.0)) as f32;
        samples.extend([v, v]);
    }
    Sound(Arc::from(samples))
}

/// 音のファイルを読み、ステレオ・`rate` Hz にそろえる。
/// BandJAM XA（`.xa`）は名前ではなく中身の頭で見分ける（symphonia は読めない）
pub fn load_sound(path: &Path, rate: u32) -> Result<Sound> {
    let bytes = std::fs::read(path).with_context(|| format!("open {}", path.display()))?;
    let sound = if xa::is_xa(&bytes) {
        xa::decode(&bytes).map(|x| xa_sound(&x, rate))
    } else {
        let ext = path.extension().and_then(|e| e.to_str());
        decode_sound(Box::new(std::io::Cursor::new(bytes)), ext, rate)
    };
    sound.with_context(|| path.display().to_string())
}

/// 読んだ BandJAM XA の音をステレオ・`rate` Hz にそろえる
fn xa_sound(x: &xa::Xa, rate: u32) -> Sound {
    let samples: Vec<f32> = x.samples.iter().map(|&s| f32::from(s) / 32768.0).collect();
    let stereo = to_stereo(&samples, x.channels);
    Sound(Arc::from(resample_linear(&stereo, x.rate, rate)))
}

/// メモリにある音のファイル（アプリに入れたスキンの音）を読み、ステレオ・`rate` Hz にそろえる
pub fn load_sound_bytes(
    bytes: impl AsRef<[u8]> + Send + Sync + 'static,
    ext: Option<&str>,
    rate: u32,
) -> Result<Sound> {
    decode_sound(Box::new(std::io::Cursor::new(bytes)), ext, rate)
}

fn decode_sound(source: Box<dyn MediaSource>, ext: Option<&str>, rate: u32) -> Result<Sound> {
    let mss = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .context("probe")?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| anyhow!("no audio track"))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| anyhow!("not audio"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())?;
    let track_id = track.id;

    let mut src_rate = 0u32;
    let mut channels = 0usize;
    let mut interleaved: Vec<f32> = Vec::new();
    let mut chunk: Vec<f32> = Vec::new();
    while let Some(packet) = format.next_packet()? {
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                src_rate = buf.spec().rate();
                channels = buf.spec().channels().count();
                chunk.resize(buf.samples_interleaved(), f32::MID);
                buf.copy_to_slice_interleaved(&mut chunk);
                interleaved.extend_from_slice(&chunk);
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    if channels == 0 || src_rate == 0 {
        return Ok(Sound(Arc::from([])));
    }
    let stereo = to_stereo(&interleaved, channels);
    Ok(Sound(Arc::from(resample_linear(&stereo, src_rate, rate))))
}

fn to_stereo(src: &[f32], channels: usize) -> Vec<f32> {
    match channels {
        2 => src.to_vec(),
        1 => src.iter().flat_map(|&s| [s, s]).collect(),
        n => src.chunks_exact(n).flat_map(|f| [f[0], f[1]]).collect(),
    }
}

/// 線形補間のリサンプル（フェーズ 1 の仮。音質を詰めるときに差し替える）
fn resample_linear(stereo: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || stereo.len() < 4 {
        return stereo.to_vec();
    }
    let frames = stereo.len() / 2;
    let out_frames = (frames as u64 * u64::from(to) / u64::from(from)) as usize;
    let step = f64::from(from) / f64::from(to);
    let mut out = Vec::with_capacity(out_frames * 2);
    for i in 0..out_frames {
        let pos = i as f64 * step;
        let i0 = (pos as usize).min(frames - 1);
        let i1 = (i0 + 1).min(frames - 1);
        let t = (pos - i0 as f64) as f32;
        for c in 0..2 {
            out.push(stereo[i0 * 2 + c] * (1.0 - t) + stereo[i1 * 2 + c] * t);
        }
    }
    out
}

/// 切れ目にかけるフェードの長さ（秒）。プツッという音を消す
pub const FADE_SECONDS: f64 = 0.005;

/// 全体の音量の既定（%）。設定が無いときもこの大きさで鳴らす（上流の既定の 100 は大きすぎる）
pub const DEFAULT_MASTER_VOLUME: u8 = 50;

/// 全体の音量（0〜100 %、上流 `MasterVolume`）。どの出力にも、混ぜたあとにかける
static MASTER_VOLUME: AtomicU8 = AtomicU8::new(DEFAULT_MASTER_VOLUME);

/// 全体の音量を変える（100 より大きければ 100）。鳴っている音にもすぐ効く
pub fn set_master_volume(percent: u8) {
    MASTER_VOLUME.store(percent.min(100), Ordering::Relaxed);
}

/// 全体の音量の倍率（0〜1。上流と同じく % をそのまま倍率にする）
pub(crate) fn master_gain() -> f32 {
    f32::from(MASTER_VOLUME.load(Ordering::Relaxed)) / 100.0
}

/// 音の系統（音量ミキサーのつまみ 1 本ずつ）。混ぜる前に音ごとに系統の音量をかけ、混ぜたあとに全体の音量をかける
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// 曲の音。BGM、譜面の効果音、ギターとベース、自動で叩くレーン、選曲のプレビュー（上流の AutoVolume）
    Song,
    /// 叩いた音（上流の ChipVolume）
    Hits,
    /// メトロノームと、練習の数え始めのクリック
    Click,
    /// 画面の効果音（カーソル・決定・結果の声など、スキンの `Sounds`）
    Se,
}

impl Bus {
    pub const ALL: [Bus; 4] = [Bus::Song, Bus::Hits, Bus::Click, Bus::Se];

    fn index(self) -> usize {
        self as usize
    }
}

/// 系統ごとの音量（0〜100 %）。設定を読むまでは設定の既定と同じ
static BUS_VOLUME: [AtomicU8; 4] = [
    AtomicU8::new(80),
    AtomicU8::new(100),
    AtomicU8::new(100),
    AtomicU8::new(100),
];

/// 系統 `bus` の音量を変える（100 より大きければ 100）。鳴っている音にもすぐ効く
pub fn set_bus_volume(bus: Bus, percent: u8) {
    BUS_VOLUME[bus.index()].store(percent.min(100), Ordering::Relaxed);
}

/// 系統ごとの音量の倍率（0〜1、[`Bus::ALL`] の並び）
fn bus_gains() -> [f32; 4] {
    std::array::from_fn(|i| f32::from(BUS_VOLUME[i].load(Ordering::Relaxed)) / 100.0)
}

/// パートごとの音量の倍率（f32 のビット、[`Part::index`] の並び）。譜面の音にだけかける（ドラムのミキサーと、
/// パートの大きさをそろえる仕組み）
static PART_GAIN: [AtomicU32; drum_mix::PARTS] =
    [const { AtomicU32::new(0x3f80_0000) }; drum_mix::PARTS];

/// パートごとの音量の倍率を変える。鳴っている音にもすぐ効く
pub fn set_part_gains(gains: &drum_mix::Gains) {
    for (a, g) in PART_GAIN.iter().zip(gains) {
        a.store(g.max(0.0).to_bits(), Ordering::Relaxed);
    }
}

/// パートごとの音量の倍率
fn part_gains() -> drum_mix::Gains {
    std::array::from_fn(|i| f32::from_bits(PART_GAIN[i].load(Ordering::Relaxed)))
}

/// バッファの `j` フレーム目（全部で `n`）の音量。`from` から `to` へ直線で移し、最後のフレームで `to` になる
fn ramp((from, to): (f32, f32), j: u64, n: u64) -> f32 {
    if from == to {
        to
    } else {
        from + (to - from) * (j + 1) as f32 / n.max(1) as f32
    }
}

/// 混ぜた音（`channels` 個ずつ交互）に全体の音量をかけ、-1〜1 に収める。
/// 音量が変わったときは、このバッファの中で `from` から `to` へ直線で移す（プツッという音を出さない）
pub(crate) fn apply_master(data: &mut [f32], channels: usize, from: f32, to: f32) {
    let channels = channels.max(1);
    let frames = (data.len() / channels) as u64;
    for (i, frame) in data.chunks_mut(channels).enumerate() {
        let g = ramp((from, to), i as u64, frames);
        for s in frame {
            *s = (*s * g).clamp(-1.0, 1.0);
        }
    }
}

/// 同じ音を同時に鳴らせる数（上流の PolyphonicSounds の既定）。これを超えると、同じ音の一番古いものを止める
pub const MAX_OVERLAP: usize = 4;

/// 叩いてから音が鳴るまでの時刻（ホスト時刻、マイクロ秒）。FPS と遅延の表示に使う
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitTiming {
    /// 叩いた時刻（MIDI の時刻から見積もったもの）
    pub hit_us: i64,
    /// アプリに届いた時刻
    pub arrival_us: i64,
    /// 判定して、叩いた音を出力へ渡した時刻
    pub handled_us: i64,
    /// 叩いた音が鳴り始めた時刻（出力の知らせから。音を鳴らさなかったら `None`）
    pub sound_us: Option<i64>,
}

/// 出力の遅れ（ミリ秒）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputLatency {
    /// 出力へ渡した音が鳴るまで（ドライバーとデバイスの知らせ）
    pub latency_ms: f32,
    /// 1 回に渡すバッファの長さ
    pub buffer_ms: f32,
    pub rate: u32,
}

enum Command {
    /// 決めたフレームから鳴らす（曲の BGM など）
    At(Voice),
    /// できるだけ早く鳴らす（叩いた音）。`tag` で後から止められる
    Now {
        sound: Sound,
        gain: f32,
        pan: f32,
        tag: u8,
        bus: Bus,
        /// パートの音量をかける（譜面の音）
        part: Option<Part>,
        /// 同じ音の重なりを [`MAX_OVERLAP`] までにする（譜面の音）
        limit: bool,
        /// 叩いた時刻。あれば、鳴らし始めた時刻を入れて知らせ返す（FPS と遅延の表示）
        timing: Option<HitTiming>,
    },
    /// `tag` と同じビットを持つ音を短いフェードで止める（選曲のプレビューの音、メトロノーム）。
    /// 鳴らす予定でまだ鳴り始めていない音は取りやめる
    Stop(u8),
    /// `tag` と同じビットを持つ、もう鳴り始めた音だけを短いフェードで止める（ハイハット、チョーク。
    /// 先に鳴らす予定の自動の音は残す）
    StopRinging(u8),
    /// 決めたフレームで、`tag` と同じビットを持ち、そのときまでに鳴り始めた音を止める（自動で叩く左ペダルなど）
    StopAt { frame: u64, tag: u8 },
    /// このフレームより後から鳴らす予定の音と止める予定を取りやめる（練習で並べ直す周の音）
    CancelFrom(u64),
    /// 鳴っている音と、鳴らす予定の音をすべて短いフェードで止める（早送り・巻き戻し）
    StopAll,
}

/// 同じ音の重なりの数え方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Overlap {
    /// 数えない（練習の周の BGM、クリック、画面の効果音）
    Free,
    /// 鳴り始めたら、同じ音の重なりを数える
    Pending,
    /// 数えた（後から鳴る同じ音の重なりに入る）
    Counted,
}

/// 鳴らす音 1 つ。音の `skip` フレーム目から `len` フレームを、出力の `start` フレーム目から鳴らす
struct Voice {
    sound: Sound,
    start: u64,
    skip: u64,
    len: u64,
    gain: f32,
    /// 左右（-1 が左、1 が右）。ステレオの音の反対側を下げる（上流の BASS の `BASS_ATTRIB_PAN` と同じ）
    pan: f32,
    /// 途中から始めたので頭にフェードをかける
    fade_in: bool,
    /// 途中で切るので終わりにフェードをかける
    fade_out: bool,
    /// 止めるときの目印（ビットの組。0 は止めない）
    tag: u8,
    /// 音量をかける系統
    bus: Bus,
    /// 音量をかけるパート（譜面の音だけ）
    part: Option<Part>,
    /// 同じ音の重なりの数え方
    overlap: Overlap,
}

impl Voice {
    fn whole(sound: Sound, start: u64, gain: f32, bus: Bus) -> Self {
        let len = sound.frames() as u64;
        Self {
            sound,
            start,
            skip: 0,
            len,
            gain,
            pan: 0.0,
            fade_in: false,
            fade_out: false,
            tag: 0,
            bus,
            part: None,
            overlap: Overlap::Free,
        }
    }

    /// 出力の `start` フレーム目から鳴らす音。出力を始める前（マイナス）の部分は飛ばす。全部が前なら None
    fn piece(sound: Sound, start: i64, bus: Bus) -> Option<Self> {
        let mut v = Self::whole(sound, start.max(0) as u64, 1.0, bus);
        v.skip = (-start).max(0) as u64;
        v.len = v.len.checked_sub(v.skip).filter(|&n| n > 0)?;
        v.fade_in = v.skip > 0;
        Some(v)
    }

    fn end(&self) -> u64 {
        self.start + self.len
    }

    /// 出力の `at` フレーム目から `fade` フレームのフェードで止める（もっと前に終わるならそのまま）
    fn cut(&mut self, at: u64, fade: u64) {
        let len = at.saturating_sub(self.start) + fade;
        if len < self.len {
            self.len = len;
            self.fade_out = true;
        }
    }

    /// 出力の `frames_done` フレーム目から `n` フレームぶん（`data`）に足す。`fade` はフェードのフレーム数。
    /// `bus` は系統の音量（このバッファの頭と終わり。変わったときはバッファの中で直線で移す）
    fn mix(
        &self,
        data: &mut [f32],
        channels: usize,
        (frames_done, n): (u64, u64),
        fade: u64,
        bus: (f32, f32),
    ) {
        if self.start >= frames_done + n || self.end() <= frames_done {
            return;
        }
        let from = frames_done.max(self.start);
        let to = (frames_done + n).min(self.end());
        let (left, right) = pan_gains(self.pan);
        for f in from..to {
            let i = f - self.start;
            let g = self.gain
                * ramp(bus, f - frames_done, n)
                * envelope(i, self.len, fade, self.fade_in, self.fade_out);
            let src = ((self.skip + i) * 2) as usize;
            let dst = ((f - frames_done) as usize) * channels;
            data[dst] += self.sound.0[src] * g * left;
            if channels > 1 {
                data[dst + 1] += self.sound.0[src + 1] * g * right;
            }
        }
    }
}

/// 出力のコールバックの中で持つ、鳴らす音と止める予定
struct Mixer {
    voices: Vec<Voice>,
    /// 決めたフレームで止める予定（フレーム、目印）
    stops: Vec<(u64, u8)>,
    /// 同じ音の重なりを数えるときの作業用（コールバックの中で毎回確保しないように使い回す）
    ringing: Vec<usize>,
    /// 止めるときのフェードのフレーム数
    fade: u64,
}

impl Mixer {
    fn new(fade: u64) -> Self {
        Self {
            voices: Vec::with_capacity(1024),
            stops: Vec::with_capacity(256),
            ringing: Vec::with_capacity(16),
            fade,
        }
    }

    /// 命令を 1 つ受ける。`now` はこれから混ぜるバッファの頭のフレーム
    fn command(&mut self, cmd: Command, now: u64) {
        match cmd {
            Command::At(v) => self.voices.push(v),
            Command::Now {
                sound,
                gain,
                pan,
                tag,
                bus,
                part,
                limit,
                ..
            } => {
                let mut v = Voice::whole(sound, now, gain, bus);
                v.pan = pan;
                v.tag = tag;
                v.part = part;
                if limit {
                    v.overlap = Overlap::Pending;
                }
                self.voices.push(v);
            }
            Command::Stop(tag) => {
                // まだ鳴り始めていない音は捨て、鳴っている音はフェードで止める
                self.voices.retain(|v| v.tag & tag == 0 || v.start < now);
                for v in self.voices.iter_mut().filter(|v| v.tag & tag != 0) {
                    v.cut(now, self.fade);
                }
            }
            Command::StopRinging(tag) => {
                for v in self
                    .voices
                    .iter_mut()
                    .filter(|v| v.tag & tag != 0 && v.start <= now)
                {
                    v.cut(now, self.fade);
                }
            }
            Command::StopAt { frame, tag } => self.stops.push((frame, tag)),
            Command::CancelFrom(frame) => {
                self.voices.retain(|v| v.start < frame);
                self.stops.retain(|&(f, _)| f < frame);
            }
            Command::StopAll => {
                // まだ始まっていない音は捨て、鳴っている音はフェードで止める
                self.voices.retain(|v| v.start < now);
                for v in self.voices.iter_mut() {
                    v.cut(now, self.fade);
                }
                self.stops.clear();
            }
        }
    }

    /// `now` から `n` フレームのバッファを混ぜる前に、そこで来る止める予定を当て、
    /// 鳴り始める譜面の音ごとに同じ音の重なりを [`MAX_OVERLAP`] までにする
    fn prepare(&mut self, now: u64, n: u64) {
        let end = now + n;
        let mut i = 0;
        while i < self.stops.len() {
            let (frame, tag) = self.stops[i];
            if frame < end {
                self.stops.swap_remove(i);
                let at = frame.max(now);
                for v in self
                    .voices
                    .iter_mut()
                    .filter(|v| v.tag & tag != 0 && v.start < frame)
                {
                    v.cut(at, self.fade);
                }
            } else {
                i += 1;
            }
        }
        // 鳴り始める音を早いものから 1 つずつ数える
        while let Some(i) = (0..self.voices.len())
            .filter(|&i| self.voices[i].overlap == Overlap::Pending && self.voices[i].start < end)
            .min_by_key(|&i| self.voices[i].start)
        {
            let start = self.voices[i].start;
            let voices = &self.voices;
            self.ringing.clear();
            self.ringing.extend((0..voices.len()).filter(|&j| {
                let o = &voices[j];
                o.overlap == Overlap::Counted
                    && o.end() > start
                    && Arc::ptr_eq(&o.sound.0, &voices[i].sound.0)
            }));
            if self.ringing.len() >= MAX_OVERLAP {
                self.ringing.sort_by_key(|&j| voices[j].start);
                let over = self.ringing.len() - MAX_OVERLAP;
                for k in 0..=over {
                    let j = self.ringing[k];
                    self.voices[j].cut(start, self.fade);
                }
            }
            self.voices[i].overlap = Overlap::Counted;
        }
    }
}

/// バッファ全体に直線のフェードをかける（`rise` なら 0 から上げ、でなければ 0 まで下げる）
fn fade_buffer(data: &mut [f32], channels: usize, rise: bool) {
    let frames = data.len() / channels.max(1);
    if frames == 0 {
        return;
    }
    for (i, frame) in data.chunks_mut(channels.max(1)).enumerate() {
        let t = i as f32 / frames as f32;
        let g = if rise { t } else { 1.0 - t };
        for v in frame {
            *v *= g;
        }
    }
}

/// 左右 `pan`（-1〜1）のときの左と右の音量。真ん中は両方 1 で、右へ振るほど左を下げる
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    (1.0 - pan.max(0.0), 1.0 + pan.min(0.0))
}

/// 長さ `len` の音の `i` フレーム目の音量（0〜1）。切れ目に `fade` フレームの直線のフェード
pub fn envelope(i: u64, len: u64, fade: u64, fade_in: bool, fade_out: bool) -> f32 {
    if fade == 0 {
        return 1.0;
    }
    let mut g = 1.0f32;
    if fade_in && i < fade {
        g = g.min(i as f32 / fade as f32);
    }
    let left = len.saturating_sub(i + 1);
    if fade_out && left < fade {
        g = g.min(left as f32 / fade as f32);
    }
    g
}

/// 出力 1 本（[`AudioOut`] 1 つ）の、出口のコールバックの中で持つもの。
/// 出口（[`crate::output`]）は開いている出力を全部ここで混ぜる
pub(crate) struct Lane {
    id: u64,
    rx: rtrb::Consumer<Command>,
    timing_tx: rtrb::Producer<HitTiming>,
    clock: Arc<Mutex<AudioClock>>,
    flags: Arc<LaneFlags>,
    /// 前のバッファを止めていたか（止める・動かす切れ目にフェードをかける）
    was_paused: bool,
    mixer: Mixer,
    frames_done: u64,
    /// 直前のバッファの終わりの系統ごとの音量
    buses: [f32; 4],
    /// 直前のバッファの終わりのパートごとの音量の倍率（譜面の音）
    parts: drum_mix::Gains,
    fade: u64,
}

/// 出力 1 本の、画面の側とコールバックの側で分け合う印
#[derive(Debug, Default)]
struct LaneFlags {
    /// 鳴らし始めた（[`AudioOut::start`]）
    started: AtomicBool,
    /// 一時停止（出力を無音にし、フレームを進めない）
    paused: AtomicBool,
    /// 閉じた（[`AudioOut`] を捨てた）
    closed: AtomicBool,
}

/// 出力に付ける番号（閉じた出力を見分ける）
static NEXT_LANE: AtomicU64 = AtomicU64::new(1);

impl Lane {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.flags.closed.load(Ordering::Relaxed)
    }

    /// このバッファ（`channels` 個ずつ交互。頭が `play_us` に鳴る）に、この出力の音を足す。
    /// `scratch` は作業用
    pub(crate) fn render(
        &mut self,
        data: &mut [f32],
        scratch: &mut Vec<f32>,
        channels: usize,
        play_us: i64,
    ) {
        if !self.flags.started.load(Ordering::Relaxed) {
            return;
        }
        while let Ok(cmd) = self.rx.pop() {
            // 叩いた音はこのバッファの頭から鳴る
            if let Command::Now {
                timing: Some(t), ..
            } = &cmd
            {
                let _ = self.timing_tx.push(HitTiming {
                    sound_us: Some(play_us),
                    ..*t
                });
            }
            self.mixer.command(cmd, self.frames_done);
        }
        let n = (data.len() / channels) as u64;
        let pause = self.flags.paused.load(Ordering::Relaxed);
        if pause && self.was_paused {
            // 止めているあいだは無音で、フレームも曲の時刻も進めない
            if let Ok(mut c) = self.clock.try_lock() {
                c.on_hold(play_us, self.frames_done);
            }
            return;
        }
        scratch.clear();
        scratch.resize(data.len(), 0.0);
        self.mixer.prepare(self.frames_done, n);
        let to_buses = bus_gains();
        let to_parts = part_gains();
        for v in &self.mixer.voices {
            let b = v.bus.index();
            let (from, to) = v
                .part
                .map_or((1.0, 1.0), |p| (self.parts[p.index()], to_parts[p.index()]));
            v.mix(
                scratch,
                channels,
                (self.frames_done, n),
                self.fade,
                (self.buses[b] * from, to_buses[b] * to),
            );
        }
        self.buses = to_buses;
        self.parts = to_parts;
        let end = self.frames_done + n;
        self.mixer.voices.retain(|v| v.end() > end);
        if pause != self.was_paused {
            // 止める切れ目は下げきり、動かし直す切れ目は上げる
            fade_buffer(scratch, channels, !pause);
            self.was_paused = pause;
        }
        for (d, s) in data.iter_mut().zip(scratch.iter()) {
            *d += *s;
        }
        if let Ok(mut c) = self.clock.try_lock() {
            c.on_buffer(play_us, self.frames_done);
        }
        self.frames_done = end;
    }
}

/// 鳴らしている出力
pub struct AudioOut {
    device: Arc<Device>,
    id: u64,
    tx: rtrb::Producer<Command>,
    clock: Arc<Mutex<AudioClock>>,
    rate: u32,
    start_ms: f64,
    flags: Arc<LaneFlags>,
    /// 鳴らし始めた叩いた音の時刻（出力のコールバックから）
    timings: rtrb::Consumer<HitTiming>,
}

impl Drop for AudioOut {
    fn drop(&mut self) {
        // 鳴らしていた音は、コールバックから返ってきてからこちらで捨てる（大きな音を鳴らすスレッドで解放しない）
        self.flags.closed.store(true, Ordering::Relaxed);
        self.device.release(self.id);
    }
}

impl AudioOut {
    /// 出口（[`crate::output`]。設定の出し方で開く）に出力を 1 本足す。`start_ms` は 0 フレーム目が曲の何ミリ秒にあたるか。
    /// 音を読み終えてから `start` で鳴らし始める（読んでいるあいだに曲の頭が過ぎないように）
    pub fn open(start_ms: f64) -> Result<Self> {
        let device = Device::get()?;
        let rate = device.rate();
        let clock = Arc::new(Mutex::new(AudioClock::new(rate, start_ms)));
        let (tx, rx) = rtrb::RingBuffer::<Command>::new(4096);
        let (timing_tx, timings) = rtrb::RingBuffer::<HitTiming>::new(256);
        let flags = Arc::new(LaneFlags::default());
        let id = NEXT_LANE.fetch_add(1, Ordering::Relaxed);
        let fade = (f64::from(rate) * FADE_SECONDS) as u64;
        device.add(Lane {
            id,
            rx,
            timing_tx,
            clock: clock.clone(),
            flags: flags.clone(),
            was_paused: false,
            mixer: Mixer::new(fade),
            frames_done: 0,
            buses: bus_gains(),
            parts: part_gains(),
            fade,
        })?;
        Ok(Self {
            device,
            id,
            tx,
            clock,
            rate,
            start_ms,
            flags,
            timings,
        })
    }

    /// 出力の遅れ。まだ鳴らしていなければ `None`
    pub fn latency(&self) -> Option<OutputLatency> {
        self.device.latency()
    }

    /// 鳴らし始めた叩いた音の時刻を取り出す（[`AudioOut::play_hit`] で鳴らしたもの）
    pub fn take_timings(&mut self) -> impl Iterator<Item = HitTiming> + '_ {
        std::iter::from_fn(|| self.timings.pop().ok())
    }

    /// 鳴らし始める（0 フレーム目が `start_ms`）
    pub fn start(&self) -> Result<()> {
        self.flags.started.store(true, Ordering::Relaxed);
        Ok(())
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// 出口を開き直してサンプリング周波数が変わった（読み込んだ音が違う速さで鳴るので、開き直して読み直す）
    pub fn stale(&self) -> bool {
        self.device.rate() != self.rate
    }

    /// 鳴らしている機器の名前
    pub fn device_name(&self) -> String {
        self.device.name()
    }

    /// ホスト時刻 `host_us` の曲の時刻
    pub fn song_ms_at(&self, host_us: i64) -> Option<f64> {
        self.clock.lock().ok()?.song_ms_at(host_us)
    }

    /// 一時停止する（`true`）か、動かし直す（`false`）。止めているあいだは無音で、曲の時刻も進まない
    pub fn set_paused(&self, paused: bool) {
        self.flags.paused.store(paused, Ordering::Relaxed);
    }

    /// 曲の時刻を `delta_ms` だけずらす（早送り・巻き戻し）。鳴っている音と鳴らす予定の音はすべて止めるので、
    /// ずらした先で鳴らす音は呼ぶ側が渡し直す
    pub fn seek(&mut self, delta_ms: f64) {
        let _ = self.tx.push(Command::StopAll);
        self.start_ms += delta_ms;
        if let Ok(mut c) = self.clock.lock() {
            c.shift(delta_ms);
        }
    }

    /// 時刻 `ms` が出力の何フレーム目か（出力を始める前ならマイナス）
    fn frame_at(&self, ms: f64) -> f64 {
        (ms - self.start_ms) / 1000.0 * f64::from(self.rate)
    }

    /// 曲の時刻 `song_ms` に鳴らす
    pub fn play_at(&mut self, sound: &Sound, song_ms: f64, gain: f32, bus: Bus) {
        self.play_at_tagged(sound, song_ms, gain, 0, bus);
    }

    /// 曲の時刻 `song_ms` に鳴らし、止めるときの目印 `tag`（ビットの組。0 は止めない）を付ける。
    /// `stop` で、まだ鳴り始めていなければ取りやめ、鳴っていれば止める（メトロノーム）
    pub fn play_at_tagged(&mut self, sound: &Sound, song_ms: f64, gain: f32, tag: u8, bus: Bus) {
        self.play_at_with(sound, song_ms, gain, (tag, bus, None), false);
    }

    /// [`AudioOut::play_at_tagged`] と同じで、頭に短いフェードをかける（曲の途中を切り出した音を鳴らし始めるとき）
    pub fn play_at_fading_in(&mut self, sound: &Sound, song_ms: f64, gain: f32, tag: u8, bus: Bus) {
        self.play_at_with(sound, song_ms, gain, (tag, bus, None), true);
    }

    /// 曲の時刻 `song_ms` に、止めるときの目印 `tag` を付け、系統 `bus` とパート `part` の音量で鳴らす。
    /// `fade_in` なら頭に短いフェードをかける（ドラムのミキサーの試聴の BGM）
    pub fn play_at_part(
        &mut self,
        sound: &Sound,
        song_ms: f64,
        (tag, bus, part): (u8, Bus, Part),
        fade_in: bool,
    ) {
        self.play_at_with(sound, song_ms, 1.0, (tag, bus, Some(part)), fade_in);
    }

    fn play_at_with(
        &mut self,
        sound: &Sound,
        song_ms: f64,
        gain: f32,
        (tag, bus, part): (u8, Bus, Option<Part>),
        fade_in: bool,
    ) {
        let frame = self.frame_at(song_ms).max(0.0) as u64;
        let mut v = Voice::whole(sound.clone(), frame, gain, bus);
        v.tag = tag;
        v.part = part;
        v.fade_in = fade_in;
        let _ = self.tx.push(Command::At(v));
    }

    /// 音の一部を、置いたとおりに鳴らす（練習の周の BGM）。途中から始めるときと途中で切るときは短いフェードをかける
    pub fn play_placed(&mut self, sound: &Sound, p: &Placement, gain: f32, bus: Bus) {
        let rate = f64::from(self.rate);
        let mut start = self.frame_at(p.at_ms);
        let mut skip = p.skip_ms / 1000.0 * rate;
        let mut len = p.len_ms / 1000.0 * rate;
        let mut fade_in = p.cut_start;
        // 出力を始める前の部分は飛ばす
        if start < 0.0 {
            skip -= start;
            len += start;
            start = 0.0;
            fade_in = true;
        }
        let skip = skip.round() as u64;
        let len = (len.round() as u64).min((sound.frames() as u64).saturating_sub(skip));
        if len == 0 {
            return;
        }
        let _ = self.tx.push(Command::At(Voice {
            sound: sound.clone(),
            start: start.round() as u64,
            skip,
            len,
            gain,
            pan: 0.0,
            fade_in,
            fade_out: p.cut_end,
            tag: 0,
            bus,
            part: None,
            overlap: Overlap::Free,
        }));
    }

    /// 1 本の長い音を切り分けたうちの 1 つを鳴らす。`base_ms` は 1 本の音の頭の時刻、`offset` は `sound` がその何フレーム目からか。
    /// 同じ `base_ms` で呼んだ音どうしは、切れ目なくつながる
    pub fn play_piece(&mut self, sound: &Sound, base_ms: f64, offset: usize, bus: Bus) {
        let start = self.frame_at(base_ms).round() as i64 + offset as i64;
        if let Some(v) = Voice::piece(sound.clone(), start, bus) {
            let _ = self.tx.push(Command::At(v));
        }
    }

    /// 曲の時刻 `song_ms` 以後に鳴り始める予定の音を取りやめる（もう鳴り始めた音はそのまま）
    pub fn cancel_from(&mut self, song_ms: f64) {
        let frame = self.frame_at(song_ms).max(0.0).round() as u64;
        let _ = self.tx.push(Command::CancelFrom(frame));
    }

    /// 譜面の音を曲の時刻 `song_ms` に、音量 `gain` と左右 `pan` で、系統 `bus` に鳴らす。
    /// `len_ms` があれば、そこで短いフェードで切る（次の音で前の音を止めるチャンネル）。
    /// `tag`（0 は付けない）を付けると、[`stop`](Self::stop) と [`stop_at`](Self::stop_at) で止められる。
    /// パート `part` の音量もかける。同じ音の重なりは [`MAX_OVERLAP`] まで
    pub fn play_chip(
        &mut self,
        sound: &Sound,
        song_ms: f64,
        len_ms: Option<f64>,
        (gain, pan): (f32, f32),
        (bus, tag, part): (Bus, u8, Part),
    ) {
        let frame = self.frame_at(song_ms);
        let rate = f64::from(self.rate);
        let mut v = Voice::whole(sound.clone(), frame.max(0.0) as u64, gain, bus);
        v.pan = pan;
        v.tag = tag;
        v.part = Some(part);
        v.overlap = Overlap::Pending;
        // 出力を始める前の部分は飛ばす
        if frame < 0.0 {
            v.skip = (-frame).round() as u64;
            v.fade_in = true;
        }
        let mut len = (sound.frames() as u64).saturating_sub(v.skip);
        if let Some(ms) = len_ms {
            let cut = (ms / 1000.0 * rate + frame.min(0.0)).round().max(0.0) as u64;
            if cut < len {
                len = cut;
                v.fade_out = true;
            }
        }
        if len == 0 {
            return;
        }
        v.len = len;
        let _ = self.tx.push(Command::At(v));
    }

    pub fn play_now(&mut self, sound: &Sound, gain: f32, bus: Bus) {
        self.play_tagged(sound, gain, 0, bus);
    }

    /// 叩いた音をすぐ鳴らす。左右 `pan` と、止めるときの目印 `tag`（ビットの組。0 は止めない）を付け、
    /// パート `part` の音量もかける。同じ音の重なりは [`MAX_OVERLAP`] まで。鳴らし始めた時刻を `timing` に入れて、
    /// [`AudioOut::take_timings`] で知らせ返す
    pub fn play_hit(
        &mut self,
        sound: &Sound,
        (gain, pan): (f32, f32),
        (tag, part): (u8, Part),
        timing: Option<HitTiming>,
    ) {
        let _ = self.tx.push(Command::Now {
            sound: sound.clone(),
            gain,
            pan,
            tag,
            bus: Bus::Hits,
            part: Some(part),
            limit: true,
            timing,
        });
    }

    /// すぐ鳴らし、`tag`（ビットの組。1 以上）を付けておく。`stop` で止められる
    pub fn play_tagged(&mut self, sound: &Sound, gain: f32, tag: u8, bus: Bus) {
        let _ = self.tx.push(Command::Now {
            sound: sound.clone(),
            gain,
            pan: 0.0,
            tag,
            bus,
            part: None,
            limit: false,
            timing: None,
        });
    }

    /// `tag` と同じビットを持つ音を止める（鳴らす予定でまだ鳴り始めていない音は取りやめる）
    pub fn stop(&mut self, tag: u8) {
        let _ = self.tx.push(Command::Stop(tag));
    }

    /// `tag` と同じビットを持つ、もう鳴り始めた音だけを止める（鳴らす予定の先の音は残す）
    pub fn stop_ringing(&mut self, tag: u8) {
        let _ = self.tx.push(Command::StopRinging(tag));
    }

    /// 曲の時刻 `song_ms` に、`tag` と同じビットを持ち、そのときまでに鳴り始めた音を止める
    /// （同じ時刻に [`play_chip`](Self::play_chip) で鳴らす音は止めない。フレームの丸め方をそろえてある）
    pub fn stop_at(&mut self, tag: u8, song_ms: f64) {
        let frame = self.frame_at(song_ms).max(0.0) as u64;
        let _ = self.tx.push(Command::StopAt { frame, tag });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xa_files_are_read_by_their_header_whatever_the_name() {
        // 8 ビット・モノラル・24000 Hz の BandJAM XA を 1 ブロック（32 サンプル）。0x40 は 16384
        let mut bytes = b"KWD1".to_vec();
        bytes.extend(33u32.to_le_bytes());
        bytes.extend(32u32.to_le_bytes());
        bytes.extend(24_000u16.to_le_bytes());
        bytes.extend([8, 1]);
        bytes.resize(32, 0);
        bytes.push(0x00);
        bytes.extend([0x40; 32]);
        // 名前が .ogg でも中身で見分ける
        let path = std::env::temp_dir().join(format!("nxt-xa-test-{}.ogg", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let s = load_sound(&path, 48_000);
        std::fs::remove_file(&path).unwrap();
        let s = s.unwrap();
        // 2 倍のサンプルレートにそろえ、ステレオにする
        assert_eq!(s.frames(), 64);
        assert_eq!(&s.samples()[..2], &[0.5, 0.5]);
    }

    #[test]
    fn mono_becomes_stereo() {
        assert_eq!(to_stereo(&[0.1, 0.2], 1), vec![0.1, 0.1, 0.2, 0.2]);
        assert_eq!(
            to_stereo(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6], 3),
            vec![0.1, 0.2, 0.4, 0.5]
        );
    }

    #[test]
    fn fades_only_at_cut_edges() {
        // フェードなし
        assert_eq!(envelope(0, 100, 10, false, false), 1.0);
        assert_eq!(envelope(99, 100, 10, false, false), 1.0);
        // 頭のフェード: 0 から上がる
        assert_eq!(envelope(0, 100, 10, true, false), 0.0);
        assert_eq!(envelope(5, 100, 10, true, false), 0.5);
        assert_eq!(envelope(10, 100, 10, true, false), 1.0);
        // 終わりのフェード: 最後のフレームで 0
        assert_eq!(envelope(99, 100, 10, false, true), 0.0);
        assert_eq!(envelope(94, 100, 10, false, true), 0.5);
        assert_eq!(envelope(89, 100, 10, false, true), 1.0);
    }

    #[test]
    fn a_voice_plays_only_its_part() {
        // 音は 0, 1, 2, … の値のフレーム。2 フレーム目から 3 フレームを、出力の 1 フレーム目から
        let sound = Sound(Arc::from(
            (0..8)
                .flat_map(|i| [i as f32, i as f32])
                .collect::<Vec<_>>(),
        ));
        let v = Voice {
            sound,
            start: 1,
            skip: 2,
            len: 3,
            gain: 1.0,
            pan: 0.0,
            fade_in: false,
            fade_out: false,
            tag: 0,
            bus: Bus::Song,
            part: None,
            overlap: Overlap::Free,
        };
        let mut out = vec![0.0; 6 * 2];
        v.mix(&mut out, 2, (0, 6), 0, (1.0, 1.0));
        assert_eq!(out, vec![0., 0., 2., 2., 3., 3., 4., 4., 0., 0., 0., 0.]);
        // 出力のバッファの途中から（4 フレーム目〜）
        let mut out = vec![0.0; 2 * 2];
        v.mix(&mut out, 2, (3, 2), 0, (1.0, 1.0));
        assert_eq!(out, vec![4., 4., 0., 0.]);
    }

    #[test]
    fn pieces_of_one_sound_play_back_to_back() {
        // 1, 2, 3, … の値のフレームを 4 フレームずつ 3 つに切り、出力の -2 フレーム目から続けて鳴らす
        let piece = |k: usize| {
            Sound(Arc::from(
                (0..4)
                    .flat_map(|i| [(k * 4 + i + 1) as f32; 2])
                    .collect::<Vec<_>>(),
            ))
        };
        let mut out = vec![0.0; 10 * 2];
        for k in 0..3 {
            let v = Voice::piece(piece(k), -2 + k as i64 * 4, Bus::Song).unwrap();
            v.mix(&mut out, 2, (0, 10), 0, (1.0, 1.0));
        }
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        assert_eq!(left, vec![3., 4., 5., 6., 7., 8., 9., 10., 11., 12.]);
        // 全部が出力を始める前なら、鳴らすものが無い
        assert!(Voice::piece(piece(0), -4, Bus::Song).is_none());
    }

    /// `frames` フレームの無音の音
    fn silence(frames: usize) -> Sound {
        Sound(Arc::from(vec![0.0f32; frames * 2]))
    }

    fn voice(sound: &Sound, start: u64, tag: u8) -> Voice {
        let mut v = Voice::whole(sound.clone(), start, 1.0, Bus::Song);
        v.tag = tag;
        v
    }

    fn lens(m: &Mixer) -> Vec<u64> {
        m.voices.iter().map(|v| v.len).collect()
    }

    #[test]
    fn stopping_ringing_voices_keeps_the_ones_to_come() {
        let s = silence(1000);
        let mut m = Mixer::new(10);
        m.command(Command::At(voice(&s, 0, 1)), 0);
        // 先で鳴らす予定の音は止めない
        m.command(Command::At(voice(&s, 500, 1)), 0);
        m.command(Command::At(voice(&s, 0, 2)), 0);
        m.command(Command::At(voice(&s, 0, 1 | 4)), 0);
        m.command(Command::StopRinging(1), 100);
        assert_eq!(lens(&m), vec![110, 1000, 1000, 110]);
        assert!(m.voices[0].fade_out && !m.voices[1].fade_out);
    }

    #[test]
    fn stop_also_drops_the_voices_to_come() {
        let s = silence(1000);
        let mut m = Mixer::new(10);
        m.command(Command::At(voice(&s, 0, 2)), 0);
        m.command(Command::At(voice(&s, 500, 2)), 0);
        m.command(Command::At(voice(&s, 500, 1)), 0);
        m.command(Command::Stop(2), 100);
        assert_eq!(lens(&m), vec![110, 1000]);
        assert_eq!(m.voices[1].tag, 1);
    }

    #[test]
    fn a_scheduled_stop_cuts_what_started_before_it() {
        let s = silence(1000);
        let mut m = Mixer::new(10);
        m.command(Command::At(voice(&s, 0, 1)), 0);
        m.command(Command::StopAt { frame: 300, tag: 1 }, 0);
        // 止める予定の前に叩いた音も止まり、止める時刻ちょうどから後の音は止まらない
        m.command(
            Command::Now {
                sound: s.clone(),
                gain: 1.0,
                pan: 0.0,
                tag: 1,
                bus: Bus::Hits,
                part: None,
                limit: false,
                timing: None,
            },
            200,
        );
        m.command(Command::At(voice(&s, 300, 1)), 200);
        m.command(Command::At(voice(&s, 400, 1)), 200);
        m.command(Command::At(voice(&s, 0, 2)), 200);
        m.prepare(0, 256);
        assert_eq!(lens(&m), vec![1000; 5]);
        m.prepare(256, 256);
        assert_eq!(lens(&m), vec![310, 110, 1000, 1000, 1000]);
        assert!(m.stops.is_empty());
    }

    #[test]
    fn cancelling_and_seeking_drop_scheduled_stops() {
        let mut m = Mixer::new(10);
        m.command(Command::StopAt { frame: 300, tag: 1 }, 0);
        m.command(Command::StopAt { frame: 600, tag: 1 }, 0);
        m.command(Command::CancelFrom(500), 0);
        assert_eq!(m.stops, vec![(300, 1)]);
        m.command(Command::StopAll, 0);
        assert!(m.stops.is_empty());
    }

    #[test]
    fn a_fifth_overlap_of_the_same_chip_cuts_the_oldest() {
        let s = silence(1000);
        let other = silence(1000);
        let mut m = Mixer::new(10);
        for start in [0, 10, 20, 30, 40] {
            let mut v = voice(&s, start, 0);
            v.overlap = Overlap::Pending;
            m.command(Command::At(v), 0);
        }
        // 別の音と、数えない音（クリックなど）は数に入れない
        let mut v = voice(&other, 5, 0);
        v.overlap = Overlap::Pending;
        m.command(Command::At(v), 0);
        m.command(Command::At(voice(&s, 15, 0)), 0);
        m.prepare(0, 35);
        // 4 つまでは止めない（40 フレーム目の音はまだ鳴り始めていない）
        assert_eq!(lens(&m), vec![1000; 7]);
        m.prepare(35, 35);
        assert_eq!(lens(&m), vec![50, 1000, 1000, 1000, 1000, 1000, 1000]);
        assert!(m.voices.iter().all(|v| v.overlap != Overlap::Pending));
    }

    #[test]
    fn the_bus_volume_scales_each_voice_and_glides_when_it_changes() {
        let v = Voice::whole(Sound(Arc::from(vec![1.0f32; 8])), 0, 0.5, Bus::Hits);
        // 系統の音量 80 % なら、音の音量 0.5 にさらにかける
        let mut out = vec![0.0; 4 * 2];
        v.mix(&mut out, 2, (0, 4), 0, (0.8, 0.8));
        assert!(out.iter().all(|&s| (s - 0.4).abs() < 1e-6));
        // 100 % から 0 % へ変えたバッファは、4 フレームで下げきる（プツッと切らない）
        let mut out = vec![0.0; 4 * 2];
        v.mix(&mut out, 2, (0, 4), 0, (1.0, 0.0));
        assert_eq!(out, vec![0.375, 0.375, 0.25, 0.25, 0.125, 0.125, 0.0, 0.0]);
    }

    #[test]
    fn bus_volumes_are_kept_per_bus() {
        set_bus_volume(Bus::Click, 40);
        set_bus_volume(Bus::Se, 250);
        let g = bus_gains();
        assert_eq!(g[Bus::Click.index()], 0.4);
        assert_eq!(g[Bus::Se.index()], 1.0);
        set_bus_volume(Bus::Click, 100);
    }

    #[test]
    fn pausing_fades_the_edge_of_the_buffer() {
        let mut down = vec![1.0f32; 8];
        fade_buffer(&mut down, 2, false);
        assert_eq!(down, vec![1.0, 1.0, 0.75, 0.75, 0.5, 0.5, 0.25, 0.25]);
        let mut up = vec![1.0f32; 4];
        fade_buffer(&mut up, 2, true);
        assert_eq!(up, vec![0.0, 0.0, 0.5, 0.5]);
    }

    #[test]
    fn pan_lowers_the_other_side() {
        assert_eq!(pan_gains(0.0), (1.0, 1.0));
        assert_eq!(pan_gains(-0.5), (1.0, 0.5));
        assert_eq!(pan_gains(1.0), (0.0, 1.0));
        assert_eq!(pan_gains(-3.0), (1.0, 0.0));
        let v = Voice {
            pan: 0.5,
            ..Voice::whole(Sound(Arc::from(vec![1.0f32; 4])), 0, 1.0, Bus::Song)
        };
        let mut out = vec![0.0; 4];
        v.mix(&mut out, 2, (0, 2), 0, (1.0, 1.0));
        assert_eq!(out, vec![0.5, 1.0, 0.5, 1.0]);
    }

    #[test]
    fn master_volume_scales_then_clips() {
        // 50 % なら半分。混ぜて 1 を超えた所も、半分にしてから収める
        let mut out = vec![0.4, -0.4, 1.6, -3.0];
        apply_master(&mut out, 2, 0.5, 0.5);
        assert_eq!(out, vec![0.2, -0.2, 0.8, -1.0]);
        // 変わったときはバッファの中で少しずつ。最後のフレームで新しい音量になる
        let mut out = vec![1.0; 4 * 2];
        apply_master(&mut out, 2, 1.0, 0.5);
        assert_eq!(out, vec![0.875, 0.875, 0.75, 0.75, 0.625, 0.625, 0.5, 0.5]);
        // モノラルの出力でも
        let mut out = vec![1.0, 1.0];
        apply_master(&mut out, 1, 0.0, 0.0);
        assert_eq!(out, vec![0.0, 0.0]);
    }

    #[test]
    fn clicks_are_short_and_start_and_end_silent() {
        for accent in [true, false] {
            let c = click(48_000, accent);
            assert_eq!(c.frames(), 5760);
            assert_eq!(c.0[0], 0.0);
            // 終わりで切れてプツッと鳴らないよう、最後は消えている
            assert!(c.0.iter().rev().take(2).all(|s| s.abs() < 1e-3));
            let peak = c.0.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!((peak - 0.9).abs() < 1e-3, "{peak}");
        }
    }

    #[test]
    fn clicks_last_long_enough_to_be_heard_over_the_song() {
        // 曲に埋もれないよう、頭の 60 ms の平均の大きさを保つ（前の 8 ms で消える音は 0.13 で、曲に埋もれた）
        for accent in [true, false] {
            let c = click(48_000, accent);
            let head = &c.0[..2 * 2880];
            let rms = (head.iter().map(|s| s * s).sum::<f32>() / head.len() as f32).sqrt();
            assert!(rms > 0.2, "{rms}");
        }
        assert!(click_gain(true) >= click_gain(false) && click_gain(false) >= 0.8);
    }

    #[test]
    fn resample_doubles_length() {
        let src = [0.0, 0.0, 1.0, 1.0];
        let out = resample_linear(&src, 22_050, 44_100);
        assert_eq!(out.len(), 8);
        assert_eq!(&out[..4], &[0.0, 0.0, 0.5, 0.5]);
    }
}
