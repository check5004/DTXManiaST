//! 音の出口（出力の機器）。アプリ全体で 1 つだけ開き、画面の効果音と演奏の音など
//! いくつもの [`crate::audio::AudioOut`] をここで混ぜて鳴らす。
//!
//! 出し方は 2 つ。標準は OS の共有の出口（Windows は WASAPI の共有モード）で、ほかのアプリの音と一緒に鳴る。
//! 低遅延は Windows だけで、WASAPI の排他モードで出口を独り占めし、OS が混ぜる手間と待ちを飛ばす。
//! 低遅延で開けなければ、理由を残して標準で開く。

use std::sync::atomic::{AtomicI64, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::audio::{Lane, OutputLatency, apply_master, master_gain};
use crate::time::{duration_us, host_us};

/// 音の出し方（並びは設定の選択肢と同じ）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputMode {
    /// ほかのアプリと一緒に鳴らす（共有）
    #[default]
    Standard,
    /// 出口を独り占めして遅れを短くする（Windows の WASAPI 排他モード）
    LowLatency,
}

impl OutputMode {
    pub const ALL: [Self; 2] = [Self::Standard, Self::LowLatency];
}

/// 低遅延にできなかった理由
#[derive(Debug, Clone, PartialEq, Eq)]
// OS によって使わない理由がある（Windows では NoSupport、ほかの OS ではそれ以外）
#[allow(dead_code)]
pub enum Fallback {
    /// ほかのアプリがこの機器を独り占めしている
    Busy,
    /// Windows のサウンドの設定で、アプリの独り占めが許可されていない
    NotAllowed,
    /// 機器が、このアプリの出せる形式を独り占めでは受け付けない
    Unsupported,
    /// この OS では使えない
    NoSupport,
    /// そのほか（ログ向けの文）
    Failed(String),
}

/// いま開いている出口のようす（設定の画面と、FPS と遅延の表示に出す）
#[derive(Debug, Clone, PartialEq)]
pub struct OutputState {
    /// 機器の名前
    pub device: String,
    /// 実際に使っている出し方
    pub mode: OutputMode,
    /// 設定で選んでいる出し方
    pub wanted: OutputMode,
    /// 低遅延を選んだのに標準で開いたときの理由
    pub fallback: Option<Fallback>,
    /// サンプリング周波数とビット数など（`48000 Hz・24 bit`）
    pub format: String,
    /// 出力の遅れ。まだ鳴らしていなければ `None`
    pub latency: Option<OutputLatency>,
}

/// 設定で選んでいる出し方（[`OutputMode`] の並び）と、低遅延のバッファの長さ（ミリ秒、0 は自動）。
/// 次に出口を開くときに使う
static WANT_MODE: AtomicU8 = AtomicU8::new(0);
static WANT_BUFFER_MS: AtomicU32 = AtomicU32::new(0);

/// 開いている出口（どの [`crate::audio::AudioOut`] も使っていなければ閉じる）
static OPEN: Mutex<Weak<Device>> = Mutex::new(Weak::new());

/// 低遅延の自動のバッファの、いちばん短い長さ（100 ナノ秒。機器がもっと短くできても、音が途切れないようにここで止める）
#[cfg_attr(not(windows), allow(dead_code))]
const AUTO_MIN_PERIOD_HNS: i64 = 30_000;

/// 出し方を決める。いま開いている出口と違えば `true`（開き直すと効く）
pub fn set_output(mode: OutputMode, buffer_ms: u32) -> bool {
    WANT_MODE.store(mode as u8, Ordering::Relaxed);
    WANT_BUFFER_MS.store(buffer_ms, Ordering::Relaxed);
    let open = OPEN.lock().ok().and_then(|w| w.upgrade());
    open.is_some_and(|d| d.wanted != (mode, buffer_ms))
}

fn wanted() -> (OutputMode, u32) {
    let mode = OutputMode::ALL
        .get(usize::from(WANT_MODE.load(Ordering::Relaxed)))
        .copied()
        .unwrap_or_default();
    (mode, WANT_BUFFER_MS.load(Ordering::Relaxed))
}

/// いま開いている出口のようす（開いていなければ `None`）
pub fn output_state() -> Option<OutputState> {
    let d = OPEN.lock().ok()?.upgrade()?;
    Some(OutputState {
        device: d.name.clone(),
        mode: d.mode,
        wanted: d.wanted.0,
        fallback: d.fallback.clone(),
        format: d.format.clone(),
        latency: d.latency(),
    })
}

/// 出力の遅れ（出力のコールバックが書き、画面が読む）
#[derive(Debug, Default)]
pub(crate) struct OutStats {
    /// 直近のコールバックで、書いた音が鳴るまで（マイクロ秒）
    latency_us: AtomicI64,
    /// 直近のバッファのフレーム数（まだ鳴らしていなければ 0）
    buffer_frames: AtomicU32,
}

impl OutStats {
    fn record(&self, latency_us: i64, frames: usize) {
        self.latency_us.store(latency_us, Ordering::Relaxed);
        self.buffer_frames.store(frames as u32, Ordering::Relaxed);
    }
}

/// 出口のコールバックの中で持つもの。開いている出力（[`Lane`]）を全部混ぜる
struct Hub {
    lanes: Vec<Lane>,
    /// 新しく開いた出力
    incoming: rtrb::Consumer<Lane>,
    /// 閉じた出力を、コールバックの外で捨てるために返す（大きな音をここで解放しないように）
    trash: rtrb::Producer<Lane>,
    scratch: Vec<f32>,
    /// 直前のバッファの終わりの全体の音量
    master: f32,
    stats: Arc<OutStats>,
}

impl Hub {
    /// `data`（`channels` 個ずつ交互）を埋める。`play_us` はこのバッファの頭が鳴るホスト時刻
    fn render(&mut self, data: &mut [f32], channels: usize, play_us: i64, latency_us: i64) {
        let channels = channels.max(1);
        self.stats.record(latency_us, data.len() / channels);
        while let Ok(lane) = self.incoming.pop() {
            self.lanes.push(lane);
        }
        let mut i = 0;
        while i < self.lanes.len() {
            if self.lanes[i].is_closed() {
                let lane = self.lanes.swap_remove(i);
                // 返せなければここで捨てる（ふつうは起きない）
                let _ = self.trash.push(lane);
            } else {
                i += 1;
            }
        }
        data.fill(0.0);
        for lane in &mut self.lanes {
            lane.render(data, &mut self.scratch, channels, play_us);
        }
        let to = master_gain();
        apply_master(data, channels, self.master, to);
        self.master = to;
    }
}

/// 鳴らしている出口の仕組み
enum Backend {
    Shared(#[allow(dead_code)] cpal::Stream),
    #[cfg(windows)]
    Exclusive(#[allow(dead_code)] exclusive::Stream),
}

/// 開いている出口
pub(crate) struct Device {
    _backend: Backend,
    lanes: Mutex<rtrb::Producer<Lane>>,
    trash: Mutex<rtrb::Consumer<Lane>>,
    pub rate: u32,
    pub name: String,
    mode: OutputMode,
    /// 開いたときに選んでいた出し方とバッファの長さ
    wanted: (OutputMode, u32),
    fallback: Option<Fallback>,
    format: String,
    stats: Arc<OutStats>,
}

/// 出口のコールバックとやりとりする口（開くたびに作る）
struct Wires {
    hub: Hub,
    lanes: rtrb::Producer<Lane>,
    trash: rtrb::Consumer<Lane>,
    stats: Arc<OutStats>,
}

fn wires() -> Wires {
    let (lanes, incoming) = rtrb::RingBuffer::<Lane>::new(16);
    let (trash_tx, trash) = rtrb::RingBuffer::<Lane>::new(16);
    let stats = Arc::new(OutStats::default());
    Wires {
        hub: Hub {
            lanes: Vec::with_capacity(16),
            incoming,
            trash: trash_tx,
            scratch: Vec::with_capacity(1 << 15),
            master: master_gain(),
            stats: stats.clone(),
        },
        lanes,
        trash,
        stats,
    }
}

/// 開いたときに分かったこと
struct Opened {
    backend: Backend,
    rate: u32,
    channels: usize,
    name: String,
    format: String,
}

impl Device {
    /// 開いている出口を使うか、無ければ設定の出し方で開く
    pub(crate) fn get() -> Result<Arc<Device>> {
        let mut open = OPEN.lock().map_err(|_| anyhow!("audio device lock"))?;
        if let Some(d) = open.upgrade() {
            return Ok(d);
        }
        let d = Arc::new(Self::open(wanted())?);
        *open = Arc::downgrade(&d);
        Ok(d)
    }

    fn open(wanted: (OutputMode, u32)) -> Result<Device> {
        let mut fallback = None;
        let mode;
        let w;
        let opened;
        if wanted.0 == OutputMode::LowLatency {
            let x = wires();
            match open_exclusive(x.hub, wanted.1) {
                Ok(o) => {
                    mode = OutputMode::LowLatency;
                    w = (x.lanes, x.trash, x.stats);
                    opened = o;
                }
                Err(f) => {
                    log::warn!(
                        "audio: low latency output is not available ({f:?}); using standard"
                    );
                    fallback = Some(f);
                    let x = wires();
                    mode = OutputMode::Standard;
                    w = (x.lanes, x.trash, x.stats);
                    opened = open_shared(x.hub)?;
                }
            }
        } else {
            let x = wires();
            mode = OutputMode::Standard;
            w = (x.lanes, x.trash, x.stats);
            opened = open_shared(x.hub)?;
        }
        log::info!(
            "audio: {} ({:?}), {}, {} ch",
            opened.name,
            mode,
            opened.format,
            opened.channels
        );
        let (lanes, trash, stats) = w;
        Ok(Device {
            _backend: opened.backend,
            lanes: Mutex::new(lanes),
            trash: Mutex::new(trash),
            rate: opened.rate,
            name: opened.name,
            mode,
            wanted,
            fallback,
            format: opened.format,
            stats,
        })
    }

    /// 出力を 1 本足す
    pub(crate) fn add(&self, lane: Lane) -> Result<()> {
        self.lanes
            .lock()
            .map_err(|_| anyhow!("audio lanes lock"))?
            .push(lane)
            .map_err(|_| anyhow!("too many audio outputs"))
    }

    /// 閉じた出力を捨てる（コールバックが返したもの）。`id` が返ってきたら `true`
    pub(crate) fn sweep(&self, id: u64) -> bool {
        let Ok(mut trash) = self.trash.lock() else {
            return false;
        };
        let mut found = false;
        while let Ok(lane) = trash.pop() {
            found |= lane.id() == id;
        }
        found
    }

    /// 閉じた出力 `id` がコールバックから返るのを少し待って捨てる（止まった出口なら待ちきらずにやめる）
    pub(crate) fn release(&self, id: u64) {
        let until = Instant::now() + Duration::from_millis(200);
        while !self.sweep(id) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// 出力の遅れ。まだ鳴らしていなければ `None`
    pub(crate) fn latency(&self) -> Option<OutputLatency> {
        let us = self.stats.latency_us.load(Ordering::Relaxed);
        let frames = self.stats.buffer_frames.load(Ordering::Relaxed);
        (frames > 0).then(|| OutputLatency {
            latency_ms: us as f32 / 1000.0,
            buffer_ms: frames as f32 * 1000.0 / self.rate as f32,
            rate: self.rate,
        })
    }
}

/// 標準の出口（cpal。Windows は WASAPI の共有モード）を開いて鳴らし始める
fn open_shared(mut hub: Hub) -> Result<Opened> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| anyhow!("no audio output device"))?;
    let name = device
        .description()
        .map(|d| d.to_string())
        .unwrap_or_else(|_| "unknown".into());
    let supported = device.default_output_config()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        log::warn!(
            "output format is {:?}; asking for f32",
            supported.sample_format()
        );
    }
    let config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate;
    let channels = usize::from(config.channels);
    let stream = device.build_output_stream(
        config,
        move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let ts = info.timestamp();
            let latency_us = duration_us(ts.playback.duration_since(ts.callback));
            hub.render(data, channels, host_us() + latency_us, latency_us);
        },
        |err| log::warn!("audio stream: {err}"),
        None,
    )?;
    stream.play()?;
    Ok(Opened {
        backend: Backend::Shared(stream),
        rate,
        channels,
        name,
        format: format!("{rate} Hz"),
    })
}

#[cfg(not(windows))]
fn open_exclusive(_hub: Hub, _buffer_ms: u32) -> std::result::Result<Opened, Fallback> {
    Err(Fallback::NoSupport)
}

#[cfg(windows)]
fn open_exclusive(hub: Hub, buffer_ms: u32) -> std::result::Result<Opened, Fallback> {
    let (stream, info) = exclusive::open(hub, buffer_ms)?;
    Ok(Opened {
        backend: Backend::Exclusive(stream),
        rate: info.rate,
        channels: info.channels,
        name: info.name,
        format: info.format,
    })
}

/// 低遅延の出口（WASAPI の排他モード、イベントで動かす）
#[cfg(windows)]
mod exclusive {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use std::time::Duration;

    use wasapi::{
        AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat,
    };
    use windows::Win32::Media::Audio::{
        AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_IN_USE,
        AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_E_UNSUPPORTED_FORMAT,
    };

    use super::{AUTO_MIN_PERIOD_HNS, Fallback, Hub};
    use crate::time::host_us;

    /// 鳴らしているスレッド。捨てると止める
    pub struct Stream {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    pub struct Info {
        pub name: String,
        pub rate: u32,
        pub channels: usize,
        pub format: String,
    }

    /// 出力の形式（f32 で混ぜた音をこの形に直して渡す）
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Sample {
        F32,
        I32,
        I24,
        I16,
    }

    impl Sample {
        fn bytes(self) -> usize {
            match self {
                Self::F32 | Self::I32 => 4,
                Self::I24 => 3,
                Self::I16 => 2,
            }
        }

        fn write(self, src: &[f32], dst: &mut Vec<u8>) {
            dst.clear();
            for &s in src {
                let s = s.clamp(-1.0, 1.0);
                match self {
                    Self::F32 => dst.extend_from_slice(&s.to_le_bytes()),
                    Self::I32 => dst.extend_from_slice(
                        &((f64::from(s) * 2_147_483_647.0) as i32).to_le_bytes(),
                    ),
                    Self::I24 => {
                        dst.extend_from_slice(&((s * 8_388_607.0) as i32).to_le_bytes()[..3])
                    }
                    Self::I16 => dst.extend_from_slice(&((s * 32_767.0) as i16).to_le_bytes()),
                }
            }
        }
    }

    /// 試す形式（ビット数の箱、中身のビット数、種類、出す形）。上から順に
    const CANDIDATES: [(usize, usize, SampleType, Sample); 5] = [
        (32, 32, SampleType::Float, Sample::F32),
        (32, 24, SampleType::Int, Sample::I32),
        (32, 32, SampleType::Int, Sample::I32),
        (24, 24, SampleType::Int, Sample::I24),
        (16, 16, SampleType::Int, Sample::I16),
    ];

    fn fallback(e: &WasapiError) -> Fallback {
        match e {
            WasapiError::UnsupportedFormat => Fallback::Unsupported,
            WasapiError::Windows(w) if w.code() == AUDCLNT_E_DEVICE_IN_USE => Fallback::Busy,
            WasapiError::Windows(w) if w.code() == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED => {
                Fallback::NotAllowed
            }
            WasapiError::Windows(w) if w.code() == AUDCLNT_E_UNSUPPORTED_FORMAT => {
                Fallback::Unsupported
            }
            e => Fallback::Failed(e.to_string()),
        }
    }

    /// 開いて鳴らし始める。開けなければ理由を返す
    pub fn open(hub: Hub, buffer_ms: u32) -> Result<(Stream, Info), Fallback> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("audio-exclusive".into())
            .spawn(move || run(hub, buffer_ms, &thread_stop, &tx))
            .map_err(|e| Fallback::Failed(e.to_string()))?;
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(info)) => Ok((
                Stream {
                    stop,
                    thread: Some(thread),
                },
                info,
            )),
            Ok(Err(f)) => {
                let _ = thread.join();
                Err(f)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                Err(Fallback::Failed("timed out opening the device".into()))
            }
        }
    }

    /// 開いた出口
    struct Opened {
        client: AudioClient,
        sample: Sample,
        rate: u32,
        channels: usize,
        frames: usize,
        name: String,
        format: String,
    }

    fn open_client(buffer_ms: u32) -> Result<Opened, WasapiError> {
        let device = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
        let name = device.get_friendlyname()?;
        let mut client = device.get_iaudioclient()?;
        let mix = client.get_mixformat()?;
        let mix_rate = mix.get_samplespersec() as usize;
        let mut rates = vec![mix_rate];
        rates.extend([48_000, 44_100].into_iter().filter(|&r| r != mix_rate));
        let mut chans = vec![2];
        let mix_ch = usize::from(mix.get_nchannels());
        if mix_ch != 2 {
            chans.push(mix_ch);
        }
        let mut chosen = None;
        'find: for &rate in &rates {
            for &ch in &chans {
                for (store, valid, kind, sample) in CANDIDATES {
                    let want = WaveFormat::new(store, valid, kind, rate, ch, None);
                    if let Ok(f) = client.is_supported_exclusive_with_quirks(&want) {
                        chosen = Some((f, sample, rate, ch, valid));
                        break 'find;
                    }
                }
            }
        }
        let (fmt, sample, rate, channels, bits) = chosen.ok_or(WasapiError::UnsupportedFormat)?;
        let (_, min_period) = client.get_device_period()?;
        let want = if buffer_ms == 0 {
            min_period.max(AUTO_MIN_PERIOD_HNS)
        } else {
            min_period.max(i64::from(buffer_ms) * 10_000)
        };
        let period = client.calculate_aligned_period_near(want, Some(128), &fmt)?;
        let mode = StreamMode::EventsExclusive { period_hns: period };
        if let Err(e) = client.initialize_client(&fmt, Direction::Render, mode, None) {
            // 機器が求める長さに合わせて開き直す（Microsoft の手順どおり）
            let WasapiError::Windows(w) = &e else {
                return Err(e);
            };
            if w.code() != AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                return Err(e);
            }
            let frames = client.get_buffer_size()?;
            let period = wasapi::calculate_period_100ns(i64::from(frames), rate as i64);
            client = device.get_iaudioclient()?;
            let mode = StreamMode::EventsExclusive { period_hns: period };
            client.initialize_client(&fmt, Direction::Render, mode, None)?;
        }
        let frames = client.get_buffer_size()? as usize;
        Ok(Opened {
            client,
            sample,
            rate: rate as u32,
            channels,
            frames,
            name,
            format: format!("{rate} Hz・{bits} bit"),
        })
    }

    fn run(
        mut hub: Hub,
        buffer_ms: u32,
        stop: &AtomicBool,
        tx: &mpsc::Sender<Result<Info, Fallback>>,
    ) {
        let _ = wasapi::initialize_mta();
        let o = match open_client(buffer_ms) {
            Ok(o) => o,
            Err(e) => {
                let _ = tx.send(Err(fallback(&e)));
                return;
            }
        };
        let setup = || -> Result<_, WasapiError> {
            let event = o.client.set_get_eventhandle()?;
            let render = o.client.get_audiorenderclient()?;
            let clock = o.client.get_audioclock()?;
            let freq = clock.get_frequency()?.max(1);
            Ok((event, render, clock, freq))
        };
        let (event, render, clock, freq) = match setup() {
            Ok(x) => x,
            Err(e) => {
                let _ = tx.send(Err(fallback(&e)));
                return;
            }
        };
        let (rate, channels, frames) = (o.rate, o.channels, o.frames);
        // 鳴らすスレッドは音のための優先度にする（Windows の MMCSS の Pro Audio）
        let _priority =
            audio_thread_priority::promote_current_thread_to_real_time(frames as u32, rate).ok();
        let mut mix = vec![0.0f32; frames * channels];
        let mut bytes = Vec::with_capacity(frames * channels * o.sample.bytes());
        // 鳴らし始める前に 1 回ぶんの無音を入れておく（排他モードの手順）
        o.sample.write(&mix, &mut bytes);
        let started = render
            .write_to_device(&bytes, None)
            .and_then(|()| o.client.start_stream());
        if let Err(e) = started {
            let _ = tx.send(Err(fallback(&e)));
            return;
        }
        let mut written = frames as u64;
        let _ = tx.send(Ok(Info {
            name: o.name.clone(),
            rate,
            channels,
            format: o.format.clone(),
        }));
        while !stop.load(Ordering::Relaxed) {
            if let Err(e) = event.wait_for_event(1000) {
                log::warn!("audio (low latency): {e}");
                break;
            }
            let now = host_us();
            // 鳴り終えたフレームと、渡したフレームの差が、これから渡す音より先に鳴る分
            let played = clock
                .get_position()
                .map(|(pos, _)| (u128::from(pos) * u128::from(rate) / u128::from(freq)) as u64)
                .unwrap_or(written.saturating_sub(frames as u64));
            let ahead = written.saturating_sub(played);
            let latency_us = (ahead as i64) * 1_000_000 / i64::from(rate);
            hub.render(&mut mix, channels, now + latency_us, latency_us);
            o.sample.write(&mix, &mut bytes);
            if let Err(e) = render.write_to_device(&bytes, None) {
                log::warn!("audio (low latency): {e}");
                break;
            }
            written += frames as u64;
        }
        let _ = o.client.stop_stream();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_modes_follow_the_setting_order() {
        assert_eq!(OutputMode::ALL[0], OutputMode::Standard);
        assert_eq!(OutputMode::ALL[1], OutputMode::LowLatency);
    }
}
