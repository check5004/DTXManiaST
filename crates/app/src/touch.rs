//! 叩いた強さ（MIDI のベロシティ）で、叩いた音（譜面の音）の大きさを変える。
//!
//! 強さは決まった数でなく相対で見る（練習のアクセントと同じ考え方）。機器とパッドごとに「いつもの強さ」
//! （直近の打撃の強さの中央値）を覚え、いつもの強さで叩くと譜面どおりの大きさ、強く叩くと大きく、弱く叩くと
//! 小さく鳴らす。フィンガードラムのように全体に弱めの機器でも、ふだんの打ちで小さくなりすぎない。
//! 強さの届かない入力（キーボード）は、いつも譜面どおりの大きさ。
//!
//! いつもの強さはアプリを閉じても残す（設定の機器ごとの欄。[`crate::config::MidiDevice::usual_velocity`]）。

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::Hash;
use std::sync::Mutex;

/// 強さで音量を変える度合い（設定「叩く強さで音量を変える」）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Response {
    /// 変えない（譜面どおり）
    Off,
    /// 小さく（半分の強さで約 −6 dB）
    Low,
    /// ふつう（半分の強さで約 −10 dB）
    #[default]
    Normal,
    /// 大きく（半分の強さで約 −14 dB）
    High,
}

impl Response {
    /// 設定の選択肢の並び（[`crate::settings::HIT_DYNAMICS`]）
    pub const ALL: [Response; 4] = [Self::Off, Self::Low, Self::Normal, Self::High];

    /// 強さの比にかける指数（音量 = 比 ^ 指数）
    fn exponent(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Low => 1.0,
            Self::Normal => 1.6,
            Self::High => 2.3,
        }
    }
}

/// 強く叩いたときに上げる上限（いつもの強さの音から +4 dB）。音が割れないように
pub const MAX_GAIN: f32 = 1.585;
/// いつもの強さを決めるのに使う、直近の打撃の数（パッドごと）
const WINDOW: usize = 48;
/// これだけ叩くまでは、覚えておいた値か、その機器のほかのパッドから決める
const MIN_HITS: usize = 4;
/// キーボードで叩いたときの強さ
pub const KEYBOARD_VELOCITY: u8 = 100;
/// 何も分からないときのいつもの強さ（キーボードで叩いたときの強さと同じ）
pub const DEFAULT_USUAL: u8 = KEYBOARD_VELOCITY;

/// 強さ `velocity` を、いつもの強さ `usual` に比べた音量の倍率にする
pub fn gain(response: Response, velocity: u8, usual: f32) -> f32 {
    let k = response.exponent();
    if k == 0.0 {
        return 1.0;
    }
    let ratio = f32::from(velocity.max(1)) / usual.max(1.0);
    ratio.powf(k).min(MAX_GAIN)
}

/// 直近の強さ（古い順）。中央値がいつもの強さ
#[derive(Debug, Clone, Default)]
struct Recent(VecDeque<u8>);

impl Recent {
    fn push(&mut self, v: u8) {
        if self.0.len() == WINDOW {
            self.0.pop_front();
        }
        self.0.push_back(v);
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn median(&self) -> Option<f32> {
        median(self.0.iter().copied())
    }
}

fn median(values: impl Iterator<Item = u8>) -> Option<f32> {
    let mut v: Vec<u8> = values.collect();
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let n = v.len();
    Some(if n % 2 == 1 {
        f32::from(v[n / 2])
    } else {
        (f32::from(v[n / 2 - 1]) + f32::from(v[n / 2])) / 2.0
    })
}

/// いつもの強さを覚えるもの。`K` はパッドを見分けるもの（機器の名前とパッド、リプレイならレーン）
#[derive(Debug, Clone)]
pub struct Usual<K> {
    recent: HashMap<K, Recent>,
    /// 前に覚えた値（設定から）
    saved: HashMap<K, u8>,
}

impl<K> Default for Usual<K> {
    fn default() -> Self {
        Self {
            recent: HashMap::new(),
            saved: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> Usual<K> {
    /// パッド `key` のいつもの強さ。`group` は同じ機器のパッドか（直近が少ないときに、同じ機器のほかのパッドから決める）
    pub fn usual(&self, key: &K, group: impl Fn(&K) -> bool) -> f32 {
        if let Some(r) = self.recent.get(key)
            && r.len() >= MIN_HITS
            && let Some(m) = r.median()
        {
            return m;
        }
        if let Some(&v) = self.saved.get(key) {
            return f32::from(v);
        }
        // 同じ機器のほかのパッドの直近
        let mut all = self
            .recent
            .iter()
            .filter(|(k, _)| group(k))
            .flat_map(|(_, r)| r.0.iter().copied())
            .peekable();
        if all.peek().is_some()
            && let Some(m) = median(all)
        {
            return m;
        }
        f32::from(DEFAULT_USUAL)
    }

    /// パッド `key` を強さ `velocity` で叩いた。叩く前のいつもの強さに比べた音量の倍率を返す
    pub fn hit(
        &mut self,
        key: K,
        velocity: u8,
        response: Response,
        group: impl Fn(&K) -> bool,
    ) -> f32 {
        let usual = self.usual(&key, group);
        self.recent.entry(key).or_default().push(velocity);
        gain(response, velocity, usual)
    }

    /// 前に覚えた値を入れる
    pub fn seed(&mut self, saved: impl IntoIterator<Item = (K, u8)>) {
        self.saved.extend(saved);
    }

    /// 今のいつもの強さ（叩いて分かったパッドだけ）
    pub fn learned(&self) -> Vec<(K, u8)> {
        self.recent
            .iter()
            .filter(|(_, r)| r.len() >= MIN_HITS)
            .filter_map(|(k, r)| Some((k.clone(), r.median()?.round() as u8)))
            .collect()
    }
}

/// 電子ドラムやパッドのパッド（機器の名前、パッドの名前）
pub type PadKey = (String, String);

/// アプリ全体で 1 つ（曲をまたいで覚える）
struct State {
    response: Response,
    /// 強さが届く機器では、譜面の小さい音量の音符（ゴーストなど）を叩いた強さに任せる
    by_touch: bool,
    usual: Usual<PadKey>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = s.get_or_insert_with(|| State {
        response: Response::default(),
        by_touch: true,
        usual: Usual::default(),
    });
    f(state)
}

/// 設定の度合いと、譜面の強弱を叩いた強さに任せるかにする
pub fn set(response: Response, by_touch: bool) {
    with(|s| {
        s.response = response;
        s.by_touch = by_touch;
    });
}

/// 今の度合い
pub fn response() -> Response {
    with(|s| s.response)
}

/// 譜面の小さい音量の音符（ゴーストなど）を、叩いた強さに任せる（強さで音量を変えるときだけ）
pub fn by_touch() -> bool {
    with(|s| s.by_touch && s.response != Response::Off)
}

/// 機器 `device` のパッド `pad` を強さ `velocity` で叩いた。音量の倍率を返す。
/// 度合いが「変えない」なら None（譜面どおり。いつもの強さは覚えておく）
pub fn level(device: &str, pad: &str, velocity: u8) -> Option<f32> {
    with(|s| {
        let response = s.response;
        let g = s.usual.hit(
            (device.to_owned(), pad.to_owned()),
            velocity,
            response,
            |k| k.0 == device,
        );
        (response != Response::Off).then_some(g)
    })
}

/// 機器 `device` のパッド `pad` を強さ `velocity` で叩いたときの、いつもの強さに対する割合（1 がいつもの強さ）。
/// メニューの操作で使う。覚えはしない（曲を送る弱い連打で、いつもの強さが変わらないように）
pub fn strength(device: &str, pad: &str, velocity: u8) -> f32 {
    let key = (device.to_owned(), pad.to_owned());
    let usual = with(|s| s.usual.usual(&key, |k| k.0 == device));
    f32::from(velocity) / usual.max(1.0)
}

/// 記録した打撃（レーン、強さ。叩いた順）の音量の倍率。リプレイで使う。いつもの強さはその記録の中で覚える。
/// 強さが届かない入力で遊んだ記録（強さが全部キーボードと同じ）や、度合いが「変えない」なら全部 None
pub fn replay_levels<K: Eq + Hash + Clone>(hits: &[(K, u8)]) -> Vec<Option<f32>> {
    let response = response();
    let keyboard = hits.iter().all(|&(_, v)| v == KEYBOARD_VELOCITY);
    if response == Response::Off || keyboard {
        return vec![None; hits.len()];
    }
    let mut usual: Usual<K> = Usual::default();
    hits.iter()
        .map(|(k, v)| Some(usual.hit(k.clone(), *v, response, |_| true)))
        .collect()
}

/// 設定に残っていた機器ごとのいつもの強さ（機器の名前 → パッドの名前 → 強さ）を入れる
pub fn seed(saved: &BTreeMap<String, BTreeMap<String, u8>>) {
    with(|s| {
        s.usual.seed(saved.iter().flat_map(|(device, pads)| {
            pads.iter()
                .map(move |(pad, &v)| ((device.clone(), pad.clone()), v))
        }))
    });
}

/// 叩いて分かったいつもの強さ（機器の名前 → パッドの名前 → 強さ）。設定に残す
pub fn learned() -> BTreeMap<String, BTreeMap<String, u8>> {
    let mut out: BTreeMap<String, BTreeMap<String, u8>> = BTreeMap::new();
    for ((device, pad), v) in with(|s| s.usual.learned()) {
        out.entry(device).or_default().insert(pad, v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(g: f32) -> f32 {
        20.0 * g.log10()
    }

    #[test]
    fn the_usual_strength_plays_as_charted() {
        for r in Response::ALL {
            assert_eq!(gain(r, 80, 80.0), 1.0, "{r:?}");
        }
        // 変えないなら、どの強さでも同じ
        assert_eq!(gain(Response::Off, 20, 80.0), 1.0);
        assert_eq!(gain(Response::Off, 127, 80.0), 1.0);
    }

    #[test]
    fn half_the_usual_strength_is_quieter_by_the_response() {
        assert!((db(gain(Response::Low, 50, 100.0)) + 6.0).abs() < 0.1);
        assert!((db(gain(Response::Normal, 50, 100.0)) + 9.6).abs() < 0.1);
        assert!((db(gain(Response::High, 50, 100.0)) + 13.8).abs() < 0.1);
    }

    #[test]
    fn hard_hits_are_louder_up_to_a_limit() {
        let g = gain(Response::Normal, 110, 100.0);
        assert!(g > 1.1 && g < 1.2, "{g}");
        // フィンガードラムなど、いつもが弱い機器で思い切り叩いても +4 dB まで
        assert_eq!(gain(Response::High, 127, 40.0), MAX_GAIN);
        // 強さ 0 は来ないが、来ても無音で割り算しない
        assert!(gain(Response::Normal, 0, 0.0).is_finite());
    }

    #[test]
    fn the_usual_strength_follows_each_pad() {
        let mut u: Usual<&str> = Usual::default();
        let all = |_: &&str| true;
        // 最初は何も分からないので 100
        assert_eq!(u.usual(&"sd", all), 100.0);
        for v in [60, 64, 58, 62] {
            u.hit("sd", v, Response::Normal, all);
        }
        assert_eq!(u.usual(&"sd", all), 61.0);
        // まだ叩いていないパッドは、同じ機器のほかのパッドから
        assert_eq!(u.usual(&"bd", all), 61.0);
        assert_eq!(u.usual(&"bd", |k: &&str| *k == "bd"), 100.0);
        // いつもの強さで叩けば譜面どおり、弱く叩けば小さく
        assert_eq!(u.hit("sd", 61, Response::Normal, all), 1.0);
        assert!(u.hit("sd", 30, Response::Normal, all) < 0.4);
    }

    #[test]
    fn a_few_odd_hits_do_not_move_the_usual_strength() {
        let mut u: Usual<u8> = Usual::default();
        let all = |_: &u8| true;
        for _ in 0..20 {
            u.hit(1, 90, Response::Normal, all);
        }
        // ゴーストを何打か混ぜても、中央値なのでいつもの強さは変わらない
        for _ in 0..5 {
            u.hit(1, 20, Response::Normal, all);
        }
        assert_eq!(u.usual(&1, all), 90.0);
        // 直近だけ見るので、叩き方が変われば追いつく
        for _ in 0..WINDOW {
            u.hit(1, 70, Response::Normal, all);
        }
        assert_eq!(u.usual(&1, all), 70.0);
    }

    #[test]
    fn replays_learn_the_usual_strength_from_their_own_hits() {
        // キーボードで遊んだ記録は譜面どおり
        assert_eq!(replay_levels(&[(1, 100), (2, 100)]), vec![None, None]);
        let hits: Vec<(u8, u8)> = [60, 62, 58, 60, 60, 30].iter().map(|&v| (1, v)).collect();
        let levels = replay_levels(&hits);
        // 最初は何も分からないので 100 と比べ、そのあとは自分の打撃から
        assert!(levels[0].unwrap() < 1.0);
        assert_eq!(levels[4], Some(1.0));
        assert!(levels[5].unwrap() < 0.4);
    }

    #[test]
    fn saved_strengths_are_used_until_enough_hits() {
        let mut u: Usual<u8> = Usual::default();
        let all = |_: &u8| true;
        u.seed([(1, 70)]);
        assert_eq!(u.usual(&1, all), 70.0);
        u.hit(1, 100, Response::Normal, all);
        assert_eq!(u.usual(&1, all), 70.0);
        for _ in 0..MIN_HITS {
            u.hit(1, 100, Response::Normal, all);
        }
        assert_eq!(u.usual(&1, all), 100.0);
        assert_eq!(u.learned(), vec![(1, 100)]);
    }
}
