//! 1 曲を遊ぶ。譜面・音・判定・入力をまとめ、曲の時刻で動かす。
//! 練習（区間ループ）も同じ形で動かす。練習の時計は「始めてからの実時間」で、周ごとに音符と BGM を後ろへ足す。
//! 基礎練習（ドリル）は型から作った譜面を、ふつうの演奏と同じ時計と判定で動かす。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use dtx::{Chart, DrumLane, ExtraLanes, KindSet, SoundKind, TempoGuide, TempoMap};
use engine::analysis::{NoteResult, Tendency, WeakPhrase, mean_and_sd};
use engine::choke::{ChokeJudge, ChokeNote, ChokeTally};
use engine::clock::MidiTimestampMapper;
use engine::input::{Articulation, InputEvent, MidiMessage, MidiProfile, Normalizer, Pad, Target};
use engine::judge::{Hit, HitWindows, Judge, JudgeEvent, Judgement, LaneGroups, Tally};
use engine::practice::{Attempt, Section, SectionTimes, SpeedPlan, place};
use engine::practice_way::{Way, cut_span};
use engine::stroke::{SnareRule, Stroke, StrokeTally};
use i18n::tf;
use records::{Lap, NoteHit, SectionClear, Session, SessionKind, StrayHit};

use crate::audio::{AudioOut, Bus, HitTiming, Sound, click, click_gain, drum_voice, load_sound};
use crate::chart_sound::{AutoMix, AutoVoice, ChartSounds, Hat};
use crate::choke_pick::ChokePicker;
use crate::drill::{DrillOutcome, DrillPlay};
use crate::history::OvercomeCheck;
use crate::midi::RawMidi;
use crate::pad_mute::{self, PadMute, SongNote};
use crate::pause_care::{Away, GaugeLeft, LeadIn};
use crate::practice::{
    CLEAR_HOLD_MS, LapSummary, Practice, PracticeOptions, StrayHint, TIME_UP_HOLD_MS,
    count_per_measure,
};
use crate::replay::{Feed, Take};
use crate::result_detail::{PadTally, pad_tallies};
use crate::song_audio::SongAudio;
use crate::stretch::{SectionAudio, mix_bgm};
use crate::time::host_us;

/// 曲の最後のチップの時刻
fn last_chip_ms(chart: &dtx::Chart, tempo: &dtx::TempoMap) -> f64 {
    chart
        .chips
        .iter()
        .map(|c| tempo.chip_ms(c))
        .fold(0.0, f64::max)
}

/// 普通に遊んだときの曲の長さ（ミリ秒）。演奏の画面の曲の位置と同じ数え方
pub fn song_length_ms(chart: &dtx::Chart, tempo: &dtx::TempoMap) -> f64 {
    last_chip_ms(chart, tempo) + SONG_TAIL_MS
}

/// 曲が始まる前の空白（ミリ秒）
const LEAD_IN_MS: f64 = 2000.0;

/// 練習で、助走の前に置く空白（ミリ秒）
const PRACTICE_LEAD_IN_MS: f64 = 1000.0;

/// 基礎練習で、最後の小節が終わってから結果へ移るまで（ミリ秒）
const DRILL_TAIL_MS: f64 = 1000.0;
/// 曲の最後のチップから、結果へ移るまで（ミリ秒）
pub const SONG_TAIL_MS: f64 = 2000.0;
/// 「曲を通して」で、始める前に伸ばしておく曲の音（演奏の時刻のはじめからの長さ、ミリ秒）。残りは演奏しながら伸ばす
const THROUGH_READY_MS: f64 = 6000.0;
/// 「曲を通して」で、曲の終わりのあとまで伸ばしておく曲の音（ミリ秒）。結果へ移るシャッターのあいだも鳴っているので
const THROUGH_TAIL_MS: f64 = 5000.0;
/// 間違えて始めた曲から戻れるのは、最初の叩く音符のこれだけ前まで（[`Play::before_first_note`]）
pub const FIRST_NOTE_MARGIN_MS: f64 = 300.0;
/// 限界チャレンジで 3 つ落としてから結果へ移るまで（ミリ秒）
const DRILL_STOP_MS: f64 = 1500.0;
/// 聞いてまねるのお手本の音の番号（譜面の `#WAVzz` は 36 × 36 未満なので重ならない）
const DEMO_WAV: u16 = 0xF000;

/// メトロノームの音に付ける目印（一時停止の板で切ったとき、鳴らす予定の音を取りやめる）
const METRONOME_TAG: u8 = 2;

/// 待ちモードで、同じ音符の並び（いっしょに叩く音符）とみなす時刻の差（ミリ秒）
const CHORD_MS: f64 = 1.0;
/// 待ちモードで、止まったまま何も叩かずにこれだけ過ぎたら一時停止する（秒。ドラムだけで止められるように）
pub const WAIT_REST_S: u32 = 10;

/// 待ちモードの時計。まだ叩いていない音符が判定の線に来たら、合うパッドを叩くまで曲の時刻を止める。
/// 叩いた音は鳴らしたいので、音の出力の時計は止めない。止めていた時間の合計だけ、曲の時刻を出力の時計より遅らせる
#[derive(Debug, Clone, Default)]
struct WaitClock {
    /// 出力の時計より遅らせている時間（ミリ秒）
    lag_ms: f64,
    /// 止めている曲の時刻と、止めたホスト時刻
    held: Option<(f64, i64)>,
    /// 止めて待っている判定の音符（いっしょに叩く音符をまとめて）
    notes: Vec<usize>,
    /// ここより前の判定の音符は、もう待たない（済んだか、自動で叩く）
    next: usize,
    /// 止まってから、または最後に叩いてから（一時停止から続けてから）のホスト時刻
    quiet_since_us: i64,
}

/// 練習の区間の BGM をまとめるとき、助走の前と着地のあとに足す余白（曲のミリ秒）。伸ばした音の端のにじみを周に入れないため
const SECTION_MARGIN_MS: f64 = 1000.0;

/// 区間の音を作る曲の時刻の範囲。区間ごとに助走の頭から着地のあとまで（前後に余白）。重なる範囲は 1 つにまとめる
fn audio_ranges(tempo: &TempoMap, sections: &[Section]) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = sections
        .iter()
        .map(|&s| {
            let t = SectionTimes::new(tempo, s);
            (
                t.run_up_ms - SECTION_MARGIN_MS,
                t.tail_ms.max(t.end_ms) + SECTION_MARGIN_MS,
            )
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in v {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// 落ちてくる音符が見え始めるより、これだけ前に周を並べる（ミリ秒）
const LAY_MARGIN_MS: f64 = 500.0;

/// 自動で鳴らす音（BGM・効果音など）を、今よりこれだけ先の分まで出力に渡しておく（ミリ秒）
const AUTO_AHEAD_MS: f64 = 1500.0;

/// 一時停止から続けるとき、まだ判定していなかった音符の、これだけ前までを「止めた所」とする（ミリ秒）
const OPEN_NOTE_MS: f64 = 40.0;
/// ゲージの残りを見るとき、判定の線に着くまでこれだけの音符も数える（ミリ秒）
const DUE_MS: f64 = 50.0;

/// 自動で叩いたときのレーンの光の強さ（ベロシティ）
const AUTO_VELOCITY: u8 = 100;

/// 最後まで遊ばなかったプレイのリプレイを、最後の判定からどれだけあとで終えるか（ミリ秒）
const REPLAY_TAIL_MS: f64 = 1500.0;

/// 練習の出来事。演奏の画面が取り出して音を鳴らし、終わったら結果へ進む
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PracticeEvent {
    /// 段を越えた（次の段へ）
    StepUp,
    /// 目標の段を越えた
    Cleared,
    /// クリアを見せ終えた。この時刻（曲の時刻）までで結果へ
    Finished { at_ms: f64 },
    /// 1 周叩かなかったので休みにした（一時停止の板を出す）
    Rest,
}

/// 画面の効果に使う出来事。演奏画面が毎フレーム取り出す
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fx {
    /// 叩いた（判定に関わらず。レーンの光とパッドの動き）。`lane` は叩いたパッドのレーン。
    /// `rim` はスネアのリム（リムショットかクロススティック）で叩いた（自動ならリムの音符を叩いた）
    Hit {
        lane: DrumLane,
        velocity: u8,
        rim: bool,
        /// 特殊な音の追加レーン（0 が 1 本目）で叩いた・その音符を取った。光らせるのは `lane` でなくこのレーン
        extra: Option<usize>,
    },
    /// スネアの音符を、違う所で叩いた（判定はそのまま）。`want` は叩くべきだった方
    WrongStroke { want: Stroke },
    /// 音符を判定した（見逃しも）。`lane` と `note_ms` は音符のもの
    Judged {
        lane: DrumLane,
        judgement: Judgement,
        offset_ms: Option<f64>,
        note_ms: f64,
        /// 音符を出した特殊な音の追加レーン（0 が 1 本目。元のレーンの音符は `None`）
        extra: Option<usize>,
    },
    /// 音符の無いところを叩いて MISS にした（上流の Tight）。`lane` は叩いたパッドのレーン
    StrayMiss { lane: DrumLane },
}

/// 判定の決まり（設定から）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rules {
    /// 自動で叩くレーン（上流の AutoPlay）
    pub auto: Vec<DrumLane>,
    /// 自動で鳴らす特殊な音の種類（クラップなど。音符は判定から外し、時刻どおりに鳴らす）
    pub auto_kinds: Vec<SoundKind>,
    /// 特殊な音の追加レーンに出す種類（全部の曲の設定か、この曲だけの設定）
    pub extra_lanes: ExtraLanes,
    /// 譜面が追加レーンを決めていれば（`#EXLANE1`・`#EXLANE2`）、`extra_lanes` の代わりにそれを使う
    pub chart_extra_lanes: bool,
    /// 使う追加レーンの数（設定の「追加レーン」。0 なら使わない）。譜面が決めた追加レーンも、これより後のものは
    /// 元のレーンに出す
    pub extra_lane_count: usize,
    /// 判定の幅（ペダル以外）
    pub windows: HitWindows,
    /// バスドラム・左ペダル・左バスドラムの判定の幅
    pub pedal_windows: HitWindows,
    /// 音符の無いところを叩くと MISS（上流の Tight。練習では使わない）
    pub tight: bool,
    pub gauge: GaugeRule,
    /// 叩き分け（譜面に無いレーンは共通に寄せてから使う）
    pub groups: LaneGroups,
    pub hit_sounds: HitSoundRule,
    /// 自動で鳴らす音の音量・BGM の有無・ずらし
    pub auto_mix: AutoMix,
    /// メトロノームを鳴らす
    pub metronome: bool,
    /// 早すぎた GOOD と POOR はすぐに決めず、もっと近い打撃が来たら取り直す（[`Judge::set_retake`]）。
    /// 遊ぶときはいつも使う。前の版で遊んだ記録のリプレイは使わない（遊んだときと同じ判定にする）
    pub retake: bool,
    /// スネアの打ち分け（リムの音符をリムショットとクロススティックに分けるかなど）
    pub snare: SnareRule,
    /// シンバルのチョーク（譜面の止める所）の扱い
    pub choke: ChokeMode,
    /// 自分で握ったチョークを拾う（普通の演奏だけ。結果の画面から譜面に書き足せる）
    pub pick_chokes: bool,
    /// ライドのベルの音符を見分ける（見た目を変えるだけで、判定は変えない）
    pub ride_bell: bool,
}

/// シンバルのチョーク（譜面で決めた、叩いたシンバルを握って止める所）の扱い（設定「シンバルのチョーク」）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChokeMode {
    /// 自分で握って止める（判定する）。握ったことを送れる機器が無ければ自動で止める
    #[default]
    Grab,
    /// 譜面の時刻で自動で止める（判定しない）
    Auto,
    /// 使わない（シンバルは鳴らしきる）
    Off,
}

impl ChokeMode {
    /// 設定「シンバルのチョーク」の選んだ番号から
    pub fn from_choice(i: usize) -> Self {
        match i {
            1 => Self::Auto,
            2 => Self::Off,
            _ => Self::Grab,
        }
    }
}

/// チョークで止めるシンバルの音符（同じレーンで、チョークの前にいちばん後に鳴る音符）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChokeFrom {
    /// 音符の時刻（曲の時刻）
    pub ms: f64,
    /// 判定する音符なら、その添字（自動で鳴らす特殊な音の音符なら None）
    pub note: Option<usize>,
}

/// チョーク `c` で止めるシンバルの音符。判定する音符 `notes` と自動で鳴らす特殊な音の音符 `auto_notes`
/// （どちらも時刻の順）のうち、同じレーンでチョークより前のいちばん後のもの
fn choke_source(
    notes: &[dtx::DrumNote],
    auto_notes: &[dtx::DrumNote],
    c: &ChokeNote,
) -> Option<ChokeFrom> {
    let last = |ns: &[dtx::DrumNote]| {
        let end = ns.partition_point(|n| n.ms < c.ms);
        ns[..end].iter().rposition(|n| n.lane == c.lane)
    };
    let judged = last(notes).map(|i| ChokeFrom {
        ms: notes[i].ms,
        note: Some(i),
    });
    let auto = last(auto_notes).map(|i| ChokeFrom {
        ms: auto_notes[i].ms,
        note: None,
    });
    match (judged, auto) {
        (Some(j), Some(a)) if a.ms > j.ms => Some(a),
        (j, a) => j.or(a),
    }
}

/// 叩いた音の鳴らし方（上流の HH / FT / CY Priority と Muting LP）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitSoundRule {
    /// 共通にしたレーンで別のレーンの音符を取ったとき、叩いたパッドのレーンの音を鳴らす
    /// （ハイハットと左シンバル、ロータムとフロアタム、シンバルとライドの順）
    pub pad_first: [bool; 3],
    /// 閉じたハイハットか左ペダルの音を鳴らしたら、鳴っているハイハットの音（叩いた音と自動で鳴らす音）を止める
    pub muting_lp: bool,
}

impl Default for HitSoundRule {
    fn default() -> Self {
        Self {
            pad_first: [false; 3],
            muting_lp: true,
        }
    }
}

/// ハイハットの音に付ける目印（閉じたハイハットと左ペダルで止める。目印はビットの組）
const HH_TAG: u8 = 1;
/// 叩いたシンバルの音に付ける目印（叩いたパッドを握ったら止める。チョーク）。メトロノームの目印とも重ねない
const CY_TAG: u8 = 4;
const LC_TAG: u8 = 8;
const RD_TAG: u8 = 16;

/// 叩いたパッドのレーン `lane` の、握って止めるための目印（シンバルでなければ 0）
fn choke_tag(lane: DrumLane) -> u8 {
    match lane {
        DrumLane::CY => CY_TAG,
        DrumLane::LC => LC_TAG,
        DrumLane::RD => RD_TAG,
        _ => 0,
    }
}

/// パッド `pad` を握ったら止める音の目印（[`engine::input`] のパッドとレーンの対応と同じ）
fn grip_tag(pad: Pad) -> u8 {
    match pad {
        Pad::Crash1 => LC_TAG,
        Pad::Crash2 => CY_TAG,
        Pad::Ride => RD_TAG,
        Pad::HiHat => HH_TAG,
        _ => 0,
    }
}

/// レーン `lane` のチョークで止める、叩いた音の目印。叩き分けの寄せ方 `groups` でそのレーンの音符を取れる
/// シンバルのパッドで叩いた音も止める
fn choke_tags(lane: DrumLane, groups: &LaneGroups) -> u8 {
    dtx::CHOKE_LANES
        .iter()
        .filter(|&&l| l == lane || groups.accepts(l, lane))
        .fold(0, |tags, &l| tags | choke_tag(l))
}

/// ハイハットの音なら [`HH_TAG`]
fn hat_tag(hat: Option<Hat>) -> u8 {
    if hat.is_some_and(Hat::is_hat) {
        HH_TAG
    } else {
        0
    }
}

/// 叩いた音の止め方。鳴らす音のレーン `sound_lane` と叩いたパッドのレーン `pad_lane` から、
/// 鳴らす前に鳴っているハイハットの音を止めるか（上流の Muting LP が `muting_lp`）と、鳴らす音に付ける目印
fn hit_sound_tags(muting_lp: bool, sound_lane: DrumLane, pad_lane: DrumLane) -> (bool, u8) {
    let hat = Hat::of_lane(sound_lane);
    (
        muting_lp && hat.is_some_and(Hat::mutes),
        hat_tag(hat) | choke_tag(pad_lane),
    )
}

/// ゲージの増え方と減り方（上流 `CActPerfCommonGauge`）。演奏の画面がこれでゲージを動かす
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeRule {
    /// MISS の減りにかける数（上流 `fDamageLevelFactor`。ふつうは 0.5）
    pub miss_factor: f64,
    /// ミスの許容数（上流の Risky。0 なら使わない）
    pub risky: u32,
    /// GREAT と GOOD でも MISS と同じだけ減る（上流の HAZARD）
    pub hazard: bool,
}

impl Default for GaugeRule {
    fn default() -> Self {
        Self {
            miss_factor: 0.5,
            risky: 0,
            hazard: false,
        }
    }
}

/// 取り出されないまま溜められる効果の数（画面を描いていないあいだに増え続けないように）
const MAX_FX: usize = 1024;

/// 小節線と拍線（曲の時刻）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatLine {
    pub ms: f64,
    /// 小節の頭（false なら拍の線）
    pub bar: bool,
}

/// 最後に届いた入力（電子ドラムの確認用に画面に出す）
#[derive(Debug, Clone)]
pub struct LastInput {
    pub source: String,
    pub pad: Option<Pad>,
    pub articulation: Option<Articulation>,
    pub lane: Option<DrumLane>,
    /// ドラムのレーンに無い音（スプラッシュなど）のパッドなら、その種類（ほかは空）
    pub kinds: KindSet,
    /// 特殊な音の追加レーンのパッドなら、そのレーン（0 が 1 本目）
    pub extra: Option<u8>,
    pub velocity: u8,
    pub hh_pedal: Option<u8>,
    /// ハイハットを半開きで叩いた（HH と HHO のどちらの音符も取れる）
    pub half_open: bool,
}

/// 1 曲を遊び終えたときの成績
#[derive(Debug, Clone)]
pub struct Outcome {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub level: Option<f64>,
    pub notes: usize,
    pub tally: Tally,
    /// 叩けた音符のずれ（ミリ秒、マイナスは早い）の平均と標準偏差
    pub offset_mean_ms: Option<f64>,
    pub offset_sd_ms: Option<f64>,
    /// 叩けた音符のずれ（結果の画面の散らばりに使う）と、判定の幅（ペダル以外）
    pub offsets: Vec<f64>,
    pub windows: HitWindows,
    /// 結果の画面の「ずれ」の板（普通のプレイだけ。記録を読んでから入れる）
    pub lag: Option<crate::lag_view::LagResult>,
    /// 最後まで遊んだ（途中でやめたら false）
    pub cleared: bool,
    /// 小節ごとの音符の数（長さが譜面の小節の数）
    pub notes_per_measure: Vec<usize>,
    /// 今回の、音符ごとの判定（苦手の帯に使う。記録が読めないときもこれで出す）
    pub results: Vec<NoteResult>,
    /// 今回の、パッドごとの成績（自動で叩いた音符は入れない）
    pub pads: Vec<PadTally>,
    /// 苦手な小節（記録を読んでから入れる）
    pub weak: Option<WeakMap>,
    /// 練習でクリアした区間を、今回のプレイで克服したか（記録を読んでから入れる）
    pub overcome: Vec<OvercomeCheck>,
    /// すべての曲を通した叩き方のくせ（記録を読んでから入れる）
    pub tendencies: Vec<Tendency>,
    /// 始めた時刻（UNIX 秒）
    pub started_at: i64,
    /// 練習なら、その決めごとと周ごとの成績
    pub practice: Option<PracticeOutcome>,
    /// 練習の「曲を通して」なら、その決めごと（ほかは普通の演奏と同じように出す）
    pub through: Option<PracticeOptions>,
    /// 基礎練習なら、段ごとの出来と手ごとのずれ
    pub drill: Option<DrillOutcome>,
    /// スネアの打ち分け（譜面にリムの音符があり、電子ドラムで叩いたときだけ）
    pub strokes: Option<StrokeTally>,
    /// シンバルのチョークの集計（自分で握るチョークが無ければ 0 / 0）
    pub chokes: ChokeTally,
    /// 自分で握って拾ったチョーク（普通の演奏で拾ったものがあるときだけ。結果の画面から譜面に書き足せる）
    pub picked_chokes: Option<crate::choke_pick::PickedChokes>,
    /// 記録に残したセッションの番号（普通のプレイなら、結果の画面からリプレイを見られる）
    pub session_id: Option<i64>,
    /// 今日のメニューの 1 つなら、その進み具合（結果の画面で CY で次へ）
    pub today: Option<crate::today::Mark>,
}

impl Outcome {
    /// 選曲から始めた普通の演奏（練習でも基礎練習でもない）
    pub fn plain(&self) -> bool {
        self.practice.is_none() && self.through.is_none() && self.drill.is_none()
    }

    /// 練習なら、その決めごと（「曲を通して」も）
    pub fn practice_options(&self) -> Option<PracticeOptions> {
        self.practice.as_ref().map(|p| p.options).or(self.through)
    }
}

/// 練習 1 回の成績
#[derive(Debug, Clone)]
pub struct PracticeOutcome {
    pub options: PracticeOptions,
    pub laps: Vec<LapSummary>,
    /// 段の挑戦ごとのまとめ（途中でやめた挑戦も、最後まで叩いた周があれば入れる）
    pub attempts: Vec<Attempt>,
    /// 練習した時間（最初の助走から、やめるまで。ミリ秒）
    pub elapsed_ms: f64,
    /// 目標の段を越えた
    pub cleared: bool,
    /// 時間の区切りを過ぎて終えた（今日のメニュー）
    pub timed_out: bool,
    /// めぐるやり方で、最後の所まで叩き終えた
    pub toured: bool,
    /// 待ちモードで、周をすべて叩き終えた
    pub waited: bool,
    /// 空打ちが偏っているパッド（拾いすぎの疑い）
    pub strays: Option<StrayHint>,
    /// 最後まで叩いた周のずれの平均（ミリ秒）と打った数
    pub offset: Option<(f64, usize)>,
    /// 譜面の絵（ミスした所に印を付けて出す）
    pub picture: crate::chart_picture::ChartPicture,
}

/// 苦手な小節の地図（結果の画面に出す）
#[derive(Debug, Clone)]
pub struct WeakMap {
    /// 小節ごとの苦手度（0〜1）。記録の無い小節は None
    pub weakness: Vec<Option<f64>>,
    pub phrases: Vec<WeakPhrase>,
    /// 何回ぶんの普通のプレイの記録から出したか
    pub plays: usize,
    /// 何周ぶんの練習の記録から出したか
    pub practice_laps: usize,
}

/// 隠した小節の帯を描くための中身
#[derive(Debug, Clone, PartialEq)]
pub struct BlindView {
    /// 隠した小節（画面の時刻の範囲。時刻の順）
    pub bars: Vec<(f64, f64)>,
    /// 隠すレーン（`DrumLane as usize` のビット）
    pub lanes: u16,
    /// 全部隠す（レーンの並び全体を暗くする）
    pub all: bool,
    /// 隠し始めに出す札
    pub label: String,
}

/// この曲で特殊な音の追加レーンに出す種類。譜面が決めた追加レーン `chart` があればそれ、無ければ `base`。
/// 自動で鳴らす種類 `auto` は出さない。使う追加レーンは `lanes` 本まで（それより後は元のレーン）
pub fn song_extra_lanes(
    base: ExtraLanes,
    chart: Option<ExtraLanes>,
    auto: &[SoundKind],
    lanes: usize,
) -> ExtraLanes {
    let mut out = chart.unwrap_or(base);
    for &k in auto {
        out.set(k, None);
    }
    for (i, set) in out.0.iter_mut().enumerate() {
        if i >= lanes {
            *set = KindSet::EMPTY;
        }
    }
    out
}

/// 特殊な音の音符を、自動で鳴らすものと判定するものに分けたもの
struct KindSplit {
    /// 自動で鳴らす特殊な音の音符
    auto_notes: Vec<dtx::DrumNote>,
    /// 判定する音符
    notes: Vec<dtx::DrumNote>,
    /// 判定する音符のうち、特殊な音のもの（音の番号とレーンの組ごと）
    kinds: HashMap<(u16, DrumLane), SoundKind>,
    /// この譜面にあって自動にした種類（記録に残し、リプレイで同じ音符を判定する）
    auto_kinds: Vec<SoundKind>,
}

impl KindSplit {
    /// 時刻順の音符 `notes` を、音の種類 `kinds` のうち `auto` の種類の音符とそれ以外に分ける
    fn new(
        notes: Vec<dtx::DrumNote>,
        kinds: &HashMap<(u16, DrumLane), SoundKind>,
        auto: &[SoundKind],
    ) -> Self {
        let auto_kinds = SoundKind::ALL
            .into_iter()
            .filter(|k| auto.contains(k) && kinds.values().any(|v| v == k))
            .collect();
        let (auto_notes, notes) = notes.into_iter().partition(|n| {
            kinds
                .get(&(n.wav, n.lane))
                .is_some_and(|k| auto.contains(k))
        });
        let kinds = kinds
            .iter()
            .filter(|(_, k)| !auto.contains(k))
            .map(|(&key, &k)| (key, k))
            .collect();
        Self {
            auto_notes,
            notes,
            kinds,
            auto_kinds,
        }
    }
}

/// 曲を始める前に特殊な音の扱いを選び直すのに要るもの（[`Play::set_auto_kinds`]）
struct KindSource {
    /// 分ける前の音符（時刻順）
    notes: Vec<dtx::DrumNote>,
    /// 音符の音の種類（すべて）
    kinds: HashMap<(u16, DrumLane), SoundKind>,
    /// 叩き分けの寄せ方（音符にあわせる前）
    groups: LaneGroups,
    /// 自動で叩くレーン
    auto_lanes: Vec<DrumLane>,
    /// 自動で叩くレーンと特殊な音を足す前の、自動で鳴らす音
    base_auto: Vec<AutoVoice>,
    /// 自動で鳴らすハイハットの音を止める（上流の Muting LP）
    muting_lp: bool,
}

pub struct Play {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub level: Option<f64>,
    pub judge: Judge,
    pub audio: Option<AudioOut>,
    pub end_ms: f64,
    /// 入力の遅れの補正（全体）。叩いた時刻からこの分を引く
    pub input_offset_ms: f64,
    /// この曲の補正。入力の補正（全体）に足して、判定をこの分だけ遅らせる（譜面の流れは動かさない）
    pub song_offset_ms: f64,
    /// 叩いたときに譜面の音を鳴らすか（モジュールの音を使うなら切る）
    pub drum_sounds: bool,
    /// `drum_sounds` が OFF でも、叩いたら譜面の音を鳴らす特殊な音の種類（設定「特殊な音を叩いたときの音」）
    chart_kinds: KindSet,
    /// 譜面の音で鳴らす音符の前後で、音源のパッドの音を消す予定（つないでいる音源で用意ができたら）
    pad_mute: Option<PadMute>,
    /// 音源の機器の割り当て（ノート番号→割り当て先）と、音源から読んだこと、予定を立てたときの判定の音符の数
    /// （練習で音符が増えたら立て直す）
    pad_source: Option<(BTreeMap<u8, Target>, pad_mute::Units, usize)>,
    /// 今の打撃は、音源の音を消しているパッドで叩いた（アプリが音を鳴らす）
    hit_on_muted: bool,
    /// スネアの音符の音のうち、リムの音らしいものと、その種類（リムショットかクロススティック。
    /// 分けない設定ならリム）。その音のスネアの音符がリムの音符
    rim_strokes: HashMap<u16, Stroke>,
    /// ライドのベルの音の `#WAVzz` の番号（[`crate::ride_bell`]）
    ride_bells: BTreeSet<u16>,
    /// スネアの打ち分けの決まり
    snare_rule: SnareRule,
    /// 自動で鳴らす特殊な音（クラップなど）の音符。判定には入れず、見せ方を選べば薄く流す
    pub auto_sound_notes: Vec<dtx::DrumNote>,
    /// 自動で鳴らした特殊な音の種類（この譜面にあったもの。記録の設定に残す）
    auto_kinds: Vec<SoundKind>,
    /// 特殊な音の追加レーンに出す種類（自動で鳴らす種類は入れない）。どれかの種類を出すレーンを画面に足す
    pub extra_lanes: ExtraLanes,
    /// 譜面が決めた追加レーン（`#EXLANE1`・`#EXLANE2`。無ければ `None`）
    pub chart_extra_lanes: Option<ExtraLanes>,
    /// 曲を始める前に特殊な音の扱いを選び直すのに要るもの（特殊な音がある普通の演奏だけ）
    kind_source: Option<KindSource>,
    /// 画面の効果（演奏画面が取り出す）
    fx: Vec<Fx>,
    /// 練習の出来事（演奏画面が取り出す）
    practice_events: Vec<PracticeEvent>,
    /// 練習で、終わった段の挑戦の数と、クリアを見せ終えたと知らせたか
    seen_attempts: usize,
    finish_sent: bool,
    /// 小節線と拍線（時刻の順）
    pub lines: Vec<BeatLine>,
    /// メトロノームを鳴らす時刻（時刻の順）。ふつうは拍線と同じで、基礎練習はドリルの拍子とクリックの型に合わせる
    click_lines: Vec<BeatLine>,
    /// 曲の頭のテンポ
    pub bpm: f64,
    /// 曲中のテンポの変化のうち知らせるもの（譜面の時刻）
    pub tempo_guide: TempoGuide,
    /// 譜面の最後のチップの時刻（進み具合のバーに使う）
    pub last_chip_ms: f64,
    /// 曲の音（BGM）のファイルが無いか読めなくて、曲が鳴らない
    pub lost_bgm: Option<LostSound>,
    /// ジャケットの画像（`#PREIMAGE`。無ければ None）
    pub preimage: Option<PathBuf>,
    /// 譜面の動画（`#AVI`）を流し始める曲の時刻とファイル（時刻の順。ファイルが無いものは入れない）
    pub movies: Vec<(f64, PathBuf)>,
    pub last_input: Option<LastInput>,
    pub hh_pedal: Option<u8>,
    /// 叩けた音符のずれ（ミリ秒）
    hit_offsets: Vec<f64>,
    /// 譜面のファイルの中身のハッシュ（記録で譜面を見分ける）
    pub chart_hash: u64,
    /// 始めた時刻（UNIX 秒）
    pub started_at: i64,
    /// 遊んだ時間を残すときの種類（[`records::time_kind`]。曲か区間練習。基礎練習などはここを変える）
    pub time_kind: &'static str,
    notes_per_measure: Vec<usize>,
    /// 小節の頭の拍（曲頭から）。音符の拍の中の位置を出すのに使う
    measure_beats: Vec<f64>,
    /// 練習なら周の並びと集計（「曲を通して」は周回しないので None。[`Self::through`]）
    pub practice: Option<Practice>,
    /// 練習の「曲を通して」なら、その決めごと。普通の演奏と同じように頭から 1 回流し、時刻はすべて
    /// 選んだ速度にしたもの（演奏の時刻）で持つ。ゲージが尽きても中断せず、記録は練習として残す
    pub through: Option<PracticeOptions>,
    /// 「曲を通して」の速さ（0.8 なら 80%。ほかは 1）。演奏の時刻に掛けると曲の時刻になる
    speed: f64,
    /// 「曲を通して」で鳴らす、選んだ速度に伸ばした曲の音（BGM や効果音など、自動で叩く音符のほか）。等速なら使わない
    song_audio: Option<SongAudio>,
    /// 基礎練習なら、段と手順とクリックの消える小節
    pub drill: Option<DrillPlay>,
    /// 練習の区間の BGM（速度ごとに伸ばしたもの）。音が出ないときは None
    /// 区間の音（めぐるやり方は所ごと。重なる所は 1 つにまとめる）
    section_audio: Vec<SectionAudio>,
    /// 判定の線より上に見えている時間（ミリ秒）。練習の周をこれより前に並べる。画面の高さと落ちる速さから決める
    pub view_ahead_ms: f64,
    /// カウントのクリック（1 拍目、ほか）
    clicks: Option<(Sound, Sound)>,
    /// メトロノームを鳴らす（練習でなければ設定のメトロノーム、練習なら練習の決めごとのメトロノーム）。
    /// 一時停止の板から切り替える（[`Self::set_metronome`]）
    metronome: bool,
    /// 練習でなければ、メトロノームで次に出力へ渡す拍の線（`lines` の添字）
    click_next: usize,
    /// 音符ごとの結果（判定したものだけ埋まる）
    note_hits: Vec<Option<NoteHit>>,
    /// 音符ごとの、叩いたときの入力の補正とこの曲の補正の合計（ミリ秒）。演奏の途中で補正を変えても、
    /// 記録のずれに足し戻す値（補正のおすすめに使う）が叩いたときの値になるように覚えておく
    note_applied: Vec<f64>,
    strays: Vec<StrayHit>,
    sounds: HashMap<u16, Sound>,
    /// 譜面の音の鳴らし方（自動で鳴らす音、音ごとの音量と左右、空打ちの音）
    chart_sounds: ChartSounds,
    /// 自動で鳴らす音のうち、次に出力へ渡すもの（練習では使わない）
    auto_next: usize,
    /// MIDI のポートごとの入力の読み手と、ポートの名前（[`crate::midi::MidiIn::ports`] と同じ並び）
    inputs: Vec<(String, Normalizer)>,
    mappers: HashMap<usize, MidiTimestampMapper>,
    /// 叩いた音を鳴らさなかった打撃の時刻（FPS と遅延の表示へ。鳴らしたものは出力から返ってくる）
    silent_timings: Vec<HitTiming>,
    /// 音が出ないときの時計の起点（ホスト時刻）。この時刻が時間軸の `start_ms`
    fallback_origin_us: i64,
    start_ms: f64,
    /// 一時停止しているなら、止めた曲の時刻
    paused_ms: Option<f64>,
    /// 早送りか巻き戻しをした（上流の練習扱い。記録に残さず、STAGE FAILED にもしない）
    skipped: bool,
    /// 空打ちを MISS にする（練習では使わない）
    tight: bool,
    /// ゲージの決まり（演奏の画面が使う）
    pub gauge: GaugeRule,
    hit_sounds: HitSoundRule,
    /// リプレイなら、組み立て直した打撃（叩いても判定しない。記録にも残さない）
    replay: Option<Feed>,
    /// リプレイで飛んだ先まで一度に判定しているところ（画面の効果を捨てずに全部ためる）
    catching_up: bool,
    /// お手本の周の音符を、ここまで（曲の時刻）レーンを光らせた
    demo_seen_ms: f64,
    /// 待ちモードの時計（待ちモードでなければ None）
    wait: Option<WaitClock>,
    /// 間違えて始めた曲として、記録にも遊んだ時間にも残さない（[`Self::discard`]）
    discarded: bool,
    /// 判定を待っている音符（[`Judge::set_retake`]）ごとの、取った打撃の番号と叩き方・ハイハットの開き具合
    /// （決まったときの記録と、取り直されて空打ちになったときの記録に使う）
    held_takes: HashMap<usize, (u64, Option<Articulation>, Option<u8>)>,
    /// シンバルのチョーク（譜面の止める所）の判定。練習と基礎練習では空
    chokes: ChokeJudge,
    /// チョークごとの、止めるシンバルの音符（印の線と、印を出すレーンに使う）
    choke_from: Vec<Option<ChokeFrom>>,
    /// シンバルのチョークの扱い
    choke_mode: ChokeMode,
    /// つないだ機器のどれかが、シンバルを握ったことを送れる（[`MidiProfile::choke_by_aftertouch`]）
    grips: bool,
    /// 自動で止めるチョークのうち、次に出力へ渡すもの（[`Self::lay_auto`]）
    choke_next: usize,
    /// 自分で握ったチョークを拾う（普通の演奏で、拾う設定のときだけ）
    pick: Option<ChokePicker>,
    /// 叩くのをやめたかの見張り（普通の演奏。やめたら一時停止する）
    away: Away,
    /// 一時停止から続けて、止めた所まで数えているところ（普通の演奏）
    lead_in: Option<LeadIn>,
    /// ゲージが尽きても中断しない（STAGE FAILED のあとに選んだ、この 1 回だけ。設定は変えない）
    pub no_fail: bool,
}

impl Play {
    /// 譜面を読んで始める。`input_offset_ms` と `drum_sounds` は設定から
    /// MIDI のポートごとの割り当て（ポートの名前と割り当て。[`crate::midi::MidiIn::ports`] と同じ並び）
    pub fn set_inputs(&mut self, inputs: Vec<(String, MidiProfile)>) {
        // ポートの番号が変わるので、機器の時刻の合わせ方は覚え直す
        self.mappers.clear();
        self.grips = inputs.iter().any(|(_, p)| p.choke_by_aftertouch);
        self.inputs = inputs
            .into_iter()
            .map(|(name, p)| (name, Normalizer::new(p)))
            .collect();
        self.refresh_chokes();
    }

    /// `rules` は自動で叩くレーンや判定の幅
    pub fn load(
        path: &Path,
        input_offset_ms: f64,
        drum_sounds: bool,
        rules: &Rules,
    ) -> Result<Self> {
        Self::open(path, input_offset_ms, drum_sounds, rules, None)
    }

    /// 基礎練習を始める。譜面は型から作る（ファイルは読まない）。空打ちの MISS は使わず、クリックはいつも鳴らす
    pub fn load_drill(
        run: engine::drill::Run,
        input_offset_ms: f64,
        drum_sounds: bool,
        rules: &Rules,
    ) -> Result<Self> {
        let drill = run.drill;
        let path = crate::drill::chart_path(drill);
        let text = run.to_dtx(crate::drill::name(drill));
        let rules = Rules {
            tight: false,
            metronome: true,
            ..rules.clone()
        };
        let mut play = Self::build(
            &path,
            text.as_bytes(),
            input_offset_ms,
            drum_sounds,
            &rules,
            None,
            Some(run),
        )?;
        // 記録では、テンポとやり方が違ってもドリルごとに同じ譜面として扱う
        play.chart_hash = records::hash_bytes(drill.id.as_bytes());
        play.artist = crate::drill::category_name(drill.category).to_owned();
        play.time_kind = records::time_kind::DRILL;
        Ok(play)
    }

    /// 区間を練習する
    pub fn load_practice(
        path: &Path,
        input_offset_ms: f64,
        drum_sounds: bool,
        rules: &Rules,
        options: PracticeOptions,
    ) -> Result<Self> {
        Self::open(path, input_offset_ms, drum_sounds, rules, Some(options))
    }

    /// 記録したプレイ `rec` を再生する。`rules` は遊んだときの決まりにしたもの（[`crate::replay::RecordedRules`]）。
    /// 判定の時刻は記録のまま使うので、入力の補正もこの曲の補正も 0 にする
    pub fn load_replay(path: &Path, rules: &Rules, rec: &records::PlayTakes) -> Result<Self> {
        let mut play = Self::open(path, 0.0, true, rules, None)?;
        play.started_at = rec.entry.started_at;
        let fresh = play.judge.clone();
        let (takes, missing) = crate::replay::takes(play.judge.notes(), &rec.hits, &rec.strays);
        let r = crate::replay::rehearse(fresh.clone(), takes);
        let differ = crate::replay::differences(play.judge.notes(), &rec.hits, &r.judged);
        let (was, now) = (&rec.entry.tally, &r.tally);
        log::info!(
            "replay of {}: {} hits, {missing} notes not in the chart, {differ} judged differently \
             (PERFECT {} → {}, GREAT {} → {}, MISS {} → {})",
            rec.entry.session_id,
            r.takes.len(),
            was.perfect,
            now.perfect,
            was.great,
            now.great,
            was.miss,
            now.miss,
        );
        let sounds = r
            .takes
            .iter()
            .zip(&r.matched)
            .map(|(t, m)| match m {
                Some(i) => {
                    let note = play.judge.notes()[*i].clone();
                    Some(play.hit_wav(t.lane, &note, t.ms, t.articulation))
                }
                None => play
                    .stray_wav(t.lane, t.ms, t.articulation)
                    .map(|w| (w, t.lane)),
            })
            .collect();
        // 最後まで遊ばなかったプレイは、最後に判定した音符か空打ちの少しあとで終える
        let end_ms = if rec.entry.completed {
            play.end_ms
        } else {
            let index: HashMap<(dtx::NotePos, DrumLane), f64> = play
                .judge
                .notes()
                .iter()
                .map(|n| ((n.at, n.lane), n.ms))
                .collect();
            rec.hits
                .iter()
                .filter_map(|h| index.get(&(h.at, h.lane)).copied())
                .chain(rec.strays.iter().map(|s| s.at_ms))
                .fold(0.0, f64::max)
                + REPLAY_TAIL_MS
        };
        let strengths: Vec<(DrumLane, u8)> = r.takes.iter().map(|t| (t.lane, t.velocity)).collect();
        play.replay = Some(Feed {
            levels: crate::touch::replay_levels(&strengths),
            takes: r.takes,
            matched: r.matched,
            sounds,
            next_hit: 0,
            next_sound: 0,
            end_ms,
            fresh,
            judged: r.judged,
        });
        Ok(play)
    }

    /// リプレイなら、その打撃
    pub fn replay(&self) -> Option<&Feed> {
        self.replay.as_ref()
    }

    fn open(
        path: &Path,
        input_offset_ms: f64,
        drum_sounds: bool,
        rules: &Rules,
        practice: Option<PracticeOptions>,
    ) -> Result<Self> {
        let bytes = std::fs::read(path)
            .with_context(|| tf!("Cannot read {}", "{} を読み込めません", path.display()))?;
        Self::build(
            path,
            &bytes,
            input_offset_ms,
            drum_sounds,
            rules,
            practice,
            None,
        )
    }

    /// 譜面の中身 `bytes` から作る。`path` は記録と音のファイルを探すのに使う
    fn build(
        path: &Path,
        bytes: &[u8],
        input_offset_ms: f64,
        drum_sounds: bool,
        rules: &Rules,
        practice: Option<PracticeOptions>,
        drill: Option<engine::drill::Run>,
    ) -> Result<Self> {
        // 「曲を通して」は周回しない。譜面ぜんたいを選んだ速度にして、普通の演奏と同じように流す
        let through = practice.filter(|o| o.way == Way::Through);
        let practice = practice.filter(|o| o.way != Way::Through);
        let speed = through.map_or(1.0, |o| f64::from(o.speed.first_speed()) / 100.0);
        // 好きに叩いて記録に挑む、普通の演奏
        let plain = practice.is_none() && drill.is_none() && through.is_none();
        // パート練習は、選んだパートの外のレーンも自動で叩く
        let mut auto = rules.auto.clone();
        if let Some(o) = practice.filter(|o| o.way == Way::Part) {
            for l in o.part.auto_lanes() {
                if !auto.contains(&l) {
                    auto.push(l);
                }
            }
        }
        let auto = auto.as_slice();
        let chart = dtx::load(bytes);
        for w in &chart.warnings {
            log::warn!("{}:{}: {}", path.display(), w.line, w.message);
        }
        let song_tempo = TempoMap::build(&chart);
        let tempo = song_tempo.at_speed(speed);
        let notes = tempo.drum_notes(&chart);
        // 自分で握ったチョークを拾う（普通の演奏だけ）。譜面にもとからあるチョークは、使わない設定でも除く
        let pick = (rules.pick_chokes && plain).then(|| {
            let chart_chokes = tempo
                .chokes(&chart)
                .into_iter()
                .map(|c| (c.ms, c.lane))
                .collect();
            ChokePicker::new(tempo.clone(), notes.clone(), chart_chokes)
        });
        // 曲中のテンポの変化の知らせ（基礎練習は段ごとのテンポを別に出すので知らせない）
        let tempo_guide = match (notes.first(), notes.last()) {
            (Some(first), Some(last)) if drill.is_none() => {
                TempoGuide::build(&tempo, first.ms, last.ms)
            }
            _ => TempoGuide::default(),
        };
        // ドラムのレーンに無い音（スプラッシュ・クラップなど）。自動にした種類の音符は判定から外し、
        // 自動で叩くレーンと同じく時刻どおりに鳴らす
        let all_kinds = chart.sound_kinds(&notes);
        // 音符の音ごとのパート（ドラムの音のバランス）。分ける前の全部の音符で決める
        let note_parts = crate::drum_mix::note_parts(&notes, &all_kinds);
        // 特殊な音の追加レーン（譜面が決めていて、それを使う設定ならそちら）。基礎練習には特殊な音が無い
        let chart_extra_lanes = chart.extra_lanes();
        let extra_lanes = if drill.is_some() {
            ExtraLanes::NONE
        } else {
            song_extra_lanes(
                rules.extra_lanes,
                chart_extra_lanes.filter(|_| rules.chart_extra_lanes),
                &rules.auto_kinds,
                rules.extra_lane_count,
            )
        };
        // 普通の演奏は、曲を始める前に特殊な音の扱いを選び直せるよう、分ける前の音符を取っておく
        let all_notes = (plain && !all_kinds.is_empty()).then(|| notes.clone());
        let rim_strokes = rim_strokes(
            &chart,
            &notes,
            path.parent().unwrap_or(Path::new(".")),
            rules.snare,
        );
        let ride_bells = if rules.ride_bell && drill.is_none() {
            crate::ride_bell::ride_bells(&chart, &notes, path.parent().unwrap_or(Path::new(".")))
        } else {
            BTreeSet::new()
        };
        let KindSplit {
            auto_notes: auto_kind_notes,
            notes,
            kinds,
            auto_kinds,
        } = KindSplit::new(notes, &all_kinds, &rules.auto_kinds);
        let notes_per_measure = count_per_measure(&notes, tempo.measure_count());
        let last_chip_ms = last_chip_ms(&chart, &tempo);
        let end_ms = match &drill {
            Some(run) => tempo.measure_start_ms(run.measure_count() as usize) + DRILL_TAIL_MS,
            None => last_chip_ms + SONG_TAIL_MS,
        };
        // BGM をずらす時間は曲の時刻の長さなので、速度に合わせて伸ばす
        let auto_mix = AutoMix {
            shift_ms: rules.auto_mix.shift_ms / speed,
            ..rules.auto_mix
        };
        let mut chart_sounds = ChartSounds::mixed(&chart, &tempo, auto_mix);
        chart_sounds.set_parts(&note_parts);
        let kind_source = all_notes.map(|notes| KindSource {
            notes,
            kinds: all_kinds,
            groups: rules.groups,
            auto_lanes: auto.to_vec(),
            base_auto: chart_sounds.auto.clone(),
            muting_lp: rules.hit_sounds.muting_lp,
        });
        // 自動で叩くレーンと自動にした特殊な音は、BGM と同じく時刻を決めて鳴らす（叩いた音の設定に関わらず）
        chart_sounds.add_auto_notes(
            notes
                .iter()
                .filter(|n| auto.contains(&n.lane))
                .chain(&auto_kind_notes)
                .map(|n| (n.ms, n.wav, n.lane)),
        );
        // 上流の Muting LP: 自動で鳴らすハイハットの音は、後の閉じたハイハットか左ペダルの音で止める
        if rules.hit_sounds.muting_lp {
            chart_sounds.mute_hats();
        }
        // シンバルのチョーク（使わない設定と基礎練習では読まない）。自動で叩くシンバルの音はそこで止める
        // （練習の区間の音も）。判定するのは普通の演奏だけ
        let choke_notes: Vec<ChokeNote> = if rules.choke == ChokeMode::Off || drill.is_some() {
            Vec::new()
        } else {
            tempo
                .chokes(&chart)
                .into_iter()
                .map(|c| ChokeNote {
                    ms: c.ms,
                    lane: c.lane,
                })
                .collect()
        };
        chart_sounds.choke(choke_notes.iter().map(|c| (c.ms, c.lane)));
        let chokes = ChokeJudge::new(if practice.is_none() {
            choke_notes
        } else {
            Vec::new()
        });
        // メトロノームは演奏中に切り替えられるよう、自動で鳴らす音にまとめず拍の線から鳴らす（`lay_auto`）。
        // 練習は区間の音を周の速度に伸ばしてまとめるので、周ごとに鳴らす（`lay_laps`）
        let lines = beat_lines(&tempo);
        // 叩き分けの寄せ方は曲全体の音符で決める（練習の区間によって判定が変わらないように）
        let groups = rules.groups.effective_for(&notes);
        let (mut judge, practice) = match practice {
            None => (Judge::with_groups(notes, rules.windows, groups), None),
            Some(options) => (
                Judge::with_groups(Vec::new(), rules.windows, groups),
                Some({
                    let mut p = Practice::new(options, &tempo, notes);
                    p.set_auto_lanes(auto);
                    p
                }),
            ),
        };
        judge.set_auto(auto);
        judge.set_kinds(kinds);
        judge.set_retake(rules.retake);
        judge.set_pedal_windows(rules.pedal_windows);
        let drill = drill.map(|run| DrillPlay::new(run, &tempo, judge.notes()));
        // 聞いてまねるのお手本は、作った音を自動で鳴らす音として時刻を決めて鳴らす（判定はしない）
        let demo = drill.as_ref().map_or_else(Vec::new, DrillPlay::demo_hits);
        chart_sounds.add_auto_notes(demo.iter().map(|&(ms, lane)| (ms, demo_wav(lane), lane)));
        let click_lines = match &drill {
            Some(d) => d
                .clicks()
                .into_iter()
                .map(|(ms, bar)| BeatLine { ms, bar })
                .collect(),
            None => lines.clone(),
        };
        let tight = rules.tight && practice.is_none() && through.is_none();
        let start_ms = practice
            .as_ref()
            .map_or(-LEAD_IN_MS, |p| p.first_audio_ms() - PRACTICE_LEAD_IN_MS);

        let audio = match AudioOut::open(start_ms) {
            Ok(a) => Some(a),
            Err(e) => {
                log::warn!("audio is off: {e:#}");
                None
            }
        };
        let sounds = match &audio {
            Some(a) => {
                let mut sounds = load_sounds(
                    &chart,
                    &chart_sounds,
                    path.parent().unwrap_or(Path::new(".")),
                    a.rate(),
                );
                for &(_, lane) in &demo {
                    sounds
                        .entry(demo_wav(lane))
                        .or_insert_with(|| drum_voice(a.rate(), lane));
                }
                sounds
            }
            None => HashMap::new(),
        };
        // 音そのものが出ないときや、曲の音を鳴らさない設定なら、知らせない
        let lost_bgm = if audio.is_some() && rules.auto_mix.bgm {
            lost_bgm(&chart, &sounds, path.parent().unwrap_or(Path::new(".")))
        } else {
            None
        };
        // パートの大きさをそろえる（基礎練習の音は作った音なのでそろえない）
        let part_gains = match &audio {
            Some(a) if rules.auto_mix.even_parts && drill.is_none() => {
                let (gains, measured) = crate::drum_mix::even_out(
                    &note_parts,
                    &sounds,
                    |w| chart_sounds.gain_pan(w).0,
                    a.rate(),
                );
                log::info!(
                    "drum parts evened out: {}",
                    measured
                        .iter()
                        .map(|m| format!(
                            "{:?} {:.1} LU → {:+.1} dB",
                            m.part,
                            m.loudness_db,
                            20.0 * gains[m.part.index()].log10()
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                gains
            }
            _ => crate::drum_mix::FLAT,
        };
        if rules.auto_mix.faders != crate::drum_mix::UNITY {
            log::info!("drum mix faders: {:?}", rules.auto_mix.faders);
        }
        let part_gains = crate::drum_mix::gains(&part_gains, &rules.auto_mix.faders);
        crate::audio::set_part_gains(&part_gains);
        let mut section_audio = Vec::new();
        // 練習でなければ、自動で鳴らす音（BGM・効果音など）は時刻が近づいたものから出力に渡す（`lay_auto`）。
        // 練習は区間の自動で鳴らす音を 1 本にまとめ、周の速度に伸ばして鳴らす（めぐるやり方は所ごとに）
        // 待ちモードは曲の時刻が止まるので、区間の音もメトロノームも鳴らさない（叩いた音だけ）
        let waits = practice
            .as_ref()
            .is_some_and(|p| p.options.way == Way::Wait);
        if let (Some(a), Some(p)) = (audio.as_ref(), practice.as_ref().filter(|_| !waits)) {
            let started = std::time::Instant::now();
            let first = p.speed();
            // 1 周目の音はすぐ作り、ほかの所の音は別のスレッドで作る（次の所へ移るときに、できるまで待つ）
            let first_ms = p.times().run_up_ms;
            // 区間の音は 1 本にまとめるので、パートの音量はまとめる前にかける
            let voices = crate::drum_mix::scaled(&chart_sounds.auto, &part_gains);
            for (from, to) in audio_ranges(&tempo, &p.audio_sections()) {
                let mix = mix_bgm(&voices, &sounds, a.rate(), from, to);
                let make = if (from..to).contains(&first_ms) {
                    SectionAudio::new
                } else {
                    SectionAudio::later
                };
                section_audio.push(make(mix, from, a.rate(), p.options.pitch, first));
            }
            log::info!(
                "section audio at {first}% ({} pieces): {:.0}ms",
                section_audio.len(),
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
        // 「曲を通して」は、曲の音を 1 本にまとめ、演奏しながら選んだ速度に伸ばして鳴らす。自動で叩く音符の音は
        // 叩いた音と同じ響きになるよう、伸ばさずに時刻どおり鳴らす（等速なら曲の音もそのまま。`lay_auto`）
        let song_audio = match (&audio, through) {
            (Some(a), Some(o)) if o.speed.first_speed() != 100 => {
                let started = std::time::Instant::now();
                let percent = o.speed.first_speed();
                let voices: Vec<AutoVoice> = chart_sounds
                    .auto
                    .iter()
                    .filter(|v| v.lane.is_none())
                    .map(|v| AutoVoice {
                        ms: v.ms * speed,
                        len_ms: v.len_ms.map(|l| l * speed),
                        ..v.clone()
                    })
                    .collect();
                let mix = mix_bgm(
                    &crate::drum_mix::scaled(&voices, &part_gains),
                    &sounds,
                    a.rate(),
                    start_ms * speed,
                    (end_ms + THROUGH_TAIL_MS) * speed,
                );
                let mut sa = SongAudio::new(mix, start_ms, a.rate(), percent, o.pitch);
                sa.wait_for(start_ms + THROUGH_READY_MS);
                log::info!(
                    "whole song at {percent}%: ready to start in {:.0}ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
                Some(sa)
            }
            _ => None,
        };
        // メトロノームの音は NX のスキンに無いので、数え始めと同じ作った音を使う
        let clicks = audio
            .as_ref()
            .map(|a| (click(a.rate(), true), click(a.rate(), false)));
        let metronome = match (&practice, &through) {
            (Some(p), _) => p.options.metronome && !waits,
            (None, Some(o)) => o.metronome,
            (None, None) => rules.metronome,
        };

        log::info!(
            "{}: {} notes, {:.1}s{}",
            path.display(),
            judge.notes().len(),
            end_ms / 1000.0,
            match (&practice, &through) {
                (Some(p), _) => format!(
                    ", practice measures {}-{} from {start_ms:.0}ms",
                    p.options.section.first, p.options.section.last
                ),
                (None, Some(o)) => format!(", the whole song at {}%", o.speed.first_speed()),
                (None, None) => String::new(),
            }
        );
        let note_count = judge.notes().len();
        let mut play = Self {
            path: path.to_owned(),
            title: chart.title().to_owned(),
            artist: chart.artist().to_owned(),
            level: chart.drum_level(),
            judge,
            audio,
            end_ms,
            input_offset_ms,
            song_offset_ms: 0.0,
            drum_sounds,
            chart_kinds: KindSet::EMPTY,
            pad_mute: None,
            pad_source: None,
            hit_on_muted: false,
            rim_strokes,
            ride_bells,
            snare_rule: rules.snare,
            auto_sound_notes: auto_kind_notes,
            auto_kinds,
            extra_lanes,
            chart_extra_lanes,
            kind_source,
            fx: Vec::new(),
            practice_events: Vec::new(),
            seen_attempts: 0,
            finish_sent: false,
            lines,
            click_lines,
            bpm: 60_000.0 / (tempo.beat_to_ms(1.0) - tempo.beat_to_ms(0.0)).max(1.0),
            tempo_guide,
            last_chip_ms,
            lost_bgm,
            preimage: preimage_path(&chart, path),
            movies: movie_cues(&chart, &song_tempo, path),
            last_input: None,
            hh_pedal: None,
            hit_offsets: Vec::new(),
            chart_hash: records::chart_hash(bytes),
            started_at: unix_now(),
            time_kind: if practice.is_some() || through.is_some() {
                records::time_kind::PRACTICE
            } else {
                records::time_kind::PLAY
            },
            notes_per_measure,
            measure_beats: (0..=tempo.measure_count())
                .map(|m| tempo.measure_start_beat(m))
                .collect(),
            practice,
            through,
            speed,
            song_audio,
            drill,
            section_audio,
            view_ahead_ms: 2000.0,
            clicks,
            metronome,
            click_next: 0,
            note_hits: vec![None; note_count],
            note_applied: vec![0.0; note_count],
            strays: Vec::new(),
            sounds,
            chart_sounds,
            auto_next: 0,
            inputs: Vec::new(),
            mappers: HashMap::new(),
            silent_timings: Vec::new(),
            fallback_origin_us: host_us(),
            start_ms,
            paused_ms: None,
            skipped: false,
            tight,
            gauge: rules.gauge,
            hit_sounds: rules.hit_sounds,
            replay: None,
            catching_up: false,
            demo_seen_ms: f64::NEG_INFINITY,
            wait: waits.then(WaitClock::default),
            discarded: false,
            held_takes: HashMap::new(),
            chokes,
            choke_from: Vec::new(),
            choke_mode: rules.choke,
            grips: false,
            choke_next: 0,
            pick,
            away: Away::default(),
            lead_in: None,
            no_fail: through.is_some(),
        };
        play.refresh_chokes();
        play.lay_laps(start_ms);
        play.lay_auto(start_ms);
        Ok(play)
    }

    /// 鳴らし始める（曲の時計を動かす）。読み込んでから画面を切り替えるときに呼ぶ
    pub fn begin(&mut self) {
        if let Some(a) = &self.audio
            && let Err(e) = a.start()
        {
            log::warn!("audio is off: {e:#}");
            self.audio = None;
            self.section_audio.clear();
            self.song_audio = None;
        }
        self.fallback_origin_us = host_us();
    }

    /// たまった画面の効果を取り出す
    pub fn take_fx(&mut self) -> Vec<Fx> {
        std::mem::take(&mut self.fx)
    }

    /// たまった練習の出来事を取り出す
    pub fn take_practice_events(&mut self) -> Vec<PracticeEvent> {
        std::mem::take(&mut self.practice_events)
    }

    /// 終わった段の挑戦とクリアを、練習の出来事にする
    fn note_practice(&mut self, now: f64) {
        let Some(p) = self.practice.as_ref() else {
            return;
        };
        for a in &p.done[self.seen_attempts.min(p.done.len())..] {
            let last = a.index + 1 == p.done.len();
            // めぐり終えたら、最後の所の出来に関わらずクリアの音（待ちモードも叩き終えたら）
            if last && (p.toured() || p.waited()) {
                self.practice_events.push(PracticeEvent::Cleared);
            } else if a.passed == Some(true) {
                self.practice_events.push(if p.cleared() && last {
                    PracticeEvent::Cleared
                } else {
                    PracticeEvent::StepUp
                });
            }
        }
        self.seen_attempts = p.done.len();
        // クリアとめぐり終えたのは見せてから、時間の区切りは「時間です」を見せてから結果へ
        let end = p
            .cleared_at_ms
            .or(p.toured_at_ms)
            .or(p.waited_at_ms)
            .map(|at| at + CLEAR_HOLD_MS)
            .or(p.timed_out_at_ms.map(|at| at + TIME_UP_HOLD_MS));
        if let Some(end) = end
            && !self.finish_sent
            && now >= end
        {
            self.finish_sent = true;
            self.practice_events
                .push(PracticeEvent::Finished { at_ms: now });
        }
    }

    fn push_fx(&mut self, fx: Fx) {
        if self.fx.len() >= MAX_FX && !self.catching_up {
            self.fx.drain(..MAX_FX / 2);
        }
        self.fx.push(fx);
    }

    /// 練習なら、終わった周の合否で速度を決め、`now_ms` から少し先までの周を並べる（判定の音符・BGM・クリック）
    fn lay_laps(&mut self, now_ms: f64) {
        let Some(p) = self.practice.as_mut() else {
            return;
        };
        for sa in &mut self.section_audio {
            sa.poll();
        }
        p.settle(now_ms);
        if p.check_rest(now_ms) {
            self.practice_events.push(PracticeEvent::Rest);
        }
        // 速度が変わったら、まだ始まっていない次の周を取り下げ、新しい速度の助走から並べ直す。
        // 新しい速度の音ができていなければ取り下げない（前の速度で回し、できてから変える）
        let ready = self
            .section_audio
            .iter()
            .all(|sa| sa.get(p.speed()).is_some());
        // 待ちモードは曲の時刻が出力の時計より遅れているので、出力へ渡す時刻にその分を足す
        let lag = self.wait.as_ref().map_or(0.0, |w| w.lag_ms);
        if ready {
            while let Some(w) = p.withdraw_stale(now_ms) {
                if !self.judge.truncate(w.notes_from) {
                    log::warn!("withdrawn lap had judged notes");
                }
                self.note_hits.truncate(w.notes_from);
                self.note_applied.truncate(w.notes_from);
                if let Some(a) = self.audio.as_mut() {
                    a.cancel_from(w.audio_from_ms + lag);
                }
            }
        }
        let ahead = self.view_ahead_ms + LAY_MARGIN_MS;
        while p.wants_lap(now_ms, ahead) {
            // 決めた速度の音がまだできていなければ、できるまで前の周の速度で回す
            let want = p.speed();
            // セットの始めは、選んだ速度の音ができるまで並べない（前の速度で始めると知らせと合わない）
            if p.resume_pending() && self.section_audio.iter().any(|sa| sa.get(want).is_none()) {
                break;
            }
            let speed = if self.section_audio.iter().any(|sa| sa.get(want).is_none()) {
                p.last_speed().unwrap_or(want)
            } else {
                want
            };
            let (lap, notes) = p.next_lap(speed, now_ms + ahead);
            log::info!(
                "lap {} at {speed}%{}: {:.0}-{:.0}ms",
                lap.index + 1,
                if lap.has_run_up() { " with run-up" } else { "" },
                lap.start_ms,
                lap.end_ms
            );
            // 自動で叩く閉じたハイハットと左ペダルは、その時刻に叩いて鳴っているハイハットの音を止める
            // （自動で叩く音は区間の音にまとめてあり、まとめるときに止めてある）
            if self.hit_sounds.muting_lp
                && let Some(a) = self.audio.as_mut()
            {
                for n in &notes {
                    if self.judge.is_auto(n.lane) && Hat::of_lane(n.lane).is_some_and(Hat::mutes) {
                        a.stop_at(HH_TAG, n.ms);
                    }
                }
            }
            let range = self.judge.extend(notes);
            self.note_hits.resize(self.judge.notes().len(), None);
            self.note_applied.resize(self.judge.notes().len(), 0.0);
            // 曲のブレイクで音を消す所（曲の時刻）
            let cuts = p.break_windows(&lap);
            let demo = p.take_demo();
            if let Some(a) = self.audio.as_mut() {
                // 周の音の範囲を含む区間の音（めぐるやり方は今の所の音）
                let piece = self.section_audio.iter().find(|sa| {
                    sa.from_ms <= lap.audio.from_ms + 1.0
                        && lap.audio.to_ms <= sa.from_ms + sa.song_len_ms + 1.0
                });
                if let Some(sa) = piece
                    && let Some(s) = sa.get(speed)
                {
                    for span in cut_span(lap.audio, &cuts, lap.speed) {
                        if let Some(at) = place(sa.from_ms, sa.song_len_ms, span, lap.speed) {
                            a.play_placed(s, &at, 1.0, Bus::Song);
                        }
                    }
                }
                if let Some((accent, plain)) = &self.clicks {
                    // 助走のカウントは、待ちモードでも鳴らす（助走のあいだは止まらないので、遅れは並べたときのまま）
                    for (i, &c) in lap.clicks.iter().enumerate() {
                        let click = if i == 0 { accent } else { plain };
                        a.play_at(click, c + lag, click_gain(i == 0), Bus::Click);
                    }
                    if self.metronome {
                        for &(c, bar) in &lap.beats {
                            let song = lap.song_ms(c);
                            if cuts.iter().any(|&(x, y)| song >= x && song < y) {
                                continue;
                            }
                            let click = if bar { accent } else { plain };
                            a.play_at_tagged(click, c, click_gain(bar), METRONOME_TAG, Bus::Click);
                        }
                    }
                }
                // お手本の周は、譜面の音を時刻どおりに鳴らす（叩いた音の設定に関わらず）
                for n in &demo {
                    let hat = Hat::of_lane(n.lane);
                    if self.hit_sounds.muting_lp && hat.is_some_and(Hat::mutes) {
                        a.stop_at(HH_TAG, n.ms);
                    }
                    if let Some(s) = self.sounds.get(&n.wav) {
                        let (gain, pan) = self.chart_sounds.gain_pan(n.wav);
                        let part = self.chart_sounds.part_of(n.wav, n.lane);
                        a.play_chip(s, n.ms, None, (gain, pan), (Bus::Song, hat_tag(hat), part));
                    }
                }
            }
            p.push_lap(lap, range);
        }
        for sa in &mut self.section_audio {
            for s in p.speeds_to_prepare() {
                sa.request(s);
            }
        }
        p.forget_before(now_ms - 2000.0);
    }

    /// 練習でなければ、自動で鳴らす音（BGM・効果音・ギターとベースなど）と、鳴らしているならメトロノームの拍のうち、
    /// `now_ms` から少し先までのものを出力に渡す。何千もある曲でも、出力へ渡す口があふれないように少しずつ渡す
    fn lay_auto(&mut self, now_ms: f64) {
        if self.practice.is_some() {
            return;
        }
        let Some(a) = self.audio.as_mut() else {
            return;
        };
        let until = now_ms + AUTO_AHEAD_MS;
        let stretched = self.song_audio.is_some();
        if let Some(sa) = self.song_audio.as_mut() {
            for (s, offset) in sa.due(now_ms, until) {
                a.play_piece(&s, sa.from_ms, offset, Bus::Song);
            }
        }
        while let Some(v) = self.chart_sounds.auto.get(self.auto_next) {
            if v.ms >= until {
                break;
            }
            self.auto_next += 1;
            // 上流の Muting LP: 閉じたハイハットと左ペダルは、その時刻に鳴っているハイハットの音
            // （叩いた音も）を止める。自動で鳴らすハイハットの音どうしは `mute_hats` で止めてある
            if self.hit_sounds.muting_lp && v.hat.is_some_and(Hat::mutes) {
                a.stop_at(HH_TAG, v.ms);
            }
            // 伸ばした曲の音に入れてある音は、ここでは鳴らさない
            if stretched && v.lane.is_none() {
                continue;
            }
            if let Some(s) = self.sounds.get(&v.wav) {
                let route = (Bus::Song, hat_tag(v.hat), v.part);
                a.play_chip(s, v.ms, v.len_ms, (v.gain, v.pan), route);
            }
        }
        // 自動で止めるチョーク: 叩いて鳴っているシンバルの音を、その時刻で止める（自動で叩く音は `ChartSounds::choke`
        // で止めてある）。叩き分けで同じに扱うシンバルのパッドで叩いた音も止める
        let groups = self.judge.groups();
        while let Some(c) = self.chokes.notes().get(self.choke_next) {
            if c.ms >= until {
                break;
            }
            if self.chokes.is_auto(self.choke_next) {
                a.stop_at(choke_tags(c.lane, &groups), c.ms);
            }
            self.choke_next += 1;
        }
        if !self.metronome {
            return;
        }
        let Some((accent, plain)) = &self.clicks else {
            return;
        };
        while let Some(l) = self.click_lines.get(self.click_next) {
            if l.ms >= until {
                break;
            }
            self.click_next += 1;
            // 基礎練習は、クリックの消える小節と終わったあとは鳴らさない
            if self.drill.as_ref().is_some_and(|d| !d.clicks_at(l.ms)) {
                continue;
            }
            let click = if l.bar { accent } else { plain };
            a.play_at_tagged(click, l.ms, click_gain(l.bar), METRONOME_TAG, Bus::Click);
        }
    }

    /// メトロノームを鳴らしているか
    pub fn metronome(&self) -> bool {
        self.metronome
    }

    /// メトロノームを鳴らす・止める（一時停止の板から。すぐ効く）。練習では練習の決めごとのメトロノームを変える
    /// （やり直しても続く）。止めたら鳴らす予定の拍を取りやめ、鳴らすならこれから鳴る拍を出力に渡す
    pub fn set_metronome(&mut self, on: bool) {
        if self.metronome == on {
            return;
        }
        self.metronome = on;
        if let Some(p) = self.practice.as_mut() {
            p.options.metronome = on;
        }
        if let Some(o) = self.through.as_mut() {
            o.metronome = on;
        }
        let now = self.now_ms();
        if !on {
            if let Some(a) = self.audio.as_mut() {
                a.stop(METRONOME_TAG);
            }
            return;
        }
        match &self.practice {
            None => {
                self.click_next = self.click_lines.partition_point(|l| l.ms < now);
                self.lay_auto(now);
            }
            Some(p) => {
                // 並べてある周の拍のうち、これから鳴るもの（周はこの先 `lay_laps` が並べるときに鳴らす）
                let (Some(a), Some((accent, plain))) = (self.audio.as_mut(), &self.clicks) else {
                    return;
                };
                for lap in &p.laps {
                    let cuts = p.break_windows(&lap.plan);
                    for &(c, bar) in lap.plan.beats.iter().filter(|b| b.0 >= now) {
                        let song = lap.plan.song_ms(c);
                        if cuts.iter().any(|&(x, y)| song >= x && song < y) {
                            continue;
                        }
                        let click = if bar { accent } else { plain };
                        a.play_at_tagged(click, c, click_gain(bar), METRONOME_TAG, Bus::Click);
                    }
                }
            }
        }
    }

    /// 練習の速度を手で `steps` 刻み動かす（次に並べる周から）
    pub fn nudge_speed(&mut self, steps: i64) {
        if let Some(p) = self.practice.as_mut() {
            p.nudge_speed(steps);
        }
    }

    /// 小節ごとの音符の数（曲全体）
    pub fn notes_per_measure(&self) -> &[usize] {
        &self.notes_per_measure
    }

    /// ホスト時刻 `host_us` の曲の時刻（一時停止しているあいだは止めた時刻）
    pub fn song_ms_at(&self, at_us: i64) -> f64 {
        if let Some(ms) = self.paused_ms {
            return ms;
        }
        match &self.wait {
            Some(WaitClock {
                held: Some((ms, _)),
                ..
            }) => *ms,
            Some(w) => self.clock_ms_at(at_us) - w.lag_ms,
            None => self.clock_ms_at(at_us),
        }
    }

    /// ホスト時刻 `at_us` の出力の時計（待ちモードで止めたぶんを引く前）
    fn clock_ms_at(&self, at_us: i64) -> f64 {
        self.audio
            .as_ref()
            .and_then(|a| a.song_ms_at(at_us))
            .unwrap_or_else(|| (at_us - self.fallback_origin_us) as f64 / 1000.0 + self.start_ms)
    }

    /// 待ちモードで止まっていた時間の合計（ミリ秒。止まっている今のぶんも入れる。待ちモードでなければ 0）
    fn held_ms(&self) -> f64 {
        self.wait.as_ref().map_or(0.0, |w| {
            w.lag_ms
                + w.held
                    .map_or(0.0, |(_, at)| (host_us() - at) as f64 / 1000.0)
        })
    }

    /// 待ちモードか
    pub fn waits(&self) -> bool {
        self.wait.is_some()
    }

    /// 待ちモードで待っている音符の、出しているレーンと追加レーン（追加レーンに出した音符なら Some）
    pub fn waiting_places(&self) -> Vec<(DrumLane, Option<usize>)> {
        let Some(w) = self.wait.as_ref().filter(|w| w.held.is_some()) else {
            return Vec::new();
        };
        let mut v: Vec<(DrumLane, Option<usize>)> = w
            .notes
            .iter()
            .filter(|&&i| !self.judge.is_done(i))
            .map(|&i| (self.judge.notes()[i].lane, self.note_extra(i)))
            .collect();
        v.dedup();
        v
    }

    /// 待ちモードで、まだ叩いていない音符が判定の線に来たら曲の時刻を止める（いっしょに叩く音符をまとめて待つ）
    fn hold_if_due(&mut self) {
        if self.wait.as_ref().is_none_or(|w| w.held.is_some()) {
            return;
        }
        let t = self.judge_ms(self.now_ms());
        let offset = self.input_offset_ms + self.song_offset_ms;
        let judge = &self.judge;
        let notes = judge.notes();
        let Some(w) = self.wait.as_mut() else {
            return;
        };
        let open = |i: usize| !judge.is_done(i) && !judge.is_auto(notes[i].lane);
        w.next = w.next.min(notes.len());
        while w.next < notes.len() && !open(w.next) {
            w.next += 1;
        }
        let Some(first) = notes.get(w.next) else {
            return;
        };
        if first.ms > t {
            return;
        }
        let at = first.ms;
        w.notes = (w.next..notes.len())
            .take_while(|&i| notes[i].ms - at < CHORD_MS)
            .filter(|&i| open(i))
            .collect();
        w.held = Some((at + offset, host_us()));
        w.quiet_since_us = host_us();
    }

    /// 待ちモードで、待っていた音符をすべて叩いたら曲の時刻を動かし直す
    fn release_if_done(&mut self) {
        let Some(w) = &self.wait else {
            return;
        };
        let Some((ms, since)) = w.held else {
            return;
        };
        if w.notes.iter().any(|&i| !self.judge.is_done(i)) {
            return;
        }
        let first = w.notes.first().copied();
        let now_us = host_us();
        let clock = self.clock_ms_at(now_us);
        if let Some(w) = self.wait.as_mut() {
            w.lag_ms = clock - ms;
            w.held = None;
            w.notes.clear();
        }
        if let (Some(p), Some(n)) = (self.practice.as_mut(), first) {
            p.add_held(n, (now_us - since) as f64 / 1000.0);
        }
    }

    /// 待ちモードで、止まって待っているあいだにレーン `lane` を叩いたら、合わないパッドか。
    /// 合わなければ、まだ叩いていない待っている音符（判定の音符の添字）
    fn wrong_pad(
        &self,
        lane: DrumLane,
        also: Option<DrumLane>,
        kinds: KindSet,
    ) -> Option<Vec<usize>> {
        let w = self.wait.as_ref().filter(|w| w.held.is_some())?;
        if kinds.is_empty() && self.judge.is_auto(lane) {
            return None;
        }
        let groups = self.judge.groups();
        let open: Vec<usize> = w
            .notes
            .iter()
            .copied()
            .filter(|&i| !self.judge.is_done(i))
            .collect();
        let fits = open.iter().any(|&i| {
            if !kinds.is_empty() {
                return self.judge.kind_of(i).is_some_and(|k| kinds.contains(k));
            }
            let note = self.judge.notes()[i].lane;
            groups.accepts(lane, note) || also.is_some_and(|a| groups.accepts(a, note))
        });
        (!fits && !open.is_empty()).then_some(open)
    }

    pub fn now_ms(&self) -> f64 {
        self.song_ms_at(host_us())
    }

    /// 判定の音符 `i` を隠すか（基礎練習の見ないで・聞いてまねる、曲の練習の音符を隠す）
    pub fn hides_note(&self, i: usize) -> bool {
        match (&self.drill, &self.practice) {
            (Some(d), _) => self
                .judge
                .notes()
                .get(i)
                .is_some_and(|n| d.hides(n.at.measure, n.lane)),
            (None, Some(p)) => p.hides(i),
            (None, None) => false,
        }
    }

    /// 画面の時刻 `from_ms` から `to_ms` までにある、隠した小節の帯（隠すやり方でなければ None）
    pub fn blindfold_view(&self, from_ms: f64, to_ms: f64) -> Option<BlindView> {
        match (&self.drill, &self.practice) {
            (Some(d), _) => d.blind_view(from_ms, to_ms),
            (None, Some(p)) => p.blind_view(from_ms, to_ms),
            (None, None) => None,
        }
    }

    /// 画面の時刻 `now_ms` の、譜面の中の時刻。練習は周の速さと並びをほどき、「曲を通して」は等速に戻す
    /// （ふつうはそのまま）
    pub fn chart_ms(&self, now_ms: f64) -> f64 {
        self.practice
            .as_ref()
            .map_or(now_ms * self.speed, |p| p.chart_ms(now_ms))
    }

    /// 曲の時刻 `song_ms` を判定の時刻にする（入力の補正とこの曲の補正を引く）
    fn judge_ms(&self, song_ms: f64) -> f64 {
        song_ms - self.input_offset_ms - self.song_offset_ms
    }

    /// 譜面を描く時刻。`visual_offset_ms` は表示の補正。
    /// この曲の補正は入力の補正（全体）と同じく判定だけをずらし、譜面の流れは動かさない
    /// （流れも動かすと、譜面を見て叩く人は叩く時刻も一緒に動き、記録のずれから出すおすすめが合わなくなる）
    pub fn view_ms(&self, visual_offset_ms: f64) -> f64 {
        self.now_ms() + visual_offset_ms
    }

    /// 曲が終わった（練習は自分でやめるまで終わらない）
    pub fn finished(&self) -> bool {
        if let Some(f) = &self.replay {
            return self.judge_ms(self.now_ms()) > f.end_ms;
        }
        self.practice.is_none() && self.now_ms() > self.end_ms
    }

    /// 一時停止する・つづける（上流 Pause）。止めているあいだは音も曲の時刻も止まり、叩いても数えない。
    /// 普通の演奏は、止めた所の少し前から流して数える（[`LeadIn`]）。止めたら true
    pub fn toggle_pause(&mut self) -> bool {
        match self.paused_ms.take() {
            Some(ms) => {
                let ms = self.count_in(ms);
                if let Some(a) = &self.audio {
                    a.set_paused(false);
                }
                // 音が出ないときの時計は、止めていたぶん起点を後ろへずらす（待ちモードは遅らせているぶんを足した時計）
                let lag = self.wait.as_ref().map_or(0.0, |w| w.lag_ms);
                self.fallback_origin_us = host_us() - ((ms + lag - self.start_ms) * 1000.0) as i64;
                if let Some(w) = self.wait.as_mut() {
                    w.quiet_since_us = host_us();
                }
                // 基礎練習は、続けたときから叩かない時間を数え直す
                let at = self.judge_ms(ms);
                if let Some(d) = self.drill.as_mut() {
                    d.resume_at(at);
                }
                false
            }
            None => {
                let ms = self.now_ms();
                if let Some(a) = &self.audio {
                    a.set_paused(true);
                }
                self.paused_ms = Some(ms);
                true
            }
        }
    }

    pub fn paused(&self) -> bool {
        self.paused_ms.is_some()
    }

    /// 普通の演奏を、曲の時刻 `paused` で止めた所から続ける：少し前へ戻して、止めた所まで数え始める。
    /// 流し始める曲の時刻を返す（数えないなら `paused` のまま）
    fn count_in(&mut self, paused: f64) -> f64 {
        // 数えている途中でまた止めたら、はじめに止めた所まで
        let stopped = self
            .lead_in
            .take()
            .map_or(paused, |l| l.until_ms.max(paused));
        if self.practice.is_some() || self.drill.is_some() || self.replay.is_some() {
            return paused;
        }
        // 止めるまでに見逃した分は忘れて、ここから見張り直す
        self.away.jumped();
        // 止めたときに判定がまだだった、すぐ前の音符からは叩ける
        let open = (0..self.judge.notes().len())
            .filter(|&i| !self.judge.is_done(i))
            .map(|i| &self.judge.notes()[i])
            .find(|n| !self.judge.is_auto(n.lane));
        let until = open.map_or(stopped, |n| stopped.min(n.ms - OPEN_NOTE_MS));
        let beats: Vec<f64> = self.lines.iter().map(|l| l.ms).collect();
        let Some(l) = LeadIn::new(&beats, until, self.start_ms) else {
            return paused;
        };
        let from = l.from_ms;
        self.move_clock(paused, from);
        // メトロノームが鳴っていれば、その音で数えられる
        if !self.metronome
            && let (Some(a), Some((accent, plain))) = (self.audio.as_mut(), &self.clicks)
        {
            for (i, &ms) in l.counts.iter().enumerate() {
                let click = if i == 0 { accent } else { plain };
                a.play_at_tagged(click, ms, click_gain(i == 0), METRONOME_TAG, Bus::Click);
            }
        }
        self.lead_in = Some(l);
        from
    }

    /// 一時停止から続けて、止めた所まで数えているところ
    pub fn lead_in(&self) -> Option<&LeadIn> {
        self.lead_in.as_ref()
    }

    /// 判定の時刻 `ms` は、止めた所まで数えているあいだか（音符の無い所を叩いても、空打ちに数えない）
    fn counting_in(&self, ms: f64) -> bool {
        self.lead_in
            .as_ref()
            .is_some_and(|l| ms < self.judge_ms(l.until_ms))
    }

    /// 叩くのをやめたので、一時停止したほうがよいか（普通の演奏）。`gauge` は今来ている音符を見逃したときの残り
    pub fn stopped_hitting(&mut self, gauge: GaugeLeft) -> bool {
        if self.practice.is_some() || self.drill.is_some() || self.replay.is_some() || self.paused()
        {
            return false;
        }
        let now = self.judge_ms(self.now_ms());
        self.away.check(now, gauge)
    }

    /// 判定の線を過ぎたか、すぐに着く、まだ叩いていない音符の数（自動で叩く音符は数えない）。
    /// 叩いていなければ、どれも MISS になる
    pub fn due_notes(&self) -> usize {
        let until = self.judge_ms(self.now_ms()) + DUE_MS;
        let notes = self.judge.notes();
        let end = notes.partition_point(|n| n.ms <= until);
        // 判定の幅より前の音符は、もう判定してある
        let from = notes.partition_point(|n| n.ms < until - DUE_MS - 1000.0);
        (from..end)
            .filter(|&i| !self.judge.is_done(i) && !self.judge.is_auto(notes[i].lane))
            .count()
    }

    /// 今までに判定した最後の音符の小節（ゲージが尽きた所。まだ何も判定していなければ None）
    pub fn failed_measure(&self) -> Option<u32> {
        let notes = self.judge.notes();
        (0..notes.len())
            .rev()
            .find(|&i| self.judge.is_done(i) && !self.judge.is_auto(notes[i].lane))
            .map(|i| notes[i].at.measure)
    }

    /// 早送りか巻き戻しをした
    pub fn skipped(&self) -> bool {
        self.skipped
    }

    /// まだ叩く音符が来ていない（最初の叩く音符の [`FIRST_NOTE_MARGIN_MS`] 前まで）。
    /// 間違えて始めた曲から LC 2 回で戻れるのはこのあいだだけ。リプレイと一時停止中は false
    pub fn before_first_note(&self) -> bool {
        if self.replay.is_some() || self.paused() {
            return false;
        }
        // 一時停止から続けて数えているあいだは、止めた所まで来ているものとする
        let until = self.lead_in.as_ref().map_or(f64::MIN, |l| l.until_ms);
        let now = self.judge_ms(self.now_ms().max(until));
        self.judge
            .notes()
            .iter()
            .find(|n| !self.judge.is_auto(n.lane))
            .is_some_and(|n| now < n.ms - FIRST_NOTE_MARGIN_MS)
    }

    /// 間違えて始めた曲として捨てる。記録にも遊んだ時間にも残さない
    pub fn discard(&mut self) {
        self.discarded = true;
    }

    /// 曲の時刻を `delta_ms` だけ先へ（マイナスなら前へ）飛ぶ（上流 SkipForward / SkipBackward）。
    /// 練習では使わない（None。「曲を通して」も、伸ばした音がまだ無い所へは飛べないので）。
    /// 飛んだプレイは上流と同じく練習扱いで、記録に残さない。飛んだ先の時刻を返す
    pub fn seek(&mut self, delta_ms: f64) -> Option<f64> {
        if self.practice.is_some() || self.drill.is_some() || self.through.is_some() {
            return None;
        }
        let now = self.now_ms();
        let to = (now + delta_ms).clamp(self.start_ms, self.end_ms.max(self.start_ms));
        self.skipped = true;
        if to == now {
            return Some(to);
        }
        self.judge.jump_to(self.judge_ms(to));
        self.chokes.jump_to(self.judge_ms(to));
        self.held_takes.clear();
        self.away.jumped();
        self.lead_in = None;
        self.move_clock(now, to);
        Some(to)
    }

    /// リプレイで、曲の時刻 `to` へ飛ぶ。判定を最初からやり直して `to` までの打撃を一度にかけ、
    /// 画面の効果をすべてためる（演奏の画面は作り直してから受け取る）。止めていれば止めたまま
    pub fn replay_jump(&mut self, to: f64) -> f64 {
        let Some(f) = self.replay.as_mut() else {
            return self.now_ms();
        };
        let to = to.clamp(self.start_ms, f.end_ms.max(self.start_ms));
        self.judge = f.fresh.clone();
        self.held_takes.clear();
        f.next_hit = 0;
        f.next_sound = f.takes.partition_point(|t| t.ms < to);
        self.note_hits = vec![None; self.judge.notes().len()];
        self.note_applied = vec![0.0; self.judge.notes().len()];
        self.strays.clear();
        self.hit_offsets.clear();
        self.fx.clear();
        self.catching_up = true;
        self.feed_replay(to);
        self.advance_to(self.judge_ms(to));
        self.catching_up = false;
        // 同じ所へ飛んでも、出力へ渡してある音は止めて渡し直す（次に渡す音を `to` に戻したので）
        let now = self.now_ms();
        self.move_clock(now, to);
        to
    }

    /// リプレイの今の判定の時刻（譜面の音符と同じ時刻）
    pub fn replay_ms(&self) -> f64 {
        self.judge_ms(self.now_ms())
    }

    /// 曲の時計を `now` から `to` へ動かし、飛んだ先で鳴らす音を出力に渡し直す
    fn move_clock(&mut self, now: f64, to: f64) {
        let d = to - now;
        if let Some(a) = self.audio.as_mut() {
            a.seek(d);
        }
        self.fallback_origin_us -= (d * 1000.0) as i64;
        if self.paused_ms.is_some() {
            self.paused_ms = Some(to);
        }
        // 飛んだ先でまだ鳴っているはずの自動の音（長い BGM など）は途中から鳴らし直し、その先は `lay_auto` に任せる
        self.auto_next = self.chart_sounds.auto.partition_point(|v| v.ms < to);
        self.click_next = self.click_lines.partition_point(|l| l.ms < to);
        self.choke_next = self.chokes.notes().partition_point(|c| c.ms < to);
        if let Some(sa) = self.song_audio.as_mut() {
            sa.jump_to(to);
        }
        let stretched = self.song_audio.is_some();
        if let Some(a) = self.audio.as_mut() {
            let rate = f64::from(a.rate());
            for v in &self.chart_sounds.auto[..self.auto_next] {
                if stretched && v.lane.is_none() {
                    continue;
                }
                let Some(s) = self.sounds.get(&v.wav) else {
                    continue;
                };
                let len =
                    (s.frames() as f64 / rate * 1000.0).min(v.len_ms.unwrap_or(f64::INFINITY));
                if v.ms + len > to {
                    let route = (Bus::Song, hat_tag(v.hat), v.part);
                    a.play_chip(s, v.ms, v.len_ms, (v.gain, v.pan), route);
                }
            }
        }
        self.lay_auto(to);
        self.lay_replay(to);
        log::info!("jumped from {now:.0}ms to {to:.0}ms");
    }

    /// 時間を進め、見逃しを判定する
    pub fn update(&mut self) {
        if self.paused() {
            return;
        }
        // 待ちモードは、見逃しを判定する前に止める（遅れたフレームでも見逃しにしない）
        self.hold_if_due();
        // 止まったまま叩かなければ一時停止する（ドラムだけで止められるように）
        if let Some(w) = self.wait.as_mut()
            && w.held.is_some()
            && host_us() - w.quiet_since_us > i64::from(WAIT_REST_S) * 1_000_000
        {
            w.quiet_since_us = host_us();
            self.practice_events.push(PracticeEvent::Rest);
        }
        let now = self.now_ms();
        if self.lead_in.as_ref().is_some_and(|l| now >= l.until_ms) {
            self.lead_in = None;
        }
        self.lay_laps(now);
        self.flash_demo(now);
        self.note_practice(now);
        self.lay_auto(now);
        self.lay_replay(now);
        self.feed_replay(now);
        // 見逃しは判定の時刻で決める（遅めに叩いても POOR の幅の中なら、見逃しより先に届いた打撃で取れるように）
        self.advance_to(self.judge_ms(now));
    }

    /// お手本の周の音符が時刻 `now` までに来たら、自動で叩いたのと同じくレーンを光らせる
    fn flash_demo(&mut self, now: f64) {
        let Some(p) = &self.practice else {
            return;
        };
        let from = self.demo_seen_ms;
        let hits: Vec<(DrumLane, bool, Option<usize>)> = p
            .demo
            .iter()
            .filter(|d| d.0 > from && d.0 <= now)
            .map(|&(_, lane, wav)| (lane, self.is_rim(lane, wav), self.extra_at(wav, lane)))
            .collect();
        self.demo_seen_ms = now;
        for (lane, rim, extra) in hits {
            self.push_fx(Fx::Hit {
                lane,
                velocity: AUTO_VELOCITY,
                rim,
                extra,
            });
        }
    }

    /// 判定の時刻 `ms` までに来た自動の音符を取り、判定の幅を過ぎた音符を見逃しにする
    fn advance_to(&mut self, ms: f64) {
        let events = self.judge.advance(ms);
        self.chokes.advance(ms);
        // 基礎練習で叩くのをやめたら、休み（一時停止の板を出す）
        if let Some(d) = self.drill.as_mut()
            && d.check_rest(ms)
        {
            self.practice_events.push(PracticeEvent::Rest);
        }
        // 自動で叩いた音符は、叩いたときと同じくレーンを光らせる（音は時刻を決めて鳴らしてある）
        for e in &events {
            let note = &self.judge.notes()[e.note];
            let lane = note.lane;
            if e.judgement == Judgement::Miss && !self.judge.is_auto(lane) {
                self.away.on_miss(note.ms);
            }
            if e.offset_ms.is_none() && self.judge.is_auto(lane) {
                if let Some(d) = self.drill.as_mut() {
                    d.on_hit(note.ms);
                }
                // 待ちモードは区間の音を鳴らさないので、自動で叩く音符の音はその場で鳴らす
                if self.wait.is_some()
                    && let (Some(a), Some(s)) = (self.audio.as_mut(), self.sounds.get(&note.wav))
                {
                    let (gain, pan) = self.chart_sounds.gain_pan(note.wav);
                    let part = self.chart_sounds.part_of(note.wav, lane);
                    a.play_hit(s, (gain, pan), (hat_tag(Hat::of_lane(lane)), part), None);
                }
                let rim = self.is_rim_note(note);
                let extra = self.note_extra(e.note);
                self.push_fx(Fx::Hit {
                    lane,
                    velocity: AUTO_VELOCITY,
                    rim,
                    extra,
                });
            }
        }
        // 判定を待っていた音符は、取った打撃の叩き方とともに残す
        let (held, rest): (Vec<JudgeEvent>, Vec<JudgeEvent>) = events
            .iter()
            .partition(|e| self.held_takes.contains_key(&e.note));
        for e in held {
            let (_, articulation, hh_pedal) = self.held_takes.remove(&e.note).unwrap_or_default();
            self.record(&[e], articulation, hh_pedal);
        }
        self.record(&rest, None, None);
        self.show(&events);
    }

    /// リプレイなら、曲の時刻 `now` までの打撃を判定にかける（組み立てたときと同じく、打撃ごとにその時刻まで見逃しを進める）
    fn feed_replay(&mut self, now: f64) {
        let until = self.judge_ms(now);
        loop {
            let Some(f) = self.replay.as_mut() else {
                return;
            };
            let Some(&t) = f.takes.get(f.next_hit) else {
                return;
            };
            if t.ms > until {
                return;
            }
            f.next_hit += 1;
            self.advance_to(t.ms);
            self.strike(t, None, false);
        }
    }

    /// リプレイなら、叩いた音のうち `now`（曲の時刻）から少し先までのものを、叩いた時刻どおりに出力へ渡す
    fn lay_replay(&mut self, now: f64) {
        let (Some(f), Some(a)) = (self.replay.as_mut(), self.audio.as_mut()) else {
            return;
        };
        let until = now + AUTO_AHEAD_MS;
        while let Some(t) = f.takes.get(f.next_sound) {
            let at = t.ms;
            if at >= until {
                break;
            }
            let sound = f.sounds[f.next_sound];
            let level = f.levels.get(f.next_sound).copied().flatten();
            f.next_sound += 1;
            // 譜面の音で鳴らす種類の音符は、叩いた音を鳴らさない設定でも鳴らしていた
            let chart_note = t
                .target
                .and_then(|i| self.judge.kind_of(i))
                .is_some_and(|k| self.chart_kinds.contains(k));
            if !self.drum_sounds && !chart_note {
                continue;
            }
            let Some((wav, sound_lane)) = sound else {
                continue;
            };
            let (muting, tag) = hit_sound_tags(self.hit_sounds.muting_lp, sound_lane, t.lane);
            if muting {
                a.stop_at(HH_TAG, at);
            }
            if let Some(s) = self.sounds.get(&wav) {
                let by_touch = level.is_some() && crate::touch::by_touch();
                let (gain, pan) = self.chart_sounds.hit_gain_pan(wav, by_touch);
                let gain = gain * level.unwrap_or(1.0);
                let part = self.chart_sounds.part_of(wav, sound_lane);
                a.play_chip(s, at, None, (gain, pan), (Bus::Hits, tag, part));
            }
        }
    }

    /// ポートから届いた MIDI（`msgs` は `raw.bytes` を読んだもの）
    pub fn on_midi(&mut self, raw: &RawMidi, msgs: &[MidiMessage]) {
        let Some((name, normalizer)) = self.inputs.get_mut(raw.port) else {
            return;
        };
        let mapper = self.mappers.entry(raw.port).or_default();
        let at_us = mapper.map(Some(raw.device_us), raw.arrival_us);
        let mut hits = Vec::new();
        let mut chokes = Vec::new();
        for &msg in msgs {
            match normalizer.feed(msg, at_us) {
                Some(InputEvent::Hit {
                    host_us,
                    lane,
                    kinds,
                    extra,
                    pad,
                    articulation,
                    velocity,
                    hh_pedal,
                    half_open,
                }) => {
                    self.last_input = Some(LastInput {
                        source: name.clone(),
                        pad: Some(pad),
                        articulation: Some(articulation),
                        lane,
                        kinds,
                        extra,
                        velocity,
                        hh_pedal,
                        half_open,
                    });
                    // 割り当ての無いパッドでも、叩いていることに変わりはない
                    if self.paused_ms.is_none() {
                        self.away.on_hit();
                    }
                    let target = pad_target(lane, kinds, extra);
                    let take = pad_kinds(&self.extra_lanes, kinds, extra);
                    if let Some(target) = target {
                        // 叩いた強さを、その機器のそのパッドのいつもの強さと比べる
                        let level = crate::touch::level(
                            crate::midi::base_name(name),
                            &format!("{pad:?}"),
                            velocity,
                        );
                        hits.push((
                            (target, take),
                            (velocity, level),
                            host_us,
                            articulation,
                            hh_pedal,
                            half_open,
                        ));
                    }
                }
                Some(InputEvent::HiHatPedal { value, .. }) => self.hh_pedal = Some(value),
                Some(InputEvent::Choke {
                    host_us,
                    pad,
                    lane,
                    kinds,
                    extra,
                }) => {
                    let target = pad_target(lane, kinds, extra);
                    let take = pad_kinds(&self.extra_lanes, kinds, extra);
                    chokes.push((pad, target.map(|t| (t, take)), host_us));
                }
                None => {}
            }
        }
        for (target, velocity, host_us, articulation, hh_pedal, half_open) in hits {
            let at = (host_us, raw.arrival_us);
            self.hit(
                target,
                velocity,
                at,
                Some(articulation),
                (hh_pedal, half_open),
            );
        }
        for (pad, target, host_us) in chokes {
            self.choke(pad, target, host_us);
        }
    }

    /// シンバルのパッド `pad` を時刻 `at_us`（ホスト時刻）に握った（チョーク）。そのシンバルで叩いて鳴っている音を
    /// 止め、譜面のチョークに合えば成功にする。`target` は叩いたときと同じパッドの割り当てと、取る特殊な音の種類
    /// （[`pad_kinds`]）
    fn choke(&mut self, pad: Pad, target: Option<(Target, KindSet)>, at_us: i64) {
        if self.paused() {
            return;
        }
        let lane = match target {
            Some((Target::Lane(lane), _)) => Some(lane),
            Some((_, kinds)) if !kinds.is_empty() => Some(self.kind_lane(kinds)),
            _ => None,
        };
        let tag = match lane.map(|l| hat_tag(Hat::of_lane(l)) | choke_tag(l)) {
            Some(tag) if tag != 0 => tag,
            _ => grip_tag(pad),
        };
        if tag != 0
            && let Some(a) = self.audio.as_mut()
        {
            a.stop_ringing(tag);
        }
        // リプレイでは握っても数えない（チョークはどれも自動で止める）
        if let Some(lane) = lane
            && self.replay.is_none()
        {
            let ms = self.judge_ms(self.song_ms_at(at_us));
            let groups = self.judge.groups();
            // 譜面のチョークに当たらなければ、拾うか見る（止めた所まで数えているあいだは、もう一度流れている所）
            if self.chokes.grip(ms, lane, &groups).is_none()
                && !self.counting_in(ms)
                && let Some(p) = self.pick.as_mut()
                && p.grip(lane, ms, &groups)
            {
                log::info!("チョークを拾いました: {lane:?} {ms:.0} ms");
            }
        }
    }

    /// シンバルのチョーク（判定と、自動で止めるか）
    pub fn chokes(&self) -> &ChokeJudge {
        &self.chokes
    }

    /// チョーク `i` で止めるシンバルの音符
    pub fn choke_from(&self, i: usize) -> Option<ChokeFrom> {
        self.choke_from.get(i).copied().flatten()
    }

    /// チョークごとに止めるシンバルの音符を探し、判定するか自動で止めるかを決め直す。自動かどうかが変わったら真。
    /// 自分で握る設定でも、握ったことを送れる機器が無いとき・自動で叩くレーン・止める音符が無いとき・リプレイは自動
    fn find_choke_sources(&mut self) -> bool {
        if self.chokes.is_empty() {
            return false;
        }
        let notes = self.judge.notes();
        let from: Vec<Option<ChokeFrom>> = self
            .chokes
            .notes()
            .iter()
            .map(|c| choke_source(notes, &self.auto_sound_notes, c))
            .collect();
        let grab = self.choke_mode == ChokeMode::Grab && self.grips && self.replay.is_none();
        let judge = &self.judge;
        let changed = self.chokes.set_auto(|i, _| match from[i] {
            Some(ChokeFrom { note: Some(k), .. }) if grab => judge.is_auto(notes[k].lane),
            _ => true,
        });
        self.choke_from = from;
        changed
    }

    /// [`Self::find_choke_sources`] をし、自動で止めるチョークが変わったら出力へ渡してある音を渡し直す
    /// （鳴らし始める前に呼ぶ）
    fn refresh_chokes(&mut self) {
        if !self.find_choke_sources() || self.practice.is_some() {
            return;
        }
        if let Some(a) = self.audio.as_mut() {
            a.cancel_from(self.start_ms);
        }
        self.auto_next = 0;
        self.click_next = 0;
        self.choke_next = 0;
        self.lay_auto(self.start_ms);
    }

    /// キーボードで叩いた（電子ドラムが無いときの確認用）
    /// 音を止める（STAGE FAILED）。時計はシステム時刻になるが、もう譜面は進めない
    pub fn silence(&mut self) {
        self.audio = None;
        self.section_audio.clear();
    }

    pub fn on_key(&mut self, lane: DrumLane, at_us: i64) {
        self.last_input = Some(LastInput {
            source: crate::inputs::keyboard().into(),
            pad: None,
            articulation: None,
            lane: Some(lane),
            kinds: KindSet::EMPTY,
            extra: None,
            velocity: 100,
            hh_pedal: None,
            half_open: false,
        });
        self.hit(
            (Target::Lane(lane), KindSet::EMPTY),
            (crate::touch::KEYBOARD_VELOCITY, None),
            (at_us, at_us),
            None,
            (None, false),
        );
    }

    /// 開発用: キーボードで、電子ドラムと同じく強さのある打を送る（`DTXMANIAST_KEY_VELOCITY=1`）。
    /// `strong`（Shift を押している）なら 112、ほかは 64
    pub fn on_dev_key(&mut self, lane: DrumLane, at_us: i64, strong: bool) {
        let velocity = if strong { 112 } else { 64 };
        self.last_input = Some(LastInput {
            source: crate::inputs::keyboard().into(),
            pad: None,
            articulation: Some(Articulation::Head),
            lane: Some(lane),
            kinds: KindSet::EMPTY,
            extra: None,
            velocity,
            hh_pedal: None,
            half_open: false,
        });
        let level = crate::touch::level(crate::inputs::keyboard(), &format!("{lane:?}"), velocity);
        self.hit(
            (Target::Lane(lane), KindSet::EMPTY),
            (velocity, level),
            (at_us, at_us),
            Some(Articulation::Head),
            (None, false),
        );
    }

    /// `velocity` は強さと、叩いた音にかける倍率（いつもの強さと比べたもの。強さが届かない入力なら None）。
    /// `at_us` は叩いた時刻と、アプリに届いた時刻（ホスト時刻）。`hh_pedal` は叩いた瞬間のハイハットの開き具合と、
    /// 半開きだったか（[`InputEvent::Hit`]）。`target` はパッドの割り当てと、特殊な音のパッドが取る種類（[`pad_kinds`]）
    fn hit(
        &mut self,
        (target, kinds): (Target, KindSet),
        (velocity, level): (u8, Option<f32>),
        (at_us, arrival_us): (i64, i64),
        articulation: Option<Articulation>,
        (hh_pedal, half_open): (Option<u8>, bool),
    ) {
        // 上流と同じく、止めているあいだは叩いても何もしない。リプレイでは叩いても数えない
        if self.paused() || self.replay.is_some() {
            return;
        }
        self.away.on_hit();
        let ms = self.judge_ms(self.song_ms_at(at_us));
        let kinds = match target {
            Target::Lane(_) => KindSet::EMPTY,
            // 取る種類が無い特殊な音のパッド（どの種類も、出していない追加レーンにある）は何もしない
            _ if kinds.is_empty() => return,
            _ => kinds,
        };
        let lane = match target {
            Target::Lane(lane) => lane,
            _ => self.kind_lane(kinds),
        };
        let counting_in = self.counting_in(ms);
        if let Some(p) = self.pick.as_mut().filter(|_| !counting_in) {
            p.hit(lane, ms);
        }
        let timing = HitTiming {
            hit_us: at_us,
            arrival_us,
            handled_us: host_us(),
            sound_us: None,
        };
        self.hit_on_muted = self.pad_mute.as_ref().is_some_and(|m| m.muted(target));
        self.strike(
            Take {
                ms,
                lane,
                kinds,
                velocity,
                articulation,
                hh_pedal,
                target: None,
            },
            Some((timing, level)),
            half_open,
        );
        self.hit_on_muted = false;
    }

    /// 判定の時刻 `t.ms` に叩いた。`live` は叩いた時刻と叩いた音にかける倍率（遊んでいるとき。[`Self::hit`]）。
    /// リプレイなら None で、音は先に出力へ渡してある。
    /// `half_open` はハイハットを半開きで叩いたこと（HH と HHO のどちらの音符も取れる）
    fn strike(&mut self, t: Take, live: Option<(HitTiming, Option<f32>)>, half_open: bool) {
        let Take {
            ms,
            lane,
            kinds,
            velocity,
            articulation,
            hh_pedal,
            ..
        } = t;
        if let Some(p) = self.practice.as_mut() {
            p.on_hit(ms);
        }
        if let Some(d) = self.drill.as_mut() {
            d.on_hit(ms);
        }
        if let Some(w) = self.wait.as_mut() {
            w.quiet_since_us = host_us();
        }
        let also = match lane {
            DrumLane::HH if half_open && kinds.is_empty() => Some(DrumLane::HHO),
            DrumLane::HHO if half_open && kinds.is_empty() => Some(DrumLane::HH),
            _ => None,
        };
        // 待ちモードで止まっているあいだは、合うパッドだけを判定にかける（違うパッドは迷った所に数える）
        let wrong = self.wrong_pad(lane, also, kinds);
        let hit = Hit { ms, lane, velocity };
        let struck = match &wrong {
            Some(notes) => {
                if let Some(p) = self.practice.as_mut() {
                    p.on_wrong(notes);
                }
                Default::default()
            }
            None if !kinds.is_empty() => self.judge.strike_kinds(hit, kinds),
            None => self.judge.strike(hit, also),
        };
        let rim = lane == DrumLane::SD
            && kinds.is_empty()
            && matches!(
                articulation,
                Some(Articulation::Rim | Articulation::CrossStick)
            );
        // 種類のパッド（スプラッシュなど）は、取った音符のレーンのパッドを光らせる。追加レーンに出した音符なら
        // 追加レーン、何も取れなければ組の種類を出す追加レーン（ひとつに決まるとき）
        let (fx_lane, extra) = match struck.took() {
            Some(i) if !kinds.is_empty() => (self.judge.notes()[i].lane, self.note_extra(i)),
            _ if !kinds.is_empty() => (lane, self.kinds_extra(kinds)),
            _ => (lane, None),
        };
        self.push_fx(Fx::Hit {
            lane: fx_lane,
            velocity,
            rim,
            extra,
        });
        self.note_held(&struck, articulation, hh_pedal);
        let events = struck.events.clone();
        // 自動で叩くレーンを叩いても空打ちには数えない。一時停止から続けて、止めた所まで数えているあいだも
        // （判定の済んだ音符がもう一度流れているので、一緒に叩いてよい）
        if struck.is_stray() && self.counting_in(ms) {
            self.judge.forget_stray();
        } else if struck.is_stray() && wrong.is_none() && !self.judge.is_auto(lane) {
            self.add_stray(StrayHit {
                at_ms: ms,
                lane,
                velocity,
                articulation,
                hh_pedal,
            });
            // 上流の Tight: MISS を出し、コンボを切り、ゲージを減らす（MISS の数には入れない）
            if self.tight {
                self.judge.break_combo();
                self.push_fx(Fx::StrayMiss { lane });
            }
        }
        self.record(&events, articulation, hh_pedal);
        self.release_if_done();
        let level = live.and_then(|(_, l)| l);
        let mut timing = live.map(|(t, _)| t);
        // 叩いた音を鳴らす: 譜面の音を鳴らす設定、譜面の音で鳴らす種類の音符を取った、音源の音を消しているパッドで叩いた
        if self.sounds_hit(struck.took()) && live.is_some() {
            // 取った音符の音を鳴らす。空打ちなら空打ちの音、無ければそのレーンの一番近い音符の音。
            // `sound_lane` は鳴らす音のレーン（上流が音を止めるかを決めるチップのチャンネル）
            let kind_pad = !kinds.is_empty();
            let (wav, sound_lane) = match struck.took() {
                Some(i) if kind_pad => {
                    let n = &self.judge.notes()[i];
                    (Some(n.wav), n.lane)
                }
                Some(i) => {
                    let (w, l) = self.hit_wav(lane, &self.judge.notes()[i], ms, articulation);
                    (Some(w), l)
                }
                None if kind_pad => match self.kind_wav(kinds, ms) {
                    Some((w, l)) => (Some(w), l),
                    None => (self.stray_wav(lane, ms, None), lane),
                },
                None => (self.stray_wav(lane, ms, articulation), lane),
            };
            // 上流の Muting LP: 閉じたハイハットか左ペダルで、鳴っているハイハットの音を止める
            let (muting, tag) = hit_sound_tags(self.hit_sounds.muting_lp, sound_lane, lane);
            if let Some(a) = self.audio.as_mut() {
                if muting {
                    a.stop_ringing(HH_TAG);
                }
                if let Some(w) = wav
                    && let Some(s) = self.sounds.get(&w)
                {
                    // 強さが届く入力なら、いつもの強さで譜面どおり、強く叩けば大きく（キーボードは譜面どおり）
                    let by_touch = level.is_some() && crate::touch::by_touch();
                    let (gain, pan) = self.chart_sounds.hit_gain_pan(w, by_touch);
                    let part = self.chart_sounds.part_of(w, sound_lane);
                    let gain = gain * level.unwrap_or(1.0);
                    a.play_hit(s, (gain, pan), (tag, part), timing.take());
                }
            }
        }
        if let Some(t) = timing
            && self.silent_timings.len() < 256
        {
            self.silent_timings.push(t);
        }
        self.show(&events);
        // スネアの音符を違う所で叩いたら知らせる（判定はそのまま）
        if let (Some(a), Some(i), true) = (articulation, struck.took(), kinds.is_empty()) {
            let note = &self.judge.notes()[i];
            if note.lane == DrumLane::SD
                && let Some(want) = self.note_stroke(note).wrong_for(a, self.snare_rule)
            {
                self.push_fx(Fx::WrongStroke { want });
            }
        }
    }

    /// 空打ちを残す（練習なら、その空打ちの周へ）
    fn add_stray(&mut self, stray: StrayHit) {
        match self.practice.as_mut() {
            Some(p) => p.on_stray(stray, self.judge.widest_poor()),
            None => self.strays.push(stray),
        }
    }

    /// 判定を待つ音符を覚え、取り直されて空打ちになった前の打撃を空打ちとして残す
    fn note_held(
        &mut self,
        struck: &engine::judge::Struck,
        articulation: Option<Articulation>,
        hh_pedal: Option<u8>,
    ) {
        for &(id, hit) in &struck.displaced {
            let (a, p) = self
                .held_takes
                .values()
                .find(|(i, _, _)| *i == id)
                .map_or((None, None), |&(_, a, p)| (a, p));
            self.held_takes.retain(|_, (i, _, _)| *i != id);
            self.add_stray(StrayHit {
                at_ms: hit.ms,
                lane: hit.lane,
                velocity: hit.velocity,
                articulation: a,
                hh_pedal: p,
            });
        }
        for e in &struck.events {
            self.held_takes.remove(&e.note);
        }
        for &i in &struck.held {
            self.held_takes
                .insert(i, (struck.id, articulation, hh_pedal));
        }
    }

    /// 叩いた時刻と音が鳴り始めた時刻（FPS と遅延の表示へ）。取り出したものは消える
    pub fn take_hit_timings(&mut self) -> Vec<HitTiming> {
        let mut out = std::mem::take(&mut self.silent_timings);
        if let Some(a) = self.audio.as_mut() {
            out.extend(a.take_timings());
        }
        out
    }

    /// スネアのリムの音符か（音がリムの音らしい）
    pub fn is_rim_note(&self, note: &dtx::DrumNote) -> bool {
        self.is_rim(note.lane, note.wav)
    }

    /// レーン `lane` の音 `wav` の音符が、スネアのリムの音符か
    pub fn is_rim(&self, lane: DrumLane, wav: u16) -> bool {
        self.stroke_of(lane, wav).is_rim()
    }

    /// スネアの音符をどこで叩くか（スネアでなければヘッド）
    pub fn note_stroke(&self, note: &dtx::DrumNote) -> Stroke {
        self.stroke_of(note.lane, note.wav)
    }

    /// レーン `lane` の音 `wav` の音符をどこで叩くか（スネアのリムの音符でなければヘッド）
    pub fn stroke_of(&self, lane: DrumLane, wav: u16) -> Stroke {
        match lane {
            DrumLane::SD => self.rim_strokes.get(&wav).copied().unwrap_or(Stroke::Head),
            _ => Stroke::Head,
        }
    }

    /// レーン `lane` の音 `wav` の音符が、ライドのベルの音符か
    pub fn is_ride_bell(&self, lane: DrumLane, wav: u16) -> bool {
        lane == DrumLane::RD && self.ride_bells.contains(&wav)
    }

    /// 譜面にライドのベルの音符がある
    pub fn has_ride_bells(&self) -> bool {
        !self.ride_bells.is_empty()
    }

    /// `drum_sounds` が OFF でも、叩いたら譜面の音を鳴らす特殊な音の種類を決める
    pub fn set_chart_kinds(&mut self, kinds: KindSet) {
        self.chart_kinds = kinds;
    }

    /// 譜面の音で鳴らす特殊な音の音符がある（音源のパッドを消す用意が要る）
    pub fn has_chart_kinds(&self) -> bool {
        !self.chart_kinds.is_empty()
            && (0..self.judge.notes().len()).any(|i| {
                self.judge
                    .kind_of(i)
                    .is_some_and(|k| self.chart_kinds.contains(k))
            })
    }

    /// 叩いて音符 `took`（取れなければ None）を取ったとき、アプリが音を鳴らすか。譜面の音を鳴らす設定か、
    /// 譜面の音で鳴らす種類の音符を取ったか、音源の音を消しているパッドで叩いたとき
    fn sounds_hit(&self, took: Option<usize>) -> bool {
        self.drum_sounds
            || self.hit_on_muted
            || took
                .and_then(|i| self.judge.kind_of(i))
                .is_some_and(|k| self.chart_kinds.contains(k))
    }

    /// 判定にかける音符（自動のレーンは除く）を、パッドの音を消す予定を立てる形で
    fn song_notes(&self) -> Vec<SongNote> {
        self.judge
            .notes()
            .iter()
            .enumerate()
            .filter(|(_, n)| !self.judge.is_auto(n.lane))
            .map(|(i, n)| {
                let kind = self.judge.kind_of(i);
                SongNote {
                    ms: n.ms,
                    lane: n.lane,
                    kind,
                    extra: kind.and_then(|k| self.extra_lanes.lane_of(k)),
                }
            })
            .collect()
    }

    /// 音源の機器の割り当て `targets`（ノート番号→割り当て先）のうち、譜面の音で鳴らす音符を叩くパッドのノート番号
    pub fn chart_pad_notes(&self, targets: &BTreeMap<u8, Target>) -> Vec<u8> {
        let notes = self.song_notes();
        let dedicated = pad_mute::dedicated(targets.values().copied(), &notes);
        targets
            .iter()
            .filter(|&(_, &t)| pad_mute::needs(t, &notes, dedicated, self.chart_kinds))
            .map(|(&n, _)| n)
            .collect()
    }

    /// 音源の用意ができた。パッドの音を消す予定を立てる
    pub fn set_pad_units(&mut self, targets: BTreeMap<u8, Target>, units: pad_mute::Units) {
        let m = self.build_pad_mute(&targets, &units);
        log::info!(
            "pads muted for chart sounds: {:?}, {} switches planned",
            m.units().iter().map(|u| u.label()).collect::<Vec<_>>(),
            m.planned()
        );
        self.pad_mute = (!m.is_empty()).then_some(m);
        self.pad_source = Some((targets, units, self.judge.notes().len()));
    }

    fn build_pad_mute(&self, targets: &BTreeMap<u8, Target>, units: &pad_mute::Units) -> PadMute {
        PadMute::new(
            units,
            targets,
            &self.song_notes(),
            self.chart_kinds,
            self.judge.windows().poor,
        )
    }

    /// 今の曲の時刻に合わせて、音源のパッドの音を消す・戻す切り替え。止めているときと曲が終わったら全部戻す
    pub fn pad_changes(&mut self) -> Vec<(drum_module::vseries::Unit, bool)> {
        // 練習は周ごとに音符を足すので、増えたら予定を立て直す
        let len = self.judge.notes().len();
        if let (Some(_), Some((targets, units, built))) = (&self.pad_mute, &self.pad_source)
            && *built != len
        {
            let fresh = self.build_pad_mute(targets, units);
            if let Some(m) = self.pad_mute.as_mut() {
                m.rebuild_from(fresh);
            }
            if let Some(src) = self.pad_source.as_mut() {
                src.2 = len;
            }
        }
        let now = (!self.paused() && !self.finished()).then(|| self.judge_ms(self.now_ms()));
        self.pad_mute
            .as_mut()
            .map_or_else(Vec::new, |m| m.changes(now))
    }

    /// 叩く特殊な音の音符がある（スプラッシュ・チャイナのほか、叩くにしたクラップなど）
    pub fn has_kinds(&self) -> bool {
        self.judge.has_kinds()
    }

    /// 音符 `i`（判定の音符の番号）を出す特殊な音の追加レーン（0 が 1 本目。元のレーンに出す音符は `None`）
    pub fn note_extra(&self, i: usize) -> Option<usize> {
        self.judge
            .kind_of(i)
            .and_then(|k| self.extra_lanes.lane_of(k))
    }

    /// 組 `kinds` の種類をみな同じ追加レーンに出すなら、そのレーン
    fn kinds_extra(&self, kinds: KindSet) -> Option<usize> {
        let mut lanes = kinds.iter().map(|k| self.extra_lanes.lane_of(k));
        let first = lanes.next()??;
        lanes.all(|l| l == Some(first)).then_some(first)
    }

    /// 音 `wav` をレーン `lane` に置いた音符を出す追加レーン（練習のお手本の音符など）
    pub fn extra_at(&self, wav: u16, lane: DrumLane) -> Option<usize> {
        self.judge
            .kind_at(wav, lane)
            .and_then(|k| self.extra_lanes.lane_of(k))
    }

    /// 特殊な音の扱いを選び直す（読み込みの画面で選んだとき）。`auto` の種類を自動で鳴らし、`extra` の種類を
    /// 追加レーンに出す。鳴らし始める前（[`Self::begin`] の前）に呼ぶ
    pub fn set_kind_places(&mut self, auto: &[SoundKind], extra: ExtraLanes) {
        self.set_auto_kinds(auto);
        self.extra_lanes = song_extra_lanes(extra, None, auto, dtx::EXTRA_LANES);
    }

    /// 特殊な音のうち `wanted` の種類を自動で鳴らし、ほかは叩くようにし直す（読み込みの画面で選んだとき）。
    /// 鳴らし始める前（[`Self::begin`] の前）に呼ぶ。普通の演奏で特殊な音がある曲だけ
    pub fn set_auto_kinds(&mut self, wanted: &[SoundKind]) {
        let Some(src) = &self.kind_source else {
            return;
        };
        let split = KindSplit::new(src.notes.clone(), &src.kinds, wanted);
        if split.auto_kinds == self.auto_kinds {
            return;
        }
        // 判定を作り直す（判定の幅などは今のまま。寄せ方は分けたあとの音符で決め直す）
        let groups = src.groups.effective_for(&split.notes);
        let mut judge = Judge::with_groups(split.notes, self.judge.windows(), groups);
        judge.set_auto(&src.auto_lanes);
        judge.set_kinds(split.kinds);
        judge.set_retake(self.judge.retakes());
        judge.set_pedal_windows(self.judge.pedal_windows());
        // 自動で鳴らす音も、自動で叩くレーンと特殊な音を足す前から作り直す
        self.chart_sounds.auto = src.base_auto.clone();
        self.chart_sounds.add_auto_notes(
            judge
                .notes()
                .iter()
                .filter(|n| src.auto_lanes.contains(&n.lane))
                .chain(&split.auto_notes)
                .map(|n| (n.ms, n.wav, n.lane)),
        );
        if src.muting_lp {
            self.chart_sounds.mute_hats();
        }
        self.chart_sounds
            .choke(self.chokes.notes().iter().map(|c| (c.ms, c.lane)));
        self.notes_per_measure = count_per_measure(judge.notes(), self.notes_per_measure.len());
        self.note_hits = vec![None; judge.notes().len()];
        self.note_applied = vec![0.0; judge.notes().len()];
        self.judge = judge;
        self.auto_sound_notes = split.auto_notes;
        self.auto_kinds = split.auto_kinds;
        self.find_choke_sources();
        // 出力へ渡してある音を渡し直す（まだ鳴らし始めていない）
        if let Some(a) = self.audio.as_mut() {
            a.cancel_from(self.start_ms);
        }
        self.auto_next = 0;
        self.click_next = 0;
        self.choke_next = 0;
        self.lay_auto(self.start_ms);
        log::info!(
            "special sounds played for you: {:?}",
            self.auto_kinds.iter().map(|k| k.key()).collect::<Vec<_>>()
        );
    }

    /// 譜面にスネアのリムの音符がある
    pub fn has_rim_notes(&self) -> bool {
        !self.rim_strokes.is_empty()
    }

    /// 音符の無い所でレーン `lane` を叩いたときの音。上流と同じく、空打ちの音（0xB1〜）を決めてあればそれ、
    /// 無ければそのレーンの一番近い音符（見えない音符 0x31〜 も含む）の音。
    /// 練習は周ごとに時刻を並べ直すので、並べた音符のうち一番近いものの音にする
    /// スネアは、叩いた所と同じ種類の音符（ヘッド・リムショット・クロススティック）の一番近いものの音を先にする
    fn stray_wav(
        &self,
        lane: DrumLane,
        ms: f64,
        articulation: Option<Articulation>,
    ) -> Option<u16> {
        if self.practice.is_none()
            && let Some(w) = self.chart_sounds.empty_hit(lane, ms)
        {
            return Some(w);
        }
        let want = match (lane, articulation) {
            (DrumLane::SD, Some(a)) if self.has_rim_notes() => Some(Stroke::of_hit(a)),
            _ => None,
        };
        want.and_then(|w| self.snare_wav(w, ms))
            .or_else(|| self.lane_wav(lane, ms))
    }

    /// スネアの音符のうち、種類が `stroke` で曲の時刻 `ms` に一番近いものの音。
    /// リムショットもクロススティックも、分けない設定のリムの音符でよい（無ければ、リムショットはヘッドの音）
    fn snare_wav(&self, stroke: Stroke, ms: f64) -> Option<u16> {
        let nearest = |want: &dyn Fn(Stroke) -> bool| {
            self.judge
                .notes()
                .iter()
                .filter(|n| n.lane == DrumLane::SD && want(self.note_stroke(n)))
                .min_by(|a, b| (a.ms - ms).abs().total_cmp(&(b.ms - ms).abs()))
                .map(|n| n.wav)
        };
        match stroke {
            Stroke::Head => nearest(&|s| s == Stroke::Head),
            Stroke::Rimshot => nearest(&|s| matches!(s, Stroke::Rimshot | Stroke::Rim))
                .or_else(|| nearest(&|s| s == Stroke::Head)),
            Stroke::CrossStick => nearest(&|s| matches!(s, Stroke::CrossStick | Stroke::Rim)),
            Stroke::Rim => nearest(&|s| s.is_rim()),
        }
    }

    /// 叩いて音符 `note` を取ったときの音。叩いたパッドのレーン `lane` と音符のレーンが違い（叩き分けを共通にした）、
    /// パッドの音を先にする設定なら、そのパッドのレーンの一番近い音符の音（上流 `tProcessDrumHit` の P>C）。
    /// 譜面に無いレーンは、上流と同じく開いたハイハットと左シンバルを閉じたハイハット、ライドを右シンバルとして探す。
    /// スネアは叩いた所に合わせる（リムの音符をヘッドで叩いたら、一番近いヘッドの音符の音。[`Stroke::sound_for`]）。
    /// 合う種類の音符が譜面に無ければ、その音符の音のまま。
    /// 返すのは音と、その音のレーン
    fn hit_wav(
        &self,
        lane: DrumLane,
        note: &dtx::DrumNote,
        ms: f64,
        articulation: Option<Articulation>,
    ) -> (u16, DrumLane) {
        use DrumLane::*;
        if note.lane == SD
            && let Some(a) = articulation
        {
            let stroke = self.note_stroke(note);
            let want = stroke.sound_for(a, self.snare_rule);
            if want != stroke {
                return (self.snare_wav(want, ms).unwrap_or(note.wav), SD);
            }
            return (note.wav, SD);
        }
        let own = (note.wav, note.lane);
        let family = match lane {
            HH | HHO | LC => 0,
            LT | FT => 1,
            CY | RD => 2,
            _ => return own,
        };
        if note.lane == lane || !self.hit_sounds.pad_first[family] {
            return own;
        }
        let has = |l: DrumLane| self.judge.notes().iter().any(|n| n.lane == l);
        let pad = match lane {
            HHO | LC if !has(lane) => HH,
            RD if !has(RD) => CY,
            l => l,
        };
        self.lane_wav(pad, ms).map_or(own, |w| (w, pad))
    }

    /// 音の種類 `kinds` の音符のうち、曲の時刻 `ms` に一番近いものの音とレーン（種類のパッドの空打ちの音）
    fn kind_wav(&self, kinds: KindSet, ms: f64) -> Option<(u16, DrumLane)> {
        let notes = self.judge.notes();
        (0..notes.len())
            .filter(|&i| self.judge.kind_of(i).is_some_and(|k| kinds.contains(k)))
            .map(|i| &notes[i])
            .min_by(|a, b| (a.ms - ms).abs().total_cmp(&(b.ms - ms).abs()))
            .map(|n| (n.wav, n.lane))
    }

    /// 種類のパッド（スプラッシュなど）を叩いたときのレーン。その種類の音符がいちばん多いレーン、
    /// 譜面に無ければその種類（いくつもなら最初の種類）をよく置くレーン（空打ちを数えるレーン）
    fn kind_lane(&self, kinds: KindSet) -> DrumLane {
        self.judge.kind_lane(kinds).unwrap_or_else(|| {
            kinds
                .iter()
                .next()
                .map_or(DrumLane::CY, crate::sound_kinds::usual_lane)
        })
    }

    /// レーン `lane` の音符（見えない音符 0x31〜 も含む）のうち、曲の時刻 `ms` に一番近いものの音。
    /// 練習は周ごとに時刻を並べ直すので、並べた音符のうち一番近いものの音にする
    fn lane_wav(&self, lane: DrumLane, ms: f64) -> Option<u16> {
        let nearest = self
            .judge
            .notes()
            .iter()
            .filter(|n| n.lane == lane)
            .min_by(|a, b| (a.ms - ms).abs().total_cmp(&(b.ms - ms).abs()))
            .map(|n| (n.ms, n.wav));
        if self.practice.is_some() {
            return nearest.map(|(_, w)| w);
        }
        match (nearest, self.chart_sounds.nearest_hidden(lane, ms)) {
            (Some(n), Some(h)) => Some(if (h.0 - ms).abs() < (n.0 - ms).abs() {
                h.1
            } else {
                n.1
            }),
            (n, h) => n.or(h).map(|(_, w)| w),
        }
    }

    /// 自動で叩くレーンがある（ベストの記録には入れない）
    pub fn has_auto(&self) -> bool {
        self.judge.has_auto()
    }

    /// 選曲から始めた普通の演奏（練習でも基礎練習でもない）
    pub fn plain(&self) -> bool {
        self.practice.is_none() && self.through.is_none() && self.drill.is_none()
    }

    /// 練習なら、同じ練習をもう一度始める（練習メニューで選んでおく）決めごと。「曲を通して」も
    pub fn practice_options(&self) -> Option<PracticeOptions> {
        self.practice
            .as_ref()
            .map(Practice::restart_options)
            .or(self.through)
    }

    /// 音符を 1 つでも自分で叩いた
    fn touched(&self) -> bool {
        self.note_hits
            .iter()
            .flatten()
            .any(|h| h.offset_ms.is_some())
    }

    /// 練習か基礎練習を今やめたら、結果に出すものが無い（練習は最後まで叩いた周が、基礎練習は叩いた音符が無い）
    pub fn nothing_to_show(&self) -> bool {
        match &self.practice {
            Some(p) => p.summaries(self.now_ms()).iter().all(|l| !l.completed),
            None => !self.touched(),
        }
    }

    /// 叩いていた時間（ミリ秒）。曲の時刻 `end_ms` でやめたとして、始めから数える。
    /// 一時停止のあいだは曲の時刻が止まるので入らない。練習で叩かずに休んだ周も入れない。
    /// 全部自動のときと、音符を 1 つも叩かなかったときは None（練習した時間に数えない）
    pub fn played_ms(&self, end_ms: f64) -> Option<i64> {
        if self.discarded {
            return None;
        }
        if self.all_auto() || !self.touched() {
            return None;
        }
        let ms = match &self.practice {
            None => end_ms.min(self.end_ms) - self.start_ms,
            Some(p) => {
                let rest: f64 = p
                    .laps
                    .iter()
                    .filter(|l| l.rest)
                    .map(|l| l.plan.end_ms - l.plan.start_ms)
                    .sum();
                // 待ちモードで止まっていた時間も叩いていた時間に入れる
                end_ms - self.start_ms - rest + self.held_ms()
            }
        };
        Some(ms.max(0.0).round() as i64)
    }

    /// 譜面の音符をすべて自動で叩く
    fn all_auto(&self) -> bool {
        self.judge.has_auto()
            && self
                .judge
                .notes()
                .iter()
                .all(|n| self.judge.is_auto(n.lane))
    }

    /// 今までの成績
    pub fn outcome(&self) -> Outcome {
        let (mean, sd) = mean_and_sd(&self.hit_offsets);
        // 練習で叩かずに休んだ周は、結果の数に入れない
        let (tally, notes) = match &self.practice {
            // 待ちモードは点を付けないので、判定の数も出さない（演奏の画面と同じく 0）
            Some(_) if self.wait.is_some() => (Tally::default(), self.judge.notes().len()),
            Some(p) => p.without_rest(self.judge.tally(), self.judge.notes().len()),
            None => (self.judge.tally().clone(), self.judge.notes().len()),
        };
        Outcome {
            path: self.path.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            level: self.level,
            notes,
            tally,
            offset_mean_ms: mean,
            offset_sd_ms: sd,
            offsets: self.hit_offsets.clone(),
            windows: self.judge.windows(),
            lag: None,
            cleared: self.finished(),
            notes_per_measure: self.notes_per_measure.clone(),
            results: self
                .note_hits
                .iter()
                .flatten()
                .map(|h| NoteResult {
                    measure: h.at.measure,
                    judgement: h.judgement,
                })
                .collect(),
            pads: pad_tallies(self.note_hits.iter().flatten()),
            weak: None,
            overcome: Vec::new(),
            tendencies: Vec::new(),
            started_at: self.started_at,
            strokes: self.stroke_tally(),
            chokes: self.chokes.tally(),
            picked_chokes: self
                .pick
                .as_ref()
                .filter(|p| !p.picked().is_empty() && !self.discarded)
                .map(|p| crate::choke_pick::PickedChokes {
                    list: p.picked().to_vec(),
                    written: None,
                }),
            session_id: None,
            today: None,
            practice: self.practice.as_ref().map(|p| PracticeOutcome {
                options: p.options,
                laps: p.summaries(self.now_ms()),
                attempts: p.attempts(),
                elapsed_ms: p.laps.first().map_or(0.0, |l| {
                    (self.now_ms() - l.plan.audio.at_ms).max(0.0) + self.held_ms()
                }),
                cleared: p.cleared(),
                timed_out: p.timed_out_at_ms.is_some(),
                toured: p.toured(),
                waited: p.waited(),
                strays: p.stray_hint(),
                offset: p.offset_mean(),
                picture: p.picture.clone(),
            }),
            through: self.through,
            drill: self.drill_outcome(),
        }
    }

    /// 基礎練習の今までの成績（基礎練習でなければ None）
    pub fn drill_outcome(&self) -> Option<DrillOutcome> {
        let d = self.drill.as_ref()?;
        let now = self.judge_ms(self.now_ms());
        let results: Vec<engine::drill::NoteOutcome> = self
            .note_hits
            .iter()
            .flatten()
            .map(|h| engine::drill::NoteOutcome {
                at: h.at,
                lane: h.lane,
                judgement: h.judgement,
                offset_ms: h.offset_ms,
                // キーボードは叩き方（アーティキュレーション）が無く、強さはいつも同じなので見ない
                velocity: h.velocity.filter(|_| h.articulation.is_some()),
            })
            .collect();
        // 限界チャレンジで終えた段は、最後まで叩いていない段として数える（出来は 3 つ落とした × に決まる）
        let now_measure = match d.stopped {
            Some((step, _)) => d.measure_at(now).min(d.run.step_range(step).start),
            None => d.measure_at(now),
        };
        let summary = engine::drill::summarize(&d.run, &results, now_measure);
        Some(DrillOutcome {
            run: d.run.clone(),
            summary,
            elapsed_ms: (now - d.measure_start_ms(0)).max(0.0),
            best_before: None,
        })
    }

    /// 判定の結果を音符ごとの記録に書く
    fn record(
        &mut self,
        events: &[JudgeEvent],
        articulation: Option<Articulation>,
        hh_pedal: Option<u8>,
    ) {
        let now = self.now_ms();
        let edge = now + self.view_ahead_ms + LAY_MARGIN_MS;
        if let Some(p) = self.practice.as_mut() {
            p.on_events(events, (now, edge));
        }
        for e in events {
            let note = &self.judge.notes()[e.note];
            // 自動で叩いた音符は、苦手やくせを出す記録に入れない
            if self.judge.is_auto(note.lane) {
                continue;
            }
            let beat_pos = self
                .measure_beats
                .get(note.at.measure as usize)
                .map(|start| (note.beat - start).rem_euclid(1.0));
            self.note_applied[e.note] = self.input_offset_ms + self.song_offset_ms;
            self.note_hits[e.note] = Some(NoteHit {
                at: note.at,
                lane: note.lane,
                judgement: e.judgement,
                offset_ms: e.offset_ms,
                velocity: e.velocity,
                articulation,
                hh_pedal,
                beat_pos,
            });
        }
        // 限界チャレンジは、同じ段で 3 つ落としたらそこで終える。見ないで・聞いてまねるは、隠した音符を
        // 続けてミスしたら、画面の上の端より先の小節から音符を出す
        let mut stop = false;
        let edge_ms = self.now_ms() + self.view_ahead_ms + LAY_MARGIN_MS;
        if let Some(d) = self.drill.as_mut() {
            for e in events {
                let note = &self.judge.notes()[e.note];
                if !self.judge.is_auto(note.lane)
                    && d.on_judged((note.at.measure, note.lane), e.judgement, note.ms, edge_ms)
                {
                    stop = true;
                }
            }
        }
        if stop {
            self.stop_drill();
        }
    }

    /// 限界チャレンジを終える。残りの音符は判定せず、クリックを止め、少し置いて結果へ
    fn stop_drill(&mut self) {
        let now = self.now_ms();
        self.end_ms = self.end_ms.min(now + DRILL_STOP_MS);
        self.judge.jump_to(f64::INFINITY);
        self.held_takes.clear();
        if let Some(a) = self.audio.as_mut() {
            a.stop(METRONOME_TAG);
        }
    }

    /// 記録に残す形にする。音符を 1 つも叩いていなければ None（始めてすぐやめた、試しに流したなど。
    /// 0 点の記録がランキングに並ばないように）。
    /// 音符をすべて自動で叩いたときと、早送りか巻き戻しをしたときも残さない（上流と同じ）
    pub fn session(&self) -> Option<Session> {
        // 待ちモードは点を付けない（どの音符もずれ 0 で取るので、苦手やくせの記録に入れない。叩いた時間は残す）
        if self.all_auto()
            || self.skipped
            || self.discarded
            || self.replay.is_some()
            || self.wait.is_some()
            || !self.touched()
        {
            return None;
        }
        // 「曲を通して」も練習の周と同じく、最後まで叩いたときだけ残す
        if self.through.is_some() && !self.finished() {
            return None;
        }
        let w = self.judge.windows();
        // 設定は JSON で残す（数は有限なので Display のままで JSON の数になる）
        let mut settings = format!(
            "{{\"input_offset_ms\":{},\"windows_ms\":[{},{},{},{}],\"drum_sounds\":{}",
            self.input_offset_ms, w.perfect, w.great, w.good, w.poor, self.drum_sounds
        );
        if self.song_offset_ms != 0.0 {
            settings += &format!(",\"song_offset_ms\":{}", self.song_offset_ms);
        }
        let pw = self.judge.pedal_windows();
        if pw != w {
            settings += &format!(
                ",\"pedal_windows_ms\":[{},{},{},{}]",
                pw.perfect, pw.great, pw.good, pw.poor
            );
        }
        if self.tight {
            settings += ",\"tight\":true";
        }
        if self.judge.retakes() {
            settings += ",\"retake\":true";
        }
        let groups = self.judge.groups();
        if groups != LaneGroups::default() {
            settings += &format!(",\"groups\":\"{groups:?}\"");
        }
        let g = self.gauge;
        if g != GaugeRule::default() {
            settings += &format!(
                ",\"gauge\":{{\"miss_factor\":{},\"risky\":{},\"hazard\":{}}}",
                g.miss_factor, g.risky, g.hazard
            );
        }
        let auto: Vec<String> = DrumLane::ALL
            .into_iter()
            .filter(|&l| self.judge.is_auto(l))
            .map(|l| format!("\"{}\"", l.name()))
            .collect();
        if !auto.is_empty() {
            settings += &format!(",\"auto\":[{}]", auto.join(","));
        }
        if !self.auto_kinds.is_empty() {
            let kinds: Vec<String> = self
                .auto_kinds
                .iter()
                .map(|k| format!("\"{}\"", k.key()))
                .collect();
            settings += &format!(",\"auto_kinds\":[{}]", kinds.join(","));
        }
        // 特殊な音の追加レーン（リプレイで同じ並びに出す。使っていなければ書かない）
        if !self.extra_lanes.is_empty() {
            let lanes: Vec<String> = (0..dtx::EXTRA_LANES)
                .map(|i| format!("\"{}\"", self.extra_lanes.value(i)))
                .collect();
            settings += &format!(",\"extra_lanes\":[{}]", lanes.join(","));
        }
        if let Some(o) = &self.through {
            settings += &format!(
                ",\"section\":[{},{}],\"speed\":{{\"plan\":\"fixed\",\"speed\":{}}},\"pitch\":\"{}\",\"metronome\":{},\"way\":\"{}\"",
                o.section.first,
                o.section.last,
                o.speed.first_speed(),
                o.pitch.name(),
                o.metronome,
                o.way.key()
            );
        }
        if let Some(p) = &self.practice {
            let o = p.options;
            let speed = match o.speed {
                SpeedPlan::Fixed(s) => format!("{{\"plan\":\"fixed\",\"speed\":{s}}}"),
                SpeedPlan::Ladder { start, target } => {
                    format!("{{\"plan\":\"ladder\",\"start\":{start},\"target\":{target}}}")
                }
            };
            settings += &format!(
                ",\"section\":[{},{}],\"style\":\"{}\",\"rule\":\"{}\",\"speed\":{},\"pitch\":\"{}\",\"metronome\":{},\"step_laps\":{},\"attempts\":{},\"cleared\":{}",
                o.section.first,
                o.section.last,
                o.style.name(),
                o.rule.name(),
                speed,
                o.pitch.name(),
                o.metronome,
                o.step_laps,
                p.attempts().len(),
                p.cleared()
            );
            match o.way {
                Way::Climb => {}
                Way::Part => {
                    settings += &format!(",\"way\":\"part\",\"part\":\"{}\"", o.part.key());
                }
                Way::Build => {
                    settings += &format!(",\"way\":\"build\",\"build\":\"{}\"", o.build.key());
                }
                w if w.tours() => {
                    let stops: Vec<String> = p
                        .stops()
                        .iter()
                        .map(|s| format!("[{},{}]", s.first, s.last))
                        .collect();
                    settings +=
                        &format!(",\"way\":\"{}\",\"stops\":[{}]", w.key(), stops.join(","));
                }
                w => settings += &format!(",\"way\":\"{}\"", w.key()),
            }
        }
        if let Some(d) = &self.drill {
            let run = &d.run;
            let bpms: Vec<String> = run.bpms.iter().map(u32::to_string).collect();
            settings += &format!(
                ",\"drill\":\"{}\",\"way\":\"{}\",\"lefty\":{},\"bpms\":[{}],\"target_bpm\":{}",
                run.drill.id,
                run.way.key(),
                run.lefty,
                bpms.join(","),
                run.target()
            );
            if let Some(best) = self.drill_outcome().and_then(|o| o.best_now()) {
                settings += &format!(",\"best_bpm\":{best}");
            }
        }
        // 叩いたときの補正の平均（記録のずれに足し戻す値。途中で補正を変えたときに、終わりの値で足し戻さないため）
        if let Some(applied) = self.applied_offset_ms() {
            settings += &format!(
                ",\"applied_offset_ms\":{}",
                (applied * 100.0).round() / 100.0
            );
        }
        settings.push('}');
        if self.drill.is_some() {
            let laps = self.drill_laps();
            if laps.is_empty() {
                return None;
            }
            return Some(Session {
                kind: SessionKind::Drill,
                started_at: self.started_at,
                settings,
                laps,
                clear: None,
                score: None,
            });
        }
        let laps = match &self.practice {
            None => {
                let hits: Vec<NoteHit> = self.note_hits.iter().flatten().cloned().collect();
                if hits.is_empty() && self.strays.is_empty() {
                    return None;
                }
                let o = self.outcome();
                vec![Lap {
                    speed: self.speed,
                    completed: o.cleared,
                    passed: None,
                    tally: o.tally,
                    offset_mean_ms: o.offset_mean_ms,
                    offset_sd_ms: o.offset_sd_ms,
                    hits,
                    strays: self.strays.clone(),
                }]
            }
            // 練習は最後まで叩いた周だけを残す（途中でやめた周の見逃しは苦手のせいではないので）
            Some(p) => p
                .laps
                .iter()
                .filter(|l| l.complete() && !l.notes.is_empty() && !l.rest)
                .map(|l| {
                    let s = l.summary();
                    Lap {
                        speed: s.speed,
                        completed: s.completed,
                        passed: s.passed,
                        tally: s.tally,
                        offset_mean_ms: s.offset_mean_ms,
                        offset_sd_ms: s.offset_sd_ms,
                        hits: self.note_hits[l.notes.clone()]
                            .iter()
                            .flatten()
                            .cloned()
                            .collect(),
                        strays: l.strays.clone(),
                    }
                })
                .collect(),
        };
        if laps.is_empty() {
            return None;
        }
        Some(Session {
            kind: if self.practice.is_some() || self.through.is_some() {
                SessionKind::Practice
            } else {
                SessionKind::Play
            },
            started_at: self.started_at,
            settings,
            laps,
            // 等速以上で区間全体を苦手なしで叩き終えたら、その区間をクリアとして残す（普通のプレイで克服したかを見る）
            clear: self.practice.as_ref().and_then(|p| {
                p.clear_speed().map(|speed| SectionClear {
                    first: p.options.section.first,
                    last: p.options.section.last,
                    speed: f64::from(speed) / 100.0,
                })
            }),
            // スコアは演奏の画面が数えている（History::save で入れる）
            score: None,
        })
    }

    /// 記録のずれに使う叩けた音符（練習は最後まで叩いた等速以上の周だけ。記録の `recent_lags` と同じ）を
    /// 叩いたときの、入力の補正とこの曲の補正の合計の平均。叩けた音符が無ければ None
    fn applied_offset_ms(&self) -> Option<f64> {
        let indices: Vec<usize> = match &self.practice {
            None => (0..self.note_hits.len()).collect(),
            Some(p) => p
                .laps
                .iter()
                .filter(|l| {
                    l.complete() && !l.notes.is_empty() && !l.rest && l.plan.speed >= 1.0 - 1e-6
                })
                .flat_map(|l| l.notes.clone())
                .collect(),
        };
        let (sum, n) = indices
            .into_iter()
            .filter(|&i| {
                self.note_hits
                    .get(i)
                    .and_then(Option::as_ref)
                    .is_some_and(|h| h.offset_ms.is_some())
            })
            .fold((0.0, 0usize), |(sum, n), i| {
                (
                    sum + self.note_applied.get(i).copied().unwrap_or(0.0),
                    n + 1,
                )
            });
        (n > 0).then(|| sum / n as f64)
    }

    /// 基礎練習の段ごとの周（音符を 1 つでも判定した段だけ）。速度は目標のテンポに対する段のテンポ
    fn drill_laps(&self) -> Vec<Lap> {
        let (Some(d), Some(o)) = (&self.drill, self.drill_outcome()) else {
            return Vec::new();
        };
        let target = f64::from(d.run.target().max(1));
        o.summary
            .steps
            .iter()
            .enumerate()
            .filter(|(_, s)| s.notes > 0)
            .map(|(i, s)| {
                let measures = d.step_measures(i);
                Lap {
                    speed: f64::from(s.bpm) / target,
                    completed: s.completed,
                    passed: s.grade().map(|g| g == engine::drill::Grade::Clean),
                    tally: s.tally.clone(),
                    offset_mean_ms: s.offset_mean_ms,
                    offset_sd_ms: s.offset_sd_ms,
                    hits: self
                        .note_hits
                        .iter()
                        .flatten()
                        .filter(|h| measures.contains(&h.at.measure))
                        .cloned()
                        .collect(),
                    strays: self
                        .strays
                        .iter()
                        .filter(|x| measures.contains(&d.measure_at(x.at_ms)))
                        .cloned()
                        .collect(),
                }
            })
            .collect()
    }

    /// スネアの打ち分けの数。譜面にリムの音符が無いか、電子ドラムでスネアを叩いていなければ `None`
    fn stroke_tally(&self) -> Option<StrokeTally> {
        if !self.has_rim_notes() {
            return None;
        }
        let mut t = StrokeTally::default();
        for (note, hit) in self.judge.notes().iter().zip(&self.note_hits) {
            let Some(h) = hit else { continue };
            if note.lane != DrumLane::SD || h.offset_ms.is_none() {
                continue;
            }
            if let Some(a) = h.articulation {
                t.add(self.note_stroke(note), a, note.at.measure, self.snare_rule);
            }
        }
        t.any().then_some(t)
    }

    fn show(&mut self, events: &[JudgeEvent]) {
        for e in events {
            if let Some(o) = e.offset_ms {
                self.hit_offsets.push(o);
            }
            let note = &self.judge.notes()[e.note];
            let fx = Fx::Judged {
                lane: note.lane,
                judgement: e.judgement,
                offset_ms: e.offset_ms,
                note_ms: note.ms,
                extra: self.note_extra(e.note),
            };
            self.push_fx(fx);
        }
    }
}

/// 小節線と拍線を並べる（上流 `CDTX` の「拍子_拍線の挿入」と同じく、曲の終わりの小節まで小節線を引き、
/// 小節の中は 1 拍ごとに拍線を引く。拍線のずらし（C1）と表示の切り替え（C2）はまだ読まない）
pub(crate) fn beat_lines(tempo: &TempoMap) -> Vec<BeatLine> {
    let measures = tempo.measure_count();
    let mut out = Vec::new();
    for m in 0..=measures {
        let start = tempo.measure_start_beat(m);
        out.push(BeatLine {
            ms: tempo.beat_to_ms(start),
            bar: true,
        });
        if m == measures {
            break;
        }
        let len = tempo.measure_start_beat(m + 1) - start;
        let mut i = 1.0;
        while i < len - 1e-9 {
            out.push(BeatLine {
                ms: tempo.beat_to_ms(start + i),
                bar: false,
            });
            i += 1.0;
        }
    }
    out
}

/// 譜面の `#PREIMAGE` の画像のファイル（大文字小文字の違いは許す）
fn preimage_path(chart: &Chart, path: &Path) -> Option<PathBuf> {
    let name = chart.field("PREIMAGE")?.trim();
    if name.is_empty() {
        return None;
    }
    nx::find_file(path.parent()?, name).filter(|p| p.is_file())
}

/// 動画を流し始めるチップ（0x54 と 0x5A。上流 `EChannel.Movie`・`MovieFull`）の時刻と、`#AVIzz` のファイル。
/// ファイルが無いチップは飛ばす（前の動画が流れたまま）
fn movie_cues(chart: &Chart, tempo: &TempoMap, path: &Path) -> Vec<(f64, PathBuf)> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let mut found: HashMap<u16, Option<PathBuf>> = HashMap::new();
    let mut cues: Vec<(f64, PathBuf)> = chart
        .chips
        .iter()
        .filter(|c| matches!(c.channel, dtx::ch::MOVIE | dtx::ch::MOVIE_FULL))
        .filter_map(|c| {
            let file = found.entry(c.value).or_insert_with(|| {
                let name = chart.avi(c.value)?.trim();
                let file = nx::find_file(dir, name).filter(|p| !name.is_empty() && p.is_file());
                if file.is_none() {
                    log::warn!("{}: 動画 {name} がありません", path.display());
                }
                file
            });
            Some((tempo.chip_ms(c), file.clone()?))
        })
        .collect();
    cues.sort_by(|a, b| a.0.total_cmp(&b.0));
    cues
}

/// 今の UNIX 秒
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// スネアのリムの音符の音ごとの種類。名前でクロススティックと分からない音は、音を読んで胴鳴りの目安で分ける
/// （[`Stroke::of_rim`]）。読めない音は名前だけで決める
fn rim_strokes(
    chart: &Chart,
    notes: &[dtx::DrumNote],
    dir: &Path,
    rule: SnareRule,
) -> HashMap<u16, Stroke> {
    chart
        .rim_names(notes)
        .into_iter()
        .map(|(wav, name)| {
            let body = (rule.split && name != dtx::RimName::CrossStick)
                .then(|| rim_body_db(chart, wav, dir))
                .flatten();
            let stroke = Stroke::of_rim(name, body, rule);
            log::info!(
                "rim sound {}: {name:?}, body {body:?} dB -> {stroke:?}",
                chart.wav(wav).unwrap_or("?")
            );
            (wav, stroke)
        })
        .collect()
}

/// `#WAVzz` の音の胴鳴りの目安（[`engine::stroke::snare_body_db`]）
fn rim_body_db(chart: &Chart, wav: u16, dir: &Path) -> Option<f32> {
    const RATE: u32 = 44_100;
    let sound = load_sound(&sound_path(dir, chart.wav(wav)?), RATE).ok()?;
    let mono: Vec<f32> = sound
        .samples()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[l, r]| (l + r) * 0.5)
        .collect();
    engine::stroke::snare_body_db(&mono, RATE)
}

/// お手本の音（作った音）の番号
fn demo_wav(lane: DrumLane) -> u16 {
    DEMO_WAV + u16::from(lane.channel())
}

/// 譜面が使う音（叩く音符、自動で鳴らす音、空打ちの音、見えない音符）をすべて読む。読めない音は飛ばす
pub(crate) fn load_sounds(
    chart: &Chart,
    chart_sounds: &ChartSounds,
    dir: &Path,
    rate: u32,
) -> HashMap<u16, Sound> {
    let used: BTreeSet<u16> = chart
        .chips
        .iter()
        .filter(|c| DrumLane::from_channel(c.channel).is_some())
        .map(|c| c.value)
        .chain(chart_sounds.wavs())
        .collect();
    let mut out = HashMap::new();
    for id in used {
        let Some(name) = chart.wav(id) else { continue };
        let path = sound_path(dir, name);
        match load_sound(&path, rate) {
            Ok(s) => {
                out.insert(id, s);
            }
            Err(e) => log::warn!("sound {}: {e:#}", path.display()),
        }
    }
    out
}

/// 譜面に書いてある音のファイルの場所（大文字・小文字の違いは見ない。無ければ書いてあるとおりの場所）
fn sound_path(dir: &Path, name: &str) -> PathBuf {
    nx::find_file(dir, name).unwrap_or_else(|| dir.join(name.replace('\\', "/")))
}

/// 鳴らせなかった音のファイル
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LostSound {
    /// 譜面に書いてある名前
    pub file: String,
    /// ファイルが無い（false なら、あるけれど読めない）
    pub missing: bool,
}

/// 曲の音（BGM）のうち、読めなかった最初のもの。`loaded` は読めた音
fn lost_bgm(chart: &Chart, loaded: &HashMap<u16, Sound>, dir: &Path) -> Option<LostSound> {
    const BGM: u8 = 0x01;
    let file = chart
        .chips
        .iter()
        .filter(|c| c.channel == BGM && !loaded.contains_key(&c.value))
        .find_map(|c| chart.wav(c.value))?;
    Some(LostSound {
        missing: !sound_path(dir, file).is_file(),
        file: file.to_owned(),
    })
}

/// 叩いたパッドの割り当て先（音源の音を消しているパッドかどうかを見分ける。[`MidiProfile::note_target`] と同じ）。
/// 特殊な音の種類と追加レーンの両方を割り当てたパッドは種類
///
/// [`MidiProfile::note_target`]: engine::input::MidiProfile::note_target
fn pad_target(lane: Option<DrumLane>, kinds: KindSet, extra: Option<u8>) -> Option<Target> {
    lane.map(Target::Lane)
        .or((!kinds.is_empty()).then_some(Target::Kinds(kinds)))
        .or(extra.map(Target::Extra))
}

/// 特殊な音のパッドが取る種類: 割り当てた種類と、追加レーンのパッドならそのレーンの種類（[`extra_pad_kinds`]）。
/// 1 枚のパッドに両方を割り当てたら両方を取る
fn pad_kinds(lanes: &ExtraLanes, kinds: KindSet, extra: Option<u8>) -> KindSet {
    match extra {
        Some(i) => kinds.union(extra_pad_kinds(lanes, i)),
        None => kinds,
    }
}

/// 追加レーン `i`（0 が 1 本目）のパッドが取る種類: この曲でそのレーンに出している種類。
/// この曲でそのレーンを出していなければ、どの追加レーンにも出していない特殊な音（元のレーンにあるもの）を取る
/// （追加レーンを出さない曲でも、そのパッドで特殊な音を叩ける）
fn extra_pad_kinds(lanes: &ExtraLanes, i: u8) -> KindSet {
    let i = usize::from(i);
    if lanes.used().get(i).copied().unwrap_or(false) {
        return lanes.kinds(i);
    }
    KindSet::ALL.minus(lanes.kinds(0)).minus(lanes.kinds(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_lane_pads_take_special_sounds_in_any_song() {
        use SoundKind::*;
        let set = |k: &[SoundKind]| k.iter().copied().collect::<KindSet>();
        // 追加レーンを出さない曲では、追加レーンのパッドは元のレーンにある特殊な音を取る（前は何も取らなかった）
        assert_eq!(extra_pad_kinds(&ExtraLanes::NONE, 0), KindSet::ALL);
        assert_eq!(extra_pad_kinds(&ExtraLanes::NONE, 1), KindSet::ALL);
        // 1 本目だけ出す曲: 1 本目のパッドはそのレーンの種類、2 本目のパッドはほかの特殊な音
        let mut lanes = ExtraLanes::NONE;
        lanes.set(Splash, Some(0));
        lanes.set(China, Some(0));
        assert_eq!(extra_pad_kinds(&lanes, 0), set(&[Splash, China]));
        assert_eq!(
            extra_pad_kinds(&lanes, 1),
            KindSet::ALL.minus(set(&[Splash, China]))
        );
        // カウベルと追加レーン 1 を 1 枚のパッドに: 割り当て先は種類（音源の音を消すパッドの見分けに使う）、
        // 取るのは両方
        assert_eq!(
            pad_target(None, KindSet::one(Cowbell), Some(0)),
            Some(Target::Kinds(KindSet::one(Cowbell)))
        );
        assert_eq!(
            pad_kinds(&lanes, KindSet::one(Cowbell), Some(0)),
            set(&[Splash, China, Cowbell])
        );
        assert_eq!(
            pad_target(None, KindSet::EMPTY, Some(1)),
            Some(Target::Extra(1))
        );
        assert_eq!(pad_kinds(&lanes, KindSet::EMPTY, None), KindSet::EMPTY);
        assert_eq!(
            pad_target(Some(DrumLane::CY), KindSet::EMPTY, None),
            Some(Target::Lane(DrumLane::CY))
        );
    }

    /// 待ちモードで待っている音符のレーン
    fn waiting_lanes(play: &Play) -> Vec<DrumLane> {
        play.waiting_places().into_iter().map(|(l, _)| l).collect()
    }

    #[test]
    fn a_lost_song_sound_is_reported_by_name() {
        let dir = std::env::temp_dir().join(format!("nxt-lost-bgm-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Sound")).unwrap();
        let chart = |bgm: &str| {
            dtx::load(
                format!("#BPM 120\n#WAV01: {bgm}\n#WAV02: hh.ogg\n#00001: 01\n#00011: 02\n")
                    .as_bytes(),
            )
        };
        let missing = lost_bgm(&chart("song.ogg"), &HashMap::new(), &dir);
        // あるけれど読めなかった（綴りの大文字・小文字と区切りは違ってもよい）
        std::fs::write(dir.join("Sound/Song.OGG"), b"not a sound").unwrap();
        let broken = lost_bgm(&chart("sound\\song.ogg"), &HashMap::new(), &dir);
        let loaded = HashMap::from([(1, Sound::from_samples(vec![0.0; 4]))]);
        let fine = lost_bgm(&chart("song.ogg"), &loaded, &dir);
        // 叩く音だけが無い、曲の音の無い譜面では何も言わない
        let no_bgm = lost_bgm(
            &dtx::load(b"#BPM 120\n#WAV02: hh.ogg\n#00011: 02\n"),
            &HashMap::new(),
            &dir,
        );
        std::fs::remove_dir_all(&dir).unwrap();
        let lost = |file: &str, missing| {
            Some(LostSound {
                file: file.to_owned(),
                missing,
            })
        };
        assert_eq!(missing, lost("song.ogg", true));
        assert_eq!(broken, lost("sound\\song.ogg", false));
        assert_eq!(fine, None);
        assert_eq!(no_bgm, None);
    }

    #[test]
    fn movie_cues_find_the_files() {
        let dir = std::env::temp_dir().join(format!("nxt-movies-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Movie.MP4"), b"").unwrap();
        let path = dir.join("chart.dtx");
        // BPM 120 で 1 小節 2 秒。2 小節目の頭と半ばで流し直し、無いファイルのチップは飛ばす
        let text = "#BPM 120\n#AVI01: movie.mp4\n#AVI02: missing.avi\n#00154: 0102\n#00254: 01\n#0025A: 0001\n";
        std::fs::write(&path, text).unwrap();
        let play = Play::load(&path, 0.0, false, &Rules::default()).unwrap();
        // 大文字小文字を区別しないファイルシステム（Windows・macOS）では、譜面に書いた綴りのまま見つかる
        let found = play
            .movies
            .iter()
            .all(|(_, p)| p.parent() == Some(&*dir) && p.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(found, "{:?}", play.movies);
        let times: Vec<f64> = play.movies.iter().map(|m| m.0).collect();
        assert_eq!(times, [2000.0, 4000.0, 5000.0]);
        assert!(
            play.movies
                .iter()
                .all(|(_, p)| p.file_name().unwrap().eq_ignore_ascii_case("movie.mp4"))
        );
    }

    /// 譜面 `text` を一時ファイルに書いて読む（音は鳴らさない）
    fn load_text(name: &str, text: &str, rules: &Rules) -> Play {
        let path = std::env::temp_dir().join(format!("nxt-{name}-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let play = Play::load(&path, 0.0, false, rules);
        std::fs::remove_file(&path).unwrap();
        play.unwrap()
    }

    #[test]
    fn chart_sounds_play_for_the_chosen_special_sounds_only() {
        // RD にライドとチャイナ（音の名前で分かる）。叩いた音を鳴らさない設定
        let text = "#BPM 120\n#WAV01 ride.ogg\n#WAV02 china.ogg\n#00119: 0102\n";
        let mut p = load_text("chart-kinds", text, &Rules::default());
        let china = (0..p.judge.notes().len())
            .find(|&i| p.judge.kind_of(i) == Some(SoundKind::China))
            .unwrap();
        let ride = 1 - china;
        assert!(!p.sounds_hit(Some(china)));
        assert!(!p.has_chart_kinds());
        p.set_chart_kinds(KindSet::one(SoundKind::China));
        assert!(p.has_chart_kinds());
        assert!(p.sounds_hit(Some(china)));
        assert!(!p.sounds_hit(Some(ride)));
        assert!(!p.sounds_hit(None));
        // 音源の音を消しているパッドで叩いたら、ほかの音符も空打ちも鳴らす
        p.hit_on_muted = true;
        assert!(p.sounds_hit(Some(ride)) && p.sounds_hit(None));
        // ライドのパッドしか無ければ、そのパッドがチャイナのために消すパッド
        let rd = Target::Lane(DrumLane::RD);
        let map: BTreeMap<u8, Target> = [(51, rd), (49, Target::Lane(DrumLane::CY))].into();
        assert_eq!(p.chart_pad_notes(&map), vec![51]);
        // チャイナのパッドがあれば、そちらだけ
        let mut with_pad = map.clone();
        with_pad.insert(52, Target::kind(SoundKind::China));
        assert_eq!(p.chart_pad_notes(&with_pad), vec![52]);
        p.set_pad_units(
            with_pad,
            pad_mute::Units {
                by_note: vec![(52, vec![drum_module::vseries::Unit::Aux1Head])],
                ready: vec![drum_module::vseries::Unit::Aux1Head],
            },
        );
        // 止めているあいだは全部戻したまま（まだ消していないので送るものは無い）
        assert!(p.pad_mute.is_some());
    }

    #[test]
    fn a_play_can_be_backed_out_of_before_the_first_note() {
        // 最初の音符は 2 小節目の頭（BPM 120 で 2000ms）。読んだ直後は曲の前の空白の中
        let text = "#BPM 120\n#WAV01 sd.ogg\n#00212: 01\n";
        let mut p = load_text("back-out", text, &Rules::default());
        assert!(p.before_first_note());
        p.discard();
        assert!(p.session().is_none());
        assert_eq!(p.played_ms(f64::MAX), None);
        // 叩く音符が無い（全部自動）なら戻れない
        let auto = Rules {
            auto: vec![DrumLane::SD],
            ..Rules::default()
        };
        assert!(!load_text("back-out-auto", text, &auto).before_first_note());
    }

    /// 音符を 1 つも叩いていない演奏は、最後まで流しても途中でやめても記録に残さない
    #[test]
    fn a_play_without_hits_is_not_recorded() {
        let text = "#BPM 120\n#WAV01 sd.ogg\n#00112: 01010101\n";
        let mut p = load_text("no-hits", text, &Rules::default());
        let first = p.judge.notes()[0].ms;
        p.advance_to(f64::INFINITY);
        assert_eq!(p.judge.tally().miss, 4);
        assert!(p.session().is_none());
        // 1 つでも叩けば残す
        let mut p = load_text("one-hit", text, &Rules::default());
        let hit = Take {
            ms: first + 5.0,
            lane: DrumLane::SD,
            kinds: KindSet::EMPTY,
            velocity: 90,
            articulation: None,
            hh_pedal: None,
            target: None,
        };
        p.advance_to(hit.ms);
        p.strike(hit, None, false);
        p.advance_to(f64::INFINITY);
        assert_eq!((p.judge.tally().perfect, p.judge.tally().miss), (1, 3));
        assert!(p.session().is_some());
    }

    #[test]
    fn a_saved_play_replays_with_the_same_judgements() {
        // BPM 120 で 1 小節 2000ms。HH は 8 分、SD は 2・4 拍
        let text = "#BPM 120\n#WAV01 hh.ogg\n#WAV02 sd.ogg\n\
                    #00111: 0101010101010101\n#00112: 00020002\n\
                    #00211: 0101010101010101\n#00212: 00020002\n";
        let path = std::env::temp_dir().join(format!("nxt-replay-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let rules = Rules {
            tight: true,
            ..Rules::default()
        };
        let mut p = Play::load(&path, 0.0, false, &rules).unwrap();
        let notes = p.judge.notes().to_vec();
        let take = |ms: f64, lane: DrumLane| Take {
            ms,
            lane,
            kinds: KindSet::EMPTY,
            velocity: 90,
            articulation: None,
            hh_pedal: None,
            target: None,
        };
        // 遊んだつもりで叩く（5 つに 1 つは抜かし、早め・遅めを混ぜ、空打ちも入れる）
        let mut inputs: Vec<Take> = notes
            .iter()
            .enumerate()
            .filter(|(i, _)| i % 5 != 0)
            .map(|(i, n)| take(n.ms + [-20.0, 8.0, 45.0, -70.0][i % 4], n.lane))
            .collect();
        inputs.push(take(4100.0, DrumLane::FT));
        inputs.sort_by(|a, b| a.ms.total_cmp(&b.ms));
        for t in inputs {
            p.advance_to(t.ms);
            p.strike(t, None, false);
        }
        p.advance_to(f64::INFINITY);
        let tally = p.judge.tally().clone();
        assert!(tally.miss > 0 && tally.stray == 1 && tally.great > 0);
        let session = p.session().unwrap();
        let lap = &session.laps[0];
        let rec = records::PlayTakes {
            entry: records::PlayEntry {
                session_id: 1,
                started_at: 0,
                chart_hash: Some(p.chart_hash),
                tally: lap.tally.clone(),
                completed: true,
                score: None,
            },
            chart_path: path.to_string_lossy().into_owned(),
            settings: session.settings.clone(),
            hits: lap.hits.clone(),
            strays: lap.strays.clone(),
        };
        // 今の設定がどうでも、遊んだときの決まりで判定し直す
        let mut now_rules = Rules {
            auto: vec![DrumLane::HH],
            ..Rules::default()
        };
        crate::replay::RecordedRules::parse(&session.settings).apply(&mut now_rules);
        let mut r = Play::load_replay(&path, &now_rules, &rec).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(r.session().is_none());
        assert_eq!(r.replay().unwrap().takes.len(), notes.len() - 4 + 1);
        let end = r.replay_jump(f64::MAX);
        assert!(end > notes.last().unwrap().ms);
        assert_eq!(r.judge.tally(), &tally);
        let judged = r
            .take_fx()
            .iter()
            .filter(|f| matches!(f, Fx::Judged { .. }))
            .count();
        assert_eq!(judged, notes.len());
        // 戻ればまた最初から判定する
        r.replay_jump(0.0);
        assert_eq!(r.judge.tally().perfect + r.judge.tally().great, 0);
        // 叩いた音は、取った音符の音（空打ちは一番近い音符の音、FT には無い）
        let f = r.replay().unwrap();
        assert!(f.sounds.iter().filter(|s| s.is_some()).count() == notes.len() - 4);
    }

    #[test]
    fn special_sounds_are_hit_on_their_pad_or_played_for_you() {
        // BPM 120 で 1 小節 2000ms。CY にクラッシュとスプラッシュ（2 拍あと）、HT にクラップ（2 拍目と 4 拍目）
        let text = "#BPM 120\n#WAV01 crash.ogg\n#WAV02 Splash_55.ogg\n#WAV03 HandClap.ogg\n\
                    #00116: 01000200\n#00114: 00030003\n";
        let path = std::env::temp_dir().join(format!("nxt-kinds-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let rules = Rules {
            auto_kinds: vec![SoundKind::Clap],
            ..Rules::default()
        };
        let mut p = Play::load(&path, 0.0, false, &rules).unwrap();
        std::fs::remove_file(&path).unwrap();
        // クラップは判定に入れず、自動で鳴らす
        assert_eq!(p.judge.notes().len(), 2);
        assert_eq!(p.auto_sound_notes.len(), 2);
        assert!(p.chart_sounds.auto.iter().filter(|v| v.wav == 3).count() == 2);
        let take = |ms: f64, lane: DrumLane, kinds: KindSet| Take {
            ms,
            lane,
            kinds,
            velocity: 100,
            articulation: Some(Articulation::Head),
            hh_pedal: None,
            target: None,
        };
        let (crash, splash) = (p.judge.notes()[0].ms, p.judge.notes()[1].ms);
        assert_eq!(splash - crash, 1000.0);
        // スプラッシュのパッドはクラッシュの音符を取らない（空打ち）
        p.advance_to(crash);
        let splash_pad = KindSet::one(SoundKind::Splash);
        p.strike(take(crash, DrumLane::CY, splash_pad), None, false);
        assert_eq!(p.judge.tally().stray, 1);
        p.strike(take(crash, DrumLane::CY, KindSet::EMPTY), None, false);
        // スプラッシュの音符は、スプラッシュのパッドで取れる
        p.advance_to(splash);
        p.strike(take(splash, DrumLane::CY, splash_pad), None, false);
        p.advance_to(f64::INFINITY);
        let tally = p.judge.tally().clone();
        assert_eq!((tally.perfect, tally.miss), (2, 0));
        // 記録に自動にした種類を残し、リプレイでも同じ音符を判定する
        let session = p.session().unwrap();
        assert!(session.settings.contains("\"auto_kinds\":[\"clap\"]"));
        let recorded = crate::replay::RecordedRules::parse(&session.settings);
        assert_eq!(recorded.auto_kinds, vec![SoundKind::Clap]);
    }

    #[test]
    fn extra_lanes_come_from_the_chart_or_the_settings() {
        use SoundKind::*;
        // BPM 120 で 1 拍 500ms。CY にスプラッシュ、RD にカウベル、HT にクラップ。
        // 譜面はスプラッシュとクラップを追加レーン 1、カウベルを 2 に
        let text = "#BPM 120\n#EXLANE1 splash clap\n#EXLANE2 cowbell\n#WAV01 Splash.ogg\n\
                    #WAV02 Cowbell.ogg\n#WAV03 HandClap.ogg\n\
                    #00116: 01000000\n#00119: 00020000\n#00114: 00000300\n";
        let path = std::env::temp_dir().join(format!("nxt-extra-lanes-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let mut base = ExtraLanes::NONE;
        base.set(Cowbell, Some(0));
        let rules = Rules {
            auto_kinds: vec![Clap],
            extra_lanes: base,
            chart_extra_lanes: true,
            extra_lane_count: 2,
            ..Rules::default()
        };
        let mut p = Play::load(&path, 0.0, false, &rules).unwrap();
        let not_chart = Play::load(
            &path,
            0.0,
            false,
            &Rules {
                chart_extra_lanes: false,
                ..rules.clone()
            },
        )
        .unwrap();
        // 追加レーンを 1 本だけ使うなら、譜面が 2 本目に出す音は元のレーン。使わないなら譜面の追加レーンも使わない
        let one = Play::load(
            &path,
            0.0,
            false,
            &Rules {
                extra_lane_count: 1,
                ..rules.clone()
            },
        )
        .unwrap();
        let off = Play::load(
            &path,
            0.0,
            false,
            &Rules {
                extra_lane_count: 0,
                ..rules.clone()
            },
        )
        .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            [Splash, Cowbell].map(|k| one.extra_lanes.lane_of(k)),
            [Some(0), None]
        );
        assert!(off.extra_lanes.is_empty());
        // 譜面の追加レーンを使う（自動にしたクラップは追加レーンに出さない）
        assert_eq!(p.chart_extra_lanes.map(|c| c.lane_of(Clap)), Some(Some(0)));
        assert_eq!(
            [Splash, Cowbell, Clap].map(|k| p.extra_lanes.lane_of(k)),
            [Some(0), Some(1), None]
        );
        // 使わない設定なら、設定の追加レーン
        assert_eq!(not_chart.extra_lanes, base);
        // 音符はそれぞれの追加レーンに出し、追加レーン 1 のパッド（そのレーンの種類）でスプラッシュを取れる
        assert_eq!(p.judge.notes().len(), 2);
        assert_eq!([p.note_extra(0), p.note_extra(1)], [Some(0), Some(1)]);
        let splash = p.judge.notes()[0].ms;
        p.advance_to(splash);
        let lane1 = p.extra_lanes.kinds(0);
        p.strike(
            Take {
                ms: splash,
                lane: DrumLane::CY,
                kinds: lane1,
                velocity: 100,
                articulation: Some(Articulation::Head),
                hh_pedal: None,
                target: None,
            },
            None,
            false,
        );
        assert_eq!(p.judge.tally().perfect, 1);
        // 読み込みの画面で選び直すと、追加レーンも変わる
        let mut again = ExtraLanes::NONE;
        again.set(Splash, Some(1));
        p.set_kind_places(&[Clap], again);
        assert_eq!(p.extra_lanes.lane_of(Splash), Some(1));
        assert_eq!(p.extra_lanes.lane_of(Cowbell), None);
        // 記録に追加レーンを残し、リプレイで同じ並びにする
        let session = p.session().unwrap();
        assert!(
            session
                .settings
                .contains("\"extra_lanes\":[\"\",\"splash\"]")
        );
        let recorded = crate::replay::RecordedRules::parse(&session.settings);
        assert_eq!(recorded.extra_lanes, again);
        let mut replay_rules = rules.clone();
        recorded.apply(&mut replay_rules);
        assert_eq!(
            (replay_rules.extra_lanes, replay_rules.chart_extra_lanes),
            (again, false)
        );
    }

    #[test]
    fn one_extra_pad_hits_every_special_sound() {
        // BPM 120 で 1 拍 500ms。CY にクラッシュ・スプラッシュ、RD にカウベル、LC にチャイナ
        let text = "#BPM 120\n#WAV01 crash.ogg\n#WAV02 Splash_55.ogg\n#WAV03 Cowbell.ogg\n\
                    #WAV04 China.ogg\n\
                    #00116: 01020000\n#00119: 00000300\n#0011A: 00000004\n";
        let path =
            std::env::temp_dir().join(format!("nxt-kinds-one-pad-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let mut p = Play::load(&path, 0.0, false, &Rules::default()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(p.judge.notes().len(), 4);
        let ms: Vec<f64> = p.judge.notes().iter().map(|n| n.ms).collect();
        let take = |ms: f64| Take {
            ms,
            lane: DrumLane::CY,
            kinds: KindSet::ALL,
            velocity: 100,
            articulation: Some(Articulation::Head),
            hh_pedal: None,
            target: None,
        };
        // 特殊な音すべてのパッドは、クラッシュは取らず、スプラッシュ・カウベル・チャイナはどのレーンでも取る
        p.advance_to(ms[0]);
        p.strike(take(ms[0]), None, false);
        assert_eq!(p.judge.tally().stray, 1);
        for &at in &ms[1..] {
            p.advance_to(at);
            p.strike(take(at), None, false);
        }
        p.advance_to(f64::INFINITY);
        let tally = p.judge.tally().clone();
        assert_eq!((tally.perfect, tally.miss), (3, 1));
    }

    #[test]
    fn special_sounds_can_be_chosen_again_before_starting() {
        // BPM 120。CY にクラッシュとスプラッシュ、HT にクラップ 2 個、HH にタンバリン 1 個
        let text = "#BPM 120\n#WAV01 crash.ogg\n#WAV02 Splash_55.ogg\n#WAV03 HandClap.ogg\n\
                    #WAV04 Tambourine.ogg\n#WAV05 hh.ogg\n\
                    #00116: 01000200\n#00114: 00030003\n#00111: 05040505\n";
        let path = std::env::temp_dir().join(format!("nxt-kinds-again-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let rules = Rules {
            auto_kinds: vec![SoundKind::Clap],
            ..Rules::default()
        };
        let mut p = Play::load(&path, 0.0, false, &rules).unwrap();
        std::fs::remove_file(&path).unwrap();
        let wavs = |p: &Play, w: u16| p.chart_sounds.auto.iter().filter(|v| v.wav == w).count();
        assert_eq!(p.judge.notes().len(), 6);
        assert_eq!(p.auto_kinds, [SoundKind::Clap]);
        assert_eq!(wavs(&p, 3), 2);
        // 読み込みの画面でクラップを叩く、スプラッシュとタンバリンを自動にし直す
        p.set_auto_kinds(&[SoundKind::Splash, SoundKind::Tambourine, SoundKind::China]);
        assert_eq!(p.auto_kinds, [SoundKind::Splash, SoundKind::Tambourine]);
        let lanes: Vec<DrumLane> = p.judge.notes().iter().map(|n| n.lane).collect();
        assert_eq!(lanes.iter().filter(|&&l| l == DrumLane::HT).count(), 2);
        assert_eq!(p.judge.notes().len(), 6);
        assert_eq!(p.note_hits.len(), 6);
        assert_eq!((wavs(&p, 2), wavs(&p, 3), wavs(&p, 4)), (1, 0, 1));
        assert_eq!(p.auto_sound_notes.len(), 2);
        assert!(p.has_kinds());
        assert_eq!(p.judge.kind_at(3, DrumLane::HT), Some(SoundKind::Clap));
        assert_eq!(p.judge.kind_at(2, DrumLane::CY), None);
        assert_eq!(p.notes_per_measure().iter().sum::<usize>(), 6);
        // 自動で鳴らす音は時刻順のまま
        assert!(p.chart_sounds.auto.windows(2).all(|w| w[0].ms <= w[1].ms));
        // 元に戻すと最初と同じ
        p.set_auto_kinds(&[SoundKind::Clap]);
        assert_eq!(p.auto_kinds, [SoundKind::Clap]);
        assert_eq!((wavs(&p, 2), wavs(&p, 3), wavs(&p, 4)), (0, 2, 0));
        assert!(p.has_kinds());
        assert_eq!(p.judge.kind_at(3, DrumLane::HT), None);
    }

    #[test]
    fn an_early_extra_hit_is_taken_back_and_replays_the_same() {
        // BPM 120 で 1 小節 2000ms。HH は 8 分（250ms 間隔）
        let text = "#BPM 120\n#WAV01 hh.ogg\n#00111: 0101010101010101\n";
        let path = std::env::temp_dir().join(format!("nxt-retake-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let rules = Rules {
            retake: true,
            ..Rules::default()
        };
        let mut p = Play::load(&path, 0.0, false, &rules).unwrap();
        let notes = p.judge.notes().to_vec();
        let take = |ms: f64, velocity: u8| Take {
            ms,
            lane: DrumLane::HH,
            kinds: KindSet::EMPTY,
            velocity,
            articulation: Some(Articulation::Bow),
            hh_pedal: Some(127),
            target: None,
        };
        // 最初の音符の 100ms 前に、左ペダルを踏んだときの弱い HH。ほかはちょうどに叩く
        let mut inputs = vec![take(notes[0].ms - 100.0, 8)];
        inputs.extend(notes.iter().map(|n| take(n.ms, 100)));
        for t in inputs {
            p.advance_to(t.ms);
            p.strike(t, None, false);
        }
        p.advance_to(f64::INFINITY);
        let tally = p.judge.tally().clone();
        assert_eq!(tally.perfect as usize, notes.len());
        assert_eq!((tally.poor, tally.stray), (0, 1));
        let session = p.session().unwrap();
        assert!(session.settings.contains("\"retake\":true"));
        let lap = &session.laps[0];
        // 弱い HH は空打ちとして残る（叩き方と開き具合も）
        assert_eq!(lap.strays.len(), 1);
        assert_eq!(lap.strays[0].velocity, 8);
        assert_eq!(lap.strays[0].hh_pedal, Some(127));
        assert!(lap.hits.iter().all(|h| h.judgement == Judgement::Perfect));
        let rec = records::PlayTakes {
            entry: records::PlayEntry {
                session_id: 1,
                started_at: 0,
                chart_hash: Some(p.chart_hash),
                tally: lap.tally.clone(),
                completed: true,
                score: None,
            },
            chart_path: path.to_string_lossy().into_owned(),
            settings: session.settings.clone(),
            hits: lap.hits.clone(),
            strays: lap.strays.clone(),
        };
        let mut now_rules = Rules::default();
        let recorded = crate::replay::RecordedRules::parse(&session.settings);
        assert!(recorded.retake);
        recorded.apply(&mut now_rules);
        let mut r = Play::load_replay(&path, &now_rules, &rec).unwrap();
        std::fs::remove_file(&path).unwrap();
        r.replay_jump(f64::MAX);
        assert_eq!(r.judge.tally(), &tally);
    }

    #[test]
    fn pad_sound_first_plays_the_pad_lane() {
        // BPM 60 で 1 小節 4000ms。HH（wav 01）は 4000ms と 12000ms、LC（wav 02）は 7500ms
        let text = "#BPM 60\n#00111: 01\n#0011A: 0000000000000002\n#00311: 01\n";
        let common = LaneGroups {
            hh: engine::judge::HhGroup::Common,
            ..Default::default()
        };
        let chip_first = load_text(
            "chip-first",
            text,
            &Rules {
                groups: common,
                ..Default::default()
            },
        );
        let hh = chip_first.judge.notes()[0].clone();
        assert_eq!(hh.lane, DrumLane::HH);
        // 左シンバルで閉じたハイハットの音符を取っても、ふだん（C>P）は譜面の音（音のレーンも譜面の音符）
        assert_eq!(
            chip_first.hit_wav(DrumLane::LC, &hh, 4000.0, None),
            (1, DrumLane::HH)
        );
        let pad_first = load_text(
            "pad-first",
            text,
            &Rules {
                groups: common,
                hit_sounds: HitSoundRule {
                    pad_first: [true, false, false],
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        // P>C なら叩いた左シンバルのレーンの音
        assert_eq!(
            pad_first.hit_wav(DrumLane::LC, &hh, 4000.0, None),
            (2, DrumLane::LC)
        );
        // 譜面に開いたハイハットが無ければ、閉じたハイハットの音
        assert_eq!(
            pad_first.hit_wav(DrumLane::HHO, &hh, 4000.0, None),
            (1, DrumLane::HH)
        );
        // 同じレーンなら譜面の音のまま
        assert_eq!(pad_first.hit_wav(DrumLane::HH, &hh, 4000.0, None).0, 1);
    }

    #[test]
    fn closed_hats_and_the_left_pedal_stop_the_ringing_hats() {
        use DrumLane::*;
        // 閉じたハイハットと左ペダルの音は、鳴らす前に鳴っているハイハットの音を止める（上流の Muting LP）
        assert_eq!(hit_sound_tags(true, HH, HH), (true, HH_TAG));
        assert_eq!(hit_sound_tags(true, LP, LP), (true, 0));
        // 開いたハイハットは止めず、自分は後で止められる
        assert_eq!(hit_sound_tags(true, HHO, HHO), (false, HH_TAG));
        assert_eq!(hit_sound_tags(true, SD, SD), (false, 0));
        // 決めるのは鳴らす音のレーン（開いたハイハットの音符を閉じたハイハットで取ったら止めない）
        assert_eq!(hit_sound_tags(true, HHO, HH), (false, HH_TAG));
        assert_eq!(hit_sound_tags(true, HH, HHO), (true, HH_TAG));
        // 左シンバルで閉じたハイハットの音を鳴らしたら、ハイハットとして止め、左シンバルを握っても止まる
        assert_eq!(hit_sound_tags(true, HH, LC), (true, HH_TAG | LC_TAG));
        // Muting LP が OFF なら止めない
        assert_eq!(hit_sound_tags(false, HH, HH), (false, HH_TAG));
        assert_eq!(hit_sound_tags(false, LP, LP), (false, 0));
    }

    #[test]
    fn gripping_a_cymbal_stops_what_that_pad_hit() {
        // Roland の工場出荷時のノートで、握ったパッドの目印と、そのパッドで叩いた音の目印が同じ
        let p = MidiProfile::roland_vdrums();
        for note in [49, 55, 57, 52, 51, 59, 53] {
            let lane = p.note_lane(note).unwrap();
            assert_ne!(choke_tag(lane), 0, "{note}");
            assert_eq!(grip_tag(p.notes[&note].pad), choke_tag(lane), "{note}");
        }
        // ハイハットを握ったらハイハットの音、シンバルでないパッドは何もしない
        assert_eq!(grip_tag(Pad::HiHat), HH_TAG);
        assert_eq!(grip_tag(Pad::Snare), 0);
        // 目印はビットの組なので重ならない
        let tags = [HH_TAG, METRONOME_TAG, CY_TAG, LC_TAG, RD_TAG];
        for (i, a) in tags.iter().enumerate() {
            for b in &tags[i + 1..] {
                assert_eq!(a & b, 0);
            }
        }
    }

    #[test]
    fn chokes_are_gripped_on_devices_that_send_them_and_stopped_for_you_otherwise() {
        use DrumLane::*;
        // BPM 120 で 1 小節 2000ms。右シンバルを 2000ms に叩いて 2500ms で止め、
        // 自動で叩く左シンバルを 2000ms に鳴らして 3000ms で止める
        let text = "#BPM 120\n#WAV01 crash.ogg\n#WAV02 crash2.ogg\n\
                    #00116: 01000000\n#00146: 00010000\n#0011A: 02000000\n#0014A: 00000100\n";
        let rules = Rules {
            auto: vec![LC],
            ..Rules::default()
        };
        let mut p = load_text("chokes", text, &rules);
        assert_eq!(p.chokes().notes().len(), 2);
        // 自動で叩く左シンバルの音は、チョークの時刻で切る
        let lc = p.chart_sounds.auto.iter().find(|v| v.wav == 2).unwrap();
        assert_eq!(lc.len_ms, Some(1000.0));
        // 握ったことを送れる機器が無ければ、自分で握る設定でもどれも自動で止める
        assert!(p.chokes().is_auto(0) && p.chokes().is_auto(1));
        p.set_inputs(vec![("V".into(), MidiProfile::roland_vdrums())]);
        assert!(!p.chokes().is_auto(0));
        assert!(p.chokes().is_auto(1));
        let cy = p.judge.notes().iter().position(|n| n.lane == CY).unwrap();
        assert_eq!(
            p.choke_from(0),
            Some(ChokeFrom {
                ms: 2000.0,
                note: Some(cy)
            })
        );
        // 2520ms に右シンバルを握れば成功。叩く音符の判定とは別に数える
        let at_us = p.fallback_origin_us + ((2520.0 - p.start_ms) * 1000.0) as i64;
        p.choke(Pad::Crash2, Some((Target::Lane(CY), KindSet::EMPTY)), at_us);
        p.advance_to(f64::INFINITY);
        let o = p.outcome();
        assert_eq!(o.chokes, ChokeTally { made: 1, missed: 0 });
        // 叩かなかった右シンバルは MISS のまま（自動で叩いた左シンバルは PERFECT）
        assert_eq!((o.tally.perfect, o.tally.miss), (1, 1));
        // 自動で止める設定なら判定せず、使わない設定なら読まない（自動の音も切らない）
        for (mode, chokes) in [(ChokeMode::Auto, 2), (ChokeMode::Off, 0)] {
            let rules = Rules {
                choke: mode,
                ..rules.clone()
            };
            let mut p = load_text("chokes-mode", text, &rules);
            p.set_inputs(vec![("V".into(), MidiProfile::roland_vdrums())]);
            assert_eq!(p.chokes().notes().len(), chokes);
            assert!((0..chokes).all(|i| p.chokes().is_auto(i)));
            let lc = p.chart_sounds.auto.iter().find(|v| v.wav == 2).unwrap();
            assert_eq!(lc.len_ms.is_some(), mode == ChokeMode::Auto);
        }
    }

    #[test]
    fn chokes_you_grip_off_the_chart_are_picked_up_for_the_result() {
        use DrumLane::*;
        // BPM 120 で 1 小節 2000ms。右シンバルを 2000ms、ライドを 3000ms に叩き、ライドは譜面で 3500ms に止める
        let text = "#BPM 120\n#00116: 01\n#00119: 0001\n#00149: 00000001\n";
        let rules = Rules {
            pick_chokes: true,
            ..Rules::default()
        };
        let us = |p: &Play, ms: f64| p.fallback_origin_us + ((ms - p.start_ms) * 1000.0) as i64;
        let mut p = load_text("pick", text, &rules);
        p.set_inputs(vec![("V".into(), MidiProfile::roland_vdrums())]);
        let at = us(&p, 2005.0);
        p.hit(
            (Target::Lane(CY), KindSet::EMPTY),
            (100, None),
            (at, at),
            None,
            (None, false),
        );
        // 右シンバルを 2510ms に握る（譜面にチョークが無い）→ 2 拍目に寄せて拾う
        p.choke(
            Pad::Crash2,
            Some((Target::Lane(CY), KindSet::EMPTY)),
            us(&p, 2510.0),
        );
        let at = us(&p, 3000.0);
        p.hit(
            (Target::Lane(RD), KindSet::EMPTY),
            (100, None),
            (at, at),
            None,
            (None, false),
        );
        // ライドは譜面のチョークに当たるので拾わない
        p.choke(
            Pad::Ride,
            Some((Target::Lane(RD), KindSet::EMPTY)),
            us(&p, 3490.0),
        );
        p.advance_to(f64::INFINITY);
        let o = p.outcome();
        assert_eq!(o.chokes, ChokeTally { made: 1, missed: 0 });
        let picked = o.picked_chokes.expect("拾ったチョーク");
        assert_eq!(picked.list.len(), 1);
        assert_eq!(picked.list[0].lane, CY);
        assert_eq!(picked.list[0].at, dtx::NotePos::new(1, 1, 4));
        // 拾わない設定では拾わない
        let mut p = load_text("pick-off", text, &Rules::default());
        p.set_inputs(vec![("V".into(), MidiProfile::roland_vdrums())]);
        let at = us(&p, 2005.0);
        p.hit(
            (Target::Lane(CY), KindSet::EMPTY),
            (100, None),
            (at, at),
            None,
            (None, false),
        );
        p.choke(
            Pad::Crash2,
            Some((Target::Lane(CY), KindSet::EMPTY)),
            us(&p, 2510.0),
        );
        assert!(p.outcome().picked_chokes.is_none());
    }

    #[test]
    fn snare_sounds_and_strokes_follow_where_you_hit() {
        // BPM 60 で 1 小節 4000ms。スネアは 4000ms（ヘッド 01）、5000ms（クロス 02、37 番）、6000ms（ヘッド 01）、
        // 7000ms（リムショット 04）、8000ms（リム 03、注釈で見分け、音が読めないのでクロス）
        let text = "#BPM 60\n#WAV01 snare.ogg\n#WAV02 Rim_37.ogg\n#WAV03 sn.ogg ;Snare Rim\n\
                    #WAV04 Snare_RimShot.ogg\n#00112: 01020104\n#00212: 03\n";
        let mut p = load_text("snare-rim", text, &Rules::default());
        assert!(p.has_rim_notes());
        let notes = p.judge.notes().to_vec();
        let strokes: Vec<Stroke> = notes.iter().map(|n| p.note_stroke(n)).collect();
        use Stroke::{CrossStick as X, Head as H, Rimshot as R};
        assert_eq!(strokes, [H, X, H, R, X]);
        use Articulation::*;
        // 音符に合う所で叩いたらその音、違う所なら叩いた所と同じ種類の一番近い音符の音
        assert_eq!(
            p.hit_wav(DrumLane::SD, &notes[1], 5000.0, Some(CrossStick))
                .0,
            2
        );
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[1], 5000.0, Some(Head)).0, 1);
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[1], 5000.0, Some(Rim)).0, 4);
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[2], 6000.0, Some(Rim)).0, 1);
        assert_eq!(
            p.hit_wav(DrumLane::SD, &notes[2], 6000.0, Some(CrossStick)),
            (2, DrumLane::SD)
        );
        assert_eq!(
            p.hit_wav(DrumLane::SD, &notes[2], 7900.0, Some(CrossStick)),
            (3, DrumLane::SD)
        );
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[3], 7000.0, Some(Rim)).0, 4);
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[3], 7000.0, Some(Head)).0, 1);
        assert_eq!(
            p.hit_wav(DrumLane::SD, &notes[3], 7000.0, Some(CrossStick))
                .0,
            3
        );
        // キーボードは譜面の音のまま
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[1], 5000.0, None).0, 2);
        // 空打ちも叩いた所に合わせる
        assert_eq!(p.stray_wav(DrumLane::SD, 5100.0, Some(Head)), Some(1));
        assert_eq!(p.stray_wav(DrumLane::SD, 5900.0, Some(CrossStick)), Some(2));
        assert_eq!(p.stray_wav(DrumLane::SD, 5900.0, Some(Rim)), Some(4));

        // 電子ドラムで叩いた音符だけを種類ごとに数える
        assert_eq!(p.stroke_tally(), None);
        let hit = |n: &dtx::DrumNote, a: Option<Articulation>| {
            Some(NoteHit {
                at: n.at,
                lane: n.lane,
                judgement: Judgement::Perfect,
                offset_ms: Some(0.0),
                velocity: Some(100),
                articulation: a,
                hh_pedal: None,
                beat_pos: None,
            })
        };
        p.note_hits[0] = hit(&notes[0], Some(Head));
        p.note_hits[1] = hit(&notes[1], Some(Head));
        p.note_hits[2] = hit(&notes[2], None);
        p.note_hits[3] = hit(&notes[3], Some(Rim));
        p.note_hits[4] = hit(&notes[4], Some(CrossStick));
        let t = p.stroke_tally().unwrap();
        let n = |c: engine::stroke::StrokeCount| (c.hit, c.ok);
        assert_eq!(
            (n(t.head), n(t.rimshot), n(t.cross), n(t.rim)),
            ((1, 1), (1, 1), (2, 1), (0, 0))
        );
        assert_eq!(t.cross_missed, vec![1]);
        assert!(t.rimshot_missed.is_empty());

        // クロスはリムでも可の設定なら、クロスの音符をリムで叩いても合っている（音も音符のまま）
        let easy = Rules {
            snare: SnareRule {
                split: true,
                cross_rim_ok: true,
            },
            ..Rules::default()
        };
        let p = load_text("snare-rim-easy", text, &easy);
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[1], 5000.0, Some(Rim)).0, 2);
        // 分けない設定なら、リムの音符はどれもリム（リムショットでもクロスでも合っている）
        let one = Rules {
            snare: SnareRule {
                split: false,
                cross_rim_ok: false,
            },
            ..Rules::default()
        };
        let p = load_text("snare-rim-one", text, &one);
        let strokes: Vec<Stroke> = notes.iter().map(|n| p.note_stroke(n)).collect();
        assert_eq!(strokes, [H, Stroke::Rim, H, Stroke::Rim, Stroke::Rim]);
        assert_eq!(p.hit_wav(DrumLane::SD, &notes[1], 5000.0, Some(Rim)).0, 2);

        // リムの音が無い譜面では数えない
        let plain = load_text(
            "snare-plain",
            "#BPM 60\n#WAV01 snare.ogg\n#00112: 01\n",
            &Rules::default(),
        );
        assert!(!plain.has_rim_notes());
    }

    #[test]
    fn the_song_offset_adds_to_the_input_offset() {
        let mut p = load_text("song-offset", "#BPM 60\n#00111: 01\n", &Rules::default());
        p.input_offset_ms = 3.0;
        p.song_offset_ms = 10.0;
        // 合わせて 13 ms 遅く叩くのがちょうど
        assert_eq!(p.judge_ms(4013.0), 4000.0);
        // 譜面の流れはどちらの補正でも動かない（動くのは表示の補正だけ）
        p.paused_ms = Some(4000.0);
        assert_eq!(p.view_ms(0.0), 4000.0);
        assert_eq!(p.view_ms(5.0), 4005.0);
    }

    #[test]
    fn sessions_keep_the_offsets_used_for_each_hit() {
        // 全体 -7 で 1 打目（9 ms 早い）、途中でこの曲の補正を -7 にして 2 打目（2 ms 早い）
        let mut p = load_text(
            "applied-offset",
            "#BPM 60\n#00112: 0101\n",
            &Rules::default(),
        );
        p.audio = None;
        p.input_offset_ms = -7.0;
        let notes: Vec<f64> = p.judge.notes().iter().map(|n| n.ms).collect();
        let hit = |p: &mut Play, ms: f64| {
            let events = p.judge.hit(Hit {
                ms,
                lane: DrumLane::SD,
                velocity: 100,
            });
            p.record(&events, None, None);
        };
        hit(&mut p, notes[0] - 9.0);
        p.song_offset_ms = -7.0;
        hit(&mut p, notes[1] - 2.0);
        let s = p.session().unwrap();
        // 足し戻す値は叩いたときの平均（-7 と -14 で -10.5）。終わりの値（-14）ではない
        assert!(
            s.settings.contains("\"applied_offset_ms\":-10.5"),
            "{}",
            s.settings
        );
        assert!(s.settings.contains("\"song_offset_ms\":-7"));
    }

    #[test]
    fn drills_play_a_made_chart_with_the_click_on() {
        use engine::drill::{Drill, Run};
        let rules = Rules {
            metronome: false,
            tight: true,
            ..Default::default()
        };
        let run = Run::new(Drill::find("paradiddle").unwrap(), 100, 10);
        let mut play = Play::load_drill(run.clone(), 0.0, false, &rules).unwrap();
        play.audio = None;
        // 1 小節 16 打 × 4 段 × 4 小節。クリックはいつも鳴らし、空打ちの MISS は使わない
        assert_eq!(play.judge.notes().len(), 16 * 16);
        assert!(play.metronome());
        assert!(!play.tight);
        assert_eq!(play.path, crate::drill::chart_path(run.drill));
        assert_eq!(play.seek(1000.0), None);
        // 記録ではテンポが違っても同じ譜面
        let faster = Play::load_drill(Run::new(run.drill, 120, 10), 0.0, false, &rules).unwrap();
        assert_eq!(faster.chart_hash, play.chart_hash);
        // 何も叩いていなければ残さず、結果に出すものも無い
        assert!(play.session().is_none());
        assert!(play.nothing_to_show());
        // 最初の段（70）をミスなしで叩き、最後まで時間を進める
        let first: Vec<(f64, DrumLane)> = play
            .judge
            .notes()
            .iter()
            .filter(|n| (1..5).contains(&n.at.measure))
            .map(|n| (n.ms, n.lane))
            .collect();
        for (ms, lane) in first {
            let events = play.judge.hit(Hit {
                ms: ms + 4.0,
                lane,
                velocity: 100,
            });
            play.record(&events, None, None);
        }
        play.fallback_origin_us = host_us() - 120_000_000;
        play.update();
        assert!(play.finished());
        assert!(!play.nothing_to_show());
        let o = play.drill_outcome().unwrap();
        assert_eq!(o.best_now(), Some(70));
        let session = play.session().unwrap();
        assert_eq!(session.kind, SessionKind::Drill);
        assert!(session.score.is_none());
        assert!(session.settings.contains("\"drill\":\"paradiddle\""));
        assert!(session.settings.contains("\"best_bpm\":70"));
        // 段ごとの周。叩いていない段は見逃しだけなので入る（16 打の MISS）
        assert_eq!(session.laps.len(), 4);
        assert_eq!(session.laps[0].speed, 0.7);
        assert_eq!(session.laps[0].passed, Some(true));
        assert_eq!(session.laps[0].hits.len(), 64);
        assert_eq!(session.laps[1].passed, Some(false));
    }

    /// 時計を曲の時刻 `ms` に合わせる（音が出ないときの時計）
    fn set_clock(play: &mut Play, ms: f64) {
        play.fallback_origin_us = host_us() - ((ms - play.start_ms) * 1000.0) as i64;
    }

    /// 時刻 `ms` に SD を叩く
    fn hit_snare(play: &mut Play, ms: f64) {
        set_clock(play, ms);
        play.update();
        play.on_key(DrumLane::SD, host_us());
    }

    /// 一時停止から続けると、止めた所の少し前から流して数える。もう一度流れる音符は判定が済んでいて、
    /// 一緒に叩いても空打ちにならない
    #[test]
    fn resuming_counts_in_from_a_little_before_where_it_stopped() {
        // BPM 120。小節 1〜3 に 4 分の SD（2000ms から 500ms ごと）
        let text =
            "#BPM 120\n#WAV01 sd.ogg\n#00112: 01010101\n#00212: 01010101\n#00312: 01010101\n";
        let mut p = load_text("count-in", text, &Rules::default());
        p.audio = None;
        for ms in [2000.0, 2500.0, 3000.0] {
            hit_snare(&mut p, ms);
        }
        // 3500 は見逃し、4000 は判定の幅の中（まだ叩ける）で止めた
        set_clock(&mut p, 4100.0);
        p.update();
        assert!(p.toggle_pause());
        assert_eq!(p.lead_in(), None);
        assert!(!p.toggle_pause());
        let l = p.lead_in().unwrap().clone();
        assert_eq!(l.until_ms, 3960.0);
        assert_eq!(l.counts, [2000.0, 2500.0, 3000.0, 3500.0]);
        assert!(
            (l.from_ms..l.from_ms + 200.0).contains(&p.now_ms()),
            "{}",
            p.now_ms()
        );
        let before = p.judge.tally().clone();
        assert_eq!((before.perfect, before.miss), (3, 1));
        for ms in [2000.0, 2600.0, 3500.0] {
            hit_snare(&mut p, ms);
        }
        assert_eq!(p.judge.tally(), &before);
        assert!(p.strays.is_empty());
        assert!(!p.before_first_note());
        // 数えている途中で止めても、はじめに止めた所まで数え直す
        p.toggle_pause();
        p.toggle_pause();
        assert_eq!(p.lead_in(), Some(&l));
        // 止めた所からは、いつもどおり判定する
        hit_snare(&mut p, 4000.0);
        assert_eq!(p.judge.tally().perfect, 4);
        assert_eq!(p.lead_in(), None);
        hit_snare(&mut p, 4250.0);
        assert_eq!((p.judge.tally().stray, p.strays.len()), (1, 1));
        // 飛んだら数えない
        p.toggle_pause();
        p.toggle_pause();
        assert!(p.lead_in().is_some());
        p.seek(5000.0);
        assert_eq!(p.lead_in(), None);
        // 曲が始まる前なら、そのまま続ける
        let mut p = load_text("count-in-start", text, &Rules::default());
        p.audio = None;
        set_clock(&mut p, -500.0);
        p.toggle_pause();
        p.toggle_pause();
        assert_eq!(p.lead_in(), None);
    }

    /// 叩くのをやめたら一時停止する。叩かずに続けたら、次に叩くまで止めない。自動で叩く曲では止めない
    #[test]
    fn a_play_pauses_itself_when_you_stop_hitting() {
        let bars: String = (1..30).map(|m| format!("#{m:03}12: 01010101\n")).collect();
        let text = format!("#BPM 120\n#WAV01 sd.ogg\n{bars}");
        let mut p = load_text("away", &text, &Rules::default());
        p.audio = None;
        hit_snare(&mut p, 2000.0);
        // 時刻 `from` から 0.1 秒ずつ進めて、止める時刻を探す
        let stops = |p: &mut Play, from: f64, gauge: GaugeLeft| {
            (0..200).map(|i| from + f64::from(i) * 100.0).find(|&ms| {
                set_clock(p, ms);
                p.update();
                p.stopped_hitting(gauge)
            })
        };
        // 2500 から見逃して 5 秒
        assert_eq!(stops(&mut p, 2100.0, GaugeLeft::Plenty), Some(7500.0));
        assert_eq!(p.due_notes(), 1);
        p.toggle_pause();
        p.toggle_pause();
        assert_eq!(stops(&mut p, 7500.0, GaugeLeft::Plenty), None);
        // また叩けば、見張り直す。ゲージが残り少なければ早めに
        hit_snare(&mut p, 28_000.0);
        assert_eq!(stops(&mut p, 28_100.0, GaugeLeft::Low), Some(31_000.0));
        let auto = Rules {
            auto: vec![DrumLane::SD],
            ..Rules::default()
        };
        let mut p = load_text("away-auto", &text, &auto);
        p.audio = None;
        assert_eq!(stops(&mut p, 2100.0, GaugeLeft::Last), None);
        assert_eq!(p.due_notes(), 0);
    }

    #[test]
    fn the_limit_test_stops_after_three_misses_in_one_step() {
        use engine::drill::{Drill, Grade, Run, Way};
        let run = Run::with(Drill::find("quarter").unwrap(), Way::Limit, 100, 10, false);
        let mut play = Play::load_drill(run, 0.0, false, &Rules::default()).unwrap();
        play.audio = None;
        let full_end = play.end_ms;
        // 1 段目（小節 1・2、100 BPM）はミスなし
        let first: Vec<(f64, DrumLane)> = play
            .judge
            .notes()
            .iter()
            .filter(|n| (1..3).contains(&n.at.measure))
            .map(|n| (n.ms, n.lane))
            .collect();
        assert_eq!(first.len(), 8);
        for (ms, lane) in first {
            let events = play.judge.hit(Hit {
                ms: ms + 3.0,
                lane,
                velocity: 100,
            });
            play.record(&events, None, None);
        }
        // 2 段目（小節 3・4、105 BPM）は叩かない。3 つ目の見逃しで終わる
        let m3 = play.drill.as_ref().unwrap().measure_start_ms(3);
        let beat = 60_000.0 / 105.0;
        set_clock(&mut play, m3 + beat);
        play.update();
        assert!(play.drill.as_ref().unwrap().stopped.is_none());
        set_clock(&mut play, m3 + 2.0 * beat + 200.0);
        play.update();
        let d = play.drill.as_ref().unwrap();
        assert_eq!(d.stopped.map(|(s, _)| s), Some(1));
        assert!(play.end_ms < full_end);
        // 残りの音符は判定しない（見逃しを数えない）
        set_clock(&mut play, m3 + 6.0 * beat);
        play.update();
        let judged = play.note_hits.iter().flatten().count();
        assert_eq!(judged, 11);
        let o = play.drill_outcome().unwrap();
        assert_eq!(o.best_now(), Some(100));
        assert_eq!(o.summary.steps[0].grade(), Some(Grade::Clean));
        assert_eq!(o.summary.steps[1].grade(), Some(Grade::Many));
        assert_eq!(o.summary.steps[2].notes, 0);
        let session = play.session().unwrap();
        assert!(session.settings.contains("\"way\":\"limit\""));
        assert!(session.settings.contains("\"lefty\":false"));
        assert_eq!(session.laps.len(), 2);
        assert!(play.finished());
    }

    #[test]
    fn call_and_response_plays_the_heard_bars_without_notes() {
        use engine::drill::{Drill, Run, Way};
        let run = Run::with(Drill::find("eight_beat").unwrap(), Way::Echo, 100, 10, true);
        let heard = run.demo_notes().len();
        let mut play = Play::load_drill(run, 0.0, false, &Rules::default()).unwrap();
        play.audio = None;
        // お手本の音は自動で鳴らす音として並び、譜面の音符は自分の小節だけ
        let demo: Vec<_> = play
            .chart_sounds
            .auto
            .iter()
            .filter(|v| v.wav >= DEMO_WAV)
            .collect();
        assert_eq!(demo.len(), heard);
        let d = play.drill.as_ref().unwrap();
        assert!(
            play.judge
                .notes()
                .iter()
                .all(|n| !d.run.is_demo(n.at.measure))
        );
        // 自分の小節の頭の音符も、ふつうに叩ける
        let first = play.judge.notes()[0].clone();
        let events = play.judge.hit(Hit {
            ms: first.ms + 2.0,
            lane: first.lane,
            velocity: 100,
        });
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].judgement, Judgement::Perfect);
        let d = play.drill.as_ref().unwrap();
        // お手本の小節（2 小節目）は叩かなくても休みにしない
        let m1 = d.measure_start_ms(1);
        let m2 = d.measure_start_ms(2);
        let d = play.drill.as_mut().unwrap();
        assert!(!d.check_rest(m2 - 10.0));
        assert!(!d.check_rest(m1 + 3000.0));
    }

    #[test]
    fn metronome_and_bgm_follow_the_rules() {
        // BPM 120（1 小節 2000ms）。BGM（wav 01）は小節 1 の頭、HH（wav 02）は小節 2 の頭
        let text = "#BPM 120\n#00101: 01\n#00211: 02\n";
        let wavs = |p: &Play| -> Vec<(f64, u16)> {
            p.chart_sounds.auto.iter().map(|v| (v.ms, v.wav)).collect()
        };
        let plain = load_text("metronome-off", text, &Rules::default());
        assert_eq!(wavs(&plain), vec![(2000.0, 1)]);
        assert!(!plain.metronome());
        let mut on = load_text(
            "metronome-on",
            text,
            &Rules {
                metronome: true,
                auto_mix: AutoMix {
                    bgm: false,
                    shift_ms: 30.0,
                    ..AutoMix::default()
                },
                ..Default::default()
            },
        );
        // BGM は鳴らさない。メトロノームは演奏中に切り替えられるよう、譜面の音にまとめず拍の線から鳴らす
        assert!(on.metronome());
        assert_eq!(wavs(&on), vec![]);
        on.set_metronome(false);
        assert!(!on.metronome());
        on.set_metronome(true);
        assert!(on.metronome());
    }

    #[test]
    fn wait_mode_stops_at_each_note_until_the_right_pad() {
        // BPM 120 で 1 小節 2000ms。小節 1 の頭に HH と BD、2・4 拍目に SD
        let text = "#BPM 120\n#WAV01 hh.ogg\n#WAV02 sd.ogg\n#WAV03 bd.ogg\n\
                    #00111: 01000000\n#00113: 03000000\n#00112: 00020002\n";
        let path = std::env::temp_dir().join(format!("nxt-wait-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let options = PracticeOptions {
            section: engine::practice::Section::new(1, 1),
            style: Default::default(),
            rule: Default::default(),
            speed: SpeedPlan::Fixed(100),
            pitch: Default::default(),
            metronome: true,
            step_laps: 2,
            time_box_s: None,
            way: Way::Wait,
            part: Default::default(),
            build: Default::default(),
            hide: Default::default(),
            stops: Default::default(),
        };
        let play = Play::load_practice(&path, 0.0, false, &Rules::default(), options);
        std::fs::remove_file(&path).unwrap();
        let mut play = play.unwrap();
        play.audio = None;
        assert!(play.waits());
        // 待ちモードはメトロノームも区間の音も鳴らさない
        assert!(!play.metronome());
        assert!(play.section_audio.is_empty());
        let first = play.judge.notes()[0].ms;
        // 頭の音符を過ぎたら、そこで止まる。いっしょに叩く HH と BD を待つ
        set_clock(&mut play, first + 30.0);
        play.update();
        let mut lanes = waiting_lanes(&play);
        lanes.sort_by_key(|&l| l as usize);
        assert_eq!(lanes, vec![DrumLane::HH, DrumLane::BD]);
        assert_eq!(play.now_ms(), first);
        // ずっと待っても見逃しにならない
        set_clock(&mut play, first + 5000.0);
        play.update();
        assert_eq!(play.now_ms(), first);
        assert!((0..play.judge.notes().len()).all(|i| !play.judge.is_done(i)));
        // 違うパッドは迷った所に数え、まだ待つ
        play.on_key(DrumLane::SD, host_us());
        assert_eq!(play.practice.as_ref().unwrap().laps[0].wrong, 1);
        assert_eq!(waiting_lanes(&play).len(), 2);
        play.on_key(DrumLane::HH, host_us());
        assert_eq!(waiting_lanes(&play), vec![DrumLane::BD]);
        play.on_key(DrumLane::BD, host_us());
        assert!(waiting_lanes(&play).is_empty());
        // 動かし直すと、止めた所から続く（止めていた時間だけ遅らせる）
        let now = play.now_ms();
        assert!((now - first).abs() < 50.0, "{now} vs {first}");
        // 点を付けないので記録には残さない。止まっていた時間は叩いていた時間に入れる
        assert!(play.session().is_none());
        assert!(play.held_ms() >= 4900.0);
    }

    #[test]
    fn practice_uses_its_own_metronome_and_keeps_the_switch_on_retry() {
        // 練習は練習の決めごとのメトロノームで鳴らす（設定のメトロノームは練習でない演奏のもの）
        let text = "#BPM 120\n#00101: 01\n#00211: 02\n";
        let path =
            std::env::temp_dir().join(format!("nxt-metronome-practice-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let rules = Rules {
            metronome: true,
            ..Default::default()
        };
        let options = PracticeOptions {
            section: engine::practice::Section::new(1, 1),
            style: Default::default(),
            rule: Default::default(),
            speed: SpeedPlan::Fixed(100),
            pitch: Default::default(),
            metronome: false,
            step_laps: 2,
            time_box_s: None,
            way: Default::default(),
            part: Default::default(),
            build: Default::default(),
            hide: Default::default(),
            stops: Default::default(),
        };
        let play = Play::load_practice(&path, 0.0, false, &rules, options);
        std::fs::remove_file(&path).unwrap();
        let mut play = play.unwrap();
        assert!(!play.metronome());
        // 一時停止の板で入れると、やり直しても入ったまま
        play.set_metronome(true);
        assert!(play.metronome());
        let p = play.practice.as_ref().unwrap();
        assert!(p.options.metronome && p.restart_options().metronome);
    }

    /// 1 周も叩き終えていない練習には、結果に出すものが無い（途中の周は結果に入らない）
    #[test]
    fn practice_has_something_to_show_after_one_loop() {
        let text = "#BPM 120\n#00111: 01010101\n";
        let path = std::env::temp_dir().join(format!("nxt-first-loop-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let options = PracticeOptions {
            section: engine::practice::Section::new(1, 1),
            style: Default::default(),
            rule: Default::default(),
            speed: SpeedPlan::Fixed(100),
            pitch: Default::default(),
            metronome: false,
            step_laps: 2,
            time_box_s: None,
            way: Default::default(),
            part: Default::default(),
            build: Default::default(),
            hide: Default::default(),
            stops: Default::default(),
        };
        let play = Play::load_practice(&path, 0.0, false, &Rules::default(), options);
        std::fs::remove_file(&path).unwrap();
        let mut play = play.unwrap();
        play.audio = None;
        assert!(play.nothing_to_show());
        // 1 周目の途中
        let first = play.judge.notes()[0].ms;
        set_clock(&mut play, first);
        play.update();
        play.on_key(DrumLane::HH, host_us());
        assert!(play.nothing_to_show());
        // 1 小節（2000ms）を叩き終えた
        set_clock(&mut play, first + 3000.0);
        play.update();
        assert!(!play.nothing_to_show());
    }

    /// 「曲を通して」：周回せず、譜面ぜんたいを選んだ速度で 1 回だけ流す
    #[test]
    fn the_whole_song_runs_once_at_the_chosen_speed() {
        let text = "#BPM 120\n#00011: 01010101\n#00112: 02020202\n";
        let path = std::env::temp_dir().join(format!("nxt-through-{}.dtx", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let options = PracticeOptions {
            section: engine::practice::Section::new(0, 1),
            style: Default::default(),
            rule: Default::default(),
            speed: SpeedPlan::Fixed(50),
            pitch: Default::default(),
            metronome: true,
            step_laps: 2,
            time_box_s: None,
            way: Way::Through,
            part: Default::default(),
            build: Default::default(),
            hide: Default::default(),
            stops: Default::default(),
        };
        let rules = Rules::default();
        let plain = Play::load(&path, 0.0, false, &rules);
        let slow = Play::load_practice(&path, 0.0, false, &rules, options);
        std::fs::remove_file(&path).unwrap();
        let (plain, mut play) = (plain.unwrap(), slow.unwrap());
        play.audio = None;
        assert!(plain.plain() && !play.plain());
        assert!(play.practice.is_none());
        assert_eq!(play.practice_options(), Some(options));
        // ゲージが尽きても中断しない。メトロノームは練習メニューで選んだとおり（設定は OFF）
        assert!(play.no_fail && !plain.no_fail);
        assert!(play.metronome() && !plain.metronome());
        assert_eq!(play.time_kind, records::time_kind::PRACTICE);
        // 時刻はすべて倍。BPM は鳴っているテンポ、終わりの余韻と始まる前の間は変わらない
        let ms = |p: &Play| p.judge.notes().iter().map(|n| n.ms).collect::<Vec<_>>();
        let twice: Vec<f64> = ms(&plain).iter().map(|m| m * 2.0).collect();
        assert_eq!(ms(&play), twice);
        assert_eq!(play.tempo_guide.bpm_at(0.0), 60.0);
        assert_eq!(play.start_ms, plain.start_ms);
        assert_eq!(
            play.end_ms - play.last_chip_ms,
            plain.end_ms - plain.last_chip_ms
        );
        // 動画は曲の時刻で出す
        assert_eq!(play.chart_ms(3000.0), 1500.0);
        // 位置は飛ばせない
        assert_eq!(play.seek(5000.0), None);
        assert!(!play.skipped());
        // 途中でやめたら記録に残さない
        set_clock(&mut play, 1.0);
        play.update();
        play.on_key(DrumLane::HH, host_us());
        assert_eq!(play.judge.tally().perfect, 1);
        assert!(play.session().is_none());
        // 最後まで流したら、練習の 1 周として、その速さで残す
        let end = play.end_ms;
        set_clock(&mut play, end + 10.0);
        play.update();
        assert!(play.finished());
        let s = play.session().unwrap();
        assert_eq!((s.kind, s.laps.len()), (SessionKind::Practice, 1));
        assert_eq!((s.laps[0].speed, s.laps[0].completed), (0.5, true));
        assert_eq!(s.laps[0].tally.perfect, 1);
        assert!(s.clear.is_none() && s.score.is_none());
        for part in [
            "\"section\":[0,1]",
            "\"speed\":{\"plan\":\"fixed\",\"speed\":50}",
            "\"way\":\"through\"",
        ] {
            assert!(s.settings.contains(part), "{part} in {}", s.settings);
        }
        // 結果は普通の演奏と同じように出し、同じ決めごとで始め直せる
        let o = play.outcome();
        assert!(o.practice.is_none() && !o.plain());
        assert_eq!(o.practice_options(), Some(options));
    }

    #[test]
    fn beat_lines_follow_bar_lengths() {
        // BPM 120（1 拍 500ms）。小節の長さは次に変えるまで続くので、小節 2 で 4/4 に戻す
        let chart = dtx::parse("#BPM 120\n#00102: 0.75\n#00202: 1\n#00211: 01\n");
        let lines = beat_lines(&TempoMap::build(&chart));
        let bars: Vec<f64> = lines.iter().filter(|l| l.bar).map(|l| l.ms).collect();
        let beats: Vec<f64> = lines.iter().filter(|l| !l.bar).map(|l| l.ms).collect();
        // 小節 0（4 拍）、小節 1（3 拍）、小節 2（4 拍）、曲の終わり
        assert_eq!(bars, vec![0.0, 2000.0, 3500.0, 5500.0]);
        assert_eq!(
            beats,
            vec![
                500.0, 1000.0, 1500.0, 2500.0, 3000.0, 4000.0, 4500.0, 5000.0
            ]
        );
    }
}
