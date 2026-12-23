//! DTXManiaST のゲームの中核。画面にも OS にも依存しない部分だけを置く。
//!
//! - [`judge`] は叩いた時刻と音符の時刻を比べて判定する
//! - [`clock`] は音の再生位置と MIDI の受信時刻を、同じ「曲の時刻」にそろえる
//! - [`input`] は電子ドラムの MIDI を、レーンと叩き方にそろえる
//! - [`drum_models`] は電子ドラムの機種ごとの、工場出荷のノート番号（公式の資料から）
//! - [`analysis`] は記録から苦手な小節とフレーズを出す
//! - [`lag`] は記録のずれから補正の値をすすめる
//! - [`practice`] は練習の区間を周回ぶん並べ、セットごとに苦手の拍を数えて次の一手を決める
//! - [`practice_way`] は曲の練習のやり方（パート練習・お手本と交互・積み上げなど）の決まり
//! - [`stroke`] はスネアのヘッドとリムの打ち分けを見る
//! - [`drill`] は基礎練習の型を譜面にし、段ごとの出来と手ごとのずれをまとめる
//! - [`accent`] は叩く強さを、まわりのふつうの音と比べてアクセントが出たかを見る
//! - [`choke`] はシンバルのチョーク（握って止める）を、叩く音符とは別に判定する

pub mod accent;
pub mod analysis;
pub mod choke;
pub mod clock;
pub mod drill;
pub mod drum_models;
pub mod input;
pub mod judge;
pub mod lag;
pub mod practice;
pub mod practice_way;
pub mod ride_bell;
pub mod stroke;
pub mod tap;

pub use dtx::DrumLane;
