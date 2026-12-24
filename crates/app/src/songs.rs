//! 選曲の状態。曲のフォルダを別のスレッドで探し、並べ替え（NX v2.0 の並べ替えメニュー）と
//! BOX の出入りと、選んでいる曲・難易度を持つ。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use library::search::Index;
use library::{ChartStats, HeadCache, LEVELS, Library, Node, Progress, Song, SortKind, Stats};

use crate::demo_song;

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
    /// 並べ替えを変えたとき選んでいた曲と、変えて移った場所。そこから動かしていなければ、次に変えたときも
    /// この曲を探す（曲の無い並べ替えを通り過ぎても、曲を見失わない）
    carried: Option<(PathBuf, (Vec<usize>, usize))>,
    /// BOX から出たときに、その中で選んでいたもの（並べ替えと、BOX の名前の並びごと）
    left_at: HashMap<(SortKind, Vec<String>), NodeKey>,
    /// 検索しているあいだの状態
    search: Option<Search>,
    /// 曲を探したフォルダ（最初から入っている曲は入れない）
    dirs: Vec<PathBuf>,
    /// `library` の曲のうち、自分で追加した曲の数（最初から入っている曲のほか）
    own: usize,
    /// 今いる BOX までの道（各階層で開いた BOX の位置）
    path: Vec<usize>,
    pub cursor: usize,
    /// 選んでいる難易度（0〜4）。曲にその難易度が無ければ近いものを使う
    pub level: usize,
    /// 前にアプリを閉じたときに選んでいた譜面。最初に曲が見つかったら、それを選ぶ
    last_time: Option<PathBuf>,
    scanning: Option<Scanning>,
}

/// 曲の検索。結果は、並べ替えた木の代わりに 1 列に並べる
struct Search {
    index: Index,
    word: String,
    /// 合った曲（言葉が空のあいだは None で、元の並びのまま）
    found: Option<Vec<Node>>,
    /// 元の並びで最後にいた場所（BOX までの道とカーソル）
    from: (Vec<usize>, usize),
}

impl Search {
    /// 言葉に合う曲を集める
    fn run(&mut self, library: &Library) {
        self.found = (!self.word.trim().is_empty()).then(|| {
            let songs = library.all_songs();
            let hits = self.index.find(&self.word).into_iter();
            hits.map(|i| Node::Song(Box::new(songs[i].clone())))
                .collect()
        });
    }
}

/// 曲か BOX の見分け（一覧を作り直して並びが変わっても、同じものを指す）
#[derive(Debug, Clone, PartialEq, Eq)]
enum NodeKey {
    /// 曲（一番下の難易度の譜面）
    Song(PathBuf),
    Box(String),
}

impl NodeKey {
    fn of(n: &Node) -> Option<Self> {
        Some(match n {
            Node::Song(s) => Self::Song(s.charts.iter().flatten().next()?.path.clone()),
            Node::Box(b) => Self::Box(b.title.clone()),
        })
    }
}

/// 選んでいた曲と、いた BOX。一覧を作り直しても同じ曲を選んでいるように使う
struct Bookmark {
    /// いた BOX の名前の並び（外から）
    boxes: Vec<String>,
    chart: PathBuf,
}

impl SongList {
    /// `sort` と `last_time` は、前にアプリを閉じたときの並べ替えと、選んでいた譜面
    pub fn new(level: usize, sort: SortKind, last_time: Option<PathBuf>) -> Self {
        Self {
            level: level.min(LEVELS - 1),
            sort,
            last_time,
            ..Default::default()
        }
    }

    /// 探し直す（探している途中ならやめて、始めから）。`demo` なら、最初から入っている曲も最後に並べる
    pub fn rescan(&mut self, dirs: Vec<PathBuf>, demo: bool) {
        self.scanning = None;
        self.dirs.clone_from(&dirs);
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        std::thread::spawn(move || {
            let mut dirs = dirs;
            if demo {
                match demo_song::unpack() {
                    Ok(dir) => dirs.push(dir),
                    Err(e) => log::warn!("demo song: {e:#}"),
                }
            }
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

    /// 曲を探したフォルダ
    pub fn dirs(&self) -> &[PathBuf] {
        &self.dirs
    }

    /// 探し終えて、曲が 1 つも無い
    pub fn none_found(&self) -> bool {
        self.scanning.is_none() && self.library.songs == 0
    }

    /// 自分で追加した曲の数（最初から入っている曲は数えない）
    pub fn own_songs(&self) -> usize {
        self.own
    }

    /// 最初から入っている曲しか無いので、曲の増やし方も出す（いつもの並びで、一覧の下が空いているときだけ）
    pub fn wants_more(&self) -> bool {
        self.scanning.is_none()
            && self.library.songs > 0
            && self.own == 0
            && self.search.is_none()
            && self.sort == SortKind::Default
            && self.len() <= 2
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
        let mark = self.bookmark();
        self.library = lib;
        let songs = self.library.all_songs();
        self.own = songs.iter().filter(|s| !demo_song::is_demo(&s.dir)).count();
        if let Some(s) = &mut self.search {
            s.index = Index::new(&self.library);
            s.run(&self.library);
        }
        self.rebuild();
        self.restore(mark);
        // 起動して最初に曲が見つかったら、前に選んでいた曲から始める
        if self.library.songs > 0
            && let Some(chart) = self.last_time.take()
            && let Some((path, i)) = self.locate_in(Vec::new(), &chart)
        {
            self.go(path, i);
        }
        true
    }

    /// 選んでいる曲と、いる BOX を覚える（曲を選んでいなければ None）
    fn bookmark(&self) -> Option<Bookmark> {
        Some(Bookmark {
            boxes: self.breadcrumbs().into_iter().map(str::to_owned).collect(),
            chart: self.selected_chart()?,
        })
    }

    /// 一覧を作り直したあと、覚えた曲を選び直す（遊んだ記録で分ける並べ替えでは、遊ぶと曲の場所が変わる）。
    /// いた BOX、その外の BOX、…、一覧の全部の順に探す。どこにも無ければ場所はそのまま
    fn restore(&mut self, mark: Option<Bookmark>) {
        let Some(mark) = mark else {
            return;
        };
        let found = (0..=mark.boxes.len()).rev().find_map(|n| {
            let path = self.box_path(&mark.boxes[..n])?;
            self.locate_in(path, &mark.chart)
        });
        if let Some((path, i)) = found {
            self.go(path, i);
        }
    }

    /// BOX の中（`path`）の `i` 番目の曲か BOX を選ぶ
    fn go(&mut self, path: Vec<usize>, i: usize) {
        self.path = path;
        self.cursor = self.back_rows() + i;
    }

    /// 名前の並び `boxes` の BOX までの道
    fn box_path(&self, boxes: &[String]) -> Option<Vec<usize>> {
        let mut nodes = self.root();
        let mut path = Vec::new();
        for name in boxes {
            let (i, inner) = nodes.iter().enumerate().find_map(|(i, n)| match n {
                Node::Box(b) if b.title == *name => Some((i, &b.nodes)),
                _ => None,
            })?;
            path.push(i);
            nodes = inner;
        }
        Some(path)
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

    /// 並べ替えを変える。曲を選んでいれば、新しい並びの中の同じ曲へ移る。
    /// 選んでいないか、新しい並びにその曲が無ければ、その並べ替えで最後にいた場所に戻る
    pub fn set_sort(&mut self, kind: SortKind) {
        if kind == self.sort {
            return;
        }
        self.close_search();
        let here = (self.path.clone(), self.cursor);
        let chart = match self.carried.take() {
            Some((chart, at)) if at == here => Some(chart),
            _ => self.selected_chart(),
        };
        self.places.insert(self.sort, here);
        self.sort = kind;
        (self.path, self.cursor) = self.places.remove(&kind).unwrap_or_default();
        self.rebuild();
        if let Some(chart) = chart {
            if let Some((path, i)) = self.locate_in(Vec::new(), &chart) {
                self.go(path, i);
            }
            self.carried = Some((chart, (self.path.clone(), self.cursor)));
        }
    }

    /// 検索を始める（言葉が入るまでは、元の並びのまま）
    pub fn open_search(&mut self) {
        if self.search.is_none() {
            self.search = Some(Search {
                index: Index::new(&self.library),
                word: String::new(),
                found: None,
                from: Default::default(),
            });
        }
    }

    /// 検索の言葉を変えて、合う曲を並べる（一番近い曲を選ぶ）。空にすると元の並びの、前にいた場所に戻る
    pub fn set_search(&mut self, word: &str) {
        let Some(s) = &mut self.search else {
            return;
        };
        let was = s.found.is_some();
        word.clone_into(&mut s.word);
        s.run(&self.library);
        let now = s.found.is_some();
        if now && !was {
            s.from = (std::mem::take(&mut self.path), self.cursor);
        }
        if now {
            self.cursor = 0;
        } else if was {
            (self.path, self.cursor) = std::mem::take(&mut s.from);
            self.fix_place();
        }
    }

    /// 言葉に合う曲があるか（並びは変えない）
    pub fn finds(&self, word: &str) -> bool {
        let index = self.search.as_ref().map(|s| &s.index);
        index.is_some_and(|i| !i.find(word).is_empty())
    }

    /// 検索をやめて元の並びに戻る。結果の曲を選んでいれば、元の並びの中のその曲へ
    pub fn close_search(&mut self) {
        let chart = self.selected_chart();
        let Some(s) = self.search.take() else {
            return;
        };
        if s.found.is_none() {
            return;
        }
        (self.path, self.cursor) = s.from;
        self.fix_place();
        if let Some((path, i)) = chart.and_then(|c| self.locate_in(Vec::new(), &c)) {
            self.go(path, i);
        }
    }

    /// 検索の結果を並べているなら、合った曲の数
    pub fn hits(&self) -> Option<usize> {
        self.search.as_ref()?.found.as_ref().map(Vec::len)
    }

    /// 遊んだ記録を入れ替える（記録で分ける並べ替えなら作り直す）
    pub fn set_stats(&mut self, stats: Stats) {
        self.stats = stats;
        if self.sort.uses_records() {
            let mark = self.bookmark();
            self.rebuild();
            self.restore(mark);
        } else {
            self.skill_charts = library::sort::skill_charts(&self.library, &self.stats);
        }
    }

    /// 選んでいる曲がお気に入りか
    pub fn is_favorite(&self) -> bool {
        self.selected_song()
            .is_some_and(|s| library::sort::favorite(s, &self.stats).is_some())
    }

    /// 曲の譜面 `charts`（難易度すべて）をお気に入りにした時刻（外したら None）を入れる。
    /// お気に入りの並びを開いているあいだは、外しても一覧には残す（間違えて外しても、すぐ戻せるように）
    pub fn set_favorite(&mut self, charts: &[PathBuf], at: Option<i64>) {
        for c in charts {
            self.stats.entry(c.clone()).or_default().favorite = at;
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

    /// 並べ替えた木の一番上（検索しているあいだは、その結果）
    fn root(&self) -> &[Node] {
        if let Some(found) = self.search.as_ref().and_then(|s| s.found.as_ref()) {
            return found;
        }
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

    /// 選んでいるものが、今いる BOX の何番目か（`<< BACK` と `< RANDOM SELECT >` なら None）
    pub fn place(&self) -> Option<usize> {
        self.cursor
            .checked_sub(self.back_rows())
            .filter(|&i| i < self.nodes().len())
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

    /// 今いる BOX の中の曲か BOX を 1 つ選ぶ（上流 v2 の R キー）。ドラムの譜面が無い曲は選ばない
    pub fn pick_random(&mut self) {
        let from: Vec<usize> = (0..self.nodes().len())
            .filter(|&i| !matches!(&self.nodes()[i], Node::Song(s) if s.no_drums()))
            .collect();
        if from.is_empty() {
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        self.cursor = self.back_rows() + from[pick(seed, from.len())];
    }

    /// 選んでいる行から `delta` 本先に行があるか（端の先には無い）
    pub fn has_row(&self, delta: isize) -> bool {
        self.cursor
            .checked_add_signed(delta)
            .is_some_and(|i| i < self.len())
    }

    /// 上下に動く（端の先は反対の端）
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

    /// 譜面 `path` の難易度の名前の絵の段（[`crate::play_view::difficulty_row`]）。一覧に無ければ DTXMANIA
    pub fn difficulty_row(&self, path: &Path) -> usize {
        self.find_chart(path).map_or(0, |(slot, c)| {
            crate::play_view::difficulty_row(&c.label, slot)
        })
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
                self.cursor = self.first_row();
                None
            }
            Entry::Node(Node::Song(s)) => {
                let level = self.level_for(s)?;
                s.charts[level].as_ref().map(|c| c.path.clone())
            }
        }
    }

    /// 選んでいるのが、ドラムの譜面が無い曲か（ランダムなら、ここにある曲がどれもそうか）
    pub fn no_drums_here(&self) -> bool {
        match self.selected_entry() {
            Some(Entry::Node(Node::Song(s))) => s.no_drums(),
            Some(Entry::Random) => self.random_chart().is_none(),
            _ => false,
        }
    }

    /// 入った BOX で最初に選ぶ行。前にその BOX で選んでいたもの、初めてなら 1 つ目
    /// （先頭の `<< BACK` を選ぶと、続けて決定したときに出てしまう）
    fn first_row(&self) -> usize {
        let nodes = self.nodes();
        if nodes.is_empty() {
            return 0;
        }
        let at = self.left_at.get(&self.box_key()).and_then(|k| {
            nodes
                .iter()
                .position(|n| NodeKey::of(n).as_ref() == Some(k))
        });
        self.back_rows() + at.unwrap_or(0)
    }

    /// 今いる BOX の見分け（並べ替えと、名前の並び）
    fn box_key(&self) -> (SortKind, Vec<String>) {
        let boxes = self.breadcrumbs().into_iter().map(str::to_owned).collect();
        (self.sort, boxes)
    }

    /// 今いる BOX の中の曲から 1 つ選び、今の難易度に近い譜面を返す（ドラムの譜面が無い曲は選ばない）
    fn random_chart(&self) -> Option<PathBuf> {
        let mut songs = Vec::new();
        collect_songs(self.nodes(), &mut songs);
        songs.retain(|s| !s.no_drums());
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

    /// `target`（譜面のパスか、曲のフォルダかその上のフォルダ）の曲を、`path` の BOX の中（下の BOX も）から探す。
    /// 返すのは曲のある BOX までの道と、その中の何番目か
    fn locate_in(&self, mut path: Vec<usize>, target: &Path) -> Option<(Vec<usize>, usize)> {
        fn find(nodes: &[Node], target: &Path, path: &mut Vec<usize>) -> Option<usize> {
            for (i, n) in nodes.iter().enumerate() {
                match n {
                    Node::Song(s) if s.dir.starts_with(target) || holds(n, target) => {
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
        let nodes = self.try_nodes(&path)?;
        let i = find(nodes, target, &mut path)?;
        Some((path, i))
    }

    /// `target`（譜面のパスか、曲のフォルダかその上のフォルダ）の曲を選ぶ。BOX の中ならその BOX に入る。
    /// 見つかれば true（ドロップして追加した曲へ移るとき）
    pub fn reveal(&mut self, target: &Path) -> bool {
        self.close_search();
        let Some((path, i)) = self.locate_in(Vec::new(), target) else {
            return false;
        };
        self.go(path, i);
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

    /// BOX から出る（中で選んでいたものは覚えておく）。一番上なら false
    pub fn back(&mut self) -> bool {
        if !self.path.is_empty()
            && let Some(key) = self.selected().and_then(NodeKey::of)
        {
            self.left_at.insert(self.box_key(), key);
        }
        match self.path.pop() {
            Some(i) => {
                self.cursor = i + self.back_rows();
                true
            }
            None => false,
        }
    }

    /// 難易度をひとつ上へ。いちばん上の次はいちばん下に戻る（上流の HH 2 回と同じ。
    /// 曲を選んでいなければ、そのまま次の難易度へ）。ドラムの譜面が無い難易度は飛ばす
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
            if song.nearest_level(level) == Some(level) {
                break;
            }
        }
        self.level = level;
    }

    /// 選んでいる曲の難易度を `level` にする。遊べる譜面が無いか、もう選んでいれば何もせず false
    pub fn pick_level(&mut self, level: usize) -> bool {
        let Some(song) = self.selected_song() else {
            return false;
        };
        if self.level_for(song) == Some(level) || song.nearest_level(level) != Some(level) {
            return false;
        }
        self.level = level;
        true
    }
}

/// 譜面 `chart` のある曲か（BOX の中は見ない）
fn holds(n: &Node, chart: &Path) -> bool {
    match n {
        Node::Song(s) => s.charts.iter().flatten().any(|c| c.path == chart),
        Node::Box(_) => false,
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
        let mut l = SongList::new(2, SortKind::Default, None);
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
    fn searching_lists_the_songs_and_comes_back_to_the_picked_one() {
        let mut l = list();
        l.library.songs = 3;
        l.cursor = 1;
        l.open_search();
        // 言葉が空のあいだは、元の並びのまま
        assert_eq!((l.hits(), l.len()), (None, 3));
        l.set_search("b");
        // 曲名に b があるものが先で、BOX の名前だけの a はあと
        let titles: Vec<&str> = l.nodes().iter().map(Node::title).collect();
        assert_eq!(titles, ["b", "a"]);
        assert_eq!((l.hits(), l.cursor), (Some(2), 0));
        assert_eq!(l.selected_chart(), Some(PathBuf::from("b1.dtx")));
        // 並びの終わりの「ランダム」も使える
        assert_eq!(l.len(), 3);
        // やめると、元の並びの中の、選んでいた曲へ
        l.close_search();
        assert_eq!(l.breadcrumbs(), ["BOX"]);
        assert_eq!(l.selected().map(Node::title), Some("b"));
    }

    #[test]
    fn a_search_that_finds_nothing_goes_back_to_the_old_place() {
        let mut l = list();
        l.library.songs = 3;
        l.cursor = 1;
        l.open_search();
        l.set_search("zzz");
        assert_eq!((l.hits(), l.len()), (Some(0), 0));
        assert!(l.selected_entry().is_none());
        // 言葉を消すと、欄を開いたまま元の並びの前の場所
        l.set_search("");
        assert_eq!(l.selected().map(Node::title), Some("c"));
        l.set_search("zzz");
        l.close_search();
        assert_eq!(l.hits(), None);
        assert_eq!(l.selected().map(Node::title), Some("c"));
    }

    #[test]
    fn enter_and_leave_a_box() {
        let mut l = list();
        assert_eq!(l.enter(), None);
        assert_eq!(l.breadcrumbs(), vec!["BOX"]);
        // `<< BACK`、a、b、`< RANDOM SELECT >`。初めて入ったら 1 曲目を選ぶ
        assert_eq!(l.len(), 4);
        assert!(matches!(l.entry(0), Some(Entry::Back)));
        assert_eq!(l.selected_song().unwrap().title, "a");
        // 難易度 2 が無いので上の 3
        assert_eq!(l.enter(), Some(PathBuf::from("a3.dtx")));
        l.move_by(1);
        // 2 から上に無いので下の 1
        assert_eq!(l.enter(), Some(PathBuf::from("b1.dtx")));
        // 出ると入った BOX を選んでいて、入り直すと前に選んでいた曲から
        assert!(l.back());
        assert!(l.breadcrumbs().is_empty());
        assert_eq!(l.cursor, 0);
        l.enter();
        assert_eq!(l.selected_song().unwrap().title, "b");
        // `<< BACK` で出ても同じ
        l.move_by(-2);
        assert_eq!(l.enter(), None);
        assert_eq!(l.cursor, 0);
        l.enter();
        assert_eq!(l.selected_song().unwrap().title, "b");
        assert!(l.back());
        assert!(!l.back());
    }

    /// 入れ子の BOX も、空の BOX も、出入りで迷わない
    #[test]
    fn a_box_opens_where_it_was_left() {
        let mut l = list();
        l.library.nodes = vec![
            Node::Box(SongBox {
                title: "empty".into(),
                ..Default::default()
            }),
            Node::Box(SongBox {
                title: "outer".into(),
                nodes: vec![
                    song("x", &[0]),
                    Node::Box(SongBox {
                        title: "inner".into(),
                        nodes: vec![song("y", &[0]), song("z", &[0])],
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
        ];
        // 曲の無い BOX には `<< BACK` だけ
        l.enter();
        assert!(matches!(l.selected_entry(), Some(Entry::Back)));
        assert_eq!(l.enter(), None);
        assert!(l.breadcrumbs().is_empty());
        l.move_by(1);
        l.enter();
        l.move_by(1);
        l.enter();
        l.move_by(1);
        assert_eq!(l.breadcrumbs(), vec!["outer", "inner"]);
        assert_eq!(l.selected_song().unwrap().title, "z");
        assert!(l.back() && l.back());
        // 外から入り直すと、内の BOX、その中の曲と、前にいた所をたどれる
        l.enter();
        assert_eq!(l.selected().map(Node::title), Some("inner"));
        l.enter();
        assert_eq!(l.selected_song().unwrap().title, "z");
        // 曲が減っても、名前で見つける。無くなっていれば 1 曲目
        assert!(l.back() && l.back());
        let Node::Box(outer) = &mut l.library.nodes[1] else {
            panic!("outer")
        };
        outer.nodes.remove(0);
        l.enter();
        assert_eq!(l.selected().map(Node::title), Some("inner"));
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
        // a は 0 と 3。いまは 3 扱い
        l.cycle_level();
        assert_eq!(l.level, 0);
        l.cycle_level();
        assert_eq!(l.level, 3);
    }

    /// 曲 `n` の難易度 `levels` を、ドラムの譜面が無いことにする
    fn no_drums(n: &mut Node, levels: &[usize]) {
        let Node::Song(s) = n else { panic!() };
        for &l in levels {
            s.charts[l].as_mut().unwrap().head.no_drums = true;
        }
    }

    #[test]
    fn charts_without_drums_are_passed_over() {
        let mut l = list();
        l.library.nodes = vec![
            song("a", &[0, 2, 3]),
            song("guitar", &[1, 2]),
            song("d", &[1]),
        ];
        no_drums(&mut l.library.nodes[0], &[2]);
        no_drums(&mut l.library.nodes[1], &[1, 2]);
        // 難易度は、ドラムの譜面があるものだけを回る
        assert_eq!(l.level, 2);
        assert_eq!(l.selected_chart(), Some(PathBuf::from("a3.dtx")));
        l.cycle_level();
        assert_eq!(l.level, 0);
        l.cycle_level();
        assert_eq!(l.level, 3);
        // ドラムの譜面が 1 つも無い曲も、選んで見ることはできる
        l.move_by(1);
        assert!(l.selected_song().unwrap().no_drums());
        assert_eq!(l.selected_chart(), Some(PathBuf::from("guitar2.dtx")));
        // ランダムでは選ばない
        for _ in 0..50 {
            l.pick_random();
            assert!(!l.selected_song().unwrap().no_drums());
            assert!(!l.random_chart().unwrap().starts_with("guitar2.dtx"));
        }
        assert!(!l.no_drums_here());
        l.library.nodes.retain(|n| n.title() == "guitar");
        l.cursor = 0;
        assert!(l.no_drums_here());
        assert_eq!(l.random_chart(), None);
        l.pick_random();
        assert_eq!(l.cursor, 0);
    }

    /// 難易度の札は、譜面のあるものだけ選べる
    #[test]
    fn picking_a_level_needs_a_chart() {
        let mut l = list();
        l.enter();
        assert_eq!(l.level, 2);
        // 曲 a にあるのは 0 と 3
        assert!(l.pick_level(0));
        assert_eq!(l.selected_chart(), Some(PathBuf::from("a0.dtx")));
        // もう選んでいるものと、譜面の無いものは何もしない
        assert!(!l.pick_level(0));
        assert!(!l.pick_level(1));
        assert_eq!(l.level, 0);
        assert!(l.pick_level(3));
        assert_eq!(l.selected_chart(), Some(PathBuf::from("a3.dtx")));
    }

    /// 並べ替えを変えても、選んでいる曲はそのまま
    #[test]
    fn sorting_keeps_the_song() {
        let mut l = list();
        l.enter();
        l.move_by(1);
        // 曲名の順：A（a）、B（b）、C（BOX の外の c）。b のある B の中へ
        l.set_sort(SortKind::Title);
        assert_eq!(l.sort(), SortKind::Title);
        assert_eq!(l.breadcrumbs(), vec!["B"]);
        assert_eq!(l.selected_song().unwrap().title, "b");
        assert_eq!(
            l.root().iter().map(Node::title).collect::<Vec<_>>(),
            ["A", "B", "C"]
        );
        // 別の曲にしてから戻すと、その曲のある所へ
        assert!(l.reveal(Path::new("c2.dtx")));
        l.set_sort(SortKind::Default);
        assert!(l.breadcrumbs().is_empty());
        assert_eq!(l.selected_song().unwrap().title, "c");
        // 記録が変わっても場所はそのまま
        l.set_stats(Stats::new());
        assert_eq!(l.selected_song().unwrap().title, "c");
    }

    /// 選んでいる曲の無い並べ替え（遊んでいない曲はスキルに出ない）を通り過ぎても、曲を見失わない
    #[test]
    fn sorting_past_a_list_without_the_song_finds_it_again() {
        let mut l = list();
        assert!(l.reveal(Path::new("b1.dtx")));
        l.set_sort(SortKind::Skill);
        assert_eq!(l.selected_song().map(|s| s.title.as_str()), None);
        l.set_sort(SortKind::Title);
        assert_eq!(l.selected_song().unwrap().title, "b");
        // 途中で自分で動かしたら、動かした先から
        l.set_sort(SortKind::Skill);
        l.set_sort(SortKind::Artist);
        assert_eq!(l.selected_song().unwrap().title, "b");
        l.move_by(1);
        let moved = l.selected_song().unwrap().title.clone();
        assert_ne!(moved, "b");
        l.set_sort(SortKind::Default);
        assert_eq!(l.selected_song().unwrap().title, moved);
    }

    /// お気に入りの並びで外しても、並べ直すまでは一覧に残す
    #[test]
    fn removing_a_favorite_keeps_the_row_until_the_next_sort() {
        let mut l = list();
        let b = [PathBuf::from("b1.dtx")];
        assert!(l.reveal(&b[0]));
        assert!(!l.is_favorite());
        l.set_favorite(&b, Some(100));
        l.set_favorite(&[PathBuf::from("c2.dtx")], Some(200));
        assert!(l.is_favorite());
        l.set_sort(SortKind::Favorite);
        assert_eq!(
            l.nodes().iter().map(Node::title).collect::<Vec<_>>(),
            ["c", "b"]
        );
        // 選んでいた曲のまま
        assert_eq!(l.selected_song().unwrap().title, "b");
        l.set_favorite(&b, None);
        assert!(!l.is_favorite());
        assert_eq!(l.selected_song().unwrap().title, "b");
        l.set_sort(SortKind::Title);
        l.set_sort(SortKind::Favorite);
        assert_eq!(l.nodes().iter().map(Node::title).collect::<Vec<_>>(), ["c"]);
    }

    /// 曲を選んでいなければ、それぞれの並べ替えで最後にいた場所に戻る
    #[test]
    fn each_sort_keeps_its_own_place() {
        let mut l = list();
        l.set_sort(SortKind::Title);
        assert!(l.breadcrumbs().is_empty());
        l.move_by(2);
        assert_eq!(l.selected().map(Node::title), Some("C"));
        l.set_sort(SortKind::Default);
        assert_eq!(l.selected().map(Node::title), Some("BOX"));
        l.set_sort(SortKind::Title);
        assert_eq!(l.selected().map(Node::title), Some("C"));
    }

    /// 遊んだ記録で並べているとき、遊んで曲の場所が変わっても、その曲を選んだままにする
    #[test]
    fn playing_a_song_keeps_it_selected() {
        let played = |ago_days: i64, rank: u8| ChartStats {
            best_rate: Some(80.0),
            best_rank: Some(rank),
            last_played: Some(unix_now() - ago_days * 86_400),
            favorite: None,
        };
        let chart = |p: &str| PathBuf::from(p);
        let mut l = list();
        let mut stats = Stats::from([
            (chart("a3.dtx"), played(400, 2)),
            (chart("b1.dtx"), played(400, 2)),
            (chart("c2.dtx"), played(0, 2)),
        ]);
        l.set_stats(stats.clone());
        l.set_sort(SortKind::Player);
        assert!(l.reveal(Path::new("b1.dtx")));
        let (old_box, level) = (l.breadcrumbs().join("/"), l.level);
        // 今日遊んだので、いた BOX から今日の BOX へ移る
        stats.insert(chart("b1.dtx"), played(0, 2));
        l.set_stats(stats.clone());
        assert_eq!(l.selected_chart(), Some(chart("b1.dtx")));
        assert_ne!(l.breadcrumbs().join("/"), old_box);
        assert_eq!(l.level, level);
        // 同じ BOX の中で並びが変わっただけなら、その BOX の中で
        let here = l.breadcrumbs().join("/");
        stats.insert(chart("a3.dtx"), played(0, 2));
        l.set_stats(stats.clone());
        assert_eq!(l.selected_chart(), Some(chart("b1.dtx")));
        assert_eq!(l.breadcrumbs().join("/"), here);
        // ランクの BOX から遊んでランクが上がったら、上がったランクの BOX で（最後に遊んだ日の BOX へは移らない）
        l.cursor = 0;
        l.path = vec![1, 0];
        l.cursor = 1;
        let song = l.selected_chart().unwrap();
        let rank_box = l.breadcrumbs().join("/");
        stats.insert(song.clone(), played(0, 0));
        l.set_stats(stats);
        assert_eq!(l.selected_chart(), Some(song));
        assert_eq!(l.breadcrumbs()[0], rank_box.split('/').next().unwrap());
        assert_eq!(l.breadcrumbs()[1], "SS");
    }

    /// 前に閉じたときの並べ替えと曲から始める
    #[test]
    fn starts_from_the_last_song() {
        let mut l = SongList::new(1, SortKind::Title, Some(PathBuf::from("b1.dtx")));
        let (tx, rx) = channel();
        l.scanning = Some(Scanning {
            rx,
            stop: Arc::new(AtomicBool::new(false)),
            progress: Progress::default(),
        });
        let mut lib = list().library;
        lib.songs = 3;
        tx.send(ScanMsg::Done(lib)).unwrap();
        assert!(l.poll());
        assert_eq!(l.breadcrumbs(), vec!["B"]);
        assert_eq!(l.selected_chart(), Some(PathBuf::from("b1.dtx")));
        assert_eq!(l.last_time, None);
    }

    /// 探し直して前に曲が増えても、同じ曲を選んだまま
    #[test]
    fn rebuilding_the_library_keeps_the_song() {
        let mut l = list();
        assert!(l.reveal(Path::new("c2.dtx")));
        let mark = l.bookmark();
        l.library.nodes.insert(0, song("0", &[2]));
        l.rebuild();
        assert_ne!(l.selected_chart(), Some(PathBuf::from("c2.dtx")));
        l.restore(mark);
        assert_eq!(l.selected_chart(), Some(PathBuf::from("c2.dtx")));
        // 無くなっていれば場所はそのまま
        let mark = l.bookmark();
        l.library.nodes.pop();
        l.rebuild();
        let at = l.cursor;
        l.restore(mark);
        assert_eq!(l.cursor, at);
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
