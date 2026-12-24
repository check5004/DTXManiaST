//! 場面が変わった直後の入力を受け付けない門。
//!
//! 電子ドラムで遊ぶ人は、結果の画面などで何気なく叩き続けることが多い。前の画面で叩いた続きが
//! 次の画面に効くと、もう一度や練習が勝手に始まってしまう。そこで場面（画面と、重ねている練習メニュー・板）が
//! 変わったら、少しのあいだパッドを受け付けない。待つ時間は、新しい画面が見えてから数える（シャッターが
//! 開くまでは、変わったことが叩いている人に伝わっていないため）。
//!
//! - 決定や戻るなどの操作は、受け付けないあいだに叩いたら、叩くのを止めるまで延ばす
//! - 曲や項目を送るパッドは延ばさない（続けて叩いて送るので、時間がたてばすぐ効く）
//! - Esc も決定と同じにして、連打しても 1 画面ずつしか戻らない（選曲やタイトルの先、アプリの終了まで届かない）
//!
//! 同じ画面の中で移ったとき（BOX の出入り、設定の一覧の出入りなど）は、決定や戻るなどの操作だけを少し止める。

use std::time::{Duration, Instant};

/// 新しい場面が見えてから、パッドを受け付けない時間（結果の画面は、変わってから [`RESULT_SETTLE`] も待つ）。
/// Esc とマウス（クリックとホイール）は、場面が変わってから数える
pub const SCENE_SETTLE: Duration = Duration::from_millis(500);
pub const RESULT_SETTLE: Duration = Duration::from_millis(1000);
/// BOX に出入りしてから、決定や戻るを受け付けない時間
pub const BOX_SETTLE: Duration = Duration::from_millis(500);
/// 設定や練習メニューの中を 1 つ出入りしてから、決定や戻るを受け付けない時間。続けて奥へ進むこともあるので短く
pub const LEVEL_SETTLE: Duration = Duration::from_millis(300);
/// 受け付けないあいだに叩いたら、そこからこれだけ叩くのを止めるまで受け付けない（[`LEVEL_SETTLE`] は延ばさない）
pub const KEEP_QUIET: Duration = Duration::from_millis(400);

/// 今の場面。`screen` は画面の種類、`menu` は選曲に重ねる練習メニュー、`quick` は簡易設定・一時停止の板、
/// `mixer` はドラムの音のバランスと読むための板（`reader`）、`confirm` は「もう一度遊びますか？」などの確かめ（`pad_guard`）、
/// `check` は設定で叩くのを待っているところ（「叩いて確かめる」とパッドの割り当て）、`step` は初めての案内の区切り
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scene<K> {
    pub screen: K,
    pub menu: bool,
    pub quick: bool,
    pub mixer: bool,
    pub confirm: bool,
    /// 結果の画面（入ってきたときは、パッドを受け付けない時間を長くする）
    pub result: bool,
    /// 設定で、叩くのを待っている（終わった直後に、叩いた続きで「結果を送る」などを決めない）
    pub check: bool,
    /// 同じ画面の中の区切り（初めての案内の、段と、叩いて見つけた機器）
    pub step: usize,
    /// 同じ画面の中の、今いる段（設定の左の列・一覧・選択肢、結果のページなど）
    pub level: u32,
}

#[derive(Debug)]
pub struct InputGate<K> {
    scene: Option<Scene<K>>,
    /// 曲や項目を送るパッドを受け付ける時刻
    moves_from: Instant,
    /// 決定や戻るなどのパッドを受け付ける時刻（叩き続けているあいだは延びる）
    pads_from: Instant,
    /// 同じ画面の中で移ったあと、決定や戻るなどを受け付ける時刻と、そのあいだに叩いたら延ばすか
    acts_from: Instant,
    acts_extend: bool,
    /// マウスのクリックとホイールを受け付ける時刻
    clicks_from: Instant,
    esc_from: Instant,
}

impl<K: Copy + PartialEq> InputGate<K> {
    pub fn new(now: Instant) -> Self {
        Self {
            scene: None,
            moves_from: now,
            pads_from: now,
            acts_from: now,
            acts_extend: false,
            clicks_from: now,
            esc_from: now,
        }
    }

    /// 今の場面を見せる。変わっていれば、少しのあいだ受け付けない。
    /// `covered` は、まだシャッターが画面にかかっていて、新しい画面が見えていない。
    /// 板（一時停止・簡易設定）や確かめを開け閉めしただけなら Esc は止めない（Esc を続けて 2 回で演奏をやめられるように）。
    /// 場面が変わっていれば true（同じ画面の中の段だけなら false）
    pub fn observe(&mut self, scene: Scene<K>, covered: bool, now: Instant) -> bool {
        if covered {
            self.hold_pads(now + SCENE_SETTLE);
        }
        let Some(before) = self.scene.replace(scene) else {
            return false;
        };
        if before == scene {
            return false;
        }
        if before
            == (Scene {
                level: before.level,
                ..scene
            })
        {
            self.acts_from = self.acts_from.max(now + LEVEL_SETTLE);
            self.acts_extend = false;
            return false;
        }
        let settle = if scene.result && before.screen != scene.screen {
            RESULT_SETTLE
        } else {
            SCENE_SETTLE
        };
        self.hold_pads(now + settle);
        self.clicks_from = now + SCENE_SETTLE;
        if before.screen != scene.screen || before.menu != scene.menu {
            self.esc_from = self.esc_from.max(now + SCENE_SETTLE);
        }
        true
    }

    fn hold_pads(&mut self, until: Instant) {
        self.moves_from = self.moves_from.max(until);
        self.pads_from = self.pads_from.max(until);
    }

    /// BOX に出入りした。並ぶ曲が入れ替わるので、決定や戻るなどを少し止める
    pub fn hold_acts(&mut self, now: Instant) {
        self.acts_from = self.acts_from.max(now + BOX_SETTLE);
        self.acts_extend = true;
    }

    /// 曲や項目を送るパッドを受け付けてよいか。叩き続けていても延ばさない（決定や戻るのほうは延びる）
    pub fn step(&mut self, now: Instant) -> bool {
        pass(&mut self.pads_from, now);
        self.stepped(now >= self.moves_from, now)
    }

    /// マウス（ホイールと、下の説明の「上」「下」）で曲や項目を送ってよいか
    pub fn scroll(&mut self, now: Instant) -> bool {
        self.stepped(now >= self.clicks_from, now)
    }

    /// 送ったら、BOX に入った直後でもすぐ決められる
    fn stepped(&mut self, ok: bool, now: Instant) -> bool {
        if ok {
            self.acts_from = now;
        }
        ok
    }

    /// 決定や戻るなどのパッドを受け付けてよいか。まだなら、そこから [`KEEP_QUIET`] 延ばす
    pub fn act(&mut self, now: Instant) -> bool {
        if !pass(&mut self.pads_from, now) {
            return false;
        }
        if self.acts_extend {
            pass(&mut self.acts_from, now)
        } else {
            now >= self.acts_from
        }
    }

    /// 決定や戻るなどのパッドを受け付けるところか（見るだけで、延ばさない）
    pub fn open(&self, now: Instant) -> bool {
        now >= self.pads_from && now >= self.acts_from
    }

    /// 行やボタン、画面の下の説明のクリックを受け付けてよいか（ダブルクリックの 2 回目が、移った先に効かないように）
    pub fn click(&self, now: Instant) -> bool {
        now >= self.clicks_from && now >= self.acts_from
    }

    /// Esc を受け付けてよいか。まだなら、そこから [`KEEP_QUIET`] 延ばす
    pub fn esc(&mut self, now: Instant) -> bool {
        pass(&mut self.esc_from, now)
    }
}

fn pass(from: &mut Instant, now: Instant) -> bool {
    if now < *from {
        *from = (*from).max(now + KEEP_QUIET);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(screen: u8) -> Scene<u8> {
        Scene {
            screen,
            menu: false,
            quick: false,
            mixer: false,
            confirm: false,
            result: false,
            check: false,
            step: 0,
            level: 0,
        }
    }

    fn ms(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    /// 場面 0 を見せた門
    fn gate(t0: Instant) -> InputGate<u8> {
        let mut g = InputGate::new(t0);
        g.observe(scene(0), false, t0);
        g
    }

    /// `at` ミリ秒に場面 `to` へ変わり、0.4 秒かけてシャッターが開く
    fn opening(g: &mut InputGate<u8>, to: Scene<u8>, t0: Instant, at: u64) {
        for i in 0..=25 {
            g.observe(to, true, ms(t0, at + i * 16));
        }
        g.observe(to, false, ms(t0, at + 416));
    }

    #[test]
    fn hits_right_after_a_change_do_nothing_until_you_stop() {
        let t0 = Instant::now();
        let mut g = gate(t0);
        assert!(g.act(t0));
        g.observe(scene(1), false, ms(t0, 1000));
        // 叩き続けている（250ms ごと）あいだは受け付けない
        for i in 0..8 {
            assert!(!g.act(ms(t0, 1100 + i * 250)), "hit {i}");
        }
        // 最後に叩いてから 400ms 止めると受け付ける
        assert!(!g.act(ms(t0, 2850 + 350)));
        assert!(g.act(ms(t0, 3200 + 400)));
        // 叩かずに待っていれば 0.5 秒で受け付ける
        g.observe(scene(2), false, ms(t0, 5000));
        assert!(g.act(ms(t0, 5500)));
    }

    /// ホイールは、場面が変わった直後だけ受けない。クリックは、一覧が入れ替わった直後も受けない
    #[test]
    fn the_wheel_only_waits_for_a_new_screen() {
        let t0 = Instant::now();
        let mut g = gate(t0);
        opening(&mut g, scene(1), t0, 1000);
        assert!(!g.scroll(ms(t0, 1450)));
        assert!(g.scroll(ms(t0, 1500)));
        // 同じ画面の中で階層だけ変わった（設定の左の列から一覧へ、など）
        g.observe(
            Scene {
                level: 1,
                ..scene(1)
            },
            false,
            ms(t0, 3000),
        );
        assert!(!g.click(ms(t0, 3100)));
        assert!(g.scroll(ms(t0, 3100)));
    }

    #[test]
    fn pads_wait_until_the_new_screen_can_be_seen() {
        let t0 = Instant::now();
        // 変わってから 0.5 秒では、見えてからまだ 0.1 秒しかたっていない
        let mut g = gate(t0);
        opening(&mut g, scene(1), t0, 1000);
        assert!(!g.act(ms(t0, 1550)));
        // 見えてから 0.5 秒（変わってから 1 秒弱）で受け付ける
        let mut g = gate(t0);
        opening(&mut g, scene(1), t0, 1000);
        assert!(!g.open(ms(t0, 1880)));
        assert!(g.act(ms(t0, 1910)));
        // Esc とクリックは、変わってから 0.5 秒
        assert!(g.esc(ms(t0, 1500)));
        assert!(g.click(ms(t0, 1500)));
        assert!(!g.click(ms(t0, 1450)));
    }

    #[test]
    fn rolling_through_the_songs_starts_as_soon_as_the_wait_is_over() {
        let t0 = Instant::now();
        let mut g = gate(t0);
        opening(&mut g, scene(1), t0, 1000);
        // 画面が変わった直後から、曲を送るパッドを 80ms おきに叩き続けている
        let first = (0..40)
            .map(|i| 1100 + i * 80)
            .find(|&t| g.step(ms(t0, t)))
            .unwrap();
        assert!((1900..=1980).contains(&first), "{first}");
        // そのまま叩き続けた決定は効かず、止めてからなら効く
        assert!(!g.act(ms(t0, first + 80)));
        assert!(g.act(ms(t0, first + 80 + 400)));
    }

    #[test]
    fn the_result_screen_waits_longer() {
        let t0 = Instant::now();
        let result = Scene {
            result: true,
            ..scene(1)
        };
        let mut g = gate(t0);
        g.observe(result, false, t0);
        // 0.5 秒では受け付けない（ここで叩いたので、さらに 400ms 止めるまで）
        assert!(!g.act(ms(t0, 600)));
        assert!(!g.act(ms(t0, 900)));
        assert!(g.act(ms(t0, 1300)));
        // 結果の画面の中で確かめを開いたときは 0.5 秒（Esc は止めない）
        g.observe(
            Scene {
                confirm: true,
                ..result
            },
            false,
            ms(t0, 5000),
        );
        assert!(!g.act(ms(t0, 5100)));
        assert!(g.esc(ms(t0, 5100)));
        assert!(g.act(ms(t0, 5100 + 400)));
    }

    #[test]
    fn esc_twice_quits_from_the_pause_but_mashing_stops_at_the_next_screen() {
        let t0 = Instant::now();
        let mut g = gate(t0);
        // 1 回目の Esc で一時停止の板が開く。板を開いただけでは Esc は止めない
        assert!(g.esc(ms(t0, 3000)));
        g.observe(
            Scene {
                quick: true,
                ..scene(0)
            },
            false,
            ms(t0, 3000),
        );
        assert!(g.esc(ms(t0, 3120)));
        // 2 回目でやめて選曲へ。続けて押した Esc は、止めるまで受け付けない
        g.observe(scene(1), false, ms(t0, 3500));
        for i in 0..10 {
            assert!(!g.esc(ms(t0, 3550 + i * 120)), "press {i}");
        }
        assert!(g.esc(ms(t0, 3550 + 9 * 120 + 400)));
    }

    #[test]
    fn opening_a_panel_holds_the_pads_but_not_esc() {
        let t0 = Instant::now();
        let mut g = gate(t0);
        // RD で簡易設定を開いた直後の RD・CY は効かない（ライドを刻んでも区間練習へ進まない）
        let quick = Scene {
            quick: true,
            ..scene(0)
        };
        g.observe(quick, false, ms(t0, 1000));
        assert!(!g.act(ms(t0, 1250)));
        assert!(g.esc(ms(t0, 1250)));
        // その上にドラムの音のバランスを開いたときも
        g.observe(
            Scene {
                mixer: true,
                ..quick
            },
            false,
            ms(t0, 5000),
        );
        assert!(!g.act(ms(t0, 5250)));
    }

    #[test]
    fn entering_a_box_holds_select_and_back() {
        let t0 = Instant::now();
        let mut g = gate(t0);
        assert!(g.act(ms(t0, 1000)));
        g.hold_acts(ms(t0, 1000));
        // 続けて叩いた決定や戻る、ダブルクリックの 2 回目は効かない。Esc は止めない
        assert!(!g.click(ms(t0, 1150)));
        assert!(!g.act(ms(t0, 1200)));
        assert!(!g.act(ms(t0, 1550)));
        assert!(g.esc(ms(t0, 1550)));
        assert!(g.act(ms(t0, 1550 + 400)));
        // 曲を送るパッドはすぐ効き、送ったらすぐ決められる
        g.hold_acts(ms(t0, 5000));
        assert!(g.step(ms(t0, 5100)));
        assert!(g.act(ms(t0, 5200)));
    }

    #[test]
    fn moving_inside_the_settings_holds_only_for_a_moment() {
        let t0 = Instant::now();
        let at = |level| Scene { level, ..scene(3) };
        let mut g = InputGate::new(t0);
        g.observe(at(1), false, t0);
        g.observe(at(2), false, ms(t0, 1000));
        assert!(!g.act(ms(t0, 1100)));
        // そのあいだに叩いても延びない（続けて奥へ進める）
        assert!(!g.act(ms(t0, 1250)));
        assert!(g.act(ms(t0, 1300)));
        // 項目を送るパッドは止めない
        g.observe(at(1), false, ms(t0, 2000));
        assert!(g.step(ms(t0, 2050)));
    }

    #[test]
    fn finishing_a_check_holds_the_pads() {
        let t0 = Instant::now();
        let mut g = InputGate::new(t0);
        let config = scene(3);
        g.observe(
            Scene {
                check: true,
                ..config
            },
            false,
            t0,
        );
        // 確かめ終えた直後に叩き続けた CY で「結果を送る」を決めない。Esc は止めない
        g.observe(config, false, ms(t0, 5000));
        assert!(!g.act(ms(t0, 5100)));
        assert!(!g.step(ms(t0, 5150)));
        assert!(g.esc(ms(t0, 5100)));
        assert!(!g.act(ms(t0, 5300)));
        assert!(g.act(ms(t0, 5300 + 400)));
    }

    #[test]
    fn a_new_step_of_the_guide_holds_the_pads() {
        let t0 = Instant::now();
        let mut g = InputGate::new(t0);
        g.observe(scene(4), false, t0);
        g.observe(
            Scene {
                step: 1,
                ..scene(4)
            },
            false,
            ms(t0, 1000),
        );
        // 言語を決めた CY の続きで、次の段の行を決めない
        assert!(!g.act(ms(t0, 1200)));
        assert!(g.act(ms(t0, 1200 + 400)));
    }
}
