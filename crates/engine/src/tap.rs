//! 遅れを合わせる画面の計算。一定の拍に合わせて叩いたずれから、入力の補正と表示の補正の値を出す。
//!
//! 同じ拍に、まず音だけ、次に画面の光だけに合わせて [`HITS`] 回ずつ叩いてもらう。
//!
//! - 音に合わせたずれの平均は、音が耳に届くまでと、叩いてからアプリに届くまでの遅れ → 入力の補正
//! - 光に合わせたずれから、音に合わせたずれを引いた残りは、画面に出るのが音より遅い分 → 表示の補正
//!
//! どちらも今の補正をかけたまま測る（補正が合っていれば 0 の近くに集まる）ので、出た値は今の補正に足す。
//! こうしておくと、音に合わせて叩く人も、流れてくる音符を見て叩く人も、ずれの真ん中が 0 になる。

use crate::lag::MIN_CHANGE_MS;

/// 1 回の測定で叩く回数
pub const HITS: usize = 16;
/// 拍の間隔（ミリ秒。100 BPM）。いちばん近い拍と見比べるので、この半分までの遅れを測れる
pub const BEAT_MS: f64 = 600.0;
/// ばらつき（標準偏差、ミリ秒）がこれより大きければ、もう一度測るようすすめる
pub const WIDE_MS: f64 = 40.0;

/// 真ん中の値からこれより近いものは外れた打撃としない（ミリ秒）
const OUTLIER_MIN_MS: f64 = 30.0;

/// 拍に合わせて叩いたずれ
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Taps {
    /// 叩いた拍の番号と、ずれ（ミリ秒。プラスは遅い）
    hits: Vec<(i64, f64)>,
}

impl Taps {
    /// 拍の時刻 `at_ms`（0 番目の拍が 0）に叩いた。いちばん近い拍とのずれを足す。
    /// 1 つの拍には始めの 1 回だけを使い（2 度打ちや、ほかのパッドに伝わった振動を数えない）、
    /// [`HITS`] 回そろったあとは何もしない。足したら、そのずれ
    pub fn hit(&mut self, at_ms: f64) -> Option<f64> {
        if self.full() {
            return None;
        }
        let beat = (at_ms / BEAT_MS).round();
        if self.hits.last().is_some_and(|(b, _)| *b >= beat as i64) {
            return None;
        }
        let off = at_ms - beat * BEAT_MS;
        self.hits.push((beat as i64, off));
        Some(off)
    }

    /// 測る回数だけ叩いた
    pub fn full(&self) -> bool {
        self.hits.len() >= HITS
    }

    pub fn len(&self) -> usize {
        self.hits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hits.is_empty()
    }

    /// 叩いた順のずれ（ミリ秒）
    pub fn offs(&self) -> impl Iterator<Item = f64> + '_ {
        self.hits.iter().map(|(_, off)| *off)
    }

    /// 今までに叩いたずれのまとめ。3 回叩くまでは出さない
    pub fn reading(&self) -> Option<Reading> {
        if self.hits.len() < 3 {
            return None;
        }
        let middle = median(self.offs().collect());
        // 真ん中の値から大きく離れた打撃（拍を取りそこねたもの）は使わない
        let away = median(self.offs().map(|x| (x - middle).abs()).collect());
        let limit = (away * 1.4826 * 3.0).max(OUTLIER_MIN_MS);
        let used: Vec<bool> = self.offs().map(|x| (x - middle).abs() <= limit).collect();
        let kept: Vec<f64> = self
            .offs()
            .zip(&used)
            .filter_map(|(x, u)| u.then_some(x))
            .collect();
        let n = kept.len() as f64;
        let mean = kept.iter().sum::<f64>() / n;
        let var = kept.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0);
        Some(Reading {
            mean_ms: mean,
            sd_ms: var.sqrt(),
            used,
        })
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

/// 叩いたずれのまとめ
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// 平均（ミリ秒。プラスは遅い）
    pub mean_ms: f64,
    /// ばらつき（標準偏差、ミリ秒）
    pub sd_ms: f64,
    /// 叩いた順に、平均に使ったか（外れた打撃は使わない）
    pub used: Vec<bool>,
}

impl Reading {
    /// ばらつきが大きく、平均があまり当てにならない
    pub fn wide(&self) -> bool {
        self.sd_ms > WIDE_MS
    }

    /// 平均の誤差の大きさ（標準誤差、ミリ秒）
    fn error_ms(&self) -> f64 {
        let n = self.used.iter().filter(|u| **u).count().max(1);
        self.sd_ms / (n as f64).sqrt()
    }
}

/// 入力の補正（全体）と表示の補正（ミリ秒）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offsets {
    pub input: i64,
    pub visual: i64,
}

/// 今の補正 `now` をかけたまま音と光に合わせたずれから、ちょうどになる補正を出す。
/// 違いが [`MIN_CHANGE_MS`] か測定の誤差より小さければ、今の値のままにする
pub fn fit(now: Offsets, sound: &Reading, light: &Reading) -> Offsets {
    // 画面の「ちょうど」（`lag::lean`）と同じく、ミリ秒に丸めてから比べる
    let change = |ms: f64, error: f64| {
        let r = ms.round();
        if r.abs() < (MIN_CHANGE_MS as f64).max(error) {
            0
        } else {
            r as i64
        }
    };
    Offsets {
        input: now.input + change(sound.mean_ms, sound.error_ms()),
        visual: now.visual
            + change(
                light.mean_ms - sound.mean_ms,
                sound.error_ms().hypot(light.error_ms()),
            ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 拍ずつ続けて、ずれ `offs` で叩く
    fn taps(offs: &[f64]) -> Taps {
        let mut t = Taps::default();
        for (i, off) in offs.iter().enumerate() {
            t.hit(i as f64 * BEAT_MS + off);
        }
        t
    }

    #[test]
    fn hits_are_compared_with_the_nearest_beat() {
        let mut t = Taps::default();
        assert_eq!(t.hit(-20.0), Some(-20.0));
        assert_eq!(t.hit(620.0), Some(20.0));
        // 同じ拍を続けて叩いたら、始めの 1 回だけ
        assert_eq!(t.hit(660.0), None);
        // 休んでから叩いてもよい
        assert_eq!(t.hit(3000.0 + 299.0), Some(299.0));
        assert_eq!(t.len(), 3);
    }

    #[test]
    fn only_the_needed_hits_are_kept() {
        let t = taps(&[5.0; HITS + 4]);
        assert!(t.full());
        assert_eq!(t.len(), HITS);
    }

    #[test]
    fn a_missed_beat_does_not_move_the_average() {
        let mut offs = vec![10.0, 14.0, 12.0, 16.0, 8.0, 12.0, 11.0, 13.0];
        offs.push(-240.0);
        let r = taps(&offs).reading().unwrap();
        assert!((r.mean_ms - 12.0).abs() < 1e-9, "{}", r.mean_ms);
        assert_eq!(r.used.iter().filter(|u| !**u).count(), 1);
        assert!(!r.used[8]);
        assert!(!r.wide());
    }

    #[test]
    fn nothing_is_said_before_three_hits() {
        assert_eq!(taps(&[1.0, 2.0]).reading(), None);
        assert!(taps(&[1.0, 2.0, 3.0]).reading().is_some());
    }

    #[test]
    fn sound_moves_the_input_and_the_rest_moves_the_picture() {
        // 音は 18 ms、光は 30 ms 遅く叩いた → 入力 +18、表示は音より遅い分の +12
        let sound = taps(&[18.0; HITS]).reading().unwrap();
        let light = taps(&[30.0; HITS]).reading().unwrap();
        let now = Offsets {
            input: 0,
            visual: 0,
        };
        assert_eq!(
            fit(now, &sound, &light),
            Offsets {
                input: 18,
                visual: 12
            }
        );
        // 今の補正に足す
        let now = Offsets {
            input: 10,
            visual: -5,
        };
        assert_eq!(
            fit(now, &sound, &light),
            Offsets {
                input: 28,
                visual: 7
            }
        );
    }

    #[test]
    fn measuring_again_with_the_new_offsets_changes_nothing() {
        // 本当の遅れ：叩くまで 25 ms、画面は音より 40 ms 遅い
        let (late, picture) = (25.0, 40.0);
        let mut now = Offsets {
            input: 0,
            visual: 0,
        };
        for round in 0..2 {
            let sound = late - now.input as f64;
            let light = late + picture - now.visual as f64 - now.input as f64;
            let next = fit(
                now,
                &taps(&[sound; HITS]).reading().unwrap(),
                &taps(&[light; HITS]).reading().unwrap(),
            );
            if round == 1 {
                assert_eq!(next, now);
            }
            now = next;
        }
        assert_eq!(
            now,
            Offsets {
                input: 25,
                visual: 40
            }
        );
    }

    #[test]
    fn small_differences_are_left_alone() {
        let now = Offsets {
            input: 3,
            visual: 1,
        };
        let sound = taps(&[4.0; HITS]).reading().unwrap();
        let light = taps(&[-0.4; HITS]).reading().unwrap();
        assert_eq!(fit(now, &sound, &light), now);
        // ばらついていれば、少しの違いは誤差とみなす（ばらつき 40 ms・16 回 → 誤差 10 ms）
        let shaky: Vec<f64> = (0..HITS)
            .map(|i| 8.0 + if i % 2 == 0 { 40.0 } else { -40.0 })
            .collect();
        let r = taps(&shaky).reading().unwrap();
        assert!(r.wide());
        assert_eq!(fit(now, &r, &r), now);
    }
}
