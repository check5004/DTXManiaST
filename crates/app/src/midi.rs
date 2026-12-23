//! MIDI 入力。OS が見せる入力ポートを並べ、使うものを開いて、受信したメッセージを時刻付きで渡す。
//!
//! ポート（機器）は名前と OS の ID で見分ける。ID は OS ごとに中身が違う。
//! - Windows（WinMM）: デバイスのパス。USB の VID・PID と、機器のシリアル番号（無ければ挿した USB の口）を含む
//! - macOS（CoreMIDI）: CoreMIDI がポートに付ける一意の番号。挿し直しても多くは同じ
//! - Linux（ALSA）: `client:port` の番号。挿した順で決まるので、挿し直すと変わることがある
//!
//! ゲームパッド（[`crate::gamepad`]）も、MIDI のポートのあとに 1 つずつポートとして並べる（ID は `gamepad:`）。

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use drum_module::roland::SysexAssembler;

use anyhow::Result;
use midir::{MidiInput, MidiInputConnection};

use crate::time::host_us;

/// 受信した 1 回分
#[derive(Debug, Clone)]
pub struct RawMidi {
    /// [`MidiIn::ports`] の何番目のポートから来たか
    pub port: usize,
    /// デバイス（またはドライバ）の時刻。ポートごとに起点が違う
    pub device_us: i64,
    /// アプリに届いたホスト時刻
    pub arrival_us: i64,
    /// 届いたバイト列（OS によっては複数のメッセージが入っている）
    pub bytes: Vec<u8>,
}

/// OS が見せる入力ポート 1 つ
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortInfo {
    /// OS が出す名前（Linux は末尾の `client:port` の番号を除いたもの）
    pub name: String,
    /// OS のポートの ID（取れなければ空）
    pub id: String,
    /// 開いているか
    pub open: bool,
    /// 開けなかったわけ（ほかのアプリが使っているなど）。使わない設定にしたポートは `None` で `open` も false
    pub error: Option<String>,
}

pub struct MidiIn {
    _connections: Vec<MidiInputConnection<()>>,
    pub ports: Vec<PortInfo>,
    rx: Receiver<RawMidi>,
}

impl MidiIn {
    /// 入力ポートを並べ、`decide`（ポートの名前と ID の並び → 開くか）が true のものを開く。
    /// ポートが 1 つも無くてもエラーにはしない
    pub fn open(decide: impl FnOnce(&[(&str, &str)]) -> Vec<bool>) -> Result<Self> {
        let (tx, rx) = channel::<RawMidi>();
        let probe = MidiInput::new("DTXManiaST")?;
        let found: Vec<(midir::MidiInputPort, String, String)> = probe
            .ports()
            .into_iter()
            .map(|port| {
                let name = probe.port_name(&port).unwrap_or_else(|_| "MIDI".into());
                let id = port.id();
                (port, display_name(&name), id)
            })
            .collect();
        let keys: Vec<(&str, &str)> = found
            .iter()
            .map(|(_, n, id)| (n.as_str(), id.as_str()))
            .collect();
        let pads = crate::gamepad::connected();
        let keys: Vec<(&str, &str)> = keys
            .into_iter()
            .chain(pads.iter().map(|(n, id)| (n.as_str(), id.as_str())))
            .collect();
        let use_port = decide(&keys);
        let mut connections = Vec::new();
        let mut ports = Vec::new();
        for (index, (port, name, id)) in found.iter().enumerate() {
            let mut info = PortInfo {
                name: name.clone(),
                id: id.clone(),
                open: false,
                error: None,
            };
            if use_port.get(index).copied().unwrap_or(true) {
                match open_port(port, index, tx.clone()) {
                    Ok(c) => {
                        connections.push(c);
                        info.open = true;
                    }
                    Err(e) => info.error = Some(e.to_string()),
                }
            }
            match (&info.error, info.open) {
                (Some(e), _) => log::warn!("MIDI in {} [{}]: {e}", info.name, info.id),
                (None, true) => log::info!("MIDI in: {} [{}]", info.name, info.id),
                (None, false) => log::info!("MIDI in {} [{}]: not used", info.name, info.id),
            }
            ports.push(info);
        }
        // ゲームパッドは、使う設定なら押したボタンをこのポートの番号で送ってもらう
        let mut routes = Vec::new();
        for (name, id) in pads {
            let index = ports.len();
            let open = use_port.get(index).copied().unwrap_or(true);
            if open {
                routes.push((id.clone(), index));
            }
            log::info!(
                "gamepad in {name} [{id}]{}",
                if open { "" } else { ": not used" }
            );
            ports.push(PortInfo {
                name,
                id,
                open,
                error: None,
            });
        }
        crate::gamepad::route(tx.clone(), routes);
        if ports.is_empty() {
            log::info!("no MIDI input ports");
        }
        if let Ok(mut open) = OPEN_PORTS.lock() {
            *open = ports
                .iter()
                .filter(|p| p.open)
                .map(|p| p.name.clone())
                .collect();
        }
        Ok(Self {
            _connections: connections,
            ports,
            rx,
        })
    }

    /// OS が見せているポートが、開いたときと変わったか（つないだり外したり）
    pub fn changed(&self, now: &[(String, String)]) -> bool {
        now.len() != self.ports.len()
            || now
                .iter()
                .zip(&self.ports)
                .any(|((n, id), p)| *n != p.name || *id != p.id)
    }

    /// 開いているポートのうち、`now`（今あるポート）に無いものの名前
    pub fn gone(&self, now: &[(String, String)]) -> Vec<String> {
        self.ports
            .iter()
            .filter(|p| p.open && !now.iter().any(|(n, id)| *n == p.name && *id == p.id))
            .map(|p| p.name.clone())
            .collect()
    }

    /// 名前が `name` のポートを開いているか
    pub fn is_open(&self, name: &str) -> bool {
        self.ports.iter().any(|p| p.open && p.name == name)
    }

    /// 届いたメッセージをすべて取り出す
    pub fn drain(&self) -> impl Iterator<Item = RawMidi> + '_ {
        self.rx.try_iter()
    }

    /// 開いているポートの名前
    pub fn open_names(&self) -> Vec<String> {
        self.ports
            .iter()
            .filter(|p| p.open)
            .map(|p| p.name.clone())
            .collect()
    }

    /// ポートの名前（範囲の外なら "MIDI"）
    pub fn name(&self, port: usize) -> &str {
        self.ports.get(port).map_or("MIDI", |p| p.name.as_str())
    }
}

/// 届いた SysEx 1 つ（音源とのやり取りで使う）
#[derive(Debug, Clone)]
pub struct SysexIn {
    /// 届いたポートの名前
    pub port: String,
    /// F0〜F7 まで
    pub bytes: Vec<u8>,
}

/// SysEx を待っているもの。ゲームの入力（[`MidiIn`]）と音源とのやり取りで開いた入力の両方から送る
static SYSEX_TAPS: Mutex<Vec<Sender<SysexIn>>> = Mutex::new(Vec::new());

/// [`MidiIn`] が開いているポートの名前（音源とのやり取りで、入力を自分でも開くかを決める）
static OPEN_PORTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// これから届く SysEx を受け取る（受け手を落とせば送らなくなる）
pub fn subscribe_sysex() -> Receiver<SysexIn> {
    let (tx, rx) = channel();
    if let Ok(mut taps) = SYSEX_TAPS.lock() {
        taps.push(tx);
    }
    rx
}

/// 届いた SysEx を待っているものに送る
pub fn publish_sysex(port: &str, bytes: Vec<u8>) {
    if let Ok(mut taps) = SYSEX_TAPS.lock() {
        if taps.is_empty() {
            return;
        }
        let msg = SysexIn {
            port: port.to_owned(),
            bytes,
        };
        taps.retain(|tx| tx.send(msg.clone()).is_ok());
    }
}

/// [`MidiIn`] が開いている入力ポートの名前
pub fn tapped_ports() -> Vec<String> {
    OPEN_PORTS.lock().map(|p| p.clone()).unwrap_or_default()
}

/// 今 OS が見せている入力ポートの名前と ID（開かずに調べる。つないだり外したりを見つけるのに使う）
pub fn list_ports() -> Vec<(String, String)> {
    let Ok(probe) = MidiInput::new("DTXManiaST") else {
        return Vec::new();
    };
    probe
        .ports()
        .iter()
        .map(|p| {
            let name = probe.port_name(p).unwrap_or_else(|_| "MIDI".into());
            (display_name(&name), p.id())
        })
        .chain(crate::gamepad::connected())
        .collect()
}

/// ポートがつながったか外れたかを、別のスレッドで調べる（OS に聞くのに時間がかかっても、演奏の画面を止めない）
pub struct PortWatch {
    ask: Sender<()>,
    found: Receiver<Vec<(String, String)>>,
    /// 頼んで、まだ答えが届いていないもの
    waiting: usize,
    /// そのうち、ポートを開き直す前に頼んだもの（答えが古いので捨てる）
    stale: usize,
}

impl PortWatch {
    pub fn start() -> Self {
        let (ask, asked) = channel::<()>();
        let (tx, found) = channel();
        let worker = std::thread::Builder::new()
            .name("midi-watch".into())
            .spawn(
                move || {
                    while asked.recv().is_ok() && tx.send(list_ports()).is_ok() {}
                },
            );
        if let Err(e) = worker {
            log::warn!("cannot watch MIDI devices: {e}");
        }
        Self {
            ask,
            found,
            waiting: 0,
            stale: 0,
        }
    }

    /// 調べるよう頼む（前の答えがまだなら何もしない）
    pub fn ask(&mut self) {
        if self.waiting == 0 && self.ask.send(()).is_ok() {
            self.waiting += 1;
        }
    }

    /// ポートを開き直した。前に頼んだ分の答えは使わない
    pub fn reopened(&mut self) {
        self.stale = self.waiting;
    }

    /// 答え（今あるポートの名前と ID）が届いていれば取り出す
    pub fn poll(&mut self) -> Option<Vec<(String, String)>> {
        let now = self.found.try_recv().ok()?;
        self.waiting -= 1;
        if self.stale > 0 {
            self.stale -= 1;
            return None;
        }
        Some(now)
    }
}

/// 画面とログに出す名前。Linux（ALSA）の名前の末尾に付く `client:port` の番号は、挿すたびに変わるので除く
pub fn display_name(raw: &str) -> String {
    if cfg!(target_os = "linux")
        && let Some((head, tail)) = raw.rsplit_once(' ')
        && let Some((c, p)) = tail.split_once(':')
        && !c.is_empty()
        && !p.is_empty()
        && c.bytes().chain(p.bytes()).all(|b| b.is_ascii_digit())
    {
        return head.to_owned();
    }
    raw.to_owned()
}

/// 同じ機種の 2 台目以降に OS が付ける印を除いた名前（設定の出発点を選ぶのと、名前で探すのに使う）。
/// Windows は頭に「2- 」（WinMM）か、末尾に「 (2)」（Windows MIDI Services）を付ける
pub fn base_name(name: &str) -> &str {
    let name = name.trim();
    let name = match name.split_once("- ") {
        Some((n, rest))
            if !n.is_empty() && n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit()) =>
        {
            rest
        }
        _ => name,
    };
    if let Some(head) = name.strip_suffix(')')
        && let Some((head, n)) = head.rsplit_once(" (")
        && !n.is_empty()
        && n.len() <= 2
        && n.bytes().all(|b| b.is_ascii_digit())
        && n != "1"
    {
        return head;
    }
    name
}

/// MIDI が届いたことを主のスレッドに知らせる（フレームレートの上限で眠っていても、すぐ処理させる）
type Waker = Box<dyn Fn() + Send>;

static WAKER: Mutex<Option<Waker>> = Mutex::new(None);

/// 届いたときに呼ぶものを決める（主のループを起こす）
pub fn set_waker(waker: impl Fn() + Send + 'static) {
    if let Ok(mut w) = WAKER.lock() {
        *w = Some(Box::new(waker));
    }
}

/// 主のループを起こす（ゲームパッドのボタンも MIDI と同じく、すぐ処理させる）
pub fn wake_main() {
    wake();
}

fn wake() {
    if let Ok(w) = WAKER.lock()
        && let Some(w) = w.as_ref()
    {
        w();
    }
}

fn open_port(
    port: &midir::MidiInputPort,
    index: usize,
    tx: Sender<RawMidi>,
) -> Result<MidiInputConnection<()>> {
    let mut input = MidiInput::new("DTXManiaST")?;
    let name = input
        .port_name(port)
        .map(|n| display_name(&n))
        .unwrap_or_default();
    // クロックやアクティブセンシングは要らない（パッドによってはクロックを 1 秒に何十回も送ってくる）。
    // SysEx は音源とのやり取り（[`publish_sysex`]）にだけ回す
    input.ignore(midir::Ignore::TimeAndActiveSense);
    let mut sysex = SysexAssembler::default();
    let conn = input
        .connect(
            port,
            "dtxmaniast-in",
            move |stamp_us, bytes, _| {
                if bytes.contains(&0xF0) || sysex.in_progress() {
                    for m in sysex.feed(bytes) {
                        publish_sysex(&name, m);
                    }
                }
                if bytes.first() == Some(&0xF0) || bytes.iter().all(|&b| b < 0x80) {
                    // SysEx だけの塊（と、その続き）はゲームの入力に要らない
                    return;
                }
                let _ = tx.send(RawMidi {
                    port: index,
                    device_us: stamp_us as i64,
                    arrival_us: host_us(),
                    bytes: bytes.to_vec(),
                });
                wake();
            },
            (),
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_name_drops_the_second_unit_marks() {
        assert_eq!(base_name("Finger Drum Pad"), "Finger Drum Pad");
        assert_eq!(base_name("2- Finger Drum Pad"), "Finger Drum Pad");
        assert_eq!(base_name("Finger Drum Pad (2)"), "Finger Drum Pad");
        assert_eq!(base_name("MIDIIN2 (V51)"), "MIDIIN2 (V51)");
        assert_eq!(base_name("TD-27"), "TD-27");
        assert_eq!(base_name("A-B"), "A-B");
        assert_eq!(base_name("Pad (1)"), "Pad (1)");
    }

    fn listed(ports: &[(&str, &str)]) -> Vec<(String, String)> {
        ports
            .iter()
            .map(|&(name, id)| (name.to_owned(), id.to_owned()))
            .collect()
    }

    #[test]
    fn ports_in_use_that_went_away_are_named() {
        let port = |name: &str, id: &str, open| PortInfo {
            name: name.to_owned(),
            id: id.to_owned(),
            open,
            error: None,
        };
        let m = MidiIn {
            _connections: Vec::new(),
            ports: vec![port("V51", "a", true), port("Synth", "b", false)],
            rx: channel().1,
        };
        assert!(!m.changed(&listed(&[("V51", "a"), ("Synth", "b")])));
        assert!(m.is_open("V51"));
        // 使っていない機器が外れただけなら、並びは変わっても名前は出さない
        let now = listed(&[("V51", "a")]);
        assert!(m.changed(&now));
        assert!(m.gone(&now).is_empty());
        assert_eq!(m.gone(&listed(&[("Synth", "b")])), ["V51"]);
        // 挿し直して ID が変わったら、開いていたほうは外れている
        assert_eq!(m.gone(&listed(&[("V51", "c"), ("Synth", "b")])), ["V51"]);
    }

    #[test]
    fn lists_asked_for_before_reopening_are_dropped() {
        let (ask, asked) = channel();
        let (tx, found) = channel();
        let mut w = PortWatch {
            ask,
            found,
            waiting: 0,
            stale: 0,
        };
        // 答えを待っているあいだは、続けて頼まない
        w.ask();
        w.ask();
        assert_eq!(asked.try_iter().count(), 1);
        assert_eq!(w.poll(), None);
        // 開き直す前に頼んだ分は使わない
        w.reopened();
        tx.send(listed(&[])).unwrap();
        assert_eq!(w.poll(), None);
        w.ask();
        tx.send(listed(&[("V51", "a")])).unwrap();
        assert_eq!(w.poll(), Some(listed(&[("V51", "a")])));
    }

    #[test]
    fn linux_port_numbers_are_dropped() {
        let n = display_name("Finger Drum Pad:Finger Drum Pad MIDI 1 24:0");
        if cfg!(target_os = "linux") {
            assert_eq!(n, "Finger Drum Pad:Finger Drum Pad MIDI 1");
        } else {
            assert_eq!(n, "Finger Drum Pad:Finger Drum Pad MIDI 1 24:0");
        }
        assert_eq!(display_name("TD-27"), "TD-27");
    }
}
