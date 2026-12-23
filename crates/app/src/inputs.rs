//! 入力機器ごとの割り当て。MIDI のポート（機器）と PC のキーボードを、それぞれ別の入力として扱う。
//!
//! - MIDI の機器はポートの名前で設定を探し、同じ名前が何台もあれば OS の ID で見分ける。
//!   設定が無ければ、名前から出発点（Roland か GM）を選び、前の版の割り当て（`pad_notes`）を重ねる
//! - 割り当ては機器ごと。同じノート番号・同じチャンネルで送る機器どうしも混ざらない。
//!   チャンネルは既定ではすべて受け、機器ごとに 1 つに絞れる
//! - どのレーンも、いくつの機器やキーからでも叩ける（LP だけ別の機器やキーボード、など）

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use dtx::{DrumLane, KindSet, SoundKind};
use engine::input::{MidiMessage, MidiProfile, Normalizer, Preset, Target};
use i18n::{t, tf};
use winit::keyboard::KeyCode;

use crate::config::{Config, KeyBind, MidiDevice, PadNote, UNASSIGNED, note_overrides};
use crate::midi::{PortInfo, base_name};

/// キーボードの入力の名前（設定の画面に出す）
pub fn keyboard() -> &'static str {
    t("Keyboard", "キーボード")
}

/// レーンの画面に出す名前（設定の画面の割り当てや、結果の分析に出す）
pub fn lane_label(lane: DrumLane) -> &'static str {
    match lane {
        DrumLane::LC => t("Left Cymbal", "左シンバル"),
        DrumLane::HH => t("Hi-Hat (Closed)", "ハイハット（閉）"),
        DrumLane::HHO => t("Hi-Hat (Open)", "ハイハット（開）"),
        DrumLane::SD => t("Snare", "スネア"),
        DrumLane::BD => t("Bass Drum", "バスドラム"),
        DrumLane::HT => t("High Tom", "ハイタム"),
        DrumLane::LT => t("Low Tom", "ロータム"),
        DrumLane::FT => t("Floor Tom", "フロアタム"),
        DrumLane::CY => t("Right Cymbal", "右シンバル"),
        DrumLane::RD => t("Ride", "ライド"),
        DrumLane::LP => t("Left Pedal", "左ペダル"),
        DrumLane::LBD => t("Left Bass Drum", "左バスドラム"),
    }
}

/// 割り当て先の画面に出す名前（レーンか、スプラッシュなどの特殊な音。いくつもなら並べる）
pub fn target_label(target: Target) -> String {
    match target {
        Target::Lane(lane) => lane_label(lane).to_owned(),
        Target::Kinds(kinds) => crate::sound_kinds::set_label(kinds),
        Target::Extra(0) => t("Extra Lane 1", "追加レーン 1").to_owned(),
        Target::Extra(_) => t("Extra Lane 2", "追加レーン 2").to_owned(),
    }
}

/// ポートの名前と ID の組
pub type PortKey<'a> = (&'a str, &'a str);

pub fn port_keys(ports: &[PortInfo]) -> Vec<PortKey<'_>> {
    ports
        .iter()
        .map(|p| (p.name.as_str(), p.id.as_str()))
        .collect()
}

/// 設定のどの機器がどのポートか（ポートごとに `devices` の添え字）。
/// まず名前と ID がどちらも同じものを、次に名前だけ同じものを当てる（別の USB の口に挿して ID が変わったときなど）
pub fn match_devices(devices: &[MidiDevice], ports: &[PortKey<'_>]) -> Vec<Option<usize>> {
    let mut out = vec![None; ports.len()];
    let mut used = vec![false; devices.len()];
    for (i, &(name, id)) in ports.iter().enumerate() {
        if id.is_empty() {
            continue;
        }
        let base = base_name(name);
        if let Some(j) =
            (0..devices.len()).find(|&j| !used[j] && devices[j].name == base && devices[j].id == id)
        {
            used[j] = true;
            out[i] = Some(j);
        }
    }
    for (i, &(name, _)) in ports.iter().enumerate() {
        if out[i].is_some() {
            continue;
        }
        let base = base_name(name);
        let free = |j: usize| !used[j] && devices[j].name == base;
        // 今つながっている別のポートの ID を持つ設定は、そのポートのために残しておく
        let elsewhere = |j: usize| {
            !devices[j].id.is_empty() && ports.iter().any(|&(_, id)| id == devices[j].id)
        };
        let pick = (0..devices.len())
            .find(|&j| free(j) && !elsewhere(j))
            .or_else(|| (0..devices.len()).find(|&j| free(j)));
        if let Some(j) = pick {
            used[j] = true;
            out[i] = Some(j);
        }
    }
    out
}

/// 機器の設定（無ければ `None`）
pub fn device<'a>(config: &'a Config, ports: &[PortInfo], port: usize) -> Option<&'a MidiDevice> {
    let i = (*match_devices(&config.midi_devices, &port_keys(ports)).get(port)?)?;
    config.midi_devices.get(i)
}

/// ポートを開くか（使わない設定にした機器は開かない）。ポートの並びと同じ順に
pub fn ports_to_open(config: &Config, ports: &[PortKey<'_>]) -> Vec<bool> {
    match_devices(&config.midi_devices, ports)
        .into_iter()
        .map(|d| d.is_none_or(|i| !config.midi_devices[i].disabled))
        .collect()
}

/// 機器の割り当ての出発点（設定が無ければ名前から選ぶ）。
/// 前の版の「Roland」は、名前から分かれば機種のものにする
pub fn preset_for(device: Option<&MidiDevice>, port_name: &str) -> Preset {
    let port = base_name(port_name);
    device
        .and_then(|d| Preset::from_name(&d.preset))
        .map(|p| p.refine(port))
        .unwrap_or_else(|| Preset::detect(port))
}

/// 機器の割り当て
pub fn profile_for(config: &Config, device: Option<&MidiDevice>, port_name: &str) -> MidiProfile {
    let mut p = preset_for(device, port_name).profile();
    match device {
        Some(d) => {
            p.channel = (1..=16).contains(&d.channel).then(|| d.channel - 1);
            p.min_velocity = d.min_velocity.min(127);
            p.retrigger_guard_us = (d.retrigger_ms > 0)
                .then(|| i64::from(d.retrigger_ms.min(RETRIGGER_MAX_MS)) * 1000);
            p.apply_overrides(&note_overrides(&d.notes));
        }
        None => p.apply_overrides(&config.pad_overrides()),
    }
    p
}

/// ポートごとの割り当て（ポートの並びと同じ順）
pub fn profiles(config: &Config, ports: &[PortInfo]) -> Vec<MidiProfile> {
    let matched = match_devices(&config.midi_devices, &port_keys(ports));
    ports
        .iter()
        .zip(matched)
        .map(|(p, d)| profile_for(config, d.map(|i| &config.midi_devices[i]), &p.name))
        .collect()
}

/// ポートごとの入力の読み手
pub fn normalizers(config: &Config, ports: &[PortInfo]) -> Vec<Normalizer> {
    profiles(config, ports)
        .into_iter()
        .map(Normalizer::new)
        .collect()
}

/// 機器の設定（無ければ作る）。作るときは名前から選んだ出発点と、前の版の割り当てを写す。
/// ID が変わっていれば（別の USB の口に挿したなど）今のものにする
pub fn device_mut<'a>(
    config: &'a mut Config,
    ports: &[PortInfo],
    port: usize,
) -> Option<&'a mut MidiDevice> {
    let info = ports.get(port)?;
    let matched = match_devices(&config.midi_devices, &port_keys(ports))[port];
    let i = match matched {
        Some(i) => i,
        None => {
            let notes = config.pad_notes.clone();
            config.midi_devices.push(MidiDevice {
                name: base_name(&info.name).to_owned(),
                id: info.id.clone(),
                preset: Preset::detect(base_name(&info.name)).name().to_owned(),
                channel: 0,
                min_velocity: 0,
                retrigger_ms: 0,
                disabled: false,
                notes,
                usual_velocity: Default::default(),
            });
            config.midi_devices.len() - 1
        }
    };
    let d = &mut config.midi_devices[i];
    d.id.clone_from(&info.id);
    Some(d)
}

/// 機器のノートをレーンに割り当てる（そのノートの前の割り当ては消す）
pub fn assign_note(config: &mut Config, ports: &[PortInfo], port: usize, note: u8, lane: DrumLane) {
    if let Some(d) = device_mut(config, ports, port) {
        set_note(d, note, lane.name());
    }
}

fn set_note(d: &mut MidiDevice, note: u8, lane: &str) {
    set_note_targets(d, note, &[lane.to_owned()]);
}

/// ノートの割り当てを、`names` の割り当て先を順に重ねたものにする（特殊な音の種類と追加レーンを一緒に持つときは 2 つ）
fn set_note_targets(d: &mut MidiDevice, note: u8, names: &[String]) {
    d.notes.retain(|p| p.note != note);
    for name in names {
        d.notes.push(PadNote {
            note,
            lane: name.clone(),
        });
    }
}

/// 特殊な音のパッドの割り当て（種類と追加レーン）を、設定のファイルに書く割り当て先の並びに。どちらも無ければ外す
fn special_targets(kinds: KindSet, extra: Option<u8>) -> Vec<String> {
    let mut out = Vec::new();
    if !kinds.is_empty() {
        out.push(Target::Kinds(kinds).name());
    }
    if let Some(i) = extra {
        out.push(Target::Extra(i).name());
    }
    if out.is_empty() {
        out.push(UNASSIGNED.to_owned());
    }
    out
}

/// 機器のノートを、レーンか特殊な音（スプラッシュなど）か追加レーンに足す。もうそこに割り当ててあれば外す。足したら `true`。
///
/// 特殊な音は、1 つのノートにいくつも足せる（追加のシンバル 1 枚で、スプラッシュもカウベルも叩くとき）。
/// 組（[`KindSet::ALL`] など）を足すときは、組のどれかがまだ無ければ組をすべて足し、すべてあれば組をすべて外す。
/// 追加レーンは、特殊な音と一緒に持てる（どちらを足しても、もう片方は残る）。
/// レーンを叩くノートに特殊な音か追加レーンを足すと、レーンからは外れる（逆も同じ）
pub fn toggle_note(
    config: &mut Config,
    ports: &[PortInfo],
    port: usize,
    note: u8,
    target: Target,
) -> bool {
    let profile = profiles(config, ports).into_iter().nth(port);
    let kinds = profile
        .as_ref()
        .map_or(KindSet::EMPTY, |p| p.note_kinds(note));
    let extra = profile.as_ref().and_then(|p| p.note_extra(note));
    let (added, names) = match target {
        Target::Lane(lane) => {
            let assigned = profile
                .as_ref()
                .is_some_and(|p| p.note_target(note) == Some(target));
            let name = if assigned {
                UNASSIGNED.to_owned()
            } else {
                lane.name().to_owned()
            };
            (!assigned, vec![name])
        }
        Target::Kinds(k) => {
            let added = !kinds.includes(k);
            let now = if added {
                kinds.union(k)
            } else {
                kinds.minus(k)
            };
            (added, special_targets(now, extra))
        }
        Target::Extra(i) => {
            let assigned = extra == Some(i);
            let now = (!assigned).then_some(i);
            (!assigned, special_targets(kinds, now))
        }
    };
    if let Some(d) = device_mut(config, ports, port) {
        set_note_targets(d, note, &names);
    }
    added
}

/// 機器の設定で、割り当て先 `target` を叩くノート（特殊な音の組なら、組の種類をすべて持つノート）
fn target_notes(p: &MidiProfile, target: Target) -> Vec<u8> {
    match target {
        Target::Lane(lane) => p.lane_notes().remove(&lane).unwrap_or_default(),
        Target::Extra(i) => p.extra_notes(i),
        Target::Kinds(kinds) => p
            .notes
            .iter()
            .filter(|(_, m)| m.kinds.includes(kinds))
            .map(|(&n, _)| n)
            .collect(),
    }
}

/// キーを、レーンに足す。もうそのレーンに割り当ててあれば外す。足したら `true`
pub fn toggle_key(config: &mut Config, code: KeyCode, lane: DrumLane) -> bool {
    let assigned = keyboard_map(config).contains(&(code, lane));
    set_key(config, code, (!assigned).then_some(lane));
    !assigned
}

/// レーンか特殊な音の割り当てを、今つながっている機器とキーボードからすべて外す。
/// 特殊な音は、ほかの音にも割り当てたノートなら、その音の割り当ては残す
pub fn clear_lane(config: &mut Config, ports: &[PortInfo], target: Target) {
    let profiles = profiles(config, ports);
    for (port, p) in profiles.iter().enumerate() {
        let notes: Vec<(u8, Vec<String>)> = match target {
            Target::Lane(_) => target_notes(p, target)
                .into_iter()
                .map(|n| (n, vec![UNASSIGNED.to_owned()]))
                .collect(),
            // 追加レーンだけ外し、特殊な音の種類は残す
            Target::Extra(i) => p
                .notes
                .iter()
                .filter(|(_, m)| m.extra == Some(i))
                .map(|(&n, m)| (n, special_targets(m.kinds, None)))
                .collect(),
            Target::Kinds(kinds) => p
                .notes
                .iter()
                .filter(|(_, m)| m.kinds.meets(kinds))
                .map(|(&n, m)| (n, special_targets(m.kinds.minus(kinds), m.extra)))
                .collect(),
        };
        if notes.is_empty() {
            continue;
        }
        if let Some(d) = device_mut(config, ports, port) {
            for (note, names) in notes {
                set_note_targets(d, note, &names);
            }
        }
    }
    for (code, l) in keyboard_map(config) {
        if target == Target::Lane(l) {
            set_key(config, code, None);
        }
    }
}

/// 機器の割り当てを出発点に戻す（設定で変えたものを消す）
pub fn reset_device(config: &mut Config, ports: &[PortInfo], port: usize) {
    if let Some(d) = device_mut(config, ports, port) {
        d.notes.clear();
    }
}

/// 割り当てをすべて既定に戻す（機器ごとの変更、前の版の割り当て、キーボードの変更を消す）。
/// 機器の出発点・チャンネル・使うかどうかは残す
pub fn reset_all(config: &mut Config) {
    config.pad_notes.clear();
    config.keys.clear();
    for d in &mut config.midi_devices {
        d.notes.clear();
    }
}

/// キーボードの既定の割り当て（DTX Web Editor と同じ並び。Q は HH オープン）
/// 二度打ちを無視する間の上限（ミリ秒）。速いロールでも同じパッドの間はこれより長い
pub const RETRIGGER_MAX_MS: u8 = 50;

pub const DEFAULT_KEYS: [(KeyCode, DrumLane); 11] = [
    (KeyCode::KeyA, DrumLane::LC),
    (KeyCode::KeyS, DrumLane::HH),
    (KeyCode::KeyQ, DrumLane::HHO),
    (KeyCode::KeyZ, DrumLane::LP),
    (KeyCode::KeyD, DrumLane::SD),
    (KeyCode::KeyG, DrumLane::HT),
    (KeyCode::KeyF, DrumLane::BD),
    (KeyCode::KeyH, DrumLane::LT),
    (KeyCode::KeyJ, DrumLane::FT),
    (KeyCode::KeyK, DrumLane::CY),
    (KeyCode::KeyL, DrumLane::RD),
];

/// 叩くのに割り当てられるキー。演奏中の操作に使うキー（Esc、R、I、矢印、F2、- = [ ] , .）と、
/// 画面の操作に使うキー（Enter、Space、Backspace、Delete、Tab、F1〜F12）は除く
const ASSIGNABLE: &[KeyCode] = &[
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Numpad0,
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad4,
    KeyCode::Numpad5,
    KeyCode::Numpad6,
    KeyCode::Numpad7,
    KeyCode::Numpad8,
    KeyCode::Numpad9,
    KeyCode::NumpadAdd,
    KeyCode::NumpadSubtract,
    KeyCode::NumpadMultiply,
    KeyCode::NumpadDivide,
    KeyCode::NumpadDecimal,
    KeyCode::Semicolon,
    KeyCode::Quote,
    KeyCode::Slash,
    KeyCode::Backslash,
    KeyCode::Backquote,
    KeyCode::IntlRo,
    KeyCode::IntlYen,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::Insert,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::PageUp,
    KeyCode::PageDown,
];

/// 叩くのに割り当てられるキーか
pub fn assignable(code: KeyCode) -> bool {
    ASSIGNABLE.contains(&code)
}

/// 設定のファイルに書くキーの名前
pub fn key_name(code: KeyCode) -> String {
    format!("{code:?}")
}

/// [`key_name`] の逆（割り当てられないキーは `None`）
pub fn parse_key(name: &str) -> Option<KeyCode> {
    ASSIGNABLE.iter().copied().find(|&k| key_name(k) == name)
}

/// 画面に出すキーの名前（KeyZ → Z、Digit1 → 1、Numpad1 → Num1）
pub fn key_label(code: KeyCode) -> String {
    let n = key_name(code);
    if let Some(rest) = n.strip_prefix("Key").or_else(|| n.strip_prefix("Digit")) {
        return rest.to_owned();
    }
    if let Some(rest) = n.strip_prefix("Numpad") {
        return format!("Num{rest}");
    }
    n
}

/// キーボードの割り当て（既定に、設定で変えたものを順に重ねる）
pub fn keyboard_map(config: &Config) -> Vec<(KeyCode, DrumLane)> {
    let mut map = DEFAULT_KEYS.to_vec();
    for b in &config.keys {
        let Some(code) = parse_key(&b.key) else {
            continue;
        };
        map.retain(|(k, _)| *k != code);
        if let Some(lane) = DrumLane::from_name(&b.lane) {
            map.push((code, lane));
        }
    }
    map
}

/// キーをレーンに割り当てる（`None` なら外す）。既定と同じになるなら書かない
pub fn set_key(config: &mut Config, code: KeyCode, lane: Option<DrumLane>) {
    let key = key_name(code);
    config.keys.retain(|b| b.key != key);
    let default = DEFAULT_KEYS
        .iter()
        .find(|(k, _)| *k == code)
        .map(|(_, l)| *l);
    if default != lane {
        config.keys.push(KeyBind {
            key,
            lane: lane.map_or(UNASSIGNED, |l| l.name()).to_owned(),
        });
    }
}

/// レーンを叩く入力 1 つぶん（設定の画面に出す）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaneSource {
    /// 機器の名前（キーボードなら [`KEYBOARD`]）
    pub source: String,
    /// ノート番号かキーの名前
    pub inputs: Vec<String>,
}

/// レーンごとの、叩ける入力（開いている MIDI の機器と、キーボード）
pub fn lane_sources(config: &Config, ports: &[PortInfo]) -> BTreeMap<DrumLane, Vec<LaneSource>> {
    let mut out: BTreeMap<DrumLane, Vec<LaneSource>> = BTreeMap::new();
    for (port, p) in ports.iter().zip(profiles(config, ports)) {
        if !port.open {
            continue;
        }
        for (lane, notes) in p.lane_notes() {
            out.entry(lane).or_default().push(LaneSource {
                source: port.name.clone(),
                inputs: notes.iter().map(u8::to_string).collect(),
            });
        }
    }
    let mut keys: BTreeMap<DrumLane, Vec<String>> = BTreeMap::new();
    for (code, lane) in keyboard_map(config) {
        keys.entry(lane).or_default().push(key_label(code));
    }
    for (lane, inputs) in keys {
        out.entry(lane).or_default().push(LaneSource {
            source: keyboard().to_owned(),
            inputs,
        });
    }
    out
}

/// 特殊な音の追加レーン `lane`（0 が 1 本目）を叩けるパッド（開いている MIDI の機器ごと）
pub fn extra_sources(config: &Config, ports: &[PortInfo], lane: u8) -> Vec<LaneSource> {
    ports
        .iter()
        .zip(profiles(config, ports))
        .filter(|(port, _)| port.open)
        .filter_map(|(port, p)| {
            let notes = target_notes(&p, Target::Extra(lane));
            (!notes.is_empty()).then(|| LaneSource {
                source: port.name.clone(),
                inputs: notes.iter().map(u8::to_string).collect(),
            })
        })
        .collect()
}

/// 特殊な音の組 `kinds` の種類をすべて叩けるパッド（開いている MIDI の機器ごと。設定の画面の「特殊な音すべて」の行）
pub fn kind_set_sources(config: &Config, ports: &[PortInfo], kinds: KindSet) -> Vec<LaneSource> {
    ports
        .iter()
        .zip(profiles(config, ports))
        .filter(|(port, _)| port.open)
        .filter_map(|(port, p)| {
            let notes = target_notes(&p, Target::Kinds(kinds));
            (!notes.is_empty()).then(|| LaneSource {
                source: port.name.clone(),
                inputs: notes.iter().map(u8::to_string).collect(),
            })
        })
        .collect()
}

/// 特殊な音（スプラッシュなど）ごとの、叩けるパッド（開いている MIDI の機器。キーボードでは割り当てない）
pub fn kind_sources(config: &Config, ports: &[PortInfo]) -> BTreeMap<SoundKind, Vec<LaneSource>> {
    let mut out: BTreeMap<SoundKind, Vec<LaneSource>> = BTreeMap::new();
    for (port, p) in ports.iter().zip(profiles(config, ports)) {
        if !port.open {
            continue;
        }
        for (kind, notes) in p.kind_notes() {
            out.entry(kind).or_default().push(LaneSource {
                source: port.name.clone(),
                inputs: notes.iter().map(u8::to_string).collect(),
            });
        }
    }
    out
}

/// どこまで前の入力を設定の画面に出すか
const MONITOR_FOR: Duration = Duration::from_secs(10);

/// 届いた MIDI を見張り、設定の画面に出す最後の打撃と、ログに残す内容を決める。
/// ログは、ポートから最初に届いたものと、割り当ての無いノートなど「効かなかった入力」を種類ごとに 1 回だけ書く
#[derive(Debug, Default)]
pub struct MidiMonitor {
    /// ポートごとの最後のノートオン（説明と届いた時刻）
    last: BTreeMap<usize, (String, Instant)>,
    seen_ports: HashSet<usize>,
    /// ログに書いたもの（ポート、種類、チャンネル、番号）
    logged: HashSet<(usize, u8, u8, u8)>,
}

impl MidiMonitor {
    /// ポートを開き直したら呼ぶ（ポートの番号が変わる）
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// 1 つのメッセージを見る。`profile` はそのポートの割り当て
    pub fn observe(
        &mut self,
        port: usize,
        port_name: &str,
        msg: &MidiMessage,
        profile: Option<&MidiProfile>,
    ) {
        let desc = msg.describe();
        if self.seen_ports.insert(port) {
            log::info!("MIDI from {port_name}: {desc}");
        }
        let accepted = profile.is_some_and(|p| p.channel.is_none_or(|c| c == msg.channel()));
        match *msg {
            MidiMessage::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let lane = profile.and_then(|p| p.note_target(note));
                let soft = profile.is_some_and(|p| velocity < p.min_velocity);
                let result = match (accepted, lane) {
                    (false, _) => "ignored (other channel)".to_owned(),
                    (true, Some(_)) if soft => "ignored (too soft)".to_owned(),
                    (true, Some(l)) => l.name(),
                    (true, None) => "not assigned".to_owned(),
                };
                // 設定の画面に出す文（ログは英語のまま）
                let shown = match (accepted, lane) {
                    (false, _) => {
                        t("Ignored (other channel)", "無視（ほかのチャンネル）").to_owned()
                    }
                    (true, Some(_)) if soft => {
                        t("Ignored (too soft)", "無視（弱すぎる）").to_owned()
                    }
                    (true, Some(l)) => target_label(l),
                    (true, None) => t("Not assigned", "割り当てなし").to_owned(),
                };
                self.last.insert(
                    port,
                    (
                        tf!(
                            "ch{} note {note} velocity {velocity} → {shown}",
                            "ch{} ノート {note} ベロシティ {velocity} → {shown}",
                            channel + 1
                        ),
                        Instant::now(),
                    ),
                );
                let worked = accepted && lane.is_some() && !soft;
                if !worked && self.logged.insert((port, 0x90, channel, note)) {
                    log::info!("MIDI {port_name}: {desc}: {result}");
                }
            }
            MidiMessage::ControlChange {
                channel,
                controller,
                ..
            } => {
                if self.logged.insert((port, 0xB0, channel, controller)) {
                    log::info!("MIDI {port_name}: {desc} (first CC{controller})");
                }
            }
            MidiMessage::PolyAftertouch { channel, .. } => {
                if self.logged.insert((port, 0xA0, channel, 0)) {
                    log::info!("MIDI {port_name}: {desc} (first aftertouch)");
                }
            }
            MidiMessage::NoteOff { .. } => {}
        }
    }

    /// ポートから最後に届いた打撃（しばらく前のものは出さない）
    pub fn last(&self, port: usize) -> Option<&str> {
        self.last
            .get(&port)
            .filter(|(_, at)| at.elapsed() < MONITOR_FOR)
            .map(|(s, _)| s.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, id: &str) -> PortInfo {
        PortInfo {
            name: name.to_owned(),
            id: id.to_owned(),
            open: true,
            error: None,
        }
    }

    fn dev(name: &str, id: &str) -> MidiDevice {
        MidiDevice {
            name: name.to_owned(),
            id: id.to_owned(),
            preset: "gm".to_owned(),
            ..MidiDevice::default()
        }
    }

    #[test]
    fn same_model_twice_is_told_apart_by_id() {
        let devices = [
            dev("Finger Drum Pad", "usb-a"),
            dev("Finger Drum Pad", "usb-b"),
        ];
        // 挿した順が逆でも ID で当てる（Windows は 2 台目の名前に「2- 」が付く）
        let ports = [
            ("Finger Drum Pad", "usb-b"),
            ("2- Finger Drum Pad", "usb-a"),
        ];
        assert_eq!(match_devices(&devices, &ports), vec![Some(1), Some(0)]);
        // ID が変わったら（別の口に挿した）名前で当てる。今ある ID を持つ設定はそのポートに残す
        let ports = [
            ("Finger Drum Pad", "usb-c"),
            ("2- Finger Drum Pad", "usb-a"),
        ];
        assert_eq!(match_devices(&devices, &ports), vec![Some(1), Some(0)]);
        // 知らない機器は設定なし
        let ports = [("TD-27", "x")];
        assert_eq!(match_devices(&devices, &ports), vec![None]);
    }

    #[test]
    fn each_device_keeps_its_own_notes() {
        let mut c = Config::default();
        let ports = [port("Finger Drum Pad", "fgdp"), port("V51", "v51")];
        // 同じノート 38 を、FGDP は LP に、V51 は SD のまま
        assign_note(&mut c, &ports, 0, 38, DrumLane::LP);
        let p = profiles(&c, &ports);
        assert_eq!(p[0].note_lane(38), Some(DrumLane::LP));
        assert_eq!(p[1].note_lane(38), Some(DrumLane::SD));
        // 出発点は名前から：V51 は Roland（リムの 40 は SD のリム）、FGDP は GM
        assert_eq!(c.midi_devices.len(), 1);
        assert_eq!(c.midi_devices[0].preset, "gm");
        assert_eq!(preset_for(None, "V51").name(), "roland-v51");
        // 保存して読み直しても同じ
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(profiles(&back, &ports)[0].note_lane(38), Some(DrumLane::LP));
    }

    #[test]
    fn channel_and_disabled_per_device() {
        let mut c = Config::default();
        let ports = [port("Finger Drum Pad", "fgdp"), port("V51", "v51")];
        device_mut(&mut c, &ports, 0).unwrap().channel = 10;
        device_mut(&mut c, &ports, 0).unwrap().min_velocity = 8;
        device_mut(&mut c, &ports, 0).unwrap().retrigger_ms = 200;
        device_mut(&mut c, &ports, 1).unwrap().disabled = true;
        let p = profiles(&c, &ports);
        assert_eq!(p[0].channel, Some(9));
        assert_eq!(p[0].min_velocity, 8);
        // 二度打ちを無視する間は上限で止める
        assert_eq!(
            p[0].retrigger_guard_us,
            Some(i64::from(RETRIGGER_MAX_MS) * 1000)
        );
        assert_eq!(p[1].min_velocity, 0);
        assert_eq!(p[1].retrigger_guard_us, None);
        assert_eq!(p[1].channel, None);
        assert_eq!(ports_to_open(&c, &port_keys(&ports)), vec![true, false]);
    }

    #[test]
    fn old_pad_notes_are_copied_into_a_new_device() {
        let mut c = Config {
            pad_notes: vec![PadNote {
                note: 3,
                lane: "FT".to_owned(),
            }],
            ..Config::default()
        };
        let ports = [port("Finger Drum Pad", "fgdp"), port("V51", "v51")];
        // 設定の無い機器にも前の割り当てが効く
        assert_eq!(profiles(&c, &ports)[1].note_lane(3), Some(DrumLane::FT));
        assign_note(&mut c, &ports, 0, 7, DrumLane::LT);
        let p = profiles(&c, &ports);
        assert_eq!(p[0].note_lane(3), Some(DrumLane::FT));
        assert_eq!(p[0].note_lane(7), Some(DrumLane::LT));
        // 消すと前の割り当ても消える
        reset_device(&mut c, &ports, 0);
        assert_eq!(profiles(&c, &ports)[0].note_lane(3), None);
    }

    #[test]
    fn clear_lane_removes_it_from_every_input() {
        let mut c = Config::default();
        let ports = [port("Finger Drum Pad", "fgdp"), port("V51", "v51")];
        assign_note(&mut c, &ports, 0, 3, DrumLane::LP);
        set_key(&mut c, KeyCode::KeyX, Some(DrumLane::LP));
        clear_lane(&mut c, &ports, Target::Lane(DrumLane::LP));
        let p = profiles(&c, &ports);
        assert!(
            p.iter()
                .all(|p| !p.lane_notes().contains_key(&DrumLane::LP))
        );
        assert!(keyboard_map(&c).iter().all(|(_, l)| *l != DrumLane::LP));
        // ほかのレーンはそのまま
        assert_eq!(p[1].note_lane(38), Some(DrumLane::SD));
    }

    #[test]
    fn hitting_an_assigned_pad_again_removes_it() {
        let mut c = Config::default();
        let ports = [port("Finger Drum Pad", "fgdp"), port("V51", "v51")];
        // V51（Roland）の 38 は初めからスネア。叩くと外れる
        assert!(!toggle_note(
            &mut c,
            &ports,
            1,
            38,
            Target::Lane(DrumLane::SD)
        ));
        assert_eq!(profiles(&c, &ports)[1].note_lane(38), None);
        assert!(toggle_note(
            &mut c,
            &ports,
            1,
            38,
            Target::Lane(DrumLane::SD)
        ));
        assert_eq!(profiles(&c, &ports)[1].note_lane(38), Some(DrumLane::SD));
        // ほかのレーンのノートなら、このレーンへ移す
        assert!(toggle_note(
            &mut c,
            &ports,
            1,
            48,
            Target::Lane(DrumLane::SD)
        ));
        assert_eq!(profiles(&c, &ports)[1].note_lane(48), Some(DrumLane::SD));
        // キーも同じ
        assert!(!toggle_key(&mut c, KeyCode::KeyD, DrumLane::SD));
        assert!(!keyboard_map(&c).contains(&(KeyCode::KeyD, DrumLane::SD)));
        assert!(toggle_key(&mut c, KeyCode::KeyD, DrumLane::SD));
        assert!(keyboard_map(&c).contains(&(KeyCode::KeyD, DrumLane::SD)));
    }

    #[test]
    fn one_extra_pad_takes_several_special_sounds() {
        use SoundKind::*;
        let mut c = Config::default();
        let ports = [port("V51", "v51")];
        let kinds = |c: &Config| profiles(c, &ports)[0].note_kinds(27);
        // 追加のシンバル（AUX の 27）にスプラッシュ、次にカウベルを足すと、どちらも残る
        assert!(toggle_note(&mut c, &ports, 0, 27, Target::kind(Splash)));
        assert!(toggle_note(&mut c, &ports, 0, 27, Target::kind(Cowbell)));
        let both: KindSet = [Splash, Cowbell].into_iter().collect();
        assert_eq!(kinds(&c), both);
        assert_eq!(c.midi_devices[0].notes.len(), 1);
        assert_eq!(c.midi_devices[0].notes[0].lane, "splash+cowbell");
        // 保存して読み直しても同じ
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(kinds(&back), both);
        // 1 つだけ外せる
        assert!(!toggle_note(&mut c, &ports, 0, 27, Target::kind(Splash)));
        assert_eq!(kinds(&c), KindSet::one(Cowbell));
        // 「特殊な音すべて」は、足りない音をすべて足す。もう一度でまとめて外す
        assert!(toggle_note(
            &mut c,
            &ports,
            0,
            27,
            Target::Kinds(KindSet::ALL)
        ));
        assert_eq!(kinds(&c), KindSet::ALL);
        let all = kind_set_sources(&c, &ports, KindSet::ALL);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].inputs, ["27"]);
        assert_eq!(kind_sources(&c, &ports).len(), SoundKind::ALL.len());
        assert!(!toggle_note(
            &mut c,
            &ports,
            0,
            27,
            Target::Kinds(KindSet::ALL)
        ));
        assert_eq!(profiles(&c, &ports)[0].note_target(27), None);
        // Delete で 1 つの音を外しても、ほかの音は残る
        toggle_note(&mut c, &ports, 0, 27, Target::Kinds(KindSet::ALL));
        clear_lane(&mut c, &ports, Target::kind(China));
        assert_eq!(kinds(&c), KindSet::ALL.minus(KindSet::one(China)));
        // レーンに割り当てると、特殊な音からは外れる
        assert!(toggle_note(
            &mut c,
            &ports,
            0,
            27,
            Target::Lane(DrumLane::CY)
        ));
        assert!(kinds(&c).is_empty());
        assert_eq!(profiles(&c, &ports)[0].note_lane(27), Some(DrumLane::CY));
    }

    #[test]
    fn extra_lane_and_special_sounds_share_one_pad() {
        // 特殊な音すべてに割り当てたパッドを、追加レーン 1 にも足せる（前は片方が外れていた）
        let mut c = Config::default();
        let ports = [port("V51", "v51")];
        let state = |c: &Config| {
            let p = &profiles(c, &ports)[0];
            (p.note_kinds(27), p.note_extra(27))
        };
        assert!(toggle_note(
            &mut c,
            &ports,
            0,
            27,
            Target::Kinds(KindSet::ALL)
        ));
        assert!(toggle_note(&mut c, &ports, 0, 27, Target::Extra(0)));
        assert_eq!(state(&c), (KindSet::ALL, Some(0)));
        assert_eq!(extra_sources(&c, &ports, 0)[0].inputs, ["27"]);
        assert_eq!(kind_set_sources(&c, &ports, KindSet::ALL)[0].inputs, ["27"]);
        // 保存して読み直しても同じ
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(state(&back), (KindSet::ALL, Some(0)));
        // 特殊な音を外しても追加レーンは残り、追加レーンを外しても特殊な音は残る
        assert!(!toggle_note(
            &mut c,
            &ports,
            0,
            27,
            Target::Kinds(KindSet::ALL)
        ));
        assert_eq!(state(&c), (KindSet::EMPTY, Some(0)));
        assert!(toggle_note(
            &mut c,
            &ports,
            0,
            27,
            Target::kind(SoundKind::Splash)
        ));
        assert!(!toggle_note(&mut c, &ports, 0, 27, Target::Extra(0)));
        assert_eq!(state(&c), (KindSet::one(SoundKind::Splash), None));
        // 追加レーン 2 に変えると 1 からは外れる
        toggle_note(&mut c, &ports, 0, 27, Target::Extra(0));
        assert!(toggle_note(&mut c, &ports, 0, 27, Target::Extra(1)));
        assert_eq!(state(&c), (KindSet::one(SoundKind::Splash), Some(1)));
        // Delete で追加レーンを外しても特殊な音は残る。特殊な音の Delete も追加レーンを残す
        clear_lane(&mut c, &ports, Target::Extra(1));
        assert_eq!(state(&c), (KindSet::one(SoundKind::Splash), None));
        toggle_note(&mut c, &ports, 0, 27, Target::Extra(1));
        clear_lane(&mut c, &ports, Target::kind(SoundKind::Splash));
        assert_eq!(state(&c), (KindSet::EMPTY, Some(1)));
        // レーンに割り当てると両方外れる
        toggle_note(&mut c, &ports, 0, 27, Target::kind(SoundKind::China));
        assert!(toggle_note(
            &mut c,
            &ports,
            0,
            27,
            Target::Lane(DrumLane::CY)
        ));
        assert_eq!(state(&c), (KindSet::EMPTY, None));
        assert_eq!(c.midi_devices[0].notes.len(), 1);
    }

    #[test]
    fn keyboard_assignments_layer_on_the_defaults() {
        let mut c = Config::default();
        assert!(keyboard_map(&c).contains(&(KeyCode::KeyZ, DrumLane::LP)));
        // LP を X に足し、Z は外す
        set_key(&mut c, KeyCode::KeyX, Some(DrumLane::LP));
        set_key(&mut c, KeyCode::KeyZ, None);
        let map = keyboard_map(&c);
        assert!(map.contains(&(KeyCode::KeyX, DrumLane::LP)));
        assert!(!map.iter().any(|(k, _)| *k == KeyCode::KeyZ));
        // 既定に戻すと書かない
        set_key(&mut c, KeyCode::KeyZ, Some(DrumLane::LP));
        assert_eq!(c.keys.len(), 1);
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(keyboard_map(&back), keyboard_map(&c));
        // 演奏中の操作のキーは割り当てられない
        assert!(!assignable(KeyCode::KeyR));
        assert!(!assignable(KeyCode::F2));
        assert!(!assignable(KeyCode::Escape));
        assert!(assignable(KeyCode::Space) == ASSIGNABLE.contains(&KeyCode::Space));
        assert_eq!(key_label(KeyCode::KeyZ), "Z");
        assert_eq!(key_label(KeyCode::Numpad1), "Num1");
        assert_eq!(parse_key("KeyX"), Some(KeyCode::KeyX));
        assert_eq!(parse_key("KeyR"), None);
    }

    #[test]
    fn lane_sources_list_each_input() {
        let mut c = Config::default();
        let mut ports = vec![port("Finger Drum Pad", "fgdp"), port("V51", "v51")];
        assign_note(&mut c, &ports, 0, 3, DrumLane::LP);
        let s = lane_sources(&c, &ports);
        let lp = &s[&DrumLane::LP];
        assert_eq!(lp[0].source, "Finger Drum Pad");
        assert!(lp[0].inputs.contains(&"3".to_owned()));
        assert_eq!(lp[1].source, "V51");
        assert_eq!(lp.last().unwrap().source, keyboard());
        assert_eq!(lp.last().unwrap().inputs, vec!["Z".to_owned()]);
        // 開いていない機器は出さない
        ports[0].open = false;
        let s = lane_sources(&c, &ports);
        assert!(
            s[&DrumLane::LP]
                .iter()
                .all(|l| l.source != "Finger Drum Pad")
        );
    }

    #[test]
    fn monitor_shows_the_last_hit_and_its_lane() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let mut m = MidiMonitor::default();
        let p = MidiProfile::general_midi();
        let on = |note| MidiMessage::NoteOn {
            channel: 9,
            note,
            velocity: 100,
        };
        m.observe(0, "Pad", &on(38), Some(&p));
        assert_eq!(m.last(0), Some("ch10 ノート 38 ベロシティ 100 → スネア"));
        m.observe(0, "Pad", &on(3), Some(&p));
        assert_eq!(
            m.last(0),
            Some("ch10 ノート 3 ベロシティ 100 → 割り当てなし")
        );
        let mut only1 = p.clone();
        only1.channel = Some(0);
        m.observe(1, "Pad2", &on(38), Some(&only1));
        assert_eq!(
            m.last(1),
            Some("ch10 ノート 38 ベロシティ 100 → 無視（ほかのチャンネル）")
        );
        let mut strong = p.clone();
        strong.min_velocity = 110;
        m.observe(1, "Pad2", &on(38), Some(&strong));
        assert_eq!(
            m.last(1),
            Some("ch10 ノート 38 ベロシティ 100 → 無視（弱すぎる）")
        );
        assert_eq!(m.last(2), None);
    }
}
