//! ドラムのレーンに無い音（スプラッシュ・チャイナ・クラップなど。[`dtx::SoundKind`]）の、画面に出す名前と扱い。
//!
//! スプラッシュやチャイナは、追加のシンバルのパッドに割り当てて叩ける（割り当てなければ元のレーンのパッドで叩く）。
//! クラップやタンバリンのように叩けない音は、自動で鳴らして判定に入れない（設定で種類ごとに選ぶ）。

use std::path::Path;

use anyhow::{Context, Result};
use dtx::{DrumLane, EXTRA_LANES, ExtraLanes, KindSet, SoundKind, TempoMap};
use i18n::{t, tf};

/// 特殊な音の種類の扱い（設定の選択肢と同じ並び）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KindPlace {
    /// 置かれたレーンで叩く
    #[default]
    Play,
    /// 追加レーン（0 が 1 本目）に出して叩く
    Lane(usize),
    /// 自動で鳴らし、判定に入れない
    Auto,
}

impl KindPlace {
    /// 設定の選択肢の番号から
    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Lane(0),
            2 => Self::Lane(1),
            3 => Self::Auto,
            _ => Self::Play,
        }
    }

    /// 設定の選択肢の番号
    pub fn index(self) -> usize {
        match self {
            Self::Play => 0,
            Self::Lane(i) => 1 + i.min(EXTRA_LANES - 1),
            Self::Auto => 3,
        }
    }

    /// 追加レーンを `lanes` 本使うときの選択肢（叩く・追加レーン 1・追加レーン 2・自動のうち、使えるもの）
    pub fn choices(lanes: usize) -> Vec<Self> {
        let lanes = lanes.min(EXTRA_LANES);
        std::iter::once(Self::Play)
            .chain((0..lanes).map(Self::Lane))
            .chain(std::iter::once(Self::Auto))
            .collect()
    }

    /// 追加レーンを `lanes` 本使うときの扱い（使わない追加レーンなら、置かれたレーンで叩く）
    pub fn within(self, lanes: usize) -> Self {
        match self {
            Self::Lane(i) if i >= lanes => Self::Play,
            p => p,
        }
    }

    /// 追加レーンを `lanes` 本使うときの選択肢で、ひとつ進める（`step` が負なら戻す。端で回る）
    pub fn step(self, step: i32, lanes: usize) -> Self {
        let choices = Self::choices(lanes);
        let at = choices
            .iter()
            .position(|&p| p == self.within(lanes))
            .unwrap_or(0);
        choices[(at as i32 + step).rem_euclid(choices.len() as i32) as usize]
    }

    /// 記録に書く名前（一度出したら変えない）
    pub fn key(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Lane(0) => "lane1",
            Self::Lane(_) => "lane2",
            Self::Auto => "auto",
        }
    }

    /// [`KindPlace::key`] の逆
    pub fn from_key(key: &str) -> Option<Self> {
        (0..4).map(Self::from_index).find(|p| p.key() == key)
    }

    /// 画面に出す名前（叩く・追加レーン 1・追加レーン 2・自動）
    pub fn label(self) -> &'static str {
        match self {
            Self::Play => t("Play", "叩く"),
            Self::Lane(0) => t("Extra 1", "追加レーン 1"),
            Self::Lane(_) => t("Extra 2", "追加レーン 2"),
            Self::Auto => t("Auto", "自動"),
        }
    }
}

/// この曲だけの扱い（記録に残す）を文字にする: `splash=lane1,clap=auto`
pub fn encode_song_places(kinds: &[(SoundKind, KindPlace)]) -> String {
    kinds
        .iter()
        .map(|(k, p)| format!("{}={}", k.key(), p.key()))
        .collect::<Vec<_>>()
        .join(",")
}

/// [`encode_song_places`] の逆（読めない所は飛ばす）
pub fn decode_song_places(s: &str) -> Vec<(SoundKind, KindPlace)> {
    s.split(',')
        .filter_map(|part| {
            let (k, p) = part.split_once('=')?;
            Some((
                SoundKind::from_key(k.trim())?,
                KindPlace::from_key(p.trim())?,
            ))
        })
        .collect()
}

/// この曲で使う扱い。種類ごとに、この曲だけの扱い `song` があればそれ、無ければ譜面が決めた追加レーン `chart`
/// （使う設定 `use_chart` のとき）、どちらも無ければ全部の曲の設定 `global`。
/// 追加レーンは `lanes` 本まで使い、それより後の追加レーンの種類は置かれたレーンで叩く
pub fn song_places(
    global: KindPlaces,
    song: &[(SoundKind, KindPlace)],
    chart: Option<ExtraLanes>,
    use_chart: bool,
    lanes: usize,
) -> KindPlaces {
    let mut out = match chart {
        Some(c) if use_chart => global.with_chart(&c),
        _ => global,
    };
    for &(k, p) in song {
        out.set(k, p);
    }
    out.within(lanes)
}

/// 曲の記録に残す扱い。読み込みの画面で選んだ扱い `chosen` のうち、曲の記録が無いときの扱い `base`
/// （全部の曲の設定と譜面の追加レーン）と違う種類だけを、記録に残っている扱い `old` に重ねる。
/// 同じにした種類は記録から外す（あとで設定を変えたら、その曲にも効くように）。`chosen` に無い種類は
/// `old` のまま（難易度ごとに種類が違っても、ほかの難易度で選んだ扱いを消さないように）
pub fn song_places_to_keep(
    old: &[(SoundKind, KindPlace)],
    chosen: &[(SoundKind, KindPlace)],
    base: KindPlaces,
) -> Vec<(SoundKind, KindPlace)> {
    let mut out: Vec<_> = old
        .iter()
        .copied()
        .filter(|(k, _)| !chosen.iter().any(|(c, _)| c == k))
        .collect();
    out.extend(chosen.iter().copied().filter(|&(k, p)| base.get(k) != p));
    out.sort_by_key(|&(k, _)| kind_index(k));
    out
}

/// 特殊な音の種類ごとの扱い（[`SoundKind::ALL`] の並び）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KindPlaces(pub [KindPlace; 7]);

impl KindPlaces {
    pub fn get(&self, kind: SoundKind) -> KindPlace {
        self.0[kind_index(kind)]
    }

    pub fn set(&mut self, kind: SoundKind, place: KindPlace) {
        self.0[kind_index(kind)] = place;
    }

    /// 追加レーンを `lanes` 本使うときの扱い（[`KindPlace::within`]）
    pub fn within(self, lanes: usize) -> Self {
        Self(self.0.map(|p| p.within(lanes)))
    }

    /// 自動で鳴らす種類
    pub fn auto_kinds(&self) -> Vec<SoundKind> {
        SoundKind::ALL
            .into_iter()
            .filter(|&k| self.get(k) == KindPlace::Auto)
            .collect()
    }

    /// 追加レーンに出す種類
    pub fn extra_lanes(&self) -> ExtraLanes {
        let mut out = ExtraLanes::NONE;
        for k in SoundKind::ALL {
            if let KindPlace::Lane(i) = self.get(k) {
                out.set(k, Some(i));
            }
        }
        out
    }

    /// 曲で決めた追加レーン `chart` を使った扱い。自動にした種類は自動のまま、ほかは曲で決めたレーンにする
    /// （曲で追加レーンに出さない種類は、置かれたレーン）
    pub fn with_chart(mut self, chart: &ExtraLanes) -> Self {
        for k in SoundKind::ALL {
            if self.get(k) != KindPlace::Auto {
                let place = chart.lane_of(k).map_or(KindPlace::Play, KindPlace::Lane);
                self.set(k, place);
            }
        }
        self
    }
}

fn kind_index(kind: SoundKind) -> usize {
    SoundKind::ALL.iter().position(|&k| k == kind).unwrap_or(0)
}

/// 曲にある特殊な音の 1 種類
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindCount {
    pub kind: SoundKind,
    /// 音符の数
    pub notes: usize,
    /// 置かれたレーン（多い順）
    pub lanes: Vec<DrumLane>,
}

/// 譜面 `path` にある特殊な音を [`SoundKind::ALL`] の順に数え（無ければ空）、譜面が決めた追加レーンも読む
pub fn count_song(path: &Path) -> Result<(Vec<KindCount>, Option<ExtraLanes>)> {
    let bytes = std::fs::read(path)
        .with_context(|| tf!("Cannot read {}", "{} を読み込めません", path.display()))?;
    let chart = dtx::load(&bytes);
    let notes = TempoMap::build(&chart).drum_notes(&chart);
    let kinds = chart.sound_kinds(&notes);
    Ok((count_notes(&notes, &kinds), chart.extra_lanes()))
}

/// 音符 `notes` のうち、音の種類 `kinds` の音符を種類ごとに数える
pub fn count_notes(
    notes: &[dtx::DrumNote],
    kinds: &std::collections::HashMap<(u16, DrumLane), SoundKind>,
) -> Vec<KindCount> {
    SoundKind::ALL
        .into_iter()
        .filter_map(|kind| {
            let mut per_lane = [0usize; 12];
            for n in notes {
                if kinds.get(&(n.wav, n.lane)) == Some(&kind) {
                    per_lane[n.lane as usize] += 1;
                }
            }
            let total: usize = per_lane.iter().sum();
            let mut lanes: Vec<DrumLane> = DrumLane::ALL
                .into_iter()
                .filter(|&l| per_lane[l as usize] > 0)
                .collect();
            lanes.sort_by_key(|&l| std::cmp::Reverse(per_lane[l as usize]));
            (total > 0).then_some(KindCount {
                kind,
                notes: total,
                lanes,
            })
        })
        .collect()
}

/// 「CY・LC に 48 個」
pub fn where_text(c: &KindCount) -> String {
    let lanes = c
        .lanes
        .iter()
        .map(|l| l.name())
        .collect::<Vec<_>>()
        .join(t(", ", "・"));
    let n = c.notes;
    tf!("{n} in {lanes}", "{lanes} に {n} 個")
}

/// 「チャイナ 追加レーン 1・クラップ 自動」（`places` は種類ごとの扱い）。
/// 3 種類からは「叩く 1 種類・追加レーン 1 種類・自動 1 種類」
pub fn summary(counts: &[KindCount], places: &KindPlaces) -> String {
    if counts.len() > 2 {
        let n = |f: fn(KindPlace) -> bool| counts.iter().filter(|c| f(places.get(c.kind))).count();
        let (p, l, a) = (
            n(|p| p == KindPlace::Play),
            n(|p| matches!(p, KindPlace::Lane(_))),
            n(|p| p == KindPlace::Auto),
        );
        let mut parts = Vec::new();
        if p > 0 {
            parts.push(tf!("Play {p}", "叩く {p} 種類"));
        }
        if l > 0 {
            parts.push(tf!("Extra Lanes {l}", "追加レーン {l} 種類"));
        }
        if a > 0 {
            parts.push(tf!("Auto {a}", "自動 {a} 種類"));
        }
        return parts.join(t(" · ", "・"));
    }
    counts
        .iter()
        .map(|c| {
            let (kind, how) = (label(c.kind), places.get(c.kind).label());
            tf!("{kind}: {how}", "{kind} {how}")
        })
        .collect::<Vec<_>>()
        .join(t(" · ", "・"))
}

/// 音の種類の名前
pub fn label(kind: SoundKind) -> &'static str {
    match kind {
        SoundKind::Splash => t("Splash", "スプラッシュ"),
        SoundKind::China => t("China", "チャイナ"),
        SoundKind::Cowbell => t("Cowbell", "カウベル"),
        SoundKind::Clap => t("Clap", "クラップ"),
        SoundKind::Tambourine => t("Tambourine", "タンバリン"),
        SoundKind::Shaker => t("Shaker", "シェイカー"),
        SoundKind::Percussion => t("Percussion", "パーカッション"),
    }
}

/// 音の種類の組の名前（1 つならその名前、すべてなら「特殊な音すべて」、ほかは並べる）
pub fn set_label(kinds: KindSet) -> String {
    if kinds == KindSet::ALL {
        return t("All Special Sounds", "特殊な音すべて").to_owned();
    }
    kinds
        .iter()
        .map(label)
        .collect::<Vec<_>>()
        .join(t(", ", "・"))
}

/// 譜面にその種類の音符が無いときに、種類のパッドの空打ちを数えるレーン（作者がよく置くレーン）
pub fn usual_lane(kind: SoundKind) -> DrumLane {
    match kind {
        SoundKind::Splash | SoundKind::China => DrumLane::CY,
        SoundKind::Cowbell => DrumLane::RD,
        SoundKind::Clap => DrumLane::SD,
        SoundKind::Tambourine | SoundKind::Shaker => DrumLane::HH,
        SoundKind::Percussion => DrumLane::HT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_counted_with_their_lanes() {
        // BPM 120。CY と LC にチャイナ（CY に 2 個、LC に 1 個）、HT にクラップ 2 個、ふつうのクラッシュ 1 個
        let text = "#BPM 120\n#WAV01 crash.ogg\n#WAV02 China_52.ogg\n#WAV03 HandClap.ogg\n\
                    #00116: 01020002\n#0011A: 00000200\n#00114: 00030003\n";
        let path = std::env::temp_dir().join(format!("nxt-kind-count-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let (counts, lanes) = count_song(&path).unwrap();
        assert_eq!(lanes, None);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            counts,
            vec![
                KindCount {
                    kind: SoundKind::China,
                    notes: 3,
                    lanes: vec![DrumLane::CY, DrumLane::LC],
                },
                KindCount {
                    kind: SoundKind::Clap,
                    notes: 2,
                    lanes: vec![DrumLane::HT],
                },
            ]
        );
        let _ja = i18n::scoped(i18n::Lang::Ja);
        assert_eq!(where_text(&counts[0]), "CY・LC に 3 個");
        let places = |list: &[(SoundKind, KindPlace)]| {
            let mut p = KindPlaces::default();
            for &(k, place) in list {
                p.set(k, place);
            }
            p
        };
        assert_eq!(
            summary(&counts, &places(&[(SoundKind::Clap, KindPlace::Auto)])),
            "チャイナ 叩く・クラップ 自動"
        );
        assert_eq!(
            summary(&counts, &places(&[(SoundKind::China, KindPlace::Lane(1))])),
            "チャイナ 追加レーン 2・クラップ 叩く"
        );
        // 3 種類からは数だけ
        let mut more = counts.clone();
        more.push(KindCount {
            kind: SoundKind::Tambourine,
            notes: 1,
            lanes: vec![DrumLane::HH],
        });
        assert_eq!(
            summary(
                &more,
                &places(&[
                    (SoundKind::Clap, KindPlace::Auto),
                    (SoundKind::Tambourine, KindPlace::Auto)
                ])
            ),
            "叩く 1 種類・自動 2 種類"
        );
        assert_eq!(
            summary(
                &more,
                &places(&[
                    (SoundKind::China, KindPlace::Lane(0)),
                    (SoundKind::Clap, KindPlace::Auto)
                ])
            ),
            "叩く 1 種類・追加レーン 1 種類・自動 1 種類"
        );
        assert_eq!(summary(&more, &KindPlaces::default()), "叩く 3 種類");
    }

    #[test]
    fn song_places_prefer_the_song_then_the_chart() {
        use SoundKind::*;
        let mut global = KindPlaces::default();
        global.set(Splash, KindPlace::Lane(1));
        global.set(Clap, KindPlace::Auto);
        let mut chart = ExtraLanes::NONE;
        chart.set(China, Some(0));
        chart.set(Clap, Some(1));
        // 譜面の追加レーンを使う: 自動のクラップは自動のまま、スプラッシュは譜面で出さないので元のレーン
        let p = song_places(global, &[], Some(chart), true, 2);
        assert_eq!(
            (p.get(Splash), p.get(China), p.get(Clap)),
            (KindPlace::Play, KindPlace::Lane(0), KindPlace::Auto)
        );
        // 使わない設定なら全部の曲の設定
        assert_eq!(song_places(global, &[], Some(chart), false, 2), global);
        // この曲だけの扱いがいちばん強い（書いていない種類は譜面、譜面を使わなければ全部の曲の設定）
        let p = song_places(global, &[(Clap, KindPlace::Lane(0))], Some(chart), true, 2);
        assert_eq!(
            (p.get(Splash), p.get(China), p.get(Clap)),
            (KindPlace::Play, KindPlace::Lane(0), KindPlace::Lane(0))
        );
        let p = song_places(global, &[(Clap, KindPlace::Lane(0))], Some(chart), false, 2);
        assert_eq!(
            (p.get(Splash), p.get(China), p.get(Clap)),
            (KindPlace::Lane(1), KindPlace::Play, KindPlace::Lane(0))
        );
        // 追加レーンを 1 本だけ使うなら、2 本目の種類は元のレーン。使わないなら全部元のレーン（自動は自動）
        let p = song_places(global, &[(Clap, KindPlace::Lane(0))], Some(chart), false, 1);
        assert_eq!(
            (p.get(Splash), p.get(China), p.get(Clap)),
            (KindPlace::Play, KindPlace::Play, KindPlace::Lane(0))
        );
        let p = song_places(global, &[], Some(chart), true, 0);
        assert_eq!(
            (p.get(Splash), p.get(China), p.get(Clap)),
            (KindPlace::Play, KindPlace::Play, KindPlace::Auto)
        );
        assert!(p.extra_lanes().is_empty());
    }

    #[test]
    fn choices_follow_the_number_of_extra_lanes() {
        use KindPlace::*;
        assert_eq!(KindPlace::choices(0), [Play, Auto]);
        assert_eq!(KindPlace::choices(1), [Play, Lane(0), Auto]);
        assert_eq!(KindPlace::choices(2), [Play, Lane(0), Lane(1), Auto]);
        // 叩く → 追加レーン 1 → 自動 → 叩く（1 本のとき）。使わない追加レーンにしていた種類は叩くから進む
        assert_eq!(Play.step(1, 1), Lane(0));
        assert_eq!(Lane(0).step(1, 1), Auto);
        assert_eq!(Auto.step(1, 1), Play);
        assert_eq!(Play.step(-1, 0), Auto);
        assert_eq!(Lane(1).step(1, 1), Lane(0));
        assert_eq!(Lane(1).step(1, 2), Auto);
    }

    #[test]
    fn choices_of_one_difficulty_keep_the_others() {
        use SoundKind::*;
        // MASTER にだけチャイナがあり、BASIC でスプラッシュを選び直した
        let old = vec![(Splash, KindPlace::Lane(0)), (China, KindPlace::Lane(1))];
        let chosen = vec![(Splash, KindPlace::Auto)];
        let base = KindPlaces::default();
        assert_eq!(
            song_places_to_keep(&old, &chosen, base),
            vec![(Splash, KindPlace::Auto), (China, KindPlace::Lane(1))]
        );
        assert_eq!(song_places_to_keep(&[], &chosen, base), chosen);
    }

    #[test]
    fn only_choices_that_differ_from_the_settings_are_kept() {
        use SoundKind::*;
        let mut base = KindPlaces::default();
        base.set(Clap, KindPlace::Auto);
        // 設定のままにした種類は覚えない（前に覚えていた扱いも外す）
        let old = vec![(China, KindPlace::Lane(0)), (Clap, KindPlace::Play)];
        let chosen = vec![(China, KindPlace::Play), (Clap, KindPlace::Auto)];
        assert_eq!(song_places_to_keep(&old, &chosen, base), vec![]);
        // 違うものだけ覚える
        let chosen = vec![(China, KindPlace::Lane(1)), (Clap, KindPlace::Auto)];
        assert_eq!(
            song_places_to_keep(&[], &chosen, base),
            vec![(China, KindPlace::Lane(1))]
        );
    }

    #[test]
    fn song_places_are_written_and_read_back() {
        use SoundKind::*;
        let kinds = vec![(Splash, KindPlace::Lane(0)), (Clap, KindPlace::Auto)];
        let s = encode_song_places(&kinds);
        assert_eq!(s, "splash=lane1,clap=auto");
        assert_eq!(decode_song_places(&s), kinds);
        // 読めない所は飛ばす
        assert_eq!(
            decode_song_places("splash=lane9,gong=auto,china=lane2"),
            vec![(China, KindPlace::Lane(1))]
        );
    }

    #[test]
    fn every_kind_has_a_name_and_a_lane() {
        for k in SoundKind::ALL {
            assert!(!label(k).is_empty());
            let _ = usual_lane(k);
        }
    }
}
