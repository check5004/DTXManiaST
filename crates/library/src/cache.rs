//! 譜面の頭の覚え。起動のたびに全部の譜面を開いて読まないように、前に読んだ頭を残しておく。
//!
//! 譜面のパスごとに、ファイルの大きさと更新時刻と頭を残す。大きさか更新時刻が変わった譜面だけ読み直す。
//! 残すのは今回探して見つかった譜面だけ（消した譜面の分はたまらない）。
//! ファイルは 1 行に 1 譜面のタブ区切り。最初の行は形の名前と札（アプリのバージョン）で、どちらかが違えば
//! 読まずに始めから作る（アップデートで頭の読み方が変わっても古い読み方の頭が残らないように）。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::scan::{ChartHead, read_head};

/// ファイルの最初の行（形を変えたら番号を上げる）
const HEADER: &str = "DTXManiaST chart heads 2";
/// 1 行の欄の数
const FIELDS: usize = 12;

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    len: u64,
    /// 更新時刻（1970 年からのナノ秒）
    modified: u128,
    head: ChartHead,
}

/// 譜面の頭の覚え
#[derive(Debug, Default)]
pub struct HeadCache {
    /// 札。読むときにファイルの札と比べる
    tag: String,
    /// 読み込んだ覚え
    old: HashMap<PathBuf, Entry>,
    /// 今回見つかった譜面（これを残す）
    seen: HashMap<PathBuf, Entry>,
    /// 覚えから出した数
    pub hits: usize,
    /// 読み直した数
    pub reads: usize,
}

impl HeadCache {
    /// 空の覚え。`tag` はアプリのバージョンなど、変わったら覚えを使わないもの
    pub fn new(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            ..Self::default()
        }
    }

    /// ファイルから読む。無いか、形か札が違えば空
    pub fn load(path: &Path, tag: &str) -> Self {
        let mut c = Self::new(tag);
        let Ok(text) = fs::read_to_string(path) else {
            return c;
        };
        let mut lines = text.lines();
        if lines.next() != Some(c.first_line().as_str()) {
            return c;
        }
        for line in lines {
            if let Some((p, e)) = parse_line(line) {
                c.old.insert(p, e);
            }
        }
        c
    }

    /// 今回見つかった譜面の分だけファイルに書く（別の名前に書いてから置き換える）
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut rows: Vec<(&str, &Entry)> = self
            .seen
            .iter()
            .filter_map(|(p, e)| Some((p.to_str()?, e)))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(b.0));
        let first = self.first_line();
        let mut out = String::with_capacity(rows.len() * 160 + first.len() + 1);
        out.push_str(&first);
        out.push('\n');
        for (p, e) in rows {
            let h = &e.head;
            let num = |v: Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
            let fields = [
                escape(p),
                e.len.to_string(),
                e.modified.to_string(),
                escape(&h.title),
                escape(&h.artist),
                escape(&h.genre),
                escape(&h.comment),
                num(h.bpm),
                num(h.level),
                escape(&h.preview),
                escape(&h.preimage),
                u8::from(h.no_drums).to_string(),
            ];
            out.push_str(&fields.join("\t"));
            out.push('\n');
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, out)?;
        fs::rename(&tmp, path)
    }

    fn first_line(&self) -> String {
        format!("{HEADER}\t{}", escape(&self.tag))
    }

    /// 譜面の頭。大きさと更新時刻が覚えと同じなら覚えから、違えば読み直す
    pub fn head(&mut self, path: &Path) -> Option<ChartHead> {
        let stamp = fs::metadata(path).ok().and_then(|m| {
            let modified = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some((m.len(), modified.as_nanos()))
        });
        if let Some((len, modified)) = stamp {
            let same = |e: &Entry| e.len == len && e.modified == modified;
            if let Some(e) = self.seen.get(path).filter(|e| same(e)) {
                self.hits += 1;
                return Some(e.head.clone());
            }
            if let Some(e) = self.old.remove(path).filter(same) {
                self.hits += 1;
                let head = e.head.clone();
                self.seen.insert(path.to_owned(), e);
                return Some(head);
            }
        }
        self.reads += 1;
        let head = read_head(path)?;
        if let Some((len, modified)) = stamp {
            self.seen.insert(
                path.to_owned(),
                Entry {
                    len,
                    modified,
                    head: head.clone(),
                },
            );
        }
        Some(head)
    }
}

fn parse_line(line: &str) -> Option<(PathBuf, Entry)> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() != FIELDS {
        return None;
    }
    let num = |s: &str| -> Option<Option<f64>> {
        if s.is_empty() {
            Some(None)
        } else {
            s.parse().ok().map(Some)
        }
    };
    Some((
        PathBuf::from(unescape(f[0])),
        Entry {
            len: f[1].parse().ok()?,
            modified: f[2].parse().ok()?,
            head: ChartHead {
                title: unescape(f[3]),
                artist: unescape(f[4]),
                genre: unescape(f[5]),
                comment: unescape(f[6]),
                bpm: num(f[7])?,
                level: num(f[8])?,
                preview: unescape(f[9]),
                preimage: unescape(f[10]),
                no_drums: f[11] == "1",
            },
        },
    ))
}

/// タブ・改行・\ を書けるようにする
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("st-head-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn text_with_tabs_and_newlines_survives() {
        for s in ["a\tb", "改行\nあり", "back\\slash", "\\t そのまま", ""] {
            assert_eq!(unescape(&escape(s)), s);
        }
    }

    #[test]
    fn unchanged_charts_come_from_the_cache() {
        let d = temp("hits");
        let chart = d.join("a.dtx");
        fs::write(
            &chart,
            "#TITLE 曲\t名\n#ARTIST 誰か\n#BPM 150\n#DLEVEL 55\n",
        )
        .unwrap();
        let file = d.join("heads.tsv");

        let mut c = HeadCache::new("1.0.0");
        let first = c.head(&chart).unwrap();
        assert_eq!(first.title, "曲\t名");
        assert_eq!((c.hits, c.reads), (0, 1));
        c.save(&file).unwrap();

        let mut c = HeadCache::load(&file, "1.0.0");
        assert_eq!(c.head(&chart).unwrap(), first);
        assert_eq!((c.hits, c.reads), (1, 0));

        // アップデートしたら読み直す
        let mut other = HeadCache::load(&file, "1.1.0");
        assert_eq!(other.head(&chart).unwrap(), first);
        assert_eq!((other.hits, other.reads), (0, 1));

        // 書き換えたら読み直す（大きさが変わる）
        fs::write(&chart, "#TITLE 新しい曲\n#BPM 120\n").unwrap();
        let again = c.head(&chart).unwrap();
        assert_eq!(again.title, "新しい曲");
        assert_eq!(again.level, None);
        assert!(again.no_drums);
        assert_eq!((c.hits, c.reads), (1, 1));
        c.save(&file).unwrap();
        let mut c = HeadCache::load(&file, "1.0.0");
        assert_eq!(c.head(&chart).unwrap(), again);
        assert_eq!((c.hits, c.reads), (1, 0));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn removed_charts_are_dropped_and_other_files_are_ignored() {
        let d = temp("drop");
        let a = d.join("a.dtx");
        let b = d.join("b.dtx");
        fs::write(&a, "#TITLE A\n").unwrap();
        fs::write(&b, "#TITLE B\n").unwrap();
        let file = d.join("heads.tsv");
        let mut c = HeadCache::new("t");
        c.head(&a);
        c.head(&b);
        c.save(&file).unwrap();
        // 次は a だけ見つかった
        let mut c = HeadCache::load(&file, "t");
        c.head(&a);
        c.save(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("a.dtx") && !text.contains("b.dtx"));
        // 形の違うファイルは使わない
        fs::write(&file, "something else\nx\ty\n").unwrap();
        let mut c = HeadCache::load(&file, "t");
        c.head(&a);
        assert_eq!((c.hits, c.reads), (0, 1));
        fs::remove_dir_all(&d).unwrap();
    }
}
