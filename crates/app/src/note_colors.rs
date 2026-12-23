//! 音符の色（設定 ＞ 譜面 の「音符の色」）。色の見え方が人と違っても、となりのレーンの音符を見分けやすくする。
//!
//! 7_chips_drums.png のレーンの列ごとに、色相を変え、彩度と明るさを掛ける（形と模様はそのまま）。
//! 色は、赤と緑が見分けにくい見え方（1 型・2 型）と、青と黄が見分けにくい見え方（3 型）を
//! Machado らの式で計算して選んだ（となりに来るレーンの音符どうしの色の差が、どの見え方でも大きく残るように）。
//!
//! - 赤と緑を見分けやすく: 標準では HT（緑）・LT（赤）・FT（オレンジ）がほとんど同じ色に見えるので、
//!   HT を白、FT を青にする。CY は HH と同じ青なので、水色にして RD とも分ける
//! - 青と黄を見分けやすく: 標準では CY と RD（青と淡い青）、SD と FT（黄とオレンジ）が近いので、
//!   RD を白、FT を紫、CY を青緑にする
//!
//! 変えない列（BD・HH・SD・LT・LC・LP など）は標準のまま。パッドやレーンの光の色は変えない。

use crate::gfx::{Gfx, Tex};
use crate::play_view::{hsv_to_rgb, rgb_to_hsv};

/// 音符のチップの絵
const CHIPS: &str = "Graphics/7_chips_drums.png";

/// 音符の色の組
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotePalette {
    #[default]
    Standard,
    /// 赤と緑を見分けやすく
    RedGreen,
    /// 青と黄を見分けやすく
    BlueYellow,
}

impl NotePalette {
    /// 設定の選択肢の何番目か（[`crate::settings`] の NOTE_COLORS_CHOICES と同じ並び）
    pub fn from_choice(i: usize) -> Self {
        match i {
            1 => Self::RedGreen,
            2 => Self::BlueYellow,
            _ => Self::Standard,
        }
    }
}

/// 列の色の変え方
#[derive(Debug, Clone, Copy)]
struct Shift {
    /// 7_chips_drums.png の列の左と幅
    left: u32,
    width: u32,
    /// 色相（度）。None なら変えない
    hue: Option<f32>,
    /// 彩度に掛ける数（0 なら白・灰色）
    sat: f32,
    /// 明るさに掛ける数
    val: f32,
}

/// 7_chips_drums.png の列（play_view の `chip` と同じ）
const HT: (u32, u32) = (190, 56);
const FT: (u32, u32) = (302, 56);
const CY: (u32, u32) = (358, 74);
const RD: (u32, u32) = (432, 48);

const fn shift(col: (u32, u32), hue: Option<f32>, sat: f32, val: f32) -> Shift {
    Shift {
        left: col.0,
        width: col.1,
        hue,
        sat,
        val,
    }
}

const RED_GREEN: [Shift; 3] = [
    // HT: 緑 → 白
    shift(HT, None, 0.0, 1.12),
    // FT: オレンジ → 青
    shift(FT, Some(232.0), 1.1, 1.12),
    // CY: 青 → 水色
    shift(CY, Some(178.0), 1.2, 1.12),
];

const BLUE_YELLOW: [Shift; 3] = [
    // RD: 淡い青 → 白
    shift(RD, None, 0.0, 1.12),
    // FT: オレンジ → 紫
    shift(FT, Some(285.0), 1.3, 0.7),
    // CY: 青 → 青緑
    shift(CY, Some(170.0), 1.2, 1.0),
];

fn shifts(p: NotePalette) -> &'static [Shift] {
    match p {
        NotePalette::Standard => &[],
        NotePalette::RedGreen => &RED_GREEN,
        NotePalette::BlueYellow => &BLUE_YELLOW,
    }
}

/// 1 ドットの色を変える（透明さはそのまま）
fn shift_pixel(p: image::Rgba<u8>, s: &Shift) -> image::Rgba<u8> {
    let image::Rgba([r, g, b, a]) = p;
    if a == 0 {
        return p;
    }
    let (h, sat, v) = rgb_to_hsv(r, g, b);
    let (r, g, b) = hsv_to_rgb(
        s.hue.unwrap_or(h),
        (sat * s.sat).min(1.0),
        (v * s.val).min(1.0),
    );
    image::Rgba([r, g, b, a])
}

/// チップの絵の列ごとに色を変える
fn recolor(mut src: image::RgbaImage, p: NotePalette) -> image::RgbaImage {
    let (w, h) = src.dimensions();
    for s in shifts(p) {
        for x in s.left..(s.left + s.width).min(w) {
            for y in 0..h {
                let px = *src.get_pixel(x, y);
                src.put_pixel(x, y, shift_pixel(px, s));
            }
        }
    }
    src
}

fn red_green(src: image::RgbaImage) -> image::RgbaImage {
    recolor(src, NotePalette::RedGreen)
}

fn blue_yellow(src: image::RgbaImage) -> image::RgbaImage {
    recolor(src, NotePalette::BlueYellow)
}

/// 音符のチップの絵（標準でなければ、色を変えた絵を一度作って覚えておく）
pub fn chips(g: &Gfx, p: NotePalette) -> Option<Tex> {
    match p {
        NotePalette::Standard => g.skin.tex(CHIPS),
        NotePalette::RedGreen => g.skin.tex_made(CHIPS, "red_green", red_green),
        NotePalette::BlueYellow => g.skin.tex_made(CHIPS, "blue_yellow", blue_yellow),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chips_image() -> image::RgbaImage {
        let bytes = crate::skin::read(CHIPS).expect("the chips image");
        image::load_from_memory(&bytes).unwrap().to_rgba8()
    }

    /// 列のよく色の付いたドットの色相の真ん中（度）と、彩度の平均
    fn hue_of(img: &image::RgbaImage, col: (u32, u32)) -> (f32, f32) {
        let mut hues = Vec::new();
        let mut sats = 0.0_f32;
        let mut n = 0.0_f32;
        for x in col.0..col.0 + col.1 {
            for y in 0..64 {
                let image::Rgba([r, g, b, a]) = *img.get_pixel(x, y);
                if a < 200 {
                    continue;
                }
                let (h, s, _) = rgb_to_hsv(r, g, b);
                sats += s;
                n += 1.0;
                if s > 0.3 {
                    hues.push(h);
                }
            }
        }
        hues.sort_by(f32::total_cmp);
        (
            hues.get(hues.len() / 2).copied().unwrap_or(0.0),
            sats / n.max(1.0),
        )
    }

    #[test]
    fn standard_keeps_the_skin() {
        let src = chips_image();
        assert_eq!(recolor(src.clone(), NotePalette::Standard), src);
    }

    #[test]
    fn red_green_makes_the_toms_white_red_and_blue() {
        let out = red_green(chips_image());
        let (_, ht_sat) = hue_of(&out, HT);
        assert!(ht_sat < 0.05, "HT は白 ({ht_sat})");
        let (lt, _) = hue_of(&out, (246, 56));
        assert!(!(20.0..340.0).contains(&lt), "LT は赤のまま ({lt})");
        let (ft, _) = hue_of(&out, FT);
        assert!((230.0..250.0).contains(&ft), "FT は青 ({ft})");
        // 変えない列はそのまま
        let src = chips_image();
        assert_eq!(out.get_pixel(150, 30), src.get_pixel(150, 30));
    }

    #[test]
    fn blue_yellow_moves_ride_floor_tom_and_cymbal() {
        let out = blue_yellow(chips_image());
        let (_, rd_sat) = hue_of(&out, RD);
        assert!(rd_sat < 0.05, "RD は白 ({rd_sat})");
        let (ft, _) = hue_of(&out, FT);
        assert!((275.0..295.0).contains(&ft), "FT は紫 ({ft})");
        let (cy, _) = hue_of(&out, CY);
        assert!((160.0..180.0).contains(&cy), "CY は青緑 ({cy})");
    }
}
