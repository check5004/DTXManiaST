//! 前のバージョンに戻す（Velopack）。Setup.exe で入れたときだけ使える。
//!
//! - 設定 ＞ 全般 の「前のバージョンに戻す」を開いたときに、GitHub の最近のリリース（Velopack が読む 10 個）から
//!   戻せるバージョンを別のスレッドで読む
//! - 戻せるのは [`OLDEST`] から。それより前はアプリの名前（DTXmaniaNXT）と記録の置き場所が違い、
//!   戻すと記録が見えなくなるため
//! - 選んで「はい」でダウンロードし、終わったら呼んだ側が記録と設定をバックアップしてアプリを終える。
//!   終えたあと Velopack がそのバージョンを入れて起動し直す（[`Rollback::apply_on_exit`]）
//! - 戻したあとも、新しいバージョンのお知らせはいつもどおり出る
//! - 記録の置き場所を変えているときは、変えた場所を読めないバージョン（[`RECORDS_FOLDER_AFTER`] まで）には戻せない
//! - 設定のファイルの `[settings]` の表の外に、戻す先より後で足した項目（[`LATER_SETTINGS`]）があれば、戻す前に知らせる。
//!   前のバージョンは知らない項目を読み飛ばし、設定を保存するときに書かないので、その項目は消える

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use velopack::{UpdateInfo, VelopackAsset};

use crate::update;

/// 戻せる一番古いバージョン（アプリの名前を DTXManiaST に変えたバージョン）
pub const OLDEST: &str = "0.18.0";

/// 記録の置き場所（[`crate::app_dirs`] の records-folder.txt）を読めないバージョンの、一番新しいもの。
/// 置き場所を選べるようにしたのは、この次のバージョンから
pub const RECORDS_FOLDER_AFTER: &str = "0.23.0";

/// 設定のファイルの `[settings]` の表の外に足した項目と、足したバージョン（古い順）。
/// [`crate::config::Config`] にじかに項目を足したら、ここにも足す（`[settings]` の表の項目は、前のバージョンでも残る）。
/// まだ出していない項目は、出ている一番新しいバージョンの次の番号（`0.23.1`。これより前のバージョンには無い）にしておく
/// 前にいた所（選んでいた曲と並べ替え）、遅れを合わせた時刻、初めての案内の途中かどうか、「曲を通して」の速度と
/// メトロノーム（そのやり方の無いバージョンでは使わない）は、消えても困らないので入れない
pub const LATER_SETTINGS: &[(&str, i18n::Tr)] = &[
    (
        "0.20.0",
        i18n::tr("Double Trigger Filter", "二度打ちを無視"),
    ),
    ("0.21.0", i18n::tr("Drum Mix", "ドラムの音のバランス")),
    ("0.23.1", i18n::tr("Output Device", "出力デバイス")),
    ("0.23.1", i18n::tr("Player Name", "プレイヤー名")),
];

/// 記録の置き場所を変えている（`chosen`）とき、`version` に戻すと記録が見えなくなるか
pub fn loses_records_folder(version: &str, chosen: bool) -> bool {
    chosen && update::numbers(version) <= update::numbers(RECORDS_FOLDER_AFTER)
}

/// `version` に戻して設定を保存すると消える設定の名前（[`LATER_SETTINGS`] のうち、そのバージョンより後に足したもの）
pub fn settings_lost(version: &str) -> Vec<&'static str> {
    let v = update::numbers(version);
    LATER_SETTINGS
        .iter()
        .filter(|(since, _)| v < update::numbers(since))
        .map(|(_, name)| name.get())
        .collect()
}

/// 一覧の 1 行（新しい順）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub version: String,
    /// ダウンロードの大きさ（バイト）
    pub size: u64,
    /// 今のバージョン（選べない）
    pub current: bool,
}

/// 今のようす
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum State {
    /// まだ一覧を読んでいない
    #[default]
    Idle,
    /// 一覧を読んでいる
    Loading,
    /// 一覧を読んだ
    Listed,
    /// 一覧を読めなかった（通信できない、GitHub が答えない）
    Failed,
    /// ダウンロードしている（0〜100 %）
    Downloading { version: String, percent: u8 },
    /// ダウンロードできなかった（一覧から選び直せる）
    DownloadFailed(String),
    /// ダウンロードし終えた。アプリを終えると入れる
    Ready(String),
}

/// 画面に一度だけ知らせること
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Ready(String),
    Failed(String),
}

enum Job {
    Load(Receiver<Option<Vec<VelopackAsset>>>),
    Download {
        progress: Receiver<i16>,
        done: Receiver<bool>,
    },
}

/// 前のバージョンに戻す係
pub struct Rollback {
    supported: bool,
    state: State,
    choices: Vec<Choice>,
    /// `choices` と同じ並びの、ダウンロードするもの
    assets: Vec<VelopackAsset>,
    job: Option<Job>,
    /// ダウンロードし終えたもの（終えるときに入れる）
    ready: Option<VelopackAsset>,
}

/// 画面を確かめるための見せかけ（開発用。`DTXMANIAST_FAKE_ROLLBACK=1`。一覧は今のバージョンと [`OLDEST`]、
/// ダウンロードは数秒で終わる見せかけで、何も入れ替えない。`fail` ならダウンロードが途中で失敗する）
fn fake() -> Option<String> {
    std::env::var("DTXMANIAST_FAKE_ROLLBACK")
        .ok()
        .filter(|v| !v.is_empty())
}

/// 版の 3 つの数（読めなければ None）
fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    update::numbers(version)
}

/// フィードの中身から一覧を作る。全体のパッケージだけ、同じバージョンは 1 つ、[`OLDEST`] から、新しい順
fn choices(assets: Vec<VelopackAsset>, current: &str) -> Vec<(Choice, VelopackAsset)> {
    let oldest = numbers(OLDEST);
    let now = numbers(current);
    let mut out: Vec<(Choice, VelopackAsset)> = Vec::new();
    for a in assets {
        if !a.Type.eq_ignore_ascii_case("full") {
            continue;
        }
        let Some(v) = numbers(&a.Version) else {
            continue;
        };
        if Some(v) < oldest || out.iter().any(|(c, _)| numbers(&c.version) == Some(v)) {
            continue;
        }
        let choice = Choice {
            version: a.Version.clone(),
            size: a.Size,
            current: Some(v) == now,
        };
        out.push((choice, a));
    }
    out.sort_by_key(|(c, _)| std::cmp::Reverse(numbers(&c.version)));
    out
}

/// 一覧を読む（別のスレッドで動く）。読めなければ None
fn load_feed() -> Option<Vec<VelopackAsset>> {
    if fake().is_some() {
        thread::sleep(std::time::Duration::from_millis(800));
        let asset = |v: &str| VelopackAsset {
            Version: v.to_owned(),
            Type: "Full".to_owned(),
            FileName: format!("DTXmaniaNXT-{v}-full.nupkg"),
            Size: 27_900_000,
            ..Default::default()
        };
        return Some(vec![asset(crate::version::CURRENT), asset(OLDEST)]);
    }
    let m = update::manager()?;
    match m.get_release_feed() {
        Ok(feed) => Some(feed.Assets),
        Err(e) => {
            log::warn!("cannot read the release feed: {e}");
            None
        }
    }
}

impl Rollback {
    /// Setup.exe で入れていなければ使えない（設定に行を出さない）
    pub fn new() -> Self {
        let supported = fake().is_some() || update::manager().is_some();
        Self {
            supported,
            state: State::Idle,
            choices: Vec::new(),
            assets: Vec::new(),
            job: None,
            ready: None,
        }
    }

    /// 使えるか（Setup.exe で入れたか）
    pub fn supported(&self) -> bool {
        self.supported
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// 戻せるバージョン（今のバージョンも含む。新しい順）
    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }

    /// 一覧をまだ読んでいないか、読めなかったなら読み始める
    pub fn load(&mut self) {
        if !self.supported || !matches!(self.state, State::Idle | State::Failed) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        if update::spawn("rollback-feed", move || {
            let _ = tx.send(load_feed());
        }) {
            self.state = State::Loading;
            self.job = Some(Job::Load(rx));
        }
    }

    /// `i` 番目のバージョンをダウンロードし始める。始めたら true
    pub fn download(&mut self, i: usize) -> bool {
        if !matches!(self.state, State::Listed | State::DownloadFailed(_)) {
            return false;
        }
        let (Some(choice), Some(asset)) = (self.choices.get(i), self.assets.get(i)) else {
            return false;
        };
        if choice.current {
            return false;
        }
        let version = choice.version.clone();
        let asset = asset.clone();
        let (ptx, progress) = mpsc::channel();
        let (dtx, done) = mpsc::channel();
        let v = version.clone();
        let started = update::spawn("rollback-download", move || {
            if let Some(f) = fake() {
                for p in (0..=100).step_by(5) {
                    if p == 50 && f.contains("fail") {
                        let _ = dtx.send(false);
                        return;
                    }
                    let _ = ptx.send(p);
                    thread::sleep(std::time::Duration::from_millis(150));
                }
                let _ = dtx.send(true);
                return;
            }
            let ok = update::manager().is_some_and(|m| {
                log::info!("downloading {v} to go back to");
                let older = numbers(&v) < numbers(crate::version::CURRENT);
                let info = UpdateInfo {
                    TargetFullRelease: asset,
                    IsDowngrade: older,
                    ..Default::default()
                };
                match m.download_updates(&info, Some(ptx)) {
                    Ok(()) => true,
                    Err(e) => {
                        log::warn!("cannot download {v}: {e}");
                        false
                    }
                }
            });
            let _ = dtx.send(ok);
        });
        if !started {
            return false;
        }
        self.state = State::Downloading {
            version,
            percent: 0,
        };
        self.job = Some(Job::Download { progress, done });
        true
    }

    /// 別のスレッドからの知らせを受け取る。毎フレーム呼ぶ
    pub fn poll(&mut self) -> Option<Event> {
        match self.job.as_ref()? {
            Job::Load(rx) => {
                let found = match rx.try_recv() {
                    Ok(found) => found,
                    Err(TryRecvError::Disconnected) => None,
                    Err(TryRecvError::Empty) => return None,
                };
                self.job = None;
                match found {
                    Some(assets) => {
                        let (c, a) = choices(assets, crate::version::CURRENT).into_iter().unzip();
                        self.choices = c;
                        self.assets = a;
                        log::info!(
                            "versions to go back to: {:?}",
                            self.choices.iter().map(|c| &c.version).collect::<Vec<_>>()
                        );
                        self.state = State::Listed;
                    }
                    None => self.state = State::Failed,
                }
                None
            }
            Job::Download { progress, done } => {
                let mut latest = None;
                while let Ok(p) = progress.try_recv() {
                    latest = Some(p);
                }
                if let (Some(p), State::Downloading { percent, .. }) = (latest, &mut self.state) {
                    *percent = (*percent).max(p.clamp(0, 100) as u8);
                }
                let ok = match done.try_recv() {
                    Ok(ok) => ok,
                    Err(TryRecvError::Disconnected) => false,
                    Err(TryRecvError::Empty) => return None,
                };
                self.job = None;
                let State::Downloading { version, .. } = &self.state else {
                    return None;
                };
                let version = version.clone();
                if ok {
                    self.ready = self
                        .choices
                        .iter()
                        .position(|c| c.version == version)
                        .and_then(|i| self.assets.get(i).cloned());
                    self.state = State::Ready(version.clone());
                    Some(Event::Ready(version))
                } else {
                    self.state = State::DownloadFailed(version.clone());
                    Some(Event::Failed(version))
                }
            }
        }
    }

    /// アプリを終える直前に呼ぶ。ダウンロードし終えたバージョンがあれば、終えたあとに入れて起動し直す。入れるなら true
    pub fn apply_on_exit(&mut self) -> bool {
        let Some(asset) = self.ready.take() else {
            return false;
        };
        if fake().is_some() {
            log::info!("(fake) {} would be installed after exit", asset.Version);
            return true;
        }
        let Some(m) = update::manager() else {
            return false;
        };
        let restart_args: [&str; 0] = [];
        match m.wait_exit_then_apply_updates(&asset, false, true, restart_args) {
            Ok(()) => {
                log::info!("{} will be installed after exit", asset.Version);
                true
            }
            Err(e) => {
                log::warn!("cannot go back to {}: {e}", asset.Version);
                false
            }
        }
    }

    /// 一覧を読み終えた形で作る（テスト用）
    #[cfg(test)]
    pub fn listed(choices: Vec<Choice>) -> Self {
        let assets = choices.iter().map(|_| VelopackAsset::default()).collect();
        Self {
            supported: true,
            state: State::Listed,
            choices,
            assets,
            job: None,
            ready: None,
        }
    }
}

/// ダウンロードの大きさ（約 28 MB）
pub fn size_label(bytes: u64) -> String {
    let mb = (bytes as f64 / 1_000_000.0).round().max(1.0) as u64;
    i18n::tf!("About {mb} MB", "約 {mb} MB")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(version: &str, kind: &str) -> VelopackAsset {
        VelopackAsset {
            Version: version.to_owned(),
            Type: kind.to_owned(),
            Size: 27_897_602,
            ..Default::default()
        }
    }

    #[test]
    fn only_full_packages_from_the_renamed_version_newest_first() {
        let feed = vec![
            asset("0.18.0", "Full"),
            asset("0.19.0", "Full"),
            asset("0.19.0", "Delta"),
            asset("0.17.1", "Full"),
            asset("0.20.0", "Full"),
            asset("0.18.0", "Full"),
        ];
        let list = choices(feed, "0.19.0");
        let versions: Vec<_> = list.iter().map(|(c, _)| c.version.as_str()).collect();
        assert_eq!(versions, ["0.20.0", "0.19.0", "0.18.0"]);
        let current: Vec<_> = list.iter().map(|(c, _)| c.current).collect();
        assert_eq!(current, [false, true, false]);
    }

    #[test]
    fn the_current_version_cannot_be_chosen() {
        let mut r = Rollback::listed(vec![
            Choice {
                version: "0.19.0".into(),
                size: 1,
                current: true,
            },
            Choice {
                version: "0.18.0".into(),
                size: 1,
                current: false,
            },
        ]);
        assert!(!r.download(0));
        assert_eq!(r.state(), &State::Listed);
        assert!(!r.download(5));
    }

    #[test]
    fn sizes_read_as_megabytes() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert_eq!(size_label(27_897_602), "約 28 MB");
        assert_eq!(size_label(10), "約 1 MB");
    }

    #[test]
    fn versions_that_cannot_read_a_chosen_records_folder_are_held_back() {
        assert!(loses_records_folder("0.23.0", true));
        assert!(loses_records_folder("0.18.0", true));
        assert!(!loses_records_folder("0.23.1", true));
        assert!(!loses_records_folder("0.24.0", true));
        assert!(!loses_records_folder("0.18.0", false));
    }

    #[test]
    fn settings_added_later_are_named_before_going_back() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert_eq!(
            settings_lost("0.19.0"),
            [
                "二度打ちを無視",
                "ドラムの音のバランス",
                "出力デバイス",
                "プレイヤー名"
            ]
        );
        assert_eq!(
            settings_lost("0.20.0"),
            ["ドラムの音のバランス", "出力デバイス", "プレイヤー名"]
        );
        assert_eq!(settings_lost("0.23.0"), ["出力デバイス", "プレイヤー名"]);
        assert!(settings_lost("0.24.0").is_empty());
    }
}
