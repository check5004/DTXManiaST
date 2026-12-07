//! シンバルのチョーク（叩いたシンバルを握って音を止める）。DTXManiaST と DTX Web Editor だけの書き方。
//!
//! シンバルのレーンのチャンネルに [`CHOKE_OFFSET`] を足したチャンネル（左シンバル 0x4A・右シンバル 0x46・
//! ライド 0x49）に、止める所を書く（値は何でもよく、エディタは 01 を書く）。止めるのは、同じレーンで
//! その前に鳴ったシンバル。ハイハットはペダルで止めるので無い。
//!
//! 上流の DTXMania はこのチャンネルを知らないチップとして読み、何もしない（音も判定も無い）ので、
//! チョークを書いた譜面もそのまま遊べる。

use crate::{Chart, DrumLane, NotePos, TempoMap};

/// シンバルのレーンのチャンネルに足すと、そのレーンのチョークのチャンネルになる
pub const CHOKE_OFFSET: u8 = 0x30;

/// チョークを書けるレーン
pub const CHOKE_LANES: [DrumLane; 3] = [DrumLane::LC, DrumLane::CY, DrumLane::RD];

/// チャンネル `ch` がチョークのチャンネルなら、止めるシンバルのレーン
pub fn choke_lane(ch: u8) -> Option<DrumLane> {
    let lane = DrumLane::from_channel(ch.checked_sub(CHOKE_OFFSET)?)?;
    CHOKE_LANES.contains(&lane).then_some(lane)
}

/// レーン `lane` のチョークのチャンネル（シンバルでなければ None）
pub fn choke_channel(lane: DrumLane) -> Option<u8> {
    CHOKE_LANES
        .contains(&lane)
        .then(|| lane.channel() + CHOKE_OFFSET)
}

/// 譜面に書いたチョーク 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choke {
    /// 止める時刻（曲頭からのミリ秒）
    pub ms: f64,
    /// 止めるシンバルのレーン
    pub lane: DrumLane,
    /// 譜面上の位置
    pub at: NotePos,
}

impl Chart {
    /// チョークを書いてある
    pub fn has_chokes(&self) -> bool {
        self.chips.iter().any(|c| choke_lane(c.channel).is_some())
    }
}

impl TempoMap {
    /// 譜面のチョーク（時刻の順。同じ時刻はレーンの順。同じ所に 2 つ書いてあれば 1 つにする）
    pub fn chokes(&self, chart: &Chart) -> Vec<Choke> {
        let mut chokes: Vec<Choke> = chart
            .chips
            .iter()
            .filter_map(|c| {
                choke_lane(c.channel).map(|lane| Choke {
                    ms: self.beat_to_ms(self.beat_of(c)),
                    lane,
                    at: NotePos::of(c),
                })
            })
            .collect();
        chokes.sort_by(|a, b| a.ms.total_cmp(&b.ms).then(a.lane.cmp(&b.lane)));
        chokes.dedup_by(|a, b| a.lane == b.lane && a.at == b.at);
        chokes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn choke_channels_are_the_cymbal_lanes_plus_0x30() {
        assert_eq!(choke_lane(0x4A), Some(DrumLane::LC));
        assert_eq!(choke_lane(0x46), Some(DrumLane::CY));
        assert_eq!(choke_lane(0x49), Some(DrumLane::RD));
        // ハイハット（0x41）・スネア（0x42）・ボーナス（0x4C〜）はチョークでない
        for ch in [0x41, 0x42, 0x48, 0x4C, 0x16, 0x00, 0x0F] {
            assert_eq!(choke_lane(ch), None, "{ch:#x}");
        }
        for lane in CHOKE_LANES {
            assert_eq!(choke_lane(choke_channel(lane).unwrap()), Some(lane));
        }
        assert_eq!(choke_channel(DrumLane::HH), None);
    }

    #[test]
    fn chokes_are_timed_like_notes_and_not_counted_as_notes() {
        let c = parse(
            "#BPM 120\n#00116: 01000000\n#00146: 00010000\n#0014A: 01\n#0014A: 01\n#00249: 0001\n",
        );
        let t = TempoMap::build(&c);
        assert_eq!(t.drum_notes(&c).len(), 1);
        let chokes = t.chokes(&c);
        let got: Vec<(f64, DrumLane)> = chokes.iter().map(|c| (c.ms, c.lane)).collect();
        assert_eq!(
            got,
            vec![
                (2000.0, DrumLane::LC),
                (2500.0, DrumLane::CY),
                (5000.0, DrumLane::RD)
            ]
        );
        assert_eq!(
            chokes[2].at,
            NotePos {
                measure: 2,
                num: 1,
                den: 2
            }
        );
    }
}
