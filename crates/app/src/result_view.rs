//! 結果の画面（上流 `CStageResult`）。
//! 1 ページ目は NX のスキンの画像で、ランク、判定の数と割合、スコア、達成率とスキル、
//! 進み具合のバー（今回と前回までのベスト）、ジャケットと曲名を上流と同じ配置で出す。
//! 1 ページ目の空いた場所に、自己ベストと前回との差（スコアの下）と、苦手な小節（右）を足す。
//! 2 ページ目（←→ で切り替え）は、このアプリで足した詳しい結果（小節ごと・パッドごと・叩き方のくせ。`result_detail`）。
//! 練習の結果は 1 ページだけで、ランクとジャケットの場所に周ごとの成績の表を出す。
//! どのページも、画面の下にパッドの役目の帯を出す（ドラムだけで、もう一度・区間練習・選曲へ戻るができる）。

use std::f64::consts::FRAC_PI_2;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::Color32;
use engine::judge::Tally;
use engine::practice::Section;
use engine::practice_way::Way;
use i18n::{t, tf};
use records::{BestScore, PROGRESS_SECTIONS};

use crate::game::Outcome;
use crate::gfx::{Canvas, Gfx, Opt, fit_scale, src};
use crate::lag_view::LagResult;
use crate::play_view::{
    Finish, LARGE_RESULT, PanelNumbers, draw_score_digits, draw_skill_panel, rotate_about_center,
};
use crate::practice::way_label;
use crate::result_compare::Compare;
use crate::result_detail::Detail;
use crate::settings_ui::{self as ui, Pad};
use crate::sfx::Se;
use crate::text::Style;

/// 入ってきたときのフェード（上流 `CActFIFOBlack`）
const FADE_IN: Duration = Duration::from_millis(500);
/// 結果の音から New Record の音までの間。結果の音の声（「ステージクリア！」など）が
/// 3 秒近くまで続くので、その後にする（上流は 10 ミリ秒 × 150 の 1.5 秒で、今の音だと声が重なる）
const NEW_RECORD_DELAY: Duration = Duration::from_millis(3000);
/// 記録を更新した結果を画像で残す時刻（上流と同じく動きが落ち着いてから）
const CAPTURE_AT: Duration = Duration::from_millis(2000);

/// 見ているページ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// NX の結果の画面
    Summary,
    /// このアプリで足した分析
    Analysis,
}

/// ランク（上流 `CScoreIni.ERANK`）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rank {
    SS,
    S,
    A,
    B,
    C,
    D,
    E,
}

impl Rank {
    /// 上流 `tCalculateRank`：判定した数に対する PERFECT・GREAT・最大コンボの割合から出す。
    /// 判定が 1 つも無ければ E（上流の UNKNOWN も E の画像を出す）
    pub fn of(t: &Tally) -> Self {
        let judged = judged(t);
        if judged == 0 {
            return Self::E;
        }
        match play_rate(t, judged) {
            r if r >= 95.0 => Self::SS,
            r if r >= 80.0 => Self::S,
            r if r >= 73.0 => Self::A,
            r if r >= 63.0 => Self::B,
            r if r >= 53.0 => Self::C,
            r if r >= 45.0 => Self::D,
            _ => Self::E,
        }
    }

    /// 番号（0 が SS、6 が E。スキンの `Rank/rank_{番号}.png`）
    pub fn number(self) -> u8 {
        self as u8
    }

    fn name(self) -> &'static str {
        match self {
            Self::SS => "SS",
            Self::S => "S",
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
        }
    }
}

/// 判定した音符の数
fn judged(t: &Tally) -> usize {
    (t.perfect + t.great + t.good + t.poor + t.miss) as usize
}

/// 演奏の達成率（上流 `tCalculatePlayingSkill`）。`notes` は数える音符の数（0 なら 0 %）
pub fn play_rate(t: &Tally, notes: usize) -> f64 {
    if notes == 0 {
        return 0.0;
    }
    let n = notes as f64;
    100.0 * f64::from(t.perfect) / n * 0.85
        + 100.0 * f64::from(t.great) / n * 0.35
        + 100.0 * f64::from(t.max_combo) / n * 0.15
}

/// 最後まで叩いた結果の達成率（すべての音符を判定し終えている）
pub fn finished_rate(t: &Tally) -> f64 {
    play_rate(t, judged(t))
}

/// 終わり方（上流の Excellent・フルコンボ・ステージクリア）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clear {
    /// 全部 PERFECT
    Excellent,
    /// POOR と MISS が無い
    FullCombo,
    Cleared,
}

impl Clear {
    pub fn of(t: &Tally, notes: usize) -> Self {
        if notes > 0 && t.perfect as usize >= notes {
            Self::Excellent
        } else if judged(t) > 0 && t.poor == 0 && t.miss == 0 {
            Self::FullCombo
        } else {
            Self::Cleared
        }
    }

    /// 上流 `CStageResult`：入ってきたときに鳴らす音
    fn sound(self) -> Se {
        match self {
            Self::Excellent => Se::Excellent,
            Self::FullCombo => Se::FullCombo,
            Self::Cleared => Se::StageClear,
        }
    }

    fn image(self) -> &'static str {
        match self {
            Self::Excellent => "Graphics/ScreenResult Excellent.png",
            Self::FullCombo => "Graphics/ScreenResult fullcombo.png",
            Self::Cleared => "Graphics/ScreenResult StageCleared.png",
        }
    }
}

/// 結果の画面に出すもの
pub struct ResultInfo {
    /// プレイヤー名（空なら何も出さない）
    pub player: String,
    pub title: String,
    pub artist: String,
    pub preimage: Option<PathBuf>,
    pub level: Option<f64>,
    pub tally: Tally,
    pub notes: usize,
    pub practice: bool,
    /// 練習の「曲を通して」なら、その速度（%）。スコアとランクは普通の演奏と同じように出す
    pub through: Option<u32>,
    /// 基礎練習（ページは 1 枚だけ。スコアの場所に最高のテンポ）
    pub drill: bool,
    /// 普通のプレイを最後まで遊んだ（途中でやめたときと練習は false）
    pub cleared: bool,
    pub finish: Finish,
    /// これまでのベスト（今回の前まで）。記録が読めなければ None
    pub best: Option<BestScore>,
    /// 自己ベストと前回との差（練習と、記録とくらべないプレイでは None）
    pub compare: Option<Compare>,
    /// 早かった数と遅かった数を出す（NX の `ShowLagHitCount`）。`Some(true)` なら色を入れ替える
    pub lag_counts: Option<bool>,
}

pub struct ResultView {
    info: ResultInfo,
    entered: Instant,
    pub page: Page,
    rank: Rank,
    /// 最後まで遊んだときだけ（上流は途中でやめると結果の画面を出さない）
    clear: Option<Clear>,
    new_record: bool,
    /// まだ鳴らしていない音と、鳴らす時刻（入ってきてから）
    sounds: Vec<(Duration, Se)>,
    /// 記録を更新した結果を画像で残すことを、もう頼んだ
    captured: bool,
    /// 詳しい結果（2 ページ目）に出すもの。普通のプレイだけ入れる
    pub detail: Detail,
    /// 拾ったチョークを確かめる画面（2 ページ目から開く。開いているあいだは結果の代わりに出す）
    pub review: Option<Box<crate::choke_review::ChokeReview>>,
}

impl ResultView {
    /// 曲名・難易度の名前の絵の段・レベル。基礎練習なら None
    pub fn song(&self) -> Option<(&str, usize, Option<f64>)> {
        let i = &self.info;
        (!i.drill).then_some((i.title.as_str(), i.finish.difficulty, i.level))
    }

    pub fn new(info: ResultInfo) -> Self {
        let rank = Rank::of(&info.tally);
        let clear = info.cleared.then(|| Clear::of(&info.tally, info.notes));
        // 上流：今回の達成率が前の一番より高ければ New Record（前が無ければ 0 と比べる）。練習は記録しない
        let new_record = info.cleared
            && !info.practice
            && info.through.is_none()
            && !info.drill
            && info
                .best
                .as_ref()
                .is_some_and(|b| info.finish.rate > b.rate.unwrap_or(0.0));
        let mut sounds: Vec<(Duration, Se)> =
            clear.iter().map(|c| (Duration::ZERO, c.sound())).collect();
        if new_record {
            sounds.push((NEW_RECORD_DELAY, Se::NewRecord));
        }
        Self {
            page: Page::Summary,
            info,
            entered: Instant::now(),
            rank,
            clear,
            new_record,
            sounds,
            captured: false,
            detail: Detail::default(),
            review: None,
        }
    }

    /// 記録を更新した結果を画像で残す時刻になったら、1 回だけランクの名前を返す（上流の AutoSaveResult）。
    /// 別のページを見ているあいだは待つ
    pub fn record_capture_due(&mut self) -> Option<&'static str> {
        if !self.new_record
            || self.captured
            || self.page != Page::Summary
            || self.entered.elapsed() < CAPTURE_AT
        {
            return None;
        }
        self.captured = true;
        Some(self.rank.name())
    }

    /// 鳴らす時刻になった音
    pub fn due_sounds(&mut self) -> Vec<Se> {
        let elapsed = self.entered.elapsed();
        let (due, later): (Vec<_>, Vec<_>) =
            self.sounds.drain(..).partition(|(at, _)| *at <= elapsed);
        self.sounds = later;
        due.into_iter().map(|(_, se)| se).collect()
    }

    /// ページを切り替える（←→）。練習の結果の 2 ページ目は周ごとの成績の表
    pub fn turn(&mut self) {
        // 基礎練習の結果は 1 ページだけ
        if self.info.drill {
            return;
        }
        self.page = match self.page {
            Page::Summary => Page::Analysis,
            Page::Analysis => Page::Summary,
        };
    }

    /// 詳しい結果で、練習するとよい所を選べる
    pub fn choosing(&self) -> bool {
        self.page == Page::Analysis && !self.info.practice && self.detail.has_spots()
    }

    /// 詳しい結果で選んでいる、練習する区間
    pub fn spot(&self) -> Option<Section> {
        self.choosing().then(|| self.detail.spot()).flatten()
    }

    /// 背景（上流：ランクごとの背景があればそれ、無ければ 8_background.jpg）
    pub fn draw_background(&self, c: &Canvas, g: &mut Gfx) {
        let ranked = format!("Graphics/8_background rank{}.png", self.rank.name());
        let bg = g
            .skin
            .tex_optional(&ranked)
            .or_else(|| g.skin.tex("Graphics/8_background.jpg"));
        match bg {
            Some(t) => c.draw(&t, 0.0, 0.0),
            None => c.cover(Color32::from_rgb(8, 8, 14)),
        }
    }

    /// 1 ページ目（背景は [`Self::draw_background`] で先に描く）
    pub fn draw_summary(&self, c: &Canvas, g: &mut Gfx, o: &Outcome) {
        let elapsed = self.entered.elapsed();
        self.draw_panels(c, g, elapsed);
        if let Some(d) = &o.drill {
            // 基礎練習：スコアの場所にミスなしで叩けた一番速いテンポ、ランクとジャケットの場所に段と手ごとのずれ
            self.draw_parameters(c, g, Top::Drill(d));
            crate::result_drill::draw(c, g, d, &self.info.title, o.windows.perfect);
            self.draw_title(c, g);
            if let Some(m) = &o.today {
                draw_today(c, g, m);
            }
            return;
        }
        if let Some(p) = &o.practice {
            // 練習：スコアの場所にどこまでのぼったか、ランクとジャケットの場所に段と挑戦、ミスした所
            self.draw_parameters(c, g, Top::Practice(p));
            crate::result_training::draw_practice(c, g, p);
            self.draw_title(c, g);
            if let Some(m) = &o.today {
                draw_today(c, g, m);
            }
            return;
        }
        self.draw_image(c, g);
        self.draw_parameters(c, g, Top::Score);
        self.draw_rank(c, g, elapsed);
        crate::result_training::draw_weak(c, g, o);
        crate::lag_view::draw_result(c, g, o);
        if let Some(p) = &o.picked_chokes {
            draw_picked_notice(c, g, p);
        }
    }

    /// 普通のプレイの 2 ページ目（詳しい結果）
    pub fn draw_detail(&self, c: &Canvas, g: &mut Gfx, o: &Outcome) {
        self.detail.draw(c, g, o, self.info.finish.difficulty);
    }

    /// 画面の下に、パッドの役目の帯を出す（どのページも）
    pub fn draw_legend(&self, c: &Canvas, g: &mut Gfx, o: &Outcome) {
        ui::legend(c, g, &self.hints(o));
    }

    fn hints(&self, o: &Outcome) -> Vec<ui::Hint<'static>> {
        if let Some(m) = &o.today {
            return today_hints(m, self.page, o.practice.is_some());
        }
        if o.drill.is_some() {
            return drill_hints();
        }
        let kind = match (&o.practice, &o.through) {
            (Some(_), _) => Kind::Practice,
            (None, Some(_)) => Kind::Through,
            (None, None) => Kind::Play,
        };
        let replay = o.plain() && o.session_id.is_some();
        let chokes = o.picked_chokes.as_ref().map(|p| p.written.is_some());
        result_hints(
            self.page,
            self.choosing(),
            kind,
            o.lag.as_ref(),
            replay,
            chokes,
        )
    }

    /// 練習の結果の 2 ページ目（周ごとの成績の表）
    pub fn draw_practice_laps(&self, c: &Canvas, g: &mut Gfx, p: &crate::game::PracticeOutcome) {
        self.draw_panels(c, g, self.entered.elapsed());
        self.draw_parameters(c, g, Top::Practice(p));
        crate::result_training::draw_practice_laps(c, g, p);
        self.draw_title(c, g);
    }

    /// 入ってきたときのフェード。いちばん上に描く
    pub fn draw_fade(&self, c: &Canvas) {
        let t = self.entered.elapsed().as_secs_f32() / FADE_IN.as_secs_f32();
        if t < 1.0 {
            c.cover(Color32::from_black_alpha(((1.0 - t) * 255.0) as u8));
        }
    }

    /// 上と下の帯（上流は 8_header panel.png が上から降りてくる。Default のスキンには無い）
    fn draw_panels(&self, c: &Canvas, g: &mut Gfx, elapsed: Duration) {
        if let Some(t) = g.skin.tex_optional("Graphics/8_header panel.png") {
            let v = (elapsed.as_secs_f64() / 0.5).min(1.0);
            let y = (f64::from(t.h) * (FRAC_PI_2 * v).sin()) as f32 - t.h;
            c.draw(&t, 0.0, y);
        }
        if let Some(t) = g.skin.tex_optional("Graphics/8_footer panel.png") {
            c.draw(&t, 0.0, 720.0 - t.h);
        }
    }

    /// ジャケットと曲名（上流 `CActResultImage`）
    fn draw_image(&self, c: &Canvas, g: &mut Gfx) {
        if let Some(t) = g.skin.tex("Graphics/7_JacketPanel.png") {
            c.draw(&t, 467.0, 287.0);
        }
        let default = "Graphics/5_preimage default.png";
        let jacket = match &self.info.preimage {
            Some(p) => g
                .images
                .get(p)
                .or_else(|| g.images.failed(p).then(|| g.skin.tex(default)).flatten()),
            None => g.skin.tex(default),
        };
        if let Some(t) = jacket {
            // 上流は 245 に縮めて (-28, -94.5) へ動かし、画面の中心のまわりに 0.3 ラジアン回す
            let f = fit_scale(&t, 245.0);
            let (cx, cy) = rotate_about_center(-28.0, -94.5, 0.3);
            c.draw_rot(
                &t,
                cx,
                cy,
                0.3,
                Opt {
                    sx: f,
                    sy: f,
                    ..Default::default()
                },
            );
        }
        self.draw_title(c, g);
    }

    /// 曲名とアーティスト
    fn draw_title(&self, c: &Canvas, g: &mut Gfx) {
        let edge = |px: f32| Style::edged(px, Color32::WHITE, Color32::BLACK, px / 12.0);
        if let Some(t) = g.texts.get(&self.info.title, &edge(20.0)) {
            t.draw_fit(c, 500.0, 630.0, 320.0);
        }
        if let Some(t) = g.texts.get(&self.info.artist, &edge(15.0)) {
            t.draw_fit(c, 500.0, 665.0, 320.0);
        }
    }

    /// 左のパネル、進み具合のバー、スコア、New Record、早い遅いの数（上流 `CActResultParameterPanel`）
    /// `top` はスコアの場所に出すもの（練習なら段をどこまでのぼったか、基礎練習なら最高のテンポ）
    fn draw_parameters(&self, c: &Canvas, g: &mut Gfx, top: Top<'_>) {
        const X: f32 = 180.0;
        const Y: f32 = 260.0;
        let f = &self.info.finish;
        draw_skill_panel(
            c,
            g,
            (X, Y),
            &PanelNumbers {
                player: &self.info.player,
                tally: &self.info.tally,
                rate: f.rate,
                level: self.info.level.unwrap_or(0.0),
                difficulty: f.difficulty,
                counts_only: self.info.drill,
            },
            &LARGE_RESULT,
        );
        // 基礎練習では進み具合のバーと早い遅いの数を出さない（右の板のずれの図が代わり）
        if !self.info.drill {
            if let Some(t) = g.skin.tex("Graphics/8_progress_bar_panel.png") {
                c.draw(&t, X + 255.0, Y + 1.0);
            }
            draw_progress_bar(c, X + 256.0, Y + 2.0, 12.0, &f.progress);
            let best = self
                .info
                .best
                .as_ref()
                .and_then(|b| b.progress.as_deref())
                .unwrap_or("");
            draw_progress_bar(c, X + 270.0, Y + 2.0, 4.0, best);
        }
        match top {
            Top::Practice(p) => draw_passed(c, g, p),
            Top::Drill(d) => crate::result_drill::draw_headline(c, g, d),
            Top::Score => {
                if let Some(t) = g.skin.tex("Graphics/7_score numbersGD.png") {
                    draw_score_digits(c, &t, 30.0, 58.0, 30.0, f.score);
                }
                if let Some(k) = &self.info.compare {
                    k.draw(c, g);
                }
                if let Some(percent) = self.info.through {
                    draw_through_badge(c, g, percent);
                }
            }
        }
        if self.new_record
            && let Some(t) = g.skin.tex("Graphics/8_New Record.png")
        {
            c.draw(&t, X + 118.0, Y + 322.0);
        }
        if let Some(swapped) = self.info.lag_counts
            && !self.info.drill
            && let Some(t) = g.skin.tex("Graphics/7_lag numbers.png")
        {
            // Type-A（既定）は早いが青、遅いが赤
            for (x, n, red) in [(170.0, f.early, swapped), (245.0, f.late, !swapped)] {
                let mut right = X + x;
                for ch in format!("{n:>4}").chars().rev() {
                    if let Some(d) = ch.to_digit(10) {
                        let d = d as f32;
                        let (ox, oy) = if red { (64.0, 64.0) } else { (0.0, 0.0) };
                        let s = src(
                            ox + (d % 4.0) * 15.0,
                            oy + (d / 4.0).floor() * 19.0,
                            15.0,
                            19.0,
                        );
                        c.part(&t, right - 15.0, Y + 335.0, s);
                    }
                    right -= 15.0;
                }
            }
        }
    }

    /// ランクの文字（下から現れる）と、Excellent・フルコンボ・ステージクリア（上流 `CActResultRank`）
    fn draw_rank(&self, c: &Canvas, g: &mut Gfx, elapsed: Duration) {
        const X: f32 = 480.0;
        const Y: f32 = 0.0;
        let v = elapsed.as_secs_f64() * 1000.0;
        if v >= 200.0
            && let Some(t) = g
                .skin
                .tex(&format!("Graphics/8_rank{}.png", self.rank.name()))
        {
            let shown = ((v - 200.0) / 300.0).min(1.0) as f32;
            let h = (t.h * shown).floor();
            c.part(&t, X, Y + t.h - h, src(0.0, 0.0, t.w, h));
        }
        if let Some(t) = self.clear.and_then(|k| g.skin.tex(k.image())) {
            c.draw(&t, X - 165.0, Y + 100.0);
        }
    }
}
/// 結果の画面のスコアの場所に出すもの
#[derive(Clone, Copy)]
enum Top<'a> {
    Score,
    Practice(&'a crate::game::PracticeOutcome),
    Drill(&'a crate::drill::DrillOutcome),
}

/// 基礎練習の結果のパッドの役目。もう一度か、基礎練習の画面へ（次に何をするかは自分で選ぶ）
fn drill_hints() -> Vec<ui::Hint<'static>> {
    vec![
        (&[Pad::SD], t("×2 Play Again (R)", "×2 もう一度（R）")),
        (
            &[Pad::CY, Pad::RD, Pad::LC],
            t("Drills (Enter)", "基礎練習へ（Enter）"),
        ),
    ]
}

/// 今日のメニューの結果のパッドの役目。CY で次へ（最後なら終える）、LC で今日のメニューへ
fn today_hints(m: &crate::today::Mark, page: Page, practice: bool) -> Vec<ui::Hint<'static>> {
    let mut v: Vec<ui::Hint<'static>> =
        vec![(&[Pad::SD], t("×2 Play Again (R)", "×2 もう一度（R）"))];
    if practice {
        v.push(match page {
            Page::Summary => (&[Pad::HT, Pad::LT], t("Loop Table (→)", "周ごとの表（→）")),
            Page::Analysis => (
                &[Pad::HT, Pad::LT],
                t("Practice Result (←)", "練習の結果（←）"),
            ),
        });
    }
    v.push(if m.next.is_some() {
        (&[Pad::CY], t("Next (Enter)", "次へ（Enter）"))
    } else {
        (&[Pad::CY], t("Finish (Enter)", "終える（Enter）"))
    });
    v.push((
        &[Pad::LC],
        t("Today's Menu (Esc)", "今日のメニューへ（Esc）"),
    ));
    v
}

/// 自分で握って拾ったチョークがあることを、1 ページ目の右下（苦手な小節の板の下）に 1 行で知らせる
fn draw_picked_notice(c: &Canvas, g: &mut Gfx, p: &crate::choke_pick::PickedChokes) {
    let text = if p.written.is_some() {
        let n = p.list.iter().filter(|c| c.on).count();
        tf!(
            "Added {n} chokes you played to the chart",
            "拾ったチョーク {n} か所を譜面に書き足しました"
        )
    } else {
        let n = p.list.len();
        tf!(
            "Picked up {n} chokes you played (Details →)",
            "チョークを {n} か所拾いました（詳しい結果 →）"
        )
    };
    let style = Style::edged(16.0, Color32::WHITE, Color32::BLACK, 16.0 / 12.0);
    if let Some(t) = g.texts.get(&text, &style) {
        t.draw_fit(c, 840.0, 640.0, 430.0);
    }
}

/// 今日のメニューの進み具合（左上の見出しの下）。全体の帯と、次に叩くもの
fn draw_today(c: &Canvas, g: &mut Gfx, m: &crate::today::Mark) {
    // 見出し（スコアの場所）の下、スコアのパネルの上
    let (x, y, w, h) = (28.0, 118.0, 420.0, 124.0);
    ui::round_fill(
        c,
        x,
        y,
        w,
        h,
        8.0,
        Color32::from_rgba_unmultiplied(8, 10, 22, 230),
    );
    ui::round_frame(c, x, y, w, h, 8.0, 1.0, Color32::from_white_alpha(70));
    let accent = Color32::from_rgb(0xFF, 0xB8, 0x40);
    let done = m.steps.iter().filter(|s| s.2).count();
    ui::text(
        c,
        g,
        t("Today's Menu", "今日のメニュー"),
        x + 16.0,
        y + 10.0,
        &ui::bold(16.0, accent),
        w - 120.0,
    );
    ui::text_right(
        c,
        g,
        &format!("{done} / {}", m.steps.len()),
        x + w - 16.0,
        y + 11.0,
        &ui::bold(15.0, ui::TEXT),
        90.0,
    );
    // 帯（長さに比べた幅。終えたものは暗く、今のものに白い枠）
    let (sx, sy, sw, sh) = (x + 16.0, y + 40.0, w - 32.0, 26.0);
    let gap = 3.0;
    let total: f64 = m.steps.iter().map(|s| s.1).sum::<f64>().max(1.0);
    let room = sw - gap * (m.steps.len() as f32 - 1.0);
    let mut cx = sx;
    for (k, (role, secs, finished)) in m.steps.iter().enumerate() {
        let bw = (room * (secs / total) as f32).max(6.0);
        let fill = if *finished {
            role.color().gamma_multiply(0.85)
        } else {
            role.color().gamma_multiply(0.25)
        };
        ui::round_fill(c, cx, sy, bw, sh, 3.0, fill);
        if *finished && bw > 16.0 {
            ui::text_center(
                c,
                g,
                "✓",
                cx + bw / 2.0,
                sy + 4.0,
                &ui::bold(13.0, Color32::from_rgb(16, 16, 24)),
                bw,
            );
        }
        if k == m.index {
            ui::round_frame(
                c,
                cx - 2.0,
                sy - 2.0,
                bw + 4.0,
                sh + 4.0,
                4.0,
                2.0,
                Color32::WHITE,
            );
        }
        cx += bw + gap;
    }
    // 次
    let ny = y + 82.0;
    match &m.next {
        Some((role, name)) => {
            let label = t("Next", "次");
            let lw = ui::text(
                c,
                g,
                label,
                x + 16.0,
                ny + 2.0,
                &ui::plain(15.0, ui::DIM),
                60.0,
            );
            let px = x + 24.0 + lw;
            let pw = 74.0;
            ui::round_fill(c, px, ny + 1.0, pw, 22.0, 11.0, role.color());
            ui::text_center(
                c,
                g,
                role.label(),
                px + pw / 2.0,
                ny + 4.0,
                &ui::bold(12.0, Color32::from_rgb(16, 16, 24)),
                pw - 8.0,
            );
            ui::text(
                c,
                g,
                name,
                px + pw + 10.0,
                ny,
                &ui::bold(17.0, ui::TEXT),
                x + w - (px + pw + 26.0),
            );
        }
        None => {
            ui::text(
                c,
                g,
                t("That's everything for today!", "今日の分はこれで全部です"),
                x + 16.0,
                ny,
                &ui::bold(17.0, Color32::from_rgb(0x70, 0xE0, 0x90)),
                w - 32.0,
            );
        }
    }
}

/// 練習の「曲を通して」の結果に、スコアの右へ出す印（「曲を通して 80%」）。ふつうの演奏の結果と見分けるため
fn draw_through_badge(c: &Canvas, g: &mut Gfx, percent: u32) {
    const RIGHT: f32 = 436.0;
    const CY: f32 = 84.0;
    let text = format!("{} {percent}%", way_label(Way::Through));
    let style = ui::bold(15.0, Color32::from_rgb(40, 20, 0));
    let w = ui::text_width(g, &text, &style) + 28.0;
    ui::round_fill(c, RIGHT - w, CY - 13.0, w, 26.0, 13.0, ui::ORANGE);
    ui::text(
        c,
        g,
        &text,
        RIGHT - w + 14.0,
        CY - 0.62 * style.px,
        &style,
        w,
    );
}

/// 何の結果か（パッドの役目と、戻る先が変わる）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Play,
    /// 区間の練習
    Practice,
    /// 練習の「曲を通して」。普通の演奏と同じページを出し、練習メニューへ戻る
    Through,
}

/// 結果の画面のパッドの役目（`main.rs` の結果の画面のパッドと同じ）。足のパッドは使わない。
/// `spots` なら、詳しい結果で練習する所を選べる。
/// `replay` なら、今のプレイのリプレイを見られる（記録に残した普通のプレイ）。
/// `chokes` は拾ったチョークがあるか（`Some(true)` なら譜面に書き足した後）
fn result_hints(
    page: Page,
    spots: bool,
    kind: Kind,
    lag: Option<&LagResult>,
    replay: bool,
    chokes: Option<bool>,
) -> Vec<ui::Hint<'static>> {
    const BOTH: &[Pad] = &[Pad::HT, Pad::LT];
    let practice = kind == Kind::Practice;
    let details = page == Page::Analysis && !practice;
    let mut v: Vec<ui::Hint<'static>> =
        vec![(&[Pad::SD], t("×2 Play Again (R)", "×2 もう一度（R）"))];
    if spots {
        v.push((BOTH, t("Choose a Spot (↑↓)", "練習する所を選ぶ（↑↓）")));
        v.push((
            &[Pad::RD],
            t("×2 Practice It (P)", "×2 選んだ所を練習（P）"),
        ));
    } else if kind == Kind::Play {
        // 練習の結果からは練習メニューへ戻るので、区間練習は書かない
        v.push((
            &[Pad::RD],
            t("×2 Practice a Section (P)", "×2 区間練習（P）"),
        ));
    }
    match chokes {
        // 拾ったチョークを譜面に書き足す（詳しい結果だけ。リプレイは 1 ページ目から）
        Some(written) if details => v.push((
            &[Pad::HH],
            if written {
                t("×2 Undo Chokes (C)", "×2 チョークを元に戻す（C）")
            } else {
                t("×2 Check Chokes (C)", "×2 チョークを確かめる（C）")
            },
        )),
        _ if replay => v.push((&[Pad::HH], t("×2 Replay (V)", "×2 リプレイ（V）"))),
        _ => {}
    }
    // ずれの板のおすすめ（板は 1 ページ目だけ）
    if page == Page::Summary
        && let Some(lag) = lag
    {
        if lag.applied.is_some() {
            v.push((
                &[Pad::FT],
                t("×2 Undo Suggested Offset (O)", "×2 補正を元に戻す（O）"),
            ));
        } else if lag.advice.changes() {
            v.push((
                &[Pad::FT],
                t(
                    "×2 Use Suggested Offset (O)",
                    "×2 おすすめの補正にする（O）",
                ),
            ));
        }
    }
    v.push(match (page, practice) {
        (Page::Summary, true) => (BOTH, t("Loop Table (→)", "周ごとの表（→）")),
        (Page::Summary, false) => (BOTH, t("Details (→)", "詳しい結果（→）")),
        (Page::Analysis, true) => (BOTH, t("Practice Result (←)", "練習の結果（←）")),
        // 詳しい結果の HT・LT は、練習する所を選ぶのに使う
        (Page::Analysis, false) => (&[Pad::FT], t("Score and Rank (←)", "スコアとランク（←）")),
    });
    let menu = t("Practice Menu (Enter)", "練習メニューへ（Enter）");
    v.push(match kind {
        Kind::Practice => (&[Pad::CY, Pad::RD, Pad::LC], menu),
        Kind::Through => (&[Pad::CY, Pad::LC], menu),
        Kind::Play => (
            &[Pad::CY, Pad::LC],
            t("Song Select (Enter)", "選曲へ（Enter）"),
        ),
    });
    v
}

/// 練習の結果のスコアの場所：クリアしたか、どこまでのぼったか
fn draw_passed(c: &Canvas, g: &mut Gfx, p: &crate::game::PracticeOutcome) {
    g.heading(c, 30.0, 28.0, t("Practice Result", "練習の結果"));
    let top = p
        .attempts
        .iter()
        .filter(|a| a.passed == Some(true))
        .map(|a| a.speed)
        .max();
    let stops = p.options.stops.len();
    let waited = p.laps.iter().filter(|l| l.completed).count();
    let (text, color) = if p.cleared || p.toured {
        let text = if p.toured {
            t("TOUR COMPLETE", "ひと回り")
        } else {
            t("CLEAR", "クリア")
        };
        (text.to_owned(), Color32::from_rgb(0x70, 0xE0, 0x90))
    } else if p.waited {
        (
            tf!("{waited} LOOPS DONE", "{waited} 周叩けました"),
            Color32::from_rgb(0x70, 0xE0, 0x90),
        )
    } else if p.options.way == engine::practice_way::Way::Wait {
        (
            tf!(
                "{waited} of {} loops",
                "{waited} / {} 周",
                engine::practice_way::WAIT_LAPS
            ),
            Color32::from_rgb(0xFF, 0xB8, 0x40),
        )
    } else if p.options.way.tours() {
        let done = p.attempts.iter().filter(|a| a.laps > 0).count();
        (
            tf!("{done} of {stops} spots", "{done} / {stops} か所"),
            Color32::from_rgb(0xFF, 0xB8, 0x40),
        )
    } else if let Some(s) = top {
        (
            tf!("OK up to {s}%", "{s}% まで OK"),
            Color32::from_rgb(0xFF, 0xB8, 0x40),
        )
    } else {
        let speed = p
            .attempts
            .last()
            .map_or(p.options.speed.first_speed(), |a| a.speed);
        (
            tf!("Practiced at {speed}%", "{speed}% で練習"),
            Color32::WHITE,
        )
    };
    let style = Style {
        bold: true,
        ..Style::edged(36.0, color, Color32::BLACK, 3.0)
    };
    if let Some(t) = g.texts.get(&text, &style) {
        t.draw_fit(c, 30.0, 56.0, 250.0);
    }
}

/// 進み具合のバー（上流 `txGenerateProgressBarHelper`：64 区間を下から、425 ドットの高さに）
fn draw_progress_bar(c: &Canvas, x: f32, y: f32, w: f32, progress: &str) {
    const H: f32 = 425.0;
    let chars: Vec<char> = progress.chars().collect();
    if chars.len() != PROGRESS_SECTIONS {
        c.fill(x, y, w, H, Color32::BLACK);
        return;
    }
    let mut below = H;
    for (i, ch) in chars.into_iter().enumerate() {
        let top = (H - (i as f32 + 1.0) * H / PROGRESS_SECTIONS as f32).round();
        let color = match ch {
            '1' => Color32::from_rgb(0, 191, 255),
            '2' | '3' => Color32::from_rgb(255, 255, 0),
            _ => Color32::BLACK,
        };
        c.fill(x, y + top, w, below - top, color);
        below = top;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tally(perfect: u32, great: u32, good: u32, poor: u32, miss: u32, max_combo: u32) -> Tally {
        Tally {
            perfect,
            great,
            good,
            poor,
            miss,
            max_combo,
            ..Tally::default()
        }
    }

    #[test]
    fn rank_follows_the_upstream_thresholds() {
        // 全部 PERFECT：85 + 15 = 100
        assert_eq!(Rank::of(&tally(100, 0, 0, 0, 0, 100)), Rank::SS);
        // PERFECT 90、GREAT 10、最大コンボ 100：76.5 + 3.5 + 15 = 95
        assert_eq!(Rank::of(&tally(90, 10, 0, 0, 0, 100)), Rank::SS);
        // PERFECT 80、GREAT 20、最大コンボ 50：68 + 7 + 7.5 = 82.5
        assert_eq!(Rank::of(&tally(80, 20, 0, 0, 0, 50)), Rank::S);
        // PERFECT 50、GOOD 50、最大コンボ 10：42.5 + 1.5 = 44
        assert_eq!(Rank::of(&tally(50, 0, 50, 0, 0, 10)), Rank::E);
        // PERFECT 50、GREAT 10、MISS 40、最大コンボ 30：42.5 + 3.5 + 4.5 = 50.5
        assert_eq!(Rank::of(&tally(50, 10, 0, 0, 40, 30)), Rank::D);
        assert_eq!(Rank::of(&Tally::default()), Rank::E);
    }

    #[test]
    fn clear_kinds() {
        assert_eq!(Clear::of(&tally(10, 0, 0, 0, 0, 10), 10), Clear::Excellent);
        assert_eq!(Clear::of(&tally(8, 1, 1, 0, 0, 10), 10), Clear::FullCombo);
        assert_eq!(Clear::of(&tally(9, 0, 0, 0, 1, 9), 10), Clear::Cleared);
        assert_eq!(Clear::of(&Tally::default(), 0), Clear::Cleared);
    }

    fn info(rate: f64, best: Option<BestScore>, practice: bool) -> ResultInfo {
        ResultInfo {
            player: String::new(),
            title: "t".into(),
            artist: "a".into(),
            preimage: None,
            level: Some(6.5),
            tally: tally(9, 0, 0, 0, 1, 9),
            notes: 10,
            practice,
            through: None,
            drill: false,
            cleared: !practice,
            finish: Finish {
                score: 1000,
                rate,
                progress: "2".repeat(64),
                early: 3,
                late: 4,
                difficulty: 0,
            },
            best,
            compare: None,
            lag_counts: None,
        }
    }

    fn best(rate: Option<f64>) -> BestScore {
        BestScore {
            rate,
            score: None,
            progress: None,
        }
    }

    #[test]
    fn new_record_beats_the_previous_best_rate() {
        assert!(ResultView::new(info(70.0, Some(best(Some(60.0))), false)).new_record);
        // 同じなら新記録ではない
        assert!(!ResultView::new(info(60.0, Some(best(Some(60.0))), false)).new_record);
        // 初めて最後まで遊んだ
        assert!(ResultView::new(info(10.0, Some(best(None)), false)).new_record);
        // 記録が読めない、練習
        assert!(!ResultView::new(info(70.0, None, false)).new_record);
        assert!(!ResultView::new(info(70.0, Some(best(None)), true)).new_record);
        let mut slow = info(70.0, Some(best(None)), false);
        slow.through = Some(80);
        assert!(!ResultView::new(slow).new_record);
    }

    #[test]
    fn quitting_midway_is_not_a_record() {
        let mut i = info(70.0, Some(best(None)), false);
        i.cleared = false;
        let mut v = ResultView::new(i);
        assert!(!v.new_record);
        assert!(v.due_sounds().is_empty());
    }

    #[test]
    fn result_sound_first_then_new_record_later() {
        let mut v = ResultView::new(info(70.0, Some(best(None)), false));
        assert_eq!(v.due_sounds(), vec![Se::StageClear]);
        assert!(v.due_sounds().is_empty());
        v.entered -= NEW_RECORD_DELAY;
        assert_eq!(v.due_sounds(), vec![Se::NewRecord]);
    }

    #[test]
    fn new_records_are_captured_once_on_the_summary() {
        let mut v = ResultView::new(info(70.0, Some(best(None)), false));
        assert_eq!(v.record_capture_due(), None);
        v.entered -= CAPTURE_AT;
        v.turn();
        assert_eq!(v.record_capture_due(), None);
        v.turn();
        assert!(v.record_capture_due().is_some());
        assert_eq!(v.record_capture_due(), None);
        // 記録を更新していなければ残さない
        let mut v = ResultView::new(info(50.0, Some(best(Some(60.0))), false));
        v.entered -= CAPTURE_AT;
        assert_eq!(v.record_capture_due(), None);
    }

    #[test]
    fn practice_turns_to_the_lap_table() {
        let mut v = ResultView::new(info(0.0, None, true));
        assert_eq!(v.page, Page::Summary);
        v.turn();
        assert_eq!(v.page, Page::Analysis);
        let mut v = ResultView::new(info(70.0, None, false));
        assert_eq!(v.page, Page::Summary);
        v.turn();
        assert_eq!(v.page, Page::Analysis);
    }

    #[test]
    fn the_legend_shows_what_each_pad_does() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        // 2 回叩いて確かめる操作は「×2」を付けて出す
        let pads = |h: &[ui::Hint<'static>], what: &str| {
            h.iter()
                .find(|x| x.1.trim_start_matches("×2 ").starts_with(what))
                .map(|x| x.0.to_vec())
        };
        let twice = |h: &[ui::Hint<'static>], what: &str| {
            h.iter()
                .find(|x| x.1.trim_start_matches("×2 ").starts_with(what))
                .is_some_and(|x| x.1.starts_with("×2 "))
        };
        // 練習の結果：SD でもう一度、CY・RD・LC で練習メニューへ（選曲へは戻らない）
        let (play, practice) = (Kind::Play, Kind::Practice);
        let h = result_hints(Page::Summary, false, practice, None, false, None);
        assert_eq!(pads(&h, "もう一度"), Some(vec![Pad::SD]));
        assert_eq!(
            pads(&h, "練習メニューへ"),
            Some(vec![Pad::CY, Pad::RD, Pad::LC])
        );
        assert_eq!(pads(&h, "選曲へ"), None);
        assert_eq!(pads(&h, "周ごとの表"), Some(vec![Pad::HT, Pad::LT]));
        // 曲を通しての結果：ページは普通の演奏と同じ。CY・LC で練習メニューへ
        let h = result_hints(Page::Summary, false, Kind::Through, None, false, None);
        assert_eq!(pads(&h, "練習メニューへ"), Some(vec![Pad::CY, Pad::LC]));
        assert_eq!(pads(&h, "詳しい結果"), Some(vec![Pad::HT, Pad::LT]));
        for what in ["区間練習", "リプレイ", "選曲へ"] {
            assert_eq!(pads(&h, what), None, "{what}");
        }
        let h = result_hints(Page::Analysis, true, Kind::Through, None, false, None);
        assert_eq!(pads(&h, "選んだ所を練習"), Some(vec![Pad::RD]));
        // ふだんの結果：おすすめがあるときだけ FT を出す
        let advice = engine::lag::Advice {
            global: None,
            song: None,
            global_ms: 5,
            song_ms: 0,
            global_now: 0,
            song_now: 0,
        };
        let lag = LagResult {
            charts: Vec::new(),
            advice,
            applied: None,
            swapped: false,
        };
        let h = result_hints(Page::Summary, false, play, Some(&lag), true, None);
        assert_eq!(pads(&h, "区間練習"), Some(vec![Pad::RD]));
        assert_eq!(pads(&h, "リプレイ"), Some(vec![Pad::HH]));
        assert_eq!(pads(&h, "おすすめの補正にする"), Some(vec![Pad::FT]));
        for what in ["もう一度", "区間練習", "リプレイ", "おすすめの補正にする"]
        {
            assert!(twice(&h, what), "{what}");
        }
        assert!(!twice(&h, "選曲へ"));
        assert_eq!(
            pads(
                &result_hints(Page::Analysis, true, play, Some(&lag), true, None),
                "補正"
            ),
            None
        );
        let none = LagResult {
            advice: engine::lag::Advice {
                global_ms: 0,
                ..advice
            },
            ..lag
        };
        assert_eq!(
            pads(
                &result_hints(Page::Summary, false, play, Some(&none), false, None),
                "補正"
            ),
            None
        );
        // 記録に残らなかったプレイ（自動演奏で飛ばしたものなど）はリプレイを出さない
        assert_eq!(
            pads(
                &result_hints(Page::Summary, false, play, Some(&none), false, None),
                "リプレイ"
            ),
            None
        );
        // 拾ったチョークは、2 ページ目ではリプレイの代わりに HH（1 ページ目の HH はリプレイのまま）
        let h = result_hints(Page::Analysis, true, play, None, true, Some(false));
        assert_eq!(pads(&h, "チョークを確かめる"), Some(vec![Pad::HH]));
        assert!(twice(&h, "チョークを確かめる"));
        assert_eq!(pads(&h, "リプレイ"), None);
        let h = result_hints(Page::Analysis, true, play, None, true, Some(true));
        assert_eq!(pads(&h, "チョークを元に戻す"), Some(vec![Pad::HH]));
        let h = result_hints(Page::Summary, false, play, Some(&none), true, Some(false));
        assert_eq!(pads(&h, "チョーク"), None);
        assert_eq!(pads(&h, "リプレイ"), Some(vec![Pad::HH]));
        // 詳しい結果：HT・LT で練習する所を選んで RD で練習、FT で 1 ページ目に戻る
        let h = result_hints(Page::Analysis, true, play, None, true, None);
        assert_eq!(pads(&h, "練習する所を選ぶ"), Some(vec![Pad::HT, Pad::LT]));
        assert_eq!(pads(&h, "選んだ所を練習"), Some(vec![Pad::RD]));
        assert!(twice(&h, "選んだ所を練習"));
        assert_eq!(pads(&h, "スコアとランク"), Some(vec![Pad::FT]));
        // 苦手な所が無ければ、区間練習だけ
        let h = result_hints(Page::Analysis, false, play, None, true, None);
        assert_eq!(pads(&h, "練習する所を選ぶ"), None);
        assert_eq!(pads(&h, "区間練習"), Some(vec![Pad::RD]));
        assert_eq!(pads(&h, "スコアとランク"), Some(vec![Pad::FT]));
        // 足のパッドは使わない
        for page in [Page::Summary, Page::Analysis] {
            for kind in [Kind::Play, Kind::Practice, Kind::Through] {
                assert!(
                    result_hints(page, false, kind, None, kind == Kind::Play, None)
                        .iter()
                        .all(|h| !h.0.contains(&Pad::BD))
                );
            }
        }
    }
}
