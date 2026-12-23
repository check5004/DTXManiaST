//! ライドのベル（カップ）の音符。
//!
//! DTX のドラムのレーンにベルのレーンは無く、作者はベルの音をライドのレーン（RD）に置く。DTXManiaST は、
//! ライドのレーンの音符のうちベルの音のものを見分けて、形を変えて出す。見分け方は 3 つあり、上から順に強い。
//!
//! 1. 譜面に書いた印（`#RIDEBELL`、DTX Web Editor が書く）。行があれば、それだけで決める
//! 2. 音そのもの（engine の `ride_bell`。同じ譜面のライドのレーンのほかの音と比べる）
//! 3. 音の名前（ファイル名と `#WAVzz` の行の注釈）。名前だけでは決めず、音でもベルらしいと分かったときの後押しにだけ使う
//!
//! ```text
//! #RIDEBELL 1A 1B
//! ```
//!
//! 値はベルの音の `#WAVzz` の番号（2 文字の 36 進数）を空白か `,` で区切って並べる。大文字と小文字は問わず、
//! 読めない語は飛ばす。番号で書くので、同じファイルを 2 つの番号に入れて片方をベルにした譜面
//! （「Ride」と「Ride Cup」の 2 つの番号に同じライドの音を入れたもの）も書ける。
//! ベルの音符が無いと決めた譜面は、DTX Web Editor が `#RIDEBELL none` と書く（`none` は読めない語として飛ばし、
//! 行があることだけが効く）。
//!
//! 上流の DTXMania は、知らないヘッダの行を読み飛ばす（`RIDEBELL` で始まる名前のコマンドも無い）ので、
//! この行を足した譜面もそのまま遊べる。

use std::collections::BTreeSet;

use crate::number::parse_base36x2;
use crate::parse::{Chart, to_base36x2};
use crate::sound_kind::heading_comment;

/// ベルの音の印の行の名前（`#RIDEBELL`）
pub const RIDE_BELL_KEY: &str = "RIDEBELL";

/// `#RIDEBELL` の値から、ベルの音の `#WAVzz` の番号（2 文字の 36 進数の語だけを読む）
pub fn parse_ride_bells(value: &str) -> BTreeSet<u16> {
    value
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| w.len() == 2)
        .filter_map(parse_base36x2)
        .filter(|&n| n > 0)
        .collect()
}

/// `#RIDEBELL` の値（[`parse_ride_bells`] の逆。空なら `none`）
pub fn ride_bells_value(wavs: &BTreeSet<u16>) -> String {
    if wavs.is_empty() {
        return "none".to_owned();
    }
    wavs.iter()
        .map(|&w| to_base36x2(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// 名前の手がかり。英字は小文字にした名前から探す。ベルでもライドのベルでない音（カウベル、ベルツリー、
/// スレイベル、チャイム、ハンドベルなど）の語は先に消す
const BELL: &[&str] = &["bell", "cup", "ベル", "ﾍﾞﾙ", "カップ", "ｶｯﾌﾟ"];
/// 名前にあれば、ライドのベルではない音（チャイム、鉄琴、スレイベルなど）
const OTHER_INSTRUMENT: &[&str] = &[
    "chime",
    "glock",
    "tubular",
    "sleigh",
    "jingle",
    "チャイム",
    "ﾁｬｲﾑ",
    "スレイ",
    "ｽﾚｲ",
    "鈴",
];
/// 「〇〇bell」（cow bell・hand_bell など）の〇〇。ベルの語ごと消す
const OTHER_BELL_PREFIX: &[&str] = &["cow", "hand", "door", "church", "temple", "bike"];
/// そのまま消す語
const NOT_RIDE_BELL: &[&str] = &[
    "belltree",
    "bell tree",
    "bell_tree",
    "bell-tree",
    "カウベル",
    "ｶｳﾍﾞﾙ",
    "ベルツリー",
    "ﾍﾞﾙﾂﾘｰ",
    "ハンドベル",
    "ﾊﾝﾄﾞﾍﾞﾙ",
];

/// 音の名前（ファイル名か注釈）に、ライドのベルらしい語（bell・cup・ベル・カップ）があるか。
/// 名前だけではベルと決めない（[`Chart::ride_bell_named`] を音の見分けの後押しにだけ使う）
pub fn ride_bell_name(name: &str) -> bool {
    let mut s = name.to_lowercase();
    if OTHER_INSTRUMENT.iter().any(|w| s.contains(w)) {
        return false;
    }
    for w in NOT_RIDE_BELL {
        s = s.replace(w, " ");
    }
    for p in OTHER_BELL_PREFIX {
        for sep in ["", " ", "_", "-"] {
            s = s.replace(&format!("{p}{sep}bell"), " ");
        }
    }
    BELL.iter().any(|k| s.contains(k))
}

impl Chart {
    /// 譜面に書いたベルの音の印（`#RIDEBELL`）。行が無ければ `None`（音で見分ける）
    pub fn ride_bell_marks(&self) -> Option<BTreeSet<u16>> {
        self.field(RIDE_BELL_KEY).map(parse_ride_bells)
    }

    /// `#WAVzz` の音の名前（ファイル名か、見出しでない注釈。[`heading_comment`]）に、ライドのベルらしい語があるか
    pub fn ride_bell_named(&self, id: u16) -> bool {
        self.wav(id).is_some_and(ride_bell_name)
            || self
                .wav_comment(id)
                .is_some_and(|c| !heading_comment(c) && ride_bell_name(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        let chart = crate::load(b"#TITLE x\n#RIDEBELL 1a, 1B zz none 1\n#WAV1A RideCup.ogg\n");
        assert_eq!(
            chart.ride_bell_marks(),
            Some(BTreeSet::from([46, 47, 1295]))
        );
        let none = crate::load(b"#RIDEBELL: none\n");
        assert_eq!(none.ride_bell_marks(), Some(BTreeSet::new()));
        assert_eq!(crate::load(b"#TITLE x\n").ride_bell_marks(), None);
    }

    #[test]
    fn value_round_trip() {
        let set = BTreeSet::from([46, 47]);
        assert_eq!(ride_bells_value(&set), "1A 1B");
        assert_eq!(parse_ride_bells(&ride_bells_value(&set)), set);
        assert_eq!(ride_bells_value(&BTreeSet::new()), "none");
    }

    #[test]
    fn names() {
        for name in [
            "RideBell_53_92.ogg",
            "053_RideBell.ogg",
            "RideCup.ogg",
            "074_ride_cup__.ogg",
            "HNG-RIDEBELL1.ogg",
            "AA-BELL1.XA",
            "Ride Cup",
            "ライドベル",
            "ﾗｲﾄﾞ ｶｯﾌﾟ",
        ] {
            assert!(ride_bell_name(name), "{name}");
        }
        for name in [
            "051_Ride_Cymbal.ogg",
            "Cowbell_56_100.ogg",
            "cow_bell.wav",
            "BellTree.wav",
            "Sleigh Bells.ogg",
            "WindChime_bell.wav",
            "カウベル",
            "Ride.ogg",
            "",
        ] {
            assert!(!ride_bell_name(name), "{name}");
        }
    }

    #[test]
    fn heading_comments_are_not_names() {
        // DTXCreator のひな形の見出し（CY* Ride Bell）は手がかりにしない。ファイル名と見出しでない注釈は見る
        let chart = crate::load(
            "#WAV01 KAIJU-RIDEBLEED.ogg ;CY* Ride Bell\n#WAV02 ride2.ogg ;Ride Cup\n\
             #WAV03 RIDEBELL.ogg ;CY* Ride Cymbal 1\n"
                .as_bytes(),
        );
        assert!(!chart.ride_bell_named(1));
        assert!(chart.ride_bell_named(2));
        assert!(chart.ride_bell_named(3));
        assert!(!chart.ride_bell_named(4));
    }
}
