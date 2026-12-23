//! エラーで終わったことを書き残し、次に起動したときに、開発者に知らせるかを聞く
//! （見本の案 B。2026-12-23 ユーザーが選んだ）。
//!
//! 書き残すのは設定のフォルダの [`FILE`] で、ふつうに終わったら消す（[`clear`]）。次の起動で残っていれば、
//! エラーで終わっている。書くのは次の 3 つ。PC の電源が切れた、タスクマネージャーで終えた、などでは書かないので、
//! 聞くこともない。
//! - panic（`logging` のフックから）。主のスレッドのものでなければ、そのまま遊べることが多い。ふつうに終われば消える
//! - `run` が返したエラー（画面を作れなかったなど）
//! - OS に落とされるとき（Windows だけ。`os_crash`）
//!
//! 次に起動したら [`LAST_FILE`] に移し、そのときのログも [`LAST_LOG`] に写しておく（答えずに終わっても、また聞ける）。
//! 送るのは GitHub の issue の下書きで、仕組みは開発者メニューの報告（`dev_report`）と同じ。ブラウザで中身を見て、
//! 自分で送ってもらう。ここから勝手には何も送らない。

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Local};
use egui::{Color32, Pos2};
use i18n::{t, tf};

use crate::config::Config;
use crate::dev_report::{self, Environment, Finding, Names, REPORTS_DIR, Report, Send};
use crate::gfx::{Canvas, Gfx};
use crate::logging::PREV_LOG_FILE;
use crate::settings_ui::{self as ui, Pad, bold, plain};
use crate::version;

/// 起きたことを書き残すファイル（ふつうに終わったら消す）
const FILE: &str = "crash.txt";
/// 前回のエラー（起動したときに [`FILE`] から移す）と、そのときのログ
const LAST_FILE: &str = "last-crash.txt";
const LAST_LOG: &str = "last-crash.log";
/// 1 つずつの始まりの行（後ろにバージョン）
const HEAD: &str = "== DTXManiaST ";
/// issue の題の頭に付ける印
const TITLE_MARK: &str = "[crash]";
/// 題の長さの上限（文字）
const MAX_TITLE: usize = 160;
/// 通ってきた関数を書く数の上限
const MAX_FRAMES: usize = 12;
/// 報告に入れるログの行数の上限（ブラウザで開くときは、URL に入る分だけにする）
const LOG_LINES: usize = 200;

/// 今回書き残すファイル。[`start`] で決める（決めるまでは何も書かない）
static TARGET: OnceLock<PathBuf> = OnceLock::new();
/// 2 つのスレッドで同時に panic しても、行が混ざらないように
static WRITING: Mutex<()> = Mutex::new(());

/// 前回のエラーがあれば移し、今回の分を書き残せるようにする。ログのファイルを新しくしたあとに呼ぶ
pub fn start() {
    let Some(dir) = Config::dir() else { return };
    if let Err(e) = keep_last(&dir) {
        log::warn!("cannot keep the last crash: {e}");
    }
    let file = dir.join(FILE);
    os_crash::install(&file, &format!("{HEAD}{}\n", version::CURRENT));
    let _ = TARGET.set(file);
}

/// 前回のエラーと、そのときのログを取っておく
fn keep_last(dir: &Path) -> io::Result<()> {
    let file = dir.join(FILE);
    if !file.exists() {
        return Ok(());
    }
    fs::rename(&file, dir.join(LAST_FILE))?;
    let log = dir.join(LAST_LOG);
    match fs::copy(dir.join(PREV_LOG_FILE), &log) {
        Ok(_) => Ok(()),
        // 前のエラーのログを、今度のもののように見せない
        Err(e) => {
            let _ = fs::remove_file(&log);
            Err(e)
        }
    }
}

/// ふつうに終わった（裏のスレッドの panic などを書き残していても、次の起動では聞かない）
pub fn clear() {
    if let Some(file) = TARGET.get() {
        let _ = fs::remove_file(file);
    }
}

/// panic を書き残す（ログのフックから呼ぶ）
pub fn note_panic(thread: &str, info: &std::panic::PanicHookInfo<'_>, backtrace: &str) {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("panic");
    let place = info
        .location()
        .map(|l| format!("{}:{}", short_path(l.file()), l.line()));
    let (summary, detail) = panic_text(thread, place.as_deref(), message, backtrace);
    note(&summary, &detail);
}

/// `run` が返したエラーを書き残す
pub fn note_error(error: &anyhow::Error) {
    note(&format!("{error:#}"), "");
}

fn note(summary: &str, detail: &str) {
    let Some(file) = TARGET.get() else { return };
    let _lock = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = append(file, summary, detail) {
        log::warn!("cannot write {}: {e}", file.display());
    }
}

/// 1 つ書き足す（裏のスレッドの panic のあと、主のスレッドがつられて落ちた、など続けて起きることがある）
fn append(file: &Path, summary: &str, detail: &str) -> io::Result<()> {
    let mut f = OpenOptions::new().create(true).append(true).open(file)?;
    writeln!(f, "{HEAD}{}\n{}", version::CURRENT, one_line(summary))?;
    if !detail.is_empty() {
        writeln!(f, "{detail}")?;
    }
    Ok(())
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// panic の 1 行目（場所と中身）と、続き（スレッドと、通ってきた関数）
fn panic_text(
    thread: &str,
    place: Option<&str>,
    message: &str,
    backtrace: &str,
) -> (String, String) {
    let message = one_line(message);
    let summary = match place {
        Some(p) => format!("{p}: {message}"),
        None => message,
    };
    let mut detail = format!("thread: {thread}");
    for f in frames(backtrace) {
        let _ = write!(detail, "\n  {f}");
    }
    (summary, detail)
}

/// ソースの場所を短くする（ビルドした PC のフォルダは要らない）
/// - 外のクレート: `…/registry/src/index.crates.io-…/wgpu-29.0.1/src/lib.rs` → `wgpu-29.0.1/src/lib.rs`
/// - 標準ライブラリ: `/rustc/…/library/core/src/option.rs` → `library/core/src/option.rs`
fn short_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    if let Some((_, rest)) = path.split_once("/registry/src/") {
        return rest
            .split_once('/')
            .map_or(rest, |(_, rest)| rest)
            .to_owned();
    }
    if let Some(i) = path.find("/library/").filter(|_| path.contains("/rustc/")) {
        return path[i + 1..].to_owned();
    }
    match path.find("crates/") {
        Some(i) => path[i..].to_owned(),
        None => path,
    }
}

/// バックトレースから、通ってきた関数だけを取り出す。panic の仕組みの中と、名前の分からないものは省く
/// （配布している Windows 版は関数の名前を持たないので、空になる）
fn frames(backtrace: &str) -> Vec<String> {
    const SKIP: [&str; 13] = [
        "std::",
        "core::",
        "alloc::",
        "<std::",
        "<core::",
        "<alloc::",
        // クロージャの受け渡し（`<&mut … as FnMut<…>>::call_mut`）
        "<&",
        // ウィンドウの仕組みの中（いつも同じなので、どこで起きたかを知るのに要らない）
        "winit::",
        "<winit::",
        "__rust",
        "rust_begin_unwind",
        "dtxmaniast::logging",
        "<unknown>",
    ];
    let mut out: Vec<String> = Vec::new();
    let mut lines = backtrace.lines().peekable();
    while let Some(line) = lines.next() {
        // 「  12: 名前」の次の行に「             at ファイル:行:桁」が付くことがある
        let Some((number, name)) = line.trim_start().split_once(": ") else {
            continue;
        };
        if number.parse::<u32>().is_err() {
            continue;
        }
        let place = lines
            .peek()
            .and_then(|l| l.trim_start().strip_prefix("at "))
            .map(|p| short_path(p.rsplit_once(':').map_or(p, |(p, _)| p)));
        if SKIP.iter().any(|s| name.starts_with(s)) {
            continue;
        }
        out.push(match place {
            Some(p) => format!("{name} ({p})"),
            None => name.to_owned(),
        });
        if out.len() >= MAX_FRAMES {
            break;
        }
    }
    out
}

/// 書き残した 1 つ
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    version: String,
    summary: String,
    detail: String,
}

/// 前回のエラー
#[derive(Debug, Clone, PartialEq)]
pub struct Crash {
    /// 起きた順
    entries: Vec<Entry>,
    /// 起きた時刻
    at: Option<DateTime<Local>>,
    /// そのときのログ（短くした行）
    log: Vec<String>,
}

/// まだ答えていない前回のエラー
pub fn last() -> Option<Crash> {
    read_last(&Config::dir()?)
}

fn read_last(dir: &Path) -> Option<Crash> {
    let file = dir.join(LAST_FILE);
    let text = fs::read(&file).ok()?;
    let entries = parse(&String::from_utf8_lossy(&text));
    if entries.is_empty() {
        return None;
    }
    let at = File::open(&file)
        .and_then(|f| f.metadata()?.modified())
        .ok()
        .map(DateTime::from);
    let log = fs::read(dir.join(LAST_LOG)).unwrap_or_default();
    Some(Crash {
        entries,
        at,
        log: log_lines(&String::from_utf8_lossy(&log)),
    })
}

/// 前回のエラーを片付ける（答えたか、聞かない設定のとき）
pub fn forget_last() {
    if let Some(dir) = Config::dir() {
        let _ = fs::remove_file(dir.join(LAST_FILE));
        let _ = fs::remove_file(dir.join(LAST_LOG));
    }
}

fn parse(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for line in text.lines() {
        if let Some(version) = line.strip_prefix(HEAD) {
            out.push(Entry {
                version: version.trim().to_owned(),
                summary: String::new(),
                detail: String::new(),
            });
        } else if let Some(e) = out.last_mut() {
            if e.summary.is_empty() {
                e.summary = line.trim().to_owned();
            } else {
                e.detail.push_str(line);
                e.detail.push('\n');
            }
        }
    }
    out.retain(|e| !e.summary.is_empty());
    out
}

/// ログの行を、報告に多く入るように短くする
/// （`[2026-12-23T18:37:31Z INFO  dtxmaniast::history] records: …` → `18:37:31 dtxmaniast::history: records: …`）。
/// panic の行はエラーの欄と同じなので省く
fn log_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        // 何行もある記録の 2 行目から（バックトレースなど）は省く
        let Some((head, message)) = line.strip_prefix('[').and_then(|l| l.split_once("] ")) else {
            continue;
        };
        let mut words = head.split_whitespace();
        let (Some(at), Some(level), Some(target)) = (words.next(), words.next(), words.next())
        else {
            continue;
        };
        if target.ends_with("::logging") && message.starts_with("thread '") {
            continue;
        }
        let time = at
            .split_once('T')
            .map_or(at, |(_, time)| time.trim_end_matches('Z'));
        let level = if level == "INFO" {
            String::new()
        } else {
            format!("{level} ")
        };
        out.push(format!("{time} {level}{target}: {message}"));
    }
    out
}

impl Crash {
    /// 題にするもの。ふつうは最後に起きたもの。ほかのスレッドが panic したつられて落ちたのなら、はじめのもの
    fn cause(&self) -> &Entry {
        let last = &self.entries[self.entries.len() - 1];
        if last.summary.contains("PoisonError") {
            &self.entries[0]
        } else {
            last
        }
    }

    /// 送る内容。ログは、URL に入る分だけにする（貼り付けてもらわなくて済むように）
    fn report(&self, env: &Environment, names: &Names) -> Report {
        let mut lines = self.log.len().min(LOG_LINES);
        loop {
            let report = self.compose(lines, env, names);
            if lines == 0 || matches!(report.send(), Send::Url(_)) {
                return report;
            }
            // 1 割ずつ減らす
            lines -= lines.div_ceil(10);
        }
    }

    /// 保存しておく内容（ログを長めに入れる）
    fn full_report(&self, env: &Environment, names: &Names) -> Report {
        self.compose(self.log.len().min(LOG_LINES), env, names)
    }

    /// 送る内容をブラウザで開く。`save` なら、手元（設定のフォルダの `reports`）にも残す
    pub fn open(&self, env: &Environment, names: &Names, save: bool) -> Opened {
        let saved = save
            && Config::dir().is_some_and(|d| {
                let dir = d.join(REPORTS_DIR);
                match self.full_report(env, names).save(&dir) {
                    Ok(path) => {
                        log::info!("crash report: {}", path.display());
                        true
                    }
                    Err(e) => {
                        log::warn!("cannot save the crash report: {e}");
                        false
                    }
                }
            });
        let copy = |text: &str| match dev_report::copy(text) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("could not copy the report: {e}");
                false
            }
        };
        let report = self.report(env, names);
        let (url, copied) = match report.send() {
            Send::Url(url) => (url, None),
            Send::Paste { url, body } => (url, Some(copy(&body))),
        };
        match crate::editor::open_url(&url) {
            Ok(_) => Opened {
                browser: true,
                copied,
                saved,
            },
            Err(e) => {
                log::warn!("could not open a browser: {e}");
                Opened {
                    browser: false,
                    copied: Some(copy(&report.markdown())),
                    saved,
                }
            }
        }
    }

    fn compose(&self, lines: usize, env: &Environment, names: &Names) -> Report {
        let title: String = self.cause().summary.chars().take(MAX_TITLE).collect();
        let finding = Finding {
            title,
            body: self.body(lines),
        };
        let made = t(
            "_Made by DTXManiaST after it quit because of an error._",
            "_エラーで終了したあと、DTXManiaST が作りました。_",
        );
        Report::made_by("crash", TITLE_MARK, made, finding, &["bug"], env, names)
    }

    fn body(&self, lines: usize) -> String {
        // 書く欄では見えて、送ったあとは見えない
        let mut s = format!(
            "<!-- {} -->\n\n\n### {}\n\n",
            t(
                "If you remember what you were doing when it happened, please write it below this line.",
                "何をしていたときに終了したか覚えていたら、この行の下に書いてください。"
            ),
            t("Error", "エラー")
        );
        let version = &self.cause().version;
        let _ = match self.at {
            Some(at) => writeln!(
                s,
                "DTXManiaST {version} ({})\n",
                at.format("%Y-%m-%d %H:%M")
            ),
            None => writeln!(s, "DTXManiaST {version}\n"),
        };
        s.push_str("```text\n");
        for e in &self.entries {
            let _ = writeln!(s, "{}", fenced(&e.summary));
            if !e.detail.trim().is_empty() {
                let _ = writeln!(s, "{}", fenced(e.detail.trim_end()));
            }
        }
        s.push_str("```\n");
        if lines > 0 {
            let _ = write!(
                s,
                "\n### {}\n\n```text\n",
                t("Log Before the Error", "その前のログ")
            );
            for line in &self.log[self.log.len() - lines..] {
                let _ = writeln!(s, "{}", fenced(line));
            }
            s.push_str("```\n");
        }
        s
    }
}

/// 「送る内容を見る」を選んだあと、どうなったか（板に出す文を選ぶ）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened {
    /// ブラウザで下書きを開けた
    browser: bool,
    /// 下書きに入りきらないか、ブラウザを開けなかったので、クリップボードに入れようとした（入れられたら true）
    copied: Option<bool>,
    /// 手元にも残した
    saved: bool,
}

/// コードの囲みの中に入れられるようにする
fn fenced(s: &str) -> String {
    s.replace("```", "'''")
}

type Rect = (f32, f32, f32, f32);

const PANEL: Rect = (240.0, 130.0, 800.0, 470.0);
/// 行の始まり（板の上の端から）
const ROWS_Y: f32 = 220.0;
const ROW_H: f32 = 50.0;
const ROW_STEP: f32 = 60.0;

/// 板で選ぶこと
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// 送る内容を見る（GitHub の画面をブラウザで開く）
    See,
    /// 今回は送らない
    NotNow,
    /// 次からは聞かない
    Never,
    /// 閉じる（開いたあと）
    Close,
    /// もう一度開く（開いたあと。サインインを求められて、下書きが消えたときなど）
    Again,
}

impl Answer {
    /// 行に出す名前と、右に添える文
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Answer::See => (
                t(
                    "See the Report (Opens GitHub)",
                    "送る内容を見る（GitHub が開きます）",
                ),
                t("Needs a GitHub account", "GitHub のアカウントが必要です"),
            ),
            Answer::NotNow => (t("Not This Time", "今回は送らない"), ""),
            Answer::Never => (t("Don't Ask Again", "次からは聞かない"), ""),
            Answer::Close => (t("Close", "閉じる"), ""),
            Answer::Again => (t("Open It Again", "もう一度開く"), ""),
        }
    }
}

/// タイトルに重ねて、前回のエラーを知らせるかを聞く板
#[derive(Default)]
pub struct CrashView {
    row: usize,
    /// 「送る内容を見る」を選んだあと
    opened: Option<Opened>,
    /// 描いた行の場所（マウスで選ぶとき）
    spots: Vec<Rect>,
}

impl CrashView {
    /// 送る内容を開いた。どうなったかを出し、もう一度開けるようにする
    pub fn set_opened(&mut self, mut opened: Opened) {
        match self.opened {
            // もう一度開いたときは、その行を選んだまま（手元には、はじめに開いたときに残した）
            Some(before) => opened.saved |= before.saved,
            None => self.row = 0,
        }
        self.opened = Some(opened);
    }

    /// 送る内容を開いたあと（画面が変わった直後のパッドを効かせないために、聞いているときと分ける）
    pub fn opened(&self) -> bool {
        self.opened.is_some()
    }

    fn answers(&self) -> &'static [Answer] {
        if self.opened() {
            &[Answer::Close, Answer::Again]
        } else {
            &[Answer::See, Answer::NotNow, Answer::Never]
        }
    }

    /// 上（-1）か下（1）の行へ。端では止まる。動いたら true
    pub fn step(&mut self, by: i32) -> bool {
        let last = self.answers().len() as i32 - 1;
        let to = (self.row as i32 + by).clamp(0, last) as usize;
        std::mem::replace(&mut self.row, to) != to
    }

    pub fn answer(&self) -> Answer {
        self.answers()[self.row]
    }

    /// LC と Esc
    pub fn cancel(&self) -> Answer {
        if self.opened() {
            Answer::Close
        } else {
            Answer::NotNow
        }
    }

    /// マウスで押した行を選ぶ（押したら true。決定として扱う）
    pub fn click(&mut self, p: Pos2) -> bool {
        let hit = self
            .spots
            .iter()
            .position(|&(x, y, w, h)| p.x >= x && p.x < x + w && p.y >= y && p.y < y + h);
        if let Some(i) = hit {
            self.row = i;
        }
        hit.is_some()
    }

    /// 見出しと本文、下に添える文
    fn texts(&self) -> (&'static str, String, &'static str) {
        let Some(o) = self.opened else {
            return (
                t(
                    "The game quit because of an error last time",
                    "前回、エラーで終了しました",
                ),
                t(
                    "Sorry about that. If you can, please let the developer know what happened. The report has where the error happened, some details about your PC and its audio and MIDI devices, and the log. You can read it all on GitHub before you send it. Your PC name and user name are hidden.",
                    "ご迷惑をおかけしました。よければ、何が起きたかを開発者に知らせてください。送る内容（エラーの場所、PC と音・MIDI の機器の情報、ログ）は、送る前に GitHub の画面で見られます。PC の名前やユーザー名は伏せます。",
                )
                .to_owned(),
                t(
                    "Your records and settings are safe.",
                    "遊んだ記録と設定は消えていません。",
                ),
            );
        };
        let title = if o.browser {
            t(
                "Opened GitHub in your browser",
                "ブラウザで GitHub を開きました",
            )
        } else {
            t("Couldn't open a browser", "ブラウザを開けませんでした")
        };
        let issues = dev_report::ISSUES_URL;
        let mut text = match (o.browser, o.copied) {
            (true, None) => t(
                "Nothing has been sent yet. Check the report and submit it on GitHub. It helps a lot if you add what you were doing when the game quit.",
                "まだ送られていません。内容を確かめて、GitHub の画面で送ってください。何をしていたときに終了したかも書いてもらえると、とても助かります。",
            )
            .to_owned(),
            (true, Some(true)) => t(
                "Nothing has been sent yet. The report is long, so it was copied to your clipboard. Paste it into the description on GitHub and submit it there.",
                "まだ送られていません。内容が長いので、クリップボードにコピーしました。GitHub の画面の本文の欄に貼り付けて、送ってください。",
            )
            .to_owned(),
            (true, Some(false)) => t(
                "Nothing has been sent yet. The report is too long for the link, so please attach the saved file on GitHub and submit it there.",
                "まだ送られていません。内容が長くて入りきらないので、保存したファイルを GitHub の画面で添えて、送ってください。",
            )
            .to_owned(),
            (false, Some(true)) => tf!(
                "The report was copied to your clipboard. Open {issues} in a browser and paste it into a new issue.",
                "内容をクリップボードにコピーしました。ブラウザで {issues} を開いて、新しい Issue に貼り付けて送ってください。"
            ),
            (false, _) => tf!(
                "Open {issues} in a browser and attach the saved file to a new issue.",
                "ブラウザで {issues} を開いて、保存したファイルを新しい Issue に添えて送ってください。"
            ),
        };
        if o.browser {
            text.push_str(t(
                " If GitHub asked you to sign in, sign in and then open it again from here.",
                "サインインを求められたときは、サインインしてから、ここでもう一度開いてください。",
            ));
        }
        let note = if o.saved {
            t(
                "A copy is saved in the reports folder next to your settings.",
                "同じ内容を、設定のフォルダの reports にも保存しました。",
            )
        } else {
            ""
        };
        (title, text, note)
    }

    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx) {
        c.cover(Color32::from_black_alpha(150));
        let (px, py, pw, ph) = PANEL;
        ui::panel(c, px, py, pw, ph);
        let (x, w) = (px + 36.0, pw - 72.0);
        let (title, text, note) = self.texts();
        ui::text(c, g, title, x, py + 34.0, &bold(27.0, ui::TEXT), w);
        let dim = plain(18.0, ui::DIM);
        ui::paragraph(c, g, &text, x, py + 84.0, w, 27.0, py + ROWS_Y - 10.0, &dim);
        self.spots.clear();
        let mut y = py + ROWS_Y;
        for (i, a) in self.answers().iter().enumerate() {
            let sel = i == self.row;
            if sel {
                ui::selection(c, x, y, w, ROW_H, 1.0);
            }
            let (name, side) = a.label();
            let color = if sel { ui::YELLOW } else { ui::TEXT };
            ui::text(c, g, name, x + 20.0, y + 11.0, &bold(20.0, color), 440.0);
            let dim = plain(15.0, ui::DIM);
            ui::text_right(c, g, side, x + w - 18.0, y + 15.0, &dim, 250.0);
            self.spots.push((x, y, w, ROW_H));
            y += ROW_STEP;
        }
        ui::text(c, g, note, x, py + ph - 42.0, &plain(16.0, ui::DIM), w);
        ui::legend(
            c,
            g,
            &[
                (&[Pad::HT], t("Up", "上")),
                (&[Pad::LT], t("Down", "下")),
                (&[Pad::CY, Pad::RD], t("Select (Enter)", "決定（Enter）")),
                (&[Pad::LC], t("Close (Esc)", "閉じる（Esc）")),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dtxmaniast-crash-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_last_crash_is_kept_with_its_log_until_it_is_answered() {
        let dir = temp_dir("keep");
        // ふつうに終わっていれば何も無い
        keep_last(&dir).unwrap();
        assert_eq!(read_last(&dir), None);

        append(
            &dir.join(FILE),
            "a.rs:1: boom",
            "thread: main\n  f (a.rs:1)",
        )
        .unwrap();
        fs::write(
            dir.join(PREV_LOG_FILE),
            "[2026-12-23T01:02:03Z INFO  app] ready\n",
        )
        .unwrap();
        keep_last(&dir).unwrap();
        assert!(!dir.join(FILE).exists());
        let crash = read_last(&dir).unwrap();
        assert_eq!(
            crash.entries,
            [Entry {
                version: version::CURRENT.to_owned(),
                summary: "a.rs:1: boom".to_owned(),
                detail: "thread: main\n  f (a.rs:1)\n".to_owned(),
            }]
        );
        assert!(crash.at.is_some());
        assert_eq!(crash.log, ["01:02:03 app: ready"]);

        // 答えないまま次に起動しても、そのときのログのまま残っている
        fs::write(
            dir.join(PREV_LOG_FILE),
            "[2026-12-24T00:00:00Z INFO  app] x\n",
        )
        .unwrap();
        keep_last(&dir).unwrap();
        assert_eq!(read_last(&dir).unwrap(), crash);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_crash_without_its_log_does_not_borrow_an_older_one() {
        let dir = temp_dir("nolog");
        fs::write(dir.join(LAST_LOG), "[2026-12-01T00:00:00Z INFO  app] old\n").unwrap();
        append(&dir.join(FILE), "boom", "").unwrap();
        assert!(keep_last(&dir).is_err());
        let crash = read_last(&dir).unwrap();
        assert!(crash.log.is_empty());
        assert_eq!(crash.entries[0].detail, "");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn source_paths_are_shortened() {
        for (path, want) in [
            ("crates/app/src/main.rs", "crates/app/src/main.rs"),
            (r"crates\app\src\main.rs", "crates/app/src/main.rs"),
            ("./crates/app/src/main.rs", "crates/app/src/main.rs"),
            (
                r"C:\Users\runner\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\wgpu-29.0.1\src\lib.rs",
                "wgpu-29.0.1/src/lib.rs",
            ),
            (
                "/rustc/0123456789abcdef/library/core/src/option.rs",
                "library/core/src/option.rs",
            ),
        ] {
            assert_eq!(short_path(path), want);
        }
    }

    #[test]
    fn a_panic_names_the_place_and_our_own_functions() {
        let backtrace = "   0: std::backtrace::Backtrace::create\n             at /rustc/abc/library/std/src/backtrace.rs:331:13
   1: dtxmaniast::logging::install_panic_hook::{{closure}}\n             at ./crates/app/src/logging.rs:94:25
   2: core::option::expect_failed
   3: <dtxmaniast::App>::draw\n             at ./crates/app/src/main.rs:6650:9
   4: <unknown>
   5: <dtxmaniast::App as winit::application::ApplicationHandler>::about_to_wait\n             at ./crates/app/src/main.rs:7523:14
   6: winit::event_loop::dispatch_event_for_app::<(), dtxmaniast::App>
   7: <&mut <winit::event_loop::EventLoop<()>>::run_app<dtxmaniast::App>::{closure#0} as core::ops::function::FnMut<()>>::call_mut
   8: <winit::platform_impl::linux::x11::EventLoop<()>>::single_iteration
   9: dtxmaniast::main
";
        let (summary, detail) = panic_text(
            "main",
            Some("crates/app/src/main.rs:6650"),
            "no song\n  at all",
            backtrace,
        );
        assert_eq!(summary, "crates/app/src/main.rs:6650: no song at all");
        assert_eq!(
            detail,
            "thread: main
  <dtxmaniast::App>::draw (crates/app/src/main.rs:6650)
  <dtxmaniast::App as winit::application::ApplicationHandler>::about_to_wait (crates/app/src/main.rs:7523)
  dtxmaniast::main"
        );
        // 名前の無いバックトレースなら、スレッドだけ
        assert_eq!(
            panic_text("audio", None, "boom", "   0: <unknown>\n   1: <unknown>\n"),
            ("boom".to_owned(), "thread: audio".to_owned())
        );
    }

    #[test]
    fn log_lines_are_shortened_and_skip_the_panic_itself() {
        let log = "[2026-12-23T18:37:31Z INFO  dtxmaniast::history] records: ok\n\
            [2026-12-23T18:37:32Z WARN  dtxmaniast] slow\n\
            [2026-12-23T18:37:33Z ERROR dtxmaniast::logging] thread 'main' panicked at x.rs:1:2:\n\
            boom\n   0: a\n\
            [2026-12-23T18:37:34Z INFO  dtxmaniast] after\n";
        assert_eq!(
            log_lines(log),
            [
                "18:37:31 dtxmaniast::history: records: ok",
                "18:37:32 WARN dtxmaniast: slow",
                "18:37:34 dtxmaniast: after",
            ]
        );
    }

    fn crash(summaries: &[&str], log: usize) -> Crash {
        Crash {
            entries: summaries
                .iter()
                .map(|&s| Entry {
                    version: "0.23.0".to_owned(),
                    summary: s.to_owned(),
                    detail: String::new(),
                })
                .collect(),
            at: None,
            log: (0..log)
                .map(|i| format!("00:00:00 app: 曲 {i} を C:\\Users\\tate\\Songs から読みました"))
                .collect(),
        }
    }

    #[test]
    fn the_report_fits_in_the_link_and_hides_names() {
        let env = Environment {
            rows: vec![("OS".to_owned(), "windows x86_64".to_owned())],
        };
        let names = Names::default();
        let c = crash(&["a.rs:1: boom"], 500);
        let r = c.report(&env, &names);
        let Send::Url(url) = r.send() else {
            panic!("the report should fit in the link");
        };
        // 入るだけ入れてある（残りが 1 割の行を足せるほどは空いていない）
        assert!(url.len() > 5500, "{}", url.len());
        assert_eq!(r.title, "[crash] a.rs:1: boom");
        // 新しい行のほうを残す
        assert!(r.body.contains("曲 499 "));
        assert!(!r.body.contains("曲 0 "));
        assert!(!r.body.contains("tate"));
        assert!(r.body.contains("windows x86_64"));
        // 保存する分は、もっと長い
        assert!(c.full_report(&env, &names).body.contains("曲 300 "));
        // ログが無くても作れる
        assert!(
            crash(&["boom"], 0)
                .report(&env, &names)
                .title
                .contains("boom")
        );
    }

    #[test]
    fn the_title_is_the_first_cause_when_another_thread_failed_first() {
        let c = crash(
            &["scan.rs:3: index out of bounds", "x: PoisonError { .. }"],
            0,
        );
        assert_eq!(c.cause().summary, "scan.rs:3: index out of bounds");
        // 関係の無い panic があとから起きたのなら、最後のもの
        let c = crash(&["scan.rs:3: index out of bounds", "main.rs:9: boom"], 0);
        assert_eq!(c.cause().summary, "main.rs:9: boom");
        // どちらも中身には入れる
        let body = c.body(0);
        assert!(body.contains("scan.rs:3") && body.contains("main.rs:9"));
    }

    #[test]
    fn answers_are_chosen_with_the_rows() {
        let mut v = CrashView::default();
        assert_eq!(v.answer(), Answer::See);
        assert!(!v.step(-1));
        assert!(v.step(1) && v.step(1));
        assert!(!v.step(1));
        assert_eq!(v.answer(), Answer::Never);
        v.spots = vec![(0.0, 0.0, 10.0, 10.0), (0.0, 20.0, 10.0, 10.0)];
        assert!(!v.click(Pos2::new(5.0, 15.0)));
        assert!(v.click(Pos2::new(5.0, 25.0)));
        assert_eq!(v.answer(), Answer::NotNow);
        assert_eq!(v.cancel(), Answer::NotNow);
    }

    #[test]
    fn the_report_can_be_opened_again_after_signing_in() {
        let mut v = CrashView::default();
        v.step(1);
        let opened = Opened {
            browser: true,
            copied: None,
            saved: true,
        };
        v.set_opened(opened);
        // 閉じるほうを選んでおく
        assert_eq!((v.answer(), v.cancel()), (Answer::Close, Answer::Close));
        assert!(v.step(1));
        assert!(!v.step(1));
        assert_eq!(v.answer(), Answer::Again);
        v.set_opened(Opened {
            saved: false,
            ..opened
        });
        assert_eq!(v.answer(), Answer::Again);
        assert_eq!(v.opened, Some(opened));
    }

    #[test]
    fn the_panel_says_how_to_send_what_could_not_be_opened() {
        for lang in i18n::Lang::ALL {
            let _l = i18n::scoped(lang);
            let texts = |browser, copied| {
                let mut v = CrashView::default();
                v.set_opened(Opened {
                    browser,
                    copied,
                    saved: true,
                });
                let (title, text, _) = v.texts();
                (title, text)
            };
            let url = dev_report::ISSUES_URL;
            let all = [
                texts(true, None),
                texts(true, Some(true)),
                texts(true, Some(false)),
                texts(false, Some(true)),
                texts(false, Some(false)),
            ];
            for (i, (title, text)) in all.iter().enumerate() {
                // ブラウザを開けなかったときだけ、開く場所を書く
                assert_eq!(text.contains(url), i >= 3, "{text}");
                assert_eq!(*title == all[0].0, i < 3);
                assert!(all[..i].iter().all(|(_, t)| t != text));
            }
        }
    }
}
