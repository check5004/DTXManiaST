//! OS に落とされる直前に、何が起きたかをファイルに書き残す（Windows だけ）。
//!
//! Rust の panic は `std::panic::set_hook` で分かるが、ドライバーや DLL の中のアクセス違反などは panic にならず、
//! 何も残さずに終わってしまう。Windows では、だれも受けなかった例外の最後に呼ばれる関数を登録できるので、
//! そこで例外の種類と、起きた場所（どの DLL の何バイト目か）を書く。書いたあとは、いつもどおり Windows に任せる。

use std::path::Path;

#[cfg(windows)]
mod seh;

/// `file` に書き残すようにする。書くのは `header`（1 行。改行つき）と、起きたことの 1 行。
/// ファイルがもうあれば続きに書く。登録できるのは 1 回だけで、Windows でなければ何もしない
pub fn install(file: &Path, header: &str) {
    #[cfg(windows)]
    seh::install(file, header);
    #[cfg(not(windows))]
    let _ = (file, header);
}
