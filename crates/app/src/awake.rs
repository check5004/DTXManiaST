//! 遊んでいる間は画面を消さない・スリープさせない。
//!
//! Windows と macOS は、キーボードやマウスをしばらく触らないと画面を消したりスリープしたりする。
//! 電子ドラムの MIDI はこの「触った」に数えられないので、パッドだけで遊んでいると途中で画面が消える。
//! そこで、演奏・リプレイ・曲の読み込みの間と、最後にパッドを叩いてから [`KEEP_AFTER_HIT`] の間は、
//! OS に画面を消さないよう頼む（動画のプレーヤーと同じ頼み方。Windows は SetThreadExecutionState）。
//! 頼むのも取り下げるのも、窓の動きを回しているスレッド（メインのスレッド）から行う。
//! Linux は頼むための部品（D-Bus）が大きいので、今は何もしない。

use std::time::{Duration, Instant};

/// 最後にパッドを叩いてから、画面を消さないでおく間。過ぎたら OS のふだんの設定に任せる
pub const KEEP_AFTER_HIT: Duration = Duration::from_secs(10 * 60);

pub struct Awake {
    /// 最後にパッドを叩いた時刻
    last_hit: Option<Instant>,
    /// 今、画面を消さないよう頼んでいるか
    on: bool,
    /// 頼めなかった（同じ失敗をログに何度も書かず、頼み直しもしない）。頼む先の無い OS では使わない
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    failed: bool,
    #[cfg(any(windows, target_os = "macos"))]
    guard: Option<keepawake::KeepAwake>,
}

impl Awake {
    pub fn new() -> Self {
        Self {
            last_hit: None,
            on: false,
            failed: false,
            #[cfg(any(windows, target_os = "macos"))]
            guard: None,
        }
    }

    /// パッドを叩いた
    pub fn hit(&mut self, now: Instant) {
        self.last_hit = Some(now);
    }

    /// 毎フレーム呼ぶ。`playing` は演奏（一時停止の板を開いていない）・リプレイ・曲の読み込みの間
    pub fn update(&mut self, playing: bool, now: Instant) {
        let want = wanted(playing, self.last_hit, now);
        if want != self.on {
            self.set(want);
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn set(&mut self, on: bool) {
        if !on {
            // 落とすと OS に頼んだ前の状態へ戻る
            self.guard = None;
            self.on = false;
            log::debug!("awake: released");
            return;
        }
        if self.failed {
            return;
        }
        match keepawake::Builder::default()
            .display(true)
            .idle(true)
            .reason("Playing drums")
            .app_name(crate::app_dirs::NAME)
            .create()
        {
            Ok(g) => {
                self.guard = Some(g);
                self.on = true;
                log::debug!("awake: keeping the display on");
            }
            Err(e) => {
                self.failed = true;
                log::warn!("awake: could not keep the display on: {e}");
            }
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn set(&mut self, on: bool) {
        // 頼む先が無いので、頼んだことにだけしておく（同じ判断を毎フレームしない）
        self.on = on;
    }
}

/// 画面を消さないでおくか
fn wanted(playing: bool, last_hit: Option<Instant>, now: Instant) -> bool {
    playing || last_hit.is_some_and(|t| now.saturating_duration_since(t) < KEEP_AFTER_HIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_while_playing_even_without_hits() {
        let now = Instant::now();
        assert!(wanted(true, None, now));
        assert!(!wanted(false, None, now));
    }

    #[test]
    fn kept_for_a_while_after_the_last_hit() {
        let hit = Instant::now();
        assert!(wanted(false, Some(hit), hit));
        assert!(wanted(
            false,
            Some(hit),
            hit + KEEP_AFTER_HIT - Duration::from_secs(1)
        ));
        assert!(!wanted(false, Some(hit), hit + KEEP_AFTER_HIT));
    }

    #[test]
    fn released_and_taken_again_as_wanted() {
        let mut a = Awake::new();
        let t0 = Instant::now();
        a.update(true, t0);
        assert!(a.on || a.failed);
        a.update(false, t0);
        assert!(!a.on);
        a.hit(t0);
        a.update(false, t0 + Duration::from_secs(5));
        assert!(a.on || a.failed);
        a.update(false, t0 + KEEP_AFTER_HIT);
        assert!(!a.on);
    }
}
