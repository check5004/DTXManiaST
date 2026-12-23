//! シンバルのチョーク（握って止める所）の印の絵。7_chips_drums.png の各レーンのチップから、
//! 起動してから作る（スキンの画像は変えない）。文字は使わず、レーンの色と形で見せる。
//!
//! - 白抜き: チップのふちだけを残し、中を暗くした形（止めて音が無いこと）
//! - 線: チップの真ん中を縦に通る細い線（叩いたシンバルが止める所まで鳴っていること）。上下に伸ばして描く
//! - 挟む形: 両はしから内へ向いた三角と、間を結ぶ細い線（シンバルを握ること）
//!
//! [`choke_marks`] は 7_chips_drums.png の 1 段目（チップ）と同じ並びで、段ごとに作り方を変えた絵を縦に重ねる。
//! レーンのチップの切り出しの左と幅はそのままで、段だけを選ぶ。

use image::{Rgba, RgbaImage};

use crate::rim_look::{CHIP_H, chip_bounds, crop, glow, over};

/// チョークの印の出し方（設定「チョークの印」の並びと同じ）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChokeLook {
    /// 叩くシンバルの音符から止める所まで線を伸ばし、先に挟む三角（線と挟む形を合わせたもの）
    #[default]
    LineClamp,
    /// 叩くシンバルの音符から止める所まで線を伸ばし、先に白抜き
    Line,
    /// 止める所に白抜きだけ
    Outline,
    /// 止める所に、両はしから挟む三角
    Clamp,
}

/// [`choke_marks`] の段
pub const HOLLOW_ROW: f32 = 0.0;
pub const CLAMP_ROW: f32 = CHIP_H as f32;
pub const LINE_ROW: f32 = (CHIP_H * 2) as f32;
const ROWS: u32 = 3;

/// 7_chips_drums.png の 1 段目の、印を作るチップの切り出しの左と幅（右シンバル・ライド・左シンバル・
/// 追加レーンに使う HH オープンの白いチップ。play_view の `chip` と同じ）
const COLUMNS: [(u32, u32); 4] = [(358, 74), (432, 48), (538, 74), (612, 48)];

/// 白抜きのふちの太さ（ドット）
const RING: i32 = 4;

impl ChokeLook {
    /// 設定「チョークの印」の選んだ番号から
    pub fn from_choice(i: usize) -> Self {
        match i {
            1 => Self::Line,
            2 => Self::Outline,
            3 => Self::Clamp,
            _ => Self::LineClamp,
        }
    }

    /// 止める所に描く印の段
    pub fn mark_row(self) -> f32 {
        match self {
            Self::Line | Self::Outline => HOLLOW_ROW,
            Self::LineClamp | Self::Clamp => CLAMP_ROW,
        }
    }

    /// 叩くシンバルの音符から止める所まで線を伸ばすか
    pub fn draws_line(self) -> bool {
        matches!(self, Self::LineClamp | Self::Line)
    }
}

/// 7_chips_drums.png から、チョークの印を段ごとに作った絵（元の幅 × 64 × 3 段）
pub fn choke_marks(src: RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::new(src.width(), CHIP_H * ROWS);
    for (sx, w) in COLUMNS {
        if sx + w > src.width() {
            continue;
        }
        let chip = crop(&src, sx, 0, w, CHIP_H);
        for (r, img) in [hollow(&chip), clamp(&chip), line(&chip)]
            .iter()
            .enumerate()
        {
            put(&mut out, img, sx, r as u32 * CHIP_H);
        }
    }
    out
}

/// チップのいちばん見えている所の色（印の色に使う）
fn chip_color(chip: &RgbaImage) -> [u8; 3] {
    let (mut sum, mut n) = ([0u32; 3], 0u32);
    for p in chip.pixels().filter(|p| p[3] > 230) {
        for (s, c) in sum.iter_mut().zip(p.0) {
            *s += u32::from(c);
        }
        n += 1;
    }
    if n == 0 {
        return [255, 255, 255];
    }
    sum.map(|s| (s / n) as u8)
}

/// 白抜き: チップの形の内側（ふちから [`RING`] ドットより内）を暗く塗る。ふちの光はそのまま
fn hollow(chip: &RgbaImage) -> RgbaImage {
    let (w, h) = (chip.width() as i32, chip.height() as i32);
    let solid = |x: i32, y: i32| {
        x >= 0 && y >= 0 && x < w && y < h && chip.get_pixel(x as u32, y as u32)[3] > 150
    };
    let mut out = chip.clone();
    for y in 0..h {
        for x in 0..w {
            let inner = (-RING..=RING).all(|j| (-RING..=RING).all(|i| solid(x + i, y + j)));
            if inner {
                out.put_pixel(x as u32, y as u32, Rgba([16, 16, 24, 235]));
            }
        }
    }
    out
}

/// 挟む形: チップの両はしから内へ向いた三角（白い縁）と、間を結ぶ細い線。まわりをぼかして光らせる
fn clamp(chip: &RgbaImage) -> RgbaImage {
    let Some((l, t, r, b)) = chip_bounds(chip) else {
        return chip.clone();
    };
    let rgb = chip_color(chip);
    let cy = (t + b) as f32 / 2.0;
    let (l, r) = (l as f32 + 2.0, r as f32 - 2.0);
    let (half, depth) = (11.0, ((r - l) / 3.5).min(15.0));
    let tris = [
        [(l, cy - half), (l + depth, cy), (l, cy + half)],
        [(r, cy - half), (r - depth, cy), (r, cy + half)],
    ];
    let mut shape = RgbaImage::new(chip.width(), chip.height());
    let white = [255, 255, 255];
    for tri in tris {
        triangle(&mut shape, grow(tri, 1.2), white);
        triangle(&mut shape, tri, rgb);
    }
    for (x, y, p) in shape.enumerate_pixels_mut() {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        if px > l + depth - 1.0 && px < r - depth + 1.0 && (py - cy).abs() < 1.6 && p[3] == 0 {
            *p = Rgba([rgb[0], rgb[1], rgb[2], 235]);
        }
    }
    let mut out = glow(&shape, 3, rgb);
    over(&mut out, &shape);
    out
}

/// 線: チップの真ん中を上から下まで通る、幅 5 ドットの線（芯は明るく）。まわりをぼかして光らせる。
/// 描くときは上下に伸ばす
fn line(chip: &RgbaImage) -> RgbaImage {
    let Some((l, _, r, _)) = chip_bounds(chip) else {
        return chip.clone();
    };
    let rgb = chip_color(chip);
    let lite = rgb.map(|c| ((u32::from(c) + 255 * 2) / 3) as u8);
    let cx = (l + r) as f32 / 2.0;
    let mut bar = RgbaImage::new(chip.width(), chip.height());
    for (x, _, p) in bar.enumerate_pixels_mut() {
        let d = (x as f32 + 0.5 - cx).abs();
        if d < 2.5 {
            let c = if d < 1.0 { lite } else { rgb };
            *p = Rgba([c[0], c[1], c[2], 230]);
        }
    }
    // 上下のはしで光が切れないよう、ぼかしは横にだけ広げる
    let mut out = glow(&bar, 3, rgb);
    for x in 0..out.width() {
        let mid = *out.get_pixel(x, out.height() / 2);
        for y in 0..out.height() {
            out.put_pixel(x, y, mid);
        }
    }
    over(&mut out, &bar);
    out
}

/// 三角を重心から `k` ドット外へ広げたもの（白い縁に使う）
fn grow(tri: [(f32, f32); 3], k: f32) -> [(f32, f32); 3] {
    let (cx, cy) = (
        (tri[0].0 + tri[1].0 + tri[2].0) / 3.0,
        (tri[0].1 + tri[1].1 + tri[2].1) / 3.0,
    );
    tri.map(|(x, y)| {
        let (dx, dy) = (x - cx, y - cy);
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        (x + dx / len * k, y + dy / len * k)
    })
}

/// 三角を色 `rgb` で重ねる
fn triangle(img: &mut RgbaImage, tri: [(f32, f32); 3], rgb: [u8; 3]) {
    let side = |a: (f32, f32), b: (f32, f32), p: (f32, f32)| {
        (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
    };
    for (x, y, p) in img.enumerate_pixels_mut() {
        let q = (x as f32 + 0.5, y as f32 + 0.5);
        let s = [
            side(tri[0], tri[1], q),
            side(tri[1], tri[2], q),
            side(tri[2], tri[0], q),
        ];
        if s.iter().all(|&v| v >= 0.0) || s.iter().all(|&v| v <= 0.0) {
            *p = Rgba([rgb[0], rgb[1], rgb[2], 255]);
        }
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

    /// 横長の丸いチップ（色 `rgb`）の絵
    fn chip(rgb: [u8; 3]) -> RgbaImage {
        RgbaImage::from_fn(74, 64, |x, y| {
            if (10..64).contains(&x) && (26..38).contains(&y) {
                Rgba([rgb[0], rgb[1], rgb[2], 255])
            } else {
                Rgba([0, 0, 0, 0])
            }
        })
    }

    #[test]
    fn hollow_keeps_the_rim_and_darkens_the_inside() {
        let c = chip([60, 150, 250]);
        let h = hollow(&c);
        // ふちは元の色、真ん中は暗い
        assert_eq!(h.get_pixel(10, 32), c.get_pixel(10, 32));
        assert_eq!(h.get_pixel(37, 26), c.get_pixel(37, 26));
        assert_eq!(h.get_pixel(37, 32)[0], 16);
    }

    #[test]
    fn marks_sit_on_the_same_columns_as_the_chips() {
        let mut src = RgbaImage::new(718, 64);
        put(&mut src, &chip([60, 150, 250]), 358, 0);
        let m = choke_marks(src);
        assert_eq!(m.height(), 64 * 3);
        // 右シンバルの列の各段に、何か描いてある（ほかの列は空）
        for row in 0..3 {
            let any = |x0: u32| {
                (x0..x0 + 74).any(|x| (0..64).any(|y| m.get_pixel(x, row * 64 + y)[3] > 0))
            };
            assert!(any(358), "row {row}");
            assert!(!any(0), "row {row}");
        }
        // 線の段は上から下まで同じ（伸ばして描ける）
        let top = *m.get_pixel(358 + 37, 128);
        let bottom = *m.get_pixel(358 + 37, 191);
        assert_eq!(top, bottom);
        assert!(top[3] > 200);
    }
}
