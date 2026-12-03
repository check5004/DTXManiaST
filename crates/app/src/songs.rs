//! 選曲の状態。曲のフォルダを別のスレッドで探し、並べ替え（NX v2.0 の並べ替えメニュー）と
//! BOX の出入りと、選んでいる曲・難易度を持つ。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use library::{ChartStats, HeadCache, LEVELS, Library, Node, Progress, Song, SortKind, Stats};

/// 選曲の一覧の 1 行
#[derive(Debug, Clone, Copy)]
pub enum Entry<'a> {
    /// BOX から出る（上流の `<< BACK`）
    Back,
    Node(&'a Node),
    /// この BOX の中から 1 曲を選ぶ（上流の `< RANDOM SELECT >`）
    Random,
}

fn collect_songs<'a>(nodes: &'a [Node], out: &mut Vec<&'a Song>) {
    for n in nodes {
        match n {
            Node::Song(s) => out.push(s),
            Node::Box(b) => collect_songs(&b.nodes, out),
        }
    }
}

/// `0..n` のどれか（xorshift。乱数のための依存を増やさない）
fn pick(seed: u64, n: usize) -> usize {
    let mut x = seed | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x % n as u64) as usize
}

enum ScanMsg {
    Progress(Progress),
    Done(Library),
}

struct Scanning {
    rx: Receiver<ScanMsg>,
    stop: Arc<AtomicBool>,
    progress: Progress,
}

impl Drop for Scanning {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// 譜面の頭の覚えのファイル（覚えのフォルダの中）
const HEAD_CACHE: &str = "chart_heads.tsv";

/// 今の時刻（UNIX 秒）
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[derive(Default)]
pub struct SongList {
    pub library: Library,
    /// 並べ替えの種類
    sort: SortKind,
    /// 並べ替えた木（`SortKind::Default` のときは使わない）
    sorted: Vec<Node>,
    /// ほかの並べ替えで最後にいた場所（BOX までの道とカーソル）
    places: HashMap<SortKind, (Vec<usize>, usize)>,
    /// 譜面ごとの記録
    stats: Stats,
    /// スキルに数える譜面（スキルの高い 50 曲の譜面）
    skill_charts: HashSet<PathBuf>,
    /// 今いる BOX までの道（各階層で開いた BOX の位置）
    path: Vec<usize>,
    pub cursor: usize,
    /// 選んでいる難易度（0〜4）。曲にその難易度が無ければ近いものを使う
    pub level: usize,
    scanning: Option<Scanning>,
}

impl SongList {
    pub fn new(level: usize) -> Self {
        Self {
            level: level.min(LEVELS - 1),
            ..Default::default()
        }
    }

    /// 探し直す（探している途中ならやめて、始めから）
    pub fn rescan(&mut self, dirs: Vec<PathBuf>) {
        self.scanning = None;
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let file = crate::app_dirs::cache().map(|d| d.join(HEAD_CACHE));
            let tag = crate::version::CURRENT;
            let mut cache = match &file {
                Some(f) => HeadCache::load(f, tag),
                None => HeadCache::new(tag),
            };
            let started = std::time::Instant::now();
            let lib = library::scan_with(
                &dirs,
                &stop2,
                &mut |p| {
                    let _ = progress_tx.send(ScanMsg::Progress(p));
                },
                &mut cache,
            );
            log::info!(
                "songs: {} in {} folders ({} ms, {} charts from the cache, {} read)",
                lib.songs,
                lib.folders,
                started.elapsed().as_millis(),
                cache.hits,
                cache.reads
            );
            // 途中でやめたときは、見つかっていない譜面の分を消してしまわないよう書かない
            if !lib.stopped
                && let Some(f) = &file
                && let Err(e) = cache.save(f)
            {
                log::warn!("songs: could not save {}: {e}", f.display());
            }
            let _ = tx.send(ScanMsg::Done(lib));
        });
        self.scanning = Some(Scanning {
            rx,
            stop,
            progress: Progress::default(),
        });
    }

    /// 探している途中なら、その数
    pub fn scanning(&self) -> Option<Progress> {
        self.scanning.as_ref().map(|s| s.progress)
    }

    /// 探した結果を受け取る。探し終えて一覧が新しくなったら true
    pub fn poll(&mut self) -> bool {
        let Some(s) = &mut self.scanning else {
            return false;
        };
        let mut done = None;
        for msg in s.rx.try_iter() {
            match msg {
                ScanMsg::Progress(p) => s.progress = p,
                ScanMsg::Done(lib) => done = Some(lib),
            }
        }
        let Some(lib) = done else {
            return false;
        };
        self.scanning = None;
        if lib.stopped {
            return false;
        }
        self.library = lib;
        self.rebuild();
        true
    }

    /// 並べ替えの木を作り直し、前の場所がまだあればそこに、無ければ一番上にする
    fn rebuild(&mut self) {
        self.skill_charts = library::sort::skill_charts(&self.library, &self.stats);
        self.sorted = match self.sort {
            SortKind::Default => Vec::new(),
            kind => library::sort::sorted(&self.library, kind, &self.stats, unix_now()),
        };
        self.fix_place();
    }

    fn fix_place(&mut self) {
        if self.try_nodes(&self.path).is_none() {
            self.path.clear();
            self.cursor = 0;
        }
        self.cursor = self.cursor.min(self.len().saturating_sub(1));
    }

    /// 言語を変えたとき、並べ替えで作る BOX の名前を作り直す
    pub fn relabel(&mut self) {
        self.rebuild();
    }

    /// 今の並べ替え
    pub fn sort(&self) -> SortKind {
        self.sort
    }

    /// 並べ替えを変える（それぞれの並べ替えで最後にいた場所に戻る）
    pub fn set_sort(&mut self, kind: SortKind) {
        if kind == self.sort {
            return;
        }
        let here = (std::mem::take(&mut self.path), self.cursor);
        self.places.insert(self.sort, here);
        self.sort = kind;
        (self.path, self.cursor) = self.places.remove(&kind).unwrap_or_default();
        self.rebuild();
    }

    /// 遊んだ記録を入れ替える（記録で分ける並べ替えなら作り直す）
    pub fn set_stats(&mut self, stats: Stats) {
        self.stats = stats;
        if self.sort.uses_records() {
            self.rebuild();
        } else {
            self.skill_charts = library::sort::skill_charts(&self.library, &self.stats);
        }
    }

    /// スキルに数える譜面
    pub fn skill_charts(&self) -> &HashSet<PathBuf> {
        &self.skill_charts
    }

    /// 譜面の記録
    pub fn stats(&self, chart: &Path) -> Option<&ChartStats> {
        self.stats.get(chart)
    }

    pub fn all_stats(&self) -> &Stats {
        &self.stats
    }

    /// 並べ替えた木の一番上
    fn root(&self) -> &[Node] {
        match self.sort {
            SortKind::Default => &self.library.nodes,
            _ => &self.sorted,
        }
    }

    fn try_nodes(&self, path: &[usize]) -> Option<&[Node]> {
        let mut nodes = self.root();
        for &i in path {
            match nodes.get(i)? {
                Node::Box(b) => nodes = &b.nodes,
                Node::Song(_) => return None,
            }
        }
        Some(nodes)
    }

    /// 今いる BOX の中身
    pub fn nodes(&self) -> &[Node] {
        self.try_nodes(&self.path).unwrap_or(&[])
    }

    /// 今いる BOX の名前の並び（外から）
    pub fn breadcrumbs(&self) -> Vec<&str> {
        let mut out = Vec::new();
        let mut nodes = self.root();
        for &i in &self.path {
            if let Some(Node::Box(b)) = nodes.get(i) {
                out.push(b.title.as_str());
                nodes = &b.nodes;
            }
        }
        out
    }

    /// 今いる BOX の行の数（`<< BACK` と `< RANDOM SELECT >` も数える）
    pub fn len(&self) -> usize {
        let n = self.nodes().len();
        self.back_rows() + n + usize::from(n > 0)
    }

    /// 先頭の `<< BACK` の行の数（BOX の中なら 1）
    fn back_rows(&self) -> usize {
        usize::from(!self.path.is_empty())
    }

    /// `i` 行目（上流と同じく、BOX の中は先頭に `<< BACK`、曲があれば最後に `< RANDOM SELECT >`）
    pub fn entry(&self, i: usize) -> Option<Entry<'_>> {
        let back = self.back_rows();
        let nodes = self.nodes();
        if i < back {
            return Some(Entry::Back);
        }
        match nodes.get(i - back) {
            Some(n) => Some(Entry::Node(n)),
            None if i == back + nodes.len() && !nodes.is_empty() => Some(Entry::Random),
            None => None,
        }
    }

    pub fn selected_entry(&self) -> Option<Entry<'_>> {
        self.entry(self.cursor)
    }

    pub fn selected(&self) -> Option<&Node> {
        match self.selected_entry()? {
            Entry::Node(n) => Some(n),
            _ => None,
        }
    }

    pub fn selected_song(&self) -> Option<&Song> {
        match self.selected()? {
            Node::Song(s) => Some(s),
            Node::Box(_) => None,
        }
    }

    /// 曲に合わせた難易度（選んでいる難易度が無ければ近いもの）
    pub fn level_for(&self, song: &Song) -> Option<usize> {
        song.nearest_level(self.level)
    }

    /// 今いる BOX の中の曲か BOX を 1 つ選ぶ（上流 v2 の R キー）
    pub fn pick_random(&mut self) {
        let n = self.nodes().len();
        if n == 0 {
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        self.cursor = self.back_rows() + pick(seed, n);
    }

    /// 上下に動く（端から端へ回る）
    pub fn move_by(&mut self, delta: isize) {
        let n = self.len();
        if n == 0 {
            return;
        }
        let n = n as isize;
        self.cursor = (self.cursor as isize + delta).rem_euclid(n) as usize;
    }

    /// 選んでいる曲の、今の難易度の譜面
    pub fn selected_chart(&self) -> Option<PathBuf> {
        let s = self.selected_song()?;
        let level = self.level_for(s)?;
        s.charts[level].as_ref().map(|c| c.path.clone())
    }

    /// 譜面 `path` の曲の、難易度すべての譜面（`path` を含む）。一覧に無ければ `path` だけ
    pub fn song_charts(&self, path: &Path) -> Vec<PathBuf> {
        self.library
            .all_songs()
            .into_iter()
            .find(|s| s.charts.iter().flatten().any(|c| c.path == path))
            .map(|s| s.charts.iter().flatten().map(|c| c.path.clone()).collect())
            .unwrap_or_else(|| vec![path.to_owned()])
    }

    /// 譜面の難易度の名前（set.def の `#L1LABEL` など）。一覧に無いか名前が無ければ空
    pub fn chart_label(&self, path: &Path) -> String {
        self.library
            .all_songs()
            .into_iter()
            .flat_map(|s| s.charts.iter().flatten())
            .find(|c| c.path == path)
            .map(|c| c.label.clone())
            .unwrap_or_default()
    }

    /// 譜面 `path` の難易度の番号（0〜4）と、その譜面。一覧に無ければ None
    pub fn find_chart(&self, path: &Path) -> Option<(usize, &library::SongChart)> {
        self.library.all_songs().into_iter().find_map(|s| {
            s.charts
                .iter()
                .enumerate()
                .find_map(|(i, c)| c.as_ref().filter(|c| c.path == path).map(|c| (i, c)))
        })
    }

    /// BOX なら入り、`<< BACK` なら出て、曲なら遊ぶ譜面を返す。`< RANDOM SELECT >` は
    /// この BOX の中（下の BOX も含む）から 1 曲選ぶ
    pub fn enter(&mut self) -> Option<PathBuf> {
        match self.selected_entry()? {
            Entry::Back => {
                self.back();
                None
            }
            Entry::Random => self.random_chart(),
            Entry::Node(Node::Box(_)) => {
                self.path.push(self.cursor - self.back_rows());
                // 上流と同じく、入ったら先頭（`<< BACK`）を選ぶ
                self.cursor = 0;
                None
            }
            Entry::Node(Node::Song(s)) => {
                let level = self.level_for(s)?;
                s.charts[level].as_ref().map(|c| c.path.clone())
            }
        }
    }

    /// 今いる BOX の中の曲から 1 つ選び、今の難易度に近い譜面を返す
    fn random_chart(&self) -> Option<PathBuf> {
        let mut songs = Vec::new();
        collect_songs(self.nodes(), &mut songs);
        if songs.is_empty() {
            return None;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        let song = songs[pick(seed, songs.len())];
        let level = self.level_for(song)?;
        song.charts[level].as_ref().map(|c| c.path.clone())
    }

    /// `target`（譜面のパスか、曲のフォルダかその上のフォルダ）の曲を選ぶ。BOX の中ならその BOX に入る。
    /// 見つかれば true（ドロップして追加した曲へ移るとき）
    pub fn reveal(&mut self, target: &Path) -> bool {
        fn find(nodes: &[Node], target: &Path, path: &mut Vec<usize>) -> Option<usize> {
            for (i, n) in nodes.iter().enumerate() {
                match n {
                    Node::Song(s)
                        if s.dir.starts_with(target)
                            || s.charts.iter().flatten().any(|c| c.path == target) =>
                    {
                        return Some(i);
                    }
                    Node::Song(_) => {}
                    Node::Box(b) => {
                        path.push(i);
                        if let Some(found) = find(&b.nodes, target, path) {
                            return Some(found);
                        }
                        path.pop();
                    }
                }
            }
            None
        }
        let mut path = Vec::new();
        let Some(i) = find(self.root(), target, &mut path) else {
            return false;
        };
        self.path = path;
        self.cursor = self.back_rows() + i;
        // 譜面を指したなら、その難易度に
        if let Some(level) = self.selected_song().and_then(|s| {
            s.charts
                .iter()
                .position(|c| c.as_ref().is_some_and(|c| c.path == target))
        }) {
            self.level = level;
        }
        true
    }

    /// BOX から出る。一番上なら false
    pub fn back(&mut self) -> bool {
        match self.path.pop() {
            Some(i) => {
                self.cursor = i + self.back_rows();
                true
            }
            None => false,
        }
    }

    /// 難易度をひとつ上へ。いちばん上の次はいちばん下に戻る（上流の HH 2 回と同じ。
    /// 曲を選んでいなければ、そのまま次の難易度へ）
    pub fn cycle_level(&mut self) {
        let Some(song) = self.selected_song() else {
            self.level = (self.level + 1) % LEVELS;
            return;
        };
        let Some(mut level) = self.level_for(song) else {
            return;
        };
        for _ in 0..LEVELS {
            level = (level + 1) % LEVELS;
            if song.charts[level].is_some() {
                break;
            }
        }
        self.level = level;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use library::{ChartHead, SongBox, SongChart};

    fn song(title: &str, levels: &[usize]) -> Node {
        let mut charts: [Option<SongChart>; LEVELS] = Default::default();
        for &l in levels {
            charts[l] = Some(SongChart {
                label: format!("L{l}"),
                path: PathBuf::from(format!("{title}{l}.dtx")),
                head: ChartHead::default(),
            });
        }
        Node::Song(Box::new(Song {
            title: title.into(),
            artist: String::new(),
            genre: String::new(),
            dir: PathBuf::new(),
            set_def_block: None,
            charts,
        }))
    }

    fn list() -> SongList {
        let mut l = SongList::new(2);
        l.library.nodes = vec![
            Node::Box(SongBox {
                title: "BOX".into(),
                nodes: vec![song("a", &[0, 3]), song("b", &[1])],
                ..Default::default()
            }),
            song("c", &[2]),
        ];
        l
    }

    #[test]
    fn enter_and_leave_a_box() {
        let mut l = list();
        assert_eq!(l.enter(), None);
        assert_eq!(l.breadcrumbs(), vec!["BOX"]);
        // `<< BACK`、a、b、`< RANDOM SELECT >`
        assert_eq!(l.len(), 4);
        assert!(matches!(l.selected_entry(), Some(Entry::Back)));
        l.move_by(1);
        // 難易度 2 が無いので上の 3
        assert_eq!(l.enter(), Some(PathBuf::from("a3.dtx")));
        l.move_by(1);
        // 2 から上に無いので下の 1
        assert_eq!(l.enter(), Some(PathBuf::from("b1.dtx")));
        // `<< BACK` で出ると、入った BOX を選んでいる
        l.move_by(-2);
        assert_eq!(l.enter(), None);
        assert!(l.breadcrumbs().is_empty());
        assert_eq!(l.cursor, 0);
        l.enter();
        assert!(l.back());
        assert_eq!(l.cursor, 0);
        assert!(!l.back());
    }

    #[test]
    fn reveal_opens_the_box_and_picks_the_chart_level() {
        let mut l = list();
        assert!(l.reveal(Path::new("b1.dtx")));
        assert_eq!(l.breadcrumbs(), vec!["BOX"]);
        assert_eq!(l.selected_song().unwrap().title, "b");
        assert_eq!(l.level, 1);
        assert!(l.reveal(Path::new("c2.dtx")));
        assert!(l.breadcrumbs().is_empty());
        assert_eq!(l.selected_song().unwrap().title, "c");
        let (level, chart) = l.find_chart(Path::new("a3.dtx")).unwrap();
        assert_eq!((level, chart.label.as_str()), (3, "L3"));
        assert!(!l.reveal(Path::new("nowhere.dtx")));
        assert_eq!(l.selected_song().unwrap().title, "c");
    }

    #[test]
    fn random_picks_a_song_in_the_box() {
        let mut l = list();
        // 一番上は BOX、c、`< RANDOM SELECT >`（`<< BACK` は無い）
        assert_eq!(l.len(), 3);
        l.move_by(-1);
        assert!(matches!(l.selected_entry(), Some(Entry::Random)));
        let p = l.enter().unwrap();
        assert!(
            ["a3.dtx", "b1.dtx", "c2.dtx"].contains(&p.to_str().unwrap()),
            "{p:?}"
        );
        assert!(pick(12345, 3) < 3);
    }

    #[test]
    fn cycle_level_wraps_to_the_easiest() {
        let mut l = list();
        l.enter();
        l.move_by(1);
        // a は 0 と 3。いまは 3 扱い
        l.cycle_level();
        assert_eq!(l.level, 0);
        l.cycle_level();
        assert_eq!(l.level, 3);
    }

    #[test]
    fn each_sort_keeps_its_own_place() {
        let mut l = list();
        l.enter();
        l.move_by(2);
        // 曲名の順：A（a）、B（b と BOX の外の c は C）
        l.set_sort(SortKind::Title);
        assert_eq!(l.sort(), SortKind::Title);
        assert!(l.breadcrumbs().is_empty());
        assert_eq!(
            l.nodes().iter().map(Node::title).collect::<Vec<_>>(),
            ["A", "B", "C"]
        );
        l.move_by(1);
        l.enter();
        assert_eq!(l.breadcrumbs(), vec!["B"]);
        // 戻すと BOX の中の b のまま
        l.set_sort(SortKind::Default);
        assert_eq!(l.breadcrumbs(), vec!["BOX"]);
        assert_eq!(l.cursor, 2);
        l.set_sort(SortKind::Title);
        assert_eq!(l.breadcrumbs(), vec!["B"]);
        // 記録が変わっても場所はそのまま
        l.set_stats(Stats::new());
        assert_eq!(l.breadcrumbs(), vec!["B"]);
    }

    #[test]
    fn random_pick_stays_in_the_box() {
        let mut l = list();
        l.enter();
        for _ in 0..20 {
            l.pick_random();
            assert!(matches!(
                l.selected_entry(),
                Some(Entry::Node(Node::Song(_)))
            ));
        }
    }

    #[test]
    fn cycle_level_moves_on_without_a_song() {
        let mut l = list();
        // 一番上の BOX を選んでいる
        l.level = 4;
        l.cycle_level();
        assert_eq!(l.level, 0);
    }

    #[test]
    fn move_wraps_around() {
        let mut l = list();
        l.move_by(-1);
        assert_eq!(l.cursor, 2);
        l.move_by(1);
        assert_eq!(l.cursor, 0);
    }
}
