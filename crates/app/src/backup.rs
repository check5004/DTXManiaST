//! 記録と設定のバックアップ。
//!
//! 起動したとき、記録（records.sqlite）を開く前に、その日にまだ取っていないか、前回のバックアップと違う
//! バージョンで起動したら（アップデートで記録の形を書き換える前に）、記録と設定のファイル（*.toml）を
//! 記録のフォルダの `backups\<日時>_v<バージョン>` に写す。新しいほうから [`KEEP`] 個だけ残す。
//! 記録は `VACUUM INTO` で写すので、前回の書きかけの分も含めて 1 つのファイルになる。
//!
//! 戻すとき（バックアップから戻す・書き出した ZIP を読み込む）は、記録を開いたままでは書き換えられないので、
//! 印のファイルを残してアプリを起動し直し、次の起動で設定を読む前に [`apply_pending`] で戻す。
//! 戻す前の状態も、いつものバックアップと同じ形で残す（戻したあとでも元に戻せるように）。

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// 残すバックアップの数
pub const KEEP: usize = 10;
/// バックアップを置くフォルダ（記録のフォルダの中）
pub const DIR: &str = "backups";
/// 記録のファイルの名前
const RECORDS: &str = "records.sqlite";
/// 次の起動で戻すフォルダを書いておく印（記録のフォルダの中）
const PENDING: &str = "restore-pending.txt";
/// 読み込んだ ZIP を広げておくフォルダ（記録のフォルダの中。戻したら消す）
const STAGING: &str = "import-staging";
/// 書き出す ZIP に入れる説明
const NOTE: &str = "DTXManiaST-backup.txt";

/// 起動時のバックアップ。取ったらそのフォルダを返す
pub fn on_start() -> Option<PathBuf> {
    let data = crate::app_dirs::data()?;
    let config = crate::app_dirs::config()?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    let started = std::time::Instant::now();
    match run(&data, &config, &stamp, crate::version::CURRENT) {
        Ok(Some(dir)) => {
            log::info!(
                "backup: {} ({} ms)",
                dir.display(),
                started.elapsed().as_millis()
            );
            Some(dir)
        }
        Ok(None) => None,
        Err(e) => {
            log::warn!("backup failed: {e:#}");
            None
        }
    }
}

/// 今すぐ取る（前のバージョンに戻す前など）。その日に取っていても取る。取ったらそのフォルダを返す
pub fn take_now() -> Option<PathBuf> {
    let data = crate::app_dirs::data()?;
    let config = crate::app_dirs::config()?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    match take(&data, &config, &stamp, crate::version::CURRENT) {
        Ok(dir) => {
            prune(&data.join(DIR), KEEP);
            if let Some(d) = &dir {
                log::info!("backup: {}", d.display());
            }
            dir
        }
        Err(e) => {
            log::warn!("backup failed: {e:#}");
            None
        }
    }
}

/// `data` の記録と `config` の設定を、要るなら `data\backups\<stamp>_v<version>` に写す。
/// `stamp` は `YYYY-MM-DD_HHMMSS`（並べると古い順になる）
fn run(data: &Path, config: &Path, stamp: &str, version: &str) -> Result<Option<PathBuf>> {
    let existing = list(&data.join(DIR));
    if let Some(last) = existing.last()
        && last.day == stamp[..10]
        && last.version == version
    {
        return Ok(None);
    }
    let dir = take(data, config, stamp, version)?;
    prune(&data.join(DIR), KEEP);
    Ok(dir)
}

/// いつでも写す（写すものが無ければ None）。古いものを消すのは呼ぶ側
fn take(data: &Path, config: &Path, stamp: &str, version: &str) -> Result<Option<PathBuf>> {
    let root = data.join(DIR);
    let records = data.join(RECORDS);
    let tomls = toml_files(config);
    if !records.is_file() && tomls.is_empty() {
        // 初めての起動。写すものが無い
        return Ok(None);
    }
    let mut dir = root.join(format!("{stamp}_v{version}"));
    if dir.exists() {
        // 同じ秒にもう取っていた（戻す直前など）
        dir = root.join(format!("{stamp}_v{version}-2"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    let copied = copy_into(&dir, &records, &tomls);
    if let Err(e) = copied {
        // 半端なバックアップは残さない
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(Some(dir))
}

fn copy_into(dir: &Path, records: &Path, tomls: &[PathBuf]) -> Result<()> {
    if records.is_file() {
        records::backup_file(records, &dir.join(RECORDS))
            .with_context(|| records.display().to_string())?;
    }
    for f in tomls {
        if let Some(name) = f.file_name() {
            std::fs::copy(f, dir.join(name)).with_context(|| f.display().to_string())?;
        }
    }
    Ok(())
}

/// 設定のフォルダの *.toml（設定、音源のキットの名前など）。音源の書き戻しの記録（[`crate::module_link::is_journal_file`]）は
/// 入れない。記録は今の音源の値を書き戻すためのもので、古い記録を戻すと、古い値を音源に書いてしまう。
/// 前のバージョンのバックアップには入っているので、戻すときもここで外す
fn toml_files(config: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(config) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "toml"))
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(crate::module_link::is_journal_file)
        })
        .collect();
    v.sort();
    v
}

/// バックアップ 1 つ
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    /// `YYYY-MM-DD`
    day: String,
    /// `HHMMSS`
    time: String,
    version: String,
}

/// フォルダの名前を読む（`YYYY-MM-DD_HHMMSS_vX.Y.Z`。ほかの名前は数えない）
fn parse(name: &str) -> Option<Entry> {
    let (stamp, version) = name.split_once("_v")?;
    let (day, time) = stamp.split_once('_')?;
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let ymd: Vec<&str> = day.split('-').collect();
    let ok = ymd.len() == 3
        && digits(ymd[0], 4)
        && digits(ymd[1], 2)
        && digits(ymd[2], 2)
        && digits(time, 6)
        && !version.is_empty();
    ok.then(|| Entry {
        name: name.to_owned(),
        day: day.to_owned(),
        time: time.to_owned(),
        version: version.to_owned(),
    })
}

/// 古い順のバックアップ
fn list(root: &Path) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut v: Vec<Entry> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| parse(&e.file_name().to_string_lossy()))
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// 新しいほうから `keep` 個を残して消す
fn prune(root: &Path, keep: usize) {
    let all = list(root);
    let extra = all.len().saturating_sub(keep);
    for e in &all[..extra] {
        let p = root.join(&e.name);
        if let Err(err) = std::fs::remove_dir_all(&p) {
            log::warn!("backup: could not remove {}: {err}", p.display());
        }
    }
}

/// 設定の画面に出すバックアップ 1 つ
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub dir: PathBuf,
    /// `MM/DD HH:MM`
    pub when: String,
    /// `0.19.0`（`-2` などの印は除く）
    pub version: String,
}

/// 今あるバックアップ（新しい順）
pub fn items() -> Vec<Item> {
    crate::app_dirs::data().map_or_else(Vec::new, |d| items_in(&d.join(DIR)))
}

fn items_in(root: &Path) -> Vec<Item> {
    list(root)
        .into_iter()
        .rev()
        .map(|e| Item {
            dir: root.join(&e.name),
            when: format!(
                "{}/{} {}:{}",
                &e.day[5..7],
                &e.day[8..10],
                &e.time[..2],
                &e.time[2..4]
            ),
            version: e.version.split('-').next().unwrap_or("").to_owned(),
        })
        .collect()
}

/// 次の起動で `src`（バックアップか、読み込んだ ZIP を広げたフォルダ）の記録と設定に戻すよう印を残す
pub fn request_restore(src: &Path) -> Result<()> {
    let data = crate::app_dirs::data().context("no data folder")?;
    request_in(&data, src)
}

fn request_in(data: &Path, src: &Path) -> Result<()> {
    if !has_backup(src) {
        bail!("no records or settings in {}", src.display());
    }
    std::fs::create_dir_all(data)?;
    let text = src.to_str().context("the folder name is not UTF-8")?;
    std::fs::write(data.join(PENDING), text)?;
    Ok(())
}

/// 記録か設定が入っているか
fn has_backup(dir: &Path) -> bool {
    dir.join(RECORDS).is_file() || !toml_files(dir).is_empty()
}

/// 起動したとき（設定を読む前）に、印があれば記録と設定を戻す。戻したら、戻した元のフォルダを返す
pub fn apply_pending() -> Option<PathBuf> {
    let data = crate::app_dirs::data()?;
    let config = crate::app_dirs::config()?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    match apply_in(&data, &config, &stamp, crate::version::CURRENT) {
        Ok(Some(src)) => {
            log::info!("backup: restored from {}", src.display());
            Some(src)
        }
        Ok(None) => None,
        Err(e) => {
            log::warn!("backup: could not restore: {e:#}");
            None
        }
    }
}

fn apply_in(data: &Path, config: &Path, stamp: &str, version: &str) -> Result<Option<PathBuf>> {
    let marker = data.join(PENDING);
    let Ok(text) = std::fs::read_to_string(&marker) else {
        return Ok(None);
    };
    // 戻せなくても、毎回の起動でやり直さないよう印は先に消す
    std::fs::remove_file(&marker)?;
    let src = PathBuf::from(text.trim());
    if !has_backup(&src) {
        bail!("no records or settings in {}", src.display());
    }
    // 今の状態を残してから戻す（古いバックアップを消すのは戻したあと。戻す元を先に消さないように）
    let before = take(data, config, stamp, version)?;
    let records = src.join(RECORDS);
    if records.is_file() {
        let dest = data.join(RECORDS);
        let tmp = data.join("records.sqlite.restore");
        std::fs::copy(&records, &tmp).with_context(|| records.display().to_string())?;
        // 前の記録の書きかけ（WAL）を新しい記録に重ねないよう消す
        for ext in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(data.join(format!("{RECORDS}{ext}")));
        }
        std::fs::rename(&tmp, &dest).with_context(|| dest.display().to_string())?;
    }
    std::fs::create_dir_all(config)?;
    for f in toml_files(&src) {
        if let Some(name) = f.file_name() {
            std::fs::copy(&f, config.join(name)).with_context(|| f.display().to_string())?;
        }
    }
    if src.starts_with(data.join(STAGING)) {
        let _ = std::fs::remove_dir_all(data.join(STAGING));
    }
    if let Some(b) = before {
        log::info!("backup: kept the state before restoring in {}", b.display());
    }
    prune(&data.join(DIR), KEEP);
    Ok(Some(src))
}

/// 記録と設定を 1 つの ZIP に書き出す
pub fn export(dest: &Path) -> Result<()> {
    let data = crate::app_dirs::data().context("no data folder")?;
    let config = crate::app_dirs::config().context("no settings folder")?;
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    export_in(&data, &config, dest, crate::version::CURRENT, &now)
}

fn export_in(data: &Path, config: &Path, dest: &Path, version: &str, now: &str) -> Result<()> {
    let records = data.join(RECORDS);
    let tomls = toml_files(config);
    if !records.is_file() && tomls.is_empty() {
        bail!("nothing to export");
    }
    let tmp = data.join("records.sqlite.export");
    let _ = std::fs::remove_file(&tmp);
    let result = (|| -> Result<()> {
        let file = std::fs::File::create(dest).with_context(|| dest.display().to_string())?;
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        if records.is_file() {
            records::backup_file(&records, &tmp)?;
            zip.start_file(RECORDS, opts)?;
            std::io::copy(&mut std::fs::File::open(&tmp)?, &mut zip)?;
        }
        for f in &tomls {
            let Some(name) = f.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            zip.start_file(name, opts)?;
            zip.write_all(&std::fs::read(f)?)?;
        }
        zip.start_file(NOTE, opts)?;
        zip.write_all(
            format!(
                "DTXManiaST {version} records and settings ({now}).\r\n\
                 Open Config > General > Import Records & Settings to load them.\r\n\r\n\
                 DTXManiaST {version} の記録と設定（{now}）。\r\n\
                 設定 > 全般 >「記録と設定を読み込む」で読み込めます。\r\n"
            )
            .as_bytes(),
        )?;
        zip.finish()?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&tmp);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

/// 書き出した ZIP を記録のフォルダに広げる（記録と設定のファイルだけ）。広げたフォルダを返す
pub fn stage_import(zip_path: &Path) -> Result<PathBuf> {
    let data = crate::app_dirs::data().context("no data folder")?;
    stage_in(&data, zip_path)
}

fn stage_in(data: &Path, zip_path: &Path) -> Result<PathBuf> {
    let file = std::fs::File::open(zip_path).with_context(|| zip_path.display().to_string())?;
    let mut zip = zip::ZipArchive::new(file)?;
    let dir = data.join(STAGING);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let mut found = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name().to_owned();
        // フォルダの中のものや、記録と設定でないものは使わない
        let ok = entry.is_file()
            && !name.contains(['/', '\\'])
            && (name == RECORDS || name.ends_with(".toml"))
            && !crate::module_link::is_journal_file(&name);
        if !ok {
            continue;
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        std::fs::write(dir.join(&name), buf)?;
        found += 1;
    }
    if found == 0 {
        let _ = std::fs::remove_dir_all(&dir);
        bail!("not a DTXManiaST backup");
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("st-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(root: &Path) -> Vec<String> {
        list(root).into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn reads_only_its_own_folder_names() {
        let e = parse("2026-12-03_171500_v0.19.0").unwrap();
        assert_eq!(e.day, "2026-12-03");
        assert_eq!(e.version, "0.19.0");
        assert!(parse("2026-12-03_171500").is_none());
        assert!(parse("my backup").is_none());
        assert!(parse("2026-12-3_171500_v0.19.0").is_none());
    }

    #[test]
    fn nothing_to_copy_on_the_first_start() {
        let d = temp("first");
        assert_eq!(run(&d, &d, "2026-12-03_171500", "0.19.0").unwrap(), None);
        assert!(!d.join(DIR).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn once_a_day_and_again_when_the_version_changes() {
        let d = temp("daily");
        std::fs::write(d.join("config.toml"), "level = 1\n").unwrap();
        std::fs::write(d.join("v51_kits.toml"), "names = []\n").unwrap();
        std::fs::write(d.join("module_restore.toml"), "x = 1\n").unwrap();
        std::fs::write(d.join("dtxmaniast.log"), "log").unwrap();
        records::Records::open(&d.join(RECORDS)).unwrap();

        let first = run(&d, &d, "2026-12-03_090000", "0.19.0").unwrap().unwrap();
        assert!(first.join(RECORDS).is_file());
        assert!(first.join("config.toml").is_file());
        assert!(first.join("v51_kits.toml").is_file());
        assert!(
            !first.join("module_restore.toml").exists(),
            "音源の書き戻しの記録は写さない"
        );
        assert!(!first.join("dtxmaniast.log").exists(), "ログは写さない");
        // 同じ日・同じバージョンなら取らない
        assert_eq!(run(&d, &d, "2026-12-03_210000", "0.19.0").unwrap(), None);
        // アップデートしたら同じ日でも取る
        assert!(
            run(&d, &d, "2026-12-03_220000", "0.20.0")
                .unwrap()
                .is_some()
        );
        // 次の日も取る
        assert!(
            run(&d, &d, "2026-12-04_080000", "0.20.0")
                .unwrap()
                .is_some()
        );
        assert_eq!(
            names(&d.join(DIR)),
            [
                "2026-12-03_090000_v0.19.0",
                "2026-12-03_220000_v0.20.0",
                "2026-12-04_080000_v0.20.0"
            ]
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn keeps_only_the_newest() {
        let d = temp("prune");
        std::fs::write(d.join("config.toml"), "level = 1\n").unwrap();
        let root = d.join(DIR);
        // 自分で置いたフォルダは消さない
        std::fs::create_dir_all(root.join("keep me")).unwrap();
        for day in 1..=12 {
            run(&d, &d, &format!("2026-11-{day:02}_120000"), "0.19.0").unwrap();
        }
        let left = names(&root);
        assert_eq!(left.len(), KEEP);
        assert_eq!(left.first().unwrap(), "2026-11-03_120000_v0.19.0");
        assert_eq!(left.last().unwrap(), "2026-11-12_120000_v0.19.0");
        assert!(root.join("keep me").is_dir());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn restores_on_the_next_start_and_keeps_the_state_before() {
        let d = temp("restore");
        std::fs::write(d.join("config.toml"), "level = 1\n").unwrap();
        records::Records::open(&d.join(RECORDS)).unwrap();
        let old = run(&d, &d, "2026-12-01_090000", "0.18.0").unwrap().unwrap();
        // そのあと設定が変わり、書きかけの WAL も残っている
        std::fs::write(d.join("config.toml"), "level = 4\n").unwrap();
        std::fs::write(d.join("records.sqlite-wal"), "stale").unwrap();
        assert_eq!(
            apply_in(&d, &d, "2026-12-03_100000", "0.19.0").unwrap(),
            None
        );

        request_in(&d, &old).unwrap();
        let src = apply_in(&d, &d, "2026-12-03_100000", "0.19.0").unwrap();
        assert_eq!(src, Some(old));
        assert_eq!(
            std::fs::read_to_string(d.join("config.toml")).unwrap(),
            "level = 1\n"
        );
        assert!(!d.join("records.sqlite-wal").exists());
        records::Records::open(&d.join(RECORDS)).unwrap();
        // 戻す前の状態も残っている
        let items = items_in(&d.join(DIR));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].when, "12/03 10:00");
        assert_eq!(items[0].version, "0.19.0");
        assert_eq!(
            std::fs::read_to_string(items[0].dir.join("config.toml")).unwrap(),
            "level = 4\n"
        );
        // 印は 1 回で消える
        assert!(!d.join(PENDING).exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_drum_module_journal_is_never_put_back() {
        // 0.20〜0.23 のバックアップには、音源の書き戻しの記録が入っている
        let d = temp("journal");
        std::fs::write(d.join("config.toml"), "level = 1\n").unwrap();
        let old = d.join(DIR).join("2026-12-01_090000_v0.22.0");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.toml"), "level = 3\n").unwrap();
        std::fs::write(old.join("module_restore.toml"), "old = 1\n").unwrap();
        std::fs::write(old.join("v51_restore.toml"), "old = 1\n").unwrap();
        // 今の音源の記録（書き戻す前に落ちたなど）
        std::fs::write(d.join("module_restore.toml"), "now = 1\n").unwrap();

        request_in(&d, &old).unwrap();
        apply_in(&d, &d, "2026-12-03_100000", "0.24.0").unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("config.toml")).unwrap(),
            "level = 3\n"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("module_restore.toml")).unwrap(),
            "now = 1\n"
        );
        assert!(!d.join("v51_restore.toml").exists());

        // 書き出しにも入れず、ほかの PC の ZIP にあっても読まない
        let out = temp("journal-out");
        let zip = out.join("backup.zip");
        export_in(&d, &d, &zip, "0.24.0", "2026-12-03 10:00").unwrap();
        let mut names: Vec<String> = zip::ZipArchive::new(std::fs::File::open(&zip).unwrap())
            .unwrap()
            .file_names()
            .map(str::to_owned)
            .collect();
        names.sort();
        assert_eq!(names, [NOTE, "config.toml"]);
        let foreign = out.join("foreign.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&foreign).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("config.toml", opts).unwrap();
            z.write_all(b"level = 5\n").unwrap();
            z.start_file("module_restore.toml", opts).unwrap();
            z.write_all(b"foreign = 1\n").unwrap();
            z.finish().unwrap();
        }
        let staged = stage_in(&d, &foreign).unwrap();
        assert!(staged.join("config.toml").is_file());
        assert!(!staged.join("module_restore.toml").exists());
        for p in [&d, &out] {
            std::fs::remove_dir_all(p).unwrap();
        }
    }

    #[test]
    fn export_and_import_round_trip() {
        let d = temp("export");
        let out = temp("export-out");
        std::fs::write(d.join("config.toml"), "level = 2\n").unwrap();
        std::fs::write(d.join("module_restore.toml"), "x = 1\n").unwrap();
        records::Records::open(&d.join(RECORDS)).unwrap();
        let zip = out.join("backup.zip");
        export_in(&d, &d, &zip, "0.19.0", "2026-12-03 10:00").unwrap();

        // 別の PC（空のフォルダ）で読み込む
        let other = temp("import");
        let staged = stage_in(&other, &zip).unwrap();
        assert!(staged.join(RECORDS).is_file());
        assert!(staged.join("config.toml").is_file());
        assert!(!staged.join(NOTE).exists());
        request_in(&other, &staged).unwrap();
        apply_in(&other, &other, "2026-12-03_110000", "0.19.0").unwrap();
        assert_eq!(
            std::fs::read_to_string(other.join("config.toml")).unwrap(),
            "level = 2\n"
        );
        records::Records::open(&other.join(RECORDS)).unwrap();
        // 広げたフォルダは片付ける
        assert!(!other.join(STAGING).exists());

        // ZIP でないもの・記録の入っていない ZIP は読まない
        std::fs::write(out.join("not.zip"), "hello").unwrap();
        assert!(stage_in(&other, &out.join("not.zip")).is_err());
        for p in [&d, &out, &other] {
            std::fs::remove_dir_all(p).unwrap();
        }
    }
}
