//! 特殊な音を譜面の音で鳴らすとき（設定「特殊な音を叩いたときの音」）、音源のパッドの音をいつ消していつ戻すか。
//!
//! 譜面の音にした種類の音符を叩くパッドは、その音符の前に音源（Roland V71・V51・V31）の音量を -INF にし、
//! 電子ドラムの音で鳴らす音符の前に元の音量へ戻す。アプリはその音符の譜面の音を鳴らす。
//!
//! - どのパッドで叩くつもりの音符か: 入力でその種類に割り当てたパッド（特殊な音のパッド・追加レーンのパッド）。
//!   その機器にそういうパッドが無ければ、置かれたレーンのパッド
//! - 切り替えは鳴らし方の変わる所だけ（音源は書き換えをそのつど本体に保存するので、回数を少なく）。
//!   譜面の音の音符しか叩かないパッドなら、最初の音符の前に消して曲の終わりまでそのまま
//! - 切り替えるのは、次の音符を叩ける幅（判定の POOR の幅）が始まるより [`LEAD_MS`] 前。測定（V51、issue #113）では、
//!   -INF にしてから 20 ms 後に叩いた音はもう鳴らなかった
//! - 前の音符との間が狭ければ、前の音符の少しあと（[`AFTER_MS`]）に切り替える。ただし次の音符の [`CLOSE_MS`] 前より遅くはしない
//!
//! 曲の時刻だけで決め、音源とのやり取りは [`crate::module_kits`] が受け持つ。

use std::collections::{BTreeMap, BTreeSet};

use drum_module::vseries::Unit;
use dtx::{DrumLane, KindSet, SoundKind};
use engine::input::Target;

/// 切り替えを、次の音符を叩ける幅の始まりよりこれだけ前に
pub const LEAD_MS: f64 = 25.0;
/// 前の音符との間が狭いときは、前の音符からこれだけあとに切り替える（少し遅れて叩いても前の鳴らし方のまま）
pub const AFTER_MS: f64 = 40.0;
/// どんなに間が狭くても、次の音符のこれだけ前には切り替える
pub const CLOSE_MS: f64 = 45.0;
/// 画面のフレームごとに、曲の時刻のこれだけ先までの切り替えを送る（フレームの間隔より長く）
pub const AHEAD_MS: f64 = 50.0;

/// 曲の音符 1 つ（判定にかける音符。自動のレーンの音符は入れない）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SongNote {
    pub ms: f64,
    pub lane: DrumLane,
    /// 特殊な音の種類（スプラッシュなど）。普通の音符は None
    pub kind: Option<SoundKind>,
    /// この曲でその種類を出している追加レーン（0 が 1 本目）
    pub extra: Option<usize>,
}

/// 音源のつないでいる機器の割り当てのうち、特殊な音のための専用のパッドが受け持つ種類。
/// その種類の音符は専用のパッドで叩くつもりとみなし、置かれたレーンのパッドは消さない
pub fn dedicated(targets: impl IntoIterator<Item = Target>, notes: &[SongNote]) -> KindSet {
    let mut out = KindSet::EMPTY;
    for t in targets {
        match t {
            Target::Kinds(k) => out = out.union(k),
            Target::Extra(i) => {
                for n in notes {
                    if let (Some(k), Some(e)) = (n.kind, n.extra)
                        && e == usize::from(i)
                    {
                        out = out.union(KindSet::one(k));
                    }
                }
            }
            Target::Lane(_) => {}
        }
    }
    out
}

/// 割り当て先 `t` のパッドで叩くつもりの音符か
pub fn meant(t: Target, n: &SongNote, dedicated: KindSet) -> bool {
    match t {
        Target::Lane(l) => n.lane == l && n.kind.is_none_or(|k| !dedicated.contains(k)),
        Target::Kinds(set) => n.kind.is_some_and(|k| set.contains(k)),
        Target::Extra(i) => n.kind.is_some() && n.extra == Some(usize::from(i)),
    }
}

/// 割り当て先 `t` のパッドで、譜面の音で鳴らす音符（種類が `chart`）を叩くことがあるか
pub fn needs(t: Target, notes: &[SongNote], dedicated: KindSet, chart: KindSet) -> bool {
    notes
        .iter()
        .any(|n| n.kind.is_some_and(|k| chart.contains(k)) && meant(t, n, dedicated))
}

/// パッドの音を消す（true）か鳴らすか、の切り替え。時刻は曲の時刻（ミリ秒）で、時刻の順
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub switches: Vec<(f64, bool)>,
}

impl Plan {
    /// パッドで叩く音符（曲の時刻、譜面の音で鳴らすか）から。`early_ms` は音符を叩ける幅の、音符より前の長さ
    pub fn new(notes: &[(f64, bool)], early_ms: f64) -> Self {
        let mut notes = notes.to_vec();
        // 同じ時刻なら、譜面の音で鳴らすほうを後に（消したままになる。消したパッドで叩いた音はアプリが鳴らす）
        notes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut switches: Vec<(f64, bool)> = Vec::new();
        let mut muted = false;
        let mut prev: Option<f64> = None;
        for &(ms, chart) in &notes {
            if chart != muted {
                let ideal = ms - early_ms - LEAD_MS;
                let deadline = ms - CLOSE_MS;
                let at = match prev {
                    Some(p) => ideal.max((p + AFTER_MS).min(deadline)),
                    None => ideal,
                };
                // 前の切り替えより前にはしない（間がとても狭いとき）
                let at = switches.last().map_or(at, |&(t, _)| at.max(t));
                switches.push((at, chart));
                muted = chart;
            }
            prev = Some(ms);
        }
        Self { switches }
    }

    /// 曲の時刻 `ms` に消しているか
    pub fn muted_at(&self, ms: f64) -> bool {
        let i = self.switches.partition_point(|&(t, _)| t <= ms);
        i > 0 && self.switches[i - 1].1
    }

    /// 切り替えの回数
    pub fn len(&self) -> usize {
        self.switches.len()
    }
}

/// 音源の音の単位の組 1 つ（同じ割り当て先のパッドで鳴る単位をまとめたもの）
#[derive(Debug, Clone, PartialEq)]
struct Group {
    /// この単位を鳴らすパッドの割り当て先
    targets: Vec<Target>,
    units: Vec<Unit>,
    plan: Plan,
    /// 音源に送った状態（消しているか）
    sent: bool,
}

/// 曲を遊んでいるあいだの、パッドの音の消し方
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PadMute {
    groups: Vec<Group>,
    /// 音源に送った切り替えの数（ログ用）
    pub writes: usize,
}

/// 音源から読んだこと: ノート番号ごとの音の単位（その機器の割り当てのノート全部）と、音量を覚えた（消せる）単位
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Units {
    pub by_note: Vec<(u8, Vec<Unit>)>,
    pub ready: Vec<Unit>,
}

impl PadMute {
    /// `targets` はその機器の割り当て（ノート番号→割り当て先）、`chart` は譜面の音で鳴らす種類
    pub fn new(
        units: &Units,
        targets: &BTreeMap<u8, Target>,
        notes: &[SongNote],
        chart: KindSet,
        early_ms: f64,
    ) -> Self {
        let dedicated = dedicated(targets.values().copied(), notes);
        // 単位ごとに、その単位を鳴らすパッドの割り当て先
        let mut by_unit: BTreeMap<Unit, BTreeSet<Target>> = BTreeMap::new();
        for (note, us) in &units.by_note {
            let Some(&t) = targets.get(note) else {
                continue;
            };
            for &u in us {
                if units.ready.contains(&u) {
                    by_unit.entry(u).or_default().insert(t);
                }
            }
        }
        // 割り当て先が同じ単位はまとめる
        let mut groups: Vec<Group> = Vec::new();
        for (u, ts) in by_unit {
            let ts: Vec<Target> = ts.into_iter().collect();
            if !ts.iter().any(|&t| needs(t, notes, dedicated, chart)) {
                continue;
            }
            if let Some(g) = groups.iter_mut().find(|g| g.targets == ts) {
                g.units.push(u);
                continue;
            }
            let pad: Vec<(f64, bool)> = notes
                .iter()
                .filter(|n| ts.iter().any(|&t| meant(t, n, dedicated)))
                .map(|n| (n.ms, n.kind.is_some_and(|k| chart.contains(k))))
                .collect();
            groups.push(Group {
                targets: ts,
                units: vec![u],
                plan: Plan::new(&pad, early_ms),
                sent: false,
            });
        }
        Self { groups, writes: 0 }
    }

    /// 消すことのある単位が無い
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// 作り直す（練習で音符が足されたとき）。音源に送った状態は引き継ぐ
    pub fn rebuild_from(&mut self, mut fresh: PadMute) {
        for g in &mut fresh.groups {
            g.sent = self
                .groups
                .iter()
                .any(|o| o.sent && o.units.iter().any(|u| g.units.contains(u)));
        }
        // 前の組で消していて、新しい組に無い単位は戻す
        let keep: Vec<Unit> = fresh.groups.iter().flat_map(|g| g.units.clone()).collect();
        for o in &mut self.groups {
            o.units.retain(|u| !keep.contains(u));
        }
        self.groups.retain(|o| o.sent && !o.units.is_empty());
        for o in &mut self.groups {
            // 次の changes で戻すよう、予定を空にする
            o.plan = Plan::default();
        }
        let writes = self.writes;
        let old = std::mem::take(&mut self.groups);
        *self = fresh;
        self.writes = writes;
        self.groups.extend(old);
    }

    /// 曲の時刻 `ms` の状態にするための切り替え（単位、消すか）。`None` なら全部戻す（一時停止・曲の終わり）
    pub fn changes(&mut self, ms: Option<f64>) -> Vec<(Unit, bool)> {
        let mut out = Vec::new();
        for g in &mut self.groups {
            let want = ms.is_some_and(|ms| g.plan.muted_at(ms + AHEAD_MS));
            if want != g.sent {
                g.sent = want;
                out.extend(g.units.iter().map(|&u| (u, want)));
                self.writes += 1;
            }
        }
        out
    }

    /// 割り当て先 `t` のパッドの音を、今消しているか（叩いた音をアプリが鳴らすか）
    pub fn muted(&self, t: Target) -> bool {
        self.groups.iter().any(|g| g.sent && g.targets.contains(&t))
    }

    /// 消す単位（ログ用）
    pub fn units(&self) -> Vec<Unit> {
        self.groups.iter().flat_map(|g| g.units.clone()).collect()
    }

    /// 曲を通しての切り替えの数（ログ用）
    pub fn planned(&self) -> usize {
        self.groups.iter().map(|g| g.plan.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EARLY: f64 = 117.0;

    fn note(ms: f64, lane: DrumLane, kind: Option<SoundKind>) -> SongNote {
        SongNote {
            ms,
            lane,
            kind,
            extra: None,
        }
    }

    #[test]
    fn switches_only_where_the_sound_changes() {
        // スプラッシュ（電子ドラム）2 つ、チャイナ（譜面の音）2 つ、スプラッシュ、チャイナ
        let p = Plan::new(
            &[
                (1000.0, false),
                (1500.0, false),
                (3000.0, true),
                (3500.0, true),
                (6000.0, false),
                (8000.0, true),
            ],
            EARLY,
        );
        assert_eq!(
            p.switches,
            vec![
                (3000.0 - EARLY - LEAD_MS, true),
                (6000.0 - EARLY - LEAD_MS, false),
                (8000.0 - EARLY - LEAD_MS, true),
            ]
        );
        assert!(!p.muted_at(0.0));
        assert!(!p.muted_at(2800.0));
        assert!(p.muted_at(2900.0));
        assert!(p.muted_at(5000.0));
        assert!(!p.muted_at(6000.0));
        assert!(p.muted_at(9_999_999.0));
    }

    #[test]
    fn a_pad_only_for_chart_sounds_is_muted_once() {
        let p = Plan::new(&[(2000.0, true), (4000.0, true), (9000.0, true)], EARLY);
        assert_eq!(p.switches, vec![(2000.0 - EARLY - LEAD_MS, true)]);
        // 電子ドラムの音しか無ければ、切り替えない
        assert!(
            Plan::new(&[(1000.0, false), (2000.0, false)], EARLY)
                .switches
                .is_empty()
        );
    }

    #[test]
    fn close_notes_switch_just_after_the_previous_note() {
        // 150 ms 間: 叩ける幅の前では前の音符より前になるので、前の音符の少しあと
        let p = Plan::new(&[(1000.0, false), (1150.0, true)], EARLY);
        assert_eq!(p.switches, vec![(1000.0 + AFTER_MS, true)]);
        // 60 ms 間: 前の音符の少しあとでは遅すぎるので、次の音符の CLOSE_MS 前
        let p = Plan::new(&[(1000.0, false), (1060.0, true)], EARLY);
        assert_eq!(p.switches, vec![(1060.0 - CLOSE_MS, true)]);
    }

    #[test]
    fn same_time_keeps_the_pad_muted() {
        let p = Plan::new(&[(1000.0, true), (1000.0, false), (2000.0, false)], EARLY);
        // 1000 の 2 つは消したまま、2000 の前に戻す
        assert_eq!(p.switches.len(), 2);
        assert!(p.switches[0].1);
        assert!(!p.switches[1].1);
        assert!(p.muted_at(1000.0));
    }

    #[test]
    fn dedicated_pads_take_their_kinds_off_the_lane_pad() {
        let china = note(3000.0, DrumLane::RD, Some(SoundKind::China));
        let ride = note(2000.0, DrumLane::RD, None);
        let rd = Target::Lane(DrumLane::RD);
        let aux = Target::Kinds(KindSet::one(SoundKind::China));
        // 専用のパッドが無ければ、ライドのパッドで叩く
        assert!(meant(rd, &china, KindSet::EMPTY));
        let ded = dedicated([rd, aux], &[china, ride]);
        assert!(ded.contains(SoundKind::China));
        assert!(!meant(rd, &china, ded));
        assert!(meant(rd, &ride, ded));
        assert!(meant(aux, &china, ded));
        assert!(!meant(aux, &ride, ded));
        // 追加レーンのパッドは、その追加レーンに出している種類
        let mut on_extra = china;
        on_extra.extra = Some(1);
        assert!(meant(Target::Extra(1), &on_extra, ded));
        assert!(!meant(Target::Extra(0), &on_extra, ded));
        assert!(dedicated([Target::Extra(1)], &[on_extra]).contains(SoundKind::China));
    }

    fn targets(list: &[(u8, Target)]) -> BTreeMap<u8, Target> {
        list.iter().copied().collect()
    }

    #[test]
    fn mutes_the_extra_cymbal_only_around_chart_sounds() {
        let aux =
            Target::Kinds(KindSet::one(SoundKind::Splash).union(KindSet::one(SoundKind::China)));
        let map = targets(&[(51, Target::Lane(DrumLane::RD)), (52, aux)]);
        let units = Units {
            by_note: vec![(51, vec![Unit::RideHead]), (52, vec![Unit::Aux1Head])],
            ready: vec![Unit::Aux1Head],
        };
        let notes = [
            note(1000.0, DrumLane::CY, Some(SoundKind::Splash)),
            note(2000.0, DrumLane::RD, Some(SoundKind::China)),
            note(2000.0, DrumLane::RD, None),
            note(4000.0, DrumLane::CY, Some(SoundKind::Splash)),
        ];
        let chart = KindSet::one(SoundKind::China);
        let mut m = PadMute::new(&units, &map, &notes, chart, EARLY);
        assert_eq!(m.units(), vec![Unit::Aux1Head]);
        assert_eq!(m.planned(), 2);
        assert!(m.changes(Some(0.0)).is_empty());
        assert!(!m.muted(aux));
        assert_eq!(m.changes(Some(1900.0)), vec![(Unit::Aux1Head, true)]);
        assert!(m.muted(aux));
        assert!(!m.muted(Target::Lane(DrumLane::RD)));
        assert!(m.changes(Some(2000.0)).is_empty());
        assert_eq!(m.changes(Some(3900.0)), vec![(Unit::Aux1Head, false)]);
        // 一時停止では戻す
        m.changes(Some(1900.0));
        assert_eq!(m.changes(None), vec![(Unit::Aux1Head, false)]);
        assert_eq!(m.writes, 4);
    }

    #[test]
    fn the_lane_pad_is_used_without_a_dedicated_pad() {
        let map = targets(&[
            (51, Target::Lane(DrumLane::RD)),
            (59, Target::Lane(DrumLane::RD)),
            (49, Target::Lane(DrumLane::CY)),
        ]);
        let units = Units {
            by_note: vec![
                (51, vec![Unit::RideHead]),
                (59, vec![Unit::RideEdge]),
                (49, vec![Unit::Crash2Head]),
            ],
            ready: vec![Unit::RideHead, Unit::RideEdge],
        };
        let notes = [
            note(1000.0, DrumLane::RD, None),
            note(3000.0, DrumLane::RD, Some(SoundKind::China)),
        ];
        let mut m = PadMute::new(&units, &map, &notes, KindSet::one(SoundKind::China), EARLY);
        // ライドのヘッドとエッジは同じパッドなので 1 組
        assert_eq!(m.units(), vec![Unit::RideHead, Unit::RideEdge]);
        assert_eq!(m.planned(), 1);
        assert_eq!(
            m.changes(Some(2900.0)),
            vec![(Unit::RideHead, true), (Unit::RideEdge, true)]
        );
        assert_eq!(m.writes, 1);
    }

    #[test]
    fn nothing_to_mute_without_chart_sounds_on_the_module() {
        let map = targets(&[(51, Target::Lane(DrumLane::RD))]);
        let units = Units {
            by_note: vec![(51, vec![Unit::RideHead])],
            ready: vec![Unit::RideHead],
        };
        let notes = [note(1000.0, DrumLane::RD, Some(SoundKind::China))];
        assert!(PadMute::new(&units, &map, &notes, KindSet::EMPTY, EARLY).is_empty());
        // 譜面の音にした種類がこのパッドに無い
        let cowbell = KindSet::one(SoundKind::Cowbell);
        assert!(PadMute::new(&units, &map, &notes, cowbell, EARLY).is_empty());
    }

    #[test]
    fn rebuilding_keeps_what_was_sent() {
        let map = targets(&[(52, Target::kind(SoundKind::China))]);
        let units = Units {
            by_note: vec![(52, vec![Unit::Aux1Head])],
            ready: vec![Unit::Aux1Head],
        };
        let chart = KindSet::one(SoundKind::China);
        let first = [note(1000.0, DrumLane::RD, Some(SoundKind::China))];
        let mut m = PadMute::new(&units, &map, &first, chart, EARLY);
        assert_eq!(m.changes(Some(1000.0)).len(), 1);
        let more = [first[0], note(5000.0, DrumLane::RD, Some(SoundKind::China))];
        m.rebuild_from(PadMute::new(&units, &map, &more, chart, EARLY));
        // 消したままなので、送るものは無い
        assert!(m.changes(Some(5000.0)).is_empty());
        assert!(m.muted(Target::kind(SoundKind::China)));
    }
}
