//! 譜面の音の鳴らし方（上流 DTXManiaNX と同じに）。自動で鳴らす音（BGM・効果音・ドラムで遊ぶときのギターとベース）、
//! 音ごとの音量と左右（`#VOLUME` / `#PAN`）、空打ちの音（0xB1〜）と見えない音符（0x31〜）をまとめる。
//! 譜面の読み方そのものは `dtx`（`AutoChannel` など）。

use std::collections::HashMap;

use dtx::{AutoChannel, Chart, DrumLane, LaneSound, TempoMap};

use crate::drum_mix::Part;

/// 自動で鳴らす音の鳴らし方（上流の BGM Sound、BGMAdjust）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoMix {
    /// BGM（0x01）を鳴らす
    pub bgm: bool,
    /// BGM と効果音（0x61〜0x92）をずらすミリ秒（プラスで遅く。上流 `t各自動再生音チップの再生時刻を変更する`）
    pub shift_ms: f64,
    /// ドラムのパートの大きさをそろえる（[`crate::drum_mix::even_out`]。設定「パートの大きさをそろえる」）
    pub even_parts: bool,
    /// 曲ごとの音量をそろえる（[`crate::song_level`]。設定「曲ごとの音量をそろえる」。BGM を鳴らさないときはそろえない）
    pub even_song: bool,
    /// ドラムの音のバランスのつまみ（全曲のつまみに、この曲で変えた差を乗せたもの）
    pub faders: crate::drum_mix::Faders,
}

impl AutoMix {
    /// 曲の音量をそろえるか（BGM を鳴らさないなら、測る曲の音が無いのでそろえない）
    pub fn evens_song(&self) -> bool {
        self.even_song && self.bgm
    }
}

impl Default for AutoMix {
    /// そのまま鳴らす
    fn default() -> Self {
        Self {
            bgm: true,
            shift_ms: 0.0,
            even_parts: false,
            even_song: false,
            faders: crate::drum_mix::UNITY,
        }
    }
}

/// ハイハットの音の止め方（上流の Muting LP）での音の役目。
/// 上流 `tPlaySound` と同じく、閉じたハイハット（0x11、自動の 0x84）と左ペダル（0x1B）を鳴らすと、
/// それより前に鳴らしたハイハットの音（閉じた・開いた）を止める
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hat {
    /// 閉じたハイハット。前のハイハットの音を止め、自分も後の音で止められる
    Closed,
    /// 開いたハイハット。後の音で止められる
    Open,
    /// 左ペダル。前のハイハットの音を止める
    Pedal,
}

impl Hat {
    /// レーン `lane` の音の役目
    pub fn of_lane(lane: DrumLane) -> Option<Self> {
        match lane {
            DrumLane::HH => Some(Self::Closed),
            DrumLane::HHO => Some(Self::Open),
            DrumLane::LP => Some(Self::Pedal),
            _ => None,
        }
    }

    /// 鳴らすと、前に鳴らしたハイハットの音を止める
    pub fn mutes(self) -> bool {
        matches!(self, Self::Closed | Self::Pedal)
    }

    /// ハイハットの音（後の音で止められる）
    pub fn is_hat(self) -> bool {
        matches!(self, Self::Closed | Self::Open)
    }
}

/// 自動で鳴らす音 1 つ（鳴らす形にしたもの）
#[derive(Debug, Clone, PartialEq)]
pub struct AutoVoice {
    pub ms: f64,
    /// `#WAVzz` の番号
    pub wav: u16,
    /// 音量（0〜1、`#VOLUME`）
    pub gain: f32,
    /// 左右（-1〜1、`#PAN`）
    pub pan: f32,
    /// 鳴らす長さ。同じ組の次の音が鳴るときはそこで止める（効果音 SE01〜SE05、ギター、ベース、
    /// [`ChartSounds::mute_hats`] のあとのハイハット）
    pub len_ms: Option<f64>,
    /// ハイハットの音の止め方での役目（ハイハットと左ペダルの音だけ）
    pub hat: Option<Hat>,
    /// 自動で叩く音符の音なら、その音符のレーン（シンバルのチョークで止める音を探すのに使う）
    pub lane: Option<DrumLane>,
    /// 音量をかけるパート
    pub part: Part,
}

/// 1 曲の譜面の音
#[derive(Debug, Clone, Default)]
pub struct ChartSounds {
    /// 自動で鳴らす音（時刻の順）
    pub auto: Vec<AutoVoice>,
    empty_hits: Vec<LaneSound>,
    hidden: Vec<LaneSound>,
    /// 音ごとの音量と左右（どちらも既定なら入れない）
    mix: HashMap<u16, (f32, f32)>,
    /// ドラムの音で、同じ音のファイルを大きい音量でも登録しているもの（ゴーストなど）の、そのいちばん大きい音量。
    /// 強さが届く機器で叩いたときは、こちらの大きさにして強弱は叩いた強さに任せる（[`Self::hit_gain_pan`]）
    full: HashMap<u16, f32>,
    /// 音符の音のパート（[`Self::set_parts`]。無い音はレーンのパート）
    parts: HashMap<u16, Part>,
}

impl ChartSounds {
    #[cfg(test)]
    pub fn new(chart: &Chart, tempo: &TempoMap) -> Self {
        Self::mixed(chart, tempo, AutoMix::default())
    }

    /// `auto` の BGM の有無・ずらしをかけて作る
    pub fn mixed(chart: &Chart, tempo: &TempoMap, auto: AutoMix) -> Self {
        let mut mix = HashMap::new();
        for c in &chart.chips {
            if mix.contains_key(&c.value) {
                continue;
            }
            let (volume, pan) = (chart.wav_volume(c.value), chart.wav_pan(c.value));
            if volume != 100 || pan != 0 {
                mix.insert(c.value, (f32::from(volume) / 100.0, f32::from(pan) / 100.0));
            }
        }
        let mut sounds = Self {
            auto: Vec::new(),
            empty_hits: tempo.empty_hit_sounds(chart),
            hidden: tempo.hidden_sounds(chart),
            mix,
            full: full_volumes(chart),
            parts: HashMap::new(),
        };
        sounds.auto = tempo
            .auto_sounds(chart)
            .into_iter()
            .filter(|a| auto.bgm || a.channel != AutoChannel::Bgm)
            .map(|a| {
                let (gain, pan) = sounds.gain_pan(a.wav);
                let shift = match a.channel {
                    AutoChannel::Bgm | AutoChannel::Se(_) | AutoChannel::Drum(_) => auto.shift_ms,
                    AutoChannel::Guitar | AutoChannel::Bass => 0.0,
                };
                AutoVoice {
                    ms: a.ms + shift,
                    wav: a.wav,
                    gain,
                    pan,
                    len_ms: a.cut_ms.map(|cut| cut - a.ms),
                    // 0x84 は自動で鳴らす閉じたハイハット（上流は 0x11 と同じに扱う）
                    hat: (a.channel == AutoChannel::Drum(0x84)).then_some(Hat::Closed),
                    lane: None,
                    part: Part::of_auto(a.channel),
                }
            })
            .collect();
        sounds.auto.sort_by(|a, b| a.ms.total_cmp(&b.ms));
        sounds
    }

    /// 音符の音（音の番号とパート、音符ごと）から、音ごとのパートを決める。自動で叩くレーンの音符を足す前に呼ぶ
    pub fn set_parts(&mut self, uses: &[(u16, Part)]) {
        self.parts = crate::drum_mix::wav_parts(uses);
    }

    /// レーン `lane` で鳴らす音 `wav` のパート
    pub fn part_of(&self, wav: u16, lane: DrumLane) -> Part {
        self.parts
            .get(&wav)
            .copied()
            .unwrap_or_else(|| Part::of_lane(lane))
    }

    /// 自動で叩くレーンの音符（時刻、音、レーン）を、自動で鳴らす音に足す（音量と左右はその音のもの）
    pub fn add_auto_notes(&mut self, notes: impl IntoIterator<Item = (f64, u16, DrumLane)>) {
        let added: Vec<AutoVoice> = notes
            .into_iter()
            .map(|(ms, wav, lane)| {
                let (gain, pan) = self.gain_pan(wav);
                AutoVoice {
                    ms,
                    wav,
                    gain,
                    pan,
                    len_ms: None,
                    hat: Hat::of_lane(lane),
                    lane: Some(lane),
                    part: self.part_of(wav, lane),
                }
            })
            .collect();
        if added.is_empty() {
            return;
        }
        self.auto.extend(added);
        self.auto.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    }

    /// 上流の Muting LP: 自動で鳴らすハイハットの音を、後の閉じたハイハットか左ペダルの音の時刻で止める
    /// （同じ時刻の音どうしでは止めない）。自動で鳴らす音をすべて足してから呼ぶ
    pub fn mute_hats(&mut self) {
        // まだ止めていないハイハットの音（`auto` の添え字）
        let mut ringing: Vec<usize> = Vec::new();
        for i in 0..self.auto.len() {
            let (at, Some(hat)) = (self.auto[i].ms, self.auto[i].hat) else {
                continue;
            };
            if hat.mutes() {
                ringing.retain(|&j| {
                    let v = &mut self.auto[j];
                    if v.ms >= at {
                        return true;
                    }
                    let len = at - v.ms;
                    v.len_ms = Some(v.len_ms.map_or(len, |l| l.min(len)));
                    false
                });
            }
            if hat.is_hat() {
                ringing.push(i);
            }
        }
    }

    /// シンバルのチョーク: 自動で叩くシンバルの音を、同じレーンの後のチョーク（時刻、レーン）の時刻で止める。
    /// 握れば鳴っている音がみな止まるのと同じく、チョークより前に鳴り始めたそのレーンの音をすべて止める
    /// （同じ時刻に鳴り始める音は止めない）。自動で鳴らす音をすべて足してから呼ぶ
    pub fn choke(&mut self, chokes: impl IntoIterator<Item = (f64, DrumLane)>) {
        choke_voices(&mut self.auto, chokes);
    }

    /// 読んでおく音（自動で鳴らす音、空打ちの音、見えない音符）
    pub fn wavs(&self) -> impl Iterator<Item = u16> + '_ {
        self.auto
            .iter()
            .map(|a| a.wav)
            .chain(self.empty_hits.iter().map(|s| s.wav))
            .chain(self.hidden.iter().map(|s| s.wav))
    }

    /// 音 `wav` の音量（0〜1）と左右（-1〜1）
    pub fn gain_pan(&self, wav: u16) -> (f32, f32) {
        self.mix.get(&wav).copied().unwrap_or((1.0, 0.0))
    }

    /// 叩いた音 `wav` の音量と左右。`by_touch`（強さが届く機器で、譜面の強弱を叩いた強さに任せる）なら、
    /// 同じ音のファイルを小さい音量で登録した音（ゴーストなど）も、そのファイルのいちばん大きい音量にする
    pub fn hit_gain_pan(&self, wav: u16, by_touch: bool) -> (f32, f32) {
        let (gain, pan) = self.gain_pan(wav);
        match self.full.get(&wav) {
            Some(&full) if by_touch => (full, pan),
            _ => (gain, pan),
        }
    }

    /// 曲の時刻 `ms` にレーン `lane` を音符の無い所で叩いたときの音。空打ちの音（0xB1〜）を決めてあればそれ
    pub fn empty_hit(&self, lane: DrumLane, ms: f64) -> Option<u16> {
        self.empty_hits
            .iter()
            .take_while(|s| s.ms <= ms)
            .filter(|s| s.lane == lane)
            .last()
            .map(|s| s.wav)
    }

    /// レーン `lane` の見えない音符のうち、曲の時刻 `ms` に一番近いもの（時刻と音）
    pub fn nearest_hidden(&self, lane: DrumLane, ms: f64) -> Option<(f64, u16)> {
        self.hidden
            .iter()
            .filter(|s| s.lane == lane)
            .min_by(|a, b| (a.ms - ms).abs().total_cmp(&(b.ms - ms).abs()))
            .map(|s| (s.ms, s.wav))
    }
}

/// シンバルのチョーク（[`ChartSounds::choke`]）: 時刻の順に並べた音 `voices` のうち、自動で叩くシンバルの音を、
/// 同じレーンの後のチョーク（時刻、レーン）の時刻で止める
pub fn choke_voices(voices: &mut [AutoVoice], chokes: impl IntoIterator<Item = (f64, DrumLane)>) {
    for (at, lane) in chokes {
        let end = voices.partition_point(|v| v.ms < at);
        for v in voices[..end].iter_mut().filter(|v| v.lane == Some(lane)) {
            let len = at - v.ms;
            v.len_ms = Some(v.len_ms.map_or(len, |l| l.min(len)));
        }
    }
}

/// 叩いた音になりうるチャンネル（ドラムのレーン、見えない音符 0x31〜0x3C、空打ちの音 0xB1〜0xBE）
fn hit_channel(c: u8) -> bool {
    DrumLane::from_channel(c).is_some() || matches!(c, 0x31..=0x3C | 0xB1..=0xBE)
}

/// 叩いた音になりうる音のうち、同じ音のファイルをもっと大きい音量でも登録しているものの、そのいちばん大きい音量（0〜1）。
/// 譜面の作者は、ゴーストや弱い打ちを、同じファイルを小さい `#VOLUME` で登録し直して書く（手元の 335 譜面の 74 %）
fn full_volumes(chart: &Chart) -> HashMap<u16, f32> {
    let mut wavs: Vec<u16> = chart
        .chips
        .iter()
        .filter(|c| hit_channel(c.channel))
        .map(|c| c.value)
        .collect();
    wavs.sort_unstable();
    wavs.dedup();
    // ファイルの名前（大文字小文字と区切りの違いは同じとみなす） → いちばん大きい音量
    let file = |w: u16| {
        chart
            .wav(w)
            .map(|f| f.trim().replace('\\', "/").to_lowercase())
    };
    let mut loudest: HashMap<String, u8> = HashMap::new();
    for &w in &wavs {
        if let Some(f) = file(w) {
            let v = loudest.entry(f).or_insert(0);
            *v = (*v).max(chart.wav_volume(w));
        }
    }
    wavs.into_iter()
        .filter_map(|w| {
            let full = *loudest.get(&file(w)?)?;
            (full > chart.wav_volume(w)).then_some((w, f32::from(full) / 100.0))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sounds(text: &str) -> ChartSounds {
        let chart = dtx::parse(text);
        ChartSounds::new(&chart, &TempoMap::build(&chart))
    }

    #[test]
    fn auto_voices_carry_volume_pan_and_cut() {
        // BPM 120 で小節 1 は 2000ms から。SE01 は次の音で止める
        let s = sounds("#BPM 120\n#VOLUME02 60\n#PAN02 -50\n#00101: 01\n#00161: 0202\n");
        assert_eq!(
            s.auto,
            vec![
                AutoVoice {
                    ms: 2000.0,
                    wav: 1,
                    gain: 1.0,
                    pan: 0.0,
                    len_ms: None,
                    hat: None,
                    lane: None,
                    part: Part::Bgm,
                },
                AutoVoice {
                    ms: 2000.0,
                    wav: 2,
                    gain: 0.6,
                    pan: -0.5,
                    len_ms: Some(1000.0),
                    hat: None,
                    lane: None,
                    part: Part::Bgm,
                },
                AutoVoice {
                    ms: 3000.0,
                    wav: 2,
                    gain: 0.6,
                    pan: -0.5,
                    len_ms: None,
                    hat: None,
                    lane: None,
                    part: Part::Bgm,
                },
            ]
        );
        assert_eq!(s.gain_pan(9), (1.0, 0.0));
    }

    #[test]
    fn quieter_copies_of_a_drum_sound_get_its_full_volume_by_touch() {
        // スネアを 100 と 40（ゴースト）で登録、ハイハットは 70 だけ、BGM の同じファイルは数えない
        let s = sounds(
            "#BPM 120\n#WAV02: sounds/snare.wav\n#WAV0C: Sounds\\Snare.WAV\n#VOLUME0C 40\n#WAV03: hh.wav\n#VOLUME03 70\n\
             #WAV04: kick.wav\n#VOLUME04 50\n#WAV05: kick.wav\n#VOLUME05 30\n\
             #00112: 020C\n#00111: 03\n#00101: 05\n#00113: 0400\n",
        );
        assert_eq!(s.hit_gain_pan(0x0C, false), (0.4, 0.0));
        assert_eq!(s.hit_gain_pan(0x0C, true), (1.0, 0.0));
        assert_eq!(s.hit_gain_pan(2, true), (1.0, 0.0));
        // ほかに登録の無い音は、譜面の音量のまま
        assert_eq!(s.hit_gain_pan(3, true), (0.7, 0.0));
        // BGM のチャンネルでだけ使う大きさは数えない
        assert_eq!(s.hit_gain_pan(4, true), (0.5, 0.0));
    }

    #[test]
    fn auto_notes_join_in_time_order() {
        let mut s = sounds("#BPM 120\n#VOLUME05 50\n#00101: 01\n#00201: 02\n#00112: 0005\n");
        s.add_auto_notes([(3000.0, 5, DrumLane::SD)]);
        let order: Vec<(f64, u16, f32)> = s.auto.iter().map(|a| (a.ms, a.wav, a.gain)).collect();
        assert_eq!(
            order,
            vec![(2000.0, 1, 1.0), (3000.0, 5, 0.5), (4000.0, 2, 1.0)]
        );
    }

    #[test]
    fn closed_hats_and_the_left_pedal_cut_the_hats_before_them() {
        use DrumLane::*;
        // 0x84（自動で鳴らす閉じたハイハット、音 09）は 3000ms
        let mut s = sounds("#BPM 120\n#00184: 0009\n");
        s.add_auto_notes([
            (2000.0, 1, HHO),
            (2500.0, 1, HHO),
            (3000.0, 1, HHO),
            (3500.0, 3, LP),
            (3500.0, 4, SD),
            (4000.0, 2, HH),
        ]);
        let lens = |s: &ChartSounds| -> Vec<(f64, u16, Option<f64>)> {
            s.auto.iter().map(|a| (a.ms, a.wav, a.len_ms)).collect()
        };
        // Muting LP が OFF なら止めない
        assert!(lens(&s).iter().all(|l| l.2.is_none()));
        s.mute_hats();
        let got = lens(&s);
        let len = |ms: f64, wav: u16| got.iter().find(|l| l.0 == ms && l.1 == wav).unwrap().2;
        // 開いたハイハットは開いたハイハットでは止めず、0x84 で止める
        assert_eq!(len(2000.0, 1), Some(1000.0));
        assert_eq!(len(2500.0, 1), Some(500.0));
        // 同じ時刻の音どうしは止めない。左ペダルで、開いたハイハットも 0x84 も止める
        assert_eq!(len(3000.0, 1), Some(500.0));
        assert_eq!(len(3000.0, 9), Some(500.0));
        // 左ペダル・スネア・最後のハイハットはそのまま
        assert_eq!(len(3500.0, 3), None);
        assert_eq!(len(3500.0, 4), None);
        assert_eq!(len(4000.0, 2), None);
    }

    #[test]
    fn chokes_cut_the_auto_cymbals_before_them_in_their_lane() {
        use DrumLane::*;
        let mut s = sounds("#BPM 120\n#00101: 09\n");
        s.add_auto_notes([
            (1000.0, 1, CY),
            (1500.0, 1, CY),
            (1500.0, 2, LC),
            (2500.0, 1, CY),
        ]);
        s.choke([(2000.0, CY), (2500.0, CY)]);
        let len = |ms: f64, wav: u16| {
            s.auto
                .iter()
                .find(|v| v.ms == ms && v.wav == wav)
                .unwrap()
                .len_ms
        };
        // 2000ms のチョークで、前に鳴った右シンバルをどちらも止める。左シンバルと BGM は止めない
        assert_eq!(len(1000.0, 1), Some(1000.0));
        assert_eq!(len(1500.0, 1), Some(500.0));
        assert_eq!(len(1500.0, 2), None);
        assert_eq!(len(2000.0, 9), None);
        // 同じ時刻に鳴り始める音は止めない
        assert_eq!(len(2500.0, 1), None);
    }

    #[test]
    fn auto_mix_scales_drops_and_shifts() {
        // BGM（01）とギター（03）は 2000ms、SE01（02）は 3000ms
        let text = "#BPM 120\n#00101: 01\n#00161: 0002\n#00120: 0300\n";
        let chart = dtx::parse(text);
        let s = ChartSounds::mixed(
            &chart,
            &TempoMap::build(&chart),
            AutoMix {
                bgm: false,
                shift_ms: 600.0,
                ..AutoMix::default()
            },
        );
        let got: Vec<(f64, u16, f32)> = s.auto.iter().map(|a| (a.ms, a.wav, a.gain)).collect();
        // BGM は鳴らさず、効果音だけ 600ms 遅らせる（ギターはずらさない）。音量は出力で系統ごとにかける
        assert_eq!(got, vec![(2000.0, 3, 1.0), (3600.0, 2, 1.0)]);
        let mut s = s;
        s.add_auto_notes([(2000.0, 4, DrumLane::SD)]);
        assert_eq!(s.auto[0].gain, 1.0);
    }

    #[test]
    fn empty_hit_sound_takes_effect_from_its_time() {
        // 空打ちの音は小節 1 の頭（2000ms）に SD を 07、2 拍目（3000ms）に 08 にする
        let s = sounds("#BPM 120\n#001B2: 0708\n#00132: 0009\n");
        assert_eq!(s.empty_hit(DrumLane::SD, 1999.0), None);
        assert_eq!(s.empty_hit(DrumLane::SD, 2000.0), Some(7));
        assert_eq!(s.empty_hit(DrumLane::SD, 3500.0), Some(8));
        assert_eq!(s.empty_hit(DrumLane::HH, 3500.0), None);
        assert_eq!(s.nearest_hidden(DrumLane::SD, 0.0), Some((3000.0, 9)));
        assert_eq!(s.nearest_hidden(DrumLane::BD, 0.0), None);
        let mut w: Vec<u16> = s.wavs().collect();
        w.sort();
        assert_eq!(w, vec![7, 8, 9]);
    }

    #[test]
    fn sounds_carry_their_drum_part() {
        // 01 は BGM、09 は 0x85（自動で鳴らすシンバル）、0A は CY のレーンのスプラッシュ（特殊な音）、0B は SD
        let text = "#BPM 120\n#WAV0A: splash.wav\n#00101: 01\n#00185: 09\n#00116: 0A\n#00112: 0B\n";
        let chart = dtx::parse(text);
        let tempo = TempoMap::build(&chart);
        let notes = tempo.drum_notes(&chart);
        let uses = crate::drum_mix::note_parts(&notes, &chart.sound_kinds(&notes));
        let mut s = ChartSounds::new(&chart, &tempo);
        s.set_parts(&uses);
        let parts: Vec<(u16, Part)> = s.auto.iter().map(|a| (a.wav, a.part)).collect();
        assert_eq!(parts, vec![(1, Part::Bgm), (9, Part::Cy)]);
        s.add_auto_notes(notes.iter().map(|n| (n.ms, n.wav, n.lane)));
        let part = |w: u16| s.auto.iter().find(|a| a.wav == w).map(|a| a.part);
        assert_eq!(part(0x0A), Some(Part::Special));
        assert_eq!(part(0x0B), Some(Part::Sd));
        // 音符に無い音（空打ちの音など）は鳴らすレーンのパート
        assert_eq!(s.part_of(0x0A, DrumLane::CY), Part::Special);
        assert_eq!(s.part_of(0x20, DrumLane::HHO), Part::Hh);
    }
}
