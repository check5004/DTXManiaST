//! アプリ全体で使うホスト時刻（起動からのマイクロ秒、単調）。

use std::sync::OnceLock;
use std::time::{Duration, Instant};

static EPOCH: OnceLock<Instant> = OnceLock::new();

fn epoch() -> Instant {
    *EPOCH.get_or_init(Instant::now)
}

/// 今のホスト時刻
pub fn host_us() -> i64 {
    instant_to_us(Instant::now())
}

pub fn instant_to_us(t: Instant) -> i64 {
    let e = epoch();
    if t >= e {
        t.duration_since(e).as_micros() as i64
    } else {
        -(e.duration_since(t).as_micros() as i64)
    }
}

/// ホスト時刻 `us` の [`Instant`]
pub fn us_to_instant(us: i64) -> Instant {
    let e = epoch();
    let d = Duration::from_micros(us.unsigned_abs());
    if us >= 0 {
        e + d
    } else {
        e.checked_sub(d).unwrap_or(e)
    }
}

pub fn duration_us(d: Duration) -> i64 {
    d.as_micros() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_times_round_trip_to_instants() {
        let now = Instant::now();
        let back = us_to_instant(instant_to_us(now));
        assert!(back.max(now) - back.min(now) < Duration::from_micros(2));
        let before = us_to_instant(instant_to_us(now) - 1_000_000);
        assert!(now - before >= Duration::from_micros(999_999));
    }
}
