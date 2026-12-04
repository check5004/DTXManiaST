//! 曲中のテンポの変わり目のうち、プレイヤーに知らせるものを選ぶ。
//!
//! 譜面のテンポ（`#BPM`・ch03・ch08）をそのまま知らせると、生演奏に合わせて 1 拍ごとに
//! 149.8 → 150.1 → 152.0 … と揺らした譜面では知らせが止まらない。そこで、
//!
//! - 書き方だけの違い（ちょうど倍・半分）は同じテンポとみなす
//! - [`SMALL`] より小さい揺れは知らせない
//! - [`STABLE_BEATS`] 拍以上続いたテンポを「落ち着いたテンポ」とし、その間の変化を 1 つの知らせにする
//!   （間に短いテンポが挟まれば「だんだん変わる」）
//! - 同じ向きの変化が [`MERGE_BEATS`] 拍より短い間をおいて続けば、まとめて「だんだん変わる」にする
//!
//! のように、感じるテンポの変化だけを選ぶ。

use crate::timing::TempoMap;

/// これより小さいテンポの変化（割合）は知らせない
pub const SMALL: f64 = 0.03;
/// 前のテンポのちょうど倍・半分からこれ以内（割合）なら、譜面の書き方の違いとみなす
const OCTAVE_TOL: f64 = 0.08;
/// これだけの拍（感じるテンポで数える）続いたテンポを、落ち着いたテンポとみなす
pub const STABLE_BEATS: f64 = 3.0;
/// 同じ向きの変化の間の落ち着いたテンポがこれより短い（拍）なら、まとめて 1 つの知らせにする
pub const MERGE_BEATS: f64 = 16.0;

/// 知らせるテンポの変化 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoCue {
    /// 変わり始める時刻（曲頭からのミリ秒）
    pub ms: f64,
    /// 変わり終える時刻。すぐ変わるなら `ms` と同じ
    pub end_ms: f64,
    /// 前と後のテンポ（感じるテンポ。書き方だけで倍・半分になった所はそろえてある）
    pub from: f64,
    pub to: f64,
}

impl TempoCue {
    pub fn faster(&self) -> bool {
        self.to > self.from
    }

    /// だんだん変わる（変わり始めと変わり終わりが違う）
    pub fn gradual(&self) -> bool {
        self.end_ms > self.ms
    }
}

/// テンポの知らせ。知らせる変化と、画面に出すテンポ
#[derive(Debug, Clone, Default)]
pub struct TempoGuide {
    pub cues: Vec<TempoCue>,
    /// 画面に出すテンポの並び（時刻の順。`(ここからのミリ秒, BPM)`）。最初は曲頭
    shown: Vec<(f64, f64)>,
}

/// 譜面のテンポ 1 区切り
#[derive(Debug, Clone, Copy)]
struct Seg {
    ms: f64,
    /// 続く長さ（ミリ秒。最後は無限）
    len_ms: f64,
    /// 感じるテンポ
    felt: f64,
}

impl Seg {
    fn beats(&self) -> f64 {
        self.len_ms * self.felt / 60_000.0
    }
}

/// 同じテンポとみなせる区切りの並び（[`SMALL`] 以内に収まる）
#[derive(Debug, Clone, Copy)]
struct Run {
    /// 区切りの添字の範囲
    from: usize,
    to: usize,
    /// 画面に出すテンポ（まとまりの最初の区切りのテンポ。揺れても数字を動かさない）
    bpm: f64,
    beats: f64,
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a / b).ln().abs() <= (1.0 + tol).ln()
}

/// 譜面のテンポを区切りにする。書き方だけで倍・半分になった所は、前のテンポにそろえる
fn segments(tempo: &TempoMap) -> Vec<Seg> {
    let raw: Vec<(f64, f64)> = tempo.tempo_events().map(|(_, ms, bpm)| (ms, bpm)).collect();
    let mut segs: Vec<Seg> = Vec::with_capacity(raw.len());
    let mut scale = 1.0;
    for (i, &(ms, bpm)) in raw.iter().enumerate() {
        let len_ms = raw.get(i + 1).map_or(f64::INFINITY, |n| n.0 - ms);
        let felt = match segs.last() {
            None => bpm,
            Some(prev) => {
                let now = bpm * scale;
                if !close(now, prev.felt, OCTAVE_TOL)
                    && let Some(s) = [scale * 2.0, scale / 2.0]
                        .into_iter()
                        .find(|s| close(bpm * s, prev.felt, OCTAVE_TOL))
                {
                    scale = s;
                }
                bpm * scale
            }
        };
        match segs.last_mut() {
            // 同じテンポが続くだけなら 1 つに
            Some(prev) if (prev.felt - felt).abs() < 1e-9 => prev.len_ms += len_ms,
            _ => segs.push(Seg { ms, len_ms, felt }),
        }
    }
    segs
}

/// 区切りを、同じテンポとみなせるまとまりに分ける（最初の区切りのテンポから [`SMALL`] 以内）
fn runs(segs: &[Seg]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut i = 0;
    while i < segs.len() {
        let anchor = segs[i].felt;
        let mut j = i + 1;
        while j < segs.len() && close(segs[j].felt, anchor, SMALL) {
            j += 1;
        }
        out.push(Run {
            from: i,
            to: j,
            bpm: anchor,
            beats: segs[i..j].iter().map(Seg::beats).sum(),
        });
        i = j;
    }
    out
}

impl TempoGuide {
    /// `first_note_ms`・`last_note_ms` は叩く音符の最初と最後の時刻。最初の音符より前に終わる変化と、
    /// 最後の音符より後の変化は知らせない
    pub fn build(tempo: &TempoMap, first_note_ms: f64, last_note_ms: f64) -> Self {
        let segs = segments(tempo);
        let runs = runs(&segs);
        // 落ち着いたテンポ。最初と最後のまとまりは、短くても落ち着いたテンポとして扱う
        let stable: Vec<&Run> = runs
            .iter()
            .enumerate()
            .filter(|(i, r)| *i == 0 || *i == runs.len() - 1 || r.beats >= STABLE_BEATS)
            .map(|(_, r)| r)
            .collect();
        let mut cues: Vec<TempoCue> = Vec::new();
        // 変化ごとの、変わる間の区切り（画面のテンポを数え上げる）
        let mut moving: Vec<(usize, usize)> = Vec::new();
        for w in stable.windows(2) {
            let (a, b) = (w[0], w[1]);
            if close(b.bpm, a.bpm, SMALL) {
                continue;
            }
            let cue = TempoCue {
                ms: segs[a.to].ms,
                end_ms: segs[b.from].ms,
                from: a.bpm,
                to: b.bpm,
            };
            // 同じ向きの変化が短い間をおいて続けば、まとめる
            if let Some(prev) = cues.last_mut()
                && prev.faster() == cue.faster()
                && (prev.to - a.bpm).abs() < 1e-9
                && a.beats < MERGE_BEATS
            {
                prev.end_ms = cue.end_ms;
                prev.to = cue.to;
                moving.last_mut().expect("moving follows cues").1 = b.from;
                continue;
            }
            cues.push(cue);
            moving.push((a.to, b.from));
        }

        // 画面に出すテンポ：落ち着いたテンポの値。変わる間は区切りのテンポを数え上げる
        let mut shown: Vec<(f64, f64)> = Vec::new();
        let mut push = |ms: f64, bpm: f64| match shown.last() {
            Some(&(_, b)) if (b - bpm).abs() < 1e-9 => {}
            _ => shown.push((ms, bpm)),
        };
        push(0.0, stable[0].bpm);
        let mut changes = cues.iter().zip(&moving).peekable();
        for (cue, &(from, to)) in changes.by_ref() {
            for s in &segs[from..to] {
                push(s.ms, s.felt);
            }
            push(cue.end_ms, cue.to);
        }
        let cues = cues
            .into_iter()
            .filter(|c| c.end_ms > first_note_ms && c.ms <= last_note_ms)
            .collect();
        Self { cues, shown }
    }

    /// 2 つのテンポの違いが知らせるほど大きいか（[`SMALL`] 以上）
    pub fn noticeable(a: f64, b: f64) -> bool {
        !close(a, b, SMALL)
    }

    /// `ms` の時刻に画面に出すテンポ
    pub fn bpm_at(&self, ms: f64) -> f64 {
        let i = self
            .shown
            .partition_point(|&(at, _)| at <= ms)
            .saturating_sub(1);
        self.shown.get(i).map_or(120.0, |&(_, b)| b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// `#BPMzz` と ch08 で `changes`（小節, BPM）の所でテンポを変える譜面。小節 0〜`last` に 4 分の BD
    fn chart(start: f64, changes: &[(u32, &str, f64)], last: u32) -> String {
        let mut s = format!("#BPM {start}\n");
        for (i, (_, _, bpm)) in changes.iter().enumerate() {
            s += &format!("#BPM{:02} {bpm}\n", i + 1);
        }
        for (i, (m, pos, _)) in changes.iter().enumerate() {
            s += &format!(
                "#{m:03}08: {}\n",
                pos.replace("zz", &format!("{:02}", i + 1))
            );
        }
        for m in 0..=last {
            s += &format!("#{m:03}13: 01010101\n");
        }
        s
    }

    fn guide(text: &str) -> (TempoMap, TempoGuide) {
        let c = parse(text);
        let t = TempoMap::build(&c);
        let notes = t.drum_notes(&c);
        let g = TempoGuide::build(&t, notes[0].ms, notes.last().unwrap().ms);
        (t, g)
    }

    #[test]
    fn single_jump_is_one_cue() {
        // BPM 120（1 小節 2000ms）。小節 4 の頭で 150 に
        let (_, g) = guide(&chart(120.0, &[(4, "zz", 150.0)], 8));
        assert_eq!(g.cues.len(), 1);
        let c = g.cues[0];
        assert!((c.ms - 8000.0).abs() < 1e-6);
        assert!(!c.gradual());
        assert!(c.faster());
        assert_eq!((c.from, c.to), (120.0, 150.0));
        assert_eq!(g.bpm_at(7999.0), 120.0);
        assert_eq!(g.bpm_at(8000.0), 150.0);
    }

    #[test]
    fn small_drift_is_not_told() {
        // 120 → 121.5 → 119 → 122（どれも 120 から 3% 以内）
        let text = chart(
            120.0,
            &[(2, "zz", 121.5), (4, "zz", 119.0), (6, "zz", 122.0)],
            8,
        );
        let (_, g) = guide(&text);
        assert!(g.cues.is_empty());
        // 出すテンポも揺らさない（最初の 120 のまま）
        assert_eq!(g.bpm_at(9000.0), 120.0);
    }

    #[test]
    fn same_value_and_notation_change_are_not_told() {
        // 120 → 120（同じ値）→ 60（書き方だけ半分）→ 120
        let text = chart(
            120.0,
            &[(2, "zz", 120.0), (4, "zz", 60.0), (6, "zz", 120.0)],
            8,
        );
        let (_, g) = guide(&text);
        assert!(g.cues.is_empty());
        assert_eq!(g.bpm_at(9000.0), 120.0);
    }

    #[test]
    fn short_steps_make_one_gradual_cue() {
        // 小節 4 の拍ごとに 150 → 140 → 130 → 120（どれも 1 拍）、小節 5 から 100
        let text = "#BPM 150\n#BPM01 140\n#BPM02 130\n#BPM03 120\n#BPM04 100\n\
                    #00408: 00010203\n#00508: 04\n"
            .to_string()
            + &(0..=8)
                .map(|m| format!("#{m:03}13: 01010101\n"))
                .collect::<String>();
        let (t, g) = guide(&text);
        assert_eq!(g.cues.len(), 1);
        let c = g.cues[0];
        assert!(c.gradual());
        assert!(!c.faster());
        assert_eq!((c.from, c.to), (150.0, 100.0));
        // 小節 4 の 2 拍目から変わり始め、小節 5 の頭で変わり終える
        assert!((c.ms - t.beat_to_ms(17.0)).abs() < 1e-6);
        assert!((c.end_ms - t.measure_start_ms(5)).abs() < 1e-6);
        // 変わる間は区切りのテンポを数え上げる
        assert_eq!(g.bpm_at(t.beat_to_ms(18.5)), 130.0);
        assert_eq!(g.bpm_at(t.measure_start_ms(5)), 100.0);
    }

    #[test]
    fn steps_in_one_direction_merge() {
        // 180 → 190 → 210 → 240 を 2 小節ずつ（8 拍 < 16 拍）上げる
        let text = chart(
            180.0,
            &[(4, "zz", 190.0), (6, "zz", 210.0), (8, "zz", 240.0)],
            12,
        );
        let (t, g) = guide(&text);
        assert_eq!(g.cues.len(), 1);
        let c = g.cues[0];
        assert_eq!((c.from, c.to), (180.0, 240.0));
        assert!((c.ms - t.measure_start_ms(4)).abs() < 1e-6);
        assert!((c.end_ms - t.measure_start_ms(8)).abs() < 1e-6);
    }

    #[test]
    fn up_then_down_are_two_cues() {
        let text = chart(120.0, &[(2, "zz", 150.0), (6, "zz", 120.0)], 8);
        let (_, g) = guide(&text);
        assert_eq!(g.cues.len(), 2);
        assert!(g.cues[0].faster());
        assert!(!g.cues[1].faster());
    }

    #[test]
    fn short_blip_is_not_told() {
        // 120 の途中で 2 拍だけ 160 になり、また 120
        let text = "#BPM 120\n#BPM01 160\n#BPM02 120\n#00408: 01000200\n".to_string()
            + &(0..=8)
                .map(|m| format!("#{m:03}13: 01010101\n"))
                .collect::<String>();
        let (_, g) = guide(&text);
        assert!(g.cues.is_empty());
    }

    #[test]
    fn changes_outside_the_notes_are_not_told() {
        // 小節 0 で 100 に変わる（最初の音符より前）・最後の音符の後で 200 に変わる
        let text = "#BPM 120\n#BPM01 100\n#BPM02 200\n#00008: 01\n#01008: 02\n".to_string()
            + &(2..=8)
                .map(|m| format!("#{m:03}13: 01010101\n"))
                .collect::<String>();
        let (_, g) = guide(&text);
        assert!(g.cues.is_empty());
        assert_eq!(g.bpm_at(5000.0), 100.0);
    }
}
