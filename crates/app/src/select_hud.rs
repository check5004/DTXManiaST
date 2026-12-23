//! 選曲の画面の空いている所に出す表示。上の黒い帯に、選んでいる曲の BPM と長さ、今いる BOX と何曲目か。
//! 右の曲の並びの下に、操作の説明（最後に使ったのがパッドならパッド、キーボードならキーの名前）。
//! v2.0 の配置は動かさず、パネルやグラフにも重ねない。

use egui::{Color32, Rect, pos2, vec2};
use i18n::{t, tf};
use library::{Node, SortKind};
use winit::keyboard::KeyCode;

use crate::gfx::{Canvas, Gfx, Press};
use crate::settings_ui::{self as ui, Pad};
use crate::songs::SongList;

/// 操作の説明の左の端（難易度のパネルの右）。ここから画面の右の端まで
const LEGEND_X: f32 = 658.0;
/// 説明の中身を置ける右の端
const LEGEND_RIGHT: f32 = 1272.0;
/// 上の帯の、BPM の左の端（大きなジャケットの上）と、いる場所の左の端（曲の並びの上）
const SONG_X: f32 = 330.0;
const PLACE_X: f32 = 640.0;
/// いる場所の右の端。FPS と遅延の表示を出しているあいだは、その左まで
const PLACE_RIGHT: f32 = 1264.0;
const PLACE_RIGHT_MONITORED: f32 = 1010.0;

/// 演奏の間のテンポ。長く続いたもの、一番遅いもの、一番速いもの
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bpm {
    pub main: f64,
    pub low: f64,
    pub high: f64,
}

impl Bpm {
    /// 曲の頭から `end_ms` までのテンポ
    pub fn of(tempo: &dtx::TempoMap, end_ms: f64) -> Option<Self> {
        let events: Vec<(f64, f64)> = tempo.tempo_events().map(|(_, ms, bpm)| (ms, bpm)).collect();
        // 同じテンポに戻る曲では、合わせた長さで比べる
        let mut spans: Vec<(f64, f64)> = Vec::new();
        for (i, &(ms, bpm)) in events.iter().enumerate() {
            let next = events.get(i + 1).map_or(end_ms, |e| e.0).min(end_ms);
            let len = next - ms.max(0.0);
            if len <= 0.0 {
                continue;
            }
            match spans.iter_mut().find(|(b, _)| (*b - bpm).abs() < 0.01) {
                Some((_, sum)) => *sum += len,
                None => spans.push((bpm, len)),
            }
        }
        let main = spans.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
        let fold = |f: fn(f64, f64) -> f64| spans.iter().map(|s| s.0).reduce(f).unwrap_or(main);
        Some(Self {
            main,
            low: fold(f64::min),
            high: fold(f64::max),
        })
    }

    /// 変わるなら「(90–180)」
    fn range(self) -> Option<String> {
        let (low, high) = (self.low.round(), self.high.round());
        (high - low >= 1.0).then(|| format!("({low}–{high})"))
    }
}

/// 選んでいる曲について、上の帯に出すこと
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SongFacts {
    pub bpm: Option<Bpm>,
    /// 曲の長さ（ミリ秒。一時停止のメニューの「曲の位置」の終わりと同じ）
    pub length_ms: Option<f64>,
}

/// 今いる場所の名前と、その中の何番目か
pub fn place(songs: &SongList) -> (String, String) {
    let boxes = songs.breadcrumbs();
    // 頭文字だけでは何の並びか分からないので、並べ替えの名前から書く
    let by = match songs.sort() {
        SortKind::Title => Some(t("Title", "曲名")),
        SortKind::Artist => Some(t("Artist", "アーティスト")),
        _ => None,
    };
    let name = if songs.hits().is_some() {
        t("Search Results", "検索の結果").to_owned()
    } else if boxes.is_empty() {
        top_name(songs.sort()).to_owned()
    } else {
        let crumbs: Vec<&str> = by.into_iter().chain(boxes).collect();
        crumbs.join(t(" > ", " ＞ "))
    };
    let nodes = songs.nodes();
    let total = nodes.len();
    let only_songs = nodes.iter().all(|n| matches!(n, Node::Song(_)));
    let count = match (songs.place(), only_songs) {
        (Some(i), true) => tf!("{} / {total} songs", "{} / {total} 曲", i + 1),
        (Some(i), false) => format!("{} / {total}", i + 1),
        // 「<< 戻る」と「< ランダムに選ぶ >」では数だけ
        (None, true) if total == 1 => t("1 song", "1 曲").to_owned(),
        (None, true) => tf!("{total} songs", "{total} 曲"),
        (None, false) => String::new(),
    };
    (name, count)
}

/// 並べ替えの一番上の名前
fn top_name(sort: SortKind) -> &'static str {
    match sort {
        SortKind::Default => t("Song Folders", "曲のフォルダ"),
        SortKind::Box => "BOX",
        SortKind::Favorite => t("Favorites", "お気に入り"),
        SortKind::Title => t("Title", "曲名"),
        SortKind::Artist => t("Artist", "アーティスト"),
        SortKind::Difficulty => t("Difficulty", "難易度"),
        SortKind::Level => t("Level", "レベル"),
        SortKind::Player => t("Play History", "遊んだ記録"),
        SortKind::AllSongs => t("All Songs", "全曲"),
        SortKind::Skill => t("Skill", "スキル"),
    }
}

/// 分と秒（切り捨てずに丸める）
pub fn clock(ms: f64) -> String {
    let s = (ms / 1000.0).round().max(0.0) as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// 上の黒い帯。`monitored` は、右上に FPS と遅延を出している
pub fn band(
    c: &Canvas,
    g: &mut Gfx,
    facts: Option<SongFacts>,
    (name, count): (&str, &str),
    monitored: bool,
) {
    let small = ui::plain(12.5, ui::MUTED);
    let big = ui::bold(17.0, ui::TEXT);
    if let Some(facts) = facts {
        let mut x = SONG_X;
        if let Some(bpm) = facts.bpm {
            x += ui::text(c, g, "BPM", x, 10.5, &small, 60.0) + 6.0;
            x += ui::text(c, g, &format!("{}", bpm.main.round()), x, 6.5, &big, 90.0) + 5.0;
            if let Some(range) = bpm.range() {
                x += ui::text(c, g, &range, x, 10.0, &ui::plain(13.0, ui::DIM), 90.0);
            }
            x += 24.0;
        }
        if let Some(ms) = facts.length_ms {
            x += ui::text(c, g, t("Length", "長さ"), x, 10.5, &small, 60.0) + 6.0;
            ui::text(c, g, &clock(ms), x, 6.5, &big, 90.0);
        }
    }
    let mut x = PLACE_X;
    ui::icon(
        c,
        ui::Icon::Folder,
        x,
        6.0,
        21.0,
        Color32::from_rgb(170, 255, 90),
    );
    x += 28.0;
    let count_style = ui::plain(13.5, ui::MUTED);
    let count_w = ui::text_width(g, count, &count_style);
    let right = if monitored {
        PLACE_RIGHT_MONITORED
    } else {
        PLACE_RIGHT
    };
    x += ui::text(c, g, name, x, 6.5, &big, right - x - count_w - 12.0) + 12.0;
    ui::text(c, g, count, x, 9.5, &count_style, count_w);
}

/// 操作の説明 1 つ。パッドかキーの無いものは、それを使っているときには出さない
pub struct Hint {
    pub pads: &'static [Pad],
    pub pad_does: &'static str,
    pub keys: &'static [(&'static str, KeyCode)],
    pub key_does: &'static str,
}

impl Hint {
    /// パッドでもキーでも同じ名前の操作
    pub fn new(
        pads: &'static [Pad],
        keys: &'static [(&'static str, KeyCode)],
        does: &'static str,
    ) -> Self {
        Self {
            pads,
            pad_does: does,
            keys,
            key_does: does,
        }
    }
}

pub const UP_DOWN: &[(&str, KeyCode)] = &[("↑", KeyCode::ArrowUp), ("↓", KeyCode::ArrowDown)];
pub const ENTER: &[(&str, KeyCode)] = &[("Enter", KeyCode::Enter)];
pub const ESC: &[(&str, KeyCode)] = &[("Esc", KeyCode::Escape)];

/// 選曲の操作。`searching` は検索の欄を開いている
pub fn hints(searching: bool) -> Vec<Hint> {
    const LEFT_RIGHT: &[(&str, KeyCode)] = &[("←", KeyCode::ArrowLeft), ("→", KeyCode::ArrowRight)];
    let mut out = vec![
        Hint::new(&[Pad::HT, Pad::LT], UP_DOWN, t("Song", "曲")),
        Hint::new(&[Pad::CY], ENTER, t("Select", "決定")),
        Hint {
            pads: &[Pad::HH],
            pad_does: t("Difficulty ×2", "2 回で難易度"),
            keys: &[("Tab", KeyCode::Tab)],
            key_does: t("Difficulty", "難易度"),
        },
    ];
    if !searching {
        let sort = t("Sort", "並べ替え");
        out.push(Hint::new(&[Pad::SD, Pad::FT], LEFT_RIGHT, sort));
    }
    out.push(Hint::new(
        &[Pad::RD],
        &[("F2", KeyCode::F2)],
        t("Practice & More", "練習・設定"),
    ));
    if searching {
        out.push(Hint::new(
            &[Pad::LC],
            ESC,
            t("Close Search", "検索を閉じる"),
        ));
    } else {
        // 検索は字を打つので、キーボードを使っているときだけ
        out.push(Hint::new(&[], &[("F3", KeyCode::F3)], t("Search", "検索")));
        out.push(Hint::new(&[Pad::LC], ESC, t("Back", "戻る")));
    }
    out
}

/// 曲の並びの下の、操作の説明。`pads` ならパッドの名前、そうでなければキーの名前で。マウスでも押せる
pub fn legend(c: &Canvas, g: &mut Gfx, hints: &[Hint], pads: bool) {
    const Y: f32 = ui::LEGEND_Y;
    const FADE: f32 = 24.0;
    let ground = Color32::from_black_alpha(225);
    let left = LEGEND_X - 20.0;
    ui::hgrad(c, left, Y, FADE, ui::LEGEND_H, Color32::TRANSPARENT, ground);
    c.fill(left + FADE, Y, 1280.0 - left - FADE, ui::LEGEND_H, ground);
    let chip = ui::bold(12.5, Color32::from_rgb(20, 18, 26));
    let label = ui::plain(13.0, ui::TEXT);
    // 1 つぶんの、印（名前、色、押したときのもの）と、することの名前
    type Mark = (&'static str, Color32, Press);
    let items: Vec<(Vec<Mark>, &str)> = hints
        .iter()
        .filter_map(|h| {
            let (marks, does): (Vec<Mark>, _) = if pads {
                let mark = |&p: &Pad| (p.name(), p.color(), Press::Pad(p));
                (h.pads.iter().map(mark).collect(), h.pad_does)
            } else {
                let color = Color32::from_rgb(226, 224, 236);
                let mark =
                    |&(name, code): &(&'static str, KeyCode)| (name, color, Press::Key(code));
                (h.keys.iter().map(mark).collect(), h.key_does)
            };
            (!marks.is_empty()).then_some((marks, does))
        })
        .collect();
    let mark_w = |g: &mut Gfx, name: &str| (ui::text_width(g, name, &chip) + 10.0).max(19.0);
    let fixed: f32 = items
        .iter()
        .map(|(marks, _)| marks.iter().map(|m| mark_w(g, m.0) + 2.0).sum::<f32>() + 3.0 + 9.0)
        .sum::<f32>()
        - 9.0;
    let labels: f32 = items
        .iter()
        .map(|(_, does)| ui::text_width(g, does, &label))
        .sum();
    // 収まらなければ、することの名前を横に縮める
    let squeeze = ((LEGEND_RIGHT - LEGEND_X - fixed) / labels.max(1.0)).min(1.0);
    let mut x = LEGEND_X;
    for (marks, does) in items {
        let start = x;
        let one = (marks.len() == 1).then(|| marks[0].2);
        for (name, color, press) in marks {
            let w = mark_w(g, name);
            let round = if pads { 9.0 } else { 4.0 };
            ui::round_fill(c, x, Y + 6.0, w, 18.0, round, color);
            ui::text_center(c, g, name, x + w / 2.0, Y + 7.0, &chip, w);
            let area = Rect::from_min_size(pos2(x - 1.0, Y), vec2(w + 2.0, ui::LEGEND_H));
            g.pressable(area, press);
            x += w + 2.0;
        }
        x += 3.0;
        let w = ui::text_width(g, does, &label) * squeeze;
        ui::text(c, g, does, x, Y + 7.0, &label, w);
        x += w + 9.0;
        // 印が 1 つなら、名前のほうを押してもよい
        if let Some(press) = one {
            let area = Rect::from_min_max(pos2(start - 4.0, Y), pos2(x - 5.0, 720.0));
            g.pressable(area, press);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bpm(text: &str, end_ms: f64) -> Option<Bpm> {
        let chart = dtx::load(text.as_bytes());
        Bpm::of(&dtx::TempoMap::build(&chart), end_ms)
    }

    #[test]
    fn the_bpm_is_the_one_that_lasts_longest() {
        // ずっと 120
        let b = bpm("#BPM: 120\n#00111: 01\n", 8000.0).unwrap();
        assert_eq!((b.main, b.low, b.high), (120.0, 120.0, 120.0));
        assert_eq!(b.range(), None);
        // 120 で 2 小節（4 秒）、240 で 1 小節（1 秒）、あとは 60
        let text = "#BPM: 120\n#BPM01: 240\n#BPM02: 60\n#00208: 01\n#00308: 02\n#00511: 01\n";
        let b = bpm(text, 4000.0 + 1000.0 + 8000.0).unwrap();
        assert_eq!((b.main, b.low, b.high), (60.0, 60.0, 240.0));
        assert_eq!(b.range().as_deref(), Some("(60–240)"));
        // 曲の終わりより後のテンポは数えない
        let b = bpm(text, 4500.0).unwrap();
        assert_eq!((b.main, b.low, b.high), (120.0, 120.0, 240.0));
    }

    #[test]
    fn lengths_read_as_minutes_and_seconds() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(56_400.0), "0:56");
        assert_eq!(clock(59_600.0), "1:00");
        assert_eq!(clock(605_000.0), "10:05");
    }
}
