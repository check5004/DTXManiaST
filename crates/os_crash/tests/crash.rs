//! 自分をもう一つ起動してわざと落とし、落ちる前に書き残すかを確かめる（Windows だけ）。
#![cfg(windows)]
// 書けない番地に書いて落とすところだけ
#![allow(unsafe_code)]

use std::path::Path;
use std::process::Command;

/// 落とすほうに、書くファイルを知らせる環境変数
const FILE: &str = "OS_CRASH_TEST_FILE";

#[test]
fn a_crash_is_written_down_before_the_app_ends() {
    if let Some(file) = std::env::var_os(FILE) {
        os_crash::install(Path::new(&file), "== test\n");
        // SAFETY: 安全ではない。落とすために、だれのものでもない番地に書く
        unsafe { std::ptr::without_provenance_mut::<u8>(0x10).write_volatile(1) };
        return;
    }
    let file = std::env::temp_dir().join(format!("os-crash-test-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_crash_is_written_down_before_the_app_ends",
            "--nocapture",
        ])
        .env(FILE, &file)
        .status()
        .unwrap();
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    assert!(!status.success());
    let start = "== test\naccess violation (0xC0000005) writing 0x10 in crash-";
    assert!(text.starts_with(start), "{text:?}");
    assert!(text.ends_with('\n'), "{text:?}");
}
