//! ゲームパッド（gilrs）。Xbox・PlayStation のコントローラーや、USB でつなぐゲーム機用のドラムコントローラーを、
//! MIDI の機器と同じように使う。
//!
//! - つないだゲームパッド 1 つを MIDI の入力ポート 1 つとして [`crate::midi::MidiIn`] に並べる（名前は
//!   `Gamepad: <名前>`）。設定の機器の一覧・割り当て・「順に叩いて割り当てる」・判定はそのまま使える
//! - ボタンを押すと Note On（チャンネル 10、ベロシティ 100）、離すと Note Off。ノート番号はボタンごとに決まっている
//!   （[`note`]）。割り当ての出発点は機種の「ゲームパッド」（engine の drum_models）
//! - gilrs は呼んだスレッドで使う決まりなので、専用のスレッドで 1 ミリ秒ごとに見て、受けた時刻を付けて渡す
//! - 実機では確かめていないので、機器の一覧では BETA の印が付く

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use gilrs::{Button, EventType, Gilrs};

use crate::midi::RawMidi;
use crate::time::host_us;

/// 機器の一覧に出す名前の頭
pub const PREFIX: &str = "Gamepad: ";
/// ポートの ID の頭（MIDI のポートと重ならないように）
const ID_PREFIX: &str = "gamepad:";
/// 押したときのベロシティ（ゲームパッドは強さを送らない）
const VELOCITY: u8 = 100;
/// 見る間隔
const POLL: Duration = Duration::from_millis(1);

/// 今つながっているゲームパッド（名前、ID）。見るスレッドが書き換える
static CONNECTED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// 始めたときにつながっていたゲームパッドを調べ終えた（調べられなかったときも）
static READY: AtomicBool = AtomicBool::new(false);
/// 始めたときに、調べ終えるのを待つ長さ（初めて MIDI を開くときに並べられるように）
const FIRST_WAIT: Duration = Duration::from_millis(300);
/// 押したボタンを送る先（ポートの ID と、[`crate::midi::MidiIn`] の何番目のポートか）。MIDI を開き直すたびに変わる
static ROUTE: Mutex<Option<Route>> = Mutex::new(None);

struct Route {
    tx: Sender<RawMidi>,
    ports: Vec<(String, usize)>,
}

/// ゲームパッドを見るスレッドを始める（何度呼んでも 1 つだけ）。つながっているものを調べ終えるまで
/// 少し（長くて [`FIRST_WAIT`]）待つ
pub fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("gamepad".to_owned())
            .spawn(watch);
        if let Err(e) = spawned {
            log::warn!("cannot start the gamepad thread: {e}");
            return;
        }
        let since = Instant::now();
        while !READY.load(Ordering::Acquire) && since.elapsed() < FIRST_WAIT {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
}

/// 今つながっているゲームパッド（機器の一覧に出す名前と ID）
pub fn connected() -> Vec<(String, String)> {
    CONNECTED.lock().map(|c| c.clone()).unwrap_or_default()
}

/// 押したボタンの送り先を決める（[`crate::midi::MidiIn::open`] から。`ports` は開いたゲームパッドの ID と、ポートの番号）
pub fn route(tx: Sender<RawMidi>, ports: Vec<(String, usize)>) {
    if let Ok(mut r) = ROUTE.lock() {
        *r = Some(Route { tx, ports });
    }
}

/// ボタンのノート番号（[`engine::drum_models`] のゲームパッドの割り当てと同じ）。分からないボタンは、
/// OS のボタンの番号から 32〜95 に置く
pub fn note(button: Button, code: u32) -> u8 {
    match button {
        Button::South => 1,
        Button::East => 2,
        Button::West => 3,
        Button::North => 4,
        Button::LeftTrigger => 5,
        Button::RightTrigger => 6,
        Button::LeftTrigger2 => 7,
        Button::RightTrigger2 => 8,
        Button::Select => 9,
        Button::Start => 10,
        Button::Mode => 11,
        Button::LeftThumb => 12,
        Button::RightThumb => 13,
        Button::DPadUp => 14,
        Button::DPadDown => 15,
        Button::DPadLeft => 16,
        Button::DPadRight => 17,
        Button::C => 18,
        Button::Z => 19,
        Button::Unknown => 32 + (code % 64) as u8,
    }
}

/// 機器の一覧に出す名前と ID。同じ機種を 2 つつないだら、2 つ目から ID に番号を付ける
fn identify(gilrs: &Gilrs) -> Vec<(gilrs::GamepadId, String, String)> {
    let mut out: Vec<(gilrs::GamepadId, String, String)> = Vec::new();
    for (id, pad) in gilrs.gamepads() {
        let uuid: String = pad.uuid().iter().map(|b| format!("{b:02x}")).collect();
        let base = format!("{ID_PREFIX}{uuid}");
        let n = out.iter().filter(|(_, _, i)| i.starts_with(&base)).count();
        let key = if n == 0 {
            base
        } else {
            format!("{base}#{}", n + 1)
        };
        out.push((id, format!("{PREFIX}{}", pad.name()), key));
    }
    out
}

fn watch() {
    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(gilrs::Error::NotImplemented(g)) => {
            log::info!("gamepads are not supported on this system");
            g
        }
        Err(e) => {
            log::warn!("cannot watch gamepads: {e}");
            READY.store(true, Ordering::Release);
            return;
        }
    };
    let mut pads = identify(&gilrs);
    publish(&pads);
    READY.store(true, Ordering::Release);
    loop {
        let mut changed = false;
        while let Some(ev) = gilrs.next_event() {
            let (button, code, on) = match ev.event {
                EventType::ButtonPressed(b, c) => (b, c, true),
                EventType::ButtonReleased(b, c) => (b, c, false),
                EventType::Connected | EventType::Disconnected => {
                    changed = true;
                    continue;
                }
                _ => continue,
            };
            let Some((_, _, key)) = pads.iter().find(|(id, _, _)| *id == ev.id) else {
                continue;
            };
            send(key, note(button, code.into_u32()), on);
        }
        if changed {
            pads = identify(&gilrs);
            publish(&pads);
        }
        std::thread::sleep(POLL);
    }
}

/// つながっているゲームパッドを書き換える
fn publish(pads: &[(gilrs::GamepadId, String, String)]) {
    for (_, name, key) in pads {
        log::info!("gamepad: {name} [{key}]");
    }
    if let Ok(mut c) = CONNECTED.lock() {
        *c = pads
            .iter()
            .map(|(_, name, key)| (name.clone(), key.clone()))
            .collect();
    }
}

/// 押した・離したを、そのゲームパッドのポートの MIDI として送る
fn send(key: &str, note: u8, on: bool) {
    let Ok(route) = ROUTE.lock() else {
        return;
    };
    let Some(route) = route.as_ref() else {
        return;
    };
    let Some(&(_, port)) = route.ports.iter().find(|(k, _)| k == key) else {
        return;
    };
    let now = host_us();
    let bytes = if on {
        vec![0x99, note, VELOCITY]
    } else {
        vec![0x89, note, 0]
    };
    let _ = route.tx.send(RawMidi {
        port,
        device_us: now,
        arrival_us: now,
        bytes,
    });
    crate::midi::wake_main();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_have_fixed_notes_and_unknown_ones_stay_apart() {
        assert_eq!(note(Button::South, 0), 1);
        assert_eq!(note(Button::RightTrigger2, 0), 8);
        assert_eq!(note(Button::DPadRight, 0), 17);
        let unknown = note(Button::Unknown, 300);
        assert!((32..96).contains(&unknown));
    }

    #[test]
    fn the_gamepad_model_knows_every_button_it_maps() {
        use engine::input::Pad;
        let m = &engine::drum_models::GAMEPAD;
        for b in [
            Button::South,
            Button::East,
            Button::West,
            Button::North,
            Button::LeftTrigger,
            Button::RightTrigger,
            Button::LeftTrigger2,
            Button::RightTrigger2,
            Button::DPadUp,
            Button::DPadDown,
            Button::DPadLeft,
            Button::DPadRight,
        ] {
            assert!(m.zone(note(b, 0)).is_some(), "{b:?}");
        }
        // 十字キーでメニューを動かせる（HT 上・LT 下・SD 左・FT 右）
        let pad = |b| m.zone(note(b, 0)).map(|z| z.pad);
        assert_eq!(pad(Button::DPadUp), Some(Pad::Tom1));
        assert_eq!(pad(Button::DPadDown), Some(Pad::Tom2));
        assert_eq!(pad(Button::DPadLeft), Some(Pad::Snare));
        assert_eq!(pad(Button::DPadRight), Some(Pad::Tom3));
        assert_eq!(
            engine::input::Preset::detect(&format!("{PREFIX}Xbox Controller")).model(),
            Some(m)
        );
    }
}
