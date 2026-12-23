//! 曲中のテンポの変化の知らせ（演奏画面と練習）。
//!
//! 2026-12-04 ユーザー「いきなり無言で変わってもわからん。最初はただなぞにミス増えるってなる」。
//! 知らせる変化は [`dtx::TempoGuide`] が選ぶ（小さな揺れ・一瞬の変化・書き方だけの倍半分は知らせない）。
//!
//! レーンの上には札も帯も重ねない（2026-12-05 ユーザー「譜面領域の邪魔すぎる」。音符が隠れる）。
//! レーンのすぐ下や横にも足さない（ずれのバーを左に移したときと同じ）。
//!
//! - 変わり目の小節線だけ、速くなるならオレンジ、遅くなるなら青にする。太さは小節線と同じ 2 ドットで、
//!   チップより先に描く（音符が上に重なる）。だんだん変わる所は、変わり始めと変わり終わりの線
//! - 左の列（ずれのバーと成績の板の間）に今の BPM。変わる 2 小節（8 拍）前から、次の BPM と残りの拍の点。
//!   変わったら 4 拍のあいだ新しい数字を色付きで出す
//! - 練習は左の列が練習の欄でふさがっているので、右の練習の欄の上の方に同じものを 1 行で出す
//!
//! 練習では、数字は実際に鳴るテンポ（周の速度を掛ける）。周の切れ目で区間の頭に戻るときにテンポが違えば、そこも知らせる。

use egui::Color32;
use i18n::{t, tf};

use crate::game::Play;
use crate::gfx::Canvas;
use crate::gfx::Gfx;
use crate::practice_hud::{Align, bold, dot, put_mid};
use crate::settings_ui as ui;

/// 速くなる・遅くなるの色
pub const UP_COLOR: Color32 = Color32::from_rgb(0xFF, 0x80, 0x40);
pub const DOWN_COLOR: Color32 = Color32::from_rgb(0x5A, 0xB4, 0xFF);
/// 「BPM」の見出しの色（スコアの見出しの緑に寄せる）
const LABEL_COLOR: Color32 = Color32::from_rgb(150, 235, 90);

/// 予告を出し始める、変わり目までの拍（4/4 の 2 小節）
pub const NOTICE_BEATS: f64 = 8.0;
/// 変わったあと新しいテンポを色付きで出す拍
const AFTER_BEATS: f64 = 4.0;
/// ふつうの演奏で BPM を出す場所（左の列。ずれのバー y=108〜144 と成績の板 y=250〜 の間）
pub const COLUMN: (f32, f32, f32, f32) = (10.0, 152.0, 276.0, 90.0);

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

/// 変わり目の線（小節線と同じ 2 ドット。チップより先に描くので、音符が上に重なる）
pub fn draw_lines(c: &Canvas, play: &Play, now_ms: f64, ln: Lanes) {
    let px = f64::from(ln.px_per_ms.max(0.001));
    let ahead_ms = f64::from(ln.ahead_px) / px;
    // 判定の線を過ぎてレーンの端まで（小節線と同じく画面の外まで）
    let behind_ms = 720.0 / px;
    for s in shown(play, now_ms - behind_ms, now_ms + ahead_ms) {
        let color = s.color();
        let ends = [Some(s.ms), s.gradual().then_some(s.end_ms)];
        for ms in ends.into_iter().flatten() {
            let y = ln.y(ms - now_ms);
            if (-4.0..724.0).contains(&y) {
                c.fill(ln.x, y - 1.0, ln.w, 2.0, color);
            }
        }
    }
}

/// 今のテンポと、次の変化までの様子
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// 知らせることはない（今の BPM だけ）
    Steady,
    /// 変わる 8 拍前から。`left` は残りの拍（1〜8）
    Coming {
        to: f64,
        faster: bool,
        gradual: bool,
        left: usize,
    },
    /// だんだん変わっている途中
    Moving { to: f64, faster: bool },
    /// 変わったばかり。`alpha` は色の濃さ（最後の 1 拍で薄くなる）
    Changed { faster: bool, alpha: f32 },
}

/// 左の列（練習は右の欄）に出すテンポ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Readout {
    /// 今の BPM（練習なら実際に鳴るテンポ）
    pub bpm: f64,
    pub phase: Phase,
}

/// `now_ms` に出すテンポ
pub fn readout(play: &Play, now_ms: f64) -> Readout {
    const LOOK_MS: f64 = 20_000.0;
    let list = shown(play, now_ms - LOOK_MS, now_ms + LOOK_MS);
    let bpm = heard_bpm(play, now_ms);
    if let Some(s) = list.iter().find(|s| s.ms > now_ms) {
        let left = (s.ms - now_ms) * s.from / 60_000.0;
        if left <= NOTICE_BEATS {
            return Readout {
                bpm,
                phase: Phase::Coming {
                    to: s.to,
                    faster: s.faster(),
                    gradual: s.gradual(),
                    left: (left - 1e-6).ceil().clamp(1.0, NOTICE_BEATS) as usize,
                },
            };
        }
    }
    if let Some(s) = list.iter().find(|s| s.ms <= now_ms && now_ms < s.end_ms) {
        return Readout {
            bpm,
            phase: Phase::Moving {
                to: s.to,
                faster: s.faster(),
            },
        };
    }
    if let Some(s) = list.iter().rev().find(|s| s.end_ms <= now_ms) {
        let beats = (now_ms - s.end_ms) * s.to / 60_000.0;
        if beats < AFTER_BEATS {
            return Readout {
                bpm,
                phase: Phase::Changed {
                    faster: s.faster(),
                    alpha: (AFTER_BEATS - beats).clamp(0.0, 1.0) as f32,
                },
            };
        }
    }
    Readout {
        bpm,
        phase: Phase::Steady,
    }
}

/// 今の BPM。練習は今の周の、譜面の時刻のテンポに周の速度を掛ける
fn heard_bpm(play: &Play, now_ms: f64) -> f64 {
    let guide = &play.tempo_guide;
    let Some(p) = &play.practice else {
        return guide.bpm_at(now_ms);
    };
    let Some(lap) = p.laps.get(p.current_lap(now_ms).unwrap_or(0)) else {
        return guide.bpm_at(0.0);
    };
    let a = lap.plan.audio;
    let song = lap.plan.song_ms(now_ms).min(a.to_ms - 1.0).max(a.from_ms);
    guide.bpm_at(song) * lap.plan.speed
}

fn color(faster: bool) -> Color32 {
    if faster { UP_COLOR } else { DOWN_COLOR }
}

fn word(faster: bool, gradual: bool) -> &'static str {
    match (gradual, faster) {
        (false, true) => t("Tempo Up", "テンポアップ"),
        (false, false) => t("Tempo Down", "テンポダウン"),
        (true, true) => t("Speeding Up", "だんだん速く"),
        (true, false) => t("Slowing Down", "だんだん遅く"),
    }
}

fn number(bpm: f64) -> String {
    format!("{}", bpm.round())
}

/// 残りの拍の点（8 個。残りの `left` 個を右に寄せて光らせる）。右の端を返す
fn beat_dots(c: &Canvas, x: f32, cy: f32, r: f32, step: f32, left: usize, color: Color32) -> f32 {
    let n = NOTICE_BEATS as usize;
    for i in 0..n {
        let px = x + r + i as f32 * step;
        if i >= n - left.min(n) {
            dot(c, px, cy, r, color, color);
        } else {
            dot(c, px, cy, r, Color32::TRANSPARENT, Color32::from_gray(120));
        }
    }
    x + 2.0 * r + (n - 1) as f32 * step
}

/// 練習の「曲を通して」の速度。BPM の見出しの右に（BPM を出さない設定なら、その場所の左の端に）
pub fn draw_speed(c: &Canvas, g: &mut Gfx, percent: u32, beside_bpm: bool) {
    let (x, y, ..) = COLUMN;
    let left = x + if beside_bpm { 56.0 } else { 0.0 };
    let cy = y + 14.0;
    let text = tf!("Speed {percent}%", "速度 {percent}%");
    let style = ui::bold(13.0, Color32::from_rgb(40, 20, 0));
    let w = ui::text_width(g, &text, &style) + 20.0;
    ui::round_fill(c, left, cy - 10.0, w, 20.0, 10.0, ui::ORANGE);
    put_mid(c, g, &text, &style, left + 10.0, cy, Align::Left, w);
}

/// 左の列の BPM（ふつうの演奏）。地はずれのバーと同じ黒
pub fn draw_column(c: &Canvas, g: &mut Gfx, r: &Readout) {
    let (x, y, w, h) = COLUMN;
    c.fill(x, y, w, h, Color32::from_black_alpha(165));
    put_mid(
        c,
        g,
        "BPM",
        &bold(15.0, LABEL_COLOR),
        x + 10.0,
        y + 14.0,
        Align::Left,
        60.0,
    );
    let big_y = y + 46.0;
    let row_y = y + h - 15.0;
    let left_x = x + 10.0;
    match r.phase {
        Phase::Steady => {
            put_mid(
                c,
                g,
                &number(r.bpm),
                &bold(40.0, Color32::WHITE),
                left_x,
                big_y,
                Align::Left,
                w,
            );
        }
        Phase::Changed { faster, alpha } => {
            let col = lerp(Color32::WHITE, color(faster), alpha);
            let nw = put_mid(
                c,
                g,
                &number(r.bpm),
                &bold(40.0, col),
                left_x,
                big_y,
                Align::Left,
                w,
            );
            if alpha > 0.0 {
                let ax = left_x + nw + 18.0;
                arrow(c, ax, big_y, 8.0, faster, col.gamma_multiply(alpha));
                put_mid(
                    c,
                    g,
                    word(faster, false),
                    &bold(17.0, col.gamma_multiply(alpha)),
                    ax + 14.0,
                    big_y,
                    Align::Left,
                    x + w - ax - 24.0,
                );
            }
        }
        Phase::Moving { to, faster } => {
            let col = color(faster);
            let nw = put_mid(
                c,
                g,
                &number(r.bpm),
                &bold(40.0, col),
                left_x,
                big_y,
                Align::Left,
                w,
            );
            let ax = left_x + nw + 12.0;
            put_mid(
                c,
                g,
                "→",
                &bold(20.0, Color32::from_gray(150)),
                ax,
                big_y,
                Align::Left,
                30.0,
            );
            arrow(c, ax + 38.0, big_y, 9.0, faster, col);
            put_mid(
                c,
                g,
                &number(to),
                &bold(40.0, col),
                ax + 51.0,
                big_y,
                Align::Left,
                w,
            );
            put_mid(
                c,
                g,
                word(faster, true),
                &bold(15.0, col),
                x + w - 10.0,
                y + 14.0,
                Align::Right,
                w / 2.0,
            );
        }
        Phase::Coming {
            to,
            faster,
            gradual,
            left,
        } => {
            let col = color(faster);
            let nw = put_mid(
                c,
                g,
                &number(r.bpm),
                &bold(40.0, Color32::WHITE),
                left_x,
                big_y,
                Align::Left,
                w,
            );
            let ax = left_x + nw + 12.0;
            put_mid(
                c,
                g,
                "→",
                &bold(20.0, Color32::from_gray(150)),
                ax,
                big_y,
                Align::Left,
                30.0,
            );
            arrow(c, ax + 38.0, big_y, 9.0, faster, col);
            put_mid(
                c,
                g,
                &number(to),
                &bold(40.0, col),
                ax + 51.0,
                big_y,
                Align::Left,
                w,
            );
            if gradual {
                put_mid(
                    c,
                    g,
                    word(faster, true),
                    &bold(15.0, col),
                    x + w - 10.0,
                    y + 14.0,
                    Align::Right,
                    w / 2.0,
                );
            }
            let lw = put_mid(
                c,
                g,
                &i18n::tf!("{left} beats", "あと {left} 拍"),
                &bold(15.0, Color32::WHITE),
                left_x,
                row_y,
                Align::Left,
                w / 2.0,
            );
            beat_dots(c, left_x + lw + 14.0, row_y, 5.0, 17.0, left, col);
        }
    }
}

/// 練習の右の欄の 1 行（`x, cy` は左の端と縦の真ん中、`w` は使える幅）。`below` があれば、
/// 残りの拍はその高さの 2 行目に大きめの点で出す（無ければ同じ行に小さく）
pub fn draw_row(c: &Canvas, g: &mut Gfx, r: &Readout, x: f32, cy: f32, w: f32, below: Option<f32>) {
    let mut cx = x;
    cx += put_mid(
        c,
        g,
        "BPM",
        &bold(13.0, LABEL_COLOR),
        cx,
        cy,
        Align::Left,
        40.0,
    ) + 8.0;
    match r.phase {
        Phase::Steady => {
            put_mid(
                c,
                g,
                &number(r.bpm),
                &bold(24.0, Color32::WHITE),
                cx,
                cy,
                Align::Left,
                w,
            );
        }
        Phase::Changed { faster, alpha } => {
            let col = lerp(Color32::WHITE, color(faster), alpha);
            cx += put_mid(
                c,
                g,
                &number(r.bpm),
                &bold(24.0, col),
                cx,
                cy,
                Align::Left,
                w,
            ) + 14.0;
            if alpha > 0.0 {
                arrow(c, cx, cy, 6.0, faster, col.gamma_multiply(alpha));
                put_mid(
                    c,
                    g,
                    word(faster, false),
                    &bold(14.0, col.gamma_multiply(alpha)),
                    cx + 11.0,
                    cy,
                    Align::Left,
                    x + w - cx - 11.0,
                );
            }
        }
        Phase::Moving { to, faster } | Phase::Coming { to, faster, .. } => {
            let col = color(faster);
            let now_col = if matches!(r.phase, Phase::Moving { .. }) {
                col
            } else {
                Color32::WHITE
            };
            cx += put_mid(
                c,
                g,
                &number(r.bpm),
                &bold(24.0, now_col),
                cx,
                cy,
                Align::Left,
                w,
            ) + 8.0;
            cx += put_mid(
                c,
                g,
                "→",
                &bold(15.0, Color32::from_gray(150)),
                cx,
                cy,
                Align::Left,
                24.0,
            ) + 12.0;
            arrow(c, cx, cy, 7.0, faster, col);
            cx += 10.0;
            cx += put_mid(c, g, &number(to), &bold(24.0, col), cx, cy, Align::Left, w) + 14.0;
            match r.phase {
                Phase::Coming { left, gradual, .. } => {
                    let text = i18n::tf!("{left} beats", "あと {left} 拍");
                    if let Some(cy2) = below {
                        let lw = put_mid(
                            c,
                            g,
                            &text,
                            &bold(14.0, Color32::WHITE),
                            x,
                            cy2,
                            Align::Left,
                            90.0,
                        );
                        let end = beat_dots(c, x + lw + 12.0, cy2, 4.5, 15.0, left, col);
                        if gradual {
                            put_mid(
                                c,
                                g,
                                word(faster, true),
                                &bold(13.0, col),
                                end + 12.0,
                                cy2,
                                Align::Left,
                                x + w - end - 12.0,
                            );
                        }
                    } else {
                        cx += put_mid(
                            c,
                            g,
                            &text,
                            &bold(13.0, Color32::WHITE),
                            cx,
                            cy,
                            Align::Left,
                            80.0,
                        ) + 8.0;
                        let step = ((x + w - cx - 8.0) / 8.0).clamp(6.0, 11.0);
                        beat_dots(c, cx, cy, (step * 0.36).min(4.0), step, left, col);
                    }
                }
                _ => {
                    put_mid(
                        c,
                        g,
                        word(faster, true),
                        &bold(13.0, col),
                        cx,
                        cy,
                        Align::Left,
                        x + w - cx,
                    );
                }
            }
        }
    }
}

/// 白から色へ（`k` が 1 で色）
fn lerp(a: Color32, b: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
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

    #[test]
    fn readout_counts_down_then_shows_the_new_tempo() {
        // 8000ms で 120 → 150
        let path = write("tempo-hud-readout");
        let play = Play::load(&path, 0.0, false, &Rules::default());
        std::fs::remove_file(&path).unwrap();
        let p = play.unwrap();
        // 10 拍前はまだ何も言わない
        assert_eq!(
            readout(&p, 3000.0),
            Readout {
                bpm: 120.0,
                phase: Phase::Steady
            }
        );
        // 6 拍前から数える
        assert_eq!(
            readout(&p, 5000.0).phase,
            Phase::Coming {
                to: 150.0,
                faster: true,
                gradual: false,
                left: 6
            }
        );
        // 変わった直後は新しいテンポを色付きで、4 拍たったら元に戻る
        let r = readout(&p, 8500.0);
        assert_eq!(r.bpm, 150.0);
        assert!(matches!(r.phase, Phase::Changed { faster: true, .. }));
        assert_eq!(readout(&p, 10_000.0).phase, Phase::Steady);
    }

    #[test]
    fn practice_readout_is_the_heard_tempo() {
        // 80% で小節 3〜4。小節 3 は 120 なので、鳴るのは 96
        let p = practice("tempo-hud-practice-readout", Section::new(3, 4));
        let lap = &p.practice.as_ref().unwrap().laps[0];
        let at = lap.plan.real_ms(6500.0);
        assert!((readout(&p, at).bpm - 96.0).abs() < 1e-6);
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
