//! 画面に出すバージョン。1.0.0 になるまで（メジャーが 0 の間）は後ろに BETA を付ける
//! （ユーザーの指示 2026-11-29「0.x.x のバージョンでは BETA って付くように」）。
//!
//! 付けるのは見せるときだけ。Cargo.toml の version、リリースのタグ（`v0.15.3`）、Velopack の更新、
//! config.toml に残す前のバージョン（[`crate::config::Config::remember_version`]）は数字のままにする。

use std::sync::LazyLock;

/// 今のバージョン（Cargo.toml の version。例: `0.15.3`）
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// 開発中のしるし（英語と日本語で同じ）
pub const BETA: &str = "BETA";

/// バージョンの数字がベータか（メジャーが 0）。読めない文字はベータとしない
pub fn is_beta(version: &str) -> bool {
    let v = version.trim();
    let v = v.strip_prefix(['v', 'V']).unwrap_or(v);
    v.split(['.', '-', '+'])
        .next()
        .and_then(|major| major.parse::<u64>().ok())
        == Some(0)
}

/// 画面に出す形（`0.15.3` → `0.15.3 BETA`、`1.0.0` → `1.0.0`）
pub fn label(version: &str) -> String {
    if is_beta(version) {
        format!("{version} {BETA}")
    } else {
        version.to_owned()
    }
}

/// 今のバージョンがベータか
pub fn current_is_beta() -> bool {
    is_beta(CURRENT)
}

/// 今のバージョンの画面に出す形（例: `0.15.3 BETA`）
pub fn current() -> &'static str {
    static LABEL: LazyLock<String> = LazyLock::new(|| label(CURRENT));
    &LABEL
}

/// アプリの名前。ウィンドウのタイトルに使う（ベータの間は `DTXmaniaNXT BETA`）
pub fn app_name() -> &'static str {
    if current_is_beta() {
        "DTXmaniaNXT BETA"
    } else {
        "DTXmaniaNXT"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beta_is_only_before_one_point_zero() {
        assert!(is_beta("0.15.3"));
        assert!(is_beta("0.1.0"));
        assert!(is_beta("v0.16.0"));
        assert!(is_beta("0.16.0-rc.1"));
        assert!(!is_beta("1.0.0"));
        assert!(!is_beta("1.2.3"));
        assert!(!is_beta("10.0.0"));
        assert!(!is_beta("1.0.0-rc.1"));
        // 読めないものには付けない
        assert!(!is_beta(""));
        assert!(!is_beta("unknown"));
    }

    #[test]
    fn the_label_adds_beta_after_the_number() {
        assert_eq!(label("0.15.3"), "0.15.3 BETA");
        assert_eq!(label("1.0.0"), "1.0.0");
        assert_eq!(label("2.4.1"), "2.4.1");
        assert_eq!(label(""), "");
    }

    #[test]
    fn the_current_version_follows_cargo_toml() {
        // 今のバージョンの形は Cargo.toml の version のメジャーで決まる
        let major: u64 = env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap();
        assert_eq!(current_is_beta(), major == 0);
        assert_eq!(current(), label(CURRENT));
        assert!(current().starts_with(CURRENT));
        if major == 0 {
            assert_eq!(current(), format!("{CURRENT} BETA"));
            assert_eq!(app_name(), "DTXmaniaNXT BETA");
        } else {
            assert_eq!(current(), CURRENT);
            assert_eq!(app_name(), "DTXmaniaNXT");
        }
    }
}
