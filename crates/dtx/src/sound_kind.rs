//! ドラムのレーンに無い音（スプラッシュ、チャイナ、クラップなど）の見分け。
//!
//! DTX のドラムのレーンは 12 本だけで、スプラッシュやクラップのレーンは無い（上流 DTXManiaNX にも仕組みは無い）。
//! 譜面の作者はそうした音を近いレーンに置く（スプラッシュやチャイナはシンバルのレーン、クラップはスネアのレーンなど）。
//! そこでスネアのリム（[`crate::is_rim_sound_name`]）と同じく、音のファイル名と `#WAVzz` の行の注釈
//! （DTXCreator が書く音の名前）から見当をつける。名前で分からない音（`cymbal2.wav` など）は `None` で、
//! 今までどおりレーンの普通の音符として扱う。

use std::collections::HashMap;

use crate::lane::DrumLane;
use crate::parse::Chart;
use crate::timing::DrumNote;

/// ドラムのレーンに無い音の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SoundKind {
    /// スプラッシュ（シンバル。ハイハットのフットスプラッシュは入れない）
    Splash,
    /// チャイナ
    China,
    /// カウベル
    Cowbell,
    /// クラップ（手拍子）。スネアに重ねた音（`Snare Clap`）は入れない
    Clap,
    /// タンバリン
    Tambourine,
    /// シェイカー、マラカス、カバサ
    Shaker,
    /// そのほかの打楽器（トライアングル、ウッドブロック、クラベス、コンガ、ボンゴなど）
    Percussion,
}

impl SoundKind {
    pub const ALL: [SoundKind; 7] = [
        Self::Splash,
        Self::China,
        Self::Cowbell,
        Self::Clap,
        Self::Tambourine,
        Self::Shaker,
        Self::Percussion,
    ];

    /// 設定のファイルや記録に書く名前。一度出したら変えない
    pub fn key(self) -> &'static str {
        match self {
            Self::Splash => "splash",
            Self::China => "china",
            Self::Cowbell => "cowbell",
            Self::Clap => "clap",
            Self::Tambourine => "tambourine",
            Self::Shaker => "shaker",
            Self::Percussion => "percussion",
        }
    }

    /// [`SoundKind::key`] の逆
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }

    /// シンバル（追加のシンバルのパッドで叩けるもの）
    pub fn is_cymbal(self) -> bool {
        matches!(self, Self::Splash | Self::China)
    }

    /// [`SoundKind::ALL`] の何番目か（[`KindSet`] の印の位置）
    fn bit(self) -> u8 {
        1 << Self::ALL.iter().position(|&k| k == self).unwrap_or(0)
    }
}

/// ドラムのレーンに無い音の種類の組。追加のパッド 1 枚に、スプラッシュもカウベルもまとめて割り当てるときに使う
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct KindSet(u8);

impl KindSet {
    /// 空の組
    pub const EMPTY: KindSet = KindSet(0);
    /// すべての種類
    pub const ALL: KindSet = KindSet((1 << SoundKind::ALL.len()) - 1);

    /// 種類 1 つだけの組
    pub fn one(kind: SoundKind) -> Self {
        Self(kind.bit())
    }

    pub fn contains(self, kind: SoundKind) -> bool {
        self.0 & kind.bit() != 0
    }

    /// `other` の種類をすべて含む
    pub fn includes(self, other: KindSet) -> bool {
        self.0 & other.0 == other.0
    }

    /// `other` の種類を 1 つでも含む
    pub fn meets(self, other: KindSet) -> bool {
        self.0 & other.0 != 0
    }

    /// `other` の種類を足した組
    pub fn union(self, other: KindSet) -> Self {
        Self(self.0 | other.0)
    }

    /// `other` の種類を除いた組
    pub fn minus(self, other: KindSet) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// 含む種類（[`SoundKind::ALL`] の順）
    pub fn iter(self) -> impl Iterator<Item = SoundKind> {
        SoundKind::ALL
            .into_iter()
            .filter(move |&k| self.contains(k))
    }

    /// 設定のファイルに書く名前（種類の名前を `+` でつなぐ。`splash+cowbell`）
    pub fn key(self) -> String {
        self.iter()
            .map(SoundKind::key)
            .collect::<Vec<_>>()
            .join("+")
    }

    /// [`KindSet::key`] の逆。知らない名前が 1 つでもあるか、空なら `None`
    pub fn from_key(key: &str) -> Option<Self> {
        let mut set = Self::EMPTY;
        for k in key.split('+') {
            set = set.union(Self::one(SoundKind::from_key(k.trim())?));
        }
        (!set.is_empty()).then_some(set)
    }
}

impl FromIterator<SoundKind> for KindSet {
    fn from_iter<I: IntoIterator<Item = SoundKind>>(iter: I) -> Self {
        iter.into_iter()
            .fold(Self::EMPTY, |s, k| s.union(Self::one(k)))
    }
}

/// 名前の手がかり。英字は小文字にし、空白・`_`・`-`・`.` を除いた名前から探す（`Cow_Bell` → `cowbell`）。
/// カタカナは全角と半角の両方を並べる
const SPLASH: &[&str] = &["splash", "スプラッシュ", "ｽﾌﾟﾗｯｼｭ"];
const CHINA: &[&str] = &["china", "chinese", "チャイナ", "ﾁｬｲﾅ"];
const COWBELL: &[&str] = &["cowbell", "カウベル", "ｶｳﾍﾞﾙ"];
const CLAP: &[&str] = &["clap", "クラップ", "ｸﾗｯﾌﾟ", "手拍子"];
const TAMBOURINE: &[&str] = &["tamb", "タンバリン", "ﾀﾝﾊﾞﾘﾝ"];
const SHAKER: &[&str] = &[
    "shaker",
    "maraca",
    "cabasa",
    "シェイカー",
    "シェーカー",
    "ｼｪｲｶｰ",
    "ｼｪｰｶｰ",
    "マラカス",
    "ﾏﾗｶｽ",
    "カバサ",
    "ｶﾊﾞｻ",
];
const PERCUSSION: &[&str] = &[
    "triangle",
    "woodblock",
    "clave",
    "agogo",
    "conga",
    "bongo",
    "timbale",
    "guiro",
    "vibraslap",
    "whistle",
    "chime",
    "belltree",
    "castanet",
    "fingersnap",
    "トライアングル",
    "ｳｯﾄﾞﾌﾞﾛｯｸ",
    "ウッドブロック",
    "クラベス",
    "ｸﾗﾍﾞｽ",
    "アゴゴ",
    "コンガ",
    "ｺﾝｶﾞ",
    "ボンゴ",
    "ﾎﾞﾝｺﾞ",
    "ティンバレス",
    "ウィンドチャイム",
    "ﾁｬｲﾑ",
    "チャイム",
    "カスタネット",
];
/// ハイハットの音（`HH Splash` はフットスプラッシュ。シンバルのスプラッシュではない）
const HI_HAT: &[&str] = &[
    "hihat",
    "hh",
    "foot",
    "pedal",
    "ハイハット",
    "ﾊｲﾊｯﾄ",
    "フット",
    "ﾌｯﾄ",
    "ペダル",
    "ﾍﾟﾀﾞﾙ",
];
/// スネアの音（`Snare Clap` はスネアとして叩く音）
const SNARE: &[&str] = &["snare", "snr", "スネア", "ｽﾈｱ"];

/// 比べやすい形にする（英字は小文字、空白・`_`・`-`・`.` は除く）
fn squash(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, ' ' | '\u{3000}' | '_' | '-' | '.'))
        .flat_map(char::to_lowercase)
        .collect()
}

fn has(squashed: &str, keys: &[&str]) -> bool {
    keys.iter().any(|k| squashed.contains(k))
}

/// 英数字の語（`055_Rspl_lim_48.ogg` → `055`、`rspl`、`lim`、`48`、`ogg`）。英字は小文字
fn words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// スプラッシュの略（`spl`、右と左の `rspl`・`lspl`。`055_lc_spl_lim_mn.ogg` など）
fn splash_abbrev(words: &[String]) -> bool {
    words
        .iter()
        .any(|w| matches!(w.as_str(), "spl" | "rspl" | "lspl"))
}

/// 打楽器の略（`perc`、`percussion` で始まる語。`056_Perc_wood.ogg` など）
fn percussion_word(words: &[String]) -> bool {
    words.iter().any(|w| w.starts_with("perc"))
}

/// 音の名前（ファイル名か注釈）から種類の見当をつける。レーンは見ない（[`Chart::sound_kind`] がレーンで絞る）。
/// 大文字と小文字、全角と半角のカタカナ、区切りの空白・`_`・`-` を問わない
pub fn sound_kind_of_name(name: &str) -> Option<SoundKind> {
    let s = squash(name);
    let w = words(name);
    // チャイナのスプラッシュ（`China Splash`）はチャイナの音なので、チャイナを先に見る。
    // `machina` などの語の一部は除く
    if has(&s, CHINA) && !s.contains("machina") {
        return Some(SoundKind::China);
    }
    if has(&s, SPLASH) || splash_abbrev(&w) {
        return (!has(&s, HI_HAT)).then_some(SoundKind::Splash);
    }
    if has(&s, COWBELL) {
        return Some(SoundKind::Cowbell);
    }
    if has(&s, CLAP) {
        return (!has(&s, SNARE)).then_some(SoundKind::Clap);
    }
    if has(&s, TAMBOURINE) {
        return Some(SoundKind::Tambourine);
    }
    if has(&s, SHAKER) {
        return Some(SoundKind::Shaker);
    }
    if has(&s, PERCUSSION) || percussion_word(&w) {
        return Some(SoundKind::Percussion);
    }
    None
}

/// 音の名前でなく、見出しとして付いた注釈。1 語目がレーンの名前（`LC Splash Cymbal`）、レーンの名前と `*`
/// （`HH* Open Hi-hat`、`CY* Ride Cymbal 1`）、`SE` と数字（`SE1 Hand Clap`）で、そのあとに語が続くもの。
/// DTXCreator のひな形の見出しが、入れた音と関係なくそのまま残っている譜面がある。ユーザーの曲では、
/// 同じ `LC Splash Cymbal` がスナップ（HT）や左のシンバル（LC）の音にも付いていた（2026-12-02）。
/// 番号付きのフォルダの 24 曲では、ペダルハイハットの音に `SE1 Hand Clap`、クラッシュの音に `SE4 Tambourine`、
/// 普通のスネアの音に `SE1 Side Stick` と付いていた（2026-12-03）ので、種類やリムの手がかりにしない
pub(crate) fn heading_comment(comment: &str) -> bool {
    let mut words = comment
        .trim()
        .split(|c: char| c.is_whitespace() || matches!(c, '_' | '-' | ':'));
    let first = words.next().unwrap_or("").to_ascii_uppercase();
    let lane = DrumLane::from_name(first.strip_suffix('*').unwrap_or(&first)).is_some();
    let se = first
        .strip_prefix("SE")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    (lane || se) && words.any(|w| !w.is_empty())
}

impl Chart {
    /// `#WAVzz` の音を `lane` のレーンに置いたとき、ドラムのレーンに無い音か（名前で分からなければ `None`）。
    /// ファイル名で分からなければ注釈を見る（見出しの注釈は見ない。[`heading_comment`]）。ハイハットと左ペダルのレーンの
    /// スプラッシュは、ハイハットのフットスプラッシュなので入れない
    pub fn sound_kind(&self, id: u16, lane: DrumLane) -> Option<SoundKind> {
        let kind = self.wav(id).and_then(sound_kind_of_name).or_else(|| {
            self.wav_comment(id)
                .filter(|c| !heading_comment(c))
                .and_then(sound_kind_of_name)
        })?;
        let hi_hat_lane = matches!(lane, DrumLane::HH | DrumLane::HHO | DrumLane::LP);
        (!(kind == SoundKind::Splash && hi_hat_lane)).then_some(kind)
    }

    /// 音符に使われている音のうち、ドラムのレーンに無い音（音の番号とレーンの組ごと）
    pub fn sound_kinds(&self, notes: &[DrumNote]) -> HashMap<(u16, DrumLane), SoundKind> {
        let mut out = HashMap::new();
        for n in notes {
            let key = (n.wav, n.lane);
            if out.contains_key(&key) {
                continue;
            }
            if let Some(kind) = self.sound_kind(n.wav, n.lane) {
                out.insert(key, kind);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SoundKind::*;

    #[test]
    fn kind_sets() {
        let set: KindSet = [Splash, Cowbell].into_iter().collect();
        assert!(set.contains(Splash) && set.contains(Cowbell) && !set.contains(China));
        assert_eq!(set.iter().collect::<Vec<_>>(), [Splash, Cowbell]);
        assert_eq!(set.key(), "splash+cowbell");
        assert_eq!(KindSet::from_key("splash+cowbell"), Some(set));
        assert_eq!(KindSet::from_key("china"), Some(KindSet::one(China)));
        assert_eq!(KindSet::from_key("splash+bell"), None);
        assert_eq!(KindSet::from_key(""), None);
        assert_eq!(KindSet::ALL.iter().count(), SoundKind::ALL.len());
        assert!(KindSet::ALL.includes(set) && !set.includes(KindSet::ALL));
        assert!(set.meets(KindSet::one(Splash)) && !set.meets(KindSet::one(Clap)));
        assert_eq!(set.minus(KindSet::one(Splash)), KindSet::one(Cowbell));
        assert!(set.minus(set).is_empty());
    }

    #[test]
    fn names() {
        for (name, want) in [
            ("Splash_55_100.ogg", Splash),
            ("055_Splash.ogg", Splash),
            ("splash cymbal.wav", Splash),
            ("ｽﾌﾟﾗｯｼｭ", Splash),
            ("スプラッシュシンバル", Splash),
            ("China_52_90.ogg", China),
            ("CHINESE CYMBAL", China),
            ("China Splash", China),
            ("チャイナ", China),
            ("Cowbell_56_100.ogg", Cowbell),
            ("cow_bell.wav", Cowbell),
            ("Cow Bell", Cowbell),
            ("ｶｳﾍﾞﾙ", Cowbell),
            ("HandClap_39_100.ogg", Clap),
            ("039_Hand_Clap.ogg", Clap),
            ("claps.wav", Clap),
            ("クラップ", Clap),
            ("Tambourine_54_80.ogg", Tambourine),
            ("tamborine.wav", Tambourine),
            ("Tamb.ogg", Tambourine),
            ("タンバリン", Tambourine),
            ("Shaker_82_70.ogg", Shaker),
            ("maracas.wav", Shaker),
            ("Cabasa", Shaker),
            ("シェイカー", Shaker),
            ("Open Triangle", Percussion),
            ("wood_block_hi.wav", Percussion),
            ("Claves.ogg", Percussion),
            ("conga_hi.wav", Percussion),
            ("Finger Snap", Percussion),
            // 手元の曲（2026-12-02 に数えた 335 譜面）にあった名前
            ("China_52_92.ogg", China),
            ("052_ChineseCymbal.ogg", China),
            ("ROKI-CYMCHINARYT.OGG", China),
            ("HM-CHINARIGHTSOFT.ogg", China),
            ("057_Splash.ogg", Splash),
            ("077_splash__.ogg", Splash),
            ("055_Rspl_lim_48.ogg", Splash),
            ("055_lc_spl_lim_mn.ogg", Splash),
            ("clap1.WAV", Clap),
            ("037_CLAP1.ogg", Clap),
            ("045_Clap.ogg", Clap),
            ("tambourine.wav", Tambourine),
            ("Woodblock_Low.wav", Percussion),
            ("056_Perc_wood.ogg", Percussion),
        ] {
            assert_eq!(sound_kind_of_name(name), Some(want), "{name}");
        }
        for name in [
            "Crash_49_100.ogg",
            "Ride_51_90.ogg",
            "RideBell_53_100.ogg",
            "cymbal2.wav",
            "Snare_38_92.ogg",
            "Rim_37_92.ogg",
            // ハイハットのフットスプラッシュ
            "HH_Splash.ogg",
            "HiHat Foot Splash",
            "pedal_splash.wav",
            // スネアに重ねたクラップ
            "Snare+Clap.wav",
            "SnrClap_01.ogg",
            // 手元の曲にあった、普通のシンバルの名前（頭の数は GM の番号とは限らない。055_rc_2 は右のクラッシュ）
            "055_rc_2.ogg",
            "053_RideBell.ogg",
            "RideBell_53_92.ogg",
            "AA-BELL1.XA",
            "056_Bell.ogg",
            "054_crashmute.ogg",
            "KNN-CYMLEFTSWELL.ogg",
            "stack.ogg",
            "split.wav",
            "display.ogg",
            // 語の一部
            "machina.ogg",
            "",
        ] {
            assert_eq!(sound_kind_of_name(name), None, "{name}");
        }
    }

    #[test]
    fn kinds_of_notes() {
        let chart = crate::load(
            "#BPM 120\n#WAV01 crash.ogg\n#WAV02 Splash.ogg\n#WAV03 cymbal3.ogg ;China\n\
             #WAV04 HandClap.ogg\n#WAV05 snare.ogg\n\
             #00116: 01020300\n#00118: 02\n#00112: 0405\n"
                .as_bytes(),
        );
        let notes = crate::TempoMap::build(&chart).drum_notes(&chart);
        let kinds = chart.sound_kinds(&notes);
        assert_eq!(
            kinds,
            HashMap::from([
                ((2, DrumLane::CY), Splash),
                // ファイル名で分からなければ注釈を見る
                ((3, DrumLane::CY), China),
                ((4, DrumLane::SD), Clap),
            ])
        );
        // HHO のレーンのスプラッシュはフットスプラッシュなので入れない
        assert_eq!(chart.sound_kind(2, DrumLane::HHO), None);
        assert_eq!(chart.sound_kind(2, DrumLane::LP), None);
        assert_eq!(chart.sound_kind(2, DrumLane::LC), Some(Splash));
    }

    #[test]
    fn a_comment_that_names_a_lane_is_not_a_sound_name() {
        // ユーザーの曲で、スナップ（HT）や左のシンバル（LC）の音にも付いていた見出し
        let chart = crate::load(
            "#BPM 120\n#WAV01 HY-SNAP.ogg ;LC Splash Cymbal\n#WAV02 55.ogg ;LC Splash Cymbal\n\
             #WAV03 WWS-CHINALEFT1.ogg ;LC Splash Cymbal\n#WAV04 cymbal3.ogg ;Splash Cymbal\n\
             #00114: 01\n#0011A: 0203\n#00116: 04\n"
                .as_bytes(),
        );
        assert_eq!(chart.sound_kind(1, DrumLane::HT), None);
        assert_eq!(chart.sound_kind(2, DrumLane::LC), None);
        // ファイル名で分かればそちら
        assert_eq!(chart.sound_kind(3, DrumLane::LC), Some(China));
        // レーンの名前で始まらない注釈は今までどおり見る
        assert_eq!(chart.sound_kind(4, DrumLane::CY), Some(Splash));
        assert!(heading_comment("cy crash"));
        assert!(!heading_comment("LC"));
        assert!(!heading_comment("Clap"));
    }

    #[test]
    fn template_headings_are_not_sound_names() {
        // 番号付きのフォルダの曲（2026-12-03）。DTXCreator のひな形の見出しが、入れた音と関係なく残っている
        let chart = crate::load(
            "#BPM 120\n#WAV01 HNG-PHIHAT.ogg\t;SE1 Hand Clap\n#WAV02 HRS-CYMRIGHT2.ogg\t;SE4 Tambourine\n\
             #WAV03 KAIJU-RIDEBLEED.ogg\t;SE1 Cowbell\n#WAV04 HY-OHIHAT.ogg\t;SE3 Vibra Slap\n\
             #WAV05 UA-CLAP.ogg\t;SE1 Side Stick\n#WAV06 se06.ogg\t;CY* China\n#WAV07 se07.ogg\t;Cowbell\n\
             #0011B: 01\n#00116: 0206\n#00119: 0307\n#00118: 04\n#00112: 05\n"
                .as_bytes(),
        );
        assert_eq!(chart.sound_kind(1, DrumLane::LP), None);
        assert_eq!(chart.sound_kind(2, DrumLane::CY), None);
        assert_eq!(chart.sound_kind(3, DrumLane::RD), None);
        assert_eq!(chart.sound_kind(4, DrumLane::HHO), None);
        assert_eq!(chart.sound_kind(6, DrumLane::CY), None);
        // ファイル名で分かればそちら
        assert_eq!(chart.sound_kind(5, DrumLane::SD), Some(Clap));
        // 見出しでない注釈は今までどおり見る
        assert_eq!(chart.sound_kind(7, DrumLane::RD), Some(Cowbell));
        for c in [
            "SE1 Hand Clap",
            "se12 Tambourine",
            "HH* Open Hi-hat",
            "CY* Ride Cymbal 1",
        ] {
            assert!(heading_comment(c), "{c}");
        }
        for c in [
            "SE1",
            "SE Clap",
            "SEX Cowbell",
            "Hand Clap",
            "Snare Rim",
            "CROSS STICK",
        ] {
            assert!(!heading_comment(c), "{c}");
        }
    }

    #[test]
    fn keys_round_trip() {
        for k in SoundKind::ALL {
            assert_eq!(SoundKind::from_key(k.key()), Some(k));
        }
        assert!(Splash.is_cymbal() && China.is_cymbal());
        assert!(!Clap.is_cymbal());
    }
}
