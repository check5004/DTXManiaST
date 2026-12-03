//! 記録と設定の自動のバックアップ。
//!
//! 起動したとき、記録（records.sqlite）を開く前に、その日にまだ取っていないか、前回のバックアップと違う
//! バージョンで起動したら（アップデートで記録の形を書き換える前に）、記録と設定のファイル（*.toml）を
//! 記録のフォルダの `backups\<日時>_v<バージョン>` に写す。新しいほうから [`KEEP`] 個だけ残す。
//! 記録は `VACUUM INTO` で写すので、前回の書きかけの分も含めて 1 つのファイルになる。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// 残すバックアップの数
pub const KEEP: usize = 10;
/// バックアップを置くフォルダ（記録のフォルダの中）
pub const DIR: &str = "backups";
/// 記録のファイルの名前
const RECORDS: &str = "records.sqlite";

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

/// `data` の記録と `config` の設定を、要るなら `data\backups\<stamp>_v<version>` に写す。
/// `stamp` は `YYYY-MM-DD_HHMMSS`（並べると古い順になる）
fn run(data: &Path, config: &Path, stamp: &str, version: &str) -> Result<Option<PathBuf>> {
    let root = data.join(DIR);
    let records = data.join(RECORDS);
    let tomls = toml_files(config);
    if !records.is_file() && tomls.is_empty() {
        // 初めての起動。写すものが無い
        return Ok(None);
    }
    let existing = list(&root);
    if let Some(last) = existing.last()
        && last.day == stamp[..10]
        && last.version == version
    {
        return Ok(None);
    }
    let dir = root.join(format!("{stamp}_v{version}"));
    std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    let copied = copy_into(&dir, &records, &tomls);
    if let Err(e) = copied {
        // 半端なバックアップは残さない
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    prune(&root, KEEP);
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

/// 設定のフォルダの *.toml（設定、音源の書き戻しの値など）
fn toml_files(config: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(config) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "toml"))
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
        std::fs::write(d.join("module_restore.toml"), "x = 1\n").unwrap();
        std::fs::write(d.join("dtxmaniast.log"), "log").unwrap();
        records::Records::open(&d.join(RECORDS)).unwrap();

        let first = run(&d, &d, "2026-12-03_090000", "0.19.0").unwrap().unwrap();
        assert!(first.join(RECORDS).is_file());
        assert!(first.join("config.toml").is_file());
        assert!(first.join("module_restore.toml").is_file());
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
}
