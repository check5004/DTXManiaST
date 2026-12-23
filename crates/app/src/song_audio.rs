//! 曲ぜんたいを 1 本の音にまとめ、選んだ速度に伸ばしながら鳴らす（練習の「曲を通して」）。
//!
//! 4 分の曲をまるごと伸ばすには 10 秒以上かかるので、始める前に全部は作らない。別のスレッドで頭から順に伸ばし、
//! [`PIECE_SECONDS`] 秒ずつに切った音を、鳴らす時刻が近づいた順に出力へ渡す（[`SongAudio::due`]）。
//! 伸ばすのは鳴る速さの 20 倍ほどで進むので、始めに数秒ぶんできていれば（[`SongAudio::wait_for`]）足りなくならない。
//! 切った音どうしは 1 フレームも空かずにつながる（[`crate::audio::AudioOut::play_piece`]）。
//!
//! 持っておくのは今の前後だけにする（[`BEHIND_MS`] 前から [`AHEAD_MS`] 先まで）。4 分の曲を 25% で全部持つと
//! 370 MB になるため。先に作りすぎないよう、伸ばすスレッドは受け取るまで [`WAITING_PIECES`] 個で止まって待つ。

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

use timestretch::{
    Parameters, PreparedSession, ProcessStatus, SessionConfig, SessionError, SourceAccess,
    TempoRate,
};

use crate::audio::Sound;
use crate::stretch::{Pitch, cubic, stretched_frames};

/// 切った音 1 つの長さ（秒）
const PIECE_SECONDS: f64 = 2.0;
/// 今よりこれだけ先の音まで受け取っておく（ミリ秒）
const AHEAD_MS: f64 = 60_000.0;
/// 今よりこれだけ前の音は捨てる（ミリ秒）。一時停止から続けるときに戻る長さ（長くて 7 秒ほど）より長くする
const BEHIND_MS: f64 = 30_000.0;
/// できても受け取られていない音の数の上限
const WAITING_PIECES: usize = 2;
/// もとの音を一度に渡すフレーム数（音程ごと遅くするとき）
const FEED_FRAMES: usize = 4096;
/// 始める前に音ができるのを待つ時間の上限
const WAIT_LIMIT: Duration = Duration::from_secs(20);

/// 曲ぜんたいを選んだ速度に伸ばした 1 本の音。できた所から順に鳴らす
pub struct SongAudio {
    /// 1 本の音の頭の、演奏の時刻（ミリ秒）
    pub from_ms: f64,
    /// 切った音 1 つの長さ（フレームとミリ秒）
    piece_frames: usize,
    piece_ms: f64,
    /// 切った音の数
    count: usize,
    /// 持っている音（`first` 個目から順に）
    pieces: VecDeque<Sound>,
    first: usize,
    /// 次に出力へ渡す音が何個目か
    next: usize,
    rx: Receiver<Sound>,
}

impl SongAudio {
    /// `mix`（ステレオ、`rate` Hz、曲の速さのまま）を速度 `percent` に伸ばし始める。
    /// 伸ばした音の頭は、演奏の時刻 `from_ms` に鳴らす
    pub fn new(mix: Vec<f32>, from_ms: f64, rate: u32, percent: u32, pitch: Pitch) -> Self {
        let piece_frames = (f64::from(rate) * PIECE_SECONDS) as usize;
        let total = stretched_frames(mix.len() / 2, percent);
        let (tx, rx) = mpsc::sync_channel(WAITING_PIECES);
        let spawned = std::thread::Builder::new()
            .name("song stretch".into())
            .spawn(move || {
                let started = Instant::now();
                let mut cutter = Cutter {
                    tx,
                    buf: Vec::new(),
                    piece: piece_frames * 2,
                    sent: 0,
                };
                if run(&mix, rate, percent, pitch, total, &mut cutter) && cutter.finish() {
                    log::info!(
                        "the whole song is at {percent}% after {:.1}s",
                        started.elapsed().as_secs_f64()
                    );
                }
            });
        if let Err(e) = spawned {
            log::warn!("cannot start the song stretch thread: {e}");
        }
        Self {
            from_ms,
            piece_frames,
            piece_ms: piece_frames as f64 * 1000.0 / f64::from(rate),
            count: total.div_ceil(piece_frames),
            pieces: VecDeque::new(),
            first: 0,
            next: 0,
            rx,
        }
    }

    /// `k` 個目の音の頭の、演奏の時刻
    fn piece_from(&self, k: usize) -> f64 {
        self.from_ms + k as f64 * self.piece_ms
    }

    /// 持っている音の終わりが何個目か（次に受け取る音）
    fn end(&self) -> usize {
        self.first + self.pieces.len()
    }

    /// 演奏の時刻 `until_ms` までの音ができるのを待つ（始める前に、読み込みのスレッドで呼ぶ）
    pub fn wait_for(&mut self, until_ms: f64) {
        let started = Instant::now();
        while self.end() < self.count && self.piece_from(self.end()) < until_ms {
            let left = WAIT_LIMIT.saturating_sub(started.elapsed());
            match self.rx.recv_timeout(left) {
                Ok(s) => self.pieces.push_back(s),
                Err(e) => {
                    log::warn!("the slowed song is not ready: {e}");
                    return;
                }
            }
        }
    }

    /// できた音を `now_ms` のまわりの分だけ受け取り、もう鳴らさない音を捨てる
    fn poll(&mut self, now_ms: f64) {
        while self.end() < self.count && self.piece_from(self.end()) < now_ms + AHEAD_MS {
            match self.rx.try_recv() {
                Ok(s) => self.pieces.push_back(s),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // 伸ばすのをやめている（できた所までしか鳴らない）
                    log::warn!(
                        "the slowed song ends early: {} of {} pieces",
                        self.end(),
                        self.count
                    );
                    self.count = self.end();
                }
            }
        }
        while self.first < self.next
            && self.pieces.len() > 1
            && self.piece_from(self.first + 1) < now_ms - BEHIND_MS
        {
            self.pieces.pop_front();
            self.first += 1;
        }
    }

    /// 演奏の時刻 `until_ms` までに鳴り始める音のうち、まだ渡していないもの（音と、1 本の音の何フレーム目からか）。
    /// 間に合わなかった音は、できしだい返す（出力は、もう過ぎた所を飛ばして途中から鳴らす）
    pub fn due(&mut self, now_ms: f64, until_ms: f64) -> Vec<(Sound, usize)> {
        self.poll(now_ms);
        let mut out = Vec::new();
        while self.next < self.end() && self.piece_from(self.next) < until_ms {
            let sound = self.pieces[self.next - self.first].clone();
            out.push((sound, self.next * self.piece_frames));
            self.next += 1;
        }
        out
    }

    /// 演奏の時刻 `to_ms` へ飛んだ。そこを含む音から渡し直す（捨てた音より前へは戻れない）
    pub fn jump_to(&mut self, to_ms: f64) {
        let k = ((to_ms - self.from_ms) / self.piece_ms).floor().max(0.0) as usize;
        self.next = k.clamp(self.first, self.end());
    }
}

/// 伸ばした音を決まった長さに切り、できた順に送る
struct Cutter {
    tx: SyncSender<Sound>,
    buf: Vec<f32>,
    /// 1 つの長さ（サンプルの数。左右を合わせて）
    piece: usize,
    /// 送った数
    sent: usize,
}

impl Cutter {
    /// たまった分から、決まった長さになったものを送る。受け手がいなければ（演奏をやめた）false
    fn cut(&mut self) -> bool {
        while self.buf.len() >= self.piece {
            let rest = self.buf.split_off(self.piece);
            let full = std::mem::replace(&mut self.buf, rest);
            if self.tx.send(Sound::from_samples(full)).is_err() {
                return false;
            }
            self.sent += 1;
        }
        true
    }

    /// 残りを送る（最後の 1 つは短い）
    fn finish(mut self) -> bool {
        if !self.cut() {
            return false;
        }
        self.buf.is_empty()
            || self
                .tx
                .send(Sound::from_samples(std::mem::take(&mut self.buf)))
                .is_ok()
    }
}

/// 続けて受け取る音を、同じ割合で伸び縮みさせる（[`crate::stretch`] の `fit` を少しずつ行うもの）
struct Resampler {
    /// 出す 1 フレームで進む、受け取った音のフレーム数
    step: f64,
    /// 次に出すフレームと、全部で出すフレーム数
    next: usize,
    total: usize,
    /// 受け取った音のうち、まだ使う分（`head` フレーム目から）
    buf: Vec<f32>,
    head: usize,
}

impl Resampler {
    fn new(step: f64, total: usize) -> Self {
        Self {
            step,
            next: 0,
            total,
            buf: Vec::new(),
            head: 0,
        }
    }

    /// 続きの音 `src` を受け取り、出せる所まで `out` に足す。`end` なら続きはもう無い（最後のサンプルが続くものとする）
    fn feed(&mut self, src: &[f32], end: bool, out: &mut Vec<f32>) {
        self.buf.extend_from_slice(src);
        let have = (self.head + self.buf.len() / 2) as i64;
        while self.next < self.total {
            let pos = self.next as f64 * self.step;
            if !end && pos.floor() as i64 + 2 >= have {
                break;
            }
            let at = |i: i64, c: usize| {
                let i = i.min(have - 1).max(0) as usize;
                self.buf
                    .get((i.max(self.head) - self.head) * 2 + c)
                    .copied()
                    .unwrap_or(0.0)
            };
            out.extend(cubic(at, pos));
            self.next += 1;
        }
        // 次に使う 1 つ前のフレームより前は、もう使わない
        let keep = ((self.next as f64 * self.step).floor() as usize).saturating_sub(1);
        let drop = keep
            .saturating_sub(self.head)
            .min(self.buf.len() / 2)
            .min(have.max(0) as usize);
        self.buf.drain(..drop * 2);
        self.head += drop;
    }

    fn done(&self) -> bool {
        self.next >= self.total
    }
}

/// `src` を速度 `percent` に伸ばし、`total` フレームちょうどを `cutter` に渡す。受け手がいなくなったら false
fn run(
    src: &[f32],
    rate: u32,
    percent: u32,
    pitch: Pitch,
    total: usize,
    cutter: &mut Cutter,
) -> bool {
    let speed = f64::from(percent) / 100.0;
    if pitch == Pitch::Keep && percent != 100 {
        match keep_pitch(src, rate, speed, total, cutter) {
            Ok(alive) => return alive,
            Err(e) => {
                log::warn!("cannot keep the pitch at {percent}%: {e}");
                // 送り始めてからの失敗は、そこまでで終える（続きの音程が急に変わるので）
                if cutter.sent > 0 {
                    return false;
                }
                cutter.buf.clear();
            }
        }
    }
    let mut r = Resampler::new(speed, total);
    for chunk in src.chunks(FEED_FRAMES * 2) {
        r.feed(chunk, false, &mut cutter.buf);
        if !cutter.cut() {
            return false;
        }
    }
    r.feed(&[], true, &mut cutter.buf);
    cutter.cut()
}

/// 音程を保って伸ばす。`timestretch::render` と同じ手順を、できた分から渡しながら行う
fn keep_pitch(
    src: &[f32],
    rate: u32,
    speed: f64,
    total: usize,
    cutter: &mut Cutter,
) -> Result<bool, SessionError> {
    let mut session = PreparedSession::new(SessionConfig {
        source_sample_rate: rate,
        output_sample_rate: rate,
        channels: 2,
        parameters: Parameters::keylock(TempoRate::new(speed)?),
        source_access: SourceAccess::Seekable,
        source_frames: Some((src.len() / 2) as u64),
        ..Default::default()
    })?
    .activate();
    // 伸ばした長さには 0.2% ほどの端数が出る（5 分で 0.6 秒ずれる）ので、その分を戻してちょうどの長さにする
    let mut fit = Resampler::new(session.applied_parameters().achieved_stretch * speed, total);
    let mut block = vec![0.0; 1024 * 2];
    while !session.finished() && !fit.done() {
        match session.advance(32).status {
            ProcessStatus::Fault => {
                return Err(session.fault().unwrap_or(SessionError::InvalidState));
            }
            ProcessStatus::NeedSource => {
                let request = session.source_request().ok_or(SessionError::InvalidState)?;
                let from = request.start_frame as usize * 2;
                let to = (from + request.frames * 2).min(src.len());
                if from >= to {
                    session.finish_input()?;
                } else {
                    session.supply(request, &src[from..to])?;
                }
            }
            _ => {}
        }
        let stamp = session.read_output(&mut block)?;
        fit.feed(&block[..stamp.frames * 2], false, &mut cutter.buf);
        session.acknowledge(stamp.consumed(stamp.frames)?)?;
        if !cutter.cut() {
            return Ok(false);
        }
    }
    fit.feed(&[], true, &mut cutter.buf);
    Ok(cutter.cut())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// 曲の時刻 `at` 秒ごとに、1 kHz の短い音（10 ms）を置いた `seconds` 秒の音
    fn ticks(seconds: f64, at: &[f64]) -> Vec<f32> {
        let mut out = vec![0.0f32; (seconds * f64::from(RATE)) as usize * 2];
        for &t in at {
            let from = (t * f64::from(RATE)) as usize;
            for i in 0..480 {
                let v = (std::f64::consts::TAU * i as f64 / 48.0).sin() as f32 * 0.5;
                out[(from + i) * 2] = v;
                out[(from + i) * 2 + 1] = v;
            }
        }
        out
    }

    /// 全部できるまで受け取り、1 本につなぐ
    fn whole(a: &mut SongAudio) -> Vec<f32> {
        a.wait_for(f64::INFINITY);
        a.pieces.iter().flat_map(|s| s.samples().to_vec()).collect()
    }

    /// `near` 秒の前後 0.2 秒で、音の大きさの真ん中がどこにあるか（秒）
    fn center(samples: &[f32], near: f64) -> f64 {
        let r = f64::from(RATE);
        let range = ((near - 0.2) * r) as usize..((near + 0.2) * r) as usize;
        let (mut sum, mut at) = (0.0, 0.0);
        for f in range {
            let e = f64::from(samples[f * 2]).powi(2);
            sum += e;
            at += e * f as f64;
        }
        assert!(sum > 0.0, "no sound near {near}s");
        at / sum / r
    }

    #[test]
    fn the_slowed_song_keeps_time_to_the_end() {
        // 20 秒の曲を 80% にすると 25 秒。伸ばす端数（0.2% なら 50 ms）が残っていれば、終わりの方でずれる
        let at = [0.5, 7.0, 13.3, 19.0];
        for pitch in Pitch::ALL {
            let mut a = SongAudio::new(ticks(20.0, &at), -2000.0, RATE, 80, pitch);
            let out = whole(&mut a);
            assert_eq!(out.len() / 2, 25 * RATE as usize);
            for t in at {
                let want = (t + 0.005) / 0.8;
                let got = center(&out, want);
                assert!((got - want).abs() < 0.004, "{pitch:?} {t}: {got} {want}");
            }
        }
    }

    #[test]
    fn pieces_join_without_a_seam() {
        // 音程ごと遅くする 440 Hz のサイン波は、つなぎ目でも滑らか（隣との差が、サイン波の一番急な所を超えない）
        let src: Vec<f32> = (0..RATE as usize * 9)
            .flat_map(|i| {
                let v = (std::f64::consts::TAU * 440.0 * i as f64 / f64::from(RATE)).sin() as f32;
                [v, v]
            })
            .collect();
        let mut a = SongAudio::new(src, 0.0, RATE, 90, Pitch::Tape);
        let out = whole(&mut a);
        // 9 / 0.9 = 10 秒ちょうど、2 秒ずつ 5 つ
        assert_eq!((a.count, a.pieces.len()), (5, 5));
        assert_eq!(out.len() / 2, 10 * RATE as usize);
        let steepest = (std::f64::consts::TAU * 440.0 * 0.9 / f64::from(RATE)) as f32 * 1.01;
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        // 終わりの数フレームは、続きが無いので最後の音が続く
        for (i, w) in left[..left.len() - 4].windows(2).enumerate() {
            assert!((w[1] - w[0]).abs() < steepest, "{i}: {} {}", w[0], w[1]);
        }
        // 等速ならもとの音のまま
        let src = ticks(3.0, &[1.0]);
        let mut a = SongAudio::new(src.clone(), 0.0, RATE, 100, Pitch::Keep);
        assert_eq!(whole(&mut a), src);
    }

    #[test]
    fn pieces_come_in_order_and_again_after_a_jump() {
        // 40 秒ぶん（2 秒ずつ 20 個）、演奏の時刻 -2 秒から
        let mut a = SongAudio::new(
            vec![0.0; RATE as usize * 40 * 2],
            -2000.0,
            RATE,
            100,
            Pitch::Keep,
        );
        a.wait_for(f64::INFINITY);
        let at = |v: Vec<(Sound, usize)>| -> Vec<usize> {
            v.iter().map(|(_, f)| f / (RATE as usize * 2)).collect()
        };
        // 今から 1.5 秒先までに鳴り始める音
        assert_eq!(at(a.due(-2000.0, -500.0)), vec![0]);
        assert_eq!(at(a.due(-1000.0, 500.0)), vec![1]);
        assert_eq!(at(a.due(-500.0, 1000.0)), Vec::<usize>::new());
        assert_eq!(at(a.due(5000.0, 6500.0)), vec![2, 3, 4]);
        // 少し前へ戻ると、そこを含む音から渡し直す
        a.jump_to(3500.0);
        assert_eq!(at(a.due(3500.0, 5000.0)), vec![2, 3]);
        // 30 秒より前の音は捨てる。そこへ飛んでも、残っている音から
        a.due(36_500.0, 38_000.0);
        assert_eq!(a.first, 4);
        a.jump_to(0.0);
        assert_eq!(a.next, 4);
    }
}
