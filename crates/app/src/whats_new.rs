//! アップデートの変更点（リリースの説明の「このバージョンの主な変更」と同じ文）。
//!
//! 文は `.github/release/changes/` の `<バージョン>.md`（日本語）と `<バージョン>.en.md`（英語）で、
//! バージョンを上げるときに書く（`docs/releasing.md`）。
//!
//! - 入れる前: 新しいバージョンの分は、アップデートを確かめるときに読む一覧（Velopack の releases.win.json）に
//!   入っている（`.github/release/velopack.sh` が 2 つの言語をまとめて入れる）。読むための通信は増えない
//! - 入れたあと: 全部のバージョンの分を exe に埋め込んであり、タイトルの行と設定の「変更点」から読む
//!
//! 画面の言語の文が無いバージョンは出さない。

use i18n::t;
use velopack::{UpdateInfo, VelopackAsset};

use crate::reader::Part;
use crate::update::numbers;

#[derive(rust_embed::Embed)]
#[folder = "../../.github/release/changes/"]
struct Files;

/// 2 つの言語をまとめた文の、それぞれの始まりの行（`.github/release/velopack.sh` と同じ）
const EN: &str = "# English";
const JA: &str = "# 日本語";

/// 1 つのバージョンの変更点
#[derive(Debug, Clone, PartialEq)]
pub struct Notes {
    pub version: String,
    parts: Vec<Part>,
}

impl Notes {
    fn new(version: &str, markdown: &str) -> Option<Self> {
        let parts = parse(markdown);
        (!parts.is_empty()).then(|| Self {
            version: version.to_owned(),
            parts,
        })
    }
}

/// 埋め込んだ、画面の言語の文
fn embedded(version: &str) -> Option<String> {
    let name = if i18n::is_ja() {
        format!("{version}.md")
    } else {
        format!("{version}.en.md")
    };
    let file = Files::get(&name)?;
    Some(String::from_utf8_lossy(&file.data).into_owned())
}

/// 埋め込んだ全部のバージョンの変更点（新しい順）
pub fn all() -> Vec<Notes> {
    let mut versions: Vec<String> = Files::iter()
        .filter_map(|f| f.strip_suffix(".md").map(str::to_owned))
        .filter(|v| numbers(v).is_some())
        .collect();
    versions.sort_by_key(|v| std::cmp::Reverse(numbers(v)));
    versions
        .iter()
        .filter_map(|v| Notes::new(v, &embedded(v)?))
        .collect()
}

/// `previous` から `current` に上げて変わったところ（新しい順）。`previous` が分からなければ `current` の分だけ
pub fn since(previous: &str, current: &str) -> Vec<Notes> {
    let (from, to) = (numbers(previous), numbers(current));
    all()
        .into_iter()
        .filter(|n| {
            let v = numbers(&n.version);
            v == to || from.is_some() && from < v && v < to
        })
        .filter(|_| from < to)
        .collect()
}

/// 見つけた新しいバージョンの変更点（新しい順）。いくつか先のバージョンなら、間の差分にも入っているのでつなぐ
pub fn of_update(info: &UpdateInfo) -> Vec<Notes> {
    let mut out: Vec<Notes> = Vec::new();
    let assets = std::iter::once(&info.TargetFullRelease).chain(info.DeltasToTarget.iter().rev());
    for a in assets {
        if !out.iter().any(|n| n.version == a.Version) {
            out.extend(of_asset(a));
        }
    }
    out
}

/// パッケージ 1 つに入っている変更点（無ければ None）
pub fn of_asset(asset: &VelopackAsset) -> Option<Notes> {
    Notes::new(&asset.Version, &pick(&asset.NotesMarkdown))
}

/// 2 つの言語をまとめた文から、画面の言語の分
fn pick(both: &str) -> String {
    let head = t(EN, JA);
    let mut mine = false;
    let mut out = String::new();
    for line in both.lines() {
        if line.starts_with("# ") {
            mine = line.trim_end() == head;
        } else if mine {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// 画面を確かめるための見せかけの新しいバージョン（[`crate::update`]）に付ける文（今のバージョンの分）
pub fn sample() -> String {
    let read = |name: String| {
        let file = Files::get(&name).map(|f| String::from_utf8_lossy(&f.data).into_owned());
        file.unwrap_or_default()
    };
    let v = crate::version::CURRENT;
    let (en, ja) = (read(format!("{v}.en.md")), read(format!("{v}.md")));
    format!("{EN}\n{en}\n{JA}\n{ja}")
}

/// 板に並べる形に。バージョンがいくつかあれば、それぞれに見出しを付ける
pub fn parts(notes: &[Notes]) -> Vec<Part> {
    let mut out = Vec::new();
    for n in notes {
        if notes.len() > 1 {
            out.push(Part::Heading(format!("v{}", n.version)));
        }
        out.extend(n.parts.iter().cloned());
    }
    out
}

/// 変更点の Markdown（2 段の箇条書き。項目の頭の太字が題）を読む
fn parse(markdown: &str) -> Vec<Part> {
    let mut out = Vec::new();
    for line in markdown.lines() {
        let text = line.trim_start();
        let nested = text.len() < line.len();
        let Some(item) = text.strip_prefix("- ") else {
            if !text.trim().is_empty() {
                out.push(Part::Text(plain(text)));
            }
            continue;
        };
        let titled = item.strip_prefix("**").and_then(|s| s.split_once("**"));
        match titled {
            Some((title, rest)) if !nested => {
                out.push(Part::Lead(plain(title)));
                if !rest.trim().is_empty() {
                    out.push(Part::Text(plain(rest)));
                }
            }
            _ => out.push(Part::Point(plain(item))),
        }
    }
    out
}

/// 太字とコードの印を取り、リンクは文だけにする
fn plain(markdown: &str) -> String {
    let mut out = String::new();
    let mut rest = markdown.trim();
    while let Some((before, link)) = rest.split_once('[') {
        let whole = link
            .split_once("](")
            .and_then(|(text, url)| Some((text, url.split_once(')')?.1)));
        out.push_str(before);
        match whole {
            Some((text, after)) => {
                out.push_str(text);
                rest = after;
            }
            None => {
                out.push('[');
                rest = link;
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "")
}

#[cfg(test)]
mod tests {
    use i18n::Lang;

    use super::*;

    fn versions(notes: &[Notes]) -> Vec<&str> {
        notes.iter().map(|n| n.version.as_str()).collect()
    }

    #[test]
    fn this_version_has_notes_in_both_languages() {
        // バージョンを上げるときは、変更点を 2 つの言語で書く（docs/releasing.md）
        for lang in Lang::ALL {
            let _lang = i18n::scoped(lang);
            let v = crate::version::CURRENT;
            assert!(
                embedded(v).is_some_and(|t| !parse(&t).is_empty()),
                "{v} の変更点（{}）が無い",
                lang.code()
            );
        }
    }

    #[test]
    fn every_note_reads_without_markdown() {
        for lang in Lang::ALL {
            let _lang = i18n::scoped(lang);
            let all = all();
            assert!(all.len() >= 6, "{}", all.len());
            assert!(all.is_sorted_by_key(|n| std::cmp::Reverse(numbers(&n.version))));
            for n in &all {
                assert!(matches!(n.parts[0], Part::Lead(_)), "{}", n.version);
                for p in &n.parts {
                    let (Part::Lead(s) | Part::Text(s) | Part::Point(s)) = p else {
                        panic!("{p:?}");
                    };
                    for mark in ["**", "`", "](", "- "] {
                        assert!(!s.starts_with(mark), "{}: {s}", n.version);
                    }
                    assert!(!s.contains("**") && !s.contains("]("), "{s}");
                }
            }
        }
    }

    #[test]
    fn notes_cover_every_version_that_was_skipped() {
        let _ja = i18n::scoped(Lang::Ja);
        assert_eq!(
            versions(&since("0.20.0", "0.23.0")),
            ["0.23.0", "0.22.0", "0.21.0"]
        );
        // 前のバージョンが分からなければ、今の分だけ
        assert_eq!(versions(&since("", "0.23.0")), ["0.23.0"]);
        // 前のバージョンに戻したときは出さない
        assert_eq!(versions(&since("0.23.0", "0.22.0")), [""; 0]);
    }

    #[test]
    fn a_found_update_brings_the_notes_in_the_screen_language() {
        let asset = |version: &str, notes: &str| VelopackAsset {
            Version: version.to_owned(),
            NotesMarkdown: notes.to_owned(),
            ..VelopackAsset::default()
        };
        let both =
            |n: u32| format!("{EN}\n- **New {n}.** Text\n\n{JA}\n- **新しい {n}**\n  - 点\n");
        let info = UpdateInfo {
            TargetFullRelease: asset("0.26.0", &both(26)),
            DeltasToTarget: vec![
                asset("0.24.0", ""),
                asset("0.25.0", &both(25)),
                asset("0.26.0", &both(26)),
            ],
            ..UpdateInfo::default()
        };
        let en = i18n::scoped(Lang::En);
        let notes = of_update(&info);
        // 文の入っていないバージョンは飛ばす
        assert_eq!(versions(&notes), ["0.26.0", "0.25.0"]);
        assert_eq!(
            notes[0].parts,
            [Part::Lead("New 26.".into()), Part::Text("Text".into())]
        );
        assert!(matches!(&parts(&notes)[0], Part::Heading(h) if h == "v0.26.0"));
        assert_eq!(parts(&notes[..1]), notes[0].parts);
        drop(en);
        let _ja = i18n::scoped(Lang::Ja);
        assert_eq!(
            of_update(&info)[1].parts,
            [Part::Lead("新しい 25".into()), Part::Point("点".into())]
        );
        // 言語の行の無い文は、どの言語か分からないので出さない
        assert_eq!(of_asset(&asset("0.27.0", "- **x**")), None);
    }

    #[test]
    fn links_and_code_become_plain_text() {
        assert_eq!(
            plain("See [Issues](https://example.com/a) and `log`, [x]"),
            "See Issues and log, [x]"
        );
        let sample = sample();
        for lang in Lang::ALL {
            let _lang = i18n::scoped(lang);
            assert!(!parse(&pick(&sample)).is_empty());
        }
    }
}
