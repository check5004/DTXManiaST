//! 電子ドラムの機種ごとの、工場出荷のノート番号の割り当て。
//!
//! どれも各社の公式の資料（Owner's Manual、Reference Manual、Data List、MIDI Implementation など）から作った。
//! 資料の名前と URL は機種ごとに [`DrumModel::sources`] に残す。機種の一覧と、対応していない機種とそのわけは
//! `docs/drum-models.md` にまとめる。
//!
//! 実機で確かめた機種は [`DrumModel::tested`] が true。確かめていない機種は、画面で BETA の印を付ける。
//! 機種ごとの違いはこの表のデータだけにし、機種専用のコードは書かない。

use crate::input::{Articulation, Pad};

/// 資料 1 つ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// 資料の名前（`TD-1 Owner's Manual`）
    pub title: &'static str,
    pub url: &'static str,
}

/// ハイハットの開き具合（ハイハット以外のパッドは [`Hh::Closed`] のまま）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hh {
    Closed,
    Open,
    /// 半開き専用のノートを送る機種（HH と HHO のどちらの音符も取れる）
    Half,
}

/// ノート番号 1 つ（パッドのどこを、どう叩いたか）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone {
    pub note: u8,
    pub pad: Pad,
    pub articulation: Articulation,
    pub hh: Hh,
}

const fn z(note: u8, pad: Pad, articulation: Articulation) -> Zone {
    Zone {
        note,
        pad,
        articulation,
        hh: Hh::Closed,
    }
}

/// ハイハットを開いて叩いたときのノート
const fn open(note: u8, articulation: Articulation) -> Zone {
    Zone {
        note,
        pad: Pad::HiHat,
        articulation,
        hh: Hh::Open,
    }
}

/// 機種 1 つ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrumModel {
    /// 設定のファイルに書く名前（`roland-td17`）。一度出したら変えない
    pub key: &'static str,
    /// メーカー（一覧の見出し）
    pub maker: &'static str,
    /// 機種の名前（音源の名前。`TD-17`）
    pub name: &'static str,
    /// この音源を使っているセットの名前（`TD-17KV`。画面の説明に出す。無ければ空）
    pub kits: &'static [&'static str],
    /// MIDI のポートの名前の手がかり。ポートの名前を英数字の語に分け、続いた語をつないだもの（`td-17` → `td17`）が
    /// どれかと同じなら、この機種とみなす。各社はポートの名前を資料に書いていないので、ここは推測
    pub ports: &'static [&'static str],
    /// 工場出荷のノート番号
    pub zones: &'static [Zone],
    /// ハイハットの開き具合を送るコントロールチェンジの番号
    pub hh_pedal_cc: u8,
    /// シンバルを握って止めたとき、ポリフォニック・アフタータッチを送る
    pub choke_by_aftertouch: bool,
    /// 実機で確かめた（false なら画面で BETA の印を付ける）
    pub tested: bool,
    /// もとにした資料
    pub sources: &'static [Source],
}

impl DrumModel {
    /// 画面に出す名前（`Roland TD-17`）
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.maker.to_owned()
        } else {
            format!("{} {}", self.maker, self.name)
        }
    }

    /// 実機で確かめていない（BETA）
    pub fn beta(&self) -> bool {
        !self.tested
    }

    /// ポートの名前がこの機種らしいか
    pub fn matches_port(&self, port: &str) -> bool {
        let words = port_words(port);
        self.ports.iter().any(|p| words.iter().any(|w| w == p))
    }

    /// ノート番号の意味（無ければ `None`）
    pub fn zone(&self, note: u8) -> Option<&Zone> {
        self.zones.iter().find(|z| z.note == note)
    }
}

/// ポートの名前を英数字の語に分け、続いた 1〜3 語をつないだものを並べる（`Roland TD-17` → roland, td, 17, rolandtd, td17, rolandtd17）
fn port_words(port: &str) -> Vec<String> {
    let lower = port.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let mut out = Vec::new();
    for n in 1..=3 {
        for w in tokens.windows(n) {
            out.push(w.concat());
        }
    }
    out
}

use Articulation::{Bell, Bow, CrossStick, Edge, Head, Rim};
use Pad::{
    Aux, Crash1, Crash2, HiHat, HiHatPedal, Kick, LeftKick, Ride, Snare, Tom1, Tom2, Tom3, Tom4,
};

// ---------------------------------------------------------------- Roland

/// Roland V-Drums の工場出荷のノート番号。新しい音源（TD-02 以降）の資料には既定の表が無く、表があるのは
/// TD-1 の Owner's Manual だけ。V51 の実機（2026-11）も同じ並びだった。タム 4・AUX は TD-1 に無いので、
/// V51 の実機と、TD-17 系の音源がパッドを足したときの並び（これまでのアプリの既定）による
const ROLAND_ZONES: &[Zone] = &[
    z(36, Kick, Head),
    z(38, Snare, Head),
    z(40, Snare, Rim),
    z(37, Snare, CrossStick),
    z(48, Tom1, Head),
    z(50, Tom1, Rim),
    z(45, Tom2, Head),
    z(47, Tom2, Rim),
    z(43, Tom3, Head),
    z(58, Tom3, Rim),
    z(41, Tom4, Head),
    z(39, Tom4, Rim),
    open(46, Bow),
    open(26, Edge),
    z(42, HiHat, Bow),
    z(22, HiHat, Edge),
    z(44, HiHatPedal, Head),
    z(49, Crash1, Bow),
    z(55, Crash1, Edge),
    z(57, Crash2, Bow),
    z(52, Crash2, Edge),
    z(51, Ride, Bow),
    z(59, Ride, Edge),
    z(53, Ride, Bell),
    z(27, Aux, Head),
    z(28, Aux, Rim),
];

const TD1_MANUAL: Source = Source {
    title: "TD-1 Owner's Manual",
    url: "https://static.roland.com/assets/media/pdf/TD-1_eng02_W.pdf",
};

const fn roland(
    key: &'static str,
    name: &'static str,
    kits: &'static [&'static str],
    ports: &'static [&'static str],
    tested: bool,
    sources: &'static [Source],
) -> DrumModel {
    DrumModel {
        key,
        maker: "Roland",
        name,
        kits,
        ports,
        zones: ROLAND_ZONES,
        hh_pedal_cc: 4,
        choke_by_aftertouch: true,
        tested,
        sources,
    }
}

/// どの Roland の機種か分からないときの既定（設定の `roland`。前のバージョンの「Roland」プリセット）
pub const ROLAND: DrumModel = roland("roland", "V-Drums", &[], &[], true, &[TD1_MANUAL]);

pub const ROLAND_TD1: DrumModel = roland(
    "roland-td1",
    "TD-1",
    &["TD-1K", "TD-1KV", "TD-1DMK"],
    &["td1"],
    false,
    &[TD1_MANUAL],
);

pub const ROLAND_TD02: DrumModel = roland(
    "roland-td02",
    "TD-02",
    &["TD-02K", "TD-02KV"],
    &["td02"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "TD-02 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/TD-02_MIDI_Implementation_eng01_W.pdf",
        },
    ],
);

pub const ROLAND_TD07: DrumModel = roland(
    "roland-td07",
    "TD-07",
    &["TD-07KV", "TD-07DMK"],
    &["td07"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "TD-07 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/TD-07_MIDI_Implementation_eng01_W.pdf",
        },
    ],
);

pub const ROLAND_TD17: DrumModel = roland(
    "roland-td17",
    "TD-17",
    &["TD-17KV", "TD-17KVX"],
    &["td17"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "TD-17 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/TD-17_MIDI_Imple_eng04_W.pdf",
        },
    ],
);

pub const ROLAND_TD27: DrumModel = roland(
    "roland-td27",
    "TD-27",
    &["TD-27KV", "TD-27KV2"],
    &["td27"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "TD-27 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/TD-27_MIDI_Imple_eng04_W.pdf",
        },
    ],
);

pub const ROLAND_TD50: DrumModel = roland(
    "roland-td50",
    "TD-50",
    &["TD-50KV", "TD-50KVX"],
    &["td50"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "TD-50 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/TD-50_MIDI_Imple_eng04_W.pdf",
        },
    ],
);

pub const ROLAND_TD50X: DrumModel = roland(
    "roland-td50x",
    "TD-50X",
    &["TD-50K2", "TD-50KV2"],
    &["td50x"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "TD-50X MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/TD-50X_MIDI_Imple_eng02_W.pdf",
        },
    ],
);

pub const ROLAND_V71: DrumModel = roland(
    "roland-v71",
    "V71",
    &["TD716", "VAD716"],
    &["v71"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "V71 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/V71_MIDI_Implementation_eng01_W.pdf",
        },
    ],
);

/// ユーザーの実機（2026-11）で確かめた
pub const ROLAND_V51: DrumModel = roland(
    "roland-v51",
    "V51",
    &["TD516", "VAD516"],
    &["v51"],
    true,
    &[
        TD1_MANUAL,
        Source {
            title: "V51 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/V51_MIDI_Implementation_eng01_W.pdf",
        },
    ],
);

pub const ROLAND_V31: DrumModel = roland(
    "roland-v31",
    "V31",
    &["TD316", "VAD316"],
    &["v31"],
    false,
    &[
        TD1_MANUAL,
        Source {
            title: "V31 MIDI Implementation",
            url: "https://static.roland.com/assets/media/pdf/V31_MIDI_Implementation_eng01_W.pdf",
        },
    ],
);

// ---------------------------------------------------------------- YAMAHA

/// DTX402K・DTX432K・DTX452K の工場出荷のノート番号（MIDI Reference の「MIDI Note Numbers Assigned to Pads」）。
/// リムを 2 つに分けて送るのは TP70S のスネアだけ。57 は KP65 の [PADsIN] につないだパッド
const DTX402_ZONES: &[Zone] = &[
    z(36, Kick, Head),
    z(38, Snare, Head),
    z(40, Snare, Rim),
    z(37, Snare, CrossStick),
    z(48, Tom1, Head),
    z(47, Tom2, Head),
    z(43, Tom3, Head),
    z(51, Ride, Bow),
    z(49, Crash1, Bow),
    open(46, Bow),
    z(42, HiHat, Bow),
    z(44, HiHatPedal, Head),
    // フットスプラッシュ（ペダルで鳴らす）
    z(83, HiHatPedal, Head),
    z(57, Crash2, Bow),
];

/// DTX502 の工場出荷のノート番号（Reference Manual の「MIDI Note Numbers Assigned to Pads」。プリセットのキット 1〜49）。
/// クラッシュはボウが 59・エッジが 49 で、General MIDI の読み方とは違う。スネアの響き線を切ったとき（snare(off)）も
/// スネアにする。35 はダブルバス（ハイハットのコントローラーで左のキック）。パッド 10〜12（15・16・56）は用途が
/// 決まっていないので割り当てない
const DTX502_ZONES: &[Zone] = &[
    z(36, Kick, Head),
    z(35, LeftKick, Head),
    z(38, Snare, Head),
    z(40, Snare, Rim),
    z(37, Snare, CrossStick),
    z(31, Snare, Head),
    z(34, Snare, Rim),
    z(27, Snare, CrossStick),
    z(48, Tom1, Head),
    z(47, Tom2, Head),
    z(43, Tom3, Head),
    z(51, Ride, Bow),
    z(52, Ride, Edge),
    z(53, Ride, Bell),
    z(59, Crash1, Bow),
    z(49, Crash1, Edge),
    z(55, Crash1, Bell),
    open(46, Bow),
    open(78, Edge),
    open(85, Bell),
    z(42, HiHat, Bow),
    z(79, HiHat, Edge),
    z(86, HiHat, Bell),
    z(44, HiHatPedal, Head),
    z(83, HiHatPedal, Head),
    z(57, Crash2, Bow),
];

pub const YAMAHA_DTX402: DrumModel = DrumModel {
    key: "yamaha-dtx402",
    maker: "YAMAHA",
    name: "DTX402",
    kits: &["DTX402K", "DTX432K", "DTX452K"],
    ports: &["dtx402", "dtx402k", "dtx432k", "dtx452k"],
    zones: DTX402_ZONES,
    hh_pedal_cc: 4,
    choke_by_aftertouch: true,
    tested: false,
    sources: &[Source {
        title: "DTX402K DTX432K DTX452K MIDI Reference",
        url: "https://data.yamaha.com/files/download/other_assets/8/1181128/dtx402k_432k_452k_en_rm_a0.pdf",
    }],
};

pub const YAMAHA_DTX502: DrumModel = DrumModel {
    key: "yamaha-dtx502",
    maker: "YAMAHA",
    name: "DTX502",
    kits: &["DTX522K", "DTX532K", "DTX542K", "DTX562K", "DTX582K"],
    ports: &["dtx502"],
    zones: DTX502_ZONES,
    hh_pedal_cc: 4,
    choke_by_aftertouch: true,
    tested: false,
    sources: &[Source {
        title: "DTX502 Reference Manual",
        url: "https://data.yamaha.com/files/download/other_assets/9/329779/dtx502_en_rm_a0.pdf",
    }],
};

/// 対応している機種（一覧に出す順。メーカーごとにまとめる）。ポートの名前で探すときもこの順に見る
pub const MODELS: &[&DrumModel] = &[
    &ROLAND_TD1,
    &ROLAND_TD02,
    &ROLAND_TD07,
    &ROLAND_TD17,
    &ROLAND_TD27,
    &ROLAND_TD50,
    &ROLAND_TD50X,
    &ROLAND_V31,
    &ROLAND_V51,
    &ROLAND_V71,
    &ROLAND,
    &YAMAHA_DTX402,
    &YAMAHA_DTX502,
];

/// 設定に書いた名前から機種
pub fn by_key(key: &str) -> Option<&'static DrumModel> {
    MODELS.iter().copied().find(|m| m.key == key)
}

/// ポートの名前から機種を選ぶ。どの機種とも合わなければ、Roland の電子ドラムらしい名前なら [`ROLAND`]、
/// それも違えば `None`
pub fn detect(port: &str) -> Option<&'static DrumModel> {
    MODELS
        .iter()
        .copied()
        .find(|m| m.matches_port(port))
        .or_else(|| looks_roland(port).then_some(&ROLAND))
}

/// Roland の電子ドラムらしい名前か（`Roland ...`、`V-Drums`、`TD-xx`、`VAD...`、`SPD...`）
fn looks_roland(port: &str) -> bool {
    let lower = port.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    lower.contains("roland")
        || lower.contains("v-drums")
        || lower.contains("td-")
        || tokens.iter().any(|t| {
            matches!(*t, "vdrums")
                || t.starts_with("vad")
                || t.starts_with("spd")
                || (t.len() > 2
                    && t.starts_with("td")
                    && t[2..].bytes().all(|b| b.is_ascii_digit()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn keys_are_unique_and_notes_are_unique_per_model() {
        let mut keys = HashSet::new();
        for m in MODELS {
            assert!(keys.insert(m.key), "{}", m.key);
            assert!(!["gm", "empty"].contains(&m.key));
            let mut notes = HashSet::new();
            for z in m.zones {
                assert!(z.note < 128, "{} {}", m.key, z.note);
                assert!(notes.insert(z.note), "{} note {} twice", m.key, z.note);
                if z.hh != Hh::Closed {
                    assert_eq!(z.pad, Pad::HiHat, "{} {}", m.key, z.note);
                }
            }
            assert!(!m.sources.is_empty(), "{}", m.key);
            assert!(m.sources.iter().all(|s| s.url.starts_with("https://")));
        }
    }

    #[test]
    fn ports_find_the_model() {
        let cases = [
            ("TD-17", "roland-td17"),
            ("Roland TD-1", "roland-td1"),
            ("TD-1", "roland-td1"),
            ("TD07", "roland-td07"),
            ("TD-02", "roland-td02"),
            ("TD-27", "roland-td27"),
            ("TD-50X", "roland-td50x"),
            ("TD-50", "roland-td50"),
            ("V51", "roland-v51"),
            ("V71 MIDI", "roland-v71"),
            ("V-Drums", "roland"),
            ("VAD706", "roland"),
            ("SPD-SX PRO", "roland"),
            ("TD-30", "roland"),
            ("DTX402", "yamaha-dtx402"),
            ("Yamaha DTX452K", "yamaha-dtx402"),
            ("DTX502", "yamaha-dtx502"),
        ];
        for (port, key) in cases {
            assert_eq!(detect(port).map(|m| m.key), Some(key), "{port}");
        }
        for port in [
            "Finger Drum Pad",
            "USB MIDI Interface",
            "V5 Port",
            "TD1X",
            "DTX-PRO",
        ] {
            assert_eq!(detect(port).map(|m| m.key), None, "{port}");
        }
    }

    #[test]
    fn yamaha_reads_its_own_cymbal_notes() {
        // DTX502 のクラッシュはボウが 59・エッジが 49（General MIDI の読み方だと 59 はライドのエッジ）
        assert_eq!(
            YAMAHA_DTX502.zone(59).map(|z| (z.pad, z.articulation)),
            Some((Crash1, Bow))
        );
        assert_eq!(
            YAMAHA_DTX502.zone(49).map(|z| (z.pad, z.articulation)),
            Some((Crash1, Edge))
        );
        assert_eq!(YAMAHA_DTX502.zone(52).map(|z| z.pad), Some(Ride));
        assert_eq!(YAMAHA_DTX502.zone(78).map(|z| z.hh), Some(Hh::Open));
        assert_eq!(YAMAHA_DTX502.zone(79).map(|z| z.hh), Some(Hh::Closed));
        assert_eq!(YAMAHA_DTX402.zone(83).map(|z| z.pad), Some(HiHatPedal));
        let p = crate::input::MidiProfile::from_model(&YAMAHA_DTX502);
        assert_eq!(p.note_lane(59), Some(dtx::DrumLane::LC));
        assert_eq!(p.note_lane(35), Some(dtx::DrumLane::LBD));
        assert_eq!(p.note_lane(83), Some(dtx::DrumLane::LP));
    }

    #[test]
    fn only_models_tried_on_real_kits_are_not_beta() {
        let tested: Vec<&str> = MODELS.iter().filter(|m| m.tested).map(|m| m.key).collect();
        assert_eq!(tested, ["roland-v51", "roland"]);
        assert_eq!(ROLAND_TD17.label(), "Roland TD-17");
        assert!(ROLAND_TD17.beta());
    }
}
