//! Discord に遊んでいる曲を出す（Rich Presence）。
//!
//! 設定 ＞ 全般 の「Discord に遊んでいる曲を出す」（既定は OFF）が ON のあいだだけ、同じ PC で動いている Discord に
//! 曲名と難易度、していること、曲の残り時間を渡す。受け取った Discord が、プロフィールやフレンドの一覧に出す。
//! 渡すのはここまでで、スコアや記録は渡さない（2026-12-23 ユーザーが「曲名と難易度まで」を選んだ）。
//!
//! - やり取りは PC の中の通り道だけで行う（Windows は名前付きパイプ、macOS と Linux は Unix ソケット）。
//!   このアプリからインターネットへは送らない。OFF のあいだは何にもつながない
//! - 通り道の形は、8 バイトの頭（種類と本文の長さ。どちらもリトルエンディアンの u32）と JSON の本文。
//!   最初に挨拶（[`APP_ID`]）を送ると、受け取ったという返事が来る。そのあとは `SET_ACTIVITY` を送るだけ
//! - 読み書きは相手しだいで止まるので、専用のスレッドで行う。Discord が動いていなければ、間をあけて探し直す
//! - 閉じれば（OFF にするか、アプリを終えれば）Discord が表示を消す

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use i18n::tf;
use serde_json::{Value, json};

/// Discord の開発者ページで作ったアプリの番号（公開してよい番号。2026-12-23 ユーザーが作った）
const APP_ID: &str = "1585346982904340524";
/// 表示に添える絵（紹介サイトに置いたアプリのアイコン。Discord が取りに行く）
const ICON_URL: &str = "https://dtxmaniast.tates.app/icon.png";

/// 続けて送るときに空ける間（Discord は 20 秒に 5 回までしか受け取らない）
const SEND_EVERY: Duration = Duration::from_secs(4);
/// 変わらなくても送り直す間。Discord を閉じたか起動し直したことに、ここで気づく
const REFRESH_EVERY: Duration = Duration::from_secs(20);
/// Discord が見つからないとき、探し直すまでの間
const RETRY_EVERY: Duration = Duration::from_secs(15);
/// 返事を待つ長さ（Unix ソケットだけ。Windows のパイプには付けられない）
#[cfg(unix)]
const REPLY_WAIT: Duration = Duration::from_secs(5);
/// 返事の本文の長さの上限（これより長ければ話の通じない相手とみなす）
const REPLY_MAX: usize = 1 << 20;
/// 1 行に出せる文字の数（Discord の決まりで 2〜128 文字）
const LINE_MAX: usize = 128;
/// 曲が終わる時刻の、同じとみなす差（描くたびに測り直すと少しずれる）
const END_SLACK_MS: i64 = 1500;

/// Discord に出すこと
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// 1 行目（曲名と難易度など）
    pub details: String,
    /// 2 行目（していること。無ければ空）
    pub state: String,
    /// 曲が終わる時刻（UNIX 時刻のミリ秒）。あれば残り時間、無ければ起動してからの時間が出る
    pub end_ms: Option<i64>,
}

impl Activity {
    /// 送り直さなくてよいほど同じか
    fn same(&self, other: &Self) -> bool {
        self.details == other.details
            && self.state == other.state
            && match (self.end_ms, other.end_ms) {
                (Some(a), Some(b)) => (a - b).abs() <= END_SLACK_MS,
                (a, b) => a == b,
            }
    }
}

/// 曲名と難易度の 1 行（「Neon Skyline（MASTER 7.45）」）
pub fn song_line(title: &str, difficulty: &str, level: Option<f64>) -> String {
    let chart = match level {
        Some(level) => format!("{difficulty} {level:.2}"),
        None => difficulty.to_owned(),
    };
    tf!("{title} ({chart})", "{title}（{chart}）")
}

/// つながり具合（設定の画面に出す）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Discord を探している（動いていない）
    Looking,
    Connected,
    /// Discord はいるが断られた
    Refused,
}

static STATUS: Mutex<Status> = Mutex::new(Status::Looking);

/// いまのつながり具合（ON にしているあいだだけ意味がある）
pub fn status() -> Status {
    STATUS.lock().map_or(Status::Looking, |s| *s)
}

fn set_status(now: Status) {
    if let Ok(mut s) = STATUS.lock()
        && *s != now
    {
        log::info!("discord: {now:?}");
        *s = now;
    }
}

/// Discord へ渡す係
pub struct Discord {
    /// 係のスレッドへの口。OFF のあいだは無い
    link: Option<Sender<Activity>>,
    /// 最後に渡したもの
    shown: Option<Activity>,
    /// アプリを起動した時刻（UNIX 時刻のミリ秒）
    started_ms: i64,
}

impl Discord {
    pub fn new() -> Self {
        Self {
            link: None,
            shown: None,
            started_ms: unix_ms(),
        }
    }

    /// いま出すものを渡す。`None` なら（OFF にしたら）つながりを閉じて消す
    pub fn set(&mut self, activity: Option<Activity>) {
        let Some(activity) = activity else {
            self.link = None;
            self.shown = None;
            return;
        };
        if self.shown.as_ref().is_some_and(|a| a.same(&activity)) {
            return;
        }
        let started_ms = self.started_ms;
        let tx = self.link.get_or_insert_with(|| {
            set_status(Status::Looking);
            let (tx, rx) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("discord".into())
                .spawn(move || run(&rx, &set_status, started_ms, &paths()));
            if let Err(e) = spawned {
                log::warn!("discord: could not start the thread: {e}");
            }
            tx
        });
        // 係が終わっていれば（始められなかったなど）届かないだけ
        let _ = tx.send(activity.clone());
        self.shown = Some(activity);
    }
}

/// いまの UNIX 時刻（ミリ秒）
pub fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// 係のスレッド。口が閉じたら（OFF にしたら）表示を消して終わる。`tell` につながり具合を知らせる
fn run(rx: &Receiver<Activity>, tell: &dyn Fn(Status), started_ms: i64, paths: &[PathBuf]) {
    let mut want: Option<Activity> = None;
    let mut pipe: Option<Pipe> = None;
    // 次に送る（つながっていなければ探す）時刻
    let mut next = Instant::now();
    let mut sent_at: Option<Instant> = None;
    loop {
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(a) => {
                want = Some(a);
                // 続けて変わったら、間をあけて最後のものだけ送る
                if pipe.is_some() {
                    let now = Instant::now();
                    next = next.min(sent_at.map_or(now, |t| (t + SEND_EVERY).max(now)));
                }
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let now = Instant::now();
        let Some(activity) = &want else {
            next = now + RETRY_EVERY;
            continue;
        };
        if pipe.is_none() {
            match Pipe::open(paths) {
                Ok(p) => pipe = Some(p),
                Err(e) => {
                    log::debug!("discord: {e}");
                    tell(match e.kind() {
                        io::ErrorKind::PermissionDenied => Status::Refused,
                        _ => Status::Looking,
                    });
                }
            }
        }
        next = now + RETRY_EVERY;
        if let Some(p) = &mut pipe {
            match p.set_activity(Some(&activity_json(activity, started_ms))) {
                Ok(()) => {
                    tell(Status::Connected);
                    sent_at = Some(now);
                    next = now + REFRESH_EVERY;
                }
                Err(e) => {
                    log::debug!("discord: lost: {e}");
                    pipe = None;
                    tell(Status::Looking);
                }
            }
        }
    }
    if let Some(p) = &mut pipe {
        let _ = p.set_activity(None);
    }
}

/// `SET_ACTIVITY` で渡す中身
fn activity_json(a: &Activity, started_ms: i64) -> Value {
    let mut v = json!({
        "timestamps": match a.end_ms {
            Some(end) => json!({ "end": end }),
            None => json!({ "start": started_ms }),
        },
        "assets": {
            "large_image": ICON_URL,
            "large_text": format!("DTXManiaST {}", crate::version::current()),
        },
        "instance": false,
    });
    for (key, text) in [("details", &a.details), ("state", &a.state)] {
        if let Some(line) = line(text) {
            v[key] = json!(line);
        }
    }
    v
}

/// Discord が受け取れる 1 行にする（2〜128 文字。短すぎれば空白を足し、長すぎれば「…」で切る）
fn line(text: &str) -> Option<String> {
    let text = text.trim();
    match text.chars().count() {
        0 => None,
        1 => Some(format!("{text} ")),
        n if n <= LINE_MAX => Some(text.to_owned()),
        _ => Some(text.chars().take(LINE_MAX - 1).chain(['…']).collect()),
    }
}

/// 断られたわけ。ログに書くのは番号と文だけ（挨拶の返事には使っている人の名前などが入っているので、
/// 返事をそのまま書かない）
fn reason(data: &Value) -> String {
    format!("{} {}", data["code"], data["message"])
}

/// 頭の「種類」
mod op {
    pub const HELLO: u32 = 0;
    pub const FRAME: u32 = 1;
    pub const CLOSE: u32 = 2;
    pub const PING: u32 = 3;
    pub const PONG: u32 = 4;
}

#[cfg(windows)]
type Stream = std::fs::File;
#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;

/// Discord との通り道
struct Pipe {
    stream: Stream,
    /// 送った回数（返事と見比べるための番号に使う）
    nonce: u64,
}

impl Pipe {
    /// 動いている Discord を探して挨拶する。断られたら `PermissionDenied`
    fn open(paths: &[PathBuf]) -> io::Result<Self> {
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for path in paths {
            match connect(path) {
                Ok(stream) => {
                    let mut pipe = Self { stream, nonce: 0 };
                    pipe.hello()?;
                    return Ok(pipe);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn hello(&mut self) -> io::Result<()> {
        self.write(op::HELLO, &json!({ "v": 1, "client_id": APP_ID }))?;
        self.read_frame().map(drop)
    }

    /// 出すものを渡す。`None` なら消す
    fn set_activity(&mut self, activity: Option<&Value>) -> io::Result<()> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.write(
            op::FRAME,
            &json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": std::process::id(), "activity": activity },
                "nonce": nonce,
            }),
        )?;
        // 頼んだものの返事が来るまで読む（ほかの知らせが先に来ることがある）
        loop {
            let reply = self.read_frame()?;
            if reply["nonce"].as_str() == Some(&nonce) {
                if reply["evt"] == "ERROR" {
                    log::warn!("discord: refused the activity: {}", reason(&reply["data"]));
                }
                return Ok(());
            }
        }
    }

    fn write(&mut self, op: u32, body: &Value) -> io::Result<()> {
        let body = body.to_string();
        // 頭と本文を分けて書くと、別々に届いて読み違える相手がいるので、まとめて書く
        let mut buf = Vec::with_capacity(8 + body.len());
        buf.extend(op.to_le_bytes());
        buf.extend((body.len() as u32).to_le_bytes());
        buf.extend(body.as_bytes());
        self.stream.write_all(&buf)
    }

    /// 次の知らせを読む（生きているかの問い合わせには、ここで答える）
    fn read_frame(&mut self) -> io::Result<Value> {
        loop {
            let mut head = [0u8; 8];
            self.stream.read_exact(&mut head)?;
            let word =
                |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            let (op, len) = (word(0), word(4) as usize);
            if len > REPLY_MAX {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut body = vec![0u8; len];
            self.stream.read_exact(&mut body)?;
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            match op {
                op::FRAME => return Ok(body),
                op::PING => self.write(op::PONG, &body)?,
                op::CLOSE => {
                    log::warn!("discord: closed: {}", reason(&body));
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                _ => {}
            }
        }
    }
}

#[cfg(windows)]
fn connect(path: &std::path::Path) -> io::Result<Stream> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
}

#[cfg(unix)]
fn connect(path: &std::path::Path) -> io::Result<Stream> {
    let stream = Stream::connect(path)?;
    stream.set_read_timeout(Some(REPLY_WAIT))?;
    stream.set_write_timeout(Some(REPLY_WAIT))?;
    Ok(stream)
}

/// Discord が通り道を作る場所（いくつも起動していると番号が増える）
#[cfg(windows)]
fn paths() -> Vec<PathBuf> {
    (0..10)
        .map(|i| PathBuf::from(format!(r"\\.\pipe\discord-ipc-{i}")))
        .collect()
}

#[cfg(unix)]
fn paths() -> Vec<PathBuf> {
    // Linux の Flatpak 版と Snap 版は、自分のフォルダの中に作る
    const INSIDE: [&str; 3] = ["", "app/com.discordapp.Discord", "snap.discord"];
    let mut dirs: Vec<PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain([PathBuf::from("/tmp")])
        .collect();
    dirs.dedup();
    dirs.iter()
        .flat_map(|d| INSIDE.map(|sub| d.join(sub)))
        .flat_map(|d| (0..10).map(move |i| d.join(format!("discord-ipc-{i}"))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(details: &str, state: &str, end_ms: Option<i64>) -> Activity {
        Activity {
            details: details.to_owned(),
            state: state.to_owned(),
            end_ms,
        }
    }

    #[test]
    fn lines_fit_the_limits_of_discord() {
        assert_eq!(line("  "), None);
        assert_eq!(line("あ").as_deref(), Some("あ "));
        assert_eq!(line(" Neon ").as_deref(), Some("Neon"));
        let long = line(&"曲".repeat(200)).unwrap();
        assert_eq!(long.chars().count(), 128);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn the_payload_has_only_what_the_user_chose() {
        let playing = activity_json(
            &act("Neon Skyline（MASTER 7.45）", "演奏中", Some(9000)),
            1000,
        );
        assert_eq!(playing["details"], "Neon Skyline（MASTER 7.45）");
        assert_eq!(playing["state"], "演奏中");
        // 残り時間だけ。両方渡すと、起動してからの時間が出てしまう
        assert_eq!(playing["timestamps"], json!({ "end": 9000 }));
        let menu = activity_json(&act("", "曲を選んでいます", None), 1000);
        assert_eq!(menu["timestamps"], json!({ "start": 1000 }));
        assert!(menu.get("details").is_none());
    }

    #[test]
    fn the_song_line_names_the_difficulty() {
        let _l = i18n::scoped(i18n::Lang::Ja);
        assert_eq!(
            song_line("Neon Skyline", "MASTER", Some(7.45)),
            "Neon Skyline（MASTER 7.45）"
        );
        assert_eq!(
            song_line("Neon Skyline", "BASIC", None),
            "Neon Skyline（BASIC）"
        );
        let _l = i18n::scoped(i18n::Lang::En);
        assert_eq!(
            song_line("Neon Skyline", "MASTER", Some(7.4)),
            "Neon Skyline (MASTER 7.40)"
        );
    }

    #[test]
    fn small_changes_of_the_end_are_not_sent_again() {
        let a = act("A", "演奏中", Some(100_000));
        assert!(a.same(&act("A", "演奏中", Some(101_000))));
        // 早送りや一時停止で終わりが変わったら送り直す
        assert!(!a.same(&act("A", "演奏中", Some(105_000))));
        assert!(!a.same(&act("A", "一時停止中", None)));
        assert!(!a.same(&act("B", "演奏中", Some(100_000))));
    }

    /// Discord の代わりをする相手と、実際にやり取りする
    #[cfg(unix)]
    mod wire {
        use super::*;
        use std::os::unix::net::{UnixListener, UnixStream};

        fn read(s: &mut UnixStream) -> (u32, Value) {
            let mut head = [0u8; 8];
            s.read_exact(&mut head).unwrap();
            let op = u32::from_le_bytes(head[..4].try_into().unwrap());
            let len = u32::from_le_bytes(head[4..].try_into().unwrap());
            let mut body = vec![0u8; len as usize];
            s.read_exact(&mut body).unwrap();
            (op, serde_json::from_slice(&body).unwrap())
        }

        fn write(s: &mut UnixStream, op: u32, body: &Value) {
            let body = body.to_string();
            s.write_all(&op.to_le_bytes()).unwrap();
            s.write_all(&(body.len() as u32).to_le_bytes()).unwrap();
            s.write_all(body.as_bytes()).unwrap();
        }

        fn socket(name: &str) -> (UnixListener, PathBuf) {
            let path = std::env::temp_dir().join(format!("nxt-{name}-{}", std::process::id()));
            let _ = std::fs::remove_file(&path);
            (UnixListener::bind(&path).unwrap(), path)
        }

        #[test]
        fn shows_the_song_and_clears_it_when_turned_off() {
            let (listener, path) = socket("discord");
            let missing = path.with_extension("none");
            let paths = [missing, path.clone()];
            let (tx, rx) = mpsc::channel();
            let (seen, status) = mpsc::channel();
            let worker = std::thread::spawn(move || {
                run(&rx, &|s| seen.send(s).unwrap(), 1000, &paths);
            });
            tx.send(act("Neon Skyline", "演奏中", None)).unwrap();

            let (mut s, _) = listener.accept().unwrap();
            let (op, hello) = read(&mut s);
            assert_eq!((op, &hello["client_id"]), (op::HELLO, &json!(APP_ID)));
            write(
                &mut s,
                op::FRAME,
                &json!({ "cmd": "DISPATCH", "evt": "READY" }),
            );
            let (op, set) = read(&mut s);
            assert_eq!((op, &set["cmd"]), (op::FRAME, &json!("SET_ACTIVITY")));
            assert_eq!(set["args"]["activity"]["details"], "Neon Skyline");
            assert_eq!(set["args"]["pid"], std::process::id());
            // 返事の前に問い合わせが来ても、答えてから返事を待つ
            write(&mut s, op::PING, &json!({ "n": 7 }));
            assert_eq!(read(&mut s), (op::PONG, json!({ "n": 7 })));
            write(
                &mut s,
                op::FRAME,
                &json!({ "nonce": set["nonce"], "evt": null }),
            );

            // OFF にすると、表示を消してから閉じる
            drop(tx);
            let (_, clear) = read(&mut s);
            assert_eq!(clear["args"]["activity"], Value::Null);
            write(
                &mut s,
                op::FRAME,
                &json!({ "nonce": clear["nonce"], "evt": null }),
            );
            worker.join().unwrap();
            assert_eq!(status.iter().last(), Some(Status::Connected));
            std::fs::remove_file(&path).unwrap();
        }

        #[test]
        fn a_refused_hello_is_reported() {
            let (listener, path) = socket("discord-refused");
            let paths = [path.clone()];
            let client = std::thread::spawn(move || Pipe::open(&paths).map(drop));
            let (mut s, _) = listener.accept().unwrap();
            read(&mut s);
            write(
                &mut s,
                op::CLOSE,
                &json!({ "code": 4000, "message": "Invalid Client ID" }),
            );
            let e = client.join().unwrap().unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
            std::fs::remove_file(&path).unwrap();
        }
    }
}
