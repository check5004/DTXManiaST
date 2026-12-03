//! 設定と記録を置くフォルダ（Windows は %APPDATA%\DTXManiaST）。
//!
//! アプリの名前を DTXmaniaNXT から DTXManiaST に変えたので、前の名前のフォルダ（%APPDATA%\DTXmaniaNXT）
//! しか無ければ、初めて使うときに今の名前へ変えて、設定・記録・ログをそのまま引き継ぐ。
//! 変えられないとき（前のバージョンがまだ開いているなど）は、設定や記録が消えたように見えないよう、
//! 前の名前のフォルダをそのまま使う（次に起動したときにまた変えてみる）。
//!
//! Windows では設定と記録は同じフォルダ、Linux は ~/.config と ~/.local/share の 2 つ。
//!
//! 記録のフォルダ（records.sqlite と backups）は、設定の「記録の置き場所」で OneDrive のフォルダや別のドライブに
//! 変えられる。変えた先は設定のフォルダの [`POINTER`] に書く。記録を開いたままでは移せないので、移す先を
//! [`MOVE_PENDING`] に書いて起動し直し、次の起動で記録を開く前に [`apply_move`] で移す。
//! 変えた先が見つからない（ドライブを外したなど）ときは、既定の場所を使い、タイトルで知らせる。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result};

/// アプリの名前（フォルダの名前にも使う）
pub const NAME: &str = "DTXManiaST";
/// 前の名前。このフォルダしか無ければ引き継ぐ
pub const OLD_NAME: &str = "DTXmaniaNXT";

/// ログを始める前に起きたこと（ログを始めたら [`take_notes`] で書く）
static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// 設定のフォルダ（config.toml、ログ、音源の書き戻しの値など）
pub fn config() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| dirs::config_dir().map(|base| settle(&base)))
        .clone()
}

/// 記録のフォルダを既定の場所から変えたときに、その場所を書いておくファイル（設定のフォルダの中）
const POINTER: &str = "records-folder.txt";
/// 次の起動で記録を移す先を書いておく印（設定のフォルダの中。空なら既定の場所へ戻す）
const MOVE_PENDING: &str = "records-move-pending.txt";
/// 移すもの（記録と、その書きかけ）
const RECORDS: [&str; 3] = ["records.sqlite", "records.sqlite-wal", "records.sqlite-shm"];
/// 移すフォルダ（バックアップ）
const BACKUPS: &str = "backups";

/// 記録のフォルダ（records.sqlite と backups）。設定の「記録の置き場所」で変えていればそこ
pub fn data() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let default = default_data()?;
        let Some(chosen) = config().and_then(|c| chosen_data(&c)) else {
            return Some(default);
        };
        if chosen.is_dir() {
            return Some(chosen);
        }
        log::warn!(
            "the records folder {} is not found; using {}",
            chosen.display(),
            default.display()
        );
        let _ = MISSING.set(chosen);
        Some(default)
    })
    .clone()
}

/// 記録の既定のフォルダ（Windows は %APPDATA%\DTXManiaST）
pub fn default_data() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| dirs::data_dir().map(|base| settle(&base)))
        .clone()
}

/// 変えた記録のフォルダが見つからず、既定の場所を使っている（見つからないフォルダ）
static MISSING: OnceLock<PathBuf> = OnceLock::new();

/// 記録の置き場所を変えていて、そこが見つからないなら、そのフォルダ（[`data`] を呼んだあとで分かる）
pub fn missing_data() -> Option<PathBuf> {
    MISSING.get().cloned()
}

/// 記録の置き場所を既定の場所から変えているか
pub fn data_is_chosen() -> bool {
    match (data(), default_data()) {
        (Some(d), Some(def)) => d != def,
        _ => false,
    }
}

/// 設定のフォルダに書いてある、変えた記録のフォルダ
fn chosen_data(config: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(config.join(POINTER)).ok()?;
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| PathBuf::from(line))
}

/// 記録を `dest`（None なら既定の場所）へ移すよう、次の起動に頼む（呼んだ側がアプリを起動し直す）
pub fn request_move(dest: Option<&Path>) -> Result<()> {
    let config = config().context("no settings folder")?;
    std::fs::create_dir_all(&config)?;
    let line = dest.map(|d| d.display().to_string()).unwrap_or_default();
    std::fs::write(config.join(MOVE_PENDING), format!("{line}\n"))?;
    Ok(())
}

/// 記録を移した結果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    /// 記録とバックアップを移した
    Copied(PathBuf),
    /// 移す先にもう記録があったので、それを使う（前の場所の記録はそのまま）
    UsedExisting(PathBuf),
    /// 移せなかった（今までの場所のまま）
    Failed(String),
}

/// 前回、記録の置き場所を変えるよう選んでいたら、記録を開く前に移す（[`data`] より先に呼ぶ）
pub fn apply_move() -> Option<Moved> {
    let config = config()?;
    let default = default_data()?;
    apply_move_in(&config, &default)
}

fn apply_move_in(config: &Path, default: &Path) -> Option<Moved> {
    let marker = config.join(MOVE_PENDING);
    let text = std::fs::read_to_string(&marker).ok()?;
    // 移せなくても、毎回やり直さないよう先に消す
    let _ = std::fs::remove_file(&marker);
    let line = text.lines().next().unwrap_or_default().trim();
    let to = if line.is_empty() {
        default.to_path_buf()
    } else {
        PathBuf::from(line)
    };
    let from = chosen_data(config)
        .filter(|d| d.is_dir())
        .unwrap_or_else(|| default.to_path_buf());
    let moved = match move_records(&from, &to) {
        Ok(m) => m,
        Err(e) => {
            log::warn!(
                "cannot move the records from {} to {}: {e:#}",
                from.display(),
                to.display()
            );
            return Some(Moved::Failed(format!("{e:#}")));
        }
    };
    let pointer = config.join(POINTER);
    let written = if to == default {
        match std::fs::remove_file(&pointer) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        std::fs::write(&pointer, format!("{}\n", to.display()))
    };
    if let Err(e) = written {
        log::warn!("cannot write {}: {e}", pointer.display());
        return Some(Moved::Failed(e.to_string()));
    }
    if let Moved::Copied(_) = moved {
        // 移し終えて置き場所を書いたので、前の場所の記録とバックアップを消す
        for name in RECORDS {
            let _ = std::fs::remove_file(from.join(name));
        }
        let _ = std::fs::remove_dir_all(from.join(BACKUPS));
    }
    log::info!(
        "records folder: {} -> {} ({moved:?})",
        from.display(),
        to.display()
    );
    Some(moved)
}

/// `from` の記録とバックアップを `to` に写す（前の場所の分は呼ぶ側が消す）。`to` にもう記録があれば何もしない
fn move_records(from: &Path, to: &Path) -> Result<Moved> {
    std::fs::create_dir_all(to).with_context(|| format!("cannot make {}", to.display()))?;
    if same_dir(from, to) || to.join(RECORDS[0]).is_file() {
        return Ok(Moved::UsedExisting(to.to_path_buf()));
    }
    let mut made = Vec::new();
    let copied = (|| -> Result<()> {
        for name in RECORDS {
            let src = from.join(name);
            if !src.is_file() {
                continue;
            }
            let tmp = to.join(format!("{name}.moving"));
            std::fs::copy(&src, &tmp).with_context(|| format!("cannot copy {}", src.display()))?;
            made.push(to.join(name));
            std::fs::rename(&tmp, to.join(name))?;
        }
        let backups = from.join(BACKUPS);
        if backups.is_dir() {
            made.push(to.join(BACKUPS));
            copy_dir(&backups, &to.join(BACKUPS))?;
        }
        Ok(())
    })();
    if let Err(e) = copied {
        for p in made {
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_dir_all(&p);
        }
        return Err(e);
    }
    Ok(Moved::Copied(to.to_path_buf()))
}

/// フォルダを中身ごと写す
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), &dest)
                .with_context(|| format!("cannot copy {}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// 同じフォルダか（書き方の違いは OS に確かめてもらう）
fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// 消してもかまわない覚えのフォルダ（曲の一覧の覚えなど。Windows は %LOCALAPPDATA%\DTXManiaST）
pub fn cache() -> Option<PathBuf> {
    dirs::cache_dir().map(|base| base.join(NAME))
}

/// ログを始める前に起きたこと（前の名前のフォルダを引き継いだなど）
pub fn take_notes() -> Vec<String> {
    NOTES
        .lock()
        .map(|mut n| std::mem::take(&mut *n))
        .unwrap_or_default()
}

fn note(s: String) {
    if let Ok(mut n) = NOTES.lock() {
        n.push(s);
    }
}

/// base の下のこのアプリのフォルダ。今の名前のフォルダが無く、前の名前のフォルダがあれば名前を変えて使う
fn settle(base: &Path) -> PathBuf {
    let now = base.join(NAME);
    let old = base.join(OLD_NAME);
    if now.exists() || !old.is_dir() {
        return now;
    }
    match std::fs::rename(&old, &now) {
        Ok(()) => {
            note(format!(
                "renamed the folder of the old app name: {} -> {}",
                old.display(),
                now.display()
            ));
            now
        }
        // 同時に起動したもう 1 つが先に変えていた
        Err(_) if now.exists() => now,
        Err(e) => {
            note(format!(
                "cannot rename {} to {} ({e}); using the old folder",
                old.display(),
                now.display()
            ));
            old
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("st-app-dirs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn old_folder_is_renamed_with_its_files() {
        let base = temp("old");
        let old = base.join(OLD_NAME);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.toml"), "language = \"ja\"\n").unwrap();
        std::fs::write(old.join("records.sqlite"), b"db").unwrap();
        let dir = settle(&base);
        assert_eq!(dir, base.join(NAME));
        assert_eq!(
            std::fs::read_to_string(dir.join("config.toml")).unwrap(),
            "language = \"ja\"\n"
        );
        assert_eq!(std::fs::read(dir.join("records.sqlite")).unwrap(), b"db");
        assert!(!old.exists());
        assert!(take_notes().iter().any(|n| n.contains("renamed")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn records_move_on_the_next_start_and_can_come_back() {
        let base = temp("move");
        let (config, default, chosen) = (base.join("cfg"), base.join("def"), base.join("od"));
        std::fs::create_dir_all(&config).unwrap();
        std::fs::create_dir_all(default.join(BACKUPS).join("2026-12-03_090000_v0.19.0")).unwrap();
        std::fs::write(default.join("records.sqlite"), b"db").unwrap();
        std::fs::write(default.join("records.sqlite-wal"), b"wal").unwrap();
        std::fs::write(
            default
                .join(BACKUPS)
                .join("2026-12-03_090000_v0.19.0")
                .join("records.sqlite"),
            b"old",
        )
        .unwrap();
        // 頼んでいなければ何もしない
        assert_eq!(apply_move_in(&config, &default), None);
        std::fs::write(config.join(MOVE_PENDING), format!("{}\n", chosen.display())).unwrap();
        assert_eq!(
            apply_move_in(&config, &default),
            Some(Moved::Copied(chosen.clone()))
        );
        assert_eq!(chosen_data(&config), Some(chosen.clone()));
        assert_eq!(std::fs::read(chosen.join("records.sqlite")).unwrap(), b"db");
        assert_eq!(
            std::fs::read(chosen.join("records.sqlite-wal")).unwrap(),
            b"wal"
        );
        assert!(
            chosen
                .join(BACKUPS)
                .join("2026-12-03_090000_v0.19.0")
                .join("records.sqlite")
                .is_file()
        );
        assert!(!default.join("records.sqlite").exists());
        assert!(!default.join(BACKUPS).exists());
        assert!(!config.join(MOVE_PENDING).exists());
        // 既定の場所へ戻す（空の行）
        std::fs::write(config.join(MOVE_PENDING), "\n").unwrap();
        assert_eq!(
            apply_move_in(&config, &default),
            Some(Moved::Copied(default.clone()))
        );
        assert_eq!(chosen_data(&config), None);
        assert_eq!(
            std::fs::read(default.join("records.sqlite")).unwrap(),
            b"db"
        );
        assert!(!chosen.join("records.sqlite").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn records_already_in_the_folder_are_used_and_the_old_ones_kept() {
        let base = temp("existing");
        let (config, default, chosen) = (base.join("cfg"), base.join("def"), base.join("od"));
        for d in [&config, &default, &chosen] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(default.join("records.sqlite"), b"here").unwrap();
        std::fs::write(chosen.join("records.sqlite"), b"there").unwrap();
        std::fs::write(config.join(MOVE_PENDING), format!("{}\n", chosen.display())).unwrap();
        assert_eq!(
            apply_move_in(&config, &default),
            Some(Moved::UsedExisting(chosen.clone()))
        );
        assert_eq!(chosen_data(&config), Some(chosen.clone()));
        assert_eq!(
            std::fs::read(chosen.join("records.sqlite")).unwrap(),
            b"there"
        );
        assert_eq!(
            std::fs::read(default.join("records.sqlite")).unwrap(),
            b"here"
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn new_folder_wins_and_nothing_is_made() {
        // どちらも無ければ今の名前（作るのは書く側）
        let base = temp("none");
        assert_eq!(settle(&base), base.join(NAME));
        assert!(!base.join(NAME).exists());
        // 両方あれば今の名前を使い、前の名前のフォルダは触らない
        std::fs::create_dir_all(base.join(NAME)).unwrap();
        std::fs::create_dir_all(base.join(OLD_NAME)).unwrap();
        assert_eq!(settle(&base), base.join(NAME));
        assert!(base.join(OLD_NAME).exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
