//! プライバシーポリシー（アプリが PC に保存するものと、外へ送るもの）。設定の画面の「全般」から、紹介サイトのページをブラウザで開く。
//! Discord の開発者の規約で、アプリごとに用意して見つけやすくしておくことを求められている。
//! 文面は `site/privacy/`（英語）と `site/ja/privacy/`（日本語）。外へ送るものを足したり変えたりしたら、そちらも直す。

/// 英語の画面で開くページ
const URL_EN: &str = "https://dtxmaniast.tates.app/privacy/";

/// 日本語の画面で開くページ
const URL_JA: &str = "https://dtxmaniast.tates.app/ja/privacy/";

/// 今の言語で開くページ
pub fn url() -> &'static str {
    if i18n::is_ja() { URL_JA } else { URL_EN }
}

/// 既定のブラウザで開く
pub fn open() -> std::io::Result<crate::editor::Opened> {
    crate::editor::open_url(url())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_page_in_the_screen_language() {
        // 紹介サイトに実際にあるページを指しているか（公開すると site/ がそのまま並ぶ）
        let page = |url: &str| {
            let path = url
                .strip_prefix("https://dtxmaniast.tates.app/")
                .expect("紹介サイトのページ");
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../site")
                .join(path)
                .join("index.html");
            std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
        };
        let en = i18n::scoped(i18n::Lang::En);
        assert!(page(url()).contains("<html lang=\"en\">"), "{}", url());
        drop(en);
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert!(page(url()).contains("<html lang=\"ja\">"), "{}", url());
    }
}
