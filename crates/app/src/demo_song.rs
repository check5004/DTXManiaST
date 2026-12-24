//! 最初から入っている曲「Neon Skyline」（DTX Web Editor のデモ曲をゲームに合わせたもの）。
//!
//! 曲を持っていない人が、入れてすぐに 1 曲叩けるように付けている。中身はリポジトリの `assets/demo`
//! （作り方は `tools/demo/build.py`、出どころは `assets/README.md`）で、スキンと同じく exe に埋め込む。
//! ほかの曲と同じようにファイルから読むので、出すときに記録の既定のフォルダの `demo` へ書き出し、
//! 曲のフォルダの最後の 1 つとして探す（[`crate::songs::SongList::rescan`]）。
//!
//! 出すかどうかは設定 ＞ 曲 の「最初から入っている曲」（[`crate::settings::DEMO_SONG`]）。
//! 決めていなければ、起動したときに曲のフォルダがまだ無い人にだけ出す
//! （[`crate::config::Config::settle_demo_song`]。もう曲のある人の一覧に、勝手に曲を増やさない）。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

#[derive(rust_embed::Embed)]
#[folder = "../../assets/demo/"]
struct Bundled;

/// 曲の名前（画面の文に入れる）
pub const TITLE: &str = "Neon Skyline";
/// 中身の版。`assets/demo` を変えたら上げる（前に書き出したファイルを新しくする）
const VERSION: &str = "1";
/// 書き出した中身の版を書いておくファイル
const STAMP: &str = "version.txt";

/// 書き出す場所。記録の置き場所を変えても動かない（記録は譜面の場所で曲を見分けるため）
fn dir() -> Option<PathBuf> {
    crate::app_dirs::default_data().map(|d| d.join("demo"))
}

/// 曲のフォルダ `song` が、最初から入っている曲か
pub fn is_demo(song: &Path) -> bool {
    dir().is_some_and(|d| song.starts_with(d))
}

/// 曲を書き出して、そのフォルダを返す。もう書き出してあれば、無くなったファイルだけを書く
pub fn unpack() -> Result<PathBuf> {
    let dir = dir().context("no data folder")?;
    unpack_to(&dir)?;
    Ok(dir)
}

fn unpack_to(dir: &Path) -> Result<()> {
    let stamp = dir.join(STAMP);
    let written = std::fs::read_to_string(&stamp).is_ok_and(|v| v.trim() == VERSION);
    for name in Bundled::iter() {
        let to = dir.join(&*name);
        // 同じ版なら、書き足したもの（結果の画面から譜面に書いたチョークなど）を残す
        if written && to.is_file() {
            continue;
        }
        let file = Bundled::get(&name).with_context(|| format!("{name} is not embedded"))?;
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).with_context(|| parent.display().to_string())?;
        }
        std::fs::write(&to, &file.data).with_context(|| to.display().to_string())?;
    }
    if !written {
        // 途中で止まったら次に全部書き直すよう、最後に書く
        std::fs::write(&stamp, VERSION).with_context(|| stamp.display().to_string())?;
        log::info!("demo song: unpacked to {}", dir.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dtxmaniast-demo-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn the_song_is_found_with_every_difficulty_and_sound() {
        let dir = temp("scan");
        unpack_to(&dir).unwrap();
        let lib = library::scan(
            std::slice::from_ref(&dir),
            &AtomicBool::new(false),
            &mut |_| {},
        );
        let songs = lib.all_songs();
        assert_eq!(songs.len(), 1);
        let song = songs[0];
        assert_eq!(song.title, TITLE);
        assert!(!song.no_drums());
        let levels: Vec<(&str, f64)> = song
            .charts
            .iter()
            .flatten()
            .map(|c| (c.label.as_str(), c.head.level.unwrap()))
            .collect();
        assert_eq!(
            levels,
            [
                ("BASIC", 2.4),
                ("ADVANCED", 4.3),
                ("EXTREME", 6.1),
                ("MASTER", 7.45)
            ]
        );
        for c in song.charts.iter().flatten() {
            let chart = dtx::load(&std::fs::read(&c.path).unwrap());
            let sounds = chart.fields.iter().filter(|(k, _)| k.starts_with("WAV"));
            assert_eq!(sounds.clone().count(), 18);
            for (_, name) in sounds {
                assert!(song.dir.join(name).is_file(), "{name} がない");
            }
            for f in [&c.head.preview, &c.head.preimage] {
                assert!(song.dir.join(f).is_file(), "{f} がない");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_again_keeps_edits_until_the_song_changes() {
        let dir = temp("again");
        unpack_to(&dir).unwrap();
        let song = dir.join(TITLE);
        std::fs::write(song.join("mstr.dtx"), "edited").unwrap();
        std::fs::remove_file(song.join("sd.ogg")).unwrap();
        unpack_to(&dir).unwrap();
        // 書き足した譜面は残し、無くなった音は戻す
        assert_eq!(std::fs::read(song.join("mstr.dtx")).unwrap(), b"edited");
        assert!(song.join("sd.ogg").is_file());
        // アプリの曲が新しくなったら、書き直す
        std::fs::write(dir.join(STAMP), "0").unwrap();
        unpack_to(&dir).unwrap();
        assert_ne!(std::fs::read(song.join("mstr.dtx")).unwrap(), b"edited");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
