//! 初めての案内（見本の案 A「順に進む」。2026-12-23 ユーザーが選んだ）。
//!
//! 言語 → 電子ドラム → 曲 → 遅れを合わせる を、1 画面ずつ順に決める。どれも飛ばせて、あとから設定で変えられる。
//! 出すのは初めて起動したとき（設定のファイルが無かったとき）だけで、最後まで進むまでは次の起動でも出す
//! （`Config::welcome`）。設定 ＞ 全般 の「はじめの案内」からもう一度開ける。
//!
//! ここでは設定を変えず、選んだことを [`Act`] で App に頼む。機種の一覧と、順に叩く割り当ては、設定の画面の
//! ものを上に重ねる。

use dtx::DrumLane;
use egui::Color32;
use i18n::{Lang, t, tf};

use crate::demo_song;
use crate::gfx::{Canvas, Gfx, Press};
use crate::settings_ui::{self as ui, Pad, bold, plain};
use crate::sfx::Se;
use crate::sync_view::{draw_frame, draw_steps};

type Rect = (f32, f32, f32, f32);

const PANEL: Rect = (40.0, 126.0, 1200.0, 540.0);
/// 左側（文と選ぶ行）
const LEFT: (f32, f32) = (70.0, 710.0);
/// 右側（補足と、ドラムの図）
const RIGHT: (f32, f32) = (824.0, 386.0);
const ROW_H: f32 = 50.0;
const ROW_STEP: f32 = 58.0;
/// ドラムの図に出すレーン（開いたハイハットはハイハットに、左バスドラムはバスドラムに重ねる）
const KIT: [DrumLane; 10] = [
    DrumLane::LC,
    DrumLane::HH,
    DrumLane::LP,
    DrumLane::SD,
    DrumLane::HT,
    DrumLane::BD,
    DrumLane::LT,
    DrumLane::FT,
    DrumLane::CY,
    DrumLane::RD,
];

/// 操作
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Up,
    Down,
    Decide,
    Cancel,
    /// この段を飛ばす（キーボードの S）
    Skip,
    /// マウスで押した行に決める
    Pick(usize),
}

/// App に頼むこと
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    SetLang(Lang),
    /// 機器（ポートの何番目か）の機種を選ぶ一覧を開く
    OtherModel(usize),
    /// パッドを順に叩いて割り当てる
    AssignPads,
    /// 曲のフォルダを選ぶ
    AddFolder,
    /// ほかの DTXMania から引き継ぐ画面へ
    Import,
    /// 遅れを合わせる画面へ
    Measure,
    /// 最後まで進んだ
    Finish,
    /// 設定から開いていて、最初の段で戻った
    Leave,
}

/// 操作の結果
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Response {
    pub se: Option<Se>,
    pub act: Option<Act>,
}

impl Response {
    fn se(se: Se) -> Self {
        Self {
            se: Some(se),
            act: None,
        }
    }

    fn act(act: Act) -> Self {
        Self {
            se: Some(Se::Decide),
            act: Some(act),
        }
    }
}

/// 案内の段
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Language,
    Drums,
    Songs,
    Timing,
}

const STEPS: [Step; 4] = [Step::Language, Step::Drums, Step::Songs, Step::Timing];

impl Step {
    fn name(self) -> &'static str {
        match self {
            Self::Language => t("Language", "言語"),
            Self::Drums => t("E-Drums", "電子ドラム"),
            Self::Songs => t("Songs", "曲"),
            Self::Timing => t("Calibrate Timing", "遅れを合わせる"),
        }
    }
}

/// 選べること
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Lang(Lang),
    /// 見つけた機器の、今の割り当てで進む
    UseMapping,
    OtherModel,
    AssignPads,
    Keyboard,
    AddFolder,
    Import,
    /// 次の段へ（曲を追加したあと）
    Next,
    /// 次の段へ（曲はあとで）
    SongsLater,
    Measure,
    TimingLater,
    /// 終わる（遅れを合わせたあと）
    Done,
}

/// つながっている MIDI の機器
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    /// 割り当てのもとにしている機種
    pub model: String,
    /// 機種の一覧にある（無ければ General MIDI の割り当て）
    pub known: bool,
    /// 実機で確かめていない機種
    pub beta: bool,
    /// パッドの割り当てを、機種の割り当てから変えてある
    pub custom: bool,
    /// 開いている（ほかのアプリが使っているなどで開けなければ false）
    pub open: bool,
}

impl Device {
    /// 今の割り当てで遊び始めてよい（機種が分かっているか、自分で割り当てた）
    fn ready(&self) -> bool {
        self.known || self.custom
    }
}

/// 描くのと選ぶのに要る、今のようす
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    /// MIDI の機器（ポートの並び）
    pub devices: Vec<Device>,
    /// キーボードで叩くキー（レーンごと）
    pub keys: Vec<(DrumLane, String)>,
    /// 自分で追加した曲の数
    pub songs: usize,
    /// 最初から入っている曲が、一覧に出ている
    pub demo: bool,
    /// 曲を探しているあいだの、見つけた数
    pub scanning: Option<usize>,
    /// 曲のフォルダ
    pub folders: Vec<String>,
    /// この PC で見つけた、ほかの DTXMania の名前
    pub import: Option<String>,
    /// 入力の補正（全体）と表示の補正（ミリ秒）
    pub offsets: (f64, f64),
    /// 遅れを合わせたことがある
    pub calibrated: bool,
}

/// 叩かれて見つけた機器
#[derive(Debug, Clone, PartialEq)]
struct Found {
    port: usize,
    /// 最後に叩いたパッド（割り当てが無ければ `None`）
    lane: Option<DrumLane>,
    /// 最後に叩いたパッドの名前
    pad: String,
}

/// 選ぶ行
#[derive(Debug, Clone, PartialEq)]
struct Row {
    choice: Choice,
    name: String,
    /// 右端に添える言葉（「おすすめ」など）
    note: &'static str,
}

/// 今のようすを出す囲み
#[derive(Debug, Clone, PartialEq)]
struct Status {
    /// 緑のチェックを付ける（できている）
    good: bool,
    label: String,
    title: String,
    note: String,
    beta: bool,
}

/// 右下のドラムの図
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kit {
    /// 叩いたパッドを光らせる
    Hit(Option<DrumLane>),
    /// キーボードのキーを添える
    Keys,
}

pub struct WelcomeView {
    /// 今の段（[`STEPS`] の何番目か）
    at: usize,
    row: usize,
    found: Option<Found>,
    /// 設定の画面から開いた（最初の段で戻れば、設定へ戻る）
    from_config: bool,
}

impl WelcomeView {
    pub fn new(from_config: bool) -> Self {
        Self {
            at: 0,
            row: Lang::ALL
                .iter()
                .position(|&l| l == i18n::lang())
                .unwrap_or(0),
            found: None,
            from_config,
        }
    }

    fn step(&self) -> Step {
        STEPS[self.at]
    }

    /// 叩かれたパッドから機器を見つける段にいる
    pub fn listening(&self) -> bool {
        self.step() == Step::Drums
    }

    /// 場面の区切り（変わった直後は、パッドを少しのあいだ受け付けない）
    pub fn scene(&self) -> usize {
        self.at * 100 + self.found.as_ref().map_or(0, |f| f.port + 1)
    }

    /// ポート `port` のパッドが叩かれた。初めて叩かれた機器なら覚えて true（その打撃では行を選ばない）
    pub fn struck(&mut self, port: usize, lane: Option<DrumLane>, pad: String) -> bool {
        if !self.listening() {
            return false;
        }
        let new = self.found.as_ref().is_none_or(|f| f.port != port);
        self.found = Some(Found { port, lane, pad });
        if new {
            self.row = 0;
        }
        new
    }

    /// MIDI の機器がつながったり外れたりした（ポートの番号が変わるので、もう一度叩いて見つける）
    pub fn devices_changed(&mut self) {
        if self.found.take().is_some() && self.listening() {
            self.row = 0;
        }
    }

    /// 頼んだこと（曲の追加、遅れを合わせる画面など）が済んだ。先頭の行（すすめる行）を選び直す
    pub fn refreshed(&mut self) {
        self.row = 0;
    }

    fn device<'a>(&self, info: &'a Info) -> Option<&'a Device> {
        self.found.as_ref().and_then(|f| info.devices.get(f.port))
    }

    fn rows(&self, info: &Info) -> Vec<Row> {
        let best = t("Recommended", "おすすめ");
        let row = |choice, name: &str, note| Row {
            choice,
            name: name.to_owned(),
            note,
        };
        match self.step() {
            Step::Language => Lang::ALL
                .iter()
                .map(|&l| row(Choice::Lang(l), l.native_name(), ""))
                .collect(),
            Step::Drums => {
                let keyboard = row(
                    Choice::Keyboard,
                    t(
                        "No E-Drums (Play on the Keyboard)",
                        "電子ドラムを使わない（キーボードで遊ぶ）",
                    ),
                    "",
                );
                let Some(d) = self.device(info) else {
                    return vec![keyboard];
                };
                let assign = row(
                    Choice::AssignPads,
                    t(
                        "Assign Pads by Hitting Them",
                        "パッドを順に叩いて割り当てる",
                    ),
                    if d.ready() { "" } else { best },
                );
                let other = row(
                    Choice::OtherModel,
                    t("Choose a Different Model", "ほかの機種を選ぶ"),
                    "",
                );
                if d.ready() {
                    let usual = if d.custom {
                        t("Start with This Mapping", "この割り当てで始める")
                    } else {
                        t(
                            "Start with This Model's Mapping",
                            "この機種の割り当てで始める",
                        )
                    };
                    vec![
                        row(Choice::UseMapping, usual, best),
                        other,
                        assign,
                        keyboard,
                    ]
                } else {
                    let usual = t("Keep This Mapping", "この割り当てのまま進む");
                    vec![assign, other, row(Choice::UseMapping, usual, ""), keyboard]
                }
            }
            Step::Songs => {
                let has = info.songs > 0;
                // 曲がまだ無ければ、見つけた DTXMania から引き継ぐのが一番早い
                let import = info.import.as_ref().map(|name| Row {
                    choice: Choice::Import,
                    name: tf!(
                        "Bring Songs & Settings from {name}",
                        "{name} から曲と設定を引き継ぐ"
                    ),
                    note: if has { "" } else { best },
                });
                let folder = row(
                    Choice::AddFolder,
                    if has {
                        t("Add Another Song Folder", "ほかの曲のフォルダも追加する")
                    } else {
                        t("Choose a Song Folder", "曲のフォルダを選ぶ")
                    },
                    "",
                );
                let mut rows = Vec::new();
                if has {
                    rows.push(row(Choice::Next, t("Next", "次へ"), ""));
                    rows.push(folder);
                    rows.extend(import);
                } else {
                    rows.extend(import);
                    rows.push(folder);
                    let later = t("Add Songs Later", "あとで追加する");
                    rows.push(row(Choice::SongsLater, later, ""));
                }
                rows
            }
            Step::Timing if info.calibrated => vec![
                row(Choice::Done, t("Done", "はじめる"), ""),
                row(Choice::Measure, t("Measure Again", "もう一度合わせる"), ""),
            ],
            Step::Timing => vec![
                row(
                    Choice::Measure,
                    t("Calibrate Now", "今すぐ合わせる"),
                    t("About a Minute", "1 分ほど"),
                ),
                row(Choice::TimingLater, t("Do It Later", "あとで合わせる"), ""),
            ],
        }
    }

    pub fn input(&mut self, input: Input, info: &Info) -> Response {
        let rows = self.rows(info);
        self.row = self.row.min(rows.len() - 1);
        match input {
            Input::Up if self.row > 0 => {
                self.row -= 1;
                Response::se(Se::Move)
            }
            Input::Down if self.row + 1 < rows.len() => {
                self.row += 1;
                Response::se(Se::Move)
            }
            Input::Up | Input::Down => Response::default(),
            Input::Pick(i) => {
                self.row = i.min(rows.len() - 1);
                self.choose(rows[self.row].choice)
            }
            Input::Decide => self.choose(rows[self.row].choice),
            Input::Skip => self.next(Se::Decide),
            Input::Cancel if self.at > 0 => {
                self.at -= 1;
                self.enter();
                Response::se(Se::Cancel)
            }
            Input::Cancel if self.from_config => Response {
                se: Some(Se::Cancel),
                act: Some(Act::Leave),
            },
            Input::Cancel => Response::default(),
        }
    }

    fn choose(&mut self, choice: Choice) -> Response {
        match choice {
            Choice::Lang(lang) => Response {
                act: Some(Act::SetLang(lang)),
                ..self.next(Se::Decide)
            },
            Choice::OtherModel => match &self.found {
                Some(f) => Response::act(Act::OtherModel(f.port)),
                None => Response::default(),
            },
            Choice::AssignPads => Response::act(Act::AssignPads),
            Choice::AddFolder => Response::act(Act::AddFolder),
            Choice::Import => Response::act(Act::Import),
            Choice::Measure => Response::act(Act::Measure),
            Choice::UseMapping
            | Choice::Keyboard
            | Choice::Next
            | Choice::SongsLater
            | Choice::TimingLater
            | Choice::Done => self.next(Se::Decide),
        }
    }

    /// 次の段へ（最後の段なら終わる）
    fn next(&mut self, se: Se) -> Response {
        if self.at + 1 >= STEPS.len() {
            return Response::act(Act::Finish);
        }
        self.at += 1;
        self.enter();
        Response::se(se)
    }

    /// 段に入ったときに選んでおく行
    fn enter(&mut self) {
        self.row = match self.step() {
            Step::Language => Lang::ALL
                .iter()
                .position(|&l| l == i18n::lang())
                .unwrap_or(0),
            _ => 0,
        };
    }

    fn heading(&self, info: &Info) -> (&'static str, &'static str) {
        match self.step() {
            // 言語を選ぶ前なので、いつも両方の言語で出す（`draw`）
            Step::Language => ("Choose your language", "言語を選んでください"),
            Step::Drums if self.device(info).is_some() => (
                t("Is this your kit?", "この電子ドラムで合っていますか？"),
                t(
                    "Hit your snare and bass drum. If the same pads light up on the right, you're good to go. If not, choose a different model or assign the pads yourself.",
                    "スネアやバスドラムを叩いて、右の図の同じパッドが光れば大丈夫です。違うパッドが光るときは、ほかの機種を選ぶか、順に叩いて割り当ててください。",
                ),
            ),
            Step::Drums => (
                t(
                    "Hit any pad on your e-drums",
                    "電子ドラムのパッドを、どれか叩いてください",
                ),
                t(
                    "The game finds the kit you hit and maps the pads for that model.",
                    "叩いた機器を見つけて、機種に合わせてパッドを割り当てます。",
                ),
            ),
            Step::Songs => (
                t("Add your songs", "遊ぶ曲を追加してください"),
                t(
                    "Drop a song folder or a ZIP onto this window, or choose the folder your DTX songs are in.",
                    "曲のフォルダや ZIP を、この画面にドラッグ＆ドロップします。DTX の曲が入っているフォルダを選んでもかまいません。",
                ),
            ),
            Step::Timing => (
                t(
                    "Line up the sound and picture with your hits",
                    "音と画面の遅れを合わせます",
                ),
                t(
                    "Speakers, displays and e-drums all add a little delay. Hit along with a click and a light, 16 times each, and the game finds the right offsets.",
                    "スピーカー、モニター、電子ドラムには、それぞれ少しずつ遅れがあります。カチッという音と画面の光に合わせて 16 回ずつ叩くと、ちょうどよい補正が決まります。",
                ),
            ),
        }
    }

    fn status(&self, info: &Info) -> Option<Status> {
        let plain = |good, title: String, note: String| Status {
            good,
            label: String::new(),
            title,
            note,
            beta: false,
        };
        match self.step() {
            Step::Language => None,
            Step::Drums => Some(match (self.device(info), &self.found) {
                (Some(d), Some(f)) => Status {
                    good: true,
                    label: t("Found", "見つかりました").to_owned(),
                    title: if d.known {
                        d.model.clone()
                    } else {
                        d.name.clone()
                    },
                    note: if d.ready() {
                        tf!("You hit {}", "{} を叩きました", f.pad)
                    } else {
                        tf!(
                            "Not in the model list, so it uses the General MIDI mapping. You hit {}",
                            "機種の一覧に無いので、General MIDI の割り当てです。{} を叩きました",
                            f.pad
                        )
                    },
                    beta: d.beta,
                },
                _ if info.devices.is_empty() => plain(
                    false,
                    t("No e-drums connected", "電子ドラムがつながっていません").to_owned(),
                    t(
                        "Connect your kit by USB and turn it on. It shows up here right away.",
                        "USB でつないで、電源を入れてください。つなぐと、すぐここに出ます。",
                    )
                    .to_owned(),
                ),
                _ => {
                    let shut: Vec<&str> = names(info, false);
                    let open: Vec<&str> = names(info, true);
                    if open.is_empty() {
                        plain(
                            false,
                            tf!("Can't open {}", "{} を開けません", shut.join(", ")),
                            t(
                                "Another app may be using it. Close that app, then reconnect the USB cable.",
                                "ほかのアプリが使っているのかもしれません。そのアプリを終了してから、USB をつなぎ直してください。",
                            )
                            .to_owned(),
                        )
                    } else {
                        plain(
                            false,
                            t("Waiting for a hit…", "叩かれるのを待っています…").to_owned(),
                            tf!("Connected: {}", "つながっている機器: {}", open.join(", ")),
                        )
                    }
                }
            }),
            Step::Songs => Some(match info.scanning {
                Some(n) => plain(
                    false,
                    t("Looking for songs…", "曲を探しています…").to_owned(),
                    tf!("{n} so far", "{n} 曲見つかりました"),
                ),
                None if info.songs > 0 => plain(
                    true,
                    tf!("{} songs ready to play", "{} 曲が遊べます", info.songs),
                    places(&info.folders),
                ),
                None if !info.folders.is_empty() => plain(
                    false,
                    t("No songs in this folder", "このフォルダには曲がありませんでした").to_owned(),
                    places(&info.folders),
                ),
                None if info.demo => plain(
                    true,
                    tf!(
                        "“{}” is ready to play",
                        "「{}」がすぐに遊べます",
                        demo_song::TITLE
                    ),
                    t(
                        "It comes with the game. To add more songs, just drop in the ZIP files you download.",
                        "最初から入っている曲です。ダウンロードした曲の ZIP は、そのまま入れられます。",
                    )
                    .to_owned(),
                ),
                None => plain(
                    false,
                    t("No songs yet", "まだ曲がありません").to_owned(),
                    t(
                        "You can drop in the ZIP files you download as they are.",
                        "ダウンロードした曲の ZIP は、そのまま入れられます。",
                    )
                    .to_owned(),
                ),
            }),
            Step::Timing if info.calibrated => {
                let (input, visual) = info.offsets;
                Some(plain(
                    true,
                    t("Calibrated", "合わせました").to_owned(),
                    tf!(
                        "Input Offset {input:+.0} ms, Visual Offset {visual:+.0} ms",
                        "入力の補正 {input:+.0} ms、表示の補正 {visual:+.0} ms"
                    ),
                ))
            }
            Step::Timing => None,
        }
    }

    /// 右側に添える文
    fn notes(&self, info: &Info) -> Vec<&'static str> {
        match self.step() {
            Step::Language => vec![t(
                "Choose with ↑ ↓ and Enter, by clicking, or with your e-drums. The bottom of the screen shows what each pad does.",
                "↑ ↓ と Enter、マウス、電子ドラムのどれでも選べます。パッドの役目は、画面の下に出ています。",
            )],
            Step::Drums => match self.device(info) {
                Some(d) if d.beta => vec![t(
                    "BETA: this mapping comes from the maker's documents and hasn't been tested on a real kit yet.",
                    "BETA: この機種の割り当ては、メーカーの資料から作ったものです。実機ではまだ確かめていません。",
                )],
                Some(_) => vec![],
                None => vec![
                    t(
                        "Can't see your kit? Reconnect the USB cable, then hit a pad again.",
                        "電子ドラムが出てこないときは、USB をつなぎ直してから、もう一度叩いてみてください。",
                    ),
                    t(
                        "Kits from Roland, Yamaha, Alesis and others are mapped just by choosing the model. For any other kit, you hit the pads one by one.",
                        "Roland・YAMAHA・Alesis などは、機種を選ぶだけで割り当てが終わります。そのほかの機種は、パッドを順に叩いて割り当てます。",
                    ),
                ],
            },
            Step::Songs if info.songs > 0 => vec![t(
                "You can add more songs any time. Drop them onto the window, or add their folder under Songs in Settings.",
                "曲はあとからでも追加できます。いつでもウィンドウにドラッグ＆ドロップするか、設定 ＞ 曲 でフォルダを追加してください。",
            )],
            Step::Songs => vec![
                t(
                    "If you already play another DTXMania, choose its song folder. Both games can use the same songs.",
                    "ほかの DTXMania で遊んでいるなら、その曲のフォルダを選んでください。両方で同じ曲を遊べます。",
                ),
                if info.demo {
                    t(
                        "You can add songs any time, so it's fine to skip this for now.",
                        "曲はあとからいつでも追加できます。今は飛ばしてもかまいません。",
                    )
                } else {
                    t(
                        "No songs yet? Drills on the title screen works without any.",
                        "曲が無くても、タイトルの Drills（基礎練習）はすぐに遊べます。",
                    )
                },
            ],
            Step::Timing => vec![
                t(
                    "Do it again whenever you change your speakers, display or e-drums.",
                    "スピーカーやモニター、電子ドラムを替えたときは、もう一度合わせてください。",
                ),
                t(
                    "It's under Timing in Settings.",
                    "あとで合わせるときは、設定 ＞ タイミング の「遅れを合わせる」を開きます。",
                ),
            ],
        }
    }

    fn kit(&self, rows: &[Row], info: &Info) -> Option<Kit> {
        if !self.listening() {
            return None;
        }
        let keyboard = rows
            .get(self.row)
            .is_some_and(|r| r.choice == Choice::Keyboard);
        Some(match (&self.found, self.device(info)) {
            (Some(f), Some(_)) if !keyboard => Kit::Hit(f.lane),
            // つないであって、叩かれるのを待っているところ
            (None, _) if info.devices.iter().any(|d| d.open) => Kit::Hit(None),
            // つないでいないか、キーボードの行を選んでいれば、キーボードの叩き方
            _ => Kit::Keys,
        })
    }

    fn hints(&self, info: &Info) -> Vec<ui::Hint<'static>> {
        const ALL: &[Pad] = &[
            Pad::LC,
            Pad::HH,
            Pad::SD,
            Pad::HT,
            Pad::LT,
            Pad::FT,
            Pad::CY,
            Pad::RD,
            Pad::BD,
        ];
        let back = t("Back (Esc)", "戻る（Esc）");
        let mut hints: Vec<ui::Hint<'static>> = Vec::new();
        if self.listening() && self.device(info).is_none() {
            // 機器を見つけるまでは、どのパッドを叩いても見つけるだけ
            hints.push((ALL, t("Hit any pad", "どれか叩く")));
            hints.push((&[], t("Select (Enter)", "決定（Enter）")));
            hints.push((&[], back));
        } else {
            hints.push((&[Pad::HT], t("Up", "上")));
            hints.push((&[Pad::LT], t("Down", "下")));
            hints.push((&[Pad::CY, Pad::RD], t("Select (Enter)", "決定（Enter）")));
            if self.at > 0 || self.from_config {
                hints.push((&[Pad::LC], back));
            }
        }
        hints.push((&[], t("Skip This Step (S)", "この手順を飛ばす（S）")));
        hints
    }

    /// `covered` は、機種の一覧などを上に重ねている（下の案内は、重ねたもののほうが出す）
    pub fn draw(&mut self, c: &Canvas, g: &mut Gfx, info: &Info, covered: bool) {
        draw_frame(
            c,
            g,
            t("Getting Started", "はじめに"),
            t(
                "You can change all of this later in Settings",
                "あとからいつでも設定で変えられます",
            ),
        );
        draw_steps(c, g, &STEPS.map(Step::name), self.at, 289.5);
        let (px, py, pw, ph) = PANEL;
        ui::panel(c, px, py, pw, ph);
        let rows = self.rows(info);
        self.row = self.row.min(rows.len() - 1);
        self.draw_left(c, g, &rows, info);
        self.draw_right(c, g, &rows, info);
        if !covered {
            ui::legend(c, g, &self.hints(info));
        }
    }

    fn draw_left(&mut self, c: &Canvas, g: &mut Gfx, rows: &[Row], info: &Info) {
        let (x, w) = LEFT;
        let top = PANEL.1;
        let (title, lead) = self.heading(info);
        let mut y = top + 26.0;
        ui::text(c, g, title, x, y, &bold(28.0, ui::TEXT), w);
        y += 46.0;
        if self.step() == Step::Language {
            ui::text(c, g, lead, x, y, &bold(24.0, ui::TEXT), w);
            y += 60.0;
        } else {
            let style = plain(17.0, ui::DIM);
            y = ui::paragraph(c, g, lead, x, y, w, 26.0, top + 170.0, &style) + 18.0;
        }
        if let Some(s) = self.status(info) {
            y = draw_status(c, g, &s, (x, y, w)) + 22.0;
        }
        for (i, r) in rows.iter().enumerate() {
            g.clickable((x, y, w, ROW_H), Press::Row(i));
            let sel = i == self.row;
            if sel {
                ui::selection(c, x, y, w, ROW_H, 1.0);
            }
            let color = if sel { ui::YELLOW } else { ui::TEXT };
            ui::text(
                c,
                g,
                &r.name,
                x + 20.0,
                y + 11.0,
                &bold(20.0, color),
                w - 190.0,
            );
            let style = plain(16.0, ui::DIM);
            ui::text_right(c, g, r.note, x + w - 18.0, y + 14.0, &style, 160.0);
            y += ROW_STEP;
        }
    }

    fn draw_right(&self, c: &Canvas, g: &mut Gfx, rows: &[Row], info: &Info) {
        let (x, w) = RIGHT;
        let (top, bottom) = (PANEL.1, PANEL.1 + PANEL.3);
        c.fill(x - 24.0, top + 28.0, 1.0, PANEL.3 - 56.0, ui::PANEL_LINE);
        let mut y = top + 34.0;
        for s in self.notes(info) {
            let style = plain(16.0, ui::DIM);
            y = ui::paragraph(c, g, s, x, y, w, 25.0, bottom - 20.0, &style) + 14.0;
        }
        if let Some(kit) = self.kit(rows, info) {
            draw_kit(c, g, kit, info, (x, bottom - 316.0, w, 296.0));
        }
    }
}

/// 曲のフォルダ（いくつもあれば 1 つ目と残りの数だけ）
fn places(folders: &[String]) -> String {
    match folders {
        [] => String::new(),
        [one] => one.clone(),
        [first, rest @ ..] => tf!("{first} and {} more", "{first} ほか {} か所", rest.len()),
    }
}

/// つながっている機器の名前（`open` は開けたものか、開けなかったものか）
fn names(info: &Info, open: bool) -> Vec<&str> {
    info.devices
        .iter()
        .filter(|d| d.open == open)
        .map(|d| d.name.as_str())
        .collect()
}

/// 今のようすの囲み。描いた下の端を返す
fn draw_status(c: &Canvas, g: &mut Gfx, s: &Status, (x, y, w): (f32, f32, f32)) -> f32 {
    let h = if s.label.is_empty() { 82.0 } else { 104.0 };
    let (fill, line) = if s.good {
        (
            Color32::from_rgb(12, 34, 28),
            ui::STRONG.gamma_multiply(0.7),
        )
    } else {
        (Color32::from_rgb(20, 17, 32), ui::MUTED.gamma_multiply(0.7))
    };
    ui::round_fill(c, x, y, w, h, 6.0, fill);
    ui::round_frame(c, x, y, w, h, 6.0, 2.0, line);
    let mut ty = y + 13.0;
    if !s.label.is_empty() {
        ui::text(c, g, &s.label, x + 20.0, ty, &plain(15.0, ui::STRONG), w);
        ty += 23.0;
    }
    let style = bold(23.0, ui::TEXT);
    let used = ui::text(c, g, &s.title, x + 20.0, ty, &style, w - 130.0);
    if s.beta {
        ui::beta_badge(c, g, x + 34.0 + used, ty + 16.0);
    }
    let style = plain(16.0, ui::DIM);
    ui::text(c, g, &s.note, x + 20.0, ty + 35.0, &style, w - 40.0);
    y + h
}

/// ドラムの図（叩いたパッドを光らせるか、キーボードのキーを添える）
fn draw_kit(c: &Canvas, g: &mut Gfx, kit: Kit, info: &Info, (x, y, w, h): Rect) {
    let lit = match kit {
        Kit::Hit(Some(DrumLane::HHO)) => Some(DrumLane::HH),
        Kit::Hit(Some(DrumLane::LBD)) => Some(DrumLane::BD),
        Kit::Hit(lane) => lane,
        Kit::Keys => None,
    };
    for lane in KIT {
        let p = ui::lane_spot_in(lane, x + 34.0, y + 30.0, w - 68.0, h - 78.0);
        let key = match kit {
            Kit::Keys => info
                .keys
                .iter()
                .find(|(l, _)| *l == lane)
                .map_or("", |(_, k)| k.as_str()),
            Kit::Hit(_) => "",
        };
        ui::pad_circle(
            c,
            g,
            p.x,
            p.y,
            23.0,
            ui::lane_color(lane),
            lane.name(),
            key,
            lit == Some(lane),
        );
    }
    let note = match kit {
        Kit::Keys => t(
            "Under each pad: its key on the keyboard",
            "丸の下が、そのパッドを叩くキーです",
        ),
        Kit::Hit(_) => t("The pad you hit lights up", "叩いたパッドが光ります"),
    };
    let style = plain(15.0, ui::MUTED);
    ui::text_center(c, g, note, x + w / 2.0, y + h - 26.0, &style, w);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(known: bool) -> Device {
        Device {
            name: "V51".into(),
            model: "Roland V51".into(),
            known,
            beta: false,
            custom: false,
            open: true,
        }
    }

    fn choices(v: &WelcomeView, info: &Info) -> Vec<Choice> {
        v.rows(info).iter().map(|r| r.choice).collect()
    }

    /// 段 `at` にいる案内
    fn at(at: usize) -> WelcomeView {
        WelcomeView {
            at,
            ..WelcomeView::new(false)
        }
    }

    #[test]
    fn choosing_a_language_moves_on() {
        let _ja = i18n::scoped(Lang::Ja);
        let mut v = WelcomeView::new(false);
        // 今の言語を選んでおく
        assert_eq!(v.row, 1);
        let info = Info::default();
        v.input(Input::Up, &info);
        let r = v.input(Input::Decide, &info);
        assert_eq!(r.act, Some(Act::SetLang(Lang::En)));
        assert_eq!(v.step(), Step::Drums);
    }

    #[test]
    fn a_hit_finds_the_kit_and_does_not_choose_a_row() {
        let info = Info {
            devices: vec![device(true), device(false)],
            ..Info::default()
        };
        let mut v = at(1);
        // 叩くまでは、キーボードで遊ぶ行だけ
        assert_eq!(choices(&v, &info), [Choice::Keyboard]);
        let before = v.scene();
        assert!(v.struck(0, Some(DrumLane::CY), "CY".into()));
        assert_ne!(v.scene(), before);
        assert_eq!(choices(&v, &info)[0], Choice::UseMapping);
        // 同じ機器の 2 打目からは、いつもの操作
        assert!(!v.struck(0, Some(DrumLane::SD), "SD".into()));
        // 一覧に無い機器を叩いたら、順に叩く割り当てをすすめる
        assert!(v.struck(1, None, "38".into()));
        assert_eq!(choices(&v, &info)[0], Choice::AssignPads);
        // 自分で割り当てたら、それで始められる
        let mut assigned = info.clone();
        assigned.devices[1].custom = true;
        assert_eq!(choices(&v, &assigned)[0], Choice::UseMapping);
        // つなぎ直したら、もう一度叩いて見つける
        v.devices_changed();
        assert_eq!(choices(&v, &info), [Choice::Keyboard]);
        // 電子ドラムの段でなければ、叩いても見つけない
        assert!(!at(2).struck(0, None, String::new()));
    }

    #[test]
    fn the_model_list_opens_for_the_kit_that_was_hit() {
        let info = Info {
            devices: vec![device(true), device(true)],
            ..Info::default()
        };
        let mut v = at(1);
        v.struck(1, Some(DrumLane::SD), "SD".into());
        v.input(Input::Down, &info);
        let r = v.input(Input::Decide, &info);
        assert_eq!(r.act, Some(Act::OtherModel(1)));
        assert_eq!(v.step(), Step::Drums);
    }

    #[test]
    fn songs_decide_what_is_recommended() {
        let mut info = Info::default();
        let v = at(2);
        assert_eq!(choices(&v, &info), [Choice::AddFolder, Choice::SongsLater]);
        info.import = Some("DTXManiaNX".into());
        // 曲が無いうちは、見つけた DTXMania から引き継ぐのをすすめる
        assert_eq!(
            choices(&v, &info),
            [Choice::Import, Choice::AddFolder, Choice::SongsLater]
        );
        info.songs = 12;
        assert_eq!(
            choices(&v, &info),
            [Choice::Next, Choice::AddFolder, Choice::Import]
        );
    }

    #[test]
    fn several_song_folders_are_shortened() {
        let _ja = i18n::scoped(Lang::Ja);
        let folders = ["C:/Songs", "D:/DTX", "E:/DTX"].map(str::to_owned);
        assert_eq!(places(&[]), "");
        assert_eq!(places(&folders[..1]), "C:/Songs");
        assert_eq!(places(&folders), "C:/Songs ほか 2 か所");
    }

    #[test]
    fn the_keyboard_is_pictured_until_a_kit_can_be_used() {
        fn kit(v: &WelcomeView, info: &Info) -> Option<Kit> {
            v.kit(&v.rows(info), info)
        }
        let mut info = Info::default();
        let mut v = at(1);
        assert_eq!(kit(&v, &info), Some(Kit::Keys));
        // つないであっても、開けなければ叩いて確かめられない
        info.devices = vec![Device {
            open: false,
            ..device(true)
        }];
        assert_eq!(kit(&v, &info), Some(Kit::Keys));
        info.devices = vec![device(true)];
        assert_eq!(kit(&v, &info), Some(Kit::Hit(None)));
        v.struck(0, Some(DrumLane::SD), "SD".into());
        assert_eq!(kit(&v, &info), Some(Kit::Hit(Some(DrumLane::SD))));
        // キーボードで遊ぶ行を選んだら、キーを見せる
        for _ in 0..3 {
            v.input(Input::Down, &info);
        }
        assert_eq!(kit(&v, &info), Some(Kit::Keys));
        assert_eq!(kit(&at(2), &info), None);
    }

    #[test]
    fn the_last_step_finishes() {
        let mut info = Info::default();
        let mut v = at(3);
        assert_eq!(v.input(Input::Decide, &info).act, Some(Act::Measure));
        info.calibrated = true;
        v.refreshed();
        assert_eq!(v.input(Input::Decide, &info).act, Some(Act::Finish));
        assert_eq!(at(3).input(Input::Skip, &info).act, Some(Act::Finish));
    }

    #[test]
    fn back_leaves_only_when_opened_from_the_settings() {
        let info = Info::default();
        let mut v = at(1);
        assert_eq!(v.input(Input::Cancel, &info), Response::se(Se::Cancel));
        assert_eq!(v.step(), Step::Language);
        assert_eq!(v.input(Input::Cancel, &info), Response::default());
        let mut v = WelcomeView::new(true);
        assert_eq!(v.input(Input::Cancel, &info).act, Some(Act::Leave));
    }

    #[test]
    fn a_click_chooses_the_row_under_it() {
        let info = Info::default();
        let (mut keys, mut mouse) = (at(2), at(2));
        keys.input(Input::Down, &info);
        let decided = keys.input(Input::Decide, &info);
        assert_eq!(mouse.input(Input::Pick(1), &info), decided);
        assert_eq!((mouse.row, mouse.step()), (keys.row, keys.step()));
    }
}
