//! 「叩いて確かめる」: 機種の表（[`engine::drum_models`]）のとおりのノート番号が届くかを、1 か所ずつ叩いてもらって確かめる。
//!
//! 実機で確かめていない機種（BETA）を持っている人に試してもらい、結果を送ってもらうためのもの。
//! パッドの場所と叩き方（ハイハットは開き具合も）ごとに 1 回ずつ叩いてもらい、最初に届いたノートを表と比べる。
//! ハイハットのペダルの値（CC 4）は、確かめている間に届いた幅を残す。

use std::time::{Duration, Instant};

use dtx::DrumLane;
use engine::drum_models::{DrumModel, Hh};
use engine::input::{Articulation, MidiMessage, Pad};
use i18n::{t, tf};

/// 1 か所を待つ時間（叩かなければ飛ばす）
pub const STEP_FOR: Duration = Duration::from_secs(8);
/// 次の場所に移ってすぐの打撃は受けない（前の場所を叩いた余韻やダブルトリガーを数えない）
const GUARD: Duration = Duration::from_millis(400);

/// 確かめる場所 1 つ（パッドと叩き方。表で同じ意味のノートが複数あれば、どれが届いても合っている）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub pad: Pad,
    pub articulation: Articulation,
    pub hh: Hh,
    /// 表のノート番号
    pub notes: Vec<u8>,
}

impl Step {
    /// 一覧に出す名前（`スネア（リム）`、`ハイハット（閉・エッジ）`）
    pub fn label(&self) -> String {
        let pad = pad_label(self.pad);
        if self.pad == Pad::HiHat {
            let state = match self.hh {
                Hh::Closed => t("Closed", "閉"),
                Hh::Half => t("Half-Open", "半開き"),
                Hh::Open => t("Open", "開"),
            };
            let art = articulation_label(self.articulation);
            return if i18n::is_ja() {
                format!("{pad}（{state}・{art}）")
            } else {
                format!("{pad} ({state}, {art})")
            };
        }
        if matches!(self.pad, Pad::Kick | Pad::LeftKick | Pad::HiHatPedal)
            || self.articulation == Articulation::Head
        {
            return pad.to_owned();
        }
        let art = articulation_label(self.articulation);
        if i18n::is_ja() {
            format!("{pad}（{art}）")
        } else {
            format!("{pad} ({art})")
        }
    }

    /// 譜面のレーン（配置図で光らせる所。AUX は無い）
    pub fn lane(&self) -> Option<DrumLane> {
        Some(match self.pad {
            Pad::Kick => DrumLane::BD,
            Pad::LeftKick => DrumLane::LBD,
            Pad::Snare => DrumLane::SD,
            Pad::Tom1 => DrumLane::HT,
            Pad::Tom2 => DrumLane::LT,
            Pad::Tom3 | Pad::Tom4 => DrumLane::FT,
            Pad::HiHat if self.hh == Hh::Closed => DrumLane::HH,
            Pad::HiHat => DrumLane::HHO,
            Pad::HiHatPedal => DrumLane::LP,
            Pad::Crash1 => DrumLane::LC,
            Pad::Crash2 => DrumLane::CY,
            Pad::Ride => DrumLane::RD,
            Pad::Aux => return None,
        })
    }

    /// 叩いてもらう文（`スネアのリムを叩いてください`）
    pub fn prompt(&self) -> String {
        let pad = pad_label(self.pad);
        let art = articulation_label(self.articulation);
        match self.pad {
            Pad::Kick | Pad::LeftKick | Pad::HiHatPedal => {
                tf!("Press the {pad}", "{pad}を踏んでください")
            }
            Pad::HiHat => match self.hh {
                Hh::Closed => tf!(
                    "Close the hi-hat and hit the {art}",
                    "ハイハットを閉じて、{art}を叩いてください"
                ),
                Hh::Half => tf!(
                    "Half-open the hi-hat and hit the {art}",
                    "ハイハットを半分開いて、{art}を叩いてください"
                ),
                Hh::Open => tf!(
                    "Open the hi-hat and hit the {art}",
                    "ハイハットを開いて、{art}を叩いてください"
                ),
            },
            _ if self.articulation == Articulation::Head => {
                tf!("Hit the {pad}", "{pad}を叩いてください")
            }
            _ => tf!("Hit the {pad} {art}", "{pad}の{art}を叩いてください"),
        }
    }
}

fn pad_label(pad: Pad) -> &'static str {
    match pad {
        Pad::Kick => t("Kick", "バスドラム"),
        Pad::LeftKick => t("Left Kick", "左のバスドラム"),
        Pad::Snare => t("Snare", "スネア"),
        Pad::Tom1 => t("Tom 1", "タム 1"),
        Pad::Tom2 => t("Tom 2", "タム 2"),
        Pad::Tom3 => t("Tom 3", "タム 3"),
        Pad::Tom4 => t("Tom 4", "タム 4"),
        Pad::HiHat => t("Hi-Hat", "ハイハット"),
        Pad::HiHatPedal => t("Hi-Hat Pedal", "ハイハットのペダル"),
        Pad::Crash1 => t("Crash 1", "クラッシュ 1"),
        Pad::Crash2 => t("Crash 2", "クラッシュ 2"),
        Pad::Ride => t("Ride", "ライド"),
        Pad::Aux => "AUX",
    }
}

fn articulation_label(a: Articulation) -> &'static str {
    match a {
        Articulation::Head => t("Head", "ヘッド"),
        Articulation::Rim => t("Rim", "リム"),
        Articulation::CrossStick => t("Cross Stick", "クロススティック"),
        Articulation::Bow => t("Bow", "ボウ"),
        Articulation::Edge => t("Edge", "エッジ"),
        Articulation::Bell => t("Bell", "ベル"),
    }
}

/// 叩いてもらう順（パッドの並び → ハイハットは閉・半開き・開 → 叩き方）
fn order(s: &Step) -> (usize, usize, usize) {
    let pad = [
        Pad::Kick,
        Pad::LeftKick,
        Pad::Snare,
        Pad::Tom1,
        Pad::Tom2,
        Pad::Tom3,
        Pad::Tom4,
        Pad::HiHat,
        Pad::HiHatPedal,
        Pad::Crash1,
        Pad::Crash2,
        Pad::Ride,
        Pad::Aux,
    ]
    .iter()
    .position(|&p| p == s.pad)
    .unwrap_or(usize::MAX);
    let hh = match s.hh {
        Hh::Closed => 0,
        Hh::Half => 1,
        Hh::Open => 2,
    };
    let art = Articulation::ALL
        .iter()
        .position(|&a| a == s.articulation)
        .unwrap_or(usize::MAX);
    (pad, hh, art)
}

/// 機種の表から、叩いてもらう場所を並べる
pub fn steps(model: &DrumModel) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    for z in model.zones {
        match out
            .iter_mut()
            .find(|s| s.pad == z.pad && s.articulation == z.articulation && s.hh == z.hh)
        {
            Some(s) => s.notes.push(z.note),
            None => out.push(Step {
                pad: z.pad,
                articulation: z.articulation,
                hh: z.hh,
                notes: vec![z.note],
            }),
        }
    }
    out.sort_by_key(order);
    out
}

/// 1 か所の結果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// 表のとおりのノートが届いた
    Match { note: u8, velocity: u8 },
    /// 表と違うノートが届いた
    Other { note: u8, velocity: u8 },
    /// 叩かなかった（飛ばした）
    Skipped,
}

/// 確かめているところと、その結果
#[derive(Debug, Clone)]
pub struct Check {
    /// MIDI のポートの何番目か
    pub port: usize,
    /// 機器の名前（OS が見せるポートの名前）
    pub device: String,
    pub model: &'static DrumModel,
    pub steps: Vec<Step>,
    /// 場所ごとに最初に届いたノートとベロシティ
    pub got: Vec<Option<(u8, u8)>>,
    /// 今の場所（`steps.len()` なら終わり）
    pub at: usize,
    /// 今の場所を待ち始めた時刻
    pub since: Instant,
    guard: Instant,
    /// 届いたハイハットのペダルの値の幅
    pub pedal: Option<(u8, u8)>,
}

impl Check {
    pub fn new(port: usize, device: &str, model: &'static DrumModel, now: Instant) -> Self {
        let steps = steps(model);
        Self {
            port,
            device: device.to_owned(),
            model,
            got: vec![None; steps.len()],
            steps,
            at: 0,
            since: now,
            guard: now + GUARD,
            pedal: None,
        }
    }

    /// まだ叩いてもらっている
    pub fn running(&self) -> bool {
        self.at < self.steps.len()
    }

    /// 今の場所
    pub fn step(&self) -> Option<&Step> {
        self.steps.get(self.at)
    }

    /// 届いたメッセージを受ける。次の場所へ進んだら true
    pub fn feed(&mut self, port: usize, msg: MidiMessage, now: Instant) -> bool {
        if port != self.port || !self.running() {
            return false;
        }
        match msg {
            MidiMessage::ControlChange {
                controller, value, ..
            } if controller == self.model.hh_pedal_cc => {
                self.pedal = Some(match self.pedal {
                    Some((lo, hi)) => (lo.min(value), hi.max(value)),
                    None => (value, value),
                });
                false
            }
            MidiMessage::NoteOn { note, velocity, .. } => {
                if now < self.guard {
                    return false;
                }
                let step = &self.steps[self.at];
                // ハイハットを開け閉めしながら叩くとき、先に届くペダルのノートは数えない
                let pedal_note = self
                    .model
                    .zone(note)
                    .is_some_and(|z| z.pad == Pad::HiHatPedal);
                if pedal_note && step.pad != Pad::HiHatPedal && !step.notes.contains(&note) {
                    return false;
                }
                self.got[self.at] = Some((note, velocity));
                self.next(now);
                true
            }
            _ => false,
        }
    }

    /// 今の場所を飛ばす
    pub fn skip(&mut self, now: Instant) {
        if self.running() {
            self.next(now);
        }
    }

    /// 待つ時間を過ぎたら飛ばす。飛ばしたら true
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.running() && now.duration_since(self.since) >= STEP_FOR {
            self.next(now);
            return true;
        }
        false
    }

    fn next(&mut self, now: Instant) {
        self.at += 1;
        self.since = now;
        self.guard = now + GUARD;
    }

    /// 場所 `i` の結果
    pub fn outcome(&self, i: usize) -> Outcome {
        match (self.got.get(i).copied().flatten(), self.steps.get(i)) {
            (Some((note, velocity)), Some(s)) if s.notes.contains(&note) => {
                Outcome::Match { note, velocity }
            }
            (Some((note, velocity)), _) => Outcome::Other { note, velocity },
            _ => Outcome::Skipped,
        }
    }

    /// 表のとおりだった数、叩いた数、飛ばした数
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut ok = 0;
        let mut hit = 0;
        for i in 0..self.steps.len() {
            match self.outcome(i) {
                Outcome::Match { .. } => {
                    ok += 1;
                    hit += 1;
                }
                Outcome::Other { .. } => hit += 1,
                Outcome::Skipped => {}
            }
        }
        (ok, hit, self.steps.len() - hit)
    }

    /// 送る結果の本文（英語。読むのは開発者。フォルダの場所や PC の名前は入れない）
    pub fn report(&self) -> String {
        let (ok, hit, skipped) = self.counts();
        let mut lines = vec![
            format!("model: {} ({})", self.model.key, self.model.label()),
            format!("match: {ok} / {hit} hit, {skipped} skipped"),
        ];
        for (i, s) in self.steps.iter().enumerate() {
            let expected = notes_text(&s.notes);
            let state = match s.hh {
                Hh::Closed if s.pad == Pad::HiHat => " closed",
                Hh::Closed => "",
                Hh::Half => " half",
                Hh::Open => " open",
            };
            let what = format!("{:?}{state} {:?}", s.pad, s.articulation);
            let line = match self.outcome(i) {
                Outcome::Match { note, velocity } => {
                    format!("OK {what}: {note} (v{velocity})")
                }
                Outcome::Other { note, velocity } => {
                    format!("NG {what}: got {note} (v{velocity}), expected {expected}")
                }
                Outcome::Skipped => format!("-- {what}: skipped, expected {expected}"),
            };
            lines.push(line);
        }
        lines.push(match self.pedal {
            Some((lo, hi)) => format!("hh pedal cc{}: {lo}-{hi}", self.model.hh_pedal_cc),
            None => format!("hh pedal cc{}: none", self.model.hh_pedal_cc),
        });
        lines.join("\n")
    }
}

/// 結果を受ける Google フォーム。項目の番号（`entry.…`）は、フォームの「事前入力した URL を取得」で分かる。
/// 送られた結果は、フォームにつないだスプレッドシートに並ぶ
struct Form {
    /// `https://docs.google.com/forms/d/e/…/viewform`
    url: &'static str,
    model: &'static str,
    device: &'static str,
    result: &'static str,
    version: &'static str,
}

/// 「DTXManiaST Drum Model Check / 電子ドラムの機種の確認」（2026-12-03 に作ったもの。ログイン不要、メールは集めない）
const FORM: Form = Form {
    url: "https://docs.google.com/forms/d/e/1FAIpQLSd0Bc7AMTZj8KlDstFGCym9V1l1fntR7OozcZV0K-81-tW7Ww/viewform",
    model: "entry.353056870",
    device: "entry.1588622822",
    result: "entry.1099686942",
    version: "entry.1529531487",
};

/// 結果を入れたフォームの URL
pub fn form_url(check: &Check) -> String {
    prefilled(&FORM, check)
}

fn prefilled(f: &Form, check: &Check) -> String {
    let fields = [
        (f.model, check.model.label()),
        (f.device, check.device.clone()),
        (f.result, check.report()),
        (f.version, app_version()),
    ];
    let mut url = format!("{}?usp=pp_url", f.url);
    for (entry, value) in fields {
        url.push_str(&format!("&{entry}={}", crate::dev_report::encode(&value)));
    }
    url
}

/// 送るアプリのバージョンと OS（`0.16.0 (windows)`）
pub fn app_version() -> String {
    format!("{} ({})", crate::version::current(), std::env::consts::OS)
}

/// `38 / 31`
pub fn notes_text(notes: &[u8]) -> String {
    notes
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::drum_models::{ROLAND_TD17, YAMAHA_DTX502};

    fn on(note: u8) -> MidiMessage {
        MidiMessage::NoteOn {
            channel: 9,
            note,
            velocity: 90,
        }
    }

    #[test]
    fn steps_follow_the_kit_and_merge_same_meaning_notes() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let s = steps(&YAMAHA_DTX502);
        assert_eq!(s[0].label(), "バスドラム");
        assert_eq!(s[1].label(), "左のバスドラム");
        // 響き線を切ったスネアも同じ「スネア」
        assert_eq!(s[2].label(), "スネア");
        assert_eq!(s[2].notes, [38, 31]);
        assert_eq!(s[2].prompt(), "スネアを叩いてください");
        let hh: Vec<String> = s
            .iter()
            .filter(|s| s.pad == Pad::HiHat)
            .map(Step::label)
            .collect();
        assert_eq!(
            hh,
            [
                "ハイハット（閉・ボウ）",
                "ハイハット（閉・エッジ）",
                "ハイハット（閉・ベル）",
                "ハイハット（開・ボウ）",
                "ハイハット（開・エッジ）",
                "ハイハット（開・ベル）",
            ]
        );
        let rim = s
            .iter()
            .find(|s| s.pad == Pad::Snare && s.articulation == Articulation::Rim)
            .unwrap();
        assert_eq!(rim.prompt(), "スネアのリムを叩いてください");
        let pedal = s.iter().find(|s| s.pad == Pad::HiHatPedal).unwrap();
        assert_eq!(pedal.notes, [44, 83]);
        assert_eq!(pedal.prompt(), "ハイハットのペダルを踏んでください");
    }

    #[test]
    fn hits_are_compared_with_the_table() {
        let t0 = Instant::now();
        let mut c = Check::new(1, "TD-17", &ROLAND_TD17, t0);
        let n = c.steps.len();
        // 別のポートと、移ってすぐの打撃は受けない
        assert!(!c.feed(0, on(36), t0 + GUARD));
        assert!(!c.feed(1, on(36), t0));
        // キックは表のとおり
        let mut now = t0 + GUARD;
        assert!(c.feed(1, on(36), now));
        assert_eq!(
            c.outcome(0),
            Outcome::Match {
                note: 36,
                velocity: 90
            }
        );
        // スネアのヘッドに 40 が届いた
        now += GUARD;
        assert!(c.feed(1, on(40), now));
        assert_eq!(
            c.outcome(1),
            Outcome::Other {
                note: 40,
                velocity: 90
            }
        );
        // 叩かずに待つと飛ばす
        assert!(!c.tick(now + STEP_FOR / 2));
        assert!(c.tick(now + STEP_FOR));
        assert_eq!(c.outcome(2), Outcome::Skipped);
        // ハイハットの場所では、ペダルのノート（44）は数えない。ペダルの値の幅は残す
        while c.step().is_some_and(|s| s.pad != Pad::HiHat) {
            c.skip(now);
        }
        now += GUARD * 2;
        let cc = |value| MidiMessage::ControlChange {
            channel: 9,
            controller: 4,
            value,
        };
        assert!(!c.feed(1, cc(90), now));
        assert!(!c.feed(1, on(44), now));
        assert!(!c.feed(1, cc(0), now));
        assert!(c.feed(1, on(42), now));
        assert_eq!(c.pedal, Some((0, 90)));
        while c.running() {
            c.skip(now);
        }
        assert_eq!(c.counts(), (2, 3, n - 3));
        let report = c.report();
        assert!(report.starts_with("model: roland-td17 (Roland TD-17)\nmatch: 2 / 3 hit"));
        assert!(report.contains("OK Kick Head: 36 (v90)"));
        assert!(report.contains("NG Snare Head: got 40 (v90), expected 38"));
        assert!(report.contains("OK HiHat closed Bow: 42 (v90)"));
        assert!(report.ends_with("hh pedal cc4: 0-90"));
        let form = Form {
            url: "https://docs.google.com/forms/d/e/x/viewform",
            model: "entry.1",
            device: "entry.2",
            result: "entry.3",
            version: "entry.4",
        };
        let url = prefilled(&form, &c);
        assert!(url.starts_with(
            "https://docs.google.com/forms/d/e/x/viewform?usp=pp_url&entry.1=Roland%20TD-17&entry.2=TD-17&entry.3=model%3A%20roland-td17"
        ));
        assert!(url.contains("&entry.4="));
        // 本物のフォームの URL も、4 つの欄を入れた形
        let url = form_url(&c);
        assert!(url.starts_with("https://docs.google.com/forms/d/e/"));
        assert!(url.contains("/viewform?usp=pp_url&entry.353056870=Roland%20TD-17&"));
        assert_eq!(url.matches("&entry.").count(), 4);
    }
}
