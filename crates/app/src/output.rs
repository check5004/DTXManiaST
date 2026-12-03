//! 音の出口（出力の機器）。アプリ全体で 1 つだけ開き、画面の効果音と演奏の音など
//! いくつもの [`crate::audio::AudioOut`] をここで混ぜて鳴らす。
//!
//! 出し方は 2 つ。標準は OS の共有の出口（Windows は WASAPI の共有モード）で、ほかのアプリの音と一緒に鳴る。
//! 低遅延は Windows だけで、WASAPI の排他モードで出口を独り占めし、OS が混ぜる手間と待ちを飛ばす。
//! 低遅延で開けなければ、理由を残して標準で開く。
//!
//! 機器が外れたり、既定の機器が変わったりしたら、見張りのスレッドが開き直す。混ぜている出力（[`Lane`]）は
//! そのまま新しい出口に引き継ぐので、鳴らしている側は開き直したことを知らなくてよい
//! （サンプリング周波数が変わったときだけ [`crate::audio::AudioOut::stale`] で分かる）。
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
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

/// 設定で選んでいるもの（次に開くときと、開き直すときに使う）
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Want {
    pub mode: OutputMode,
    /// 低遅延のバッファの長さ（ミリ秒、0 は自動）
    pub buffer_ms: u32,
    /// 音を出す機器（[`DeviceInfo::id`]）。`None` は OS の既定の機器で、既定が変わったらついていく
    pub device: Option<String>,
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

/// いま開いている出口のようす（設定の画面に出す）
#[derive(Debug, Clone, PartialEq)]
pub struct OutputState {
    /// 機器の名前（つながっていなければ空）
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
    /// Bluetooth の機器（OS の側でさらに遅れる）
    pub bluetooth: bool,
    /// 選んだ機器が見つからないので、既定の機器で鳴らしている
    pub missing: bool,
    /// 音を出す機器が見つからず、鳴らしていない（見つかったら開き直す）
    pub lost: bool,
}

/// 音を出せる機器 1 つ（設定の画面の選択肢）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// cpal の機器の ID（`wasapi:{0.0.0.00000000}.{…}` のような文字列。設定に残す）
    pub id: String,
    pub name: String,
    pub bluetooth: bool,
}

/// 音を出せる機器の一覧（[`refresh_devices`] が別のスレッドで調べる）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Devices {
    pub list: Vec<DeviceInfo>,
    /// いまの既定の機器の名前
    pub default: Option<String>,
}

/// 出口で起きたこと（画面に知らせる）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// 機器が外れたか既定が変わったので、別の機器につなぎ直した
    Switched(String),
    /// 音を出す機器が見つからない
    Lost,
    /// 見つからなかった機器が見つかって、音が戻った
    Back(String),
    /// Bluetooth の機器で鳴らし始めた（このアプリを開いてから機器ごとに 1 回）
    Bluetooth(String),
}

static WANT: Mutex<Want> = Mutex::new(Want {
    mode: OutputMode::Standard,
    buffer_ms: 0,
    device: None,
});

/// 開いている出口（どの [`crate::audio::AudioOut`] も使っていなければ閉じる）
static OPEN: Mutex<Weak<Device>> = Mutex::new(Weak::new());

static DEVICES: Mutex<Devices> = Mutex::new(Devices {
    list: Vec::new(),
    default: None,
});
/// 機器の一覧を調べているところ
static LISTING: AtomicBool = AtomicBool::new(false);

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
/// Bluetooth だと知らせた機器
static BLUETOOTH_TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// 低遅延の自動のバッファの、いちばん短い長さ（100 ナノ秒。機器がもっと短くできても、音が途切れないようにここで止める）
#[cfg_attr(not(windows), allow(dead_code))]
const AUTO_MIN_PERIOD_HNS: i64 = 30_000;

/// 見張りのスレッドが、壊れていないか見る間
const WATCH_EVERY: Duration = Duration::from_millis(250);
/// 既定の機器が変わっていないか、選んだ機器が戻っていないか、見つからない機器が見つかったかを見る間
const POLL_EVERY: Duration = Duration::from_secs(2);
/// コールバックが来ないまま出口がエラーを出し続けて、これより長く経ったら、止まったとみなして開き直す
/// （マイクロ秒。OS によっては機器が外れても外れたと知らせず、エラーを出し続けるだけなので）
const STALL_WITH_ERRORS_US: i64 = 1_500_000;
/// エラーが無くても、コールバックがこれより長く来なければ開き直す（マイクロ秒。重い読み込みで少し遅れても開き直さないよう長め）
const STALL_US: i64 = 5_000_000;

/// 出し方を決める。いま開いている出口と違えば、すぐ開き直す（鳴らしている出力は引き継ぐ）
pub fn set_output(want: Want) {
    if let Ok(mut w) = WANT.lock() {
        *w = want.clone();
    }
    let Some(d) = OPEN.lock().ok().and_then(|w| w.upgrade()) else {
        return;
    };
    let same = d.now.lock().map(|n| n.want == want).unwrap_or(true);
    if !same {
        d.reconnect(&want, false);
    }
}

fn wanted() -> Want {
    WANT.lock().map(|w| w.clone()).unwrap_or_default()
}

/// いま開いている出口のようす（開いていなければ `None`）
pub fn output_state() -> Option<OutputState> {
    let d = OPEN.lock().ok()?.upgrade()?;
    let n = d.now.lock().ok()?;
    let lost = n.backend.is_none();
    Some(OutputState {
        device: n.name.clone(),
        mode: n.mode,
        wanted: n.want.mode,
        fallback: n.fallback.clone(),
        format: n.format.clone(),
        latency: if lost { None } else { d.latency() },
        bluetooth: n.bluetooth,
        missing: n.missing,
        lost,
    })
}

/// 音を出せる機器の一覧（最後に調べたもの）
pub fn devices() -> Devices {
    DEVICES.lock().map(|d| d.clone()).unwrap_or_default()
}

/// 音を出せる機器を別のスレッドで調べ直す（調べているあいだに呼んでも何もしない）
pub fn refresh_devices() {
    if LISTING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("audio-devices".into())
        .spawn(|| {
            let found = list_devices();
            if let Ok(mut d) = DEVICES.lock() {
                *d = found;
            }
            LISTING.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        LISTING.store(false, Ordering::Release);
    }
}

/// 出口で起きたことを受け取る（受け取ったものは消える）
pub fn take_events() -> Vec<Event> {
    EVENTS
        .lock()
        .map(|mut e| std::mem::take(&mut *e))
        .unwrap_or_default()
}

fn tell(e: Event) {
    if let Ok(mut events) = EVENTS.lock() {
        events.push(e);
    }
}

fn list_devices() -> Devices {
    let host = cpal::default_host();
    let default = host
        .default_output_device()
        .and_then(|d| describe(&d))
        .map(|i| i.name);
    let list = host
        .output_devices()
        .map(|it| it.filter_map(|d| describe(&d)).collect())
        .unwrap_or_default();
    Devices { list, default }
}

fn describe(d: &cpal::Device) -> Option<DeviceInfo> {
    let id = d.id().ok()?.to_string();
    let desc = d.description().ok();
    let name = desc
        .as_ref()
        .map(|x| x.to_string())
        .unwrap_or_else(|| id.clone());
    let bluetooth = desc.is_some_and(|x| x.interface_type() == cpal::InterfaceType::Bluetooth);
    Some(DeviceInfo {
        id,
        name,
        bluetooth,
    })
}

/// 設定で選んだ機器（見つからなければ `None`）
fn find_device(host: &cpal::Host, id: &str) -> Option<cpal::Device> {
    host.device_by_id(&id.parse::<cpal::DeviceId>().ok()?)
}

/// 出力の遅れ（出力のコールバックが書き、画面が読む）
#[derive(Debug, Default)]
pub(crate) struct OutStats {
    /// 直近のコールバックで、書いた音が鳴るまで（マイクロ秒）
    latency_us: AtomicI64,
    /// 直近のバッファのフレーム数（まだ鳴らしていなければ 0）
    buffer_frames: AtomicU32,
    /// 最後にコールバックが来たホスト時刻（開いたときもここに入れる。止まったままなら開き直す）
    last_us: AtomicI64,
}

impl OutStats {
    fn record(&self, latency_us: i64, frames: usize) {
        self.latency_us.store(latency_us, Ordering::Relaxed);
        self.buffer_frames.store(frames as u32, Ordering::Relaxed);
        self.last_us.store(host_us(), Ordering::Relaxed);
    }

    /// 開いた時刻を入れる（最初のコールバックが来るまで、止まったとみなさないように）
    fn touch(&self) {
        self.last_us.store(host_us(), Ordering::Relaxed);
    }

    /// 最後のコールバックから `us` マイクロ秒より長く経った
    fn stalled(&self, us: i64) -> bool {
        host_us() - self.last_us.load(Ordering::Relaxed) > us
    }
}

/// 出口のコールバックの中で持つもの。開いている出力（[`Lane`]）を全部混ぜる。
/// 開き直しても同じものを新しい出口に渡す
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

/// 出口のコールバックが持つ口。`Hub` を取れなければ（開き直しの途中）無音にする
#[derive(Clone)]
struct Feed {
    hub: Arc<Mutex<Hub>>,
    /// 出口が壊れた（外れた、既定の機器が変わった）。見張りのスレッドが開き直す
    broken: Arc<AtomicBool>,
    /// 最後のコールバックのあとにエラーが届いた
    troubled: Arc<AtomicBool>,
}

impl Feed {
    fn render(&self, data: &mut [f32], channels: usize, play_us: i64, latency_us: i64) {
        self.troubled.store(false, Ordering::Relaxed);
        match self.hub.try_lock() {
            Ok(mut hub) => hub.render(data, channels, play_us, latency_us),
            Err(_) => data.fill(0.0),
        }
    }

    fn break_off(&self) {
        self.broken.store(true, Ordering::Release);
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
    feed: Feed,
    lanes: Mutex<rtrb::Producer<Lane>>,
    trash: Mutex<rtrb::Consumer<Lane>>,
    stats: Arc<OutStats>,
    rate: AtomicU32,
    now: Mutex<Now>,
}

/// いまつないでいる機器
struct Now {
    /// 鳴らしている出口。機器が見つからなければ `None`
    backend: Option<Backend>,
    /// つないだときに選んでいたもの
    want: Want,
    /// つないでいる機器の ID（[`DeviceInfo::id`]。分からなければ `None`）
    id: Option<String>,
    name: String,
    mode: OutputMode,
    fallback: Option<Fallback>,
    format: String,
    bluetooth: bool,
    missing: bool,
}

/// つないだ出口
struct Link {
    backend: Backend,
    rate: u32,
    id: Option<String>,
    name: String,
    mode: OutputMode,
    fallback: Option<Fallback>,
    format: String,
    bluetooth: bool,
    missing: bool,
}

impl Link {
    fn into_now(self, want: &Want) -> Now {
        Now {
            backend: Some(self.backend),
            want: want.clone(),
            id: self.id,
            name: self.name,
            mode: self.mode,
            fallback: self.fallback,
            format: self.format,
            bluetooth: self.bluetooth,
            missing: self.missing,
        }
    }
}

/// 開いたときに分かったこと
struct Opened {
    backend: Backend,
    rate: u32,
    channels: usize,
    format: String,
}

/// 選んでいるとおりに出口を開く。`rate` があればそのサンプリング周波数を先に試す（開き直しで変えないように）。
/// 選んだ機器が無いか開けなければ、既定の機器で開く
fn connect(feed: &Feed, want: &Want, rate: Option<u32>) -> Result<Link> {
    let host = cpal::default_host();
    let chosen = want.device.as_deref().and_then(|id| find_device(&host, id));
    if let Some(device) = chosen {
        match open_on(feed, &device, want, rate, false) {
            Ok(link) => return Ok(link),
            Err(e) => {
                log::warn!("audio: could not open the chosen device ({e:#}); using the default")
            }
        }
    }
    let device = host
        .default_output_device()
        .ok_or_else(|| anyhow!("no audio output device"))?;
    open_on(feed, &device, want, rate, want.device.is_some())
}

/// `device` に出口を開く。`missing` は選んだ機器の代わりに既定の機器で開いた
fn open_on(
    feed: &Feed,
    device: &cpal::Device,
    want: &Want,
    rate: Option<u32>,
    missing: bool,
) -> Result<Link> {
    let info = describe(device);
    let id = info.as_ref().map(|i| i.id.clone());
    let name = info
        .as_ref()
        .map_or_else(|| "unknown".to_owned(), |i| i.name.clone());
    let bluetooth = info.is_some_and(|i| i.bluetooth);
    let mut fallback = None;
    let mut mode = OutputMode::Standard;
    let mut opened = None;
    // 低遅延は Windows だけ（ほかの OS では、Windows で選んだ設定を写してきても標準で開くだけにする）
    if want.mode == OutputMode::LowLatency && cfg!(windows) {
        match open_exclusive(feed.clone(), id.as_deref(), want.buffer_ms, rate) {
            Ok(o) => {
                mode = OutputMode::LowLatency;
                opened = Some(o);
            }
            Err(f) => {
                log::warn!("audio: low latency output is not available ({f:?}); using standard");
                fallback = Some(f);
            }
        }
    }
    let opened = match opened {
        Some(o) => o,
        None => open_shared(feed.clone(), device, rate)?,
    };
    log::info!(
        "audio: {name} ({mode:?}), {}, {} ch{}{}",
        opened.format,
        opened.channels,
        if bluetooth { ", bluetooth" } else { "" },
        if missing {
            " (the chosen device is not connected)"
        } else {
            ""
        },
    );
    Ok(Link {
        backend: opened.backend,
        rate: opened.rate,
        id,
        name,
        mode,
        fallback,
        format: opened.format,
        bluetooth,
        missing,
    })
}

/// Bluetooth の機器なら、まだ知らせていなければ知らせる
fn tell_bluetooth(link: &Link) {
    if !link.bluetooth {
        return;
    }
    let key = link.id.clone().unwrap_or_else(|| link.name.clone());
    let Ok(mut told) = BLUETOOTH_TOLD.lock() else {
        return;
    };
    if !told.contains(&key) {
        told.push(key);
        tell(Event::Bluetooth(link.name.clone()));
    }
}

impl Device {
    /// 開いている出口を使うか、無ければ設定のとおりに開く
    pub(crate) fn get() -> Result<Arc<Device>> {
        let mut open = OPEN.lock().map_err(|_| anyhow!("audio device lock"))?;
        if let Some(d) = open.upgrade() {
            return Ok(d);
        }
        let d = Arc::new(Self::open(&wanted())?);
        *open = Arc::downgrade(&d);
        let weak = Arc::downgrade(&d);
        if let Err(e) = std::thread::Builder::new()
            .name("audio-watch".into())
            .spawn(move || watch(&weak))
        {
            log::warn!("audio: could not start watching the output ({e})");
        }
        Ok(d)
    }

    fn open(want: &Want) -> Result<Device> {
        let (lanes, incoming) = rtrb::RingBuffer::<Lane>::new(16);
        let (trash_tx, trash) = rtrb::RingBuffer::<Lane>::new(16);
        let stats = Arc::new(OutStats::default());
        let feed = Feed {
            hub: Arc::new(Mutex::new(Hub {
                lanes: Vec::with_capacity(16),
                incoming,
                trash: trash_tx,
                scratch: Vec::with_capacity(1 << 15),
                master: master_gain(),
                stats: stats.clone(),
            })),
            broken: Arc::new(AtomicBool::new(false)),
            troubled: Arc::new(AtomicBool::new(false)),
        };
        let link = connect(&feed, want, None)?;
        stats.touch();
        tell_bluetooth(&link);
        Ok(Device {
            feed,
            lanes: Mutex::new(lanes),
            trash: Mutex::new(trash),
            stats,
            rate: AtomicU32::new(link.rate),
            now: Mutex::new(link.into_now(want)),
        })
    }

    /// つないでいる機器の名前（つながっていなければ空）
    pub(crate) fn name(&self) -> String {
        self.now.lock().map(|n| n.name.clone()).unwrap_or_default()
    }

    /// サンプリング周波数（開き直して変わることがある）
    pub(crate) fn rate(&self) -> u32 {
        self.rate.load(Ordering::Relaxed)
    }

    /// 開き直す。`auto` は見張りのスレッドから（別の機器になったら知らせる）
    fn reconnect(&self, want: &Want, auto: bool) {
        let Ok(mut now) = self.now.lock() else {
            return;
        };
        let was = now.backend.is_some();
        let before = now.id.clone();
        // 先に止める（排他では同じ機器を 2 つは開けない）。止めるときの知らせで壊れた印が付くので、そのあと消す
        now.backend = None;
        self.feed.broken.store(false, Ordering::Release);
        self.feed.troubled.store(false, Ordering::Relaxed);
        self.stats.record(0, 0);
        match connect(&self.feed, want, Some(self.rate())) {
            Ok(link) => {
                self.stats.touch();
                if link.rate != self.rate() {
                    log::warn!(
                        "audio: sample rate changed from {} to {} Hz",
                        self.rate(),
                        link.rate
                    );
                    self.rate.store(link.rate, Ordering::Relaxed);
                }
                if auto && !was {
                    tell(Event::Back(link.name.clone()));
                } else if auto && link.id != before {
                    tell(Event::Switched(link.name.clone()));
                }
                tell_bluetooth(&link);
                *now = link.into_now(want);
            }
            Err(e) => {
                if was {
                    log::warn!("audio: no output device ({e}); waiting for one");
                    if auto {
                        tell(Event::Lost);
                    }
                }
                now.want = want.clone();
                now.id = None;
                now.name.clear();
                now.bluetooth = false;
                now.missing = false;
            }
        }
    }

    /// 出口を開いている（機器が見つかっている）
    fn is_open(&self) -> bool {
        self.now.lock().is_ok_and(|n| n.backend.is_some())
    }

    /// 開き直したほうがよいか（見つからなかった機器が見つかった、既定の機器が変わった、選んだ機器が戻った）
    fn drifted(&self) -> bool {
        let Ok(now) = self.now.lock() else {
            return false;
        };
        if now.backend.is_none() {
            return true;
        }
        let (want, id, missing) = (now.want.device.clone(), now.id.clone(), now.missing);
        drop(now);
        let host = cpal::default_host();
        match want {
            Some(chosen) if missing => find_device(&host, &chosen).is_some(),
            Some(_) => false,
            None => {
                let default = host
                    .default_output_device()
                    .and_then(|d| d.id().ok())
                    .map(|d| d.to_string());
                default.is_some() && default != id
            }
        }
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
        let rate = self.rate();
        (frames > 0).then(|| OutputLatency {
            latency_ms: us as f32 / 1000.0,
            buffer_ms: frames as f32 * 1000.0 / rate as f32,
            rate,
        })
    }
}

/// 出口を見張る。壊れたらすぐ、そのほかは [`POLL_EVERY`] ごとに、開き直すかを決める。
/// 出口がどこからも使われなくなったら終わる
fn watch(weak: &Weak<Device>) {
    let mut polled = Instant::now();
    loop {
        std::thread::sleep(WATCH_EVERY);
        let Some(d) = weak.upgrade() else {
            return;
        };
        let stalled = d.is_open()
            && (d.stats.stalled(STALL_US)
                || (d.stats.stalled(STALL_WITH_ERRORS_US)
                    && d.feed.troubled.load(Ordering::Relaxed)));
        let broken = d.feed.broken.swap(false, Ordering::AcqRel) || stalled;
        if !broken && polled.elapsed() < POLL_EVERY {
            continue;
        }
        polled = Instant::now();
        if broken || d.drifted() {
            if broken {
                log::info!("audio: the output stopped; reconnecting");
            }
            let want = d.now.lock().map(|n| n.want.clone()).unwrap_or_default();
            d.reconnect(&want, true);
        }
    }
}

/// 標準の出口（cpal。Windows は WASAPI の共有モード）を開いて鳴らし始める
fn open_shared(feed: Feed, device: &cpal::Device, rate: Option<u32>) -> Result<Opened> {
    let supported = device.default_output_config()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        log::warn!(
            "output format is {:?}; asking for f32",
            supported.sample_format()
        );
    }
    let mut config: cpal::StreamConfig = supported.into();
    // 開き直しでは前のサンプリング周波数にそろえる（読み込んだ音をそのまま鳴らせるように）
    if let Some(r) = rate.filter(|&r| r != config.sample_rate) {
        let ok = device.supported_output_configs().is_ok_and(|mut it| {
            it.any(|c| {
                c.channels() == config.channels
                    && c.min_sample_rate() <= r
                    && r <= c.max_sample_rate()
            })
        });
        if ok {
            config.sample_rate = r;
        }
    }
    let rate = config.sample_rate;
    let channels = usize::from(config.channels);
    let on_error = feed.clone();
    let mut errors = 0u32;
    let stream = device.build_output_stream(
        config,
        move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let ts = info.timestamp();
            let latency_us = duration_us(ts.playback.duration_since(ts.callback));
            feed.render(data, channels, host_us() + latency_us, latency_us);
        },
        move |err: cpal::Error| {
            // 外れた機器ではエラーが続けて届くので、ログは初めのいくつかだけ
            errors = errors.saturating_add(1);
            if errors <= 3 {
                log::warn!("audio stream: {err}");
            }
            on_error.troubled.store(true, Ordering::Relaxed);
            if matches!(
                err.kind(),
                cpal::ErrorKind::DeviceNotAvailable
                    | cpal::ErrorKind::StreamInvalidated
                    | cpal::ErrorKind::DeviceChanged
                    | cpal::ErrorKind::HostUnavailable
            ) {
                on_error.break_off();
            }
        },
        None,
    )?;
    stream.play()?;
    Ok(Opened {
        backend: Backend::Shared(stream),
        rate,
        channels,
        format: format!("{rate} Hz"),
    })
}

#[cfg(not(windows))]
fn open_exclusive(
    _feed: Feed,
    _id: Option<&str>,
    _buffer_ms: u32,
    _rate: Option<u32>,
) -> std::result::Result<Opened, Fallback> {
    Err(Fallback::NoSupport)
}

/// 低遅延の出口を開く。`id` は [`DeviceInfo::id`]（`None` は既定の機器）
#[cfg(windows)]
fn open_exclusive(
    feed: Feed,
    id: Option<&str>,
    buffer_ms: u32,
    rate: Option<u32>,
) -> std::result::Result<Opened, Fallback> {
    // cpal の ID は `wasapi:` のあとが Windows の機器の ID
    let endpoint = id
        .and_then(|id| id.parse::<cpal::DeviceId>().ok())
        .map(|id| id.id().to_owned());
    let (stream, info) = exclusive::open(feed, endpoint, buffer_ms, rate)?;
    Ok(Opened {
        backend: Backend::Exclusive(stream),
        rate: info.rate,
        channels: info.channels,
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

    use super::{AUTO_MIN_PERIOD_HNS, Fallback, Feed};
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

    /// 開いて鳴らし始める。開けなければ理由を返す。`endpoint` は Windows の機器の ID（`None` は既定の機器）、
    /// `rate` は先に試すサンプリング周波数
    pub fn open(
        feed: Feed,
        endpoint: Option<String>,
        buffer_ms: u32,
        rate: Option<u32>,
    ) -> Result<(Stream, Info), Fallback> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let thread_stop = stop.clone();
        let want = Request {
            endpoint,
            buffer_ms,
            rate,
        };
        let thread = std::thread::Builder::new()
            .name("audio-exclusive".into())
            .spawn(move || run(&feed, &want, &thread_stop, &tx))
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

    /// 開きたいもの
    struct Request {
        endpoint: Option<String>,
        buffer_ms: u32,
        rate: Option<u32>,
    }

    /// 開いた出口
    struct Opened {
        client: AudioClient,
        sample: Sample,
        rate: u32,
        channels: usize,
        frames: usize,
        format: String,
    }

    fn open_client(want: &Request) -> Result<Opened, WasapiError> {
        let devices = DeviceEnumerator::new()?;
        let device = match &want.endpoint {
            Some(id) => devices.get_device(id)?,
            None => devices.get_default_device(Direction::Render)?,
        };
        let mut client = device.get_iaudioclient()?;
        let mix = client.get_mixformat()?;
        let mix_rate = mix.get_samplespersec() as usize;
        // 開き直しでは前のサンプリング周波数を先に試す（読み込んだ音をそのまま鳴らせるように）
        let mut rates: Vec<usize> = want.rate.map(|r| r as usize).into_iter().collect();
        for r in [mix_rate, 48_000, 44_100] {
            if !rates.contains(&r) {
                rates.push(r);
            }
        }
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
        let period = if want.buffer_ms == 0 {
            min_period.max(AUTO_MIN_PERIOD_HNS)
        } else {
            min_period.max(i64::from(want.buffer_ms) * 10_000)
        };
        let period = client.calculate_aligned_period_near(period, Some(128), &fmt)?;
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
            format: format!("{rate} Hz・{bits} bit"),
        })
    }

    fn run(
        feed: &Feed,
        want: &Request,
        stop: &AtomicBool,
        tx: &mpsc::Sender<Result<Info, Fallback>>,
    ) {
        let _ = wasapi::initialize_mta();
        let o = match open_client(want) {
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
            rate,
            channels,
            format: o.format.clone(),
        }));
        while !stop.load(Ordering::Relaxed) {
            // 機器が外れると知らせが来なくなるので、待ちは短めにして止める合図も見る
            if let Err(e) = event.wait_for_event(500) {
                if !stop.load(Ordering::Relaxed) {
                    log::warn!("audio (low latency): {e}");
                    feed.break_off();
                }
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
            feed.render(&mut mix, channels, now + latency_us, latency_us);
            o.sample.write(&mix, &mut bytes);
            if let Err(e) = render.write_to_device(&bytes, None) {
                log::warn!("audio (low latency): {e}");
                feed.break_off();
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
