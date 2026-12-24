//! 使い方の入口（設定 ＞ 全般）。使い方のページ（README）をブラウザで開く行と、キーとパッドの一覧。
//! キーやパッドの役目を足したり変えたりしたら、[`controls`] と README の「操作方法」も直す。

use dtx::DrumLane::{self, CY, FT, HH, HT, LC, LT, RD, SD};
use i18n::{t, tf};

use crate::config::Config;
use crate::config_view::LANES;
use crate::inputs;
use crate::reader::{Action, Part};

/// 使い方のページ（README の「はじめかた」から）
const URL_EN: &str = "https://github.com/check5004/DTXManiaST/blob/main/README.md#get-started";
const URL_JA: &str = "https://github.com/check5004/DTXManiaST/blob/main/README.ja.md#get-started";

/// 今の言語で開くページ
pub fn url() -> &'static str {
    if i18n::is_ja() { URL_JA } else { URL_EN }
}

fn head(name: &str) -> Part {
    Part::Heading(name.to_owned())
}

fn note(text: &str) -> Part {
    Part::Note(text.to_owned())
}

fn action(keys: &[&str], pads: &[DrumLane], does: &str) -> Action {
    Action {
        keys: keys.iter().map(|k| (*k).to_owned()).collect(),
        pads: pads.to_vec(),
        twice: false,
        does: does.to_owned(),
    }
}

fn act(keys: &[&str], pads: &[DrumLane], does: &str) -> Part {
    Part::Action(action(keys, pads, does))
}

/// 同じパッドを 2 回叩く操作
fn twice(keys: &[&str], pad: DrumLane, does: &str) -> Part {
    Part::Action(Action {
        twice: true,
        ..action(keys, &[pad], does)
    })
}

/// キーとパッドの一覧。キーボードで叩くキーは、今の割り当てを出す
pub fn controls(config: &Config) -> Vec<Part> {
    let mut v = menus();
    v.extend(select());
    v.extend(play());
    v.extend(results());
    v.extend(drills());
    v.extend(anywhere());
    v.extend(keyboard_drums(config));
    v
}

fn menus() -> Vec<Part> {
    vec![
        head(t("Menus", "メニュー")),
        act(
            &["↑", "↓"],
            &[HT, LT],
            t("Move up and down", "上下に動かす"),
        ),
        act(&["←", "→"], &[SD, FT], t("Change a value", "値を変える")),
        act(&["Enter"], &[CY, RD], t("Select", "決定")),
        act(&["Esc"], &[LC], t("Back", "戻る")),
        note(t(
            "×2 below means hitting the same pad (or pressing the same key) twice in a row.",
            "この下の ×2 は、同じパッド（かキー）を続けて 2 回、という意味です。",
        )),
        note(t(
            "With a mouse, click rows and buttons, and scroll with the wheel. Pedals do nothing in menus.",
            "マウスなら、行やボタンをクリックし、ホイールで上下に動かします。足のペダルは、メニューの操作には使いません。",
        )),
    ]
}

fn select() -> Vec<Part> {
    vec![
        head(t("Song Select", "選曲")),
        act(&["↑", "↓"], &[HT, LT], t("Choose a song", "曲を選ぶ")),
        act(
            &["Page Up", "/", "Page Down"],
            &[],
            t("Jump 10 songs", "10 曲ずつ動かす"),
        ),
        act(
            &["Enter"],
            &[CY],
            t(
                "Play the song, or open the folder",
                "曲を始める・フォルダを開く",
            ),
        ),
        twice(&["Tab"], HH, t("Change the difficulty", "難易度を変える")),
        act(
            &["←", "→"],
            &[SD, FT],
            t("Change the sort order", "並べ替える"),
        ),
        act(&["F3"], &[], t("Search for a song", "曲を検索する")),
        act(&["F2"], &[RD], t("Quick Settings", "簡易設定")),
        act(&["P"], &[], t("Practice Menu", "練習メニュー")),
        act(
            &["F"],
            &[],
            t(
                "Add to or remove from Favorites",
                "お気に入りに入れる・外す",
            ),
        ),
        act(&["R"], &[], t("Pick a random song", "ランダムに選ぶ")),
        act(
            &["V"],
            &[],
            t(
                "Go to the ranking on the left to watch replays",
                "左上のランキングに移る（リプレイを見られます）",
            ),
        ),
        act(&["F5"], &[], t("Rescan songs", "曲を再読み込みする")),
        act(&["F1"], &[], t("Settings", "設定")),
        act(&["Esc"], &[LC], t("Back", "戻る")),
    ]
}

fn play() -> Vec<Part> {
    vec![
        head(t("Playing", "演奏中")),
        act(
            &["Space"],
            &[],
            t("Pause and resume", "一時停止する・続ける"),
        ),
        act(&["Esc", "×2"], &[], t("Quit the song", "演奏をやめる")),
        twice(
            &[],
            LC,
            t(
                "Leave a song you started by mistake (until the first note)",
                "間違えて始めた曲から戻る（最初の音符が来るまで）",
            ),
        ),
        act(&["R"], &[], t("Start over", "最初からやり直す")),
        act(
            &["↑", "↓"],
            &[],
            t("Change the scroll speed", "譜面の速さを変える"),
        ),
        act(
            &["←", "→"],
            &[],
            t(
                "Rewind or skip ahead (that play isn't recorded)",
                "巻き戻す・早送りする（そのプレイは記録に残りません）",
            ),
        ),
        act(
            &["F2"],
            &[],
            t(
                "Turn Hit Sounds ON or OFF",
                "叩いた音の ON と OFF を切り替える",
            ),
        ),
        act(
            &["-", "="],
            &[],
            t(
                "Adjust Input Offset (Global)",
                "入力の補正（全体）を変える（日本語キーボードでは - と ^）",
            ),
        ),
        act(
            &["[", "]"],
            &[],
            t(
                "Adjust Visual Offset",
                "表示の補正を変える（日本語キーボードでは @ と [）",
            ),
        ),
        act(
            &["I"],
            &[],
            t("Show play details", "プレイの詳しい情報を出す"),
        ),
        head(t("Section Practice", "区間練習")),
        act(
            &["←", "→"],
            &[],
            t("Move the section by 1 measure", "区間を 1 小節ずらす"),
        ),
        act(&[",", "."], &[], t("Change the speed", "速度を変える")),
    ]
}

fn results() -> Vec<Part> {
    vec![
        head(t("Results", "結果")),
        act(&["Enter"], &[CY], t("Back to song select", "選曲へ戻る")),
        act(
            &["←", "→"],
            &[HT, LT],
            t("Switch pages", "ページを切り替える"),
        ),
        twice(&["R"], SD, t("Play again", "もう一度遊ぶ")),
        twice(&["P"], RD, t("Section practice", "区間練習")),
        twice(&["V"], HH, t("Watch the replay", "リプレイを見る")),
        twice(
            &["O"],
            FT,
            t("Use the suggested offset", "おすすめの補正にする"),
        ),
        note(t(
            "The ×2 pads here ask first: CY for Yes, LC for No.",
            "ここの ×2 のパッドは、確認が出ます。CY で「はい」、LC で「いいえ」です。",
        )),
        head(t("Replays", "リプレイ")),
        act(&["Space"], &[CY], t("Play and pause", "再生・一時停止")),
        act(
            &["←", "→"],
            &[HT, LT],
            t("Go back or forward a few measures", "何小節か戻る・進む"),
        ),
        twice(&["P"], RD, t("Practice this part", "そこを区間練習する")),
        act(&["Esc"], &[LC], t("Back", "戻る")),
    ]
}

fn drills() -> Vec<Part> {
    vec![
        head(t("Drills", "基礎練習")),
        act(&["↑", "↓"], &[HT, LT], t("Choose a drill", "ドリルを選ぶ")),
        act(
            &["←", "→"],
            &[SD, FT],
            t("Change the tempo", "テンポを変える"),
        ),
        twice(&["Tab"], HH, t("Change the mode", "やり方を変える")),
        twice(&["H"], RD, t("Change the lead hand", "手順を変える")),
        act(&["Enter"], &[CY], t("Start", "始める")),
        act(&["Esc"], &[LC], t("Back", "戻る")),
    ]
}

fn anywhere() -> Vec<Part> {
    vec![
        head(t("Any Screen", "どの画面でも")),
        act(
            &["F11", "/", "Alt", "+", "Enter"],
            &[],
            t("Full screen ON or OFF", "フルスクリーンを切り替える"),
        ),
        act(
            &["F12"],
            &[],
            t("Save a screenshot", "スクリーンショットを保存する"),
        ),
        act(
            &["F9"],
            &[],
            t("Show FPS and latency", "FPS と遅延を表示する"),
        ),
    ]
}

fn keyboard_drums(config: &Config) -> Vec<Part> {
    let mut v = vec![head(t("Drumming on the Keyboard", "キーボードで叩く"))];
    let map = inputs::keyboard_map(config);
    for lane in LANES {
        let mut keys = Vec::new();
        for (code, _) in map.iter().filter(|(_, l)| *l == lane) {
            if !keys.is_empty() {
                keys.push("/".to_owned());
            }
            keys.push(inputs::key_label(*code));
        }
        if !keys.is_empty() {
            v.push(Part::Action(Action {
                keys,
                pads: vec![lane],
                twice: false,
                does: inputs::lane_label(lane).to_owned(),
            }));
        }
    }
    v.push(Part::Note(tf!(
        "Change these in Settings > Input > {}.",
        "このキーは、設定 ＞ 入力 ＞ {} で変えられます。",
        t("Pad & Key Mapping", "パッドとキーの割り当て")
    )));
    v
}

#[cfg(test)]
mod tests {
    use i18n::Lang;
    use winit::keyboard::KeyCode;

    use super::*;

    #[test]
    fn the_guide_page_is_in_the_screen_language() {
        // Windows では改行を CRLF にして取り出すので、行に分けて比べる
        let page = || {
            let file = url()
                .strip_prefix("https://github.com/check5004/DTXManiaST/blob/main/")
                .and_then(|p| p.strip_suffix("#get-started"))
                .unwrap();
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let text = std::fs::read_to_string(root.join(file)).unwrap();
            text.lines().map(str::to_owned).collect::<Vec<_>>()
        };
        let en = i18n::scoped(Lang::En);
        assert!(page().iter().any(|l| l == "## Get started"));
        drop(en);
        let _ja = i18n::scoped(Lang::Ja);
        // 日本語の見出しには、英語と同じ名前の印を置いてある
        let heading = ["<a id=\"get-started\"></a>", "", "## はじめかた"];
        assert!(page().windows(3).any(|w| w == heading));
    }

    #[test]
    fn the_list_is_the_same_in_both_languages() {
        let c = Config::default();
        let shape = |lang| {
            let _lang = i18n::scoped(lang);
            controls(&c)
                .iter()
                .map(|p| match p {
                    Part::Action(a) => format!("{:?} {:?} {}", a.keys, a.pads, a.twice),
                    Part::Heading(_) => "見出し".to_owned(),
                    _ => "文".to_owned(),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(shape(Lang::En), shape(Lang::Ja));
    }

    #[test]
    fn keyboard_drums_follow_the_mapping() {
        let mut c = Config::default();
        inputs::set_key(&mut c, KeyCode::KeyM, Some(SD));
        inputs::set_key(&mut c, KeyCode::KeyL, None);
        let list = keyboard_drums(&c);
        let keys = |lane: DrumLane| {
            list.iter().find_map(|p| match p {
                Part::Action(a) if a.pads[..] == [lane] => Some(a.keys.join(" ")),
                _ => None,
            })
        };
        assert_eq!(keys(SD).as_deref(), Some("D / M"));
        assert_eq!(keys(HT).as_deref(), Some("G"));
        // 外したキーは出さない
        assert_eq!(keys(RD), None);
    }
}
