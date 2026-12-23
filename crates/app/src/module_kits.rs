//! 曲ごとの音源のキット（Roland V71・V51・V31。番地表は 3 機種で同じ）。
//!
//! - 曲を始めるとき（読み込みの画面）に、その曲に決めたキットへ音源を切り替える
//! - 選曲に戻るとき・アプリを終えるときに、切り替える前のキットに戻す。書き戻しの記録
//!   （[`crate::module_link`]）を使うので、落ちても次に起動したときに戻る
//! - キットを選んでいるあいだは、選んでいるキットに音源を切り替え、鳴る音が変わったころから
//!   曲の見せ場のドラム（[`crate::kit_demo`]。BGM はアプリが流し、ここはくり返しの頭の時刻に合わせて
//!   ノートを送る）か、試しのフレーズ（[`crate::kit_phrase`]）を音源で鳴らす。次を選ぶと途中でやめる
//! - キットの名前は音源から読み、設定のフォルダの `v51_kits.toml` など（機種ごと）に覚えておく
//! - 曲ごとのキットは機種ごとに残す（V71 のキット 12 と V51 のキット 12 は別の音なので）
//! - 機種の名前の MIDI ポートがあり、Identity Request に返事をした機種を「つないでいる」とする。
//!   つないでいなければ、画面には曲ごとのキットを出さない
//!
//! 音源とのやり取りはこのスレッド 1 本で順に行い、画面のスレッドは待たない。音源とのつながりは
//! 用があるときだけ開き、しばらく用が無ければ閉じる（測る道具と取り合わないように）。
//! 測定（V51、2026-11-28、issue #113）: キットを書いてから鳴る音が変わるまで 0.2〜0.5 秒より長い、RQ1 の往復は 72 ms。

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use drum_module::vseries::{self, Model, Unit};
use dtx::DrumLane;
use midir::MidiOutput;
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::kit_demo::{self, Score};
use crate::kit_phrase;
use crate::midi;
use crate::module_link::{ModuleLink, Restored, port_model};
use crate::pad_mute;
use crate::time::{host_us, us_to_instant};

/// キットを書いてから、鳴る音が変わりきるまで待つ時間（測定では 0.5 秒でもまだ小さく鳴った）
pub const SETTLE: Duration = Duration::from_millis(1000);
/// 読み込みの画面で、キットの切り替えを待つ長さの上限（音源の返事が遅いときなど）
pub const MAX_WAIT: Duration = Duration::from_millis(3000);
/// 選んでいるあいだ、選ぶのが止まってから切り替えるまで（送るたびに切り替えないように）
const AUDITION_DELAY: Duration = Duration::from_millis(350);
/// 用が無くなってから音源とのつながりを閉じるまで
const LINK_IDLE: Duration = Duration::from_secs(2);
/// 起動してからキットの名前を読み始めるまで（起動したときの書き戻しのあと）
const NAMES_DELAY: Duration = Duration::from_secs(5);
/// 終えるとき、前のキットに戻すのを待つ長さ
const QUIT_WAIT: Duration = Duration::from_millis(2500);
/// 書き戻しの記録に残すわけ
const REASON: &str = "kit for a song";
/// パッドの音量を書き戻しの記録に残すわけ
const PAD_REASON: &str = "pad muted for chart sounds";
/// キット全体の音量を書き戻しの記録に残すわけ
const KIT_MUTE_REASON: &str = "kit muted for hit sounds";
/// 音を消すのに失敗した（音源が見つからないなど）あと、もう一度試すまで
const MUTE_RETRY: Duration = Duration::from_secs(3);
/// フレーズの音がこれより近づいたら、受け取りを待たずに眠って時刻どおりに送る
/// （`recv_timeout` は Windows では 15 ms ほど遅れることがある）
const EXACT: Duration = Duration::from_millis(20);
/// 送ったノートが音源から返ってくる（Soft Thru が ON のとき）とみなす長さ
const ECHO_WINDOW_US: i64 = 80_000;
/// 音源がノートを受けてから鳴るまで（測定では 3.1 ms）。BGM とそろうよう、これだけ早く送る
const MODULE_DELAY: Duration = Duration::from_millis(3);
/// 曲の見せ場を流しているあいだ、送るものが無いときに待つ長さ（次の回の頭の知らせで起きる）
const DEMO_IDLE: Duration = Duration::from_millis(500);

/// 今の様子（画面のスレッドが読む）
#[derive(Debug, Clone, Default)]
pub struct State {
    /// つないでいる音源の機種（Identity で確かめたもの。つないでいなければ None）
    pub model: Option<Model>,
    /// その機種のキットの名前（キット 1〜200 の順。読めていなければ空の文字）
    pub names: Vec<String>,
    /// 名前を読んでいるところなら、読み終えた数
    pub reading: Option<u16>,
    /// 音源が今鳴らしているキット（このアプリが知っている範囲で）
    pub now: Option<u16>,
    /// 切り替えを送った時刻（鳴る音が変わるまで待つのに使う）
    pub switched_at: Option<Instant>,
    /// 切り替えを待っている・送っているところ
    pub busy: bool,
    /// このアプリが切り替えて、まだ戻していない
    pub switched: bool,
}

impl State {
    /// キット `kit` の名前（読めていなければ空）
    pub fn name(&self, kit: u16) -> &str {
        self.names
            .get(usize::from(kit).wrapping_sub(1))
            .map_or("", String::as_str)
    }

    /// 切り替えが終わり、鳴る音も変わったころ
    pub fn settled(&self) -> bool {
        !self.busy && self.switched_at.is_none_or(|t| t.elapsed() >= SETTLE)
    }

    /// 名前を全部読んだか
    fn complete(&self) -> bool {
        self.names.len() == usize::from(vseries::KIT_COUNT)
    }
}

/// キットを選んでいるあいだ、切り替えたあとに音源で鳴らすもの
pub enum Sample {
    /// 鳴らさない
    Silent,
    /// 試しのフレーズ（8 ビートとタム回し）
    Phrase,
    /// 曲の見せ場のドラム。BGM はアプリが流し、くり返しの頭の時刻を [`Kits::demo_loop`] で知らせる。
    /// `user` はこの音源の入力の割り当て（レーンごとのノート番号。[`kit_demo::pads`]）
    Demo {
        score: Arc<Score>,
        user: Arc<BTreeMap<DrumLane, Vec<u8>>>,
    },
}

enum Cmd {
    /// 曲のためにキットを切り替える（None なら前のキットに戻す）。すぐに
    Apply(Option<u16>),
    /// 選んでいるキットにする（None なら前のキットに戻す）。選ぶのが止まってから。
    /// 鳴る音が変わったころから `sample` を鳴らす
    Audition { kit: Option<u16>, sample: Sample },
    /// 曲の見せ場の BGM の、くり返しの回の頭が鳴るホスト時刻（マイクロ秒）
    Loop(i64),
    /// 曲の見せ場のドラムをやめる（キットはそのまま）
    StopDemo,
    /// 機種の名前のポートがある。音源を確かめ（ほかの機種とつないでいたら、つなぎ直す）、
    /// 読めていないキットの名前を読む
    Detect(Model),
    /// 機種の名前のポートが無くなった
    Gone,
    /// 演奏しているあいだは名前を読まない
    Quiet(bool),
    /// 譜面の音で鳴らすパッドの用意。今のキットで `all` のノート番号を鳴らす音の単位を調べ、
    /// `needed` のノート番号の単位は音量を読んで書き戻しの記録に残す（キットの切り替えのあとで行う）
    PreparePads {
        ticket: u64,
        all: Vec<u8>,
        needed: Vec<u8>,
    },
    /// パッドの音を消す（true）か元の音量に戻す
    MutePads(Vec<(Unit, bool)>),
    /// 消しているパッドを全部元の音量に戻す
    ReleasePads,
    /// キット全体の音を消す（true）か元の音量に戻す。キットの切り替えのあとで行う
    MuteKit(bool),
}

/// 曲ごとのキットを受け持つスレッドとのつながり
pub struct Kits {
    tx: Option<Sender<Cmd>>,
    state: Arc<Mutex<State>>,
    worker: Option<JoinHandle<()>>,
    /// 終えたことを知らせる
    done: Option<Receiver<()>>,
    /// 譜面の音で鳴らすパッドの用意ができた（頼みの番号と、調べたこと）
    pads: Receiver<(u64, pad_mute::Units)>,
    quiet: bool,
    /// キット全体の音を消すよう頼んでいる
    kit_muted: bool,
}

impl Kits {
    /// スレッドを始める。機種の名前の MIDI のポートがあれば、少しあとで音源を確かめてキットの名前を読む
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = channel();
        let (done_tx, done) = channel();
        let (pads_tx, pads) = channel();
        let names_at = supported_port().map(|_| Instant::now() + NAMES_DELAY);
        let shared = state.clone();
        let worker = std::thread::Builder::new()
            .name("module-kits".into())
            .spawn(move || {
                Worker::new(shared, pads_tx, names_at).run(&rx);
                let _ = done_tx.send(());
            })
            .map_err(|e| log::warn!("drum module kits thread: {e}"))
            .ok();
        Self {
            tx: worker.is_some().then_some(tx),
            state,
            worker,
            done: Some(done),
            pads,
            quiet: false,
            kit_muted: false,
        }
    }

    /// 今の様子
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// つないでいる音源の機種（つないでいなければ None。曲ごとのキットを出さない）
    pub fn model(&self) -> Option<Model> {
        self.state().model
    }

    fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    /// 曲のためにキット `kit` に切り替える（None なら前のキットに戻す）
    pub fn apply(&self, kit: Option<u16>) {
        {
            let mut st = self.state();
            // 切り替えていなければ、戻すものは無い
            if kit.is_none() && !st.switched && !st.busy {
                return;
            }
            st.busy = true;
        }
        self.send(Cmd::Apply(kit));
    }

    /// 選んだキット `kit` にして、`sample` を鳴らす（None なら前のキットで鳴らす）
    pub fn audition_with(&self, kit: Option<u16>, sample: Sample) {
        self.state().busy = true;
        self.send(Cmd::Audition { kit, sample });
    }

    /// 選び終えた。前のキットに戻し、鳴らしているものもやめる
    pub fn end_audition(&self) {
        self.state().busy = true;
        self.send(Cmd::Audition {
            kit: None,
            sample: Sample::Silent,
        });
    }

    /// 曲の見せ場の BGM の、くり返しの回の頭が鳴るホスト時刻（マイクロ秒）を知らせる
    pub fn demo_loop(&self, host_us: i64) {
        self.send(Cmd::Loop(host_us));
    }

    /// 曲の見せ場のドラムをやめる（キットはそのまま。選び終えたら [`Kits::end_audition`] で戻す）
    pub fn stop_demo(&self) {
        self.send(Cmd::StopDemo);
    }

    /// つないでいる音源を確かめ直す（簡易設定を開いたとき・MIDI の機器が変わったときに呼ぶ）。
    /// 機種の名前のポートが無ければ、すぐにつないでいないことにする。あれば、まだ確かめていないか、
    /// 機種が変わったか、名前を読み終えていなければ確かめに行く
    pub fn check(&self) {
        let port = supported_port();
        {
            let mut st = self.state();
            match port {
                None if st.model.is_none() => return,
                None => {
                    st.model = None;
                    st.names.clear();
                }
                Some(m) => {
                    if (st.model == Some(m) && st.complete()) || st.reading.is_some() {
                        return;
                    }
                }
            }
        }
        self.send(port.map_or(Cmd::Gone, Cmd::Detect));
    }

    /// 譜面の音で鳴らすパッドを用意する（[`Cmd::PreparePads`]）。用意ができたら [`Kits::ready_pads`] が
    /// `ticket` と一緒に返す
    pub fn prepare_pads(&self, ticket: u64, all: Vec<u8>, needed: Vec<u8>) {
        // 戻すものができるので、選曲に戻るときに書き戻す
        self.state().switched = true;
        self.send(Cmd::PreparePads {
            ticket,
            all,
            needed,
        });
    }

    /// パッドの音を消す（true）か元の音量に戻す
    pub fn mute_pads(&self, changes: Vec<(Unit, bool)>) {
        if !changes.is_empty() {
            self.send(Cmd::MutePads(changes));
        }
    }

    /// 用意ができたパッド（頼みの番号と、調べたこと。届いた順）
    pub fn ready_pads(&self) -> Vec<(u64, pad_mute::Units)> {
        self.pads.try_iter().collect()
    }

    /// 消しているパッドを全部元の音量に戻す
    pub fn release_pads(&self) {
        self.send(Cmd::ReleasePads);
    }

    /// キット全体の音を消す（true）か元の音量に戻す（変わったときだけ送る。画面のフレームごとに呼んでよい）
    pub fn mute_kit(&mut self, on: bool) {
        if self.kit_muted != on {
            self.kit_muted = on;
            self.send(Cmd::MuteKit(on));
        }
    }

    /// 演奏しているあいだは音源に名前を聞かない（変わったときだけ送る）
    pub fn set_quiet(&mut self, on: bool) {
        if self.quiet != on {
            self.quiet = on;
            self.send(Cmd::Quiet(on));
        }
    }
}

impl Kits {
    /// 前のキットに戻してスレッドを終える（戻せなければ次に起動したときに戻る）。2 回目からは何もしない
    pub fn finish(&mut self) {
        // 送る口を閉じると、スレッドは戻してから終わる
        self.tx = None;
        if let Some(done) = self.done.take()
            && done.recv_timeout(QUIT_WAIT).is_ok()
            && let Some(w) = self.worker.take()
        {
            let _ = w.join();
        }
    }
}

impl Drop for Kits {
    fn drop(&mut self) {
        self.finish();
    }
}

/// キットの番号と名前（「12 Rock」。名前を読めていなければ「キット 12」）
pub fn label(kit: u16, name: &str) -> String {
    if name.is_empty() {
        i18n::tf!("Kit {kit}", "キット {kit}")
    } else {
        format!("{kit} {name}")
    }
}

/// 切り替えたあとに鳴らすもの
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    Nothing,
    Phrase,
    /// 曲の見せ場（頼みの中身は Worker の demo に置く）
    Demo,
}

/// 切り替えの頼み
#[derive(Debug, Clone, Copy)]
struct Want {
    kit: Option<u16>,
    /// この時刻になったら行う
    at: Instant,
    then: Then,
}

/// 鳴らしているもの（試しのフレーズか、曲の見せ場のドラム）
#[derive(Default)]
struct Playing {
    /// これから送るもの（時刻の順）
    queue: VecDeque<(Instant, [u8; 3])>,
    /// 1 つでも送った
    sent: bool,
    /// 途中でやめたときに送るもの（受けたハイハットのペダルの位置を戻す）
    reset: Option<[u8; 3]>,
}

impl Playing {
    /// 次に送る時刻（送り終えたら None）
    fn due(&self) -> Option<Instant> {
        self.queue.front().map(|e| e.0)
    }
}

/// 曲の見せ場のドラム
struct DemoRun {
    score: Arc<Score>,
    user: Arc<BTreeMap<DrumLane, Vec<u8>>>,
    /// 今のキットで送るもの（くり返し 1 回分）と、やめたときに送るもの。キットを切り替えて読むまで None
    events: Option<(Vec<kit_phrase::Event>, [u8; 3])>,
    /// ドラムを戻してよい時刻（キットを切り替えて、鳴る音が変わったころ）
    resume: Instant,
    /// 知らせてもらったくり返しの回の頭（古い順、新しい 3 つ）
    starts: VecDeque<Instant>,
    /// 送る予定に入れた、いちばん新しい回の頭
    queued: Option<Instant>,
}

struct Worker {
    state: Arc<Mutex<State>>,
    /// 用意ができたパッドを画面のスレッドへ渡す
    pads_out: Sender<(u64, pad_mute::Units)>,
    link: Option<ModuleLink>,
    /// 最後に音源とやり取りした時刻
    used: Instant,
    want: Option<Want>,
    /// これから名前を読むキット
    names: VecDeque<u16>,
    /// 名前を読み始める時刻（起動したとき）
    names_at: Option<Instant>,
    quiet: bool,
    playing: Option<Playing>,
    /// 曲の見せ場のドラム
    demo: Option<DemoRun>,
    /// 見つからなかったことをログに書いた（続けて書かない）
    missing_logged: bool,
    /// 譜面の音で鳴らすパッドの用意の頼み（キットの切り替えのあとで行う）
    prepare: Option<(u64, Vec<u8>, Vec<u8>)>,
    /// 音量を覚えたパッド
    pads: Option<PadVolumes>,
    /// キット全体の音を消したい
    kit_want: bool,
    /// キット全体の音を消している（そのキットと元の音量）
    kit_mute: Option<KitVolume>,
    /// キット全体の音を消すのに失敗した。この時刻までは試さない
    kit_retry: Option<Instant>,
}

/// 消しているキット全体の音量
#[derive(Debug, Clone, PartialEq, Eq)]
struct KitVolume {
    kit: u16,
    /// 元の音量（DT1 で送るバイト列）
    original: Vec<u8>,
}

/// 譜面の音で鳴らすために音量を覚えたパッド
#[derive(Debug, Clone, Default, PartialEq)]
struct PadVolumes {
    kit: u16,
    /// 単位ごとの元の音量（DT1 で送るバイト列）
    original: BTreeMap<Unit, Vec<u8>>,
    /// 今消している単位
    muted: std::collections::BTreeSet<Unit>,
    /// 書いた回数（ログ用）
    writes: usize,
}

impl Worker {
    fn new(
        state: Arc<Mutex<State>>,
        pads_out: Sender<(u64, pad_mute::Units)>,
        names_at: Option<Instant>,
    ) -> Self {
        Self {
            state,
            pads_out,
            link: None,
            used: Instant::now(),
            want: None,
            names: VecDeque::new(),
            names_at,
            quiet: false,
            playing: None,
            demo: None,
            missing_logged: false,
            prepare: None,
            pads: None,
            kit_want: false,
            kit_mute: None,
            kit_retry: None,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(mut self, rx: &Receiver<Cmd>) {
        loop {
            let wait = self.wait();
            let got = if self.playing.is_none() {
                rx.recv_timeout(wait)
            } else if wait > EXACT {
                rx.recv_timeout(wait - EXACT)
            } else {
                // フレーズの次の音まで眠る（Windows でも 1 ms より細かく起きる）
                std::thread::sleep(wait);
                rx.try_recv().map_err(|e| match e {
                    TryRecvError::Empty => RecvTimeoutError::Timeout,
                    TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
                })
            };
            match got {
                Ok(cmd) => self.take(cmd),
                Err(RecvTimeoutError::Timeout) => self.step(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.stop_phrase();
        self.release_pads();
        self.kit_want = false;
        self.release_kit();
        // 終えるときは、選んでいたキットも曲のキットも前のキットに戻す
        if self.state().switched {
            self.switch(None, Then::Nothing);
        }
    }

    fn take(&mut self, cmd: Cmd) {
        let now = Instant::now();
        match cmd {
            Cmd::Apply(kit) => {
                self.stop_phrase();
                self.demo = None;
                self.release_pads();
                // キットを切り替える・戻すのは演奏の画面の外。消していたキットの音を先に戻す
                self.kit_want = false;
                self.release_kit();
                self.prepare = None;
                self.want = Some(Want {
                    kit,
                    at: now,
                    then: Then::Nothing,
                });
            }
            Cmd::Audition { kit, sample } => {
                self.stop_phrase();
                let then = match sample {
                    Sample::Silent => {
                        self.demo = None;
                        Then::Nothing
                    }
                    Sample::Phrase => {
                        self.demo = None;
                        Then::Phrase
                    }
                    Sample::Demo { score, user } => {
                        // 同じ曲なら、知らせてもらったくり返しの頭は残す（BGM は流れたまま）
                        let starts = self
                            .demo
                            .take()
                            .filter(|d| Arc::ptr_eq(&d.score, &score))
                            .map(|d| d.starts)
                            .unwrap_or_default();
                        self.demo = Some(DemoRun {
                            score,
                            user,
                            events: None,
                            resume: now,
                            starts,
                            queued: None,
                        });
                        Then::Demo
                    }
                };
                self.want = Some(Want {
                    kit,
                    at: now + AUDITION_DELAY,
                    then,
                });
            }
            Cmd::Loop(host_us) => {
                if let Some(d) = &mut self.demo {
                    d.starts.push_back(us_to_instant(host_us));
                    while d.starts.len() > 3 {
                        d.starts.pop_front();
                    }
                    self.queue_demo();
                }
            }
            Cmd::StopDemo => {
                if self.demo.is_some() {
                    self.stop_phrase();
                    self.demo = None;
                }
            }
            Cmd::Detect(port) => self.detect(port),
            Cmd::Gone => {
                self.stop_phrase();
                self.demo = None;
                // 音量は戻せない。つなぎ直したときに書き戻しの記録から戻す
                self.pads = None;
                self.kit_mute = None;
                self.link = None;
                self.names.clear();
                let mut st = self.state();
                st.model = None;
                st.names.clear();
                st.reading = None;
            }
            Cmd::Quiet(on) => {
                self.quiet = on;
                if on {
                    self.stop_phrase();
                    self.demo = None;
                }
            }
            Cmd::PreparePads {
                ticket,
                all,
                needed,
            } => {
                self.release_pads();
                self.prepare = Some((ticket, all, needed));
            }
            Cmd::MutePads(changes) => self.mute_pads(&changes),
            Cmd::ReleasePads => {
                self.prepare = None;
                self.release_pads();
            }
            Cmd::MuteKit(on) => {
                self.kit_want = on;
                // 頼みが変わったら、失敗していてもすぐに試す
                self.kit_retry = None;
            }
        }
    }

    /// キット全体の音量を、頼みに合わせる必要がある
    fn kit_due(&self) -> bool {
        self.kit_want != self.kit_mute.is_some()
    }

    /// 次に何かするまで待つ長さ
    fn wait(&self) -> Duration {
        let now = Instant::now();
        let until = |t: Instant| t.saturating_duration_since(now);
        if let Some(w) = self.want {
            return until(w.at);
        }
        let rest = self.wait_rest(now);
        match (self.kit_due(), self.kit_retry) {
            (true, None) => Duration::ZERO,
            // 失敗したあとは、ほかのことをしながら時間をおいて試す
            (true, Some(t)) => rest.min(until(t)),
            _ => rest,
        }
    }

    /// 切り替えとキット全体の音量のほかに、次に何かするまで待つ長さ
    fn wait_rest(&self, now: Instant) -> Duration {
        let until = |t: Instant| t.saturating_duration_since(now);
        if self.prepare.is_some() {
            return Duration::ZERO;
        }
        if let Some(p) = &self.playing {
            // 見せ場のドラムを送り終えても、次の回の知らせを待つ（名前は読まない）
            return p.due().map_or(DEMO_IDLE, until);
        }
        if !self.quiet {
            if !self.names.is_empty() {
                return Duration::ZERO;
            }
            if let Some(t) = self.names_at {
                return until(t);
            }
        }
        // 音量を覚えているあいだ（演奏中）は、つながりを閉じない（つなぎ直すと消すのが遅れる）
        if self.link.is_some() && !self.holds_volume() {
            return until(self.used + LINK_IDLE);
        }
        Duration::from_secs(3600)
    }

    /// 時刻が来たことを 1 つ行う
    fn step(&mut self) {
        let now = Instant::now();
        if let Some(w) = self.want.filter(|w| w.at <= now) {
            self.want = None;
            self.switch(w.kit, w.then);
            return;
        }
        if self.want.is_some() {
            return;
        }
        if self.kit_due() && self.kit_retry.is_none_or(|t| t <= now) {
            self.sync_kit();
            return;
        }
        if let Some((ticket, all, needed)) = self.prepare.take() {
            self.prepare_pads(ticket, &all, &needed);
            return;
        }
        // フレーズを鳴らしているあいだ（鳴る音が変わるのを待つあいだも）は名前を読まない
        if self.playing.is_some() {
            self.play_due(now);
            return;
        }
        if !self.quiet {
            if self.names_at.is_some_and(|t| t <= now) {
                self.names_at = None;
                self.queue_names();
                return;
            }
            if let Some(kit) = self.names.pop_front() {
                self.read_name(kit);
                return;
            }
        }
        if self.link.is_some() && !self.holds_volume() && self.used.elapsed() >= LINK_IDLE {
            self.link = None;
        }
    }

    /// 音源の音量を変えたまま覚えている（パッドかキット全体）
    fn holds_volume(&self) -> bool {
        self.pads.is_some() || self.kit_mute.is_some()
    }

    fn queue_names(&mut self) {
        self.names = (1..=vseries::KIT_COUNT).collect();
        self.state().reading = Some(0);
    }

    /// 機種 `port` の名前のポートがある。つないでいる機種が違えばつなぎ直し、名前を読めていなければ読む
    fn detect(&mut self, port: Model) {
        if self.link.as_ref().is_some_and(|l| l.model != port) {
            self.link = None;
        }
        if self.link().is_some() && !self.state().complete() {
            self.queue_names();
        }
    }

    /// 音源とのつながり（無ければ探す）。見つからなければ None。
    /// 見つけた機種が前と違えば、その機種の覚えている名前にする
    fn link(&mut self) -> Option<&mut ModuleLink> {
        if self.link.is_none() {
            let mut notes = Vec::new();
            match ModuleLink::find(&mut |s| notes.push(s)) {
                Ok(mut l) => {
                    let mut st = self.state();
                    if st.model != Some(l.model) {
                        st.names = load_names(l.model);
                        st.model = Some(l.model);
                    }
                    drop(st);
                    self.missing_logged = false;
                    self.restore_left(&mut l);
                    self.link = Some(l);
                }
                Err(e) => {
                    if !self.missing_logged {
                        log::info!("drum module kits: {e:#} {}", notes.join("; "));
                        self.missing_logged = true;
                    }
                    let mut st = self.state();
                    st.model = None;
                    st.names.clear();
                    return None;
                }
            }
        }
        self.used = Instant::now();
        self.link.as_mut()
    }

    /// つないだとき、前に書き換えたまま戻せていない値（アプリが落ちた・USB を抜いた・音源の電源を
    /// 切ったなど）があれば書き戻す。曲のあいだ（quiet）は音量だけ（曲のキットはそのまま）
    fn restore_left(&mut self, link: &mut ModuleLink) {
        let volumes = [PAD_REASON, KIT_MUTE_REASON];
        let left = if self.quiet {
            link.pending_for(&volumes)
        } else {
            link.pending()
        };
        if left == 0 {
            return;
        }
        let result = if self.quiet {
            link.restore_for(&volumes)
        } else {
            link.restore()
        };
        // 書き戻したので、前に覚えた音量はもう使わない（消すなら読み直す）
        self.pads = None;
        self.kit_mute = None;
        match result {
            Ok(r) if r.failed.is_empty() => {
                log::info!("drum module: restored {} values left changed", r.verified);
                if !self.quiet {
                    self.state().switched = false;
                }
            }
            Ok(r) => log::warn!("drum module: could not restore {}", r.failed.join("; ")),
            Err(e) => log::warn!("drum module: restoring values left changed: {e:#}"),
        }
    }

    /// キット全体の音量を頼みに合わせる（消すなら元の音量を読んで書き戻しの記録に残してから）
    fn sync_kit(&mut self) {
        let want = self.kit_want;
        let held = self.kit_mute.clone();
        let Some(link) = self.link() else {
            if want {
                self.kit_retry = Some(Instant::now() + MUTE_RETRY);
            } else {
                // 音源が見つからない。つないだときに書き戻しの記録から戻す
                self.kit_mute = None;
            }
            return;
        };
        let result = match (want, held) {
            (true, None) => mute_kit(link).map(Some),
            (false, Some(k)) => unmute_kit(link, &k).map(|()| None),
            (_, held) => Ok(held),
        };
        match result {
            Ok(k) => {
                if k.is_some() {
                    // 戻すものができたので、選曲に戻るときに書き戻しの記録も片付ける
                    self.state().switched = true;
                }
                self.kit_mute = k;
                self.kit_retry = None;
            }
            Err(e) => {
                self.lost(&e);
                if want {
                    self.kit_retry = Some(Instant::now() + MUTE_RETRY);
                }
            }
        }
    }

    /// 消しているキット全体の音を戻す（つながっていなければ、つないだときに書き戻しの記録から戻す）
    fn release_kit(&mut self) {
        let Some(k) = self.kit_mute.take() else {
            return;
        };
        if let Some(link) = self.link.as_mut()
            && let Err(e) = unmute_kit(link, &k)
        {
            self.lost(&e);
        }
    }

    /// 譜面の音で鳴らすパッドの音量を読んで覚える（[`Cmd::PreparePads`]）
    fn prepare_pads(&mut self, ticket: u64, all: &[u8], needed: &[u8]) {
        let Some(link) = self.link() else {
            log::info!(
                "drum module: no module to get pads ready for chart sounds (request {ticket})"
            );
            return;
        };
        match prepare_pads(link, all, needed) {
            Ok((pads, units)) => {
                log::info!(
                    "drum module: pads for chart sounds on kit {}: {} (request {ticket})",
                    pads.kit,
                    units
                        .ready
                        .iter()
                        .map(|u| u.label())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                self.pads = Some(pads);
                self.state().switched = true;
                if self.pads_out.send((ticket, units)).is_err() {
                    log::warn!("drum module: nobody took the pads for chart sounds");
                }
            }
            Err(e) => self.lost(&e),
        }
    }

    /// パッドの音を消す（true）か元の音量に戻す
    fn mute_pads(&mut self, changes: &[(Unit, bool)]) {
        let Some(mut pads) = self.pads.take() else {
            return;
        };
        let result = match self.link() {
            Some(link) => mute_pads(link, &mut pads, changes),
            None => Ok(()),
        };
        self.pads = Some(pads);
        if let Err(e) = result {
            self.lost(&e);
        }
    }

    /// 消しているパッドを全部戻して、覚えたパッドを忘れる（記録は選曲に戻るときに書き戻す）
    fn release_pads(&mut self) {
        let Some(pads) = &self.pads else {
            return;
        };
        let back: Vec<(Unit, bool)> = pads.muted.iter().map(|&u| (u, false)).collect();
        if !back.is_empty() && self.link.is_some() {
            self.mute_pads(&back);
        }
        if let Some(p) = self.pads.take()
            && p.writes > 0
        {
            log::info!("drum module: pad volume written {} times", p.writes);
        }
    }

    /// やり取りに失敗した。つながりを閉じ、名前を読むのもフレーズもやめる
    fn lost(&mut self, e: &anyhow::Error) {
        log::warn!("drum module kits: {e:#}");
        self.link = None;
        self.pads = None;
        self.kit_mute = None;
        self.prepare = None;
        self.names.clear();
        self.playing = None;
        self.demo = None;
        let mut st = self.state();
        st.reading = None;
        st.busy = false;
    }

    /// キット `kit` にする（None なら前のキットに戻す）。そのあと `then` を鳴らす
    fn switch(&mut self, kit: Option<u16>, then: Then) {
        let Some(link) = self.link() else {
            self.state().busy = false;
            return;
        };
        let result = match kit {
            Some(kit) => switch_to(link, kit).map(|sent| (Some(kit), sent, true)),
            None => restore(link).map(|(now, sent)| (now, sent, false)),
        };
        let pending = link.pending() > 0;
        match result {
            Ok((now, sent, switched)) => {
                let start = {
                    let mut st = self.state();
                    st.now = now;
                    if sent {
                        st.switched_at = Some(Instant::now());
                    }
                    st.switched = pending && switched;
                    // 次の頼みが来ていれば、それが終わるまで busy のまま
                    st.busy = self.want.is_some();
                    // キットを書いたなら、鳴る音が変わるのを待ってから
                    match st.switched_at {
                        Some(t) if sent => t + SETTLE,
                        _ => Instant::now(),
                    }
                };
                match (then, now) {
                    (Then::Phrase, Some(kit)) => self.prepare_phrase(kit, start),
                    (Then::Demo, Some(kit)) => self.prepare_demo(kit, start),
                    _ => {}
                }
            }
            Err(e) => self.lost(&e),
        }
    }

    /// キット `kit` のノート番号を読み、試しのフレーズを `start` から鳴らす用意をする
    fn prepare_phrase(&mut self, kit: u16, start: Instant) {
        let Some(link) = self.link() else {
            return;
        };
        match link.read(vseries::kit_midi(kit)) {
            Ok(midi) => {
                let events = kit_phrase::events(&midi);
                self.playing = Some(Playing {
                    queue: events.iter().map(|e| (start + e.at, e.bytes)).collect(),
                    sent: false,
                    reset: kit_phrase::stop(&events),
                });
            }
            Err(e) => self.lost(&e),
        }
    }

    /// キット `kit` のノート番号を読み、曲の見せ場のドラムを `start` から（次の小節の頭から）送る用意をする
    fn prepare_demo(&mut self, kit: u16, start: Instant) {
        if self.demo.is_none() {
            return;
        }
        let Some(link) = self.link() else {
            return;
        };
        match link.read(vseries::kit_midi(kit)) {
            Ok(midi) => {
                let Some(d) = &mut self.demo else {
                    return;
                };
                let pads = kit_demo::pads(&midi, &d.user);
                d.events = Some((kit_demo::events(&d.score, &pads), kit_demo::reset(&pads)));
                d.resume = start;
                d.queued = None;
                self.queue_demo();
            }
            Err(e) => self.lost(&e),
        }
    }

    /// 曲の見せ場の、知らせてもらったくり返しの回のうち、まだ予定に入れていない回のドラムを入れる。
    /// 戻してよい時刻より前の回は、そのあとの小節の頭から
    fn queue_demo(&mut self) {
        let Some(d) = &mut self.demo else {
            return;
        };
        let Some((events, reset)) = &d.events else {
            return;
        };
        let p = self.playing.get_or_insert_with(Playing::default);
        p.reset = Some(*reset);
        for &s in &d.starts {
            if d.queued.is_some_and(|q| s <= q) {
                continue;
            }
            d.queued = Some(s);
            let from = if s >= d.resume {
                Duration::ZERO
            } else {
                let late = d.resume - s;
                let bar = d
                    .score
                    .bars_ms
                    .iter()
                    .map(|&ms| Duration::from_secs_f64(ms.max(0.0) / 1000.0))
                    .find(|&b| b >= late);
                match bar {
                    Some(b) => b,
                    // この回はもう戻せる小節が無い
                    None => continue,
                }
            };
            for e in kit_demo::events_from(events, from) {
                let at = (s + e.at).checked_sub(MODULE_DELAY).unwrap_or(s + e.at);
                p.queue.push_back((at, e.bytes));
            }
        }
    }

    /// フレーズの、時刻が来た音を送る
    fn play_due(&mut self, now: Instant) {
        let Some(mut p) = self.playing.take() else {
            return;
        };
        if p.due().is_none_or(|t| t > now) {
            self.playing = Some(p);
            return;
        }
        let Some(link) = self.link() else {
            return;
        };
        let mut failed = None;
        while let Some(&(t, bytes)) = p.queue.front()
            && t <= now
        {
            if let Err(err) = link.send(&bytes) {
                failed = Some(err);
                break;
            }
            p.sent = true;
            if let Some((ch, note)) = kit_phrase::note_on(&bytes) {
                remember_sent(ch, note, host_us());
            }
            p.queue.pop_front();
        }
        if let Some(e) = failed {
            self.lost(&e);
        } else if p.due().is_some() || self.demo.is_some() {
            // 見せ場は次の回の知らせを待つ
            self.playing = Some(p);
        }
    }

    /// 鳴らしているもの（フレーズか見せ場のドラム）をやめる（途中なら、受けたハイハットのペダルの位置を戻す）
    fn stop_phrase(&mut self) {
        if let Some(d) = &mut self.demo {
            // 見せ場は、キットを読み直すまで送らない
            d.events = None;
            d.queued = None;
        }
        let Some(p) = self.playing.take() else {
            return;
        };
        if !p.sent || (p.due().is_none() && self.demo.is_none()) {
            return;
        }
        if let (Some(bytes), Some(link)) = (p.reset, self.link.as_mut())
            && let Err(e) = link.send(&bytes)
        {
            self.lost(&e);
        }
    }

    fn read_name(&mut self, kit: u16) {
        let Some(link) = self.link() else {
            self.names.clear();
            self.state().reading = None;
            return;
        };
        let model = link.model;
        match link.read(vseries::kit_common(kit)) {
            Ok(data) => {
                let name = vseries::kit_name(&data).unwrap_or_default();
                let done = self.names.is_empty();
                let mut st = self.state();
                let i = usize::from(kit - 1);
                if st.names.len() < usize::from(vseries::KIT_COUNT) {
                    st.names
                        .resize(usize::from(vseries::KIT_COUNT), String::new());
                }
                st.names[i] = name;
                st.reading = (!done).then_some(kit);
                if done {
                    let names = st.names.clone();
                    drop(st);
                    if let Err(e) = save_names(model, &names) {
                        log::warn!("{} kit names: {e:#}", model.name);
                    }
                    log::info!("{}: read {} kit names", model.name, names.len());
                }
            }
            Err(e) => self.lost(&e),
        }
    }
}

/// キットを切り替えるのに使う、音源とのやり取り（テストでは作りものの音源にする）
trait Link {
    fn read(&mut self, block: vseries::Block) -> Result<Vec<u8>>;
    fn remember(
        &mut self,
        block: vseries::Block,
        data: &[u8],
        offset: u32,
        len: usize,
        reason: &str,
    ) -> Result<()>;
    fn write(&mut self, addr: drum_module::roland::Address, data: &[u8]) -> Result<()>;
    fn pending(&self) -> usize;
    fn restore(&mut self) -> Result<Restored>;
}

impl Link for ModuleLink {
    fn read(&mut self, block: vseries::Block) -> Result<Vec<u8>> {
        ModuleLink::read(self, block)
    }
    fn remember(
        &mut self,
        block: vseries::Block,
        data: &[u8],
        offset: u32,
        len: usize,
        reason: &str,
    ) -> Result<()> {
        ModuleLink::remember(self, block, data, offset, len, reason)
    }
    fn write(&mut self, addr: drum_module::roland::Address, data: &[u8]) -> Result<()> {
        ModuleLink::write(self, addr, data)
    }
    fn pending(&self) -> usize {
        ModuleLink::pending(self)
    }
    fn restore(&mut self) -> Result<Restored> {
        ModuleLink::restore(self)
    }
}

/// キットを `kit` にする。前の値を書き戻しの記録に残してから書く。書いたら true（もうそのキットなら false）
fn switch_to(link: &mut impl Link, kit: u16) -> Result<bool> {
    let kit = kit.clamp(1, vseries::KIT_COUNT);
    let block = vseries::current();
    let data = link.read(block)?;
    let now = vseries::KIT_NUM
        .read(&data)
        .ok_or_else(|| anyhow!("no kit number in {:?}", data))?;
    if now + 1 == i32::from(kit) {
        return Ok(false);
    }
    link.remember(
        block,
        &data,
        vseries::KIT_NUM.offset,
        vseries::KIT_NUM.len,
        REASON,
    )?;
    let value = vseries::KIT_NUM.encode(i32::from(kit) - 1);
    link.write(block.at(vseries::KIT_NUM.offset), &value)?;
    log::info!("drum module: kit {} -> {kit}", now + 1);
    Ok(true)
}

/// 今のキットで `all` のノート番号を鳴らす音の単位を調べ、`needed` のノート番号の単位は音量を読んで
/// 書き戻しの記録に残す
fn prepare_pads(
    link: &mut impl Link,
    all: &[u8],
    needed: &[u8],
) -> Result<(PadVolumes, pad_mute::Units)> {
    let current = link.read(vseries::current())?;
    let kit = vseries::KIT_NUM
        .read(&current)
        .and_then(|n| u16::try_from(n + 1).ok())
        .ok_or_else(|| anyhow!("no kit number in {current:?}"))?;
    let midi = link.read(vseries::kit_midi(kit))?;
    let pairs = vseries::unit_notes(&midi);
    let units_of = |note: u8| -> Vec<Unit> {
        let mut us: Vec<Unit> = pairs
            .iter()
            .filter(|&&(_, n)| n == note)
            .map(|&(u, _)| u)
            .collect();
        us.dedup();
        us
    };
    let by_note: Vec<(u8, Vec<Unit>)> = all
        .iter()
        .map(|&n| (n, units_of(n)))
        .filter(|(_, us)| !us.is_empty())
        .collect();
    let mut ready: Vec<Unit> = needed.iter().flat_map(|&n| units_of(n)).collect();
    ready.sort();
    ready.dedup();
    let mut pads = PadVolumes {
        kit,
        ..PadVolumes::default()
    };
    let field = vseries::UNIT_VOLUME;
    for &u in &ready {
        let block = vseries::unit_common(kit, u);
        let data = link.read(block)?;
        let raw = field
            .raw(&data)
            .ok_or_else(|| anyhow!("no volume in {}", u.label()))?
            .to_vec();
        link.remember(block, &data, field.offset, field.len, PAD_REASON)?;
        pads.original.insert(u, raw);
    }
    Ok((pads, pad_mute::Units { by_note, ready }))
}

/// パッドの音を消す（true）か元の音量に戻す。覚えていない単位と、もうその状態の単位は書かない
fn mute_pads(link: &mut impl Link, pads: &mut PadVolumes, changes: &[(Unit, bool)]) -> Result<()> {
    let field = vseries::UNIT_VOLUME;
    for &(u, mute) in changes {
        let Some(original) = pads.original.get(&u) else {
            continue;
        };
        if pads.muted.contains(&u) == mute {
            continue;
        }
        let value = if mute {
            field.encode(vseries::VOLUME_OFF)
        } else {
            original.clone()
        };
        link.write(vseries::unit_common(pads.kit, u).at(field.offset), &value)?;
        pads.writes += 1;
        if mute {
            pads.muted.insert(u);
        } else {
            pads.muted.remove(&u);
        }
    }
    Ok(())
}

/// 今のキット全体の音を消す。元の音量を読んで書き戻しの記録に残してから -INF にする
fn mute_kit(link: &mut impl Link) -> Result<KitVolume> {
    let current = link.read(vseries::current())?;
    let kit = vseries::KIT_NUM
        .read(&current)
        .and_then(|n| u16::try_from(n + 1).ok())
        .ok_or_else(|| anyhow!("no kit number in {current:?}"))?;
    let block = vseries::kit_common(kit);
    let mut data = link.read(block)?;
    let field = vseries::KIT_VOLUME;
    let at = field.offset as usize..field.offset as usize + field.len;
    let value = field
        .read(&data)
        .ok_or_else(|| anyhow!("no kit volume in kit {kit}"))?;
    if value == vseries::VOLUME_OFF {
        // キット全体が -INF なのは、前に消したまま戻せなかったもの（記録が無くなった）とみなし、0 dB に戻す
        log::warn!("drum module: kit {kit} volume was -INF; it goes back to +0.0 dB");
        data[at.clone()].copy_from_slice(&field.encode(0));
    }
    let original = data[at].to_vec();
    link.remember(block, &data, field.offset, field.len, KIT_MUTE_REASON)?;
    link.write(block.at(field.offset), &field.encode(vseries::VOLUME_OFF))?;
    log::info!(
        "drum module: kit {kit} muted for hit sounds (was {})",
        vseries::volume_label(field.read(&original).unwrap_or(0))
    );
    Ok(KitVolume { kit, original })
}

/// 消したキット全体の音を元の音量に戻す
fn unmute_kit(link: &mut impl Link, k: &KitVolume) -> Result<()> {
    let field = vseries::KIT_VOLUME;
    link.write(vseries::kit_common(k.kit).at(field.offset), &k.original)?;
    log::info!("drum module: kit {} volume turned back", k.kit);
    Ok(())
}

/// 書き戻しの記録から前のキットに戻し、今のキットを読み直す。書き戻したら true も返す
fn restore(link: &mut impl Link) -> Result<(Option<u16>, bool)> {
    let mut wrote = false;
    if link.pending() > 0 {
        let r = link.restore()?;
        if !r.failed.is_empty() {
            log::warn!("drum module: could not restore {}", r.failed.join("; "));
        }
        wrote = r.written > 0;
    }
    let data = link.read(vseries::current())?;
    let now = vseries::KIT_NUM
        .read(&data)
        .and_then(|n| u16::try_from(n + 1).ok());
    Ok((now, wrote))
}

/// 最近音源に送ったノート（チャンネル、ノート番号、送ったホスト時刻）
static SENT: Mutex<VecDeque<(u8, u8, i64)>> = Mutex::new(VecDeque::new());

fn sent_notes() -> MutexGuard<'static, VecDeque<(u8, u8, i64)>> {
    SENT.lock().unwrap_or_else(|e| e.into_inner())
}

fn remember_sent(channel: u8, note: u8, at_us: i64) {
    let mut sent = sent_notes();
    sent.retain(|&(_, _, t)| at_us - t <= ECHO_WINDOW_US);
    sent.push_back((channel, note, at_us));
}

/// 届いた MIDI が、試しのフレーズで送ったノートが音源から返ってきたものか
/// （音源の Soft Thru が ON のとき。叩いたものとして画面に渡さない）
pub fn is_echo(bytes: &[u8], arrival_us: i64) -> bool {
    let &[status, note, velocity] = bytes else {
        return false;
    };
    if status & 0xF0 != 0x90 || velocity == 0 {
        return false;
    }
    let mut sent = sent_notes();
    if sent.is_empty() {
        return false;
    }
    sent.retain(|&(_, _, t)| arrival_us - t <= ECHO_WINDOW_US);
    let found = sent
        .iter()
        .position(|&(c, n, t)| c == status & 0x0F && n == note && arrival_us >= t);
    if let Some(i) = found {
        sent.remove(i);
    }
    found.is_some()
}

/// 機種の名前の MIDI 出力ポートがあれば、その機種（無ければ、音源を探さない。ほかの機器に聞かないように）
fn supported_port() -> Option<Model> {
    let out = MidiOutput::new("DTXManiaST").ok()?;
    out.ports()
        .iter()
        .filter_map(|p| out.port_name(p).ok())
        .find_map(|n| port_model(&midi::display_name(&n)))
}

/// 覚えておくキットの名前のファイル（機種ごと。V51 なら `v51_kits.toml`）
fn names_path(model: Model) -> Option<PathBuf> {
    Some(Config::dir()?.join(names_file(model)))
}

fn names_file(model: Model) -> String {
    format!("{}_kits.toml", model.name.to_ascii_lowercase())
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct NamesFile {
    #[serde(default)]
    names: Vec<String>,
}

fn load_names(model: Model) -> Vec<String> {
    let Some(path) = names_path(model) else {
        return Vec::new();
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    match toml::from_str::<NamesFile>(&text) {
        Ok(f) => f.names,
        Err(e) => {
            log::warn!("{}: {e}", path.display());
            Vec::new()
        }
    }
}

fn save_names(model: Model, names: &[String]) -> Result<()> {
    let path = names_path(model).ok_or_else(|| anyhow!("no settings folder"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let body = toml::to_string(&NamesFile {
        names: names.to_vec(),
    })?;
    let m = model.name;
    let text = format!(
        "# DTXManiaST が {m} から読んだキットの名前です（キット 1 から順に）。\n\
         # Kit names read from the {m} (from kit 1).\n\n{body}"
    );
    fs::write(&path, text).with_context(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_looked_up_by_kit_number() {
        let st = State {
            names: vec!["Studio A".into(), "Rock".into()],
            ..State::default()
        };
        assert_eq!(st.name(1), "Studio A");
        assert_eq!(st.name(2), "Rock");
        assert_eq!(st.name(3), "");
        assert_eq!(st.name(0), "");
        assert!(!st.complete());
    }

    #[test]
    fn settles_after_the_kit_has_had_time_to_change() {
        let mut st = State::default();
        assert!(st.settled());
        st.switched_at = Some(Instant::now());
        assert!(!st.settled());
        st.switched_at = Some(Instant::now() - SETTLE);
        assert!(st.settled());
        st.busy = true;
        assert!(!st.settled());
    }

    /// 作りものの音源（Current の 4 バイトと、書き戻しの記録だけ）
    struct Fake {
        current: Vec<u8>,
        /// 書き戻しの記録（番地の頭と元の値）
        kept: Option<Vec<u8>>,
        writes: Vec<Vec<u8>>,
    }

    impl Fake {
        fn at_kit(kit: u16) -> Self {
            Self {
                current: vseries::KIT_NUM.encode(i32::from(kit) - 1),
                kept: None,
                writes: Vec::new(),
            }
        }
        fn kit(&self) -> i32 {
            vseries::KIT_NUM.read(&self.current).unwrap() + 1
        }
    }

    impl Link for Fake {
        fn read(&mut self, block: vseries::Block) -> Result<Vec<u8>> {
            assert_eq!(block, vseries::current());
            Ok(self.current.clone())
        }
        fn remember(
            &mut self,
            block: vseries::Block,
            data: &[u8],
            offset: u32,
            len: usize,
            _reason: &str,
        ) -> Result<()> {
            assert_eq!(block, vseries::current());
            if self.kept.is_none() {
                self.kept = Some(data[offset as usize..offset as usize + len].to_vec());
            }
            Ok(())
        }
        fn write(&mut self, addr: drum_module::roland::Address, data: &[u8]) -> Result<()> {
            assert_eq!(addr, vseries::current().addr);
            anyhow::ensure!(self.kept.is_some(), "not kept");
            self.current = data.to_vec();
            self.writes.push(data.to_vec());
            Ok(())
        }
        fn pending(&self) -> usize {
            usize::from(self.kept.is_some())
        }
        fn restore(&mut self) -> Result<Restored> {
            if let Some(k) = self.kept.take() {
                self.current = k;
            }
            Ok(Restored {
                written: 1,
                verified: 1,
                failed: Vec::new(),
            })
        }
    }

    #[test]
    fn switching_keeps_the_first_kit_and_restores_it() {
        let mut v = Fake::at_kit(1);
        assert!(switch_to(&mut v, 12).unwrap());
        assert_eq!(v.kit(), 12);
        // KitNum 11 は 4 ビットずつ 00 00 00 0B
        assert_eq!(v.writes[0], vec![0, 0, 0, 0x0B]);
        // 続けてほかのキットにしても、戻す先は最初のキット
        assert!(switch_to(&mut v, 200).unwrap());
        assert_eq!(v.kit(), 200);
        assert_eq!(v.writes[1], vec![0, 0, 0x0C, 0x07]);
        assert_eq!(restore(&mut v).unwrap(), (Some(1), true));
        assert_eq!(v.kit(), 1);
        assert_eq!(v.pending(), 0);
    }

    #[test]
    fn the_same_kit_is_not_written() {
        let mut v = Fake::at_kit(5);
        assert!(!switch_to(&mut v, 5).unwrap());
        assert!(v.writes.is_empty());
        assert_eq!(v.pending(), 0);
        // 戻すものが無くても今のキットは読む
        assert_eq!(restore(&mut v).unwrap(), (Some(5), false));
    }

    /// 作りものの音源の中身（番地ごとの値と、書き戻しの記録に残した範囲）
    #[derive(Default)]
    struct Memory {
        bytes: BTreeMap<u32, u8>,
        kept: Vec<(u32, usize)>,
        /// 書き戻しの記録に残した元の値
        originals: Vec<Vec<u8>>,
        writes: Vec<(drum_module::roland::Address, Vec<u8>)>,
    }

    impl Memory {
        fn put(&mut self, addr: drum_module::roland::Address, data: &[u8]) {
            for (i, &b) in data.iter().enumerate() {
                self.bytes.insert(addr.to_index() + i as u32, b);
            }
        }
        fn get(&self, addr: drum_module::roland::Address, len: usize) -> Vec<u8> {
            (0..len as u32)
                .map(|i| *self.bytes.get(&(addr.to_index() + i)).unwrap_or(&0))
                .collect()
        }
    }

    impl Link for Memory {
        fn read(&mut self, block: vseries::Block) -> Result<Vec<u8>> {
            Ok(self.get(block.addr, block.size as usize))
        }
        fn remember(
            &mut self,
            block: vseries::Block,
            data: &[u8],
            offset: u32,
            len: usize,
            _reason: &str,
        ) -> Result<()> {
            self.kept.push((block.at(offset).to_index(), len));
            self.originals
                .push(data[offset as usize..offset as usize + len].to_vec());
            Ok(())
        }
        fn write(&mut self, addr: drum_module::roland::Address, data: &[u8]) -> Result<()> {
            let at = addr.to_index();
            anyhow::ensure!(
                self.kept
                    .iter()
                    .any(|&(k, l)| k <= at && at + data.len() as u32 <= k + l as u32),
                "not kept"
            );
            self.put(addr, data);
            self.writes.push((addr, data.to_vec()));
            Ok(())
        }
        fn pending(&self) -> usize {
            self.kept.len()
        }
        fn restore(&mut self) -> Result<Restored> {
            Ok(Restored::default())
        }
    }

    #[test]
    fn pads_are_muted_and_turned_back_to_their_own_volume() {
        let mut m = Memory::default();
        // キット 7。AUX1 HEAD はノート 52、RIDE HEAD は 51
        m.put(vseries::current().addr, &vseries::KIT_NUM.encode(6));
        let midi = vseries::kit_midi(7);
        for u in Unit::ALL {
            m.put(
                midi.at(u.note_field().offset),
                &u.note_field().encode(vseries::NOTE_OFF),
            );
        }
        m.put(
            midi.at(Unit::Aux1Head.note_field().offset),
            &Unit::Aux1Head.note_field().encode(52),
        );
        m.put(
            midi.at(Unit::RideHead.note_field().offset),
            &Unit::RideHead.note_field().encode(51),
        );
        let vol = vseries::UNIT_VOLUME;
        let aux = vseries::unit_common(7, Unit::Aux1Head);
        let aux_vol = aux.at(vol.offset);
        m.put(aux_vol, &vol.encode(-35));
        let volume = |m: &Memory| vol.read(&m.get(aux.addr, aux.size as usize));
        let (mut pads, units) = prepare_pads(&mut m, &[51, 52, 60], &[52]).unwrap();
        assert_eq!(pads.kit, 7);
        assert_eq!(
            units.by_note,
            vec![(51, vec![Unit::RideHead]), (52, vec![Unit::Aux1Head])]
        );
        assert_eq!(units.ready, vec![Unit::Aux1Head]);
        assert_eq!(m.kept, vec![(aux_vol.to_index(), 4)]);
        // 消す・同じ状態は書かない・覚えていない単位は書かない・元の音量に戻す
        mute_pads(&mut m, &mut pads, &[(Unit::Aux1Head, true)]).unwrap();
        assert_eq!(volume(&m), Some(vseries::VOLUME_OFF));
        mute_pads(
            &mut m,
            &mut pads,
            &[(Unit::Aux1Head, true), (Unit::RideHead, true)],
        )
        .unwrap();
        assert_eq!(m.writes.len(), 1);
        mute_pads(&mut m, &mut pads, &[(Unit::Aux1Head, false)]).unwrap();
        assert_eq!(volume(&m), Some(-35));
        assert_eq!(m.writes.len(), 2);
        assert_eq!(pads.writes, 2);
        assert!(pads.muted.is_empty());
    }

    #[test]
    fn the_whole_kit_is_muted_and_turned_back() {
        let field = vseries::KIT_VOLUME;
        let common = vseries::kit_common(12);
        let at = common.at(field.offset);
        let volume = |m: &Memory| field.read(&m.get(common.addr, common.size as usize));
        let mut m = Memory::default();
        m.put(vseries::current().addr, &vseries::KIT_NUM.encode(11));
        m.put(at, &field.encode(-20));
        // 今のキット（12）の音量を覚えてから -INF に
        let k = mute_kit(&mut m).unwrap();
        assert_eq!(k.kit, 12);
        assert_eq!(m.kept, vec![(at.to_index(), 4)]);
        assert_eq!(m.originals, vec![field.encode(-20)]);
        assert_eq!(volume(&m), Some(vseries::VOLUME_OFF));
        unmute_kit(&mut m, &k).unwrap();
        assert_eq!(volume(&m), Some(-20));
        assert_eq!(m.writes.len(), 2);

        // 前に消したまま戻せなかった（-INF のまま）なら、0 dB を元の値にする
        let mut m = Memory::default();
        m.put(vseries::current().addr, &vseries::KIT_NUM.encode(11));
        m.put(at, &field.encode(vseries::VOLUME_OFF));
        let k = mute_kit(&mut m).unwrap();
        assert_eq!(m.originals, vec![field.encode(0)]);
        unmute_kit(&mut m, &k).unwrap();
        assert_eq!(volume(&m), Some(0));
    }

    #[test]
    fn notes_sent_and_soon_returned_are_echoes() {
        // ほかのテストと取り合わないように、ここでしか使わないノート番号にする
        let t = 1_000_000_000;
        remember_sent(9, 120, t);
        remember_sent(9, 121, t);
        // 返ってきたら 1 回だけ消す
        assert!(is_echo(&[0x99, 120, 100], t + 3_000));
        assert!(!is_echo(&[0x99, 120, 100], t + 4_000));
        // チャンネルが違う、ノートオフ、遅すぎるものは返りではない
        assert!(!is_echo(&[0x98, 121, 100], t + 3_000));
        assert!(!is_echo(&[0x99, 121, 0], t + 3_000));
        assert!(!is_echo(&[0x99, 121, 100], t + ECHO_WINDOW_US + 1));
        assert!(!is_echo(&[0xB9, 4, 127], t));
    }

    #[test]
    fn the_demo_drums_come_back_at_the_next_bar() {
        let (pads_tx, _pads) = channel();
        let mut w = Worker::new(Arc::new(Mutex::new(State::default())), pads_tx, None);
        let ms = Duration::from_millis;
        // 2 小節（4 秒）のくり返し。拍ごとに 1 打
        let events: Vec<kit_phrase::Event> = (0..4)
            .map(|i| kit_phrase::Event {
                at: ms(i * 1000),
                bytes: [0x99, 36 + i as u8, 100],
            })
            .collect();
        let score = Arc::new(Score {
            len_ms: 4000.0,
            hits: Vec::new(),
            bars_ms: vec![0.0, 2000.0],
        });
        let t0 = Instant::now();
        w.demo = Some(DemoRun {
            score,
            user: Arc::new(BTreeMap::new()),
            events: Some((events, [0xB9, 121, 0])),
            // キットを替えて、鳴る音が変わるのは 1 回目の 0.5 秒目
            resume: t0 + ms(500),
            starts: VecDeque::from([t0, t0 + ms(4000)]),
            queued: None,
        });
        w.queue_demo();
        // 1 回目は次の小節の頭（2 秒目）から、2 回目は頭から。音源の遅れの分だけ早く送る
        let at = |w: &Worker| -> Vec<Duration> {
            w.playing
                .as_ref()
                .unwrap()
                .queue
                .iter()
                .map(|(t, _)| *t - t0)
                .collect()
        };
        let want: Vec<Duration> = [2000, 3000, 4000, 5000, 6000, 7000]
            .iter()
            .map(|&t| ms(t) - MODULE_DELAY)
            .collect();
        assert_eq!(at(&w), want);
        // 同じ回は二度入れない。次の回の知らせで足す
        w.queue_demo();
        assert_eq!(at(&w).len(), 6);
        w.demo.as_mut().unwrap().starts.push_back(t0 + ms(8000));
        w.queue_demo();
        assert_eq!(at(&w).len(), 10);
        assert_eq!(w.playing.as_ref().unwrap().reset, Some([0xB9, 121, 0]));
    }

    #[test]
    fn names_are_kept_per_model() {
        assert_eq!(names_file(vseries::V51), "v51_kits.toml");
        assert_eq!(names_file(vseries::V71), "v71_kits.toml");
    }

    #[test]
    fn the_names_file_round_trips() {
        let f = NamesFile {
            names: vec!["Studio A".into(), String::new(), "Kit \"3\"".into()],
        };
        let text = toml::to_string(&f).unwrap();
        let back: NamesFile = toml::from_str(&text).unwrap();
        assert_eq!(back.names, f.names);
    }
}
