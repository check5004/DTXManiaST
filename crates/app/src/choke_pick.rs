//! 自分で握ったチョークを拾う。普通の演奏で、譜面にチョークが無い所でシンバルを握ったら、その所を
//! 譜面の拍に寄せて覚えておき、結果の画面から譜面に書き足せるようにする（[`dtx::append_chokes`]）。
//!
//! 拾うのは、シンバルを叩いてから [`PICK_AFTER_HIT_MS`] 以内に同じシンバルを握ったときだけ。
//! 叩いたのが譜面のシンバルの音符でなければ（鳴らすつもりの無いシンバルに触っただけなら）拾わない。
//! 置く所は、近くにほかの音符があればその所、無ければ 16 分（3 連のほうがはっきり近ければ 3 連）。

use std::path::{Path, PathBuf};

use dtx::{CHOKE_LANES, DrumLane, DrumNote, NotePos, TempoMap};
use engine::judge::LaneGroups;

/// 叩いてから握るまで、これより長ければ拾わない
pub const PICK_AFTER_HIT_MS: f64 = 4000.0;
/// 叩いた時刻と、その音符の時刻の差がこれより大きければ、譜面の音符を叩いたとしない
const HIT_TO_NOTE_MS: f64 = 200.0;
/// 握った所の近くにほかの音符があれば、その所に寄せる（16 分の長さの割合と、上限）
const NEAR_NOTE_SHARE: f64 = 0.4;
const NEAR_NOTE_MAX_MS: f64 = 60.0;
/// 3 連の所が 16 分の所よりこの割合より近ければ 3 連に寄せる
const TRIPLET_BIAS: f64 = 0.5;

/// 拾ったチョーク 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickedChoke {
    /// 止めるシンバルのレーン（握ったパッドではなく、叩いた譜面の音符のレーン）
    pub lane: DrumLane,
    /// 寄せた所
    pub at: NotePos,
    /// 寄せた所の時刻（曲頭からのミリ秒）
    pub ms: f64,
    /// 寄せた所の、小節の頭からの拍
    pub beat: f64,
}

impl PickedChoke {
    /// 「小節 12 の 3 拍目の裏」のような名前
    pub fn label(&self) -> String {
        let n = self.beat.floor();
        let rest = self.beat - n;
        let near = |x: f64| (rest - x).abs() < 1e-6;
        let beat = n as u32 + 1;
        let m = self.at.measure;
        if near(0.0) {
            i18n::tf!("bar {m}, beat {beat}", "小節 {m} の {beat} 拍目")
        } else if near(0.5) {
            i18n::tf!("bar {m}, {beat}&", "小節 {m} の {beat} 拍目の裏")
        } else if near(0.25) || near(0.75) {
            let (en, k) = if near(0.25) { ("e", 2) } else { ("a", 4) };
            i18n::tf!(
                "bar {m}, {beat}{en}",
                "小節 {m} の {beat} 拍目の 16 分の {k} つ目"
            )
        } else if near(1.0 / 3.0) || near(2.0 / 3.0) {
            let (en, k) = if near(1.0 / 3.0) {
                ("trip", 2)
            } else {
                ("let", 3)
            };
            i18n::tf!(
                "bar {m}, {beat} {en}",
                "小節 {m} の {beat} 拍目の 3 連の {k} つ目"
            )
        } else {
            i18n::tf!(
                "bar {m}, after beat {beat}",
                "小節 {m} の {beat} 拍目のあと"
            )
        }
    }
}

/// 演奏中に拾う
#[derive(Debug, Clone)]
pub struct ChokePicker {
    tempo: TempoMap,
    /// 譜面の叩く音符（自動で叩くものも、特殊な音も。時刻の順）
    notes: Vec<DrumNote>,
    /// 譜面にもとからあるチョーク（使わない設定でも）。ここで握ったものは拾わない
    chart_chokes: Vec<(f64, DrumLane)>,
    /// 叩いたパッドのレーンごとの、最後に叩いた時刻（判定の時刻）
    last_hit: Vec<(DrumLane, f64)>,
    picked: Vec<PickedChoke>,
    /// 拾ったチョークごとに、止めるシンバルの音符（同じ音符を 2 回拾わない）
    sources: Vec<usize>,
}

impl ChokePicker {
    pub fn new(tempo: TempoMap, notes: Vec<DrumNote>, chart_chokes: Vec<(f64, DrumLane)>) -> Self {
        Self {
            tempo,
            notes,
            chart_chokes,
            last_hit: Vec::new(),
            picked: Vec::new(),
            sources: Vec::new(),
        }
    }

    /// パッドのレーン `lane` を時刻 `ms` に叩いた
    pub fn hit(&mut self, lane: DrumLane, ms: f64) {
        if !CHOKE_LANES.contains(&lane) {
            return;
        }
        match self.last_hit.iter_mut().find(|(l, _)| *l == lane) {
            Some((_, at)) => *at = ms,
            None => self.last_hit.push((lane, ms)),
        }
    }

    /// パッドのレーン `lane` を時刻 `ms` に握った。拾ったら真
    pub fn grip(&mut self, lane: DrumLane, ms: f64, groups: &LaneGroups) -> bool {
        let Some(hit_ms) = self
            .last_hit
            .iter()
            .find(|(l, _)| *l == lane)
            .map(|&(_, at)| at)
            .filter(|&at| at <= ms && ms - at <= PICK_AFTER_HIT_MS)
        else {
            return false;
        };
        // 叩いた譜面のシンバルの音符（叩いた時刻にいちばん近いもの）
        let Some(src) = self
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                CHOKE_LANES.contains(&n.lane)
                    && groups.accepts(lane, n.lane)
                    && (n.ms - hit_ms).abs() <= HIT_TO_NOTE_MS
                    && n.ms < ms
            })
            .min_by(|a, b| (a.1.ms - hit_ms).abs().total_cmp(&(b.1.ms - hit_ms).abs()))
            .map(|(i, _)| i)
        else {
            return false;
        };
        if self.sources.contains(&src) {
            return false;
        }
        let source = &self.notes[src];
        // 同じレーンの次のシンバルまで（無ければ握れる長さまで）に譜面のチョークがあれば拾わない
        let next_ms = self
            .notes
            .iter()
            .find(|n| n.lane == source.lane && n.ms > source.ms)
            .map(|n| n.ms);
        let until = next_ms.unwrap_or(source.ms + PICK_AFTER_HIT_MS);
        if self
            .chart_chokes
            .iter()
            .any(|&(at, l)| l == source.lane && at > source.ms && at <= until)
        {
            return false;
        }
        if next_ms.is_some_and(|next| ms >= next) {
            return false;
        }
        let Some(at) = self.place(ms, source.ms, next_ms) else {
            return false;
        };
        let picked = PickedChoke {
            lane: source.lane,
            at,
            ms: self.tempo.beat_to_ms(self.tempo.beat_of_pos(at)),
            beat: f64::from(at.num) / f64::from(at.den.max(1))
                * self.tempo.measure_beats(at.measure),
        };
        if self
            .picked
            .iter()
            .any(|p| p.lane == picked.lane && p.at == picked.at)
        {
            return false;
        }
        self.picked.push(picked);
        self.sources.push(src);
        true
    }

    /// 握った時刻 `ms` を譜面の拍に寄せる。止めるシンバルの時刻 `from_ms` より後、同じレーンの次のシンバル
    /// `next_ms` より前に置く（置けなければ None）
    fn place(&self, ms: f64, from_ms: f64, next_ms: Option<f64>) -> Option<NotePos> {
        let t = &self.tempo;
        let between = |at: f64| at > from_ms + 1.0 && next_ms.is_none_or(|next| at < next - 1.0);
        // 近くにほかの音符があれば、その所
        let beat = t.ms_to_beat(ms);
        let sixteenth_ms = t.beat_to_ms(beat + 0.25) - t.beat_to_ms(beat);
        let near = (sixteenth_ms * NEAR_NOTE_SHARE).min(NEAR_NOTE_MAX_MS);
        if let Some(n) = self
            .notes
            .iter()
            .filter(|n| (n.ms - ms).abs() <= near && between(n.ms))
            .min_by(|a, b| (a.ms - ms).abs().total_cmp(&(b.ms - ms).abs()))
        {
            return Some(n.at);
        }
        // 無ければ 16 分か 3 連の所。止めるシンバルより前に寄ったら次の所、次のシンバルより後なら前の所
        let (m, offset) = t.measure_of_beat(beat);
        let near16 = (offset * 4.0).round() / 4.0;
        let near12 = (offset * 3.0).round() / 3.0;
        let steps = if (near12 - offset).abs() < (near16 - offset).abs() * TRIPLET_BIAS {
            3.0
        } else {
            4.0
        };
        let head = t.beat_of_pos(NotePos::new(m, 0, 1));
        let base = (offset * steps).round();
        [0.0, 1.0, -1.0, 2.0, -2.0]
            .into_iter()
            .map(|d| head + (base + d) / steps)
            .filter(|&b| between(t.beat_to_ms(b)))
            .map(|b| self.pos_of_beat(b, steps))
            .next()
    }

    /// 拍 `beat`（1 拍を `steps` に分けた所）の譜面上の位置
    fn pos_of_beat(&self, beat: f64, steps: f64) -> NotePos {
        let (m, offset) = self.tempo.measure_of_beat(beat + 1e-6);
        let offset = (offset - 1e-6).max(0.0);
        let cells = self.tempo.measure_beats(m) * steps;
        if (cells - cells.round()).abs() < 1e-6 && cells >= 1.0 {
            NotePos::new(m, (offset * steps).round() as u32, cells.round() as u32)
        } else {
            // 小節の長さが半端なら、細かい分け目に寄せる
            let den = 384;
            let frac = offset / self.tempo.measure_beats(m);
            NotePos::new(m, (frac * f64::from(den)).round() as u32, den)
        }
    }

    /// 拾ったチョーク（拾った順）
    pub fn picked(&self) -> &[PickedChoke] {
        &self.picked
    }
}

/// 拾ったチョークを譜面に書き足したときの、元に戻すためのもの
#[derive(Debug, Clone)]
pub struct WrittenChokes {
    /// 書き足す前の中身
    pub before: Vec<u8>,
    /// 書き足した後の中身（元に戻す前に、ほかで書き換えていないか確かめる）
    pub after: Vec<u8>,
    /// 書き足す前の譜面を写した所
    pub backup: Option<PathBuf>,
}

/// 結果の画面に出す、拾ったチョーク
#[derive(Debug, Clone)]
pub struct PickedChokes {
    pub list: Vec<PickedChoke>,
    /// 譜面の小節の数（帯に使う）
    pub measures: u32,
    /// 書き足した（元に戻せる）
    pub written: Option<WrittenChokes>,
}

/// 書き足す前の譜面を写しておく数（古いものから消す）
const BACKUPS_KEPT: usize = 30;

/// 拾ったチョークを譜面 `path` に書き足す。書き足す前の譜面は `backup_dir` に写す
pub fn write(
    path: &Path,
    list: &[PickedChoke],
    backup_dir: &Path,
) -> std::io::Result<WrittenChokes> {
    let before = std::fs::read(path)?;
    let add: Vec<(DrumLane, NotePos)> = list.iter().map(|p| (p.lane, p.at)).collect();
    let after = dtx::append_chokes(&before, &add);
    let backup = match backup(path, &before, backup_dir) {
        Ok(p) => Some(p),
        Err(e) => {
            log::warn!("{}: 書き足す前の譜面を写せません: {e}", path.display());
            None
        }
    };
    std::fs::write(path, &after)?;
    Ok(WrittenChokes {
        before,
        after,
        backup,
    })
}

/// 書き足す前に戻す。書き足した後にほかで書き換えていれば戻さない（false）
pub fn undo(path: &Path, written: &WrittenChokes) -> std::io::Result<bool> {
    if std::fs::read(path)? != written.after {
        return Ok(false);
    }
    std::fs::write(path, &written.before)?;
    Ok(true)
}

fn backup(path: &Path, bytes: &[u8], dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let name = path
        .file_name()
        .map_or_else(|| "chart.dtx".into(), |n| n.to_string_lossy().into_owned());
    let to = dir.join(format!("{secs}-{name}"));
    std::fs::write(&to, bytes)?;
    // 古い写しを消す（名前の頭の時刻の順）
    let mut old: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    old.sort();
    let extra = old.len().saturating_sub(BACKUPS_KEPT);
    for p in old.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker(text: &str) -> ChokePicker {
        let chart = dtx::parse(text);
        let tempo = TempoMap::build(&chart);
        let notes = tempo.drum_notes(&chart);
        let chokes = tempo
            .chokes(&chart)
            .into_iter()
            .map(|c| (c.ms, c.lane))
            .collect();
        ChokePicker::new(tempo, notes, chokes)
    }

    /// BPM 120（1 拍 500 ms、16 分 125 ms）。小節 1 の頭（2000 ms）に右シンバル、
    /// 小節 1 の 2 拍目（2500 ms）にスネア、小節 2 の頭（4000 ms）に右シンバル
    const CHART: &str = "#BPM 120\n#00116: 01\n#00112: 00010000\n#00216: 01\n";

    fn groups() -> LaneGroups {
        LaneGroups::default()
    }

    #[test]
    fn grips_after_a_hit_go_to_the_note_near_them() {
        let mut p = picker(CHART);
        p.hit(DrumLane::CY, 2010.0);
        // スネアの近く（2500 ms）で握れば、スネアの所
        assert!(p.grip(DrumLane::CY, 2530.0, &groups()));
        assert_eq!(p.picked()[0].at, NotePos::new(1, 1, 4));
        assert_eq!(p.picked()[0].lane, DrumLane::CY);
        assert!((p.picked()[0].ms - 2500.0).abs() < 1e-6);
        assert_eq!(p.picked()[0].label(), "bar 1, beat 2");
        // 同じシンバルをもう一度握っても拾わない
        assert!(!p.grip(DrumLane::CY, 2700.0, &groups()));
    }

    #[test]
    fn grips_away_from_notes_go_to_sixteenths_or_triplets() {
        let mut p = picker(CHART);
        p.hit(DrumLane::CY, 2000.0);
        // 2 拍目の 16 分の裏（2875 ms）の近く
        assert!(p.grip(DrumLane::CY, 2890.0, &groups()));
        assert_eq!(p.picked()[0].at, NotePos::new(1, 7, 16));
        assert_eq!(p.picked()[0].label(), "bar 1, 2a");

        let mut p = picker(CHART);
        p.hit(DrumLane::CY, 2000.0);
        // 3 拍目の 3 連の 2 つ目（3000 + 166.7 ms）にぴったり
        assert!(p.grip(DrumLane::CY, 3166.0, &groups()));
        assert_eq!(p.picked()[0].at, NotePos::new(1, 7, 12));
        assert_eq!(p.picked()[0].label(), "bar 1, 3 trip");
    }

    #[test]
    fn grips_are_picked_only_after_hitting_a_chart_cymbal() {
        let mut p = picker(CHART);
        // 叩いていない
        assert!(!p.grip(DrumLane::CY, 2500.0, &groups()));
        // 譜面に無い所で叩いた
        p.hit(DrumLane::CY, 3000.0);
        assert!(!p.grip(DrumLane::CY, 3200.0, &groups()));
        // 叩いてから 4 秒より後
        let mut p = picker(CHART);
        p.hit(DrumLane::CY, 2000.0);
        assert!(!p.grip(DrumLane::CY, 6100.0, &groups()));
        // ハイハットはチョークでない
        let mut p = picker("#BPM 120\n#00111: 01\n");
        p.hit(DrumLane::HH, 2000.0);
        assert!(!p.grip(DrumLane::HH, 2400.0, &groups()));
    }

    #[test]
    fn chokes_the_chart_already_has_are_not_picked_again() {
        // 小節 1 の 3 拍目に右シンバルのチョーク
        let mut p = picker("#BPM 120\n#00116: 01\n#00146: 00000100\n");
        p.hit(DrumLane::CY, 2000.0);
        assert!(!p.grip(DrumLane::CY, 3400.0, &groups()));
        assert!(!p.grip(DrumLane::CY, 2400.0, &groups()));
    }

    #[test]
    fn a_choke_stays_between_its_cymbal_and_the_next_one() {
        let mut p = picker(CHART);
        p.hit(DrumLane::CY, 2000.0);
        // 叩いた直後に握っても、シンバルと同じ所には置かない（次の 16 分）
        assert!(p.grip(DrumLane::CY, 2010.0, &groups()));
        assert_eq!(p.picked()[0].at, NotePos::new(1, 1, 16));
        // 次のシンバルの直前に握れば、その前の 16 分
        let mut p = picker(CHART);
        p.hit(DrumLane::CY, 2000.0);
        assert!(p.grip(DrumLane::CY, 3990.0, &groups()));
        assert_eq!(p.picked()[0].at, NotePos::new(1, 15, 16));
    }

    #[test]
    fn written_chokes_can_be_undone_unless_the_chart_changed_since() {
        let dir = std::env::temp_dir().join(format!("dtxst-choke-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.dtx");
        std::fs::write(&path, CHART.replace('\n', "\r\n")).unwrap();
        let list = [PickedChoke {
            lane: DrumLane::CY,
            at: NotePos::new(1, 1, 4),
            ms: 2500.0,
            beat: 1.0,
        }];
        let backups = dir.join("backups");
        let w = write(&path, &list, &backups).unwrap();
        let now = std::fs::read(&path).unwrap();
        assert!(now.ends_with(b"#00216: 01\r\n#00146: 00010000\r\n"));
        assert_eq!(std::fs::read(w.backup.as_ref().unwrap()).unwrap(), w.before);
        assert!(undo(&path, &w).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), w.before);
        // 書き足したあとにエディタなどで書き換えていたら戻さない
        let w = write(&path, &list, &backups).unwrap();
        std::fs::write(&path, b"#BPM 100\r\n").unwrap();
        assert!(!undo(&path, &w).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"#BPM 100\r\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
