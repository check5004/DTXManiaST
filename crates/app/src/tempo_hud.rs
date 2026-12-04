//! 曲中のテンポの変化の知らせ（演奏画面と練習に重ねる）。
//!
//! 2026-12-04 ユーザー「いきなり無言で変わってもわからん。最初はただなぞにミス増えるってなる」。
//! 知らせる変化は [`dtx::TempoGuide`] が選ぶ（小さな揺れ・一瞬の変化・書き方だけの倍半分は知らせない）。
//!
//! - 変わり目の小節線を、速くなるならオレンジ、遅くなるなら青にし、札（「▲ テンポアップ 172 → 196」）を付けて
//!   音符と一緒に流す。だんだん変わる所は、変わり始めから変わり終わりまでを薄い帯にする
//! - 変わる 2 小節（8 拍）前から、レーンの上の端に 1 行の予告と残りの拍の点を出す。点は 1 拍ごとに消える
//! - 変わったら新しいテンポを 1 小節（4 拍）出して消す
//!
//! 練習では、数字は実際に鳴るテンポ（周の速度を掛ける）。周の切れ目で区間の頭に戻るときにテンポが違えば、そこも知らせる。

use egui::Color32;
use i18n::t;

use crate::game::Play;
use crate::gfx::Canvas;
use crate::gfx::Gfx;
use crate::practice_hud::{Align, bold, dot, put, round_fill};

/// 速くなる・遅くなるの色
pub const UP_COLOR: Color32 = Color32::from_rgb(0xFF, 0x80, 0x40);
pub const DOWN_COLOR: Color32 = Color32::from_rgb(0x5A, 0xB4, 0xFF);

/// 予告を出し始める、変わり目までの拍（4/4 の 2 小節）
pub const NOTICE_BEATS: f64 = 8.0;
/// 変わったあと新しいテンポを出す拍
const AFTER_BEATS: f64 = 4.0;
/// 予告の帯の高さと、チップが出てくる側の端からの間
const BANNER_H: f32 = 44.0;
const BANNER_GAP: f32 = 8.0;

/// 画面の時刻で並べた知らせ 1 つ（練習なら周の実時間と、速度を掛けたテンポ）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub ms: f64,
    pub end_ms: f64,
    pub from: f64,
    pub to: f64,
    /// 練習の周の切れ目（区間の頭に戻る所）
    pub seam: bool,
}

impl Shown {
    fn faster(&self) -> bool {
        self.to > self.from
    }

    fn gradual(&self) -> bool {
        self.end_ms > self.ms
    }

    fn color(&self) -> Color32 {
        if self.faster() { UP_COLOR } else { DOWN_COLOR }
    }

    /// 「テンポアップ」「だんだん遅く」など
    fn word(&self) -> &'static str {
        match (self.gradual(), self.faster()) {
            (false, true) => t("Tempo Up", "テンポアップ"),
            (false, false) => t("Tempo Down", "テンポダウン"),
            (true, true) => t("Speeding Up", "だんだん速く"),
            (true, false) => t("Slowing Down", "だんだん遅く"),
        }
    }

    fn numbers(&self) -> String {
        format!("{} → {}", self.from.round(), self.to.round())
    }
}

/// 画面の時刻 `[from_ms, to_ms]` にかかる知らせ（時刻の順）
pub fn shown(play: &Play, from_ms: f64, to_ms: f64) -> Vec<Shown> {
    let guide = &play.tempo_guide;
    let Some(p) = &play.practice else {
        return guide
            .cues
            .iter()
            .filter(|c| c.end_ms >= from_ms && c.ms <= to_ms)
            .map(|c| Shown {
                ms: c.ms,
                end_ms: c.end_ms,
                from: c.from,
                to: c.to,
                seam: false,
            })
            .collect();
    };
    let mut out = Vec::new();
    for (i, lap) in p.laps.iter().enumerate() {
        let plan = &lap.plan;
        let audio = plan.audio;
        let end = plan.real_ms(audio.to_ms);
        if end < from_ms || audio.at_ms > to_ms {
            continue;
        }
        // 区間の頭に戻る所：前の周の終わりとこの周の頭で、譜面のテンポが違えば知らせる
        // （速度だけが変わるのは段階アップで、練習の知らせが出す）
        if let Some(prev) = i.checked_sub(1).and_then(|j| p.laps.get(j)) {
            let a = guide.bpm_at(prev.plan.audio.to_ms - 1.0);
            let b = guide.bpm_at(audio.from_ms);
            if dtx::TempoGuide::noticeable(a, b) {
                out.push(Shown {
                    ms: audio.at_ms,
                    end_ms: audio.at_ms,
                    from: a * prev.plan.speed,
                    to: b * plan.speed,
                    seam: true,
                });
            }
        }
        // 周の頭ちょうどの変化は、前の周（または何も鳴っていない所）からの変化なので、上の切れ目で見る
        for c in guide
            .cues
            .iter()
            .filter(|c| c.ms > audio.from_ms + 1e-6 && c.ms < audio.to_ms)
        {
            out.push(Shown {
                ms: plan.real_ms(c.ms),
                end_ms: plan.real_ms(c.end_ms.min(audio.to_ms)),
                from: c.from * plan.speed,
                to: c.to * plan.speed,
                seam: false,
            });
        }
    }
    out.retain(|s| s.end_ms >= from_ms && s.ms <= to_ms);
    out
}

/// 譜面の向きと場所
#[derive(Debug, Clone, Copy)]
pub struct Lanes {
    pub x: f32,
    pub w: f32,
    pub judge_y: f32,
    pub reverse: bool,
    pub px_per_ms: f32,
    /// 判定の線からどこまで先を描くか（ドット）
    pub ahead_px: f32,
}

impl Lanes {
    /// 判定の線から `ms` 先の y
    fn y(&self, ms: f64) -> f32 {
        let d = ms as f32 * self.px_per_ms;
        if self.reverse {
            self.judge_y + d
        } else {
            self.judge_y - d
        }
    }

    /// 1 から見て、まだ来ていない側の向き（ふつうは上 = -1）
    fn ahead_dir(&self) -> f32 {
        if self.reverse { 1.0 } else { -1.0 }
    }
}

/// ▲ か ▼（`cx, cy` が真ん中、`r` が半分の大きさ）
fn arrow(c: &Canvas, cx: f32, cy: f32, r: f32, up: bool, color: Color32) {
    let (tip, base) = if up {
        (cy - r, cy + r * 0.8)
    } else {
        (cy + r, cy - r * 0.8)
    };
    c.quad(
        [(cx, tip), (cx + r, base), (cx - r, base), (cx - r, base)],
        color,
    );
}

/// 変わり目の線と札（レーンの上。チップより先に描き、音符は上に重なる）
pub fn draw_marks(c: &Canvas, g: &mut Gfx, play: &Play, now_ms: f64, ln: Lanes) {
    let ahead_ms = f64::from(ln.ahead_px / ln.px_per_ms.max(0.001));
    for s in shown(play, now_ms, now_ms + ahead_ms) {
        let color = s.color();
        let dir = ln.ahead_dir();
        let clamp = |ms: f64| ms.clamp(now_ms, now_ms + ahead_ms);
        // だんだん変わる所は、変わり始めから変わり終わりまでを薄い帯に
        if s.gradual() {
            let (y0, y1) = (ln.y(clamp(s.ms) - now_ms), ln.y(clamp(s.end_ms) - now_ms));
            let (top, h) = (y0.min(y1), (y0 - y1).abs());
            c.fill(ln.x, top, ln.w, h, color.gamma_multiply(0.14));
            if s.end_ms <= now_ms + ahead_ms {
                c.fill(ln.x, y1 - 1.0, ln.w, 2.0, color.gamma_multiply(0.8));
            }
        }
        if s.ms < now_ms || s.ms > now_ms + ahead_ms {
            continue;
        }
        let y = ln.y(s.ms - now_ms);
        // まだ来ていない側に少し光をにじませる
        for i in 0..12 {
            let a = 0.35 * (1.0 - i as f32 / 12.0).powi(2);
            c.fill(
                ln.x,
                y + dir * (2.0 + i as f32),
                ln.w,
                1.0,
                color.gamma_multiply(a),
            );
        }
        c.fill(ln.x, y - 1.5, ln.w, 3.0, color);
        // 札は線の、まだ来ていない側に。周の切れ目は「2 周目」の文字の右に
        let x = ln.x + if s.seam { 76.0 } else { 4.0 };
        tag(c, g, x, y, dir, &s);
    }
}

/// 線に付ける札（「▲ テンポアップ 172 → 196」）
fn tag(c: &Canvas, g: &mut Gfx, x: f32, line_y: f32, dir: f32, s: &Shown) {
    let style = bold(14.0, Color32::WHITE);
    let text = format!("{}  {}", s.word(), s.numbers());
    let Some(tx) = g.texts.get(&text, &style) else {
        return;
    };
    let (w, h) = (tx.w + 30.0, tx.h + 4.0);
    let y = if dir < 0.0 {
        line_y - 3.0 - h
    } else {
        line_y + 3.0
    };
    round_fill(c, (x, y, w, h), 4.0, s.color().gamma_multiply(0.92));
    arrow(c, x + 11.0, y + h / 2.0, 5.5, s.faster(), Color32::WHITE);
    tx.draw(c, x + 22.0, y + 2.0, 1.0, 1.0);
}

/// 予告の帯（変わる 2 小節前から）と、変わった直後の新しいテンポ
pub fn draw_banner(c: &Canvas, g: &mut Gfx, play: &Play, now_ms: f64, ln: Lanes) {
    const LOOK_MS: f64 = 20_000.0;
    let list = shown(play, now_ms - LOOK_MS, now_ms + LOOK_MS);
    let top = if ln.reverse {
        720.0 - BANNER_GAP - BANNER_H
    } else {
        BANNER_GAP
    };
    // 次の変わり目まで 8 拍を切ったら、予告と残りの拍
    if let Some(s) = list.iter().find(|s| s.ms > now_ms) {
        let left = (s.ms - now_ms) * s.from / 60_000.0;
        if left <= NOTICE_BEATS {
            let lit = (left - 1e-6).ceil().clamp(1.0, NOTICE_BEATS) as usize;
            countdown(c, g, ln, top, s, lit);
            return;
        }
    }
    // だんだん変わっている間
    if let Some(s) = list.iter().find(|s| s.ms <= now_ms && now_ms < s.end_ms) {
        frame(c, ln, top, s.color(), 1.0);
        let style = bold(20.0, s.color());
        let text = format!("{}  {}", s.word(), s.numbers());
        let w = g.texts.get(&text, &style).map_or(0.0, |t| t.w) + 26.0;
        let x = ln.x + (ln.w - w) / 2.0;
        arrow(c, x + 9.0, top + BANNER_H / 2.0, 9.0, s.faster(), s.color());
        put_mid(c, g, &text, &style, x + 26.0, top, ln.w);
        return;
    }
    // 変わったら 4 拍のあいだ新しいテンポ（最後の 1 拍で消える）
    if let Some(s) = list.iter().rev().find(|s| s.end_ms <= now_ms) {
        let beats = (now_ms - s.end_ms) * s.to / 60_000.0;
        if beats < AFTER_BEATS {
            let alpha = (AFTER_BEATS - beats).clamp(0.0, 1.0) as f32;
            frame(c, ln, top, s.color(), alpha);
            let num = format!("{}", s.to.round());
            let big = bold(30.0, s.color());
            let small = bold(16.0, Color32::WHITE);
            let nw = g.texts.get(&num, &big).map_or(0.0, |t| t.w);
            let bw = g.texts.get("BPM", &small).map_or(0.0, |t| t.w);
            let w = 30.0 + nw + 8.0 + bw;
            let x = ln.x + (ln.w - w) / 2.0;
            let cy = top + BANNER_H / 2.0;
            arrow(
                c,
                x + 10.0,
                cy,
                10.0,
                s.faster(),
                s.color().gamma_multiply(alpha),
            );
            if let Some(tx) = g.texts.get(&num, &big) {
                tx.draw(c, x + 28.0, cy - tx.h / 2.0, 1.0, alpha);
            }
            if let Some(tx) = g.texts.get("BPM", &small) {
                tx.draw(c, x + 28.0 + nw + 8.0, cy - tx.h / 2.0 + 4.0, 1.0, alpha);
            }
        }
    }
}

/// 帯の地（練習の知らせと同じく、黒い地に上下の色の線。下の音符が透けるよう薄め）
fn frame(c: &Canvas, ln: Lanes, top: f32, color: Color32, alpha: f32) {
    c.fill(
        ln.x,
        top,
        ln.w,
        BANNER_H,
        Color32::from_black_alpha(185).gamma_multiply(alpha),
    );
    c.fill(ln.x, top, ln.w, 2.0, color.gamma_multiply(alpha));
    c.fill(
        ln.x,
        top + BANNER_H - 2.0,
        ln.w,
        2.0,
        color.gamma_multiply(alpha),
    );
}

/// 帯の縦の真ん中に文字を置く
fn put_mid(
    c: &Canvas,
    g: &mut Gfx,
    text: &str,
    style: &crate::text::Style,
    x: f32,
    top: f32,
    max_w: f32,
) -> f32 {
    let h = g.texts.get(text, style).map_or(0.0, |t| t.h);
    put(
        c,
        g,
        text,
        style,
        x,
        top + (BANNER_H - h) / 2.0,
        Align::Left,
        max_w,
        1.0,
    )
}

/// 「▲ テンポアップ 172 → 196 ○○●●●●●●」。点は残りの拍（`lit` 個）を右に寄せて光らせる
fn countdown(c: &Canvas, g: &mut Gfx, ln: Lanes, top: f32, s: &Shown, lit: usize) {
    let color = s.color();
    frame(c, ln, top, color, 1.0);
    let word_style = bold(18.0, color);
    let num_style = bold(21.0, Color32::WHITE);
    let word = s.word();
    let nums = s.numbers();
    let ww = g.texts.get(word, &word_style).map_or(0.0, |t| t.w);
    let nw = g.texts.get(&nums, &num_style).map_or(0.0, |t| t.w);
    const R: f32 = 5.5;
    const STEP: f32 = 18.0;
    let n = NOTICE_BEATS as usize;
    let dots_w = STEP * (n - 1) as f32 + 2.0 * R;
    let w = 22.0 + ww + 10.0 + nw + 20.0 + dots_w;
    let mut x = ln.x + (ln.w - w) / 2.0;
    let cy = top + BANNER_H / 2.0;
    arrow(c, x + 8.0, cy, 8.0, s.faster(), color);
    x += 22.0;
    x += put_mid(c, g, word, &word_style, x, top, ln.w) + 10.0;
    x += put_mid(c, g, &nums, &num_style, x, top, ln.w) + 20.0 + R;
    for i in 0..n {
        let on = i >= n - lit;
        let px = x + i as f32 * STEP;
        if on {
            dot(c, px, cy, R, color, color);
        } else {
            dot(c, px, cy, R, Color32::TRANSPARENT, Color32::from_gray(130));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Rules;
    use crate::practice::PracticeOptions;
    use engine::practice::{Section, SpeedPlan};

    /// BPM 120（1 小節 2000ms）、小節 4 の頭で 150 に。小節 0〜7 に 4 分の BD
    const TEXT: &str = "#BPM 120\n#BPM01 150\n#00408: 01\n\
        #00013: 01010101\n#00113: 01010101\n#00213: 01010101\n#00313: 01010101\n\
        #00413: 01010101\n#00513: 01010101\n#00613: 01010101\n#00713: 01010101\n";

    fn write(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("nxt-{name}-{}.dtx", std::process::id()));
        std::fs::write(&path, TEXT).unwrap();
        path
    }

    #[test]
    fn plain_play_shows_chart_cues() {
        let path = write("tempo-hud-play");
        let play = Play::load(&path, 0.0, false, &Rules::default());
        std::fs::remove_file(&path).unwrap();
        let p = play.unwrap();
        let s = shown(&p, 0.0, 20_000.0);
        assert_eq!(s.len(), 1);
        assert!((s[0].ms - 8000.0).abs() < 1e-6);
        assert_eq!((s[0].from, s[0].to), (120.0, 150.0));
        assert!(!s[0].seam);
        // 窓の外なら出さない
        assert!(shown(&p, 9000.0, 20_000.0).is_empty());
        assert!(shown(&p, 0.0, 7000.0).is_empty());
    }

    /// `section` を 80% で練習し、2 周目まで並べる
    fn practice(name: &str, section: Section) -> Play {
        let path = write(name);
        let options = PracticeOptions {
            section,
            style: Default::default(),
            rule: Default::default(),
            speed: SpeedPlan::Fixed(80),
            pitch: Default::default(),
            metronome: true,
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
        let mut p = play.unwrap();
        // 2 周目を並べる（演奏中は `Play::update` が並べる）
        if let Some(pr) = p.practice.as_mut()
            && pr.laps.len() < 2
        {
            let (lap, notes) = pr.next_lap(80, f64::MIN);
            let start = p.judge.notes().len();
            pr.push_lap(lap, start..start + notes.len());
        }
        assert!(p.practice.as_ref().unwrap().laps.len() >= 2);
        p
    }

    #[test]
    fn practice_shows_heard_tempo_and_the_seam() {
        // 小節 3〜4 を 80% で。小節 4 の頭で 120 → 150（鳴るのは 96 → 120）、
        // 周の切れ目で小節 3 の頭に戻ると 150 → 120（鳴るのは 120 → 96）
        let p = practice("tempo-hud-practice", Section::new(3, 4));
        let laps = &p.practice.as_ref().unwrap().laps;
        let s = shown(&p, f64::MIN, f64::MAX);
        let first = s.iter().find(|s| !s.seam).unwrap();
        assert!((first.ms - laps[0].plan.real_ms(8000.0)).abs() < 1e-6);
        assert!((first.from - 96.0).abs() < 1e-6 && (first.to - 120.0).abs() < 1e-6);
        let seam = s.iter().find(|s| s.seam).unwrap();
        assert!((seam.ms - laps[1].plan.audio.at_ms).abs() < 1e-6);
        assert!((seam.from - 120.0).abs() < 1e-6 && (seam.to - 96.0).abs() < 1e-6);
    }

    #[test]
    fn a_section_starting_at_the_change_tells_it_only_after_the_run_up() {
        // 小節 4〜5（頭で 150 に変わる）。1 周目は助走（小節 3、120）から変わるので知らせる。
        // 2 周目からは 150 のまま回るので知らせない
        let p = practice("tempo-hud-practice-head", Section::new(4, 5));
        let s = shown(&p, f64::MIN, f64::MAX);
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(!s[0].seam);
        assert!((s[0].to - 120.0).abs() < 1e-6);
    }
}
