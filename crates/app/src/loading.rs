//! 曲を読み込むあいだの画面（上流 `CStageSongLoading`）。
//! スキンの 6_ の画像で、ジャケット、曲名、アーティスト、パートと難易度のパネル、レベルを出す。
//! 配置は NX v2.0（BocuD 版 20260121）に合わせる：ジャケットは回さずに左に、曲名とアーティストはその右に。
//! 上流と同じく、読み込みが終わっても「Now loading」の音が鳴り終わるまでは出しておく。
//!
//! 曲は別のスレッドで読む。画面のスレッドで読むと、読み終わるまで描画もキーも止まる
//! （Windows では、読み込み中に Esc で戻ると画面が読み込みのまま固まることがあった）。

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use egui::Color32;
use i18n::t;
use library::ChartHead;
use winit::keyboard::KeyCode;

use crate::game::Play;
use crate::gfx::{Canvas, Gfx, Glyphs, Opt, Press, fit_scale, src};
use crate::kind_board::{self, BoardInput, BoardResult, BoardStart, KindBoard};
use crate::kind_look::KindLook;
use crate::settings_ui::Pad;
use crate::sound_kinds::{self, KindCount, KindPlace, KindPlaces};
use crate::text::Style;
use dtx::{ExtraLanes, SoundKind};

/// ジャケットの中心（v2：画面の中心から左へ 348、上へ 84）
const JACKET_CX: f32 = 640.0 - 348.0;
const JACKET_CY: f32 = 360.0 - 84.0;
/// 曲名とアーティストの左（v2。1.4 は 190）
const TEXT_X: f32 = 500.0;
/// 特殊な音の今の扱いを 1 行で出すときに、読み込みの画面を出しておく一番短い時間（読んで HH 2 回で選び直せるように）
const KIND_LINE_WAIT: Duration = Duration::from_millis(3000);

/// 特殊な音（スプラッシュ・クラップなど）の扱い。曲を読むのとは別に譜面を数え、あれば選ぶ板か 1 行を出す
enum Kinds {
    /// 数えない（練習）
    Off,
    /// 譜面を数えている（譜面が決めた追加レーンも読む）。`ask` は数え終えて特殊な音があれば板を出すか
    Counting {
        job: Job<(Vec<KindCount>, Option<ExtraLanes>)>,
        ask: bool,
    },
    /// 選ぶ板を出している
    Asking(KindBoard),
    /// 板を出さずに、今の扱いを曲名の下に 1 行で出す（種類が無ければ何も出さない）
    Shown(Vec<KindCount>),
}

/// 特殊な音について読み込みの画面ですること
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindAsk {
    /// 特殊な音があれば、曲を始める前に聞く（全体の設定が聞き、この曲を「次から聞かずに」にしていないとき。
    /// もう一度では聞かない）
    pub ask: bool,
    /// この曲を次から聞かずに始めるか（板の行に出す）。全体の設定で聞かないなら None で、行を出さない
    pub dont_ask: Option<bool>,
    /// 全部の曲の設定の、種類ごとの扱い
    pub global: KindPlaces,
    /// この曲だけの扱い（決めていなければ空）
    pub song: Vec<(SoundKind, KindPlace)>,
    /// 譜面が決めた追加レーンを使う
    pub use_chart: bool,
    /// 特殊な音の音符の見た目（選ぶ欄に音符の絵を出す）
    pub look: KindLook,
    /// 使う追加レーンの数（設定の「追加レーン」）
    pub lanes: usize,
}

/// 読み込みの画面
pub struct Loading {
    head: ChartHead,
    preimage: Option<PathBuf>,
    /// 難易度の名前の絵の段（6_Difficulty.png）
    difficulty: usize,
    started: Instant,
    /// 「Now loading」の音の長さ
    wait: Duration,
    /// 別のスレッドで読んでいる曲（結果を受け取ったら None）
    job: Option<Job<Play>>,
    /// 読み終えた曲
    pub play: Option<Box<Play>>,
    /// この曲のために切り替えている音源のキット（機種の名前と、キットの番号と名前）
    pub kit: Option<(String, String)>,
    /// 譜面
    path: PathBuf,
    /// 特殊な音の板と 1 行
    kinds: Kinds,
    /// 特殊な音について読み込みの画面ですること（数え終えたら、この曲の扱いを決めるのに使う）
    ask: Option<KindAsk>,
    /// この曲で使う特殊な音の扱い（1 行に出す。板で選んだら変わる）
    places: KindPlaces,
    /// この曲の記録が無いときの扱い（全部の曲の設定と譜面の追加レーン）。板で選んだ扱いのうち、これと違うものだけを曲に覚える
    base: KindPlaces,
    /// 板の「この曲は次から聞かずに」（板で選んだら変わる。全体の設定で聞かないなら None）
    dont_ask: Option<bool>,
    /// 譜面が追加レーンを決めている
    chart_lanes: bool,
    /// 板で選んだ扱い（演奏はこれで始める。選んでいなければ None）
    pub chosen: Option<Vec<(SoundKind, KindPlace)>>,
    /// 特殊な音の音符の見た目（板に音符の絵を出す）
    look: KindLook,
}

impl Loading {
    /// 曲名・難易度の名前の絵の段・レベル
    pub fn song(&self) -> (&str, usize, Option<f64>) {
        (&self.head.title, self.difficulty, self.head.level)
    }

    /// `path` は譜面、`difficulty` は難易度の名前の絵の段。`job` は曲を読んでいるスレッド。
    /// `kinds` があれば、特殊な音を数えて板か 1 行を出す（練習では渡さない）
    pub fn new(
        path: &Path,
        difficulty: usize,
        wait: Duration,
        job: Job<Play>,
        kinds: Option<KindAsk>,
    ) -> Self {
        let head = library::scan::read_head(path).unwrap_or_default();
        let preimage = path
            .parent()
            .zip(Some(head.preimage.trim()))
            .filter(|(_, name)| !name.is_empty())
            .and_then(|(dir, name)| library::scan::resolve(dir, name));
        let (state, look) = match &kinds {
            Some(k) => {
                let path = path.to_owned();
                let job = Job::spawn("sound kind counter", move || sound_kinds::count_song(&path));
                (Kinds::Counting { job, ask: k.ask }, k.look)
            }
            None => (Kinds::Off, KindLook::Off),
        };
        let places = kinds.as_ref().map(|k| k.global).unwrap_or_default();
        let dont_ask = kinds.as_ref().and_then(|k| k.dont_ask);
        Self {
            head,
            preimage,
            difficulty,
            started: Instant::now(),
            wait,
            job: Some(job),
            play: None,
            kit: None,
            path: path.to_owned(),
            kinds: state,
            ask: kinds,
            places,
            base: places,
            dont_ask,
            chart_lanes: false,
            chosen: None,
            look,
        }
    }

    /// 譜面
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// この曲の記録が無いときの扱い（全部の曲の設定と譜面の追加レーン）
    pub fn base_places(&self) -> KindPlaces {
        self.base
    }

    /// 特殊な音を数え終えていれば、この曲の扱いを決めて、板か 1 行にする
    pub fn pump_kinds(&mut self) {
        let Kinds::Counting { job, ask } = &self.kinds else {
            return;
        };
        let ask = *ask;
        let Some(r) = job.poll() else {
            return;
        };
        let (counts, chart) = match r {
            Ok(c) => c,
            Err(e) => {
                // 読めなければ曲の読み込みのほうが知らせる
                log::warn!("cannot count special sounds: {e:#}");
                (Vec::new(), None)
            }
        };
        if let Some(k) = &self.ask {
            self.places = sound_kinds::song_places(k.global, &k.song, chart, k.use_chart, k.lanes);
            self.base = sound_kinds::song_places(k.global, &[], chart, k.use_chart, k.lanes);
            // 追加レーンを使わなければ、譜面の追加レーンも使わない
            self.chart_lanes = k.use_chart && k.lanes > 0 && chart.is_some_and(|c| !c.is_empty());
        }
        self.kinds = if ask && !counts.is_empty() {
            Kinds::Asking(KindBoard::new(counts, self.board_start(), self.look))
        } else {
            Kinds::Shown(counts)
        };
    }

    /// 板を開くときの今の扱い
    fn board_start(&self) -> BoardStart {
        BoardStart {
            places: self.places,
            chart_lanes: self.chart_lanes,
            dont_ask: self.dont_ask,
            lanes: self.ask.as_ref().map_or(0, |k| k.lanes),
        }
    }

    /// 特殊な音を選ぶ板を出している
    pub fn board_open(&self) -> bool {
        matches!(self.kinds, Kinds::Asking(_))
    }

    /// 板の操作。「この設定で始める」を決めたら板を閉じ、選んだものを返す（設定に残すのは呼ぶ側）
    pub fn board_input(&mut self, input: BoardInput) -> Option<BoardResult> {
        self.with_board(|b| b.input(input))
    }

    /// 板をマウスで押した
    pub fn board_press(&mut self, press: Press) -> Option<BoardResult> {
        self.with_board(|b| b.press(press))
    }

    fn with_board(
        &mut self,
        f: impl FnOnce(&mut KindBoard) -> Option<BoardResult>,
    ) -> Option<BoardResult> {
        let Kinds::Asking(board) = &mut self.kinds else {
            return None;
        };
        let r = f(board);
        if let Some(BoardResult::Start(choice)) = &r {
            for &(k, p) in &choice.kinds {
                self.places.set(k, p);
            }
            self.dont_ask = choice.dont_ask;
            self.chosen = Some(choice.kinds.clone());
            let counts = board.counts().to_vec();
            self.kinds = Kinds::Shown(counts);
        }
        r
    }

    /// 聞かずに始めるときや選んだあとに、選ぶ板を出し直す（HH 2 回・Tab）。この曲に特殊な音が無ければ false
    pub fn reopen_board(&mut self) -> bool {
        let Kinds::Shown(counts) = &self.kinds else {
            return false;
        };
        if counts.is_empty() {
            return false;
        }
        let board = KindBoard::new(counts.clone(), self.board_start(), self.look);
        self.kinds = Kinds::Asking(board);
        true
    }

    /// 曲名の下に今の扱いを出している（HH 2 回で選び直せる）
    pub fn has_kind_line(&self) -> bool {
        matches!(&self.kinds, Kinds::Shown(c) if !c.is_empty())
    }

    /// 読み込みの画面を出してからの時間
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// 読み終えていれば、その結果（1 回だけ返す）
    pub fn take_result(&mut self) -> Option<Result<Play>> {
        let r = self.job.as_ref()?.poll()?;
        self.job = None;
        Some(r)
    }

    /// 読み込みが終わり、音も鳴り終えた（特殊な音を数えているあいだと、選ぶ板を出しているあいだは始めない）
    pub fn done(&self) -> bool {
        let wait = if self.has_kind_line() {
            self.wait.max(KIND_LINE_WAIT)
        } else {
            self.wait
        };
        self.play.is_some()
            && self.started.elapsed() >= wait
            && !matches!(self.kinds, Kinds::Counting { .. } | Kinds::Asking(_))
    }

    pub fn draw(&self, c: &Canvas, g: &mut Gfx) {
        match g.skin.tex("Graphics/6_background.jpg") {
            Some(t) => c.draw(&t, 0.0, 0.0),
            None => c.cover(Color32::BLACK),
        }
        self.draw_jacket(c, g);
        // 曲名とアーティスト（上流：黒い文字を白で縁取る。縁の太さは文字の 1/6 のペンなので、外へ 1/12）。
        // 特殊な音の板を出しているあいだは、板の左に収める
        let board = match &self.kinds {
            Kinds::Asking(b) => Some(b),
            _ => None,
        };
        let text_w = if board.is_some() {
            kind_board::X - 16.0 - TEXT_X
        } else {
            625.0
        };
        let edge = |px: f32| Style::edged(px, Color32::BLACK, Color32::WHITE, px / 12.0);
        if let Some(t) = g.texts.get(&self.head.title, &edge(40.0)) {
            t.draw_fit(c, TEXT_X, 285.0, text_w);
        }
        if let Some(t) = g.texts.get(&self.head.artist, &edge(30.0)) {
            t.draw_fit(c, TEXT_X, 360.0, text_w);
        }
        let mut below = 420.0;
        if let Some((model, kit)) = &self.kit {
            self.draw_kit(c, g, model, kit, text_w);
            below = 490.0;
        }
        if let Kinds::Shown(counts) = &self.kinds
            && !counts.is_empty()
        {
            self.draw_kind_line(c, g, counts, below);
        }
        // ドラムのパートのパネル（6_Part.png の 1 段目）と難易度のパネル
        if let Some(t) = g.skin.tex("Graphics/6_Part.png") {
            c.part(&t, 191.0, 52.0, src(0.0, 0.0, 262.0, 50.0));
        }
        if let Some(t) = g.skin.tex("Graphics/6_Difficulty.png") {
            let y = self.difficulty as f32 * 50.0;
            c.part(&t, 191.0, 102.0, src(0.0, y, 262.0, 50.0));
        }
        // レベル（上流の XG 表示：整数の部分、点、小数の 2 桁）
        if let Some(level) = self.head.level.filter(|&l| l > 0.0) {
            let t = g.skin.tex("Graphics/6_LevelNumber.png");
            let (whole, frac) = level_parts(level);
            if let Some(t) = &t {
                c.part(t, 282.0, 243.0, src(1000.0, 92.0, 30.0, 38.0));
            }
            BIG.draw(c, t.as_ref(), 187.0, 152.0, &whole.to_string());
            BIG.draw(c, t.as_ref(), 307.0, 152.0, &format!("{frac:02}"));
        }
        if let Some(b) = board {
            b.draw(c, g);
        }
        // 間違えて選んだ曲から戻る方法（LC を続けて 2 回。最初の音符の少し前まで効く）
        let back = (
            &[Pad::LC][..],
            t("Hit Twice to Go Back (Esc)", "2 回叩くと戻る（Esc）"),
        );
        let hints: Vec<crate::settings_ui::Hint<'_>> = match &self.kinds {
            Kinds::Asking(_) => vec![
                (&[Pad::HT], t("Up", "上")),
                (&[Pad::LT], t("Down", "下")),
                (
                    &[Pad::CY, Pad::RD],
                    t("Change / Start (Enter)", "切り替え・始める（Enter）"),
                ),
                back,
            ],
            Kinds::Shown(c) if !c.is_empty() => vec![
                (
                    &[Pad::HH],
                    t(
                        "Hit Twice to Choose Special Sounds (Tab)",
                        "2 回叩くと特殊な音を選び直す（Tab）",
                    ),
                ),
                back,
            ],
            _ => vec![back],
        };
        crate::settings_ui::legend(c, g, &hints);
    }

    /// 特殊な音の今の扱い（曲名とアーティストの下、`y` から。HH 2 回で選び直せることも）
    fn draw_kind_line(&self, c: &Canvas, g: &mut Gfx, counts: &[KindCount], y: f32) {
        use crate::settings_ui::{self as ui, DIM, MUTED, PANEL_LINE, STRONG, TEXT, plain};
        let (x, w, h) = (TEXT_X, 560.0, 62.0);
        ui::round_fill(
            c,
            x,
            y,
            w,
            h,
            6.0,
            Color32::from_rgba_unmultiplied(8, 6, 15, 210),
        );
        ui::round_frame(c, x, y, w, h, 6.0, 1.0, PANEL_LINE);
        g.clickable((x, y, w, h), Press::Key(KeyCode::Tab));
        let mut cx = x + 16.0;
        cx += ui::text(
            c,
            g,
            t("Special Sounds", "特殊な音"),
            cx,
            y + 11.0,
            &plain(13.0, MUTED),
            120.0,
        ) + 14.0;
        for k in counts {
            if cx > x + w - 60.0 {
                break;
            }
            let place = self.places.get(k.kind);
            ui::round_fill(
                c,
                cx,
                y + 13.0,
                4.0,
                14.0,
                2.0,
                kind_board::kind_color(k.kind),
            );
            cx += 10.0;
            cx += ui::text(
                c,
                g,
                sound_kinds::label(k.kind),
                cx,
                y + 10.0,
                &plain(14.0, TEXT),
                x + w - cx,
            ) + 6.0;
            let style = plain(
                14.0,
                if place == KindPlace::Auto {
                    TEXT
                } else {
                    STRONG
                },
            );
            cx += ui::text(c, g, place.label(), cx, y + 10.0, &style, x + w - cx) + 16.0;
        }
        let chip = ui::bold(12.0, Color32::BLACK);
        let cw = ui::text_width(g, "HH", &chip) + 12.0;
        ui::round_fill(c, x + 16.0, y + 37.0, cw, 16.0, 8.0, Pad::HH.color());
        ui::text(c, g, "HH", x + 22.0, y + 38.0, &chip, cw);
        ui::text(
            c,
            g,
            t(
                "Hit twice to choose again (Tab)",
                "を 2 回叩くと選び直せます（Tab）",
            ),
            x + 22.0 + cw,
            y + 36.0,
            &plain(13.0, DIM),
            w - cw - 40.0,
        );
    }

    /// 音源のキットを切り替えていること（曲名とアーティストの下。橙の点を点滅させる）
    fn draw_kit(&self, c: &Canvas, g: &mut Gfx, model: &str, kit: &str, max_w: f32) {
        const Y: f32 = 430.0;
        let on = (self.started.elapsed().as_millis() / 250).is_multiple_of(2);
        let dot = if on {
            Color32::from_rgb(255, 154, 31)
        } else {
            Color32::from_rgb(120, 72, 14)
        };
        crate::settings_ui::round_fill(c, TEXT_X, Y + 8.0, 12.0, 12.0, 6.0, dot);
        let line = Style::edged(22.0, Color32::WHITE, Color32::BLACK, 2.0);
        let title = i18n::tf!(
            "Switching the {model} kit",
            "{model} のキットを切り替えています"
        );
        if let Some(t) = g.texts.get(&title, &line) {
            t.draw_fit(c, TEXT_X + 22.0, Y, max_w - 22.0);
        }
        let name = Style::edged(18.0, Color32::from_rgb(189, 182, 210), Color32::BLACK, 2.0);
        if let Some(t) = g.texts.get(kit, &name) {
            t.draw_fit(c, TEXT_X + 22.0, Y + 32.0, max_w - 22.0);
        }
    }

    /// ジャケット（v2：長い辺を 384 に合わせ、回さずに中心を画面の中心から (-348, 84)（上が正）へ。
    /// 1.4 は右上で 0.28 ラジアン回していた）
    fn draw_jacket(&self, c: &Canvas, g: &mut Gfx) {
        let default = "Graphics/5_preimage default.png";
        let jacket = match &self.preimage {
            Some(p) => g
                .images
                .get(p)
                .or_else(|| g.images.failed(p).then(|| g.skin.tex(default)).flatten()),
            None => g.skin.tex(default),
        };
        let Some(t) = jacket else {
            return;
        };
        let f = fit_scale(&t, 384.0);
        c.draw_rot(
            &t,
            JACKET_CX,
            JACKET_CY,
            0.0,
            Opt {
                sx: f,
                sy: f,
                ..Default::default()
            },
        );
    }
}

/// 別のスレッドでしている仕事 1 つ。結果を受け取らずに捨てたら、結果はそのスレッドで捨てる
/// （読み込み中に Esc で戻ったとき、読み終えた曲は画面のスレッドを止めずに捨てられる）
pub struct Job<T>(Receiver<Result<T>>);

impl<T: Send + 'static> Job<T> {
    /// `work` を別のスレッドで始める
    pub fn spawn(name: &str, work: impl FnOnce() -> Result<T> + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                // 受け取る側がもう無ければ、結果はここで捨てる
                let _ = tx.send(work());
            });
        if let Err(e) = spawned {
            // スレッドを作れなかった。`tx` も捨てられたので、`poll` はエラーを返す
            log::error!("cannot start {name}: {e}");
        }
        Self(rx)
    }

    /// 終わっていれば結果。まだなら None（待たない）
    pub fn poll(&self) -> Option<Result<T>> {
        match self.0.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            // 結果を送らずにスレッドが終わった（パニックか、スレッドを作れなかった）
            Err(TryRecvError::Disconnected) => Some(Err(anyhow!(t(
                "The song loader stopped unexpectedly",
                "曲の読み込みが途中で止まりました"
            )))),
        }
    }
}

/// レベル 8.25 を (8, 25) に分ける
fn level_parts(level: f64) -> (u32, u32) {
    let hundredths = (level * 100.0).round().max(0.0) as u32;
    (hundredths / 100, hundredths % 100)
}

/// 6_LevelNumber.png の大きい数字（上流 `st大文字位置`：100×130 が横に並び、送りは 90）
static BIG: LazyLock<Glyphs<'static>> = LazyLock::new(|| Glyphs {
    table: Box::leak(
        (0..10u8)
            .map(|d| {
                let x = f32::from(d) * 100.0;
                (char::from(b'0' + d), src(x, 0.0, 100.0, 130.0), 90.0)
            })
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    ),
    missing: 90.0,
});

#[cfg(test)]
mod tests {
    use super::*;

    /// `poll` が結果を返すまで待つ（テスト用）
    fn wait<T: Send + 'static>(job: &Job<T>) -> Result<T> {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(r) = job.poll() {
                return r;
            }
            assert!(Instant::now() < until, "the job did not finish");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn job_runs_on_another_thread_without_blocking() {
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let job = Job::spawn("test job", move || {
            gate.recv()?;
            Ok(42)
        });
        // 仕事が終わるまでは待たずに None
        assert!(job.poll().is_none());
        go.send(()).unwrap();
        assert_eq!(wait(&job).unwrap(), 42);
    }

    #[test]
    fn job_reports_errors_and_panics() {
        let failed = Job::<u32>::spawn("failing job", || Err(anyhow!("no such file")));
        assert_eq!(wait(&failed).unwrap_err().to_string(), "no such file");
        let panicked = Job::<u32>::spawn("panicking job", || panic!("boom"));
        assert!(wait(&panicked).is_err());
    }

    #[test]
    fn dropping_a_job_does_not_wait_for_it() {
        // Esc で戻ったときと同じく、終わっていない仕事を捨てても待たない
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let (done_tx, done) = std::sync::mpsc::channel::<()>();
        let job = Job::spawn("dropped job", move || {
            gate.recv()?;
            done_tx.send(())?;
            Ok(1)
        });
        drop(job);
        // 仕事のほうは続き、終われば結果を捨てる
        go.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    /// 特殊な音を数え終えるまで待つ（テスト用）
    fn counted(l: &mut Loading) {
        let until = Instant::now() + Duration::from_secs(10);
        while matches!(l.kinds, Kinds::Counting { .. }) {
            assert!(Instant::now() < until, "counting did not finish");
            std::thread::sleep(Duration::from_millis(1));
            l.pump_kinds();
        }
    }

    #[test]
    fn special_sounds_are_asked_on_the_loading_screen() {
        // CY にチャイナ、HT にクラップ
        let text =
            "#TITLE kinds\n#BPM 120\n#WAV01 China.ogg\n#WAV02 Clap.ogg\n#00116: 01\n#00114: 02\n";
        let path =
            std::env::temp_dir().join(format!("nxt-loading-kinds-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let open = |ask: bool, dont_ask: Option<bool>| {
            let job = Job::<Play>::spawn("no play", || Err(anyhow!("not loaded in tests")));
            let mut global = KindPlaces::default();
            global.set(SoundKind::Clap, KindPlace::Auto);
            let kinds = KindAsk {
                ask,
                dont_ask,
                global,
                song: Vec::new(),
                use_chart: true,
                look: KindLook::Both,
                lanes: 2,
            };
            let mut l = Loading::new(&path, 0, Duration::ZERO, job, Some(kinds));
            counted(&mut l);
            l
        };
        // まだ決めていない曲・「次から聞かずに」にした曲・全体の設定で聞かないとき
        let mut asking = open(true, Some(false));
        let mut quiet = open(false, Some(true));
        let mut never = open(false, None);
        std::fs::remove_file(&path).unwrap();
        // 聞くなら板を出し、選ぶまでは始めない
        assert!(asking.board_open());
        asking.play = None;
        assert!(!asking.done());
        // 「この設定で始める」で板を閉じ、選んだものを返す
        let r = asking.board_input(BoardInput::Decide);
        assert_eq!(
            r,
            Some(BoardResult::Start(kind_board::Choice {
                kinds: vec![
                    (SoundKind::China, KindPlace::Play),
                    (SoundKind::Clap, KindPlace::Auto)
                ],
                dont_ask: Some(false),
            }))
        );
        assert!(!asking.board_open());
        assert!(asking.has_kind_line());
        // 選んだあとに出し直しても、選んだ「この曲は次から聞かずに」のまま
        assert!(asking.reopen_board());
        assert!(matches!(
            asking.board_input(BoardInput::Decide),
            Some(BoardResult::Start(kind_board::Choice {
                dont_ask: Some(false),
                ..
            }))
        ));
        // 聞かない曲なら板を出さず、1 行だけ。HH 2 回（Tab）で出し直す
        assert!(!quiet.board_open());
        assert!(quiet.has_kind_line());
        assert!(quiet.reopen_board());
        assert!(quiet.board_open());
        // 出し直した板は「この曲は次から聞かずに」が ON のまま
        assert!(matches!(
            quiet.board_input(BoardInput::Decide),
            Some(BoardResult::Start(kind_board::Choice {
                dont_ask: Some(true),
                ..
            }))
        ));
        // 全体の設定で聞かないときは、出し直した板にその行が無い
        assert!(!never.board_open());
        assert!(never.reopen_board());
        assert!(matches!(
            never.board_input(BoardInput::Decide),
            Some(BoardResult::Start(kind_board::Choice {
                dont_ask: None,
                ..
            }))
        ));
    }

    #[test]
    fn songs_without_special_sounds_start_as_before() {
        let text = "#BPM 120\n#WAV01 crash.ogg\n#00116: 01\n";
        let path =
            std::env::temp_dir().join(format!("nxt-loading-plain-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let job = Job::<Play>::spawn("no play", || Err(anyhow!("not loaded in tests")));
        let kinds = KindAsk {
            ask: true,
            dont_ask: Some(false),
            global: KindPlaces::default(),
            song: Vec::new(),
            use_chart: true,
            look: KindLook::Both,
            lanes: 2,
        };
        let mut l = Loading::new(&path, 0, Duration::ZERO, job, Some(kinds));
        counted(&mut l);
        std::fs::remove_file(&path).unwrap();
        assert!(!l.board_open());
        assert!(!l.has_kind_line());
        assert!(!l.reopen_board());
    }

    #[test]
    fn level_is_split_like_the_xg_display() {
        assert_eq!(level_parts(8.25), (8, 25));
        assert_eq!(level_parts(6.5), (6, 50));
        assert_eq!(level_parts(9.99), (9, 99));
        // 浮動小数の誤差で 7.0 が 6.99 にならない
        assert_eq!(level_parts(6.999_999_9), (7, 0));
    }
}
