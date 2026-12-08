//! DTX 譜面の読み込み。
//!
//! 行の解釈は上流 DTXManiaNX（`CDTX.cs`）の動きと、DTX Web Editor（`src/dtx`）の実装にそろえている。
//! 上流のコードは移植せず、ふるまいだけを合わせて書き直したもの。

mod choke;
mod encoding;
mod extra_lane;
mod lane;
mod number;
mod parse;
mod ride_bell;
mod rim;
mod sound;
mod sound_kind;
mod tempo_cue;
mod timing;

pub use choke::{
    CHOKE_LANES, CHOKE_OFFSET, Choke, append_chokes, choke_channel, choke_lane, choke_lines,
    without_choke_lines,
};
pub use encoding::{DtxEncoding, decode};
pub use extra_lane::{EXTRA_LANE_KEYS, EXTRA_LANES, ExtraLanes};
pub use lane::DrumLane;
pub use number::{parse_base36x2, parse_hex2, parse_measure, parse_nx_number};
pub use parse::{Chart, Chip, Warning, parse};
pub use ride_bell::{RIDE_BELL_KEY, parse_ride_bells, ride_bell_name, ride_bells_value};
pub use rim::{RimName, is_rim_sound_name, rim_name};
pub use sound::{AutoChannel, AutoSound, LaneSound};
pub use sound_kind::{KindSet, SoundKind, sound_kind_of_name};
pub use tempo_cue::{TempoCue, TempoGuide};
pub use timing::{DrumNote, NotePos, TempoMap};

/// チャンネル番号（よく使うもの）
pub mod ch {
    pub const BGM: u8 = 0x01;
    pub const BAR_LENGTH: u8 = 0x02;
    pub const BPM: u8 = 0x03;
    pub const BPM_EX: u8 = 0x08;
    /// 動画（`#AVIzz`）をこの時刻から流す（上流 `EChannel.Movie`）
    pub const MOVIE: u8 = 0x54;
    /// 動画を画面いっぱいに流す（上流 `EChannel.MovieFull`。DTXManiaST は 0x54 と同じに扱う）
    pub const MOVIE_FULL: u8 = 0x5A;
}

/// バイト列を読んで譜面にする（文字コードの判定から）
pub fn load(bytes: &[u8]) -> Chart {
    let (text, _) = decode(bytes);
    parse(&text)
}
