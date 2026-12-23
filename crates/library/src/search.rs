//! 曲の検索。曲名・アーティスト・BOX やフォルダの名前に、打った言葉がすべて入っている曲を探す。
//!
//! 大文字と小文字、全角と半角、ひらがなとカタカナ、アクセント記号の有無、空白や記号は区別しない
//! （[`fold`] で同じ形にそろえてから比べる）。

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};

use crate::{Library, Node, Song};

/// 比べるための形にそろえる
fn fold(s: &str) -> String {
    let apart = DecomposingNormalizerBorrowed::new_nfkd().normalize(s);
    // アクセント記号は外し、濁点と半濁点は文字に戻す（「か」と「が」は別の文字）
    let bare: String = apart
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    let whole = ComposingNormalizerBorrowed::new_nfc().normalize(&bare);
    let chars = || {
        whole
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .map(hiragana)
    };
    let letters: String = chars().filter(|c| c.is_alphanumeric()).collect();
    if letters.is_empty() {
        // 記号だけの名前は、記号のまま比べる
        chars().collect()
    } else {
        letters
    }
}

/// カタカナをひらがなに（ァ〜ヶ と、くり返しのヽヾ）
fn hiragana(c: char) -> char {
    match c {
        '\u{30a1}'..='\u{30f6}' | '\u{30fd}' | '\u{30fe}' => {
            char::from_u32(c as u32 - 0x60).unwrap_or(c)
        }
        _ => c,
    }
}

/// 曲 1 つの、比べる名前
struct Entry {
    /// 曲名（set.def の名前と、譜面ごとの名前）
    title: Vec<String>,
    artist: Vec<String>,
    /// いる BOX の名前（外から）と、曲のフォルダの名前
    place: Vec<String>,
}

impl Entry {
    fn new(song: &Song, boxes: &[&str]) -> Self {
        let charts = || song.charts.iter().flatten();
        let folder = song.dir.file_name().map(|n| n.to_string_lossy());
        Self {
            title: folded(
                std::iter::once(song.title.as_str()).chain(charts().map(|c| c.head.title.as_str())),
            ),
            artist: folded(
                std::iter::once(song.artist.as_str())
                    .chain(charts().map(|c| c.head.artist.as_str())),
            ),
            place: folded(boxes.iter().copied().chain(folder.as_deref())),
        }
    }

    /// 言葉がすべて入っていれば、近さ（小さいほど近い）
    fn rank(&self, words: &[String]) -> Option<u8> {
        let has = |names: &[String], w: &String| names.iter().any(|n| n.contains(w.as_str()));
        let all = |f: &dyn Fn(&String) -> bool| words.iter().all(f);
        if all(&|w| has(&self.title, w)) {
            let starts = |w: &String| self.title.iter().any(|t| t.starts_with(w.as_str()));
            return Some(u8::from(!words.first().is_some_and(starts)));
        }
        if all(&|w| has(&self.title, w) || has(&self.artist, w)) {
            return Some(2);
        }
        all(&|w| has(&self.title, w) || has(&self.artist, w) || has(&self.place, w)).then_some(3)
    }
}

/// そろえた名前を、同じものと空のものを除いて並べる
fn folded<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let f = fold(n);
        if !f.is_empty() && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// 曲の名前をあらかじめそろえておいたもの（1 字打つたびに探すため）
#[derive(Default)]
pub struct Index {
    entries: Vec<Entry>,
}

impl Index {
    pub fn new(library: &Library) -> Self {
        fn walk<'a>(nodes: &'a [Node], boxes: &mut Vec<&'a str>, out: &mut Vec<Entry>) {
            for n in nodes {
                match n {
                    Node::Song(s) => out.push(Entry::new(s, boxes)),
                    Node::Box(b) => {
                        boxes.push(&b.title);
                        walk(&b.nodes, boxes, out);
                        boxes.pop();
                    }
                }
            }
        }
        let mut entries = Vec::new();
        walk(&library.nodes, &mut Vec::new(), &mut entries);
        Self { entries }
    }

    /// `text` を空白で分けた言葉がすべて入っている曲の、[`Library::all_songs`] での番号。
    /// 曲名の頭から合うもの、曲名に入っているもの、アーティスト、BOX やフォルダの名前の順（同じなら元の並び）
    pub fn find(&self, text: &str) -> Vec<usize> {
        let words: Vec<String> = text
            .split_whitespace()
            .map(fold)
            .filter(|w| !w.is_empty())
            .collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(u8, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((e.rank(&words)?, i)))
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(_, i)| i).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SongBox, SongChart};

    #[test]
    fn names_are_folded_to_one_form() {
        assert_eq!(fold("Ｎｅｏｎ　Skyline"), "neonskyline");
        assert_eq!(fold("ドラムﾄﾞﾗﾑ"), "どらむどらむ");
        assert_eq!(fold("Beyoncé"), "beyonce");
        assert_eq!(fold("Don't Stop!"), "dontstop");
        assert_eq!(fold("らき☆すた"), "らきすた");
        // 濁点は残す
        assert_ne!(fold("はた"), fold("はだ"));
        // 記号だけなら、記号のまま
        assert_eq!(fold("!!!"), "!!!");
        assert_eq!(fold("∞"), "∞");
    }

    fn song(title: &str, artist: &str, folder: &str) -> Node {
        let mut charts: [Option<SongChart>; crate::LEVELS] = Default::default();
        charts[0] = Some(SongChart {
            label: String::new(),
            path: format!("/s/{folder}/mas.dtx").into(),
            head: crate::ChartHead {
                title: format!("{title} [MASTER]"),
                artist: artist.to_owned(),
                ..Default::default()
            },
        });
        Node::Song(Box::new(Song {
            title: title.to_owned(),
            artist: artist.to_owned(),
            genre: String::new(),
            dir: format!("/s/{folder}").into(),
            set_def_block: None,
            charts,
        }))
    }

    #[test]
    fn finds_songs_that_hold_every_word() {
        let library = Library {
            nodes: vec![
                song("Golden Signal", "Mono Parade", "gs"),
                Node::Box(SongBox {
                    title: "アニメ・ゲーム".to_owned(),
                    nodes: vec![
                        song("千本の桜", "クジラ座", "senbon"),
                        song("Signal Red", "佐藤と電柱", "sr"),
                    ],
                    ..Default::default()
                }),
                song("Quiet Room", "The Signals", "qr"),
            ],
            songs: 4,
            ..Default::default()
        };
        let index = Index::new(&library);
        let names = |text: &str| -> Vec<String> {
            let all = library.all_songs();
            let found = index.find(text);
            found.iter().map(|&i| all[i].title.clone()).collect()
        };
        // 曲名の頭から合うもの、曲名の途中、アーティストの順
        assert_eq!(
            names("signal"),
            ["Signal Red", "Golden Signal", "Quiet Room"]
        );
        // 言葉を足すと絞れる。曲名とアーティストに分かれていてもよい
        assert_eq!(names("signal mono"), ["Golden Signal"]);
        assert_eq!(names("ゴールデン"), Vec::<String>::new());
        // ひらがなでカタカナのアーティスト、BOX の名前、曲のフォルダの名前
        assert_eq!(names("くじら"), ["千本の桜"]);
        assert_eq!(names("げーむ"), ["千本の桜", "Signal Red"]);
        assert_eq!(names("SENBON"), ["千本の桜"]);
        // 譜面のほうの曲名
        assert_eq!(names("room master"), ["Quiet Room"]);
        // 何も打っていなければ何も返さない
        assert_eq!(names("  "), Vec::<String>::new());
    }
}
