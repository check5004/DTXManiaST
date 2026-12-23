//! NX と同じ 1280×720 の画面に、スキンの画像を NX と同じ座標で描く。
//!
//! - 窓の大きさに合わせて拡大し、縦横の比は保つ（余りは黒）
//! - 画像の一部を切り出し、拡大・透明度・加算合成（光る表現）を付けて描ける（NX の `CTexture.tDraw2D` と同じ使い方）
//! - スキンの画像はアプリに入れた NX のスキン（[`crate::skin`]）から読む
//!
//! 描画そのものは egui の Mesh で行う。egui は乗算済みアルファで合成するので、
//! 頂点の色のアルファを 0 にすると加算合成になる。

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Color32, Mesh, Pos2, Rect, Vec2, pos2, vec2};

use crate::jobs::Jobs;

/// NX の画面の幅と高さ
pub const W: f32 = 1280.0;
pub const H: f32 = 720.0;

/// GPU に載せた画像
#[derive(Clone)]
pub struct Tex {
    handle: egui::TextureHandle,
    /// 画像のピクセル数
    pub w: f32,
    pub h: f32,
}

impl Tex {
    /// 画像を GPU に載せる。GPU が扱えないほど大きければ縮めて載せる（`w`, `h` は元の大きさのまま）
    pub fn new(ctx: &egui::Context, name: &str, image: egui::ColorImage) -> Self {
        let [w, h] = image.size;
        let max = ctx.input(|i| i.max_texture_side).max(1);
        let image = if w.max(h) > max {
            log::warn!("{name}: {w}x{h} is larger than the GPU allows ({max}), shrinking");
            shrink(&image, w.max(h).div_ceil(max))
        } else {
            image
        };
        let handle = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
        Self {
            handle,
            w: w as f32,
            h: h as f32,
        }
    }

    /// 何度も描き替える絵（譜面の動画）を GPU に載せる。縮めないので、GPU が扱える大きさで渡す
    pub fn shared(ctx: &egui::Context, name: &str, image: Arc<egui::ColorImage>) -> Self {
        let [w, h] = image.size;
        Self {
            handle: ctx.load_texture(name, image, egui::TextureOptions::LINEAR),
            w: w as f32,
            h: h as f32,
        }
    }

    /// 絵を差し替える
    pub fn set(&mut self, image: Arc<egui::ColorImage>) {
        let [w, h] = image.size;
        self.handle.set(image, egui::TextureOptions::LINEAR);
        (self.w, self.h) = (w as f32, h as f32);
    }

    pub fn id(&self) -> egui::TextureId {
        self.handle.id()
    }
}

/// 画像を縦横 1/`k` にする（`k`×`k` の平均）
fn shrink(image: &egui::ColorImage, k: usize) -> egui::ColorImage {
    let [w, h] = image.size;
    let (nw, nh) = (w.div_ceil(k), h.div_ceil(k));
    let mut pixels = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for sy in y * k..((y + 1) * k).min(h) {
                for sx in x * k..((x + 1) * k).min(w) {
                    let p = image.pixels[sy * w + sx].to_array();
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += u32::from(v);
                    }
                    n += 1;
                }
            }
            let [r, g, b, a] = sum.map(|s| (s / n) as u8);
            pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }
    egui::ColorImage::new([nw, nh], pixels)
}

/// 画像のどこを切り出すか（NX の `Rectangle`）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Src {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn src(x: f32, y: f32, w: f32, h: f32) -> Src {
    Src { x, y, w, h }
}

/// 描き方
#[derive(Debug, Clone, Copy)]
pub struct Opt {
    /// 切り出す範囲（None なら全体）
    pub src: Option<Src>,
    /// 拡大率（NX の `vcScaleRatio`。左上を基準に広げる）
    pub sx: f32,
    pub sy: f32,
    /// 不透明度（0〜1。NX の `nTransparency / 255`）
    pub alpha: f32,
    /// 加算合成（NX の `b加算合成`）
    pub add: bool,
}

impl Default for Opt {
    fn default() -> Self {
        Self {
            src: None,
            sx: 1.0,
            sy: 1.0,
            alpha: 1.0,
            add: false,
        }
    }
}

/// NX の座標で描く画面
pub struct Canvas {
    painter: egui::Painter,
    origin: Pos2,
    scale: f32,
    /// 縮めて描く（(`.0`, `.1`) を軸に、横を `.2` 倍・縦を `.3` 倍。縮めないなら倍率 1）。特殊な音の追加レーンを
    /// 足して広がったレーンを元の幅に収めるときや、右の列を小さくするときに使う
    shrink: (f32, f32, f32, f32),
}

impl Canvas {
    /// `area`（egui の座標）の中に 1280×720 を収める。外側は黒で塗る
    pub fn new(painter: &egui::Painter, area: Rect) -> Self {
        painter.rect_filled(area, 0.0, Color32::BLACK);
        Self::overlay(painter, area)
    }

    /// 外側を塗らずに作る（ほかの層の上に重ねて描く）
    pub fn overlay(painter: &egui::Painter, area: Rect) -> Self {
        let scale = (area.width() / W).min(area.height() / H).max(0.01);
        let size = vec2(W * scale, H * scale);
        let origin = area.center() - size / 2.0;
        let painter = painter.with_clip_rect(Rect::from_min_size(origin, size));
        Self {
            painter,
            origin,
            scale,
            shrink: (0.0, 0.0, 1.0, 1.0),
        }
    }

    /// 同じ画面に、x = `left` を軸に横だけを `k` 倍に縮めて描く画面（`k` が 1 ならそのまま）
    pub fn squeezed(&self, left: f32, k: f32) -> Canvas {
        self.shrunk(left, 0.0, k, 1.0)
    }

    /// 同じ画面に、(`ax`, `ay`) を軸に横を `kx` 倍・縦を `ky` 倍に縮めて描く画面
    pub fn shrunk(&self, ax: f32, ay: f32, kx: f32, ky: f32) -> Canvas {
        Canvas {
            painter: self.painter.clone(),
            origin: self.origin,
            scale: self.scale,
            shrink: (ax, ay, kx, ky),
        }
    }

    /// 同じ画面に、濃さを `alpha`（0〜1）倍にして描く画面（選べないものを暗く見せるとき）
    pub fn faded(&self, alpha: f32) -> Canvas {
        let mut painter = self.painter.clone();
        painter.multiply_opacity(alpha);
        Canvas {
            painter,
            origin: self.origin,
            scale: self.scale,
            shrink: self.shrink,
        }
    }

    /// 縮め方を通した座標
    fn shrink_xy(&self, x: f32, y: f32) -> Vec2 {
        let (ax, ay, kx, ky) = self.shrink;
        vec2(ax + (x - ax) * kx, ay + (y - ay) * ky)
    }

    /// NX の 1 ピクセルが egui の何ポイントか
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn pos(&self, x: f32, y: f32) -> Pos2 {
        self.origin + self.shrink_xy(x, y) * self.scale
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let (_, _, kx, ky) = self.shrink;
        Rect::from_min_size(self.pos(x, y), vec2(w * kx, h * ky) * self.scale)
    }

    /// egui の座標を NX の座標に
    pub fn to_nx(&self, p: Pos2) -> Pos2 {
        let v: Vec2 = (p - self.origin) / self.scale;
        let (ax, ay, kx, ky) = self.shrink;
        pos2(
            ax + (v.x - ax) / kx.max(0.01),
            ay + (v.y - ay) / ky.max(0.01),
        )
    }

    pub fn painter(&self) -> &egui::Painter {
        &self.painter
    }

    /// 同じ座標のまま、描ける範囲だけ狭めた画面
    pub fn with_clip(&self, clip: Rect) -> Canvas {
        Canvas {
            painter: self.painter.with_clip_rect(clip),
            origin: self.origin,
            scale: self.scale,
            shrink: self.shrink,
        }
    }

    /// 画像全体を (x, y) に等倍で描く
    pub fn draw(&self, t: &Tex, x: f32, y: f32) {
        self.draw_opt(t, x, y, Opt::default());
    }

    /// 画像の一部を (x, y) に描く
    pub fn part(&self, t: &Tex, x: f32, y: f32, s: Src) {
        self.draw_opt(
            t,
            x,
            y,
            Opt {
                src: Some(s),
                ..Default::default()
            },
        );
    }

    pub fn draw_opt(&self, t: &Tex, x: f32, y: f32, o: Opt) {
        let full = src(0.0, 0.0, t.w, t.h);
        let mut s = o.src.unwrap_or(full);
        let (mut x, mut y) = (x, y);
        // 画像の外にはみ出す切り出しは、はみ出した分を描かない（D3D の描き方に合わせる）
        if s.x < 0.0 {
            x -= s.x * o.sx;
            s.w += s.x;
            s.x = 0.0;
        }
        if s.y < 0.0 {
            y -= s.y * o.sy;
            s.h += s.y;
            s.y = 0.0;
        }
        s.w = s.w.min(t.w - s.x);
        s.h = s.h.min(t.h - s.y);
        if s.w <= 0.0 || s.h <= 0.0 || o.alpha <= 0.0 {
            return;
        }
        let dest = self.rect(x, y, s.w * o.sx, s.h * o.sy);
        let uv = Rect::from_min_max(
            pos2(s.x / t.w, s.y / t.h),
            pos2((s.x + s.w) / t.w, (s.y + s.h) / t.h),
        );
        let a = (o.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = if o.add {
            Color32::from_rgba_premultiplied(a, a, a, 0)
        } else {
            Color32::from_rgba_premultiplied(a, a, a, a)
        };
        let mut mesh = Mesh::with_texture(t.id());
        mesh.add_rect_with_uv(dest, uv, color);
        self.painter.add(mesh);
    }

    /// 画像の一部を、中心を (cx, cy) に置いて拡大・回転して描く（NX の `tDraw3D` と同じ使い方）。
    /// `angle` は反時計回り（ラジアン）。拡大率がマイナスなら裏返す
    pub fn draw_rot(&self, t: &Tex, cx: f32, cy: f32, angle: f32, o: Opt) {
        let s = o.src.unwrap_or(src(0.0, 0.0, t.w, t.h));
        if s.w <= 0.0 || s.h <= 0.0 || o.alpha <= 0.0 {
            return;
        }
        let (hw, hh) = (s.w * o.sx / 2.0, s.h * o.sy / 2.0);
        let (sin, cos) = angle.sin_cos();
        // 画面は下向きが y なので、見た目で反時計回りにするには y の符号を逆にして回す
        let at = |dx: f32, dy: f32| self.pos(cx + dx * cos + dy * sin, cy - dx * sin + dy * cos);
        let (u0, v0) = (s.x / t.w, s.y / t.h);
        let (u1, v1) = ((s.x + s.w) / t.w, (s.y + s.h) / t.h);
        let a = (o.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = if o.add {
            Color32::from_rgba_premultiplied(a, a, a, 0)
        } else {
            Color32::from_rgba_premultiplied(a, a, a, a)
        };
        let mut mesh = Mesh::with_texture(t.id());
        for (dx, dy, u, v) in [
            (-hw, -hh, u0, v0),
            (hw, -hh, u1, v0),
            (hw, hh, u1, v1),
            (-hw, hh, u0, v1),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: at(dx, dy),
                uv: pos2(u, v),
                color,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        self.painter.add(mesh);
    }

    /// 四角を塗る（スキンが無いときの代わりなど）
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        self.painter.rect_filled(self.rect(x, y, w, h), 0.0, color);
    }

    /// 4 つの角（NX の座標、回る向きに並べる）を結んだ四角を塗る。回した板など
    pub fn quad(&self, corners: [(f32, f32); 4], color: Color32) {
        let mut mesh = Mesh::default();
        for (x, y) in corners {
            mesh.colored_vertex(self.pos(x, y), color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        self.painter.add(mesh);
    }

    /// 枠を描く
    pub fn frame(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        self.painter.rect_stroke(
            self.rect(x, y, w, h),
            0.0,
            egui::Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
    }

    /// 画面全体を色で覆う（フェード）
    pub fn cover(&self, color: Color32) {
        self.fill(0.0, 0.0, W, H, color);
    }
}

/// 画像のファイルを読む（曲の画像）
fn load_image(path: &Path, max_side: Option<u32>) -> Option<egui::ColorImage> {
    match image::open(path) {
        Ok(img) => Some(to_color_image(img, false, max_side)),
        Err(e) => {
            log::warn!("{}: {e}", path.display());
            None
        }
    }
}

/// スキンの画像を読む。`black_key` なら真っ黒のピクセルを透明にする（NX の `b黒を透過する`）
fn decode_skin_image(rel: &str, bytes: &[u8], black_key: bool) -> Option<egui::ColorImage> {
    match image::load_from_memory(bytes) {
        Ok(img) => Some(to_color_image(img, black_key, None)),
        Err(e) => {
            log::warn!("skin: {rel}: {e}");
            None
        }
    }
}

fn to_color_image(
    img: image::DynamicImage,
    black_key: bool,
    max_side: Option<u32>,
) -> egui::ColorImage {
    let img = match max_side {
        Some(m) if img.width().max(img.height()) > m => {
            img.resize(m, m, image::imageops::FilterType::Triangle)
        }
        _ => img,
    };
    let mut rgba = img.to_rgba8();
    if black_key {
        for p in rgba.pixels_mut() {
            // 上流（D3DX のカラーキー）と同じく、不透明な黒だけを抜く
            if p.0 == [0, 0, 0, 255] {
                p[3] = 0;
            }
        }
    }
    let size = [rgba.width() as usize, rgba.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}

/// NX のスキンの画像（アプリに入れたもの。一度読んだら覚えておく）
pub struct Skin {
    ctx: egui::Context,
    cache: RefCell<HashMap<(String, bool), Option<Tex>>>,
}

impl Skin {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            ctx: ctx.clone(),
            cache: RefCell::default(),
        }
    }

    /// 画像（`Graphics\5_bar.png` など NX の書き方でよい）
    pub fn tex(&self, rel: &str) -> Option<Tex> {
        self.tex_with(rel, false)
    }

    /// 無くてもよい画像（スキンに無ければ黙って None）
    pub fn tex_optional(&self, rel: &str) -> Option<Tex> {
        if !crate::skin::has(rel) {
            return None;
        }
        self.tex(rel)
    }

    /// スキンの画像 `rel` を `make` で描き換えた画像（`tag` で見分けて、一度作ったら覚えておく）
    pub fn tex_made(
        &self,
        rel: &str,
        tag: &str,
        make: fn(image::RgbaImage) -> image::RgbaImage,
    ) -> Option<Tex> {
        let name = format!("{rel}#{tag}");
        let key = (name.clone(), false);
        if let Some(t) = self.cache.borrow().get(&key) {
            return t.clone();
        }
        let tex = crate::skin::read(rel)
            .and_then(|bytes| match image::load_from_memory(&bytes) {
                Ok(img) => Some(img),
                Err(e) => {
                    log::warn!("skin: {rel}: {e}");
                    None
                }
            })
            .map(|img| {
                let made = make(img.to_rgba8());
                let size = [made.width() as usize, made.height() as usize];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, made.as_raw());
                Tex::new(&self.ctx, &name, image)
            });
        self.cache.borrow_mut().insert(key, tex.clone());
        tex
    }

    /// スキンの外の、アプリに入れた画像（`name` で見分けて、一度読んだら覚えておく）
    pub fn tex_built_in(&self, name: &str, bytes: &[u8]) -> Option<Tex> {
        let key = (format!("built-in/{name}"), false);
        if let Some(t) = self.cache.borrow().get(&key) {
            return t.clone();
        }
        let tex = decode_skin_image(name, bytes, false).map(|img| Tex::new(&self.ctx, name, img));
        self.cache.borrow_mut().insert(key, tex.clone());
        tex
    }

    fn tex_with(&self, rel: &str, black_key: bool) -> Option<Tex> {
        let key = (rel.to_owned(), black_key);
        if let Some(t) = self.cache.borrow().get(&key) {
            return t.clone();
        }
        let tex = match crate::skin::read(rel) {
            Some(bytes) => decode_skin_image(rel, &bytes, black_key),
            None => {
                log::warn!("skin: no {rel}");
                None
            }
        }
        .map(|img| Tex::new(&self.ctx, rel, img));
        self.cache.borrow_mut().insert(key, tex.clone());
        tex
    }
}

enum Slot {
    Ready(Tex, u64),
    Failed,
}

/// 曲の画像（ジャケット）を別のスレッドで読む。後で頼んだもの（今見えているもの）から読む
pub struct Images {
    ctx: egui::Context,
    jobs: Jobs<PathBuf, Option<egui::ColorImage>>,
    slots: HashMap<PathBuf, Slot>,
    frame: u64,
}

/// これより多く覚えたら、しばらく使っていないものを捨てる
const MAX_IMAGES: usize = 200;
/// 読むときに縮める大きさ（NX のジャケットの表示は最大 368 ピクセル）
const MAX_SIDE: u32 = 400;
/// 画像を読むスレッドの数
const IMAGE_THREADS: usize = 2;
/// これだけのフレームのあいだ頼み直されなかった画像は読まずに捨てる（速く送って通り過ぎた曲）
const STALE_FRAMES: u64 = 20;

impl Images {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            ctx: ctx.clone(),
            jobs: Jobs::new("image", IMAGE_THREADS, |path: &PathBuf| {
                load_image(path, Some(MAX_SIDE))
            }),
            slots: HashMap::new(),
            frame: 0,
        }
    }

    /// 読み終わったものを GPU に載せる。毎フレーム 1 回呼ぶ
    pub fn poll(&mut self) {
        self.frame += 1;
        for (path, img) in self.jobs.poll(self.frame.saturating_sub(STALE_FRAMES)) {
            let slot = match img {
                Some(img) => Slot::Ready(
                    Tex::new(&self.ctx, &path.to_string_lossy(), img),
                    self.frame,
                ),
                None => Slot::Failed,
            };
            self.slots.insert(path, slot);
        }
        if self.slots.len() > MAX_IMAGES {
            let frame = self.frame;
            self.slots
                .retain(|_, s| !matches!(s, Slot::Ready(_, used) if frame - *used > 60));
        }
    }

    /// 読めていれば画像。まだなら読むよう頼む（要るあいだは毎フレーム呼ぶ）
    pub fn get(&mut self, path: &Path) -> Option<Tex> {
        let t = self.ready(path);
        if t.is_none() && !self.slots.contains_key(path) {
            self.jobs.request(&path.to_owned(), self.frame);
        }
        t
    }

    /// 読めていれば画像（読むよう頼みはしない）
    pub fn ready(&mut self, path: &Path) -> Option<Tex> {
        match self.slots.get_mut(path) {
            Some(Slot::Ready(t, used)) => {
                *used = self.frame;
                Some(t.clone())
            }
            _ => None,
        }
    }

    /// 読めなかったか
    pub fn failed(&self, path: &Path) -> bool {
        matches!(self.slots.get(path), Some(Slot::Failed))
    }
}

/// 描くための道具一式（スキンの画像、文字、曲の画像）
pub struct Gfx {
    pub skin: Skin,
    pub texts: crate::text::Texts,
    pub images: Images,
    /// 今のフレームに出した操作の説明の、マウスで押せる所（NX の座標）
    presses: Vec<(Rect, Press)>,
}

/// マウスで押せる所を押したときにすること。行の番号などの意味は、それを描いた画面が決める
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// このパッドを叩いたことにする（画面の下の操作の説明）
    Pad(crate::settings_ui::Pad),
    /// このキーを押したことにする
    Key(winit::keyboard::KeyCode),
    /// 開いている確かめの「はい」（true）と「いいえ」
    Answer(bool),
    /// 一覧の、上から何番目かの行
    Row(usize),
    /// 一覧の行の値を、◀（-1）か ▶（1）の向きへ
    Step(usize, i8),
    /// 左の列の、上から何番目かの行
    Side(usize),
    /// 並んだ札から直に選ぶ（何番目の並びの、何個目か）
    Chip(usize, usize),
    /// 「始める」のボタン
    Start,
    /// 開いている板や窓の外
    Outside,
    /// 押したことは、その画面が自分で見る（ここでは、押せると分かるように矢印の形を変えるだけ）
    Own,
    /// 何も起こさない（上に重ねた板の下にある物を、押せないようにする）
    Nothing,
}

impl Press {
    /// 押すと何かが起きる（マウスの矢印を指の形にする）
    pub fn acts(self) -> bool {
        !matches!(self, Press::Outside | Press::Nothing)
    }
}

/// この描画のあいだの、マウスのようす（場所は NX の座標）
#[derive(Debug, Clone, Copy, Default)]
pub struct Pointer {
    /// ボタンを押し込んだ所
    pub pressed: Option<Pos2>,
    /// クリックした（押して、動かさずに離した）所
    pub clicked: Option<Pos2>,
    /// 押したまま
    pub down: bool,
    /// 指している所
    pub hover: Option<Pos2>,
    /// ホイールを回した行数（上が正）
    pub wheel: f32,
}

impl Pointer {
    pub fn read(ctx: &egui::Context, c: &Canvas) -> Self {
        ctx.input(|i| {
            let at = |on: bool| {
                let p = on.then(|| i.pointer.interact_pos()).flatten()?;
                Some(c.to_nx(p))
            };
            Self {
                pressed: at(i.pointer.primary_pressed()),
                clicked: at(i.pointer.primary_clicked()),
                down: i.pointer.primary_down(),
                hover: i.pointer.hover_pos().map(|p| c.to_nx(p)),
                wheel: i.events.iter().map(wheel_lines).sum(),
            }
        })
    }
}

/// ホイールを回した行数（上が正）
fn wheel_lines(e: &egui::Event) -> f32 {
    match e {
        egui::Event::MouseWheel { unit, delta, .. } => match unit {
            egui::MouseWheelUnit::Line => delta.y,
            egui::MouseWheelUnit::Page => delta.y * 10.0,
            egui::MouseWheelUnit::Point => delta.y / 40.0,
        },
        _ => 0.0,
    }
}

impl Gfx {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            skin: Skin::new(ctx),
            texts: crate::text::Texts::new(ctx),
            images: Images::new(ctx),
            presses: Vec::new(),
        }
    }

    /// フレームの初めに呼ぶ
    pub fn begin(&mut self, c: &Canvas, pixels_per_point: f32) {
        self.presses.clear();
        self.images.poll();
        self.texts.begin(c.scale() * pixels_per_point);
    }

    /// マウスで `rect`（NX の座標）を押すと、`press` を押したことにする
    pub fn pressable(&mut self, rect: Rect, press: Press) {
        self.presses.push((rect, press));
    }

    /// [`Self::pressable`] を、左上と大きさ（NX の座標）で
    pub fn clickable(&mut self, (x, y, w, h): (f32, f32, f32, f32), press: Press) {
        self.pressable(Rect::from_min_size(pos2(x, y), vec2(w, h)), press);
    }

    /// 画面いっぱいに置く。ここまでに描いた物は、もう押せない（重ねる板や窓を描く前に呼ぶ）
    pub fn block(&mut self, press: Press) {
        self.pressable(Rect::EVERYTHING, press);
    }

    /// 点（NX の座標）にある、押せるもの（重なっていれば、後から描いたほう）
    pub fn press_at(&self, p: Pos2) -> Option<Press> {
        let hit = self.presses.iter().rev().find(|(r, _)| r.contains(p));
        hit.map(|&(_, press)| press)
    }
}

/// 長い辺を `size` に合わせる拡大率（上流のジャケットの `fScalingFactor`）
pub fn fit_scale(t: &Tex, size: f32) -> f32 {
    (size / t.w).min(size / t.h)
}

/// 数字などを並べた画像から 1 文字ずつ切り出して描く（NX の `tDrawBPM` などと同じ）
pub struct Glyphs<'a> {
    /// 文字、切り出す範囲、次の文字までの幅
    pub table: &'a [(char, Src, f32)],
    /// 表に無い文字の幅
    pub missing: f32,
}

impl Glyphs<'_> {
    /// 並べたときの幅
    pub fn width(&self, text: &str) -> f32 {
        text.chars()
            .map(|ch| {
                self.table
                    .iter()
                    .find(|(k, _, _)| *k == ch)
                    .map_or(self.missing, |(_, _, adv)| *adv)
            })
            .sum()
    }

    pub fn draw(&self, c: &Canvas, t: Option<&Tex>, x: f32, y: f32, text: &str) {
        let mut x = x;
        for ch in text.chars() {
            match self.table.iter().find(|(k, _, _)| *k == ch) {
                Some((_, s, adv)) => {
                    if let Some(t) = t {
                        c.part(t, x, y, *s);
                    }
                    x += adv;
                }
                None => x += self.missing,
            }
        }
    }
}

/// NX の英数字の文字（上流 `CActDFPFont`：`Screen font dfp.png`、強調は `Screen font dfp em.png`。送りは幅 − 5）
pub const DFP: Glyphs<'static> = Glyphs {
    table: &[
        (' ', src(10.0, 3.0, 13.0, 27.0), 8.0),
        ('!', src(25.0, 3.0, 14.0, 27.0), 9.0),
        ('"', src(44.0, 3.0, 17.0, 27.0), 12.0),
        ('#', src(64.0, 3.0, 24.0, 27.0), 19.0),
        ('$', src(90.0, 3.0, 21.0, 27.0), 16.0),
        ('%', src(113.0, 3.0, 27.0, 27.0), 22.0),
        ('&', src(142.0, 3.0, 24.0, 27.0), 19.0),
        ('\'', src(171.0, 3.0, 11.0, 27.0), 6.0),
        ('(', src(192.0, 3.0, 16.0, 27.0), 11.0),
        (')', src(208.0, 3.0, 16.0, 27.0), 11.0),
        ('*', src(226.0, 3.0, 21.0, 27.0), 16.0),
        ('+', src(2.0, 31.0, 24.0, 27.0), 19.0),
        (',', src(27.0, 31.0, 11.0, 27.0), 6.0),
        ('-', src(41.0, 31.0, 13.0, 27.0), 8.0),
        ('.', src(55.0, 31.0, 11.0, 27.0), 6.0),
        ('/', src(68.0, 31.0, 21.0, 27.0), 16.0),
        ('0', src(91.0, 31.0, 20.0, 27.0), 15.0),
        ('1', src(117.0, 31.0, 14.0, 27.0), 9.0),
        ('2', src(134.0, 31.0, 21.0, 27.0), 16.0),
        ('3', src(157.0, 31.0, 20.0, 27.0), 15.0),
        ('4', src(179.0, 31.0, 20.0, 27.0), 15.0),
        ('5', src(202.0, 31.0, 19.0, 27.0), 14.0),
        ('6', src(224.0, 31.0, 20.0, 27.0), 15.0),
        ('7', src(4.0, 59.0, 19.0, 27.0), 14.0),
        ('8', src(24.0, 59.0, 20.0, 27.0), 15.0),
        ('9', src(47.0, 59.0, 19.0, 27.0), 14.0),
        (':', src(68.0, 59.0, 12.0, 27.0), 7.0),
        (';', src(81.0, 59.0, 13.0, 27.0), 8.0),
        ('<', src(96.0, 59.0, 20.0, 27.0), 15.0),
        ('=', src(116.0, 59.0, 17.0, 27.0), 12.0),
        ('>', src(133.0, 59.0, 20.0, 27.0), 15.0),
        ('?', src(156.0, 59.0, 20.0, 27.0), 15.0),
        ('A', src(177.0, 59.0, 23.0, 27.0), 18.0),
        ('B', src(203.0, 59.0, 21.0, 27.0), 16.0),
        ('C', src(227.0, 59.0, 22.0, 27.0), 17.0),
        ('D', src(2.0, 87.0, 22.0, 27.0), 17.0),
        ('E', src(26.0, 87.0, 22.0, 27.0), 17.0),
        ('F', src(48.0, 87.0, 22.0, 27.0), 17.0),
        ('G', src(72.0, 87.0, 22.0, 27.0), 17.0),
        ('H', src(97.0, 87.0, 24.0, 27.0), 19.0),
        ('I', src(122.0, 87.0, 13.0, 27.0), 8.0),
        ('J', src(136.0, 87.0, 20.0, 27.0), 15.0),
        ('K', src(157.0, 87.0, 24.0, 27.0), 19.0),
        ('L', src(183.0, 87.0, 20.0, 27.0), 15.0),
        ('M', src(206.0, 87.0, 26.0, 27.0), 21.0),
        ('N', src(233.0, 87.0, 23.0, 27.0), 18.0),
        ('O', src(2.0, 115.0, 24.0, 27.0), 19.0),
        ('P', src(28.0, 115.0, 21.0, 27.0), 16.0),
        ('Q', src(51.0, 115.0, 23.0, 27.0), 18.0),
        ('R', src(76.0, 115.0, 22.0, 27.0), 17.0),
        ('S', src(100.0, 115.0, 21.0, 27.0), 16.0),
        ('T', src(124.0, 115.0, 22.0, 27.0), 17.0),
        ('U', src(147.0, 115.0, 22.0, 27.0), 17.0),
        ('V', src(173.0, 115.0, 22.0, 27.0), 17.0),
        ('W', src(197.0, 115.0, 26.0, 27.0), 21.0),
        ('X', src(224.0, 115.0, 26.0, 27.0), 21.0),
        ('Y', src(4.0, 143.0, 23.0, 27.0), 18.0),
        ('Z', src(27.0, 143.0, 22.0, 27.0), 17.0),
        ('[', src(49.0, 143.0, 17.0, 27.0), 12.0),
        ('\\', src(66.0, 143.0, 25.0, 27.0), 20.0),
        (']', src(92.0, 143.0, 17.0, 27.0), 12.0),
        ('^', src(113.0, 143.0, 16.0, 27.0), 11.0),
        ('_', src(129.0, 143.0, 19.0, 27.0), 14.0),
        ('a', src(150.0, 143.0, 19.0, 27.0), 14.0),
        ('b', src(172.0, 143.0, 20.0, 27.0), 15.0),
        ('c', src(195.0, 143.0, 18.0, 27.0), 13.0),
        ('d', src(216.0, 143.0, 21.0, 27.0), 16.0),
        ('e', src(2.0, 171.0, 19.0, 27.0), 14.0),
        ('f', src(23.0, 171.0, 17.0, 27.0), 12.0),
        ('g', src(40.0, 171.0, 21.0, 27.0), 16.0),
        ('h', src(63.0, 171.0, 20.0, 27.0), 15.0),
        ('i', src(85.0, 171.0, 13.0, 27.0), 8.0),
        ('j', src(98.0, 171.0, 16.0, 27.0), 11.0),
        ('k', src(116.0, 171.0, 20.0, 27.0), 15.0),
        ('l', src(138.0, 171.0, 13.0, 27.0), 8.0),
        ('m', src(152.0, 171.0, 26.0, 27.0), 21.0),
        ('n', src(181.0, 171.0, 20.0, 27.0), 15.0),
        ('o', src(204.0, 171.0, 19.0, 27.0), 14.0),
        ('p', src(225.0, 171.0, 21.0, 27.0), 16.0),
        ('q', src(2.0, 199.0, 20.0, 27.0), 15.0),
        ('r', src(24.0, 199.0, 18.0, 27.0), 13.0),
        ('s', src(42.0, 199.0, 19.0, 27.0), 14.0),
        ('t', src(63.0, 199.0, 16.0, 27.0), 11.0),
        ('u', src(80.0, 199.0, 20.0, 27.0), 15.0),
        ('v', src(104.0, 199.0, 20.0, 27.0), 15.0),
        ('w', src(127.0, 199.0, 26.0, 27.0), 21.0),
        ('x', src(154.0, 199.0, 22.0, 27.0), 17.0),
        ('y', src(177.0, 199.0, 22.0, 27.0), 17.0),
        ('z', src(200.0, 199.0, 19.0, 27.0), 14.0),
        ('{', src(220.0, 199.0, 15.0, 27.0), 10.0),
        ('|', src(235.0, 199.0, 13.0, 27.0), 8.0),
        ('}', src(1.0, 227.0, 15.0, 27.0), 10.0),
        ('~', src(18.0, 227.0, 18.0, 27.0), 13.0),
    ],
    missing: 8.0,
};

impl Gfx {
    /// 見出しを日本語で描く（DFP の文字は英数字しか無いので）。DFP の文字と同じ高さに、白い太字に黒い縁で。
    /// 描いた幅を返す
    pub fn heading(&mut self, c: &Canvas, x: f32, y: f32, text: &str) -> f32 {
        let style = crate::text::Style {
            bold: true,
            ..crate::text::Style::edged(20.0, Color32::WHITE, Color32::BLACK, 2.0)
        };
        match self.texts.get(text, &style) {
            Some(t) => {
                t.draw(c, x, y + 3.0, 1.0, 1.0);
                t.w
            }
            None => 0.0,
        }
    }

    /// NX の英数字の文字で描く（ポップアップのメニューなど）。スキンに無ければふつうの文字で
    pub fn dfp(&mut self, c: &Canvas, x: f32, y: f32, text: &str, emphasized: bool) {
        let file = if emphasized {
            "Graphics/Screen font dfp em.png"
        } else {
            "Graphics/Screen font dfp.png"
        };
        match self.skin.tex_optional(file) {
            Some(t) => DFP.draw(c, Some(&t), x, y, text),
            None => {
                let color = if emphasized {
                    Color32::from_rgb(255, 170, 0)
                } else {
                    Color32::WHITE
                };
                let style = crate::text::Style::edged(20.0, color, Color32::BLACK, 2.0);
                if let Some(t) = self.texts.get(text, &style) {
                    t.draw(c, x, y + 3.0, 1.0, 1.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dfp_covers_printable_ascii() {
        // 上流の表には @ と ` が無い
        for ch in (' '..='~').filter(|c| !matches!(c, '@' | '`')) {
            assert!(DFP.table.iter().any(|(k, _, _)| *k == ch), "{ch}");
        }
        assert_eq!(DFP.width("AB"), DFP.width("A") + DFP.width("B"));
    }

    #[test]
    fn canvas_keeps_the_aspect_ratio() {
        let ctx = egui::Context::default();
        let painter = egui::Painter::new(
            ctx,
            egui::LayerId::background(),
            Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1200.0)),
        );
        let c = Canvas::new(
            &painter,
            Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1200.0)),
        );
        assert_eq!(c.scale(), 1.5);
        // 縦に余った 120 ポイントは上下に半分ずつ
        assert_eq!(c.pos(0.0, 0.0), pos2(0.0, 60.0));
        assert_eq!(c.pos(1280.0, 720.0), pos2(1920.0, 1140.0));
        assert_eq!(c.to_nx(pos2(960.0, 600.0)), pos2(640.0, 360.0));
    }

    #[test]
    fn shrink_averages_blocks() {
        let px = |v: u8| Color32::from_rgba_premultiplied(v, v, v, 255);
        // 3×2 を 1/2 に：端の半端なブロックはある分だけで平均する
        let img = egui::ColorImage::new(
            [3, 2],
            vec![px(0), px(100), px(50), px(200), px(100), px(150)],
        );
        let s = shrink(&img, 2);
        assert_eq!(s.size, [2, 1]);
        assert_eq!(s.pixels[0], px(100));
        assert_eq!(s.pixels[1], px(100));
    }
}
