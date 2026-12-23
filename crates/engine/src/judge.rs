//! 判定。画面のフレームではなく、叩いた時刻（曲の頭からのミリ秒）で決める。

use std::collections::HashMap;

use dtx::{DrumLane, DrumNote, KindSet, SoundKind};

/// 判定の幅（音符の時刻からの前後のずれ、ミリ秒）。既定値は上流と同じ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitWindows {
    pub perfect: f64,
    pub great: f64,
    pub good: f64,
    pub poor: f64,
}

impl Default for HitWindows {
    fn default() -> Self {
        Self {
            perfect: 34.0,
            great: 67.0,
            good: 84.0,
            poor: 117.0,
        }
    }
}

impl HitWindows {
    /// 狭い幅が広い幅を越えないようにそろえる（PERFECT ≤ GREAT ≤ GOOD ≤ POOR。越えた幅は前の幅まで広げる）
    pub fn ordered(self) -> Self {
        let great = self.great.max(self.perfect);
        let good = self.good.max(great);
        Self {
            perfect: self.perfect,
            great,
            good,
            poor: self.poor.max(good),
        }
    }

    pub fn classify(&self, offset_ms: f64) -> Option<Judgement> {
        let d = offset_ms.abs();
        if d <= self.perfect {
            Some(Judgement::Perfect)
        } else if d <= self.great {
            Some(Judgement::Great)
        } else if d <= self.good {
            Some(Judgement::Good)
        } else if d <= self.poor {
            Some(Judgement::Poor)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Judgement {
    Perfect,
    Great,
    Good,
    Poor,
    Miss,
}

impl Judgement {
    pub const ALL: [Judgement; 5] = [
        Self::Perfect,
        Self::Great,
        Self::Good,
        Self::Poor,
        Self::Miss,
    ];

    /// 記録に書く名前
    pub fn name(self) -> &'static str {
        match self {
            Self::Perfect => "PERFECT",
            Self::Great => "GREAT",
            Self::Good => "GOOD",
            Self::Poor => "POOR",
            Self::Miss => "MISS",
        }
    }

    /// [`Judgement::name`] の逆
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|j| j.name() == name)
    }
}

/// ハイハット・左シンバルのまとめ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HhGroup {
    /// HH・HHO・LC をすべて叩き分ける
    #[default]
    Separate,
    /// HH と HHO は叩き分け、LC は HH と共通
    HiHatOnly,
    /// LC だけ叩き分け、HH と HHO は共通
    LeftCymbalOnly,
    /// HH・HHO・LC をすべて共通
    Common,
}

/// ロータムとフロアタムのまとめ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FtGroup {
    #[default]
    Separate,
    Common,
}

/// 右シンバルとライドのまとめ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CyGroup {
    #[default]
    Separate,
    Common,
}

/// バスドラム・左ペダル・左バスドラムのまとめ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BdGroup {
    /// BD・LP・LBD をすべて叩き分ける
    #[default]
    Separate,
    /// LP と LBD は共通、BD は別
    LeftPedalsCommon,
    /// BD と LBD は共通、LP は別
    BassDrumsCommon,
    /// 3 つとも共通
    Common,
}

/// 叩き分けの設定。叩いたレーンが、どのレーンの音符を取れるかを決める
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LaneGroups {
    pub hh: HhGroup,
    pub ft: FtGroup,
    pub cy: CyGroup,
    pub bd: BdGroup,
    /// 左シンバルと右シンバルを叩き分けない（上流の CymbalFree）。ライドも共通にするかは `cy` に従う
    pub cymbal_free: bool,
}

impl LaneGroups {
    /// 譜面に無いレーンがあると叩き分けようがないので、上流と同じく共通に寄せる
    pub fn effective_for(mut self, notes: &[DrumNote]) -> Self {
        let has = |lane: DrumLane| notes.iter().any(|n| n.lane == lane);
        if !has(DrumLane::RD) && self.cy == CyGroup::Separate {
            self.cy = CyGroup::Common;
        }
        let (hho, lc) = (has(DrumLane::HHO), has(DrumLane::LC));
        self.hh = match (self.hh, hho, lc) {
            (HhGroup::Separate, false, false) => HhGroup::Common,
            (HhGroup::Separate, false, true) => HhGroup::LeftCymbalOnly,
            (HhGroup::Separate, true, false) => HhGroup::HiHatOnly,
            (HhGroup::HiHatOnly, false, _) => HhGroup::Common,
            (HhGroup::LeftCymbalOnly, _, false) => HhGroup::Common,
            (g, _, _) => g,
        };
        self
    }

    /// 左バスドラムを叩く入力（パッドやキー）が無ければ叩き分けようがないので、バスドラムで取れるようにする
    /// （BD-0 を BD-1 に寄せる。ツインペダルで同じキックのパッドを踏むときや、右足 1 本で踏むとき）。
    /// 左ペダルと共通（BD-2）や全部共通（BD-3）は選んだとおりにする
    pub fn for_inputs(mut self, left_bass_input: bool) -> Self {
        if !left_bass_input && self.bd == BdGroup::Separate {
            self.bd = BdGroup::BassDrumsCommon;
        }
        self
    }

    /// `hit` のレーンを叩いたとき、`note` のレーンの音符を取れるか
    pub fn accepts(&self, hit: DrumLane, note: DrumLane) -> bool {
        use DrumLane::*;
        if hit == note {
            return true;
        }
        let pair = |a: DrumLane, b: DrumLane| (hit == a && note == b) || (hit == b && note == a);
        let hh = match self.hh {
            HhGroup::Separate => false,
            HhGroup::HiHatOnly => pair(HH, LC),
            HhGroup::LeftCymbalOnly => pair(HH, HHO),
            HhGroup::Common => pair(HH, HHO) || pair(HH, LC) || pair(HHO, LC),
        };
        let ft = self.ft == FtGroup::Common && pair(LT, FT);
        let cy = self.cy == CyGroup::Common && pair(CY, RD);
        let bd = match self.bd {
            BdGroup::Separate => false,
            BdGroup::LeftPedalsCommon => pair(LP, LBD),
            BdGroup::BassDrumsCommon => pair(BD, LBD),
            BdGroup::Common => pair(BD, LP) || pair(BD, LBD) || pair(LP, LBD),
        };
        let free =
            self.cymbal_free && (pair(LC, CY) || (self.cy == CyGroup::Common && pair(LC, RD)));
        hh || ft || cy || bd || free
    }
}

/// 叩いた 1 打（曲の時刻にそろえたもの）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub ms: f64,
    pub lane: DrumLane,
    pub velocity: u8,
}

/// 判定の結果 1 つ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JudgeEvent {
    /// `Judge::notes()` の添字
    pub note: usize,
    pub judgement: Judgement,
    /// 叩いた時刻 − 音符の時刻（マイナスは早い）。見逃しと、自動で叩いた音符は `None`
    pub offset_ms: Option<f64>,
    pub velocity: Option<u8>,
}

/// 1 打の結果（[`Judge::strike`]）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Struck {
    /// この打撃の番号（判定を待つ音符と、空打ちになった打撃を見分ける）
    pub id: u64,
    /// 決まった判定
    pub events: Vec<JudgeEvent>,
    /// 取ったが、判定を待っている音符（[`Judge::set_retake`]）。もっと近い打撃が来なければ
    /// [`Judge::advance`] が決める
    pub held: Vec<usize>,
    /// この打撃に音符を取り直されて、空打ちになった前の打撃（番号と打撃。空打ちの数にも入れる）
    pub displaced: Vec<(u64, Hit)>,
}

impl Struck {
    /// 取った最初の音符（決まったものと、判定を待っているもの）。空打ちなら None
    pub fn took(&self) -> Option<usize> {
        self.events
            .first()
            .map(|e| e.note)
            .or_else(|| self.held.first().copied())
    }

    /// 何も取らなかった（空打ち）
    pub fn is_stray(&self) -> bool {
        self.events.is_empty() && self.held.is_empty()
    }
}

/// 早すぎた打撃でいったん取った音符（[`Judge::set_retake`]）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    event: JudgeEvent,
    hit: Hit,
    /// 打撃の番号
    id: u64,
    /// 同じ打撃で、ほかに決まった音符がある（取り直されても空打ちにはしない）
    partial: bool,
}

impl Held {
    /// これより後は、もっと近い打撃が来ない（音符の時刻から、早すぎたのと同じずれだけ過ぎた時刻）
    fn deadline(&self, note_ms: f64) -> f64 {
        note_ms + self.event.offset_ms.map_or(0.0, f64::abs)
    }

    /// 曲の時刻 `ms` の打撃なら、この音符を取り直せる（ずれが前の打撃より小さい）
    fn beaten_at(&self, ms: f64, note_ms: f64) -> bool {
        (ms - note_ms).abs() < self.event.offset_ms.map_or(0.0, f64::abs)
    }
}

/// 成績の集計
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally {
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub poor: u32,
    pub miss: u32,
    pub combo: u32,
    pub max_combo: u32,
    /// 音符の無いところを叩いた数
    pub stray: u32,
}

impl Tally {
    /// 判定を 1 つ数える（コンボも進める）
    pub fn add(&mut self, j: Judgement) {
        match j {
            Judgement::Perfect => self.perfect += 1,
            Judgement::Great => self.great += 1,
            Judgement::Good => self.good += 1,
            Judgement::Poor => self.poor += 1,
            Judgement::Miss => self.miss += 1,
        }
        // コンボは Good 以上で続く
        if matches!(j, Judgement::Perfect | Judgement::Great | Judgement::Good) {
            self.combo += 1;
            self.max_combo = self.max_combo.max(self.combo);
        } else {
            self.combo = 0;
        }
    }
}

/// 1 曲ぶんの判定
#[derive(Debug, Clone)]
pub struct Judge {
    notes: Vec<DrumNote>,
    done: Vec<bool>,
    windows: HitWindows,
    /// ペダル（BD・LP・LBD）の判定の幅（上流 `stDrumPedalHitRanges`）
    pedal_windows: HitWindows,
    groups: LaneGroups,
    /// これより前の音符はすべて判定済み（見逃しの確認をここから始める）
    first_open: usize,
    tally: Tally,
    /// 自動で叩くレーン（音符のレーン。`DrumLane as usize` の添字）
    auto: [bool; 12],
    /// 早すぎた GOOD と POOR を、すぐには決めない（[`Judge::set_retake`]）
    retake: bool,
    /// 早すぎた打撃で取って、判定を待っている音符
    held: Vec<Held>,
    /// 次の打撃の番号
    next_id: u64,
    /// ドラムのレーンに無い音（スプラッシュなど）の音符。音の番号とレーンの組ごと（[`dtx::Chart::sound_kinds`]）
    kinds: HashMap<(u16, DrumLane), SoundKind>,
}

impl Judge {
    /// `notes` は時刻順に並んでいること（`TempoMap::drum_notes` の結果）。
    /// 叩き分けの寄せ方は、この音符にあわせて [`LaneGroups::effective_for`] で決める
    pub fn new(notes: Vec<DrumNote>, windows: HitWindows, groups: LaneGroups) -> Self {
        let groups = groups.effective_for(&notes);
        Self::with_groups(notes, windows, groups)
    }

    /// 叩き分けの寄せ方を `groups` のまま使う。練習では曲全体の音符で決めた寄せ方を渡し、
    /// 区間によって判定が変わらないようにする
    pub fn with_groups(notes: Vec<DrumNote>, windows: HitWindows, groups: LaneGroups) -> Self {
        let done = vec![false; notes.len()];
        Self {
            notes,
            done,
            windows,
            pedal_windows: windows,
            groups,
            first_open: 0,
            tally: Tally::default(),
            auto: [false; 12],
            retake: false,
            held: Vec::new(),
            next_id: 0,
            kinds: HashMap::new(),
        }
    }

    /// ドラムのレーンに無い音（スプラッシュなど）の音符を決める（音の番号とレーンの組ごと）。
    /// その種類のパッド（[`Judge::strike_kinds`]）で取れるようになる。レーンのパッドでもそのまま取れる
    pub fn set_kinds(&mut self, kinds: HashMap<(u16, DrumLane), SoundKind>) {
        self.kinds = kinds;
    }

    /// 音符 `note` の音の種類（ドラムのレーンに無い音でなければ `None`）
    pub fn kind_of(&self, note: usize) -> Option<SoundKind> {
        let n = &self.notes[note];
        self.kind_at(n.wav, n.lane)
    }

    /// レーン `lane` に置いた音 `wav` の音の種類（練習のお手本や助走の音符など、判定しない音符にも使う）
    pub fn kind_at(&self, wav: u16, lane: DrumLane) -> Option<SoundKind> {
        self.kinds.get(&(wav, lane)).copied()
    }

    /// 叩く特殊な音の音符がある
    pub fn has_kinds(&self) -> bool {
        !self.kinds.is_empty()
    }

    /// 音の種類 `kinds` の音符がいちばん多いレーン（その種類のパッドの空打ちを数えるレーン）。無ければ `None`
    pub fn kind_lane(&self, kinds: KindSet) -> Option<DrumLane> {
        let mut count = [0usize; 12];
        for n in &self.notes {
            if self
                .kinds
                .get(&(n.wav, n.lane))
                .is_some_and(|&k| kinds.contains(k))
            {
                count[n.lane as usize] += 1;
            }
        }
        DrumLane::ALL
            .into_iter()
            .filter(|&l| count[l as usize] > 0)
            .max_by_key(|&l| (count[l as usize], std::cmp::Reverse(l)))
    }

    /// 自動で叩くレーンを決める（上流の AutoPlay）。そのレーンの音符は、時刻が来たら [`Judge::advance`] が
    /// PERFECT で取り、叩いても取らない
    pub fn set_auto(&mut self, lanes: &[DrumLane]) {
        self.auto = [false; 12];
        for &l in lanes {
            self.auto[l as usize] = true;
        }
    }

    /// ペダル（BD・LP・LBD）の音符の判定の幅を決める。決めなければほかのレーンと同じ
    pub fn set_pedal_windows(&mut self, windows: HitWindows) {
        self.pedal_windows = windows;
    }

    /// 早すぎた打撃の GOOD と POOR を、すぐには決めない（上流には無い）。音符の時刻から同じずれだけ過ぎるまでに
    /// もっと近い打撃が来たら、そちらで取り直して、前の打撃は空打ちにする。
    /// 左ペダルを踏んだときに音源が出す弱いハイハットや二重のトリガーに先に音符を取られ、本当の打撃が次の音符を
    /// 早すぎる POOR で取ってしまう（ずれが続く）のを防ぐ。決めなければ上流と同じく、最初の打撃で決める
    pub fn set_retake(&mut self, on: bool) {
        self.retake = on;
    }

    /// 早すぎた打撃の判定を待つか（[`Judge::set_retake`]）
    pub fn retakes(&self) -> bool {
        self.retake
    }

    /// コンボを切る（上流の Tight で、音符の無いところを叩いたとき。判定の数は変えない）
    pub fn break_combo(&mut self) {
        self.tally.combo = 0;
    }

    /// 今の打撃を空打ちに数えなかったことにする（一時停止から続けて、止めた所まで数えているあいだに叩いた）
    pub fn forget_stray(&mut self) {
        self.tally.stray = self.tally.stray.saturating_sub(1);
    }

    /// レーン `lane` の音符を自動で叩くか
    pub fn is_auto(&self, lane: DrumLane) -> bool {
        self.auto[lane as usize]
    }

    /// 自動で叩くレーンがあるか
    pub fn has_auto(&self) -> bool {
        self.auto.iter().any(|&a| a)
    }

    pub fn notes(&self) -> &[DrumNote] {
        &self.notes
    }

    /// 後ろに音符を足す（練習の次の周）。`notes` は時刻順で、今ある最後の音符より前に来ないこと。
    /// 足した音符の添字の範囲を返す
    pub fn extend(&mut self, notes: impl IntoIterator<Item = DrumNote>) -> std::ops::Range<usize> {
        let from = self.notes.len();
        for n in notes {
            debug_assert!(
                self.notes.last().is_none_or(|last| last.ms <= n.ms),
                "notes must be added in time order"
            );
            self.notes.push(n);
            self.done.push(false);
        }
        from..self.notes.len()
    }

    /// 添字 `from` から後ろの音符を取り除く（練習で、まだ始まっていない周を取り下げるとき）。
    /// そのうち 1 つでも判定済みなら何もせず false
    pub fn truncate(&mut self, from: usize) -> bool {
        if from >= self.notes.len() {
            return true;
        }
        if self.done[from..].iter().any(|&d| d) {
            return false;
        }
        self.notes.truncate(from);
        self.done.truncate(from);
        self.first_open = self.first_open.min(from);
        true
    }

    pub fn is_done(&self, note: usize) -> bool {
        self.done[note]
    }

    pub fn tally(&self) -> &Tally {
        &self.tally
    }

    pub fn groups(&self) -> LaneGroups {
        self.groups
    }

    /// ペダル以外の判定の幅
    pub fn windows(&self) -> HitWindows {
        self.windows
    }

    pub fn pedal_windows(&self) -> HitWindows {
        self.pedal_windows
    }

    /// レーン `lane` の音符の判定の幅
    pub fn windows_for(&self, lane: DrumLane) -> HitWindows {
        if matches!(lane, DrumLane::BD | DrumLane::LP | DrumLane::LBD) {
            self.pedal_windows
        } else {
            self.windows
        }
    }

    /// POOR の幅のうち広いほう（空打ちがどの周のものかを決めるのに使う）
    pub fn widest_poor(&self) -> f64 {
        self.windows.poor.max(self.pedal_windows.poor)
    }

    /// 1 打を判定する（[`Judge::strike`] の、決まった判定だけ）
    pub fn hit(&mut self, hit: Hit) -> Vec<JudgeEvent> {
        self.strike(hit, None).events
    }

    /// 1 打を判定する。取れるレーンごとに、まだ判定していない一番近い音符を探し、
    /// 判定の幅に入ったもののうち一番早い音符を取る。同じ時刻の音符が複数あればまとめて取る。
    /// 何も取れなければ空打ち。
    ///
    /// `also` は、この打撃がそのレーンとしても取れること（ハイハットを半開きで叩いたときの、HH と HHO のもう一方。
    /// 音源が開いたか閉じたかを決めたが、どちらのつもりかはわからない）。自分のレーンで取れる音符より
    /// 叩いた時刻に近ければ、`also` でだけ取れる音符を取る。
    ///
    /// [`Judge::set_retake`] なら、判定を待っている音符も、前の打撃より近ければ取り直す
    pub fn strike(&mut self, hit: Hit, also: Option<DrumLane>) -> Struck {
        let own = self.takeable(hit.ms, |g, l| g.accepts(hit.lane, l));
        let other = match also {
            Some(a) => self.takeable(hit.ms, |g, l| g.accepts(a, l) && !g.accepts(hit.lane, l)),
            None => Vec::new(),
        };
        self.take(hit, own, other)
    }

    /// 音の種類 `kinds` のパッド（スプラッシュに割り当てた追加のシンバルなど）で叩いた。その種類の音符だけを、
    /// どのレーンにあっても取る。`hit.lane` は何も取れなかったとき（空打ち）のレーン（[`Judge::kind_lane`]）。
    /// 1 枚のパッドにいくつもの種類を割り当てたら、そのどれの音符でも取る（同じ時刻にあればまとめて取る）
    pub fn strike_kinds(&mut self, hit: Hit, kinds: KindSet) -> Struck {
        let own = DrumLane::ALL
            .into_iter()
            .filter(|&lane| !self.is_auto(lane))
            .filter_map(|lane| {
                self.nearest_open_by(lane, hit.ms, |n| {
                    self.kinds
                        .get(&(n.wav, n.lane))
                        .is_some_and(|&k| kinds.contains(k))
                })
            })
            .collect();
        self.take(hit, own, Vec::new())
    }

    /// `own`（取れる音符）と `other`（[`Judge::strike`] の `also` でだけ取れる音符）から、叩いた時刻に近いほうを取る
    fn take(&mut self, hit: Hit, own: Vec<usize>, other: Vec<usize>) -> Struck {
        let id = self.next_id;
        self.next_id += 1;
        let earliest = |c: &[usize]| c.iter().map(|&i| self.notes[i].ms).min_by(f64::total_cmp);
        let near = |ms: f64| (ms - hit.ms).abs();
        let (mut chosen, at) = match (earliest(&own), earliest(&other)) {
            (Some(a), Some(b)) if near(b) < near(a) => (other, b),
            (Some(a), _) => (own, a),
            (None, Some(b)) => (other, b),
            (None, None) => {
                self.tally.stray += 1;
                return Struck {
                    id,
                    ..Struck::default()
                };
            }
        };
        chosen.retain(|&i| (self.notes[i].ms - at).abs() < 1e-6);
        chosen.sort_unstable();
        let mut out = Struck {
            id,
            ..Struck::default()
        };
        let mut holding = Vec::new();
        for i in chosen {
            let offset = hit.ms - self.notes[i].ms;
            let judgement = self
                .windows_for(self.notes[i].lane)
                .classify(offset)
                .unwrap_or(Judgement::Poor);
            if let Some(k) = self.held.iter().position(|h| h.event.note == i) {
                let old = self.held.remove(k);
                if !old.partial && !self.held.iter().any(|h| h.id == old.id) {
                    self.tally.stray += 1;
                    out.displaced.push((old.id, old.hit));
                }
            }
            let event = JudgeEvent {
                note: i,
                judgement,
                offset_ms: Some(offset),
                velocity: Some(hit.velocity),
            };
            self.done[i] = true;
            if self.retake && offset < 0.0 && matches!(judgement, Judgement::Good | Judgement::Poor)
            {
                holding.push(event);
            } else {
                self.tally.add(judgement);
                out.events.push(event);
            }
        }
        let partial = !out.events.is_empty();
        for event in holding {
            out.held.push(event.note);
            self.held.push(Held {
                event,
                hit,
                id,
                partial,
            });
        }
        out
    }

    /// 判定を待っている音符の数
    pub fn held_count(&self) -> usize {
        self.held.len()
    }

    /// 時刻 `now_ms` までに来た自動で叩くレーンの音符を PERFECT で取り、判定の幅を過ぎた音符を見逃しにする
    pub fn advance(&mut self, now_ms: f64) -> Vec<JudgeEvent> {
        let mut out = Vec::new();
        // 判定を待っている音符は、もっと近い打撃が来なくなったら決める
        let mut k = 0;
        while k < self.held.len() {
            let h = self.held[k];
            if h.deadline(self.notes[h.event.note].ms) <= now_ms {
                self.held.remove(k);
                for other in self.held.iter_mut().filter(|o| o.id == h.id) {
                    other.partial = true;
                }
                self.tally.add(h.event.judgement);
                out.push(h.event);
            } else {
                k += 1;
            }
        }
        if self.has_auto() {
            let mut i = self.first_open;
            while i < self.notes.len() && self.notes[i].ms <= now_ms {
                if !self.done[i] && self.is_auto(self.notes[i].lane) {
                    self.close(i, Judgement::Perfect);
                    out.push(JudgeEvent {
                        note: i,
                        judgement: Judgement::Perfect,
                        offset_ms: None,
                        velocity: None,
                    });
                }
                i += 1;
            }
        }
        // POOR の幅はレーンで違うことがある（ペダル）。狭いほうの幅を過ぎた音符まで見て、
        // その音符のレーンの幅を過ぎていれば見逃しにする
        let narrowest = self.windows.poor.min(self.pedal_windows.poor);
        let mut i = self.first_open;
        let mut first_open = None;
        while i < self.notes.len() && self.notes[i].ms + narrowest < now_ms {
            let n = &self.notes[i];
            if !self.done[i] && n.ms + self.windows_for(n.lane).poor < now_ms {
                self.close(i, Judgement::Miss);
                out.push(JudgeEvent {
                    note: i,
                    judgement: Judgement::Miss,
                    offset_ms: None,
                    velocity: None,
                });
            }
            if !self.done[i] && first_open.is_none() {
                first_open = Some(i);
            }
            i += 1;
        }
        self.first_open = first_open.unwrap_or(i);
        out
    }

    /// 曲の時刻 `ms` へ飛ぶ（早送り・巻き戻し。上流 `tJumpInSong`）。`ms` より前のまだ判定していない音符は
    /// 数えずに済んだことにし、`ms` から後の音符はもう一度叩けるようにする。集計はそのまま（飛んだプレイは記録しない）
    pub fn jump_to(&mut self, ms: f64) {
        let at = self.notes.partition_point(|n| n.ms < ms);
        for d in &mut self.done[..at] {
            *d = true;
        }
        for d in &mut self.done[at..] {
            *d = false;
        }
        self.held.clear();
        self.first_open = at;
    }

    fn close(&mut self, i: usize, j: Judgement) {
        self.done[i] = true;
        self.tally.add(j);
    }

    /// `lanes` に入る（自動で叩かない）レーンごとの、[`Judge::nearest_open`] の音符
    fn takeable(&self, ms: f64, lanes: impl Fn(&LaneGroups, DrumLane) -> bool) -> Vec<usize> {
        DrumLane::ALL
            .into_iter()
            .filter(|&lane| !self.is_auto(lane) && lanes(&self.groups, lane))
            .filter_map(|lane| self.nearest_open(lane, ms))
            .collect()
    }

    /// `lane` のまだ判定していない音符（判定を待っていて、前の打撃より近い音符も）のうち、
    /// 判定の幅の中で `ms` に一番近いもの
    fn nearest_open(&self, lane: DrumLane, ms: f64) -> Option<usize> {
        self.nearest_open_by(lane, ms, |_| true)
    }

    /// [`Judge::nearest_open`] のうち、`pick` に合う音符だけから探す
    fn nearest_open_by(
        &self,
        lane: DrumLane,
        ms: f64,
        pick: impl Fn(&DrumNote) -> bool,
    ) -> Option<usize> {
        let poor = self.windows_for(lane).poor;
        let lo = self.notes.partition_point(|n| n.ms < ms - poor);
        let hi = self.notes.partition_point(|n| n.ms <= ms + poor);
        (lo..hi)
            .filter(|&i| {
                let n = &self.notes[i];
                n.lane == lane && pick(n) && (!self.done[i] || self.retakable(i, ms))
            })
            .min_by(|&a, &b| {
                (self.notes[a].ms - ms)
                    .abs()
                    .total_cmp(&(self.notes[b].ms - ms).abs())
            })
    }

    /// 判定を待っている音符 `i` を、曲の時刻 `ms` の打撃で取り直せるか
    fn retakable(&self, i: usize, ms: f64) -> bool {
        self.held
            .iter()
            .any(|h| h.event.note == i && h.beaten_at(ms, self.notes[i].ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DrumLane::*;

    fn note(ms: f64, lane: DrumLane) -> DrumNote {
        DrumNote {
            ms,
            lane,
            wav: 1,
            at: dtx::NotePos::new(0, 0, 1),
            beat: 0.0,
        }
    }

    fn hit(ms: f64, lane: DrumLane) -> Hit {
        Hit {
            ms,
            lane,
            velocity: 100,
        }
    }

    fn judge(notes: Vec<DrumNote>) -> Judge {
        Judge::new(notes, HitWindows::default(), LaneGroups::default())
    }

    fn retaking(notes: Vec<DrumNote>) -> Judge {
        let mut j = judge(notes);
        j.set_retake(true);
        j
    }

    fn note_wav(ms: f64, lane: DrumLane, wav: u16) -> DrumNote {
        DrumNote {
            wav,
            ..note(ms, lane)
        }
    }

    #[test]
    fn a_kind_pad_takes_only_notes_of_its_kind_in_any_lane() {
        // CY のクラッシュ（1）、CY のスプラッシュ（2）、LC のスプラッシュ（2）
        let mut j = judge(vec![
            note_wav(0.0, CY, 1),
            note_wav(500.0, CY, 2),
            note_wav(1000.0, LC, 2),
        ]);
        j.set_kinds(HashMap::from([
            ((2, CY), SoundKind::Splash),
            ((2, LC), SoundKind::Splash),
        ]));
        assert_eq!(j.kind_of(1), Some(SoundKind::Splash));
        assert_eq!(j.kind_of(0), None);
        let splash = KindSet::one(SoundKind::Splash);
        let china = KindSet::one(SoundKind::China);
        assert_eq!(j.kind_lane(splash), Some(CY));
        assert_eq!(j.kind_lane(china), None);
        // スプラッシュのパッドでクラッシュは取れない
        let s = j.strike_kinds(hit(5.0, CY), splash);
        assert!(s.is_stray());
        assert_eq!(j.tally().stray, 1);
        // CY のスプラッシュも LC のスプラッシュも取れる
        let s = j.strike_kinds(hit(510.0, CY), splash);
        assert_eq!(s.took(), Some(1));
        let s = j.strike_kinds(hit(990.0, CY), splash);
        assert_eq!(s.took(), Some(2));
        assert_eq!(s.events[0].offset_ms, Some(-10.0));
        // チャイナのパッドでは取れない（もう残っていない）
        assert!(j.strike_kinds(hit(0.0, CY), china).is_stray());
    }

    #[test]
    fn one_pad_with_several_kinds_takes_any_of_them() {
        use SoundKind::*;
        // CY のクラッシュ（1）、CY のスプラッシュ（2）、LC のチャイナ（3）、HT のカウベル（4）
        let mut j = judge(vec![
            note_wav(0.0, CY, 1),
            note_wav(500.0, CY, 2),
            note_wav(1000.0, LC, 3),
            note_wav(1500.0, HT, 4),
            note_wav(1500.0, CY, 2),
        ]);
        j.set_kinds(HashMap::from([
            ((2, CY), Splash),
            ((3, LC), China),
            ((4, HT), Cowbell),
        ]));
        let pad: KindSet = [Splash, China, Cowbell].into_iter().collect();
        // スプラッシュが 2 つ、チャイナとカウベルが 1 つずつ。空打ちは CY に数える
        assert_eq!(j.kind_lane(pad), Some(CY));
        assert!(j.strike_kinds(hit(0.0, CY), pad).is_stray());
        assert_eq!(j.strike_kinds(hit(505.0, CY), pad).took(), Some(1));
        assert_eq!(j.strike_kinds(hit(995.0, CY), pad).took(), Some(2));
        // 同じ時刻のカウベルとスプラッシュは 1 回でまとめて取る
        let s = j.strike_kinds(hit(1500.0, CY), pad);
        assert_eq!(s.events.len(), 2);
        // 組に無い種類は取らない
        let mut j = judge(vec![note_wav(0.0, HT, 4)]);
        j.set_kinds(HashMap::from([((4, HT), Cowbell)]));
        assert!(
            j.strike_kinds(hit(0.0, CY), KindSet::one(Splash))
                .is_stray()
        );
    }

    #[test]
    fn the_lane_pad_still_takes_notes_of_a_kind() {
        let mut j = judge(vec![note_wav(0.0, CY, 1), note_wav(500.0, CY, 2)]);
        j.set_kinds(HashMap::from([((2, CY), SoundKind::Splash)]));
        assert_eq!(j.strike(hit(500.0, CY), None).took(), Some(1));
        assert_eq!(j.strike(hit(0.0, CY), None).took(), Some(0));
    }

    #[test]
    fn a_closer_hit_takes_back_a_note_hit_too_early() {
        // 左ペダルを踏んだときの弱い HH が 100ms 早く来て、本当の HH はちょうど
        let mut j = retaking(vec![note(0.0, HH), note(500.0, HH)]);
        let ghost = j.strike(hit(-100.0, HH), None);
        assert!(ghost.events.is_empty() && ghost.held == vec![0] && !ghost.is_stray());
        // 判定を待っている音符は叩いたものとして描かない
        assert!(j.is_done(0));
        assert!(j.advance(-50.0).is_empty());
        let real = j.strike(hit(3.0, HH), None);
        assert_eq!(real.events.len(), 1);
        assert_eq!(real.events[0].judgement, Judgement::Perfect);
        assert_eq!(real.displaced, vec![(ghost.id, hit(-100.0, HH))]);
        assert!(j.advance(1000.0).iter().all(|e| e.note == 1));
        let t = j.tally();
        assert_eq!((t.perfect, t.poor, t.miss, t.stray), (1, 0, 1, 1));
    }

    #[test]
    fn an_early_extra_hit_does_not_shift_the_following_notes() {
        // 16 分（100ms 間隔）の HH。弱い HH が 20ms 早く来て最初の音符を取ると、本当の打撃は次の音符を
        // 100ms 早い POOR で取ってしまう。次の本当の打撃がそれを取り直し、ずれは続かない
        let notes: Vec<DrumNote> = (0..4).map(|i| note(f64::from(i) * 100.0, HH)).collect();
        let mut j = retaking(notes);
        assert_eq!(
            j.strike(hit(-20.0, HH), None).events[0].judgement,
            Judgement::Perfect
        );
        let shifted = j.strike(hit(0.0, HH), None);
        assert_eq!(shifted.held, vec![1]);
        for ms in [100.0, 200.0, 300.0] {
            j.advance(ms);
            let s = j.strike(hit(ms, HH), None);
            assert_eq!(s.events[0].judgement, Judgement::Perfect, "{ms}");
        }
        j.advance(1000.0);
        let t = j.tally();
        assert_eq!((t.perfect, t.poor, t.stray), (4, 0, 1));
        assert_eq!(t.max_combo, 4);
    }

    #[test]
    fn a_held_note_is_judged_when_no_closer_hit_can_come() {
        let mut j = retaking(vec![note(0.0, SD)]);
        let early = j.strike(hit(-75.0, SD), None);
        assert_eq!(early.held, vec![0]);
        // 音符の時刻から同じずれ（75ms）だけ過ぎるまでは待つ
        assert!(j.advance(74.0).is_empty());
        let e = j.advance(75.0);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].judgement, Judgement::Good);
        assert_eq!(e[0].offset_ms, Some(-75.0));
        // もう取り直せない
        assert!(j.strike(hit(76.0, SD), None).is_stray());
        assert_eq!(j.tally().good, 1);
    }

    #[test]
    fn late_and_good_hits_are_judged_at_once() {
        // 遅い打撃より近い打撃は後から来ないので待たない。GREAT 以上も待たない
        let mut j = retaking(vec![note(0.0, SD), note(1000.0, SD)]);
        assert_eq!(
            j.strike(hit(100.0, SD), None).events[0].judgement,
            Judgement::Poor
        );
        assert_eq!(
            j.strike(hit(950.0, SD), None).events[0].judgement,
            Judgement::Great
        );
        // 待たない決まりなら、早すぎた POOR もすぐ決まる（上流と同じ）
        let mut j = judge(vec![note(0.0, SD)]);
        assert_eq!(
            j.strike(hit(-100.0, SD), None).events[0].judgement,
            Judgement::Poor
        );
        assert!(j.strike(hit(0.0, SD), None).is_stray());
    }

    #[test]
    fn a_half_open_hi_hat_can_take_either_hi_hat_lane() {
        // HHO のあとの HHC を、閉じ切る前に叩いた（音源は開いたノートを送る）
        let notes = vec![note(0.0, HHO), note(250.0, HH), note(500.0, HHO)];
        let mut j = judge(notes.clone());
        j.hit(hit(0.0, HHO));
        let s = j.strike(hit(255.0, HHO), Some(HH));
        assert_eq!(s.events[0].note, 1);
        // 自分のレーンの音符のほうが近ければ、そちらを取る
        let s = j.strike(hit(470.0, HH), Some(HHO));
        assert_eq!(s.events[0].note, 2);
        // 半開きでなければ叩き分ける
        let mut j = judge(notes);
        j.hit(hit(0.0, HHO));
        assert!(j.strike(hit(255.0, HHO), None).is_stray());
    }

    #[test]
    fn unjudged_notes_at_the_end_can_be_taken_back() {
        let mut j = judge(vec![note(0.0, SD), note(500.0, SD)]);
        let added = j.extend([note(1000.0, SD), note(1500.0, SD)]);
        assert_eq!(added, 2..4);
        j.hit(hit(0.0, SD));
        assert!(j.truncate(2));
        assert_eq!(j.notes().len(), 2);
        // 判定済みの音符があれば取り除かない
        assert!(!j.truncate(0));
        assert_eq!(j.notes().len(), 2);
        // 足し直せる
        assert_eq!(j.extend([note(1200.0, SD)]), 2..3);
        assert!(j.advance(2000.0).len() == 2);
    }

    #[test]
    fn judgement_names_round_trip() {
        for j in Judgement::ALL {
            assert_eq!(Judgement::from_name(j.name()), Some(j));
        }
        assert_eq!(Judgement::from_name("perfect"), None);
    }

    #[test]
    fn windows_match_upstream_defaults() {
        let w = HitWindows::default();
        assert_eq!(w.classify(0.0), Some(Judgement::Perfect));
        assert_eq!(w.classify(-34.0), Some(Judgement::Perfect));
        assert_eq!(w.classify(50.0), Some(Judgement::Great));
        assert_eq!(w.classify(-80.0), Some(Judgement::Good));
        assert_eq!(w.classify(117.0), Some(Judgement::Poor));
        assert_eq!(w.classify(118.0), None);
    }

    #[test]
    fn hit_takes_the_nearest_note_and_reports_offset() {
        let mut j = judge(vec![note(1000.0, SD), note(1500.0, SD)]);
        let ev = j.hit(hit(1490.0, SD));
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].note, 1);
        assert_eq!(ev[0].judgement, Judgement::Perfect);
        assert_eq!(ev[0].offset_ms, Some(-10.0));
        // 同じ音符は 2 回取れない
        assert!(j.hit(hit(1495.0, SD)).is_empty());
        assert_eq!(j.tally().stray, 1);
    }

    #[test]
    fn wrong_lane_does_not_count() {
        let mut j = judge(vec![note(1000.0, SD)]);
        assert!(j.hit(hit(1000.0, BD)).is_empty());
    }

    #[test]
    fn too_far_is_a_stray_hit() {
        let mut j = judge(vec![note(1000.0, SD)]);
        assert!(j.hit(hit(1200.0, SD)).is_empty());
        assert!(!j.is_done(0));
    }

    #[test]
    fn misses_after_poor_window() {
        let mut j = judge(vec![note(1000.0, SD), note(2000.0, BD)]);
        assert!(j.advance(1117.0).is_empty());
        let ev = j.advance(1118.0);
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].judgement, Judgement::Miss);
        assert_eq!(j.tally().miss, 1);
        assert_eq!(j.tally().combo, 0);
    }

    #[test]
    fn combo_and_max_combo() {
        let mut j = judge(vec![
            note(0.0, SD),
            note(500.0, SD),
            note(1000.0, SD),
            note(1500.0, SD),
        ]);
        j.hit(hit(0.0, SD));
        j.hit(hit(510.0, SD));
        j.hit(hit(1100.0, SD)); // Poor: コンボが切れる
        j.hit(hit(1500.0, SD));
        let t = j.tally();
        assert_eq!((t.perfect, t.poor, t.combo, t.max_combo), (3, 1, 1, 2));
    }

    #[test]
    fn simultaneous_notes_in_a_common_group_are_taken_together() {
        let groups = LaneGroups {
            hh: HhGroup::Common,
            ..Default::default()
        };
        let notes = vec![note(1000.0, HH), note(1000.0, LC), note(1000.0, HHO)];
        let mut j = Judge::new(notes, HitWindows::default(), groups);
        assert_eq!(j.hit(hit(1005.0, HH)).len(), 3);
    }

    #[test]
    fn common_group_takes_the_earliest_note() {
        let groups = LaneGroups {
            ft: FtGroup::Common,
            ..Default::default()
        };
        let mut j = Judge::new(
            vec![note(1000.0, LT), note(1060.0, FT)],
            HitWindows::default(),
            groups,
        );
        let ev = j.hit(hit(1050.0, FT));
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].note, 0);
        assert_eq!(ev[0].judgement, Judgement::Great);
    }

    #[test]
    fn separate_groups_fall_back_when_the_chart_lacks_a_lane() {
        // HHO も LC も無い譜面では、HH の叩き分けは意味が無いので共通になる
        let g = LaneGroups::default().effective_for(&[note(0.0, HH), note(0.0, CY)]);
        assert_eq!(g.hh, HhGroup::Common);
        assert_eq!(g.cy, CyGroup::Common);
        // HHO はあるが LC が無い
        let g = LaneGroups::default().effective_for(&[note(0.0, HHO), note(0.0, RD)]);
        assert_eq!(g.hh, HhGroup::HiHatOnly);
        assert_eq!(g.cy, CyGroup::Separate);
    }

    #[test]
    fn extended_notes_are_judged_like_the_first_ones() {
        let mut j = judge(vec![note(1000.0, SD)]);
        let added = j.extend(vec![note(2000.0, SD), note(2000.0, BD)]);
        assert_eq!(added, 1..3);
        assert_eq!(j.notes().len(), 3);
        // 足した周の頭を少し早く叩いても、足した音符に当たる
        let ev = j.hit(hit(1990.0, SD));
        assert_eq!(ev[0].note, 1);
        let ev = j.advance(2200.0);
        assert_eq!(ev.iter().map(|e| e.note).collect::<Vec<_>>(), vec![0, 2]);
    }

    #[test]
    fn groups_can_be_kept_as_given() {
        // 区間に HHO が無くても、曲全体で決めた叩き分けのままにする
        let j = Judge::with_groups(
            vec![note(0.0, HH)],
            HitWindows::default(),
            LaneGroups::default(),
        );
        assert_eq!(j.groups().hh, HhGroup::Separate);
    }

    #[test]
    fn auto_lanes_are_taken_on_time_and_not_by_hits() {
        let mut j = Judge::new(
            vec![note(1000.0, BD), note(1000.0, SD), note(1500.0, BD)],
            HitWindows::default(),
            LaneGroups::default(),
        );
        j.set_auto(&[BD]);
        assert!(j.is_auto(BD) && !j.is_auto(SD) && j.has_auto());
        // 叩いても自動のレーンの音符は取らない
        assert!(
            j.hit(Hit {
                ms: 1495.0,
                lane: BD,
                velocity: 100
            })
            .is_empty()
        );
        // 時刻が来たら PERFECT で取る（ずれは無し）。叩くレーンはそのまま
        assert!(j.advance(999.0).is_empty());
        let ev = j.advance(1000.0);
        assert_eq!(ev.len(), 1);
        assert_eq!(
            (ev[0].note, ev[0].judgement, ev[0].offset_ms),
            (0, Judgement::Perfect, None)
        );
        let ev = j.hit(Hit {
            ms: 1010.0,
            lane: SD,
            velocity: 100,
        });
        assert_eq!(ev[0].note, 1);
        let ev = j.advance(2000.0);
        assert_eq!(ev.iter().map(|e| e.note).collect::<Vec<_>>(), vec![2]);
        assert_eq!(j.tally().perfect, 3);
        assert_eq!(j.tally().miss, 0);
    }

    #[test]
    fn jumping_skips_or_reopens_notes() {
        let mut j = Judge::new(
            vec![note(1000.0, SD), note(2000.0, SD), note(3000.0, SD)],
            HitWindows::default(),
            LaneGroups::default(),
        );
        // 早送り: 飛ばした音符は見逃しにも数えない
        j.jump_to(2500.0);
        assert!(j.is_done(0) && j.is_done(1) && !j.is_done(2));
        assert!(j.advance(2600.0).is_empty());
        assert_eq!(j.tally().miss, 0);
        j.hit(Hit {
            ms: 3000.0,
            lane: SD,
            velocity: 100,
        });
        // 巻き戻し: 先の音符をもう一度叩ける
        j.jump_to(1500.0);
        assert!(j.is_done(0) && !j.is_done(1) && !j.is_done(2));
        assert_eq!(
            j.hit(Hit {
                ms: 2000.0,
                lane: SD,
                velocity: 100
            })[0]
                .note,
            1
        );
    }

    #[test]
    fn bd_groups() {
        let g = LaneGroups {
            bd: BdGroup::LeftPedalsCommon,
            ..Default::default()
        };
        assert!(g.accepts(LP, LBD));
        assert!(!g.accepts(BD, LP));
        let g = LaneGroups {
            bd: BdGroup::Common,
            ..Default::default()
        };
        assert!(g.accepts(LP, BD));
    }

    #[test]
    fn left_bass_falls_back_to_the_bass_drum_without_its_own_input() {
        let mut j = Judge::new(
            vec![note(1000.0, BD), note(1100.0, LBD), note(1200.0, LP)],
            HitWindows::default(),
            LaneGroups::default().for_inputs(false),
        );
        assert_eq!(j.groups().bd, BdGroup::BassDrumsCommon);
        let bd = |ms| Hit {
            ms,
            lane: BD,
            velocity: 100,
        };
        assert_eq!(j.hit(bd(1000.0))[0].note, 0);
        // 左バスドラムの音符をバスドラムで取れる。左ペダルの音符は取れない
        assert_eq!(j.hit(bd(1100.0))[0].note, 1);
        assert!(j.hit(bd(1200.0)).is_empty());
        // 左バスドラムの入力があれば、選んだ叩き分け（BD-0）のまま
        assert_eq!(LaneGroups::default().for_inputs(true).bd, BdGroup::Separate);
        // BD-2（左ペダルと共通）は選んだとおり
        let g = LaneGroups {
            bd: BdGroup::LeftPedalsCommon,
            ..Default::default()
        };
        assert_eq!(g.for_inputs(false), g);
    }

    #[test]
    fn pedals_use_their_own_windows() {
        let mut j = judge(vec![note(1000.0, SD), note(1000.0, BD), note(3000.0, BD)]);
        j.set_pedal_windows(HitWindows {
            perfect: 10.0,
            great: 20.0,
            good: 30.0,
            poor: 40.0,
        });
        assert_eq!(j.widest_poor(), 117.0);
        // 50 ms 遅れ: スネアは GREAT、バスドラムは幅の外で空打ち
        assert_eq!(j.hit(hit(1050.0, SD))[0].judgement, Judgement::Great);
        assert!(j.hit(hit(1050.0, BD)).is_empty());
        // バスドラムは 40 ms を過ぎたら見逃し（スネアの幅を待たない）
        let missed = j.advance(1041.0);
        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].note, 1);
        assert_eq!(j.hit(hit(3015.0, BD))[0].judgement, Judgement::Great);
    }

    #[test]
    fn narrow_pedal_window_does_not_skip_open_notes() {
        let mut j = judge(vec![note(1000.0, SD), note(1010.0, BD)]);
        j.set_pedal_windows(HitWindows {
            perfect: 10.0,
            great: 20.0,
            good: 30.0,
            poor: 40.0,
        });
        // バスドラムは見逃しになるが、スネアはまだ叩ける
        assert_eq!(j.advance(1060.0).len(), 1);
        assert_eq!(j.hit(hit(1100.0, SD))[0].judgement, Judgement::Poor);
        assert_eq!(j.advance(5000.0).len(), 0);
    }

    #[test]
    fn breaking_the_combo_keeps_the_counts() {
        let mut j = judge(vec![note(1000.0, SD), note(2000.0, SD)]);
        j.hit(hit(1000.0, SD));
        assert_eq!(j.tally().combo, 1);
        j.break_combo();
        j.hit(hit(2000.0, SD));
        let t = j.tally();
        assert_eq!((t.perfect, t.miss, t.combo, t.max_combo), (2, 0, 1, 1));
    }

    #[test]
    fn windows_are_put_in_order() {
        let w = HitWindows {
            perfect: 50.0,
            great: 40.0,
            good: 100.0,
            poor: 90.0,
        }
        .ordered();
        assert_eq!((w.great, w.good, w.poor), (50.0, 100.0, 100.0));
    }

    #[test]
    fn cymbal_free_joins_the_left_and_right_cymbals() {
        let mut g = LaneGroups {
            cymbal_free: true,
            ..Default::default()
        };
        assert!(g.accepts(CY, LC) && g.accepts(LC, CY));
        // ライドはシンバルの寄せ方に従う
        assert!(!g.accepts(LC, RD) && !g.accepts(RD, LC));
        g.cy = CyGroup::Common;
        assert!(g.accepts(LC, RD) && g.accepts(RD, CY));
        assert!(!LaneGroups::default().accepts(CY, LC));
    }
}
