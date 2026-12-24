//! クレジット（DTXMania と派生版への感謝、スキンの声・音楽・絵と、デモ曲の出どころ）。設定の画面の「全般」に出し、決定で一覧のページを開く。
//! 声は VOICEVOX の春日部つむぎで、規約で「ユーザーが探して見つけられる場所」への表記を求められている
//! （ゲームならエンディングなど）。詳しい一覧はリポジトリの `assets/README.md`（日本語）、
//! 英語の画面では README の「Credits and rights」を開く。

/// 声の表記（規約の書き方のまま）
pub const VOICE: &str = "VOICEVOX:春日部つむぎ";

/// 英語の画面で開くページ（README のクレジットと権利の節）
const URL_EN: &str =
    "https://github.com/check5004/DTXManiaST/blob/main/README.md#credits-and-rights";

/// 日本語の画面で開くページ（スキンのファイルごとの出どころと権利）
const URL_JA: &str = "https://github.com/check5004/DTXManiaST/blob/main/assets/README.md";

/// 今の言語で開くページ
pub fn url() -> &'static str {
    if i18n::is_ja() { URL_JA } else { URL_EN }
}

/// 既定のブラウザで一覧を開く
pub fn open() -> std::io::Result<crate::editor::Opened> {
    crate::editor::open_url(url())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_page_in_the_screen_language() {
        let _en = i18n::scoped(i18n::Lang::En);
        assert!(url().ends_with("README.md#credits-and-rights"), "{}", url());
        drop(_en);
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert!(url().ends_with("assets/README.md"), "{}", url());
    }
}
