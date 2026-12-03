//! 設定と記録を置くフォルダ（Windows は %APPDATA%\DTXManiaST）。
//!
//! アプリの名前を DTXmaniaNXT から DTXManiaST に変えたので、前の名前のフォルダ（%APPDATA%\DTXmaniaNXT）
//! しか無ければ、初めて使うときに今の名前へ変えて、設定・記録・ログをそのまま引き継ぐ。
//! 変えられないとき（前のバージョンがまだ開いているなど）は、設定や記録が消えたように見えないよう、
//! 前の名前のフォルダをそのまま使う（次に起動したときにまた変えてみる）。
//!
//! Windows では設定と記録は同じフォルダ、Linux は ~/.config と ~/.local/share の 2 つ。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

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

/// 記録のフォルダ（records.sqlite）
pub fn data() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| dirs::data_dir().map(|base| settle(&base)))
        .clone()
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
