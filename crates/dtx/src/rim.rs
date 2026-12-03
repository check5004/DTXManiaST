//! スネアのリムの音符の見分け。
//!
//! DTX にはリムのレーンが無い（上流 DTXManiaNX にも仕組みは無い）。譜面の作者はスネアのレーンに
//! リムショットやクロススティックの音（`Rim_37_92.ogg`、`SideStick_37_92.ogg`、`037_Rimshot.ogg ;Snare Rim` など）を置いて表す。
//! そこで、音のファイル名と `#WAVzz` の行の注釈（DTXCreator が書く音の名前）から見当をつける。
//! 注釈のうち、ひな形の見出し（`SE1 Side Stick`、`SD Snare Drum 1` など）は入れた音と関係ないので見ない
//! （[`crate::sound_kind`] と同じ）。
//!
//! リムショットかクロススティックかは、名前から分かるときだけ [`RimName`] で返す。
//! クロススティックの方は名前で分かりやすい（side stick・cross stick・xstick・rim click・GM の 37 番）。
//! 「rimshot」は当てにならない。ドラムマシンや古い音源は 37 番のカチッという音を Rim Shot と呼ぶので、
//! `037_Rimshot.ogg ;CROSS STICK` のような名前がある。なので両方の手がかりがあればクロススティックを先にする。
//! 名前で決まらない音は、音そのもので分ける（`engine::stroke`）。

use std::collections::{HashMap, HashSet};

use crate::lane::DrumLane;
use crate::parse::Chart;
use crate::sound_kind::heading_comment;
use crate::timing::DrumNote;

/// 音の名前がリムの音らしいか。大文字と小文字、全角と半角のカタカナを問わない。
/// `rim`（`trim`・`prim`・`grim` の一部は除く）、`stick`（サイドスティック・クロススティック・`Xstick`）、
/// カタカナのリム・スティックを探す
pub fn is_rim_sound_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let rim = lower.match_indices("rim").any(|(i, _)| {
        !matches!(
            lower[..i].chars().next_back(),
            Some('t' | 'p' | 'g' | 'b' | 'c')
        )
    });
    rim || lower.contains("stick")
        || ["リム", "ﾘﾑ", "スティック", "ｽﾃｨｯｸ"]
            .iter()
            .any(|k| name.contains(k))
}

/// リムの音の名前から分かる、リムショットかクロススティックか
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RimName {
    /// クロススティック（side stick・cross stick・xstick・rim click・stick・37 番など）
    CrossStick,
    /// リムショット（rimshot・rim shot・open rim など。37 番でないもの）
    Rimshot,
    /// リムとだけ分かる（rim・リムだけ）
    Rim,
}

/// 区切り（空白・`_`・`-`）を抜いた小文字
fn squeeze(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-' | '　'))
        .collect()
}

/// 名前に、前後が数字でない `37` か `037` がある（GM の 37 番、サイドスティック）
fn has_gm37(name: &str) -> bool {
    let b = name.as_bytes();
    let digits = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    name.match_indices("37").any(|(i, _)| {
        let start = if i > 0 && b[i - 1] == b'0' { i - 1 } else { i };
        (start == 0 || !digits(start - 1)) && !digits(i + 2)
    })
}

/// リムの音の名前から、リムショットかクロススティックか。リムの音らしくなければ `None`（[`is_rim_sound_name`]）
pub fn rim_name(name: &str) -> Option<RimName> {
    if !is_rim_sound_name(name) {
        return None;
    }
    let sq = squeeze(name);
    let cross = sq.contains("stick")
        || sq.contains("cross")
        || sq.contains("rimclick")
        || has_gm37(name)
        || ["スティック", "ｽﾃｨｯｸ", "クロス", "ｸﾛｽ"]
            .iter()
            .any(|k| name.contains(k));
    if cross {
        return Some(RimName::CrossStick);
    }
    let shot = sq.contains("rimshot")
        || sq.contains("openrim")
        || ["リムショット", "ﾘﾑｼｮｯﾄ"].iter().any(|k| sq.contains(k));
    Some(if shot { RimName::Rimshot } else { RimName::Rim })
}

/// ファイル名と注釈の手がかりを合わせる（クロススティック、リムショット、リムの順に強い）
fn stronger(a: Option<RimName>, b: Option<RimName>) -> Option<RimName> {
    let rank = |n: Option<RimName>| match n {
        Some(RimName::CrossStick) => 3,
        Some(RimName::Rimshot) => 2,
        Some(RimName::Rim) => 1,
        None => 0,
    };
    if rank(b) > rank(a) { b } else { a }
}

impl Chart {
    /// `#WAVzz` の行の注釈のうち、音の名前として見るもの（見出しの注釈は除く）
    fn name_comment(&self, id: u16) -> Option<&str> {
        self.wav_comment(id).filter(|c| !heading_comment(c))
    }

    /// `#WAVzz` のリムの音の名前の手がかり（ファイル名と注釈の強い方）。リムの音らしくなければ `None`
    pub fn rim_name(&self, id: u16) -> Option<RimName> {
        stronger(
            self.wav(id).and_then(rim_name),
            self.name_comment(id).and_then(rim_name),
        )
    }

    /// スネアの音符に使われている音のうち、リムの音らしいものと、その名前の手がかり
    pub fn rim_names(&self, notes: &[DrumNote]) -> HashMap<u16, RimName> {
        notes
            .iter()
            .filter(|n| n.lane == DrumLane::SD)
            .filter_map(|n| Some((n.wav, self.rim_name(n.wav)?)))
            .collect()
    }

    /// `#WAVzz` がリムの音らしいか（ファイル名か注釈で見分ける。[`is_rim_sound_name`]）
    pub fn is_rim_wav(&self, id: u16) -> bool {
        self.wav(id).is_some_and(is_rim_sound_name)
            || self.name_comment(id).is_some_and(is_rim_sound_name)
    }

    /// スネアの音符に使われている音のうち、リムの音らしいものの番号
    pub fn rim_wavs(&self, notes: &[DrumNote]) -> HashSet<u16> {
        notes
            .iter()
            .filter(|n| n.lane == DrumLane::SD)
            .map(|n| n.wav)
            .filter(|&w| self.is_rim_wav(w))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rim_names() {
        // ユーザーの曲にあった名前
        for name in [
            "Rim_37_92.ogg",
            "SideStick_37_92.ogg",
            "037_Rimshot.ogg",
            "RimShot.ogg",
            "038_Snare_rimclick.ogg",
            "Stick.ogg",
            "Snare_Xstick2.wav",
            "YUMEYUME-SIDESTICK.XA",
            "rim_cut.wav",
            "Snare Rim",
            "CROSS STICK",
            "スネア リム",
            "ｻｲﾄﾞｽﾃｨｯｸ",
            "SnareRim.wav",
        ] {
            assert!(is_rim_sound_name(name), "{name}");
        }
        for name in [
            "Snare_38_92.ogg",
            "038_snare_lim_mn.ogg",
            "040_sn_rs_.ogg",
            "snare_trim.wav",
            "prime.ogg",
            "grim.wav",
            "brim.wav",
            "crimson.ogg",
            "HNG-SNARE3.ogg",
            "スネア",
            "",
        ] {
            assert!(!is_rim_sound_name(name), "{name}");
        }
    }

    #[test]
    fn rimshot_or_cross_stick_by_name() {
        use RimName::*;
        for (name, want) in [
            ("Rim_37_92.ogg", Some(CrossStick)),
            ("SideStick_37_92.ogg", Some(CrossStick)),
            ("037_Rimshot.ogg", Some(CrossStick)),
            ("Stick.ogg", Some(CrossStick)),
            ("Snare_Xstick2.wav", Some(CrossStick)),
            ("YUMEYUME-SIDESTICK.XA", Some(CrossStick)),
            ("038_Snare_rimclick.ogg", Some(CrossStick)),
            ("Rim Click", Some(CrossStick)),
            ("CROSS STICK", Some(CrossStick)),
            ("ｻｲﾄﾞｽﾃｨｯｸ", Some(CrossStick)),
            ("スネア リム クロス", Some(CrossStick)),
            ("RimShot.ogg", Some(Rimshot)),
            ("Snare_Rim_Shot.wav", Some(Rimshot)),
            ("open_rim.wav", Some(Rimshot)),
            ("リムショット", Some(Rimshot)),
            ("Rim_137.wav", Some(Rim)),
            ("rim_370.wav", Some(Rim)),
            ("SnareRim.wav", Some(Rim)),
            ("rim_cut.wav", Some(Rim)),
            ("スネア リム", Some(Rim)),
            ("Snare_38_92.ogg", None),
            ("038_snare_lim_mn.ogg", None),
        ] {
            assert_eq!(rim_name(name), want, "{name}");
        }
    }

    #[test]
    fn file_name_and_comment_together() {
        let chart = crate::load(
            "#BPM 120\n#WAV01 037_Rimshot.ogg\t;Snare Rim\n#WAV02 snare_b.ogg\t;CROSS STICK\n\
             #WAV03 RimShot.ogg\n#WAV04 rim_a.ogg\t;Rim Shot\n#WAV05 rim.ogg\n#WAV06 snare.ogg\n\
             #00112: 010203040506\n"
                .as_bytes(),
        );
        let notes = crate::TempoMap::build(&chart).drum_notes(&chart);
        let names = chart.rim_names(&notes);
        use RimName::*;
        assert_eq!(
            names,
            HashMap::from([
                (1, CrossStick),
                (2, CrossStick),
                (3, Rimshot),
                (4, Rimshot),
                (5, Rim)
            ])
        );
    }

    #[test]
    fn template_headings_are_not_rim_names() {
        // 番号付きのフォルダの曲（2026-12-03）。普通のスネアの音（胴鳴り +2〜+14 dB）にひな形の見出しが残っていた
        let chart = crate::load(
            "#BPM 120\n#WAV01 HNG-SNARE5.ogg\t;SE1 Side Stick\n#WAV02 UA-CLAP.ogg\t;SE1 Side Stick\n\
             #WAV03 HNG-STICK.ogg\t;SE1 Side Stick\n#WAV04 sn.ogg\t;SD Rim Shot\n#WAV05 sn_b.ogg\t;Snare Rim\n\
             #00112: 0102030405\n"
                .as_bytes(),
        );
        let notes = crate::TempoMap::build(&chart).drum_notes(&chart);
        assert_eq!(chart.rim_wavs(&notes), HashSet::from([3, 5]));
        assert_eq!(
            chart.rim_names(&notes),
            HashMap::from([(3, RimName::CrossStick), (5, RimName::Rim)])
        );
    }

    #[test]
    fn rim_wavs_of_snare_notes() {
        let chart = crate::load(
            "#BPM 120\n#WAV01 snare.ogg\n#WAV02 rim.ogg\n#WAV03 snare2.ogg ;Snare Rim\n#WAV04 stick.ogg\n\
             #00112: 01020300\n#00113: 04\n"
                .as_bytes(),
        );
        let notes = crate::TempoMap::build(&chart).drum_notes(&chart);
        let rims = chart.rim_wavs(&notes);
        // 04 はリムの名前でもバスドラムの音符なので入れない
        assert_eq!(rims, HashSet::from([2, 3]));
    }
}
