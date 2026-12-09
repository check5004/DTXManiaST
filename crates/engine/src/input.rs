//! 電子ドラムの入力。MIDI のメッセージを読み、パッドと叩き方、譜面のレーンにそろえる。
//!
//! 上流は MIDI のノートオンとベロシティしか読まないが、ここでは次も扱う。
//! - ハイハットの開き具合（CC4）。叩いた瞬間の値を打撃に添え、開閉の決め方にも使える
//! - ヘッド・リム・クロススティック、シンバルのボウ・エッジ・ベル
//! - シンバルのチョーク（ポリフォニック・アフタータッチ）
//! - 弱すぎる入力（クロストーク）と、同じパッドの短すぎる連打（二重トリガー）を捨てる
//!
//! 割り当て（[`MidiProfile`]）は入力機器（MIDI のポート）ごとに 1 つ持つ。チャンネルは既定ではすべて受け、
//! 機器ごとに 1 つのチャンネルに絞ることもできる。同じチャンネルで送る機器どうしも、ポートで見分ける。

use std::collections::BTreeMap;

use dtx::{DrumLane, KindSet, SoundKind};
use i18n::t;

use crate::drum_models::{self, DrumModel, Hh};

/// MIDI のメッセージ（ドラムに要るものだけ）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiMessage {
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        note: u8,
    },
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    PolyAftertouch {
        channel: u8,
        note: u8,
        pressure: u8,
    },
}

impl MidiMessage {
    /// 1 つのメッセージのバイト列を読む。ドラムに関係ないものは `None`
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (&status, data) = bytes.split_first()?;
        let channel = status & 0x0F;
        let d = |i: usize| data.get(i).copied().filter(|b| *b < 0x80);
        match status & 0xF0 {
            0x90 => {
                let (note, velocity) = (d(0)?, d(1)?);
                // ベロシティ 0 のノートオンはノートオフ
                Some(if velocity == 0 {
                    Self::NoteOff { channel, note }
                } else {
                    Self::NoteOn {
                        channel,
                        note,
                        velocity,
                    }
                })
            }
            0x80 => Some(Self::NoteOff {
                channel,
                note: d(0)?,
            }),
            0xA0 => Some(Self::PolyAftertouch {
                channel,
                note: d(0)?,
                pressure: d(1)?,
            }),
            0xB0 => Some(Self::ControlChange {
                channel,
                controller: d(0)?,
                value: d(1)?,
            }),
            _ => None,
        }
    }

    /// バイト列に入っているメッセージをすべて読む。OS によっては 1 回に複数のメッセージが届き、
    /// ランニングステータス（2 つめから状態のバイトを省く書き方）も使われる。
    /// クロックなどのリアルタイムのメッセージ（0xF8〜）とシステムエクスクルーシブは読み飛ばす
    pub fn parse_all(bytes: &[u8]) -> Vec<Self> {
        let mut out = Vec::new();
        let mut running: Option<u8> = None;
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b >= 0xF8 {
                i += 1;
                continue;
            }
            if b >= 0xF0 {
                // システムのメッセージはランニングステータスを打ち切る。続くデータのバイトは読み飛ばす
                running = None;
                i += 1;
                while i < bytes.len() && bytes[i] < 0x80 {
                    i += 1;
                }
                continue;
            }
            let (status, start) = if b >= 0x80 {
                (b, i + 1)
            } else if let Some(s) = running {
                (s, i)
            } else {
                // 状態のわからないデータのバイト
                i += 1;
                continue;
            };
            let len = match status & 0xF0 {
                0xC0 | 0xD0 => 1,
                _ => 2,
            };
            let data: Vec<u8> = bytes[start..]
                .iter()
                .copied()
                .filter(|&d| d < 0xF8)
                .take(len)
                .collect();
            if data.len() < len {
                break;
            }
            if let Some(at) = data.iter().position(|&d| d >= 0x80) {
                // 途中で次の状態のバイトが来た（壊れたメッセージ）。そこから読み直す
                running = None;
                i = start + at;
                continue;
            }
            let mut msg = vec![status];
            msg.extend_from_slice(&data);
            if let Some(m) = Self::parse(&msg) {
                out.push(m);
            }
            running = Some(status);
            // 間にリアルタイムのバイトがあれば、その分も進める
            let mut taken = 0;
            i = start;
            while taken < len {
                if bytes[i] < 0xF8 {
                    taken += 1;
                }
                i += 1;
            }
        }
        out
    }

    /// チャンネル（0〜15。画面に出すときは 1 を足す）
    pub fn channel(&self) -> u8 {
        match *self {
            Self::NoteOn { channel, .. }
            | Self::NoteOff { channel, .. }
            | Self::ControlChange { channel, .. }
            | Self::PolyAftertouch { channel, .. } => channel,
        }
    }

    /// ログと設定の画面に出す短い説明（チャンネルは 1〜16）
    pub fn describe(&self) -> String {
        match *self {
            Self::NoteOn {
                channel,
                note,
                velocity,
            } => format!("ch{} note {note} vel {velocity}", channel + 1),
            Self::NoteOff { channel, note } => format!("ch{} note {note} off", channel + 1),
            Self::ControlChange {
                channel,
                controller,
                value,
            } => format!("ch{} CC{controller} = {value}", channel + 1),
            Self::PolyAftertouch {
                channel,
                note,
                pressure,
            } => format!("ch{} aftertouch {note} = {pressure}", channel + 1),
        }
    }
}

/// 割り当ての出発点（機器ごとに選べる）
#[derive(Debug, Clone, Copy, Default)]
pub enum Preset {
    /// 電子ドラムの機種の工場出荷のノート番号（[`drum_models`]）
    Model(&'static DrumModel),
    /// General MIDI のドラムの番号（多くの機器の既定）
    #[default]
    GeneralMidi,
    /// 何も割り当てない（すべて自分で割り当てる）
    Empty,
}

impl PartialEq for Preset {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
    }
}

impl Eq for Preset {}

impl Preset {
    /// どの Roland の機種か分からないときの既定（前のバージョンの「Roland」）
    pub const ROLAND: Preset = Preset::Model(&drum_models::ROLAND);

    /// 選べるものすべて（機種、General MIDI、なしの順）
    pub fn all() -> Vec<Preset> {
        drum_models::MODELS
            .iter()
            .map(|&m| Self::Model(m))
            .chain([Self::GeneralMidi, Self::Empty])
            .collect()
    }

    /// 設定のファイルに書く名前
    pub fn name(self) -> &'static str {
        match self {
            Self::Model(m) => m.key,
            Self::GeneralMidi => "gm",
            Self::Empty => "empty",
        }
    }

    /// [`Preset::name`] の逆
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "gm" => Some(Self::GeneralMidi),
            "empty" => Some(Self::Empty),
            _ => drum_models::by_key(name).map(Self::Model),
        }
    }

    /// 画面に出す名前
    pub fn label(self) -> String {
        match self {
            Self::Model(m) => m.label(),
            Self::GeneralMidi => "General MIDI".to_owned(),
            Self::Empty => t("None", "なし").to_owned(),
        }
    }

    /// 機種（General MIDI・なしは `None`）
    pub fn model(self) -> Option<&'static DrumModel> {
        match self {
            Self::Model(m) => Some(m),
            _ => None,
        }
    }

    /// 実機で確かめていない機種（画面で BETA の印を付ける）
    pub fn beta(self) -> bool {
        self.model().is_some_and(DrumModel::beta)
    }

    /// ポートの名前から出発点を選ぶ。分かる機種があればその機種、Roland の電子ドラムらしい名前なら Roland、ほかは GM
    pub fn detect(port_name: &str) -> Self {
        drum_models::detect(port_name).map_or(Self::GeneralMidi, Self::Model)
    }

    /// 設定に書いた出発点を、ポートの名前で細かくする。前のバージョンの「Roland」（どの機種か分からない）のままで、
    /// ポートの名前から Roland の機種が分かれば、その機種にする（割り当ては同じで、名前と BETA の印だけが変わる）
    pub fn refine(self, port_name: &str) -> Self {
        match (self, drum_models::detect(port_name)) {
            (Self::Model(m), Some(found))
                if m.key == drum_models::ROLAND.key && found.maker == m.maker =>
            {
                Self::Model(found)
            }
            _ => self,
        }
    }

    pub fn profile(self) -> MidiProfile {
        match self {
            Self::Model(m) => MidiProfile::from_model(m),
            Self::GeneralMidi => MidiProfile::general_midi(),
            Self::Empty => MidiProfile::empty(),
        }
    }
}

/// 物理的なパッド
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Pad {
    Kick,
    /// 左のキック（ツインペダルの左を別のパッドで受けるときなど。左バスドラム）
    LeftKick,
    Snare,
    Tom1,
    Tom2,
    Tom3,
    Tom4,
    HiHat,
    HiHatPedal,
    Crash1,
    Crash2,
    Ride,
    Aux,
}

/// 叩き方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Articulation {
    Head,
    Rim,
    CrossStick,
    /// シンバルの面（ハイハットはボウ）
    Bow,
    Edge,
    Bell,
}

impl Articulation {
    pub const ALL: [Articulation; 6] = [
        Self::Head,
        Self::Rim,
        Self::CrossStick,
        Self::Bow,
        Self::Edge,
        Self::Bell,
    ];

    /// 記録に書く名前
    pub fn name(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Rim => "rim",
            Self::CrossStick => "cross_stick",
            Self::Bow => "bow",
            Self::Edge => "edge",
            Self::Bell => "bell",
        }
    }

    /// [`Articulation::name`] の逆
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// ハイハットの開閉の決め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HiHatMode {
    /// モジュールが送るノート番号（オープン / クローズ）で決める
    #[default]
    Note,
    /// 叩いた瞬間のペダルの値（CC4）で決める
    Pedal { closed_at: u8 },
}

/// ノート番号 1 つの意味
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteMapping {
    pub pad: Pad,
    pub articulation: Articulation,
    /// ハイハットのノートが「オープン」を表すか（ノートで開閉を決めるとき使う）
    pub hh_open: bool,
    /// ハイハットの半開きだけに使うノート（HH と HHO のどちらの音符も取れる）
    pub hh_half: bool,
    /// ドラムのレーンに無い音（スプラッシュなど）のパッドとして割り当てた種類（空ならレーンのパッド）。
    /// そのパッドは、この組の種類の音符だけをどのレーンでも取る（[`Target::Kinds`]）。
    /// 追加のパッド 1 枚に、スプラッシュもカウベルもまとめて割り当てられる
    pub kinds: KindSet,
    /// 特殊な音の追加レーン（0 が 1 本目）のパッドとして割り当てた（[`Target::Extra`]）。
    /// 叩くと、その曲でそのレーンに出している種類の音符を取る。`kinds` と一緒に持てる（どちらの音符も取る）
    pub extra: Option<u8>,
}

/// 割り当て先: 譜面のレーンか、ドラムのレーンに無い音の種類（スプラッシュに使う追加のシンバルなど）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    Lane(DrumLane),
    /// ドラムのレーンに無い音の種類。1 つか、いくつも（追加のパッド 1 枚で、スプラッシュもカウベルも叩くとき）
    Kinds(KindSet),
    /// 特殊な音の追加レーン（0 が 1 本目）。どの種類を取るかは曲ごとに決まる（その曲でそのレーンに出す種類）
    Extra(u8),
}

/// 特殊な音の追加レーンの数（[`Target::Extra`]）
pub const EXTRA_TARGETS: u8 = 2;

impl Target {
    /// 種類 1 つ
    pub fn kind(kind: SoundKind) -> Self {
        Self::Kinds(KindSet::one(kind))
    }

    /// 設定のファイルに書く名前（レーンは `HH`、種類は `splash`、いくつもなら `splash+cowbell`、
    /// 追加レーンは `extra1`・`extra2`）
    pub fn name(self) -> String {
        match self {
            Self::Lane(l) => l.name().to_owned(),
            Self::Kinds(k) => k.key(),
            Self::Extra(i) => format!("extra{}", i + 1),
        }
    }

    /// [`Target::name`] の逆
    pub fn from_name(name: &str) -> Option<Self> {
        if let Some(n) = name.strip_prefix("extra") {
            return n
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=EXTRA_TARGETS).contains(n))
                .map(|n| Self::Extra(n - 1));
        }
        DrumLane::from_name(name)
            .map(Self::Lane)
            .or_else(|| KindSet::from_key(name).map(Self::Kinds))
    }
}

/// 電子ドラム 1 台ぶんの設定
#[derive(Debug, Clone, PartialEq)]
pub struct MidiProfile {
    pub name: String,
    pub notes: BTreeMap<u8, NoteMapping>,
    pub hi_hat: HiHatMode,
    /// これより弱い打撃は捨てる（クロストーク対策）。0 なら捨てない
    pub min_velocity: u8,
    /// 同じパッドがこれより短い間隔で鳴ったら捨てる（二重トリガー対策）。`None` なら捨てない
    pub retrigger_guard_us: Option<i64>,
    /// ハイハットの開き具合を表すコントロールチェンジの番号
    pub hh_pedal_cc: u8,
    /// このチャンネル（0〜15）だけ受ける。`None` ならすべて受ける
    pub channel: Option<u8>,
    /// シンバルのポリフォニック・アフタータッチをチョーク（握って止めた）と読む。
    /// Roland はチョークにだけ送るが、叩くたびに減っていく圧を送り続ける機器（YAMAHA FGDP など）もある
    pub choke_by_aftertouch: bool,
}

impl MidiProfile {
    /// Roland V-Drums の工場出荷時のノート番号（[`drum_models::ROLAND`]）。
    /// 機種やキットの設定で変わることがあるので、実機の MIDI モニターで確かめて直せるようにする
    pub fn roland_vdrums() -> Self {
        Self::from_model(&drum_models::ROLAND)
    }

    /// 機種の工場出荷時のノート番号
    pub fn from_model(m: &DrumModel) -> Self {
        let mut p = Self::empty();
        p.name = m.label();
        for z in m.zones {
            p.notes.insert(
                z.note,
                NoteMapping {
                    pad: z.pad,
                    articulation: z.articulation,
                    hh_open: z.hh != Hh::Closed,
                    hh_half: z.hh == Hh::Half,
                    kinds: KindSet::EMPTY,
                    extra: None,
                },
            );
        }
        p.hh_pedal_cc = m.hh_pedal_cc;
        p.choke_by_aftertouch = m.choke_by_aftertouch;
        p
    }

    /// 何も割り当てない
    pub fn empty() -> Self {
        Self {
            name: "None".to_owned(),
            notes: BTreeMap::new(),
            hi_hat: HiHatMode::Note,
            min_velocity: 0,
            retrigger_guard_us: None,
            hh_pedal_cc: 4,
            channel: None,
            choke_by_aftertouch: false,
        }
    }

    /// General MIDI のドラムの番号（GM の打楽器の表のうち、ドラムセットのもの）
    pub fn general_midi() -> Self {
        use Articulation::*;
        use Pad::*;
        let mut p = Self::empty();
        p.name = "General MIDI".to_owned();
        for (note, pad, articulation, hh_open) in [
            (35, Kick, Head, false),
            (36, Kick, Head, false),
            (37, Snare, CrossStick, false),
            (38, Snare, Head, false),
            (40, Snare, Rim, false),
            (41, Tom4, Head, false),
            (43, Tom3, Head, false),
            (45, Tom2, Head, false),
            (47, Tom2, Head, false),
            (48, Tom1, Head, false),
            (50, Tom1, Head, false),
            (42, HiHat, Bow, false),
            (46, HiHat, Bow, true),
            (44, HiHatPedal, Head, false),
            (49, Crash1, Bow, false),
            (55, Crash1, Bow, false),
            (57, Crash2, Bow, false),
            (52, Crash2, Bow, false),
            (51, Ride, Bow, false),
            (59, Ride, Edge, false),
            (53, Ride, Bell, false),
        ] {
            p.notes.insert(
                note,
                NoteMapping {
                    pad,
                    articulation,
                    hh_open,
                    hh_half: false,
                    kinds: KindSet::EMPTY,
                    extra: None,
                },
            );
        }
        p
    }
}

impl MidiProfile {
    /// DTXManiaNX の Config.ini のパッドの割り当て（ノート番号 → レーン）を重ねる。
    /// NX で遊べていた割り当てをそのまま使えるようにする。
    /// すでに同じレーンになるノートはそのまま（リムやエッジ、ハイハットの開き具合の区別を残す）。
    /// 違うレーンになるノートと、知らないノートは NX に合わせる
    pub fn apply_lanes(&mut self, notes: &[(u8, DrumLane)]) {
        use Articulation::*;
        for &(note, lane) in notes {
            if let Some(m) = self.notes.get(&note).filter(|m| m.kinds.is_empty()) {
                let same = match m.pad {
                    Pad::HiHat => matches!(lane, DrumLane::HH | DrumLane::HHO),
                    pad => pad_lane(pad) == Some(lane),
                };
                if same {
                    continue;
                }
            }
            let (pad, articulation, hh_open) = match lane {
                DrumLane::HH => (Pad::HiHat, Bow, false),
                DrumLane::HHO => (Pad::HiHat, Bow, true),
                DrumLane::SD => (Pad::Snare, Head, false),
                DrumLane::BD => (Pad::Kick, Head, false),
                DrumLane::HT => (Pad::Tom1, Head, false),
                DrumLane::LT => (Pad::Tom2, Head, false),
                DrumLane::FT => (Pad::Tom3, Head, false),
                DrumLane::CY => (Pad::Crash2, Bow, false),
                DrumLane::RD => (Pad::Ride, Bow, false),
                DrumLane::LC => (Pad::Crash1, Bow, false),
                DrumLane::LP => (Pad::HiHatPedal, Head, false),
                DrumLane::LBD => (Pad::LeftKick, Head, false),
            };
            self.notes.insert(
                note,
                NoteMapping {
                    pad,
                    articulation,
                    hh_open,
                    hh_half: false,
                    kinds: KindSet::EMPTY,
                    extra: None,
                },
            );
        }
    }
}

impl MidiProfile {
    /// 設定で変えた割り当てを順に重ねる（`None` は外す）
    pub fn apply_overrides(&mut self, overrides: &[(u8, Option<Target>)]) {
        for &(note, target) in overrides {
            match target {
                Some(Target::Lane(lane)) => self.apply_lanes(&[(note, lane)]),
                Some(Target::Kinds(kinds)) => self.apply_kinds(note, kinds),
                Some(Target::Extra(i)) => self.apply_extra(note, i),
                None => self.unassign([note]),
            }
        }
    }

    /// ノートを、ドラムのレーンに無い音の種類のパッドにする（スプラッシュに使う追加のシンバルなど）。
    /// レーンの割り当てとほかの種類は消す。追加レーンの割り当て（[`MidiProfile::apply_extra`]）は残す。
    /// 叩くと、`kinds` の種類の音符だけをどのレーンでも取る。`kinds` が空なら種類の割り当てを外す
    pub fn apply_kinds(&mut self, note: u8, kinds: KindSet) {
        let extra = self.notes.get(&note).and_then(|m| m.extra);
        if kinds.is_empty() && extra.is_none() {
            self.unassign([note]);
            return;
        }
        self.notes.insert(note, Self::special(kinds, extra));
    }

    /// ノートを、特殊な音の追加レーン `lane`（0 が 1 本目）のパッドにする。レーンの割り当ては消す。
    /// 特殊な音の種類の割り当て（[`MidiProfile::apply_kinds`]）は残す（1 枚のパッドで、種類も追加レーンも取る）
    pub fn apply_extra(&mut self, note: u8, lane: u8) {
        let kinds = self.note_kinds(note);
        self.notes.insert(note, Self::special(kinds, Some(lane)));
    }

    /// 特殊な音（種類・追加レーン）のパッドの割り当て
    fn special(kinds: KindSet, extra: Option<u8>) -> NoteMapping {
        NoteMapping {
            pad: Pad::Aux,
            articulation: Articulation::Head,
            hh_open: false,
            hh_half: false,
            kinds,
            extra,
        }
    }

    /// ノートを割り当てた追加レーン（0 が 1 本目。追加レーンのパッドでなければ `None`）
    pub fn note_extra(&self, note: u8) -> Option<u8> {
        self.notes.get(&note).and_then(|m| m.extra)
    }

    /// 追加レーン `lane` のパッドにしたノート番号（設定の画面に出す）
    pub fn extra_notes(&self, lane: u8) -> Vec<u8> {
        self.notes
            .iter()
            .filter(|(_, m)| m.extra == Some(lane))
            .map(|(&n, _)| n)
            .collect()
    }

    /// 種類ごとのノート番号（設定の画面に出す）
    pub fn kind_notes(&self) -> BTreeMap<SoundKind, Vec<u8>> {
        let mut out: BTreeMap<SoundKind, Vec<u8>> = BTreeMap::new();
        for (&note, m) in &self.notes {
            for k in m.kinds.iter() {
                out.entry(k).or_default().push(note);
            }
        }
        out
    }

    /// ノートの割り当てを外す（叩いても何も起きなくなる）
    pub fn unassign(&mut self, notes: impl IntoIterator<Item = u8>) {
        for note in notes {
            self.notes.remove(&note);
        }
    }

    /// ノートの割り当て先（レーンか、スプラッシュなどの特殊な音）。割り当てが無ければ `None`。
    /// 特殊な音の種類と追加レーンの両方を割り当てたノートは種類（追加レーンは [`MidiProfile::note_extra`]）
    pub fn note_target(&self, note: u8) -> Option<Target> {
        let kinds = self.note_kinds(note);
        if !kinds.is_empty() {
            return Some(Target::Kinds(kinds));
        }
        match self.notes.get(&note).and_then(|m| m.extra) {
            Some(i) => Some(Target::Extra(i)),
            None => self.note_lane(note).map(Target::Lane),
        }
    }

    /// ノートを割り当てた特殊な音の種類（レーンのパッドか、割り当てが無ければ空）
    pub fn note_kinds(&self, note: u8) -> KindSet {
        self.notes.get(&note).map_or(KindSet::EMPTY, |m| m.kinds)
    }

    /// ノートのレーン（割り当てが無いか、レーンの無いパッドなら `None`）。ハイハットはノートの開閉で決める
    pub fn note_lane(&self, note: u8) -> Option<DrumLane> {
        let m = self.notes.get(&note)?;
        if !m.kinds.is_empty() || m.extra.is_some() {
            return None;
        }
        match m.pad {
            Pad::HiHat if m.hh_open => Some(DrumLane::HHO),
            Pad::HiHat => Some(DrumLane::HH),
            pad => pad_lane(pad),
        }
    }

    /// レーンごとのノート番号（設定の画面に出す）。ハイハットは「オープン」を表すノートを HHO にする
    pub fn lane_notes(&self) -> BTreeMap<DrumLane, Vec<u8>> {
        let mut out: BTreeMap<DrumLane, Vec<u8>> = BTreeMap::new();
        for &note in self.notes.keys() {
            if let Some(lane) = self.note_lane(note) {
                out.entry(lane).or_default().push(note);
            }
        }
        out
    }
}

/// ハイハット以外のパッドのレーン
fn pad_lane(pad: Pad) -> Option<DrumLane> {
    Some(match pad {
        Pad::Kick => DrumLane::BD,
        Pad::LeftKick => DrumLane::LBD,
        Pad::Snare => DrumLane::SD,
        Pad::Tom1 => DrumLane::HT,
        Pad::Tom2 => DrumLane::LT,
        Pad::Tom3 | Pad::Tom4 => DrumLane::FT,
        Pad::HiHatPedal => DrumLane::LP,
        Pad::Crash1 => DrumLane::LC,
        Pad::Crash2 => DrumLane::CY,
        Pad::Ride => DrumLane::RD,
        Pad::HiHat | Pad::Aux => return None,
    })
}

/// そろえた入力
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    /// 叩いた
    Hit {
        host_us: i64,
        /// 譜面のレーン（割り当てが無いパッドと、種類のパッドは `None`。記録には残せる）
        lane: Option<DrumLane>,
        /// ドラムのレーンに無い音の種類のパッド（[`Target::Kinds`]）なら、その種類（ほかは空）
        kinds: KindSet,
        /// 特殊な音の追加レーンのパッド（[`Target::Extra`]）なら、そのレーン（0 が 1 本目）
        extra: Option<u8>,
        pad: Pad,
        articulation: Articulation,
        velocity: u8,
        /// 叩いた瞬間のハイハットの開き具合（0 = 開き切り、127 = 閉じ切り）。まだ届いていなければ `None`
        hh_pedal: Option<u8>,
        /// ハイハットを半開きで叩いた（開き切りでも閉じ切りでもない。[`Normalizer::half_open`]）。
        /// 音源は開いたか閉じたかを決めて送るが、どちらのつもりかはわからないので、判定は HH と HHO の両方で取れる
        half_open: bool,
    },
    /// シンバルを握って止めた（チョーク）。握り始めたときだけ（面とふちの 2 つのノートから届いても、
    /// 離すまで 1 回）
    Choke {
        host_us: i64,
        pad: Pad,
        /// 握ったパッドのレーン（種類と追加レーンのパッドは `None`）
        lane: Option<DrumLane>,
        /// ドラムのレーンに無い音の種類のパッド（[`Target::Kinds`]）なら、その種類（ほかは空）
        kinds: KindSet,
        /// 特殊な音の追加レーンのパッド（[`Target::Extra`]）なら、そのレーン（0 が 1 本目）
        extra: Option<u8>,
    },
    /// ハイハットのペダルが動いた
    HiHatPedal { host_us: i64, value: u8 },
}

/// 半開きを決めるのに要る、ペダルの値の幅（いちばん開いた所といちばん閉じた所の差）。
/// これより狭ければ、まだ開き切りも閉じ切りも見ていないとみなす
const MIN_PEDAL_SPAN: u8 = 64;

/// ハイハットのペダルを踏んでいるか。演奏の画面で、踏んでいる間は左ペダルの絵を沈めたままにするのに使う
/// （判定には使わない）。
///
/// 閉じた側の 1/4 に入ったら踏んだ、半分より開いたら離したとする。間で足が揺れても絵がちらつかない。
/// 値の両はしは [`Normalizer::half_open`] と同じく、この機器から届いた値のいちばん開いた所と閉じた所。
/// まだ両はしを見ていなければ（幅が [`MIN_PEDAL_SPAN`] より狭い）、0〜127 とする
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PedalHold {
    range: Option<(u8, u8)>,
    down: bool,
}

impl PedalHold {
    /// ペダルの値（0 = 開き切り、127 = 閉じ切り）を受け取り、踏んでいるかを返す
    pub fn feed(&mut self, value: u8) -> bool {
        let (lo, hi) = match self.range {
            Some((lo, hi)) => (lo.min(value), hi.max(value)),
            None => (value, value),
        };
        self.range = Some((lo, hi));
        let (lo, hi) = if hi - lo >= MIN_PEDAL_SPAN {
            (u16::from(lo), u16::from(hi))
        } else {
            (0, 127)
        };
        // 両はしから数えて n/4 の所
        let at = |n: u16| lo + (hi - lo) * n / 4;
        let v = u16::from(value);
        if self.down {
            self.down = v >= at(2);
        } else {
            self.down = v >= at(3);
        }
        self.down
    }

    pub fn down(&self) -> bool {
        self.down
    }
}

/// MIDI のメッセージを順に受け取り、[`InputEvent`] にする
#[derive(Debug, Clone)]
pub struct Normalizer {
    profile: MidiProfile,
    hh_pedal: Option<u8>,
    /// この機器から届いたペダルの値の、いちばん小さい値（開いた所）と大きい値（閉じた所）
    pedal_range: Option<(u8, u8)>,
    last_hit_us: BTreeMap<Pad, i64>,
    /// いま握っているシンバル（パッドと、種類・追加レーンのパッドならその割り当て）
    gripped: Vec<(Pad, KindSet, Option<u8>)>,
}

impl Normalizer {
    pub fn new(profile: MidiProfile) -> Self {
        Self {
            profile,
            hh_pedal: None,
            pedal_range: None,
            last_hit_us: BTreeMap::new(),
            gripped: Vec::new(),
        }
    }

    /// ペダルの値 `v` が半開きか。音源によってペダルの値の幅は違う（閉じても 127 まで行かないものもある）ので、
    /// この機器から届いた値のいちばん開いた所といちばん閉じた所を両はしとし、両はしから幅の 1/8 より内側を半開きとする。
    /// まだ両はしを見ていなければ（幅が [`MIN_PEDAL_SPAN`] より狭い）、半開きとはしない
    pub fn half_open(&self, v: u8) -> bool {
        let Some((lo, hi)) = self.pedal_range else {
            return false;
        };
        let span = hi - lo;
        if span < MIN_PEDAL_SPAN {
            return false;
        }
        let edge = span / 8;
        v > lo + edge && v < hi - edge
    }

    pub fn profile(&self) -> &MidiProfile {
        &self.profile
    }

    /// `host_us` は叩いた瞬間のホスト時刻（`clock::MidiTimestampMapper` で直したもの）
    pub fn feed(&mut self, msg: MidiMessage, host_us: i64) -> Option<InputEvent> {
        if !self.accepts(&msg) {
            return None;
        }
        match msg {
            MidiMessage::ControlChange {
                controller, value, ..
            } if controller == self.profile.hh_pedal_cc => {
                self.hh_pedal = Some(value);
                self.pedal_range = Some(match self.pedal_range {
                    Some((lo, hi)) => (lo.min(value), hi.max(value)),
                    None => (value, value),
                });
                Some(InputEvent::HiHatPedal { host_us, value })
            }
            MidiMessage::PolyAftertouch { note, pressure, .. } => {
                if !self.profile.choke_by_aftertouch {
                    return None;
                }
                let m = *self.profile.notes.get(&note)?;
                // シンバルのパッドと、特殊な音（スプラッシュなど）のパッド
                let special = !m.kinds.is_empty() || m.extra.is_some();
                if !special && !matches!(m.pad, Pad::Crash1 | Pad::Crash2 | Pad::Ride | Pad::HiHat)
                {
                    return None;
                }
                // 握ると 127（デジタルのパッドは握り方で 1〜127）、離すと 0。面とふちのノートの両方に届くので、
                // 0 から上がったときだけ握ったとする
                let key = (m.pad, m.kinds, m.extra);
                if pressure == 0 {
                    self.gripped.retain(|k| *k != key);
                    return None;
                }
                if self.gripped.contains(&key) {
                    return None;
                }
                self.gripped.push(key);
                Some(InputEvent::Choke {
                    host_us,
                    pad: m.pad,
                    lane: if special { None } else { self.lane_for(m) },
                    kinds: m.kinds,
                    extra: m.extra,
                })
            }
            MidiMessage::NoteOn { note, velocity, .. } => {
                let m = *self.profile.notes.get(&note)?;
                if velocity < self.profile.min_velocity {
                    return None;
                }
                if let Some(guard) = self.profile.retrigger_guard_us
                    && self
                        .last_hit_us
                        .get(&m.pad)
                        .is_some_and(|&last| host_us - last < guard)
                {
                    return None;
                }
                self.last_hit_us.insert(m.pad, host_us);
                Some(InputEvent::Hit {
                    host_us,
                    lane: if m.kinds.is_empty() && m.extra.is_none() {
                        self.lane_for(m)
                    } else {
                        None
                    },
                    kinds: m.kinds,
                    extra: m.extra,
                    pad: m.pad,
                    articulation: m.articulation,
                    velocity,
                    hh_pedal: self.hh_pedal,
                    half_open: m.pad == Pad::HiHat
                        && (m.hh_half || self.hh_pedal.is_some_and(|v| self.half_open(v))),
                })
            }
            _ => None,
        }
    }

    /// `msg` がこの機器のハイハットのペダルの値なら、その値
    pub fn pedal_value(&self, msg: &MidiMessage) -> Option<u8> {
        match *msg {
            MidiMessage::ControlChange {
                controller, value, ..
            } if controller == self.profile.hh_pedal_cc && self.accepts(msg) => Some(value),
            _ => None,
        }
    }

    /// この機器のチャンネルの絞り込みに合うか
    pub fn accepts(&self, msg: &MidiMessage) -> bool {
        self.profile.channel.is_none_or(|ch| ch == msg.channel())
    }

    fn lane_for(&self, m: NoteMapping) -> Option<DrumLane> {
        Some(match m.pad {
            Pad::HiHat => {
                let open = match self.profile.hi_hat {
                    HiHatMode::Note => m.hh_open,
                    // ペダルの値がまだ届いていなければ、ノート番号に従う
                    HiHatMode::Pedal { closed_at } => {
                        self.hh_pedal.map_or(m.hh_open, |v| v < closed_at)
                    }
                };
                if open { DrumLane::HHO } else { DrumLane::HH }
            }
            pad => return pad_lane(pad),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nx_lanes_override_only_what_differs() {
        let mut p = MidiProfile::roland_vdrums();
        p.apply_lanes(&[
            (36, DrumLane::BD),
            (40, DrumLane::SD),
            (46, DrumLane::HH),
            (49, DrumLane::CY),
            (60, DrumLane::SD),
            (35, DrumLane::LBD),
        ]);
        // 同じレーンになるものは元のまま（スネアのリム、ハイハットの開き）
        assert_eq!(p.notes[&40].articulation, Articulation::Rim);
        assert!(p.notes[&46].hh_open);
        // 違うレーンは NX に合わせる
        assert_eq!(p.notes[&49].pad, Pad::Crash2);
        // 知らないノートは足す
        assert_eq!(p.notes[&60].pad, Pad::Snare);
        // 左バスドラムは左のキックとして足す
        assert_eq!(p.notes[&35].pad, Pad::LeftKick);
        assert_eq!(p.note_lane(35), Some(DrumLane::LBD));
    }

    fn on(note: u8, velocity: u8) -> MidiMessage {
        MidiMessage::NoteOn {
            channel: 9,
            note,
            velocity,
        }
    }

    fn hit_lane(e: Option<InputEvent>) -> Option<DrumLane> {
        match e {
            Some(InputEvent::Hit { lane, .. }) => lane,
            _ => None,
        }
    }

    #[test]
    fn parse_messages() {
        assert_eq!(MidiMessage::parse(&[0x99, 38, 100]), Some(on(38, 100)));
        assert_eq!(
            MidiMessage::parse(&[0x99, 38, 0]),
            Some(MidiMessage::NoteOff {
                channel: 9,
                note: 38
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0xB9, 4, 90]),
            Some(MidiMessage::ControlChange {
                channel: 9,
                controller: 4,
                value: 90
            })
        );
        assert_eq!(
            MidiMessage::parse(&[0xA9, 49, 127]),
            Some(MidiMessage::PolyAftertouch {
                channel: 9,
                note: 49,
                pressure: 127
            })
        );
        assert_eq!(MidiMessage::parse(&[0xF8]), None);
        assert_eq!(MidiMessage::parse(&[0x99, 38]), None);
    }

    #[test]
    fn roland_kit_maps_to_dtx_lanes() {
        let mut n = Normalizer::new(MidiProfile::roland_vdrums());
        let cases = [
            (36, DrumLane::BD),
            (38, DrumLane::SD),
            (40, DrumLane::SD),
            (37, DrumLane::SD),
            (48, DrumLane::HT),
            (45, DrumLane::LT),
            (43, DrumLane::FT),
            (42, DrumLane::HH),
            (46, DrumLane::HHO),
            (44, DrumLane::LP),
            (49, DrumLane::LC),
            (57, DrumLane::CY),
            (51, DrumLane::RD),
            (53, DrumLane::RD),
        ];
        for (i, (note, lane)) in cases.into_iter().enumerate() {
            assert_eq!(
                hit_lane(n.feed(on(note, 100), i as i64 * 100_000)),
                Some(lane),
                "note {note}"
            );
        }
    }

    #[test]
    fn rim_is_kept_as_articulation() {
        let mut n = Normalizer::new(MidiProfile::roland_vdrums());
        let Some(InputEvent::Hit {
            articulation, lane, ..
        }) = n.feed(on(40, 90), 0)
        else {
            panic!()
        };
        assert_eq!(
            (lane, articulation),
            (Some(DrumLane::SD), Articulation::Rim)
        );
    }

    #[test]
    fn hi_hat_by_pedal_value() {
        let mut p = MidiProfile::roland_vdrums();
        p.hi_hat = HiHatMode::Pedal { closed_at: 100 };
        let mut n = Normalizer::new(p);
        let cc = |v| MidiMessage::ControlChange {
            channel: 9,
            controller: 4,
            value: v,
        };
        assert_eq!(
            n.feed(cc(127), 0),
            Some(InputEvent::HiHatPedal {
                host_us: 0,
                value: 127
            })
        );
        // モジュールがオープンのノートを送っても、ペダルが閉じていればクローズ
        assert_eq!(hit_lane(n.feed(on(46, 100), 10)), Some(DrumLane::HH));
        n.feed(cc(40), 20);
        let e = n.feed(on(42, 100), 30);
        assert_eq!(hit_lane(e), Some(DrumLane::HHO));
        let Some(InputEvent::Hit { hh_pedal, .. }) = e else {
            panic!()
        };
        assert_eq!(hh_pedal, Some(40));
    }

    #[test]
    fn half_open_hi_hat_is_between_the_ends_seen_so_far() {
        let mut n = Normalizer::new(MidiProfile::roland_vdrums());
        let cc = |v| MidiMessage::ControlChange {
            channel: 9,
            controller: 4,
            value: v,
        };
        let half = |e: Option<InputEvent>| match e {
            Some(InputEvent::Hit { half_open, .. }) => half_open,
            _ => panic!(),
        };
        // ペダルの値がまだ届いていない、閉じた所しか見ていないうちは半開きにしない
        assert!(!half(n.feed(on(46, 100), 0)));
        n.feed(cc(127), 10);
        n.feed(cc(80), 20);
        assert!(!half(n.feed(on(46, 100), 30)));
        // 開き切ったのを見たら、両はしの 1/8（15）より内側は半開き
        n.feed(cc(0), 40);
        n.feed(cc(80), 50);
        assert!(half(n.feed(on(46, 100), 60)));
        assert!(half(n.feed(on(42, 100), 70)));
        n.feed(cc(120), 80);
        assert!(!half(n.feed(on(42, 100), 90)));
        n.feed(cc(10), 100);
        assert!(!half(n.feed(on(46, 100), 110)));
        // ハイハット以外のパッドには付けない
        n.feed(cc(64), 120);
        assert!(!half(n.feed(on(38, 100), 130)));
        // 閉じても 90 までしか行かない音源でも、見た幅で決める
        let mut n = Normalizer::new(MidiProfile::roland_vdrums());
        n.feed(cc(90), 0);
        n.feed(cc(0), 10);
        n.feed(cc(85), 20);
        assert!(!half(n.feed(on(42, 100), 30)));
        n.feed(cc(60), 40);
        assert!(half(n.feed(on(46, 100), 50)));
    }

    #[test]
    fn pedal_hold_follows_the_foot_without_flicker() {
        let mut p = PedalHold::default();
        assert!(!p.down());
        // 両はしを見ていないうちは 0〜127 で、95 以上で踏んだ、63 より開いたら離した
        assert!(!p.feed(94));
        assert!(p.feed(95));
        assert!(p.feed(70));
        assert!(p.feed(63));
        assert!(!p.feed(62));
        assert!(!p.feed(90));
        // 閉じても 90 までしか行かない音源は、開き切りを見たら 0〜90 で決める（67 以上で踏んだ、45 より開いたら離した）
        let mut p = PedalHold::default();
        assert!(!p.feed(90));
        assert!(!p.feed(0));
        assert!(!p.feed(66));
        assert!(p.feed(67));
        assert!(p.feed(45));
        assert!(!p.feed(44));
    }

    #[test]
    fn pedal_value_only_from_the_pedal_cc_on_the_right_channel() {
        let mut p = MidiProfile::roland_vdrums();
        p.channel = Some(9);
        let n = Normalizer::new(p);
        let cc = |channel, controller| MidiMessage::ControlChange {
            channel,
            controller,
            value: 100,
        };
        assert_eq!(n.pedal_value(&cc(9, 4)), Some(100));
        assert_eq!(n.pedal_value(&cc(9, 7)), None);
        assert_eq!(n.pedal_value(&cc(0, 4)), None);
        assert_eq!(n.pedal_value(&on(44, 100)), None);
    }

    #[test]
    fn choke_on_cymbals_only() {
        let mut n = Normalizer::new(MidiProfile::roland_vdrums());
        let at = |note, pressure| MidiMessage::PolyAftertouch {
            channel: 9,
            note,
            pressure,
        };
        let grip = |host_us| {
            Some(InputEvent::Choke {
                host_us,
                pad: Pad::Crash1,
                lane: Some(DrumLane::LC),
                kinds: KindSet::EMPTY,
                extra: None,
            })
        };
        assert_eq!(n.feed(at(49, 127), 5), grip(5));
        // 同じシンバルのふち（55）にも届くが、離すまでは 1 回
        assert_eq!(n.feed(at(55, 127), 5), None);
        assert_eq!(n.feed(at(49, 0), 6), None);
        assert_eq!(n.feed(at(55, 0), 6), None);
        assert_eq!(n.feed(at(38, 127), 7), None);
        // 離したあとは、また握れる。デジタルのパッドは握り方で 1〜127 の間を送り続ける
        assert_eq!(n.feed(at(55, 40), 8), grip(8));
        assert_eq!(n.feed(at(55, 90), 9), None);
        assert_eq!(n.feed(at(55, 0), 10), None);
        assert_eq!(n.feed(at(49, 127), 11), grip(11));
    }

    #[test]
    fn aftertouch_after_each_hit_is_not_a_choke() {
        // FGDP は叩くたびにアフタータッチで減っていく圧を送る。GM ではチョークと読まない
        let mut n = Normalizer::new(MidiProfile::general_midi());
        let at = MidiMessage::PolyAftertouch {
            channel: 9,
            note: 49,
            pressure: 120,
        };
        assert!(n.feed(on(49, 127), 0).is_some());
        assert_eq!(n.feed(at, 20_000), None);
    }

    #[test]
    fn crosstalk_and_retrigger_filters() {
        let mut p = MidiProfile::roland_vdrums();
        p.min_velocity = 10;
        p.retrigger_guard_us = Some(15_000);
        let mut n = Normalizer::new(p);
        assert_eq!(n.feed(on(38, 5), 0), None);
        assert!(n.feed(on(38, 80), 1_000).is_some());
        // 10ms 後の同じパッドは二重トリガーとして捨てる
        assert_eq!(n.feed(on(38, 60), 11_000), None);
        // 別のパッドは捨てない
        assert!(n.feed(on(36, 60), 11_000).is_some());
        assert!(n.feed(on(38, 60), 20_000).is_some());
    }

    #[test]
    fn parse_all_reads_running_status_and_skips_clock() {
        // ランニングステータスで 2 つ、間にクロック、最後にベロシティ 0（ノートオフ）
        let bytes = [0x99, 36, 100, 0xF8, 38, 90, 0xF8, 0xF8, 0x89, 36, 0, 38, 0];
        assert_eq!(
            MidiMessage::parse_all(&bytes),
            vec![
                on(36, 100),
                on(38, 90),
                MidiMessage::NoteOff {
                    channel: 9,
                    note: 36
                },
                MidiMessage::NoteOff {
                    channel: 9,
                    note: 38
                },
            ]
        );
        // データのバイトの途中で次の状態のバイトが来たら、そこから読み直す
        assert_eq!(
            MidiMessage::parse_all(&[0x99, 36, 0x99, 38, 80]),
            vec![on(38, 80)]
        );
        // システムエクスクルーシブは飛ばす。足りないメッセージは捨てる
        assert_eq!(
            MidiMessage::parse_all(&[0xF0, 0x41, 0x10, 0xF7, 0x99, 42, 70, 0x99, 44]),
            vec![on(42, 70)]
        );
        // クロックだけなら何も無い
        assert!(MidiMessage::parse_all(&[0xF8, 0xFE]).is_empty());
    }

    #[test]
    fn channel_filter_is_per_profile() {
        let mut p = MidiProfile::general_midi();
        p.channel = Some(0);
        let mut n = Normalizer::new(p);
        // 10ch のノートは受けない、1ch は受ける
        assert_eq!(n.feed(on(38, 100), 0), None);
        let ch1 = MidiMessage::NoteOn {
            channel: 0,
            note: 38,
            velocity: 100,
        };
        assert_eq!(hit_lane(n.feed(ch1, 1)), Some(DrumLane::SD));
        // 絞らなければどのチャンネルでも受ける
        let mut n = Normalizer::new(MidiProfile::general_midi());
        assert_eq!(hit_lane(n.feed(ch1, 0)), Some(DrumLane::SD));
        assert_eq!(hit_lane(n.feed(on(38, 100), 100_000)), Some(DrumLane::SD));
    }

    #[test]
    fn presets_by_port_name() {
        for name in ["V-Drums", "VAD706", "SPD-SX PRO", "TD-30"] {
            assert_eq!(Preset::detect(name), Preset::ROLAND, "{name}");
        }
        for (name, key) in [
            ("TD-27", "roland-td27"),
            ("Roland TD-17", "roland-td17"),
            ("V51", "roland-v51"),
            ("2- V71", "roland-v71"),
            ("TD07", "roland-td07"),
        ] {
            assert_eq!(Preset::detect(name).name(), key, "{name}");
        }
        for name in ["Finger Drum Pad", "USB MIDI Interface", "V5 Port"] {
            assert_eq!(Preset::detect(name), Preset::GeneralMidi, "{name}");
        }
        for p in Preset::all() {
            assert_eq!(Preset::from_name(p.name()), Some(p));
        }
        assert_eq!(Preset::from_name("roland"), Some(Preset::ROLAND));
        assert_eq!(Preset::from_name("nope"), None);
        assert!(Preset::Empty.profile().notes.is_empty());
        assert_eq!(Preset::all().last(), Some(&Preset::Empty));
    }

    #[test]
    fn old_roland_preset_takes_the_model_from_the_port() {
        // 前のバージョンの「Roland」のまま、ポートの名前で機種が分かればその機種にする
        assert_eq!(Preset::ROLAND.refine("V51").name(), "roland-v51");
        assert_eq!(Preset::ROLAND.refine("TD-17").name(), "roland-td17");
        assert_eq!(Preset::ROLAND.refine("USB MIDI").name(), "roland");
        // 自分で選んだ機種や GM は変えない
        assert_eq!(Preset::GeneralMidi.refine("TD-17"), Preset::GeneralMidi);
        let td27 = Preset::from_name("roland-td27").unwrap();
        assert_eq!(td27.refine("V51"), td27);
        // 割り当てはどれも同じ
        assert_eq!(
            Preset::ROLAND.refine("TD-17").profile().notes,
            MidiProfile::roland_vdrums().notes
        );
        assert!(Preset::ROLAND.refine("TD-17").beta());
        assert!(!Preset::ROLAND.refine("V51").beta());
        assert!(!Preset::GeneralMidi.beta());
    }

    #[test]
    fn half_open_note_takes_either_hi_hat_lane() {
        let mut p = MidiProfile::general_midi();
        p.notes.insert(
            23,
            NoteMapping {
                pad: Pad::HiHat,
                articulation: Articulation::Bow,
                hh_open: true,
                hh_half: true,
                kinds: KindSet::EMPTY,
                extra: None,
            },
        );
        let mut n = Normalizer::new(p);
        let Some(InputEvent::Hit {
            lane, half_open, ..
        }) = n.feed(on(23, 100), 0)
        else {
            panic!()
        };
        assert_eq!((lane, half_open), (Some(DrumLane::HHO), true));
        let Some(InputEvent::Hit { half_open, .. }) = n.feed(on(42, 100), 100_000) else {
            panic!()
        };
        assert!(!half_open);
    }

    #[test]
    fn general_midi_kit_lanes() {
        let lanes = MidiProfile::general_midi().lane_notes();
        assert_eq!(lanes[&DrumLane::BD], vec![35, 36]);
        assert_eq!(lanes[&DrumLane::SD], vec![37, 38, 40]);
        assert_eq!(lanes[&DrumLane::HH], vec![42]);
        assert_eq!(lanes[&DrumLane::HHO], vec![46]);
        assert_eq!(lanes[&DrumLane::LP], vec![44]);
        assert_eq!(lanes[&DrumLane::HT], vec![48, 50]);
        assert_eq!(lanes[&DrumLane::LT], vec![45, 47]);
        assert_eq!(lanes[&DrumLane::FT], vec![41, 43]);
        assert_eq!(lanes[&DrumLane::LC], vec![49, 55]);
        assert_eq!(lanes[&DrumLane::CY], vec![52, 57]);
        assert_eq!(lanes[&DrumLane::RD], vec![51, 53, 59]);
    }

    #[test]
    fn overrides_apply_in_order() {
        let mut p = MidiProfile::general_midi();
        p.apply_overrides(&[
            (3, Some(Target::Lane(DrumLane::FT))),
            (38, None),
            (3, Some(Target::Lane(DrumLane::LT))),
            (40, None),
            (40, Some(Target::Lane(DrumLane::LP))),
        ]);
        assert_eq!(p.note_lane(3), Some(DrumLane::LT));
        assert_eq!(p.note_lane(38), None);
        assert_eq!(p.note_lane(40), Some(DrumLane::LP));
    }

    #[test]
    fn a_note_can_be_a_pad_for_a_kind() {
        // Roland の AUX（27）をスプラッシュに、クラッシュ 2 のエッジ（52）をチャイナに
        let mut p = MidiProfile::roland_vdrums();
        p.apply_overrides(&[
            (27, Some(Target::kind(SoundKind::Splash))),
            (52, Some(Target::kind(SoundKind::China))),
        ]);
        assert_eq!(p.note_lane(27), None);
        assert_eq!(p.note_lane(52), None);
        assert_eq!(
            p.kind_notes(),
            BTreeMap::from([(SoundKind::Splash, vec![27]), (SoundKind::China, vec![52])])
        );
        assert!(!p.lane_notes()[&DrumLane::CY].contains(&52));
        let mut n = Normalizer::new(p.clone());
        let Some(InputEvent::Hit { lane, kinds, .. }) = n.feed(on(27, 100), 0) else {
            panic!()
        };
        assert_eq!((lane, kinds), (None, KindSet::one(SoundKind::Splash)));
        // レーンに戻せる（前のバージョンと同じ割り当てでも、種類のパッドのままにしない）
        p.apply_overrides(&[(52, Some(Target::Lane(DrumLane::CY)))]);
        assert_eq!(p.note_lane(52), Some(DrumLane::CY));
        assert!(!p.kind_notes().contains_key(&SoundKind::China));
        assert_eq!(
            Target::from_name("splash"),
            Some(Target::kind(SoundKind::Splash))
        );
        assert_eq!(Target::from_name("CY"), Some(Target::Lane(DrumLane::CY)));
        assert_eq!(Target::kind(SoundKind::China).name(), "china");
    }

    #[test]
    fn one_pad_can_take_several_kinds() {
        // 追加のシンバル 1 枚（55）で、スプラッシュもカウベルも叩く
        use SoundKind::*;
        let both: KindSet = [Splash, Cowbell].into_iter().collect();
        let mut p = MidiProfile::general_midi();
        p.apply_overrides(&[(55, Target::from_name("splash+cowbell"))]);
        assert_eq!(p.note_kinds(55), both);
        assert_eq!(p.note_target(55), Some(Target::Kinds(both)));
        assert_eq!(p.note_lane(55), None);
        assert_eq!(
            p.kind_notes(),
            BTreeMap::from([(Splash, vec![55]), (Cowbell, vec![55])])
        );
        assert_eq!(Target::Kinds(both).name(), "splash+cowbell");
        // 追加レーンのパッド
        assert_eq!(Target::Extra(1).name(), "extra2");
        assert_eq!(Target::from_name("extra1"), Some(Target::Extra(0)));
        assert_eq!(Target::from_name("extra3"), None);
        p.apply_overrides(&[(56, Target::from_name("extra2"))]);
        assert_eq!(p.note_target(56), Some(Target::Extra(1)));
        assert_eq!(p.note_lane(56), None);
        assert_eq!(p.extra_notes(1), vec![56]);
        let mut n = Normalizer::new(p.clone());
        let Some(InputEvent::Hit { lane, extra, .. }) = n.feed(on(56, 100), 0) else {
            panic!()
        };
        assert_eq!((lane, extra), (None, Some(1)));
        let Some(InputEvent::Hit { lane, kinds, .. }) =
            Normalizer::new(p.clone()).feed(on(55, 90), 0)
        else {
            panic!()
        };
        assert_eq!((lane, kinds), (None, both));
        // あとの割り当てが前の組を置き換える（足すのは設定の画面で組を作ってから）
        p.apply_overrides(&[(55, Some(Target::kind(China)))]);
        assert_eq!(p.note_kinds(55), KindSet::one(China));
        p.apply_kinds(55, KindSet::EMPTY);
        assert_eq!(p.note_target(55), None);
    }

    #[test]
    fn one_pad_can_take_kinds_and_an_extra_lane() {
        // 特殊な音と追加レーンは排他でない（1 枚の追加シンバルで両方）
        use SoundKind::*;
        let both: KindSet = [Splash, China].into_iter().collect();
        let mut p = MidiProfile::general_midi();
        p.apply_overrides(&[
            (55, Target::from_name("splash+china")),
            (55, Target::from_name("extra1")),
        ]);
        assert_eq!(p.note_kinds(55), both);
        assert_eq!(p.note_extra(55), Some(0));
        assert_eq!(p.extra_notes(0), vec![55]);
        assert_eq!(p.note_lane(55), None);
        // 逆の順でも同じ
        let mut q = MidiProfile::general_midi();
        q.apply_overrides(&[
            (55, Target::from_name("extra1")),
            (55, Target::from_name("splash+china")),
        ]);
        assert_eq!((q.note_kinds(55), q.note_extra(55)), (both, Some(0)));
        // 叩くと種類と追加レーンの両方が届く
        let Some(InputEvent::Hit {
            lane, kinds, extra, ..
        }) = Normalizer::new(p.clone()).feed(on(55, 100), 0)
        else {
            panic!()
        };
        assert_eq!((lane, kinds, extra), (None, both, Some(0)));
        // 種類だけ外しても追加レーンは残る
        p.apply_kinds(55, KindSet::EMPTY);
        assert_eq!(p.note_target(55), Some(Target::Extra(0)));
        // レーンに割り当てると両方外れる
        p.apply_kinds(55, both);
        p.apply_overrides(&[(55, Some(Target::Lane(DrumLane::CY)))]);
        assert_eq!(p.note_lane(55), Some(DrumLane::CY));
        assert_eq!((p.note_kinds(55), p.note_extra(55)), (KindSet::EMPTY, None));
    }

    #[test]
    fn unassign_removes_notes() {
        let mut p = MidiProfile::roland_vdrums();
        p.unassign([38, 40]);
        assert_eq!(p.note_lane(38), None);
        assert_eq!(p.note_lane(37), Some(DrumLane::SD));
        let mut n = Normalizer::new(p);
        assert_eq!(n.feed(on(38, 100), 0), None);
    }

    #[test]
    fn unknown_notes_are_ignored() {
        let mut n = Normalizer::new(MidiProfile::roland_vdrums());
        assert_eq!(n.feed(on(100, 100), 0), None);
    }

    #[test]
    fn lane_notes_group_notes_by_lane() {
        let mut p = MidiProfile::roland_vdrums();
        p.apply_lanes(&[(60, DrumLane::HT)]);
        let lanes = p.lane_notes();
        assert_eq!(lanes[&DrumLane::SD], vec![37, 38, 40]);
        assert_eq!(lanes[&DrumLane::HH], vec![22, 42]);
        assert_eq!(lanes[&DrumLane::HHO], vec![26, 46]);
        assert_eq!(lanes[&DrumLane::HT], vec![48, 50, 60]);
        // 割り当ての無いパッド（Aux）は出さない
        assert!(lanes.values().all(|n| !n.contains(&27)));
    }
}
