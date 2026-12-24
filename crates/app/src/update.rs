//! 更新（Velopack）。Setup.exe で入れたときだけ、GitHub のリリースから新しい版を探す。
//!
//! - 設定の「更新」で 3 つから選ぶ（[`UpdateMode`]）。既定の「知らせる」は、起動したときに新しい版があるかを
//!   確かめるだけで、落として入れ替えるのは自分でタイトルの「更新」の行を選んだとき（ユーザーの指示、2026-11-22）
//! - 起動したときに確かめて知らせる（「自動」なら落とす）のは、版 x.y.z の x か y が上がる大きな更新だけ。
//!   z だけが上がる小さな更新は、設定の「小さなアップデートも知らせる」を ON にしたときだけ（ユーザーの指示、2026-11-29）。
//!   知らせるときに入れるのは、いつも最新のリリース（途中の版でなく、z も最新）
//! - 設定の「アップデートを確認」で自分で確かめたときは、小さな更新も見つける
//! - 確かめるのも落とすのも別のスレッドで行う（画面と判定を止めない）。落としている間は進み具合（%）を受け取る
//! - 新しい版の変更点は、確かめるときに読む一覧に入っている。落とす前に見せる（[`crate::whats_new`]）
//! - 落としたものは、自分で「再起動して入れ替える」を選ぶか、アプリを終えたときに入れ替える
//! - Setup.exe で入れていない（`cargo run`、macOS と Linux の tar.gz）なら何もしない
//! - 通信できない、GitHub が答えないときは記録に残すだけで、そのまま遊べる
//! - 更新の材料（`releases.win.json` と `.nupkg`）は `.github/release/velopack.sh` がリリースに載せる

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use i18n::t;
use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackApp};

use crate::whats_new::{self, Notes};

/// 新しい版を探すリポジトリ（Cargo.toml の `repository`）
const REPO: &str = env!("CARGO_PKG_REPOSITORY");

/// 新しい版の扱い（設定の「更新」。config.toml の `update`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateMode {
    /// 起動したときに確かめてタイトルに知らせる。落として入れ替えるのは自分で選んだとき
    #[default]
    Notify,
    /// 起動したときに落とし、終えるときに入れ替える（0.5.0 までの自動更新）
    Auto,
    /// 確かめない
    Off,
}

impl UpdateMode {
    pub const ALL: [UpdateMode; 3] = [UpdateMode::Notify, UpdateMode::Auto, UpdateMode::Off];

    pub fn name(self) -> &'static str {
        match self {
            UpdateMode::Notify => "notify",
            UpdateMode::Auto => "auto",
            UpdateMode::Off => "off",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// 設定の画面の表示
    pub fn label(self) -> &'static str {
        match self {
            UpdateMode::Notify => t("Notify", "お知らせ"),
            UpdateMode::Auto => t("Automatic", "自動"),
            UpdateMode::Off => t("Off", "確認しない"),
        }
    }
}

/// インストール、アンインストール、更新の途中に Velopack から呼ばれたときは、その仕事をして終わる。
/// ふつうに起動したときは何もしない。main の初めに呼ぶ
pub fn run_hooks() {
    VelopackApp::build().run();
}

/// 更新の係。Setup.exe で入れていなければ作れない
pub(crate) fn manager() -> Option<UpdateManager> {
    match UpdateManager::new(GithubSource::new(REPO, None, false), None, None) {
        Ok(m) => Some(m),
        Err(e) => {
            log::info!("no update (not installed with Setup.exe): {e}");
            None
        }
    }
}

/// 画面を確かめるための見せかけの新しい版（開発用。`DTXMANIAST_FAKE_UPDATE=0.9.0`。
/// 落とすのは数秒で終わる見せかけで、何も入れ替えない。版に `fail` を含めると（`0.16.0-fail`）途中で落とせなくなる。
/// 今の版より新しくなければ、確かめた結果は「最新」）
fn fake_version() -> Option<String> {
    std::env::var("DTXMANIAST_FAKE_UPDATE")
        .ok()
        .filter(|v| !v.is_empty())
}

/// 見せかけに落とす（5 % ずつ）
fn fake_download(version: &str, progress: &mpsc::Sender<i16>) -> bool {
    for p in (0..=100).step_by(5) {
        if p == 50 && version.contains("fail") {
            return false;
        }
        let _ = progress.send(p);
        thread::sleep(std::time::Duration::from_millis(300));
    }
    true
}

/// 版の 3 つの数（`0.15.3` → (0, 15, 3)）。`-beta` などの後ろは見ない。読めなければ None
pub(crate) fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.trim().trim_start_matches('v');
    let core = core.split(['-', '+']).next().unwrap_or_default();
    let mut it = core.split('.').map(|n| n.parse::<u64>().ok());
    let v = (it.next()??, it.next()??, it.next().unwrap_or(Some(0))?);
    it.next().is_none().then_some(v)
}

/// `to` は `from` からの小さな更新か（x と y が同じで、z だけが上がる）。読めない版は大きな更新として扱う（知らせる）
pub fn is_small_update(from: &str, to: &str) -> bool {
    match (numbers(from), numbers(to)) {
        (Some((fx, fy, fz)), Some((tx, ty, tz))) => (fx, fy) == (tx, ty) && tz > fz,
        _ => false,
    }
}

/// 確かめた結果
enum Found {
    /// 新しい版がある（まだ落としていない）
    New(Box<UpdateInfo>),
    /// 新しい版を前に落としてあり、まだ入れ替えていない
    Downloaded(Box<UpdateInfo>),
    /// 今の版が最新
    Latest,
    /// 確かめられなかった（通信できない、GitHub が答えない）
    Failed,
    /// Setup.exe で入れていないので確かめられない
    NotInstalled,
}

/// 新しい版を確かめる（別のスレッドで動く）
fn check() -> Found {
    if let Some(v) = fake_version() {
        // 自分で確かめたときの「確認中」が見えるように、少し待つ
        thread::sleep(std::time::Duration::from_millis(800));
        let newer = match (numbers(&v), numbers(crate::version::CURRENT)) {
            (Some(to), Some(now)) => to > now,
            _ => true,
        };
        if !newer {
            return Found::Latest;
        }
        let mut info = UpdateInfo::default();
        info.TargetFullRelease.Version = v;
        info.TargetFullRelease.NotesMarkdown = whats_new::sample();
        return Found::New(Box::new(info));
    }
    let Some(m) = manager() else {
        return Found::NotInstalled;
    };
    let pending = m.get_update_pending_restart().map(|asset| {
        Box::new(UpdateInfo {
            TargetFullRelease: asset,
            ..UpdateInfo::default()
        })
    });
    match m.check_for_updates() {
        Ok(UpdateCheck::UpdateAvailable(info)) => {
            let version = &info.TargetFullRelease.Version;
            log::info!("an update to {version} is available");
            if pending.is_some_and(|p| &p.TargetFullRelease.Version == version) {
                Found::Downloaded(info)
            } else {
                Found::New(info)
            }
        }
        Ok(_) => {
            log::info!("{} is the latest", m.get_current_version_as_string());
            pending.map_or(Found::Latest, Found::Downloaded)
        }
        Err(e) => {
            log::warn!("cannot check for updates: {e}");
            pending.map_or(Found::Failed, Found::Downloaded)
        }
    }
}

/// 名前を付けたスレッドで動かす。動かせなければ記録に残して false
pub(crate) fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> bool {
    match thread::Builder::new().name(name.to_owned()).spawn(f) {
        Ok(_) => true,
        Err(e) => {
            log::warn!("cannot start the {name} thread: {e}");
            false
        }
    }
}

/// 画面に出す更新のようす
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    /// 出すものが無い（確かめない、確かめている途中、新しい版が無い、小さな更新で知らせない、Setup.exe で入れていない）
    #[default]
    Idle,
    /// 新しい版がある（まだ落としていない）
    Available(String),
    /// 落としている（0〜100 %）
    Downloading { version: String, percent: u8 },
    /// 落とし終えた。再起動するか、終えたときに入れ替える
    Ready(String),
    /// 落とせなかった（もう一度落とせる）
    Failed(String),
}

impl Status {
    /// 新しい版の番号（出すものが無ければ None）
    pub fn version(&self) -> Option<&str> {
        match self {
            Status::Idle => None,
            Status::Available(v)
            | Status::Downloading { version: v, .. }
            | Status::Ready(v)
            | Status::Failed(v) => Some(v),
        }
    }
}

/// 設定の「アップデートを確認」で自分で確かめた結果
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Asked {
    /// この起動ではまだ自分で確かめていない
    #[default]
    No,
    /// 確かめている
    Checking,
    /// 新しい版が見つかった（または前に落としてあった）。行は新しい版の行になる
    Found,
    /// 今の版が最新だった
    Latest,
    /// 確かめられなかった
    Failed,
    /// Setup.exe で入れていないので確かめられない
    NotInstalled,
}

/// 設定の「アップデートを確認」の行に出すもの
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct View {
    pub status: Status,
    pub asked: Asked,
}

/// 落とし終えた、落とせなかったなど、画面に一度だけ知らせること
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Ready(String),
    Failed(String),
}

/// 別のスレッドでしていること
enum Job {
    Check(Receiver<Found>),
    Download {
        progress: Receiver<i16>,
        done: Receiver<bool>,
    },
}

/// 更新の係。起動したときに確かめ、頼まれたら落とし、終わるときか再起動で入れ替える
pub struct Updater {
    mode: UpdateMode,
    /// 小さな更新（z だけが上がる）も知らせる
    small: bool,
    status: Status,
    /// 確かめて見つけた新しい版（落とすのと、変更点を見せるのに使う。小さな更新で知らせていないときも持っておく）
    info: Option<Box<UpdateInfo>>,
    job: Option<Job>,
    /// この起動で確かめ始めた
    checked: bool,
    /// 自分で確かめた結果（「アップデートを確認」を選んでいなければ [`Asked::No`]）
    asked: Asked,
    /// 「再起動して入れ替える」を選んだ
    restart: bool,
}

impl Updater {
    /// `mode` が「確かめない」でなければ、新しい版を確かめ始める。`small` は小さな更新も知らせるか
    pub fn start(mode: UpdateMode, small: bool) -> Self {
        let mut u = Self {
            mode,
            small,
            status: Status::Idle,
            info: None,
            job: None,
            checked: false,
            asked: Asked::No,
            restart: false,
        };
        if mode == UpdateMode::Off {
            log::info!("update check is OFF");
        } else {
            u.check();
        }
        u
    }

    fn check(&mut self) {
        self.checked = true;
        let (tx, rx) = mpsc::channel();
        if spawn("update-check", move || {
            let _ = tx.send(check());
        }) {
            self.job = Some(Job::Check(rx));
        }
    }

    /// 見つけてある新しい版を知らせるか（自分で確かめたとき、小さな更新も知らせるとき、大きな更新のとき）
    fn shows(&self, version: &str) -> bool {
        self.asked != Asked::No || self.small || !is_small_update(crate::version::CURRENT, version)
    }

    /// 見つけてある新しい版を、知らせるかどうかに合わせて出すか隠す（落としている途中や落としたあとは変えない）。
    /// 出して「自動」なら落とし始める
    fn show_found(&mut self) {
        if !matches!(self.status, Status::Idle | Status::Available(_)) {
            return;
        }
        let found = self
            .info
            .as_ref()
            .map(|i| i.TargetFullRelease.Version.clone());
        match found {
            Some(v) if self.mode != UpdateMode::Off || self.asked != Asked::No => {
                if self.shows(&v) {
                    self.status = Status::Available(v);
                    if self.mode == UpdateMode::Auto {
                        self.download();
                    }
                } else {
                    log::info!("{v} is a small update; not shown (Include Small Updates is OFF)");
                    self.status = Status::Idle;
                }
            }
            _ => self.status = Status::Idle,
        }
    }

    /// 設定の「小さなアップデートも知らせる」を変えた。見つけてある小さな更新を出すか隠す
    pub fn set_small(&mut self, small: bool) {
        self.small = small;
        self.show_found();
    }

    /// 設定の「アップデートを確認」を選んだ。小さな更新も含めて、最新の版を確かめ始める
    /// （落としている途中、落とし終えたあとは何もしない）。始めたら true
    pub fn check_now(&mut self) -> bool {
        if matches!(self.status, Status::Downloading { .. } | Status::Ready(_))
            || self.asked == Asked::Checking
        {
            return false;
        }
        log::info!("checking for updates (asked)");
        self.asked = Asked::Checking;
        // 起動したときの確認がまだ終わっていなければ、その結果を待つ
        if !matches!(self.job, Some(Job::Check(_))) {
            self.check();
        }
        true
    }

    /// 設定の画面に出すもの
    pub fn view(&self) -> View {
        View {
            status: self.status.clone(),
            asked: self.asked,
        }
    }

    /// 設定の「更新」を変えた。確かめていなければ確かめ、「自動」なら見つけてある版を落とし始める。
    /// 「確かめない」にしたら、まだ落としていない新しい版の知らせを消す
    pub fn set_mode(&mut self, mode: UpdateMode) {
        self.mode = mode;
        match mode {
            UpdateMode::Off => {
                // 自分で確かめて見つけたものは残す
                if self.asked == Asked::No {
                    if let Status::Available(_) | Status::Failed(_) = self.status {
                        self.status = Status::Idle;
                    }
                    if let Some(Job::Check(_)) = self.job {
                        self.job = None;
                    }
                }
            }
            UpdateMode::Notify | UpdateMode::Auto => {
                if !self.checked {
                    self.check();
                } else {
                    self.show_found();
                }
            }
        }
    }

    /// 別のスレッドからの知らせを受け取る。毎フレーム呼ぶ
    pub fn poll(&mut self) -> Option<Event> {
        match self.job.as_ref()? {
            Job::Check(rx) => match rx.try_recv() {
                Ok(found) => {
                    self.job = None;
                    if self.asked == Asked::Checking {
                        self.asked = match &found {
                            Found::New(_) | Found::Downloaded(_) => Asked::Found,
                            Found::Latest => Asked::Latest,
                            Found::Failed => Asked::Failed,
                            Found::NotInstalled => Asked::NotInstalled,
                        };
                    }
                    match found {
                        Found::New(info) => self.info = Some(info),
                        Found::Downloaded(info) => {
                            self.status = Status::Ready(info.TargetFullRelease.Version.clone());
                            self.info = Some(info);
                        }
                        Found::Latest | Found::Failed | Found::NotInstalled => {}
                    }
                    self.show_found();
                    None
                }
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    if self.asked == Asked::Checking {
                        self.asked = Asked::Failed;
                    }
                    None
                }
                Err(TryRecvError::Empty) => None,
            },
            Job::Download { progress, done } => {
                let mut percent = None;
                while let Ok(p) = progress.try_recv() {
                    percent = Some(p);
                }
                if let (Some(p), Status::Downloading { percent: now, .. }) =
                    (percent, &mut self.status)
                {
                    *now = (*now).max(p.clamp(0, 100) as u8);
                }
                let ok = match done.try_recv() {
                    Ok(ok) => ok,
                    Err(TryRecvError::Disconnected) => false,
                    Err(TryRecvError::Empty) => return None,
                };
                self.job = None;
                let version = self.status.version().unwrap_or_default().to_owned();
                if ok {
                    self.status = Status::Ready(version.clone());
                    Some(Event::Ready(version))
                } else {
                    self.status = Status::Failed(version.clone());
                    Some(Event::Failed(version))
                }
            }
        }
    }

    /// 今のようす
    pub fn status(&self) -> &Status {
        &self.status
    }

    /// 見つけてある新しい版の変更点（新しい順。書いてなければ空）
    pub fn notes(&self) -> Vec<Notes> {
        self.info
            .as_deref()
            .map(whats_new::of_update)
            .unwrap_or_default()
    }

    /// 見つけてある新しい版を落とし始める（落とせなかったあとなら、もう一度）。始めたら true
    pub fn download(&mut self) -> bool {
        if !matches!(self.status, Status::Available(_) | Status::Failed(_)) {
            return false;
        }
        let Some(info) = self.info.clone() else {
            return false;
        };
        let version = info.TargetFullRelease.Version.clone();
        let (ptx, progress) = mpsc::channel();
        let (dtx, done) = mpsc::channel();
        let started = spawn("update-download", move || {
            if fake_version().is_some() {
                let _ = dtx.send(fake_download(&version, &ptx));
                return;
            }
            let ok = manager().is_some_and(|m| {
                log::info!("downloading the update to {version}");
                match m.download_updates(&info, Some(ptx)) {
                    Ok(()) => {
                        log::info!("downloaded the update to {version}");
                        true
                    }
                    Err(e) => {
                        log::warn!("cannot download the update to {version}: {e}");
                        false
                    }
                }
            });
            let _ = dtx.send(ok);
        });
        if !started {
            return false;
        }
        let version = self.status.version().unwrap_or_default().to_owned();
        self.status = Status::Downloading {
            version,
            percent: 0,
        };
        self.job = Some(Job::Download { progress, done });
        true
    }

    /// アプリを終えたときに入れ替える版（落とし終えていて、「確かめない」でないか、自分で確かめたとき）
    pub fn pending_on_exit(&self) -> Option<&str> {
        match &self.status {
            Status::Ready(v) if self.applies_on_exit() => Some(v),
            _ => None,
        }
    }

    /// 終えたときに入れ替えてよいか。「確かめない」なら、自分で確かめたときか再起動を選んだときだけ
    fn applies_on_exit(&self) -> bool {
        self.mode != UpdateMode::Off || self.restart || self.asked != Asked::No
    }

    /// 「再起動して入れ替える」を選んだ。落とし終えていれば、その版を返す（呼んだ側がアプリを終える）
    pub fn request_restart(&mut self) -> Option<String> {
        let Status::Ready(v) = &self.status else {
            return None;
        };
        self.restart = true;
        Some(v.clone())
    }

    /// アプリを終える直前に呼ぶ。落としてある新しい版があれば、このアプリが終わったあとに入れ替える
    /// （「再起動して入れ替える」を選んでいれば、入れ替えたあと起動し直す）。前に落としたまま入れ替えられなかった版
    /// （落ちた、強制終了した）もここで入れる。「確かめない」なら、自分で確かめたときか再起動を選んだときのほかは何もしない
    pub fn apply_on_exit(&mut self) {
        if !self.applies_on_exit() {
            return;
        }
        let Some(m) = manager() else {
            return;
        };
        let Some(asset) = m.get_update_pending_restart() else {
            return;
        };
        let restart_args: [&str; 0] = [];
        // 自分で選んだ再起動なら、入れ替えられなかったときに Velopack の知らせを出す
        let silent = !self.restart;
        match m.wait_exit_then_apply_updates(&asset, silent, self.restart, restart_args) {
            Ok(()) => log::info!(
                "{} will be installed after exit (restart: {})",
                asset.Version,
                self.restart
            ),
            Err(e) => log::warn!("cannot install the update to {}: {e}", asset.Version),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn updater(status: Status) -> Updater {
        Updater {
            mode: UpdateMode::Notify,
            small: false,
            status,
            info: None,
            job: None,
            checked: true,
            asked: Asked::No,
            restart: false,
        }
    }

    /// 確かめ終えたことにする（`found` を確かめた結果として受け取る）
    fn checked(u: &mut Updater, found: Found) {
        let (tx, rx) = mpsc::channel();
        u.job = Some(Job::Check(rx));
        tx.send(found).unwrap();
        assert_eq!(u.poll(), None);
        assert!(u.job.is_none());
    }

    fn info(version: &str) -> Box<UpdateInfo> {
        let mut info = UpdateInfo::default();
        info.TargetFullRelease.Version = version.to_owned();
        info.TargetFullRelease.NotesMarkdown = whats_new::sample();
        Box::new(info)
    }

    fn found(version: &str) -> Found {
        Found::New(info(version))
    }

    /// 今の版から x.y.z のどれかを上げた版
    fn bump(major: u64, minor: u64, patch: u64) -> String {
        let (x, y, z) = numbers(crate::version::CURRENT).unwrap();
        if major > 0 {
            format!("{}.0.0", x + major)
        } else if minor > 0 {
            format!("{x}.{}.0", y + minor)
        } else {
            format!("{x}.{y}.{}", z + patch)
        }
    }

    #[test]
    fn updates_come_from_this_repository() {
        assert_eq!(REPO, "https://github.com/check5004/DTXManiaST");
    }

    #[test]
    fn mode_names_round_trip() {
        for m in UpdateMode::ALL {
            assert_eq!(UpdateMode::from_name(m.name()), Some(m));
        }
        assert_eq!(UpdateMode::from_name("?"), None);
        assert_eq!(UpdateMode::default(), UpdateMode::Notify);
    }

    #[test]
    fn nothing_is_checked_when_off() {
        let mut u = Updater::start(UpdateMode::Off, false);
        assert!(u.job.is_none());
        assert!(!u.checked);
        assert_eq!(u.poll(), None);
        assert_eq!(u.status(), &Status::Idle);
    }

    #[test]
    fn a_found_update_waits_for_the_player() {
        let (tx, rx) = mpsc::channel();
        let mut u = updater(Status::Idle);
        u.job = Some(Job::Check(rx));
        assert_eq!(u.poll(), None);
        tx.send(Found::Downloaded(info("0.6.0"))).unwrap();
        assert_eq!(u.poll(), None);
        assert_eq!(u.status(), &Status::Ready("0.6.0".to_owned()));
        assert!(u.job.is_none());
        // 前に落としてあったものも、入れる前に変更点を読める
        assert_eq!(u.notes().len(), 1);
    }

    #[test]
    fn download_progress_and_finish_are_reported() {
        let (ptx, progress) = mpsc::channel();
        let (dtx, done) = mpsc::channel();
        let mut u = updater(Status::Downloading {
            version: "0.6.0".to_owned(),
            percent: 0,
        });
        u.job = Some(Job::Download { progress, done });
        ptx.send(5).unwrap();
        ptx.send(40).unwrap();
        assert_eq!(u.poll(), None);
        assert_eq!(
            u.status(),
            &Status::Downloading {
                version: "0.6.0".to_owned(),
                percent: 40
            }
        );
        // 差分から全体に切り替えて 0 に戻っても、出す % は戻さない
        ptx.send(0).unwrap();
        assert_eq!(u.poll(), None);
        assert!(matches!(
            u.status(),
            Status::Downloading { percent: 40, .. }
        ));
        dtx.send(true).unwrap();
        assert_eq!(u.poll(), Some(Event::Ready("0.6.0".to_owned())));
        assert_eq!(u.status(), &Status::Ready("0.6.0".to_owned()));
        assert_eq!(u.request_restart(), Some("0.6.0".to_owned()));
        assert!(u.restart);
    }

    #[test]
    fn a_failed_download_can_be_retried() {
        let (_ptx, progress) = mpsc::channel();
        let (dtx, done) = mpsc::channel();
        let mut u = updater(Status::Downloading {
            version: "0.6.0".to_owned(),
            percent: 10,
        });
        u.job = Some(Job::Download { progress, done });
        drop(dtx);
        assert_eq!(u.poll(), Some(Event::Failed("0.6.0".to_owned())));
        assert_eq!(u.status(), &Status::Failed("0.6.0".to_owned()));
        // 再起動は落とし終えたときだけ
        assert_eq!(u.request_restart(), None);
    }

    #[test]
    fn turning_off_hides_an_update_not_yet_downloaded() {
        let mut u = updater(Status::Available("0.6.0".to_owned()));
        u.set_mode(UpdateMode::Off);
        assert_eq!(u.status(), &Status::Idle);
        let mut u = updater(Status::Ready("0.6.0".to_owned()));
        u.set_mode(UpdateMode::Off);
        assert_eq!(u.status(), &Status::Ready("0.6.0".to_owned()));
    }

    #[test]
    fn versions_are_read_as_three_numbers() {
        assert_eq!(numbers("0.15.3"), Some((0, 15, 3)));
        assert_eq!(numbers("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(numbers("1.2"), Some((1, 2, 0)));
        assert_eq!(numbers("0.16.0-beta.1"), Some((0, 16, 0)));
        assert_eq!(numbers("1.2.3.4"), None);
        assert_eq!(numbers("abc"), None);
        assert_eq!(numbers(""), None);
    }

    #[test]
    fn only_a_last_number_change_is_small() {
        assert!(is_small_update("0.15.3", "0.15.4"));
        assert!(is_small_update("0.15.3", "0.15.10"));
        // x か y が上がるのは大きな更新（z が何であっても）
        assert!(!is_small_update("0.15.3", "0.16.0"));
        assert!(!is_small_update("0.15.3", "0.16.2"));
        assert!(!is_small_update("0.15.3", "1.0.0"));
        // 読めない版は知らせる側へ
        assert!(!is_small_update("0.15.3", "next"));
        assert!(!is_small_update("?", "0.15.4"));
    }

    #[test]
    fn a_small_update_is_not_shown_by_default() {
        let mut u = updater(Status::Idle);
        checked(&mut u, found(&bump(0, 0, 1)));
        assert_eq!(u.status(), &Status::Idle);
        // 持っておいて、設定で ON にしたら出す。OFF に戻したら隠す
        u.set_small(true);
        assert_eq!(u.status(), &Status::Available(bump(0, 0, 1)));
        u.set_small(false);
        assert_eq!(u.status(), &Status::Idle);
    }

    #[test]
    fn a_bigger_update_is_shown_by_default() {
        for v in [bump(0, 1, 0), bump(1, 0, 0)] {
            let mut u = updater(Status::Idle);
            checked(&mut u, found(&v));
            assert_eq!(u.status(), &Status::Available(v.clone()));
            // 小さな更新を知らせない設定でも隠さない
            u.set_small(false);
            assert_eq!(u.status(), &Status::Available(v));
        }
    }

    #[test]
    fn small_updates_are_shown_when_turned_on() {
        let mut u = updater(Status::Idle);
        u.small = true;
        checked(&mut u, found(&bump(0, 0, 1)));
        assert_eq!(u.status(), &Status::Available(bump(0, 0, 1)));
    }

    #[test]
    fn checking_yourself_finds_small_updates_too() {
        let mut u = updater(Status::Idle);
        assert!(u.check_now());
        assert_eq!(u.asked, Asked::Checking);
        // 確かめている間にもう一度選んでも、2 つ目は始めない
        assert!(!u.check_now());
        checked(&mut u, found(&bump(0, 0, 1)));
        assert_eq!(u.asked, Asked::Found);
        assert_eq!(u.status(), &Status::Available(bump(0, 0, 1)));
        // 自分で見つけたものは、小さな更新を知らせない設定でも出したまま
        u.set_small(false);
        assert_eq!(u.status(), &Status::Available(bump(0, 0, 1)));
    }

    #[test]
    fn checking_yourself_reports_the_latest_and_failures() {
        for (f, want) in [
            (Found::Latest, Asked::Latest),
            (Found::Failed, Asked::Failed),
            (Found::NotInstalled, Asked::NotInstalled),
        ] {
            let mut u = updater(Status::Idle);
            assert!(u.check_now());
            checked(&mut u, f);
            assert_eq!(u.asked, want);
            assert_eq!(u.status(), &Status::Idle);
            // もう一度確かめられる
            assert!(u.check_now());
        }
        // 起動したときの確認の結果は、自分で確かめた結果にしない
        let mut u = updater(Status::Idle);
        checked(&mut u, Found::Latest);
        assert_eq!(u.asked, Asked::No);
    }

    #[test]
    fn checking_yourself_waits_for_the_startup_check() {
        let (tx, rx) = mpsc::channel();
        let mut u = updater(Status::Idle);
        u.job = Some(Job::Check(rx));
        assert!(u.check_now());
        assert!(matches!(u.job, Some(Job::Check(_))));
        tx.send(found(&bump(0, 0, 1))).unwrap();
        assert_eq!(u.poll(), None);
        assert_eq!(u.status(), &Status::Available(bump(0, 0, 1)));
    }

    #[test]
    fn nothing_to_check_while_downloading_or_downloaded() {
        let mut u = updater(Status::Downloading {
            version: "9.0.0".to_owned(),
            percent: 10,
        });
        assert!(!u.check_now());
        let mut u = updater(Status::Ready("9.0.0".to_owned()));
        assert!(!u.check_now());
        assert_eq!(u.asked, Asked::No);
    }

    #[test]
    fn an_update_found_yourself_is_installed_on_exit_even_when_off() {
        let mut u = updater(Status::Ready("9.0.0".to_owned()));
        u.mode = UpdateMode::Off;
        assert_eq!(u.pending_on_exit(), None);
        u.asked = Asked::Found;
        assert_eq!(u.pending_on_exit(), Some("9.0.0"));
        // 「確かめない」にしても、自分で見つけた新しい版の知らせは残す
        let mut u = updater(Status::Available("9.0.0".to_owned()));
        u.asked = Asked::Found;
        u.set_mode(UpdateMode::Off);
        assert_eq!(u.status(), &Status::Available("9.0.0".to_owned()));
    }
}
