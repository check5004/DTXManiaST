//! シンバルのチョーク（叩いたシンバルを握って音を止める）。DTXManiaST と DTX Web Editor だけの書き方。
//!
//! シンバルのレーンのチャンネルに [`CHOKE_OFFSET`] を足したチャンネル（左シンバル 0x4A・右シンバル 0x46・
//! ライド 0x49）に、止める所を書く（値は何でもよく、エディタは 01 を書く）。止めるのは、同じレーンで
//! その前に鳴ったシンバル。ハイハットはペダルで止めるので無い。
//!
//! 上流の DTXMania はこのチャンネルを知らないチップとして読み、何もしない（音も判定も無い）ので、
//! チョークを書いた譜面もそのまま遊べる。

use std::borrow::Cow;

use crate::number::{parse_hex2, parse_measure};
use crate::{Chart, DrumLane, NotePos, TempoMap};

/// シンバルのレーンのチャンネルに足すと、そのレーンのチョークのチャンネルになる
pub const CHOKE_OFFSET: u8 = 0x30;

/// チョークを書けるレーン
pub const CHOKE_LANES: [DrumLane; 3] = [DrumLane::LC, DrumLane::CY, DrumLane::RD];

/// チャンネル `ch` がチョークのチャンネルなら、止めるシンバルのレーン
pub fn choke_lane(ch: u8) -> Option<DrumLane> {
    let lane = DrumLane::from_channel(ch.checked_sub(CHOKE_OFFSET)?)?;
    CHOKE_LANES.contains(&lane).then_some(lane)
}

/// レーン `lane` のチョークのチャンネル（シンバルでなければ None）
pub fn choke_channel(lane: DrumLane) -> Option<u8> {
    CHOKE_LANES
        .contains(&lane)
        .then(|| lane.channel() + CHOKE_OFFSET)
}

/// 譜面に書いたチョーク 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choke {
    /// 止める時刻（曲頭からのミリ秒）
    pub ms: f64,
    /// 止めるシンバルのレーン
    pub lane: DrumLane,
    /// 譜面上の位置
    pub at: NotePos,
}

impl Chart {
    /// チョークを書いてある
    pub fn has_chokes(&self) -> bool {
        self.chips.iter().any(|c| choke_lane(c.channel).is_some())
    }
}

impl TempoMap {
    /// 譜面のチョーク（時刻の順。同じ時刻はレーンの順。同じ所に 2 つ書いてあれば 1 つにする）
    pub fn chokes(&self, chart: &Chart) -> Vec<Choke> {
        let mut chokes: Vec<Choke> = chart
            .chips
            .iter()
            .filter_map(|c| {
                choke_lane(c.channel).map(|lane| Choke {
                    ms: self.beat_to_ms(self.beat_of(c)),
                    lane,
                    at: NotePos::of(c),
                })
            })
            .collect();
        chokes.sort_by(|a, b| a.ms.total_cmp(&b.ms).then(a.lane.cmp(&b.lane)));
        chokes.dedup_by(|a, b| a.lane == b.lane && a.at == b.at);
        chokes
    }
}

/// 書き足す 1 行の分け目の数の上限（これより細かい位置は、この分け目に寄せる）
const MAX_DIV: u32 = 384;

/// 小節の番号を 3 文字で（先頭だけ 36 進数。`Z99` まで）
fn measure_label(m: u32) -> Option<String> {
    let head = char::from_digit(m / 100, 36)?.to_ascii_uppercase();
    Some(format!("{head}{:02}", m % 100))
}

fn lcm(a: u32, b: u32) -> u32 {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    a / x.max(1) * b
}

/// チョークを書く行（`#mmmCC: 00010000` の形）。小節とレーンごとに 1 行、小節の順
pub fn choke_lines(chokes: &[(DrumLane, NotePos)]) -> Vec<String> {
    let mut groups: Vec<((u32, u8), Vec<NotePos>)> = Vec::new();
    for &(lane, at) in chokes {
        let Some(ch) = choke_channel(lane) else {
            continue;
        };
        match groups.iter_mut().find(|(k, _)| *k == (at.measure, ch)) {
            Some((_, list)) => list.push(at),
            None => groups.push(((at.measure, ch), vec![at])),
        }
    }
    groups.sort_by_key(|(k, _)| *k);
    groups
        .into_iter()
        .filter_map(|((m, ch), list)| {
            let label = measure_label(m)?;
            let div = list
                .iter()
                .try_fold(1u32, |acc, p| {
                    let l = lcm(acc, p.den.max(1));
                    (l <= MAX_DIV).then_some(l)
                })
                .unwrap_or(MAX_DIV);
            let mut cells = vec![false; div as usize];
            for p in &list {
                let i = (u64::from(p.num) * u64::from(div) + u64::from(p.den.max(1)) / 2)
                    / u64::from(p.den.max(1));
                if let Some(c) = cells.get_mut(i as usize) {
                    *c = true;
                }
            }
            let data: String = cells.iter().map(|&c| if c { "01" } else { "00" }).collect();
            Some(format!("#{label}{ch:02X}: {data}"))
        })
        .collect()
}

/// ファイルの文字の単位（BOM の UTF-16 なら 2 バイト、ほかは 1 バイト）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Units {
    Bytes,
    Utf16Le,
    Utf16Be,
}

impl Units {
    fn of(bytes: &[u8]) -> Self {
        if bytes.starts_with(&[0xFF, 0xFE]) {
            Self::Utf16Le
        } else if bytes.starts_with(&[0xFE, 0xFF]) {
            Self::Utf16Be
        } else {
            Self::Bytes
        }
    }

    /// 中身を文字の単位に分ける（BOM も 1 つの単位）。UTF-16 で余った 1 バイトは最後に別に返す
    fn split(self, bytes: &[u8]) -> (Vec<u16>, &[u8]) {
        match self {
            Self::Bytes => (bytes.iter().map(|&b| u16::from(b)).collect(), &[]),
            Self::Utf16Le | Self::Utf16Be => {
                let chunks = bytes.chunks_exact(2);
                let rest = chunks.remainder();
                let units = chunks
                    .map(|c| {
                        let pair = [c[0], c[1]];
                        if self == Self::Utf16Le {
                            u16::from_le_bytes(pair)
                        } else {
                            u16::from_be_bytes(pair)
                        }
                    })
                    .collect();
                (units, rest)
            }
        }
    }

    fn put(self, units: &[u16], out: &mut Vec<u8>) {
        for &u in units {
            match self {
                Self::Bytes => out.push(u as u8),
                Self::Utf16Le => out.extend_from_slice(&u.to_le_bytes()),
                Self::Utf16Be => out.extend_from_slice(&u.to_be_bytes()),
            }
        }
    }
}

const LF: u16 = b'\n' as u16;
const CR: u16 = b'\r' as u16;

/// 改行のあとで分けた行（改行も行に含める。最後の行は改行が無いこともある）
fn lines_of(units: &[u16]) -> impl Iterator<Item = &[u16]> {
    units.split_inclusive(|&u| u == LF)
}

/// 行の改行を除いた中身
fn content(line: &[u16]) -> &[u16] {
    let line = line.strip_suffix(&[LF]).unwrap_or(line);
    line.strip_suffix(&[CR]).unwrap_or(line)
}

/// チョークを書いた行（`#mmmCC` の `CC` がチョークのチャンネル）
fn is_choke_line(line: &[u16]) -> bool {
    let blank = |u: &u16| *u == u16::from(b' ') || *u == u16::from(b'\t');
    let s = content(line);
    let s = &s[s.iter().take_while(|u| blank(u)).count()..];
    let Some(s) = s.strip_prefix(&[u16::from(b'#')]) else {
        return false;
    };
    let s = &s[s.iter().take_while(|u| blank(u)).count()..];
    let end = s
        .iter()
        .position(|&u| b": \t;".iter().any(|&b| u == u16::from(b)))
        .unwrap_or(s.len());
    let cmd = &s[..end];
    if cmd.len() != 5 || cmd.iter().any(|&u| u >= 0x80) {
        return false;
    }
    let cmd: String = cmd.iter().map(|&u| char::from(u as u8)).collect();
    parse_measure(&cmd[..3]).is_some() && parse_hex2(&cmd[3..]).and_then(choke_lane).is_some()
}

/// 譜面のファイルの中身 `bytes` の最後に、チョークの行（[`choke_lines`]）を書き足す。
/// 文字コード（BOM のある UTF-16 か、そのほか）と改行（CRLF か LF）は元の譜面に合わせる。
/// 元の最後の行に改行が無ければ、行の前に改行を置いて最後は改行で終えない（[`without_choke_lines`] で元に戻るように）
pub fn append_chokes(bytes: &[u8], chokes: &[(DrumLane, NotePos)]) -> Vec<u8> {
    let lines = choke_lines(chokes);
    let units = Units::of(bytes);
    let (text, rest) = units.split(bytes);
    let mut out = bytes.to_vec();
    if lines.is_empty() {
        return out;
    }
    // UTF-16 で 1 バイト余っていれば、行の区切りが崩れるので書き足さない
    if !rest.is_empty() {
        return out;
    }
    let crlf = match text.iter().position(|&u| u == LF) {
        Some(i) => i > 0 && text[i - 1] == CR,
        None => true,
    };
    let newline: &[u16] = if crlf { &[CR, LF] } else { &[LF] };
    // BOM だけの中身も、改行で終わっているものとして扱う
    let body = match units {
        Units::Bytes => &text[..],
        _ => &text[1..],
    };
    let ends_with_newline = body.is_empty() || body.last() == Some(&LF);
    let mut add: Vec<u16> = Vec::new();
    for line in &lines {
        if !ends_with_newline {
            add.extend_from_slice(newline);
        }
        add.extend(line.bytes().map(u16::from));
        if ends_with_newline {
            add.extend_from_slice(newline);
        }
    }
    units.put(&add, &mut out);
    out
}

/// 中身からチョークの行を除いたもの（記録で譜面を見分けるハッシュに使い、チョークを書き足しても同じ譜面とする）。
/// [`append_chokes`] で足した行は、ちょうど足す前の中身に戻る。チョークの行が無ければ中身そのもの
pub fn without_choke_lines(bytes: &[u8]) -> Cow<'_, [u8]> {
    let units = Units::of(bytes);
    let (text, rest) = units.split(bytes);
    if !lines_of(&text).any(is_choke_line) {
        return Cow::Borrowed(bytes);
    }
    let mut kept: Vec<u16> = Vec::with_capacity(text.len());
    let mut last_was_choke = false;
    for line in lines_of(&text) {
        last_was_choke = is_choke_line(line);
        if !last_was_choke {
            kept.extend_from_slice(line);
        }
    }
    // 最後の行がチョークで改行が無ければ、その前に置いた改行も除く
    if last_was_choke && text.last() != Some(&LF) && kept.last() == Some(&LF) {
        kept.pop();
        if kept.last() == Some(&CR) {
            kept.pop();
        }
    }
    let mut out = Vec::with_capacity(bytes.len());
    units.put(&kept, &mut out);
    out.extend_from_slice(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn choke_channels_are_the_cymbal_lanes_plus_0x30() {
        assert_eq!(choke_lane(0x4A), Some(DrumLane::LC));
        assert_eq!(choke_lane(0x46), Some(DrumLane::CY));
        assert_eq!(choke_lane(0x49), Some(DrumLane::RD));
        // ハイハット（0x41）・スネア（0x42）・ボーナス（0x4C〜）はチョークでない
        for ch in [0x41, 0x42, 0x48, 0x4C, 0x16, 0x00, 0x0F] {
            assert_eq!(choke_lane(ch), None, "{ch:#x}");
        }
        for lane in CHOKE_LANES {
            assert_eq!(choke_lane(choke_channel(lane).unwrap()), Some(lane));
        }
        assert_eq!(choke_channel(DrumLane::HH), None);
    }

    #[test]
    fn chokes_are_timed_like_notes_and_not_counted_as_notes() {
        let c = parse(
            "#BPM 120\n#00116: 01000000\n#00146: 00010000\n#0014A: 01\n#0014A: 01\n#00249: 0001\n",
        );
        let t = TempoMap::build(&c);
        assert_eq!(t.drum_notes(&c).len(), 1);
        let chokes = t.chokes(&c);
        let got: Vec<(f64, DrumLane)> = chokes.iter().map(|c| (c.ms, c.lane)).collect();
        assert_eq!(
            got,
            vec![
                (2000.0, DrumLane::LC),
                (2500.0, DrumLane::CY),
                (5000.0, DrumLane::RD)
            ]
        );
        assert_eq!(
            chokes[2].at,
            NotePos {
                measure: 2,
                num: 1,
                den: 2
            }
        );
    }

    fn chokes_in(bytes: &[u8]) -> Vec<(DrumLane, NotePos)> {
        let c = crate::load(bytes);
        let t = TempoMap::build(&c);
        t.chokes(&c).into_iter().map(|c| (c.lane, c.at)).collect()
    }

    #[test]
    fn choke_lines_share_one_line_per_measure_and_lane() {
        let lines = choke_lines(&[
            (DrumLane::CY, NotePos::new(1, 1, 4)),
            (DrumLane::LC, NotePos::new(1, 0, 1)),
            (DrumLane::CY, NotePos::new(1, 1, 3)),
            (DrumLane::RD, NotePos::new(1223, 1, 2)),
            // ハイハットにはチョークが無い
            (DrumLane::HH, NotePos::new(1, 1, 2)),
        ]);
        assert_eq!(
            lines,
            vec![
                "#00146: 000000010100000000000000".to_owned(),
                "#0014A: 01".to_owned(),
                "#C2349: 0001".to_owned(),
            ]
        );
    }

    /// 書き足すと読めて、チョークの行を除くと書き足す前とちょうど同じ
    fn round_trip(original: &[u8]) {
        let add = [
            (DrumLane::CY, NotePos::new(1, 1, 4)),
            (DrumLane::RD, NotePos::new(2, 1, 2)),
        ];
        let written = append_chokes(original, &add);
        assert_ne!(written, original);
        assert_eq!(
            chokes_in(&written),
            vec![
                (DrumLane::CY, NotePos::new(1, 1, 4)),
                (DrumLane::RD, NotePos::new(2, 1, 2))
            ]
        );
        assert_eq!(&*without_choke_lines(&written), original);
        // 書き足す前の中身はそのまま（コピーしない）
        assert!(matches!(without_choke_lines(original), Cow::Borrowed(_)));
    }

    #[test]
    fn appended_chokes_keep_the_encoding_and_line_endings() {
        let sjis_crlf: &[u8] = b"#TITLE \x83\x65\x83\x58\x83\x67\r\n#BPM 120\r\n#00116: 01\r\n";
        round_trip(sjis_crlf);
        let written = append_chokes(sjis_crlf, &[(DrumLane::CY, NotePos::new(1, 1, 4))]);
        assert!(written.ends_with(b"#00116: 01\r\n#00146: 00010000\r\n"));

        let lf: &[u8] = b"#BPM 120\n#00116: 01\n";
        round_trip(lf);
        let written = append_chokes(lf, &[(DrumLane::CY, NotePos::new(1, 1, 4))]);
        assert!(written.ends_with(b"#00116: 01\n#00146: 00010000\n"));

        // 最後の行に改行が無い
        let open: &[u8] = b"#BPM 120\r\n#00116: 01";
        round_trip(open);
        let written = append_chokes(open, &[(DrumLane::CY, NotePos::new(1, 1, 4))]);
        assert!(written.ends_with(b"#00116: 01\r\n#00146: 00010000"));

        // BOM のある UTF-16 LE と BE
        let text = "#TITLE テスト\r\n#BPM 120\r\n#00116: 01\r\n";
        let mut le = vec![0xFF, 0xFE];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        round_trip(&le);
        let mut be = vec![0xFE, 0xFF];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        round_trip(&be);
    }

    #[test]
    fn only_choke_channels_are_left_out_of_the_hash_text() {
        // #WAV4A や #BPM46 はチョークの行でない。小節の行でも 46 以外のチャンネルは残す
        let text: &[u8] = b"#WAV4A: a.wav\n#BPM46: 120\n#00116: 01\n # 00146 : 01 ; spaced\n#0014a: 01\n#00145: 01\n";
        assert_eq!(
            &*without_choke_lines(text),
            b"#WAV4A: a.wav\n#BPM46: 120\n#00116: 01\n#00145: 01\n"
        );
    }
}
