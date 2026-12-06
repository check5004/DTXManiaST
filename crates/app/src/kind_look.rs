//! 特殊な音（スプラッシュ・チャイナ・クラップなど）の音符の絵。7_chips_drums.png の各レーンのチップから、
//! 起動してから作る（スキンの画像は変えない）。音符に文字は書かず、流れていても一目で分かる形と色で分ける。
//!
//! （2026-12-05 ユーザー「音符に文字を書かれても見えない、読めない、気が散る」。前は SPLASH・CHINA の札を付けていた）
//!
//! - スプラッシュ: 短いチップ（小さいシンバル）、白いチップ、またはその両方
//! - チャイナ: 両はしが上に反ったチップ（縁の反ったシンバル）、橙のチップ、またはその両方
//! - そのほか（カウベル・クラップなどを叩くとき）: 3 つに切ったチップ
//!
//! [`kind_chips`] は 7_chips_drums.png の 1 段目（チップ）と同じ並びで、段ごとに作り方を変えた絵を縦に重ねる。
//! レーンのチップの切り出しの左と幅はそのままで、段だけを [`KindLook::row`] で選ぶ。

use dtx::{DrumLane, SoundKind};
use egui::Color32;
use image::{Rgba, RgbaImage};

use crate::play_view::{hsv_to_rgb, rgb_to_hsv};
use crate::rim_look::{CHIP_H, capsule, chip_bounds, crop, glow, over, white};

/// 特殊な音の音符の出し方（設定の並びと同じ）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindLook {
    /// 形と色の両方（スプラッシュは短い白、チャイナは反った橙）
    Both,
    /// 形で分ける（色はレーンのまま）
    Shape,
    /// 色で分ける（形はそのまま）
    Color,
    /// 区別しない（置かれたレーンの普通の音符と同じ）
    Off,
}

/// [`kind_chips`] の段
const SHORT: u32 = 0;
const HORNS: u32 = 1;
const WHITE: u32 = 2;
const ORANGE: u32 = 3;
const SHORT_WHITE: u32 = 4;
const HORNS_ORANGE: u32 = 5;
const DASHES: u32 = 6;
const ROWS: u32 = 7;

/// チャイナの色（橙、色相の度）
const CHINA_HUE: f32 = 24.0;
/// 読み込みの画面の欄などで種類を表す色（スプラッシュの白とチャイナの橙。音符の色と同じ）
pub const SPLASH_COLOR: Color32 = Color32::from_rgb(236, 242, 250);
pub const CHINA_COLOR: Color32 = Color32::from_rgb(255, 140, 60);

/// 7_chips_drums.png の 1 段目の、レーンごとのチップの切り出しの左と幅
/// （BD・HH・SD・HT・LT・FT・CY・RD・LBD・LC・HH オープン・LP。play_view の `chip` と同じ）
const COLUMNS: [(u32, u32); 12] = [
    (0, 70),
    (70, 56),
    (126, 64),
    (190, 56),
    (246, 56),
    (302, 56),
    (358, 74),
    (432, 48),
    (480, 58),
    (538, 74),
    (612, 48),
    (660, 58),
];

impl KindLook {
    /// 設定「特殊な音の音符」の選んだ番号から
    pub fn from_choice(i: usize) -> Self {
        match i {
            1 => Self::Shape,
            2 => Self::Color,
            3 => Self::Off,
            _ => Self::Both,
        }
    }

    /// 種類 `kind` の音符の、[`kind_chips`] の絵の中の上（普通の音符と同じなら `None`）
    pub fn row(self, kind: SoundKind) -> Option<f32> {
        let r = match (self, kind) {
            (Self::Off, _) => return None,
            (Self::Shape, SoundKind::Splash) => SHORT,
            (Self::Shape, SoundKind::China) => HORNS,
            (Self::Color, SoundKind::Splash) => WHITE,
            (Self::Color, SoundKind::China) => ORANGE,
            (Self::Both, SoundKind::Splash) => SHORT_WHITE,
            (Self::Both, SoundKind::China) => HORNS_ORANGE,
            _ => DASHES,
        };
        Some((r * CHIP_H) as f32)
    }
}

/// レーン `lane` のいつものチップの、7_chips_drums.png の切り出しの左と幅（読み込みの画面の欄に音符の絵を出すとき）。
/// 演奏の画面はレーンの並びや設定で変わるので play_view の `chip` を使う
pub fn lane_src(lane: DrumLane) -> (f32, f32) {
    let (sx, w) = match lane {
        DrumLane::BD | DrumLane::LBD => COLUMNS[0],
        DrumLane::HH => COLUMNS[1],
        DrumLane::SD => COLUMNS[2],
        DrumLane::HT => COLUMNS[3],
        DrumLane::LT => COLUMNS[4],
        DrumLane::FT => COLUMNS[5],
        DrumLane::CY => COLUMNS[6],
        DrumLane::RD => COLUMNS[7],
        DrumLane::LC => COLUMNS[9],
        DrumLane::HHO => COLUMNS[10],
        DrumLane::LP => COLUMNS[11],
    };
    (sx as f32, w as f32)
}

/// 特殊な音の追加レーンのチップの、7_chips_drums.png の切り出しの左と幅（HH オープンの白いチップ）
pub fn extra_lane_src() -> (f32, f32) {
    let (sx, w) = COLUMNS[10];
    (sx as f32, w as f32)
}

/// 7_chips_drums.png から、特殊な音の音符のチップを段ごとに作った絵（元の幅 × 64 × 7 段）
pub fn kind_chips(src: RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::new(src.width(), CHIP_H * ROWS);
    for (sx, w) in COLUMNS {
        if sx + w > src.width() {
            continue;
        }
        let chip = crop(&src, sx, 0, w, CHIP_H);
        let rows: [RgbaImage; ROWS as usize] = [
            short(&chip),
            horns(&chip),
            white(&chip),
            hue(&chip, CHINA_HUE),
            white(&short(&chip)),
            horns(&hue(&chip, CHINA_HUE)),
            dashes(&chip),
        ];
        for (r, img) in rows.iter().enumerate() {
            put(&mut out, img, sx, r as u32 * CHIP_H);
        }
    }
    out
}

/// 短いチップ: 真ん中を切り取って両はしを寄せ、長さを元の 45 %（22 ドットより短くしない）にする
fn short(chip: &RgbaImage) -> RgbaImage {
    let Some((l, _, r, _)) = chip_bounds(chip) else {
        return chip.clone();
    };
    let len = r - l;
    let keep = ((len as f32 * 0.45).round() as u32).max(22).min(len);
    let d = (len - keep) / 2;
    let cx = (l + r) / 2;
    RgbaImage::from_fn(chip.width(), chip.height(), |x, y| {
        let from = if x < cx {
            x.checked_sub(d)
        } else {
            Some(x + d).filter(|&s| s < chip.width())
        };
        from.map_or(Rgba([0, 0, 0, 0]), |s| *chip.get_pixel(s, y))
    })
}

/// 反ったチップ: 両はしから上へ、少し外に開いて伸びる棒（チップと同じ色、芯は明るく）を足し、まわりを光らせる
fn horns(chip: &RgbaImage) -> RgbaImage {
    let Some((l, t, r, b)) = chip_bounds(chip) else {
        return chip.clone();
    };
    let rgb = body_color(chip, (l + r) / 2, t + 4);
    let lite = rgb.map(|c| ((u32::from(c) + 255) / 2) as u8);
    let cy = (t + b) as f32 / 2.0 - 1.0;
    let (l, r) = (l as f32 + 5.0, r as f32 - 5.0);
    let ends = [
        ((l, cy), (l - 3.0, cy - 11.0)),
        ((r, cy), (r + 3.0, cy - 11.0)),
    ];
    let mut bars = RgbaImage::new(chip.width(), chip.height());
    for (p0, p1) in ends {
        capsule(&mut bars, p0, p1, 3.0, rgb);
    }
    let mut out = glow(&bars, 2, rgb);
    over(&mut out, chip);
    for (p0, p1) in ends {
        capsule(&mut bars, p0, p1, 1.4, lite);
    }
    over(&mut out, &bars);
    out
}

/// 3 つに切ったチップ: 長さの 1/3 と 2/3 の所に、幅 5 ドットのすき間を空ける
fn dashes(chip: &RgbaImage) -> RgbaImage {
    let Some((l, _, r, _)) = chip_bounds(chip) else {
        return chip.clone();
    };
    let len = (r - l) as f32;
    let gaps: Vec<u32> = [1.0, 2.0]
        .iter()
        .map(|k| (l as f32 + len * k / 3.0).round() as u32 - 2)
        .collect();
    let mut out = chip.clone();
    for (x, _, p) in out.enumerate_pixels_mut() {
        if gaps.iter().any(|&g| (g..g + 5).contains(&x)) {
            *p = Rgba([0, 0, 0, 0]);
        }
    }
    out
}

/// 色相を `h` 度に回す（明るさと透明さはそのまま。色の薄い所は薄いまま）
fn hue(chip: &RgbaImage, h: f32) -> RgbaImage {
    // 白いチップ（HH オープンや追加レーン）は色相を回しても色が付かないので、色を塗る
    let seen: Vec<f32> = chip
        .pixels()
        .filter(|p| p[3] > 100)
        .map(|p| rgb_to_hsv(p[0], p[1], p[2]).1)
        .collect();
    let pale = !seen.is_empty() && seen.iter().sum::<f32>() / (seen.len() as f32) < 0.15;
    let mut out = chip.clone();
    for p in out.pixels_mut() {
        let [r, g, b, a] = p.0;
        if a == 0 {
            continue;
        }
        let (_, s, v) = rgb_to_hsv(r, g, b);
        let s = if pale {
            s.max(0.75)
        } else if s > 0.15 {
            (s * 1.1).min(1.0)
        } else {
            s
        };
        let (r, g, b) = hsv_to_rgb(h, s, v);
        *p = Rgba([r, g, b, a]);
    }
    out
}

/// チップの (`x`, `y`) の色（見えていなければ白）
fn body_color(chip: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = chip.get_pixel(x.min(chip.width() - 1), y.min(chip.height() - 1));
    if p[3] > 100 {
        [p[0], p[1], p[2]]
    } else {
        [255, 255, 255]
    }
}

/// `img` を `dst` の (`x`, `y`) に置く（はみ出した所は描かない）
fn put(dst: &mut RgbaImage, img: &RgbaImage, x: u32, y: u32) {
    for (i, j, p) in img.enumerate_pixels() {
        if let Some(d) = dst.get_pixel_mut_checked(x + i, y + j) {
            *d = *p;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 7_chips_drums.png の CY の所に、横 60 × 縦 12 ドットの青いチップがあるとした絵
    fn sheet() -> RgbaImage {
        let mut img = RgbaImage::new(718, 776);
        for y in 26..38 {
            for x in 358 + 7..358 + 67 {
                img.put_pixel(x, y, Rgba([80, 170, 250, 255]));
            }
        }
        img
    }

    fn solid(img: &RgbaImage, x: u32, y: u32) -> bool {
        img.get_pixel(x, y)[3] > 200
    }

    #[test]
    fn each_row_changes_the_cymbal_chip() {
        let out = kind_chips(sheet());
        assert_eq!(out.dimensions(), (718, CHIP_H * ROWS));
        let row = |r: u32| crop(&out, 358, r * CHIP_H, 74, CHIP_H);
        // 短い: 真ん中は残り、両はしは消える
        let s = row(SHORT);
        assert!(solid(&s, 37, 32));
        assert!(!solid(&s, 10, 32) && !solid(&s, 64, 32));
        // 反った: チップより上の両はしに棒、真ん中の上には無い
        let h = row(HORNS);
        assert!(solid(&h, 11, 20) && solid(&h, 63, 20));
        assert!(h.get_pixel(37, 20)[3] < 100);
        // 白と橙
        let w = row(WHITE).get_pixel(37, 32).0;
        assert!(w[0] > 220 && w[1] > 220 && w[2] > 220, "{w:?}");
        let o = row(ORANGE).get_pixel(37, 32).0;
        assert!(o[0] > 200 && o[2] < 120, "{o:?}");
        // 3 つに切った: 1/3 の所にすき間
        let d = row(DASHES);
        assert!(!solid(&d, 27, 32) && solid(&d, 20, 32) && solid(&d, 37, 32));
    }

    #[test]
    fn splash_and_china_differ_and_others_are_cut() {
        use SoundKind::*;
        assert_eq!(KindLook::Shape.row(Splash), Some(0.0));
        assert_eq!(KindLook::Shape.row(China), Some(64.0));
        assert_eq!(KindLook::Color.row(China), Some(192.0));
        assert_eq!(KindLook::Both.row(Splash), Some(256.0));
        assert_eq!(KindLook::Both.row(Clap), Some(384.0));
        assert_eq!(KindLook::Off.row(Splash), None);
        // 設定の並び（形と色・形・色・区別しない）
        assert_eq!(KindLook::from_choice(0), KindLook::Both);
        assert_eq!(KindLook::from_choice(3), KindLook::Off);
    }
}
