//! ライドのベル（カップ）の音符の絵。7_chips_drums.png のライドのチップから、起動してから作る（スキンの画像は変えない）。
//! 音符に文字は書かず、流れていても一目で分かる形で分ける（2026-12-07、見本
//! https://claude.ai/artifact/984eNnNAjgmGhbKsfvRhQq ）。
//!
//! - 山: チップの真ん中の上に、ベルの丸い盛り上がりを付ける（シンバルを横から見た形）。色はライドのまま
//! - ひし形: チップの真ん中に白いひし形（楽譜でベルを書くときの印）
//! - 金色の山: 山を金色（真鍮のベルの色）にする
//!
//! どれがベルの音符かは [`crate::ride_bell`] が決める。

use image::{Rgba, RgbaImage};

use crate::rim_look::{CHIP_H, chip_bounds, crop, glow, over};

/// 7_chips_drums.png の 1 段目の、ライドのチップの切り出しの左と幅（play_view の `chip` と同じ）
pub const RD_CHIP_SX: u32 = 432;
pub const RD_CHIP_W: u32 = 48;

/// ライドのベルの音符の出し方（設定の並びと同じ）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BellLook {
    /// 真ん中にベルの山
    Dome,
    /// 真ん中に白いひし形
    Diamond,
    /// 金色の山
    GoldDome,
    /// 区別しない（普通のライドの音符と同じ。ベルを見分けもしない）
    Off,
}

impl BellLook {
    pub fn from_choice(i: usize) -> Self {
        match i {
            1 => Self::Diamond,
            2 => Self::GoldDome,
            3 => Self::Off,
            _ => Self::Dome,
        }
    }

    /// ベルの音符を見分けて別の見た目で出す
    pub fn shows(self) -> bool {
        self != Self::Off
    }

    /// [`bell_chips`] の絵のうち、この出し方の段の上の y（区別しないなら `None`）
    pub fn top(self) -> Option<f32> {
        let row = match self {
            Self::Dome => 0,
            Self::Diamond => 1,
            Self::GoldDome => 2,
            Self::Off => return None,
        };
        Some((row * CHIP_H) as f32)
    }
}

/// 7_chips_drums.png から、ベルの音符のチップを 3 通り縦に並べた絵（48 × 64 × 3 段）。
/// 並びは [`BellLook::top`]（山・ひし形・金色の山）
pub fn bell_chips(src: RgbaImage) -> RgbaImage {
    let chip = crop(&src, RD_CHIP_SX, 0, RD_CHIP_W, CHIP_H);
    let rows = [
        dome(&chip, &BLUE_DOME),
        diamond(&chip),
        dome(&chip, &GOLD_DOME),
    ];
    let mut out = RgbaImage::new(RD_CHIP_W, CHIP_H * rows.len() as u32);
    for (r, img) in rows.iter().enumerate() {
        for (x, y, p) in img.enumerate_pixels() {
            out.put_pixel(x, r as u32 * CHIP_H + y, *p);
        }
    }
    out
}

/// 山の色（縁・面・芯・光）
struct DomeColors {
    rim: [u8; 3],
    face: [u8; 3],
    core: [u8; 3],
    glow: [u8; 3],
}

/// ライドと同じ水色の山
const BLUE_DOME: DomeColors = DomeColors {
    rim: [10, 40, 80],
    face: [235, 248, 255],
    core: [150, 215, 255],
    glow: [200, 235, 255],
};

/// 金色の山
const GOLD_DOME: DomeColors = DomeColors {
    rim: [70, 44, 4],
    face: [252, 232, 170],
    core: [240, 186, 60],
    glow: [255, 215, 120],
};

/// 山の横の半径と縦の半径（ドット）
const DOME_RX: f32 = 9.5;
const DOME_RY: f32 = 8.5;

/// 山: チップの真ん中の上に丸い山を足す。山の下半分はチップで隠し、上だけを見せる。まわりを光らせる
fn dome(chip: &RgbaImage, c: &DomeColors) -> RgbaImage {
    let Some((l, t, r, _)) = chip_bounds(chip) else {
        return chip.clone();
    };
    let cx = (l + r) as f32 / 2.0;
    let top = t as f32 - DOME_RY + 3.0;
    let cy = top + DOME_RY;
    let mut d = RgbaImage::new(chip.width(), chip.height());
    ellipse(&mut d, cx, cy, DOME_RX + 1.5, DOME_RY + 1.5, c.rim);
    ellipse(&mut d, cx, cy, DOME_RX, DOME_RY, c.face);
    ellipse(&mut d, cx, cy, DOME_RX - 3.0, DOME_RY - 2.0, c.core);
    let mut out = glow(&d, 2, c.glow);
    over(&mut out, &d);
    over(&mut out, chip);
    out
}

/// ひし形: チップの真ん中に、黒い縁の白いひし形と水色の芯を重ね、まわりを光らせる
fn diamond(chip: &RgbaImage) -> RgbaImage {
    let Some((l, t, r, b)) = chip_bounds(chip) else {
        return chip.clone();
    };
    let (cx, cy) = ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0);
    let mut d = RgbaImage::new(chip.width(), chip.height());
    rhombus(&mut d, cx, cy, 11.0, 13.0, [10, 30, 60]);
    rhombus(&mut d, cx, cy, 8.5, 10.5, [255, 255, 255]);
    rhombus(&mut d, cx, cy, 4.0, 5.0, [190, 230, 255]);
    let mut out = chip.clone();
    over(&mut out, &glow(&d, 2, [220, 240, 255]));
    over(&mut out, &d);
    out
}

/// 真ん中 (`cx`, `cy`)、半径 `rx`・`ry` の楕円を色 `rgb` で重ねる（ふちはなめらかに）
fn ellipse(img: &mut RgbaImage, cx: f32, cy: f32, rx: f32, ry: f32, rgb: [u8; 3]) {
    shape(img, rgb, |px, py| {
        let (dx, dy) = ((px - cx) / rx, (py - cy) / ry);
        // 楕円の縁からのおおよその距離（ドット）
        (1.0 - (dx * dx + dy * dy).sqrt()) * rx.min(ry)
    });
}

/// 真ん中 (`cx`, `cy`)、横の半径 `hw`・縦の半径 `hh` のひし形を色 `rgb` で重ねる（ふちはなめらかに）
fn rhombus(img: &mut RgbaImage, cx: f32, cy: f32, hw: f32, hh: f32, rgb: [u8; 3]) {
    let edge = hw * hh / (hw * hw + hh * hh).sqrt();
    shape(img, rgb, |px, py| {
        (1.0 - ((px - cx).abs() / hw + (py - cy).abs() / hh)) * edge
    });
}

/// 縁からの距離（内側が正、ドット）が `inside` の形を、色 `rgb` で重ねる
fn shape(img: &mut RgbaImage, rgb: [u8; 3], inside: impl Fn(f32, f32) -> f32) {
    let mut layer = RgbaImage::new(img.width(), img.height());
    for (x, y, p) in layer.enumerate_pixels_mut() {
        let a = (inside(x as f32 + 0.5, y as f32 + 0.5) + 0.5).clamp(0.0, 1.0);
        if a > 0.0 {
            *p = Rgba([rgb[0], rgb[1], rgb[2], (a * 255.0).round() as u8]);
        }
    }
    over(img, &layer);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 7_chips_drums.png のライドの所に、横 36 × 縦 10 ドットの水色のチップがあるとした絵
    fn sheet() -> RgbaImage {
        let mut img = RgbaImage::new(718, 776);
        for y in 27..37 {
            for x in RD_CHIP_SX + 6..RD_CHIP_SX + 42 {
                img.put_pixel(x, y, Rgba([120, 200, 255, 255]));
            }
        }
        img
    }

    fn solid(img: &RgbaImage, x: u32, y: u32) -> bool {
        img.get_pixel(x, y)[3] > 200
    }

    #[test]
    fn rows() {
        let out = bell_chips(sheet());
        assert_eq!((out.width(), out.height()), (RD_CHIP_W, CHIP_H * 3));
        // 山: チップの上の真ん中に盛り上がりがあり、はしの上には無い
        assert!(solid(&out, 24, 22));
        assert!(!solid(&out, 8, 22));
        // チップの下には何も足さない
        assert!(!solid(&out, 24, 40));
        // ひし形: チップより上と下に、真ん中だけ白いひし形が出る。はしの上下には無い
        let dia = CHIP_H;
        assert!(solid(&out, 24, dia + 21) && solid(&out, 24, dia + 42));
        assert!(!solid(&out, 8, dia + 21));
        let p = out.get_pixel(24, dia + 26);
        assert!(p[0] > 200 && p[1] > 200 && p[2] > 200, "{p:?}");
        // 金色の山: 山は金色（赤が青より強い）、チップは水色のまま
        let gold = 2 * CHIP_H;
        let g = out.get_pixel(24, gold + 21);
        assert!(g[0] > g[2] + 60, "{g:?}");
        let c = out.get_pixel(10, gold + 32);
        assert!(c[2] > c[0], "{c:?}");
    }

    #[test]
    fn looks() {
        assert_eq!(BellLook::from_choice(0), BellLook::Dome);
        assert_eq!(BellLook::from_choice(3), BellLook::Off);
        assert!(!BellLook::Off.shows());
        assert_eq!(BellLook::Diamond.top(), Some(64.0));
        assert_eq!(BellLook::Off.top(), None);
    }
}
