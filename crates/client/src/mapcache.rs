//! Кэш статичных слоёв карты: местность, неразведанные клетки, декор, реки,
//! сетка и затемнение «вне наблюдения». Собирается в мировых координатах один раз
//! и пересобирается только при изменении карты, тумана или заметной смене масштаба.
//! Каждый кадр рисуются готовые сетки (mesh) только видимых блоков — без тысяч
//! отдельных вызовов рисования (важно для карт 80×50 на встроенной графике и телефоне).

use crate::theme::*;
use crate::view::*;
use buildastrat_core::{GameState, Hex, Slot, Terrain};
use macroquad::miniquad as mq;
use macroquad::models::{Mesh, Vertex};
use macroquad::prelude::*;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Пределы одной сетки: индексы 16-битные (так надёжнее на телефонах с GLES2).
const MAX_V: usize = 65000;
const MAX_I: usize = 1 << 20;
/// Размер блока для отсечения невидимого (мировые единицы).
const BLOCK: f32 = 640.0;

/// Слои кэша в порядке отрисовки.
#[derive(Clone, Copy)]
pub enum Layer {
    /// Местность и неразведанные клетки.
    Base = 0,
    /// Декор в пустых слотах (только при приближении).
    Decor = 1,
    /// Спицы слотов (только при приближении и с сеткой).
    Spokes = 2,
    /// Реки и контуры клеток.
    Lines = 3,
    /// Затемнение разведанных, но не наблюдаемых клеток.
    Dark = 4,
    /// Неразведанные клетки (только в 3D: поверх рельефа).
    Fog = 5,
}
const LAYERS: usize = 6;

/// Построитель сеток с теми же фигурами, что и у macroquad.
#[derive(Default)]
pub struct Mb {
    meshes: Vec<Mesh>,
    v: Vec<Vertex>,
    i: Vec<u16>,
}

impl Mb {
    fn reserve(&mut self, nv: usize, ni: usize) -> u16 {
        if self.v.len() + nv > MAX_V || self.i.len() + ni > MAX_I {
            self.flush();
        }
        self.v.len() as u16
    }

    fn flush(&mut self) {
        if self.i.is_empty() {
            self.v.clear();
            return;
        }
        self.meshes.push(Mesh { vertices: std::mem::take(&mut self.v), indices: std::mem::take(&mut self.i), texture: None });
    }

    fn vx(&mut self, p: Vec2, c: Color) {
        self.v.push(Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, c));
    }

    pub fn tri(&mut self, a: Vec2, b: Vec2, c: Vec2, col: Color) {
        let o = self.reserve(3, 3);
        self.vx(a, col);
        self.vx(b, col);
        self.vx(c, col);
        self.i.extend([o, o + 1, o + 2]);
    }

    pub fn quad(&mut self, a: Vec2, b: Vec2, c: Vec2, d: Vec2, col: Color) {
        let o = self.reserve(4, 6);
        for p in [a, b, c, d] {
            self.vx(p, col);
        }
        self.i.extend([o, o + 1, o + 2, o, o + 2, o + 3]);
    }

    pub fn line(&mut self, a: Vec2, b: Vec2, w: f32, col: Color) {
        let d = b - a;
        let l = d.length();
        if l < 1e-4 {
            return;
        }
        let n = vec2(-d.y, d.x) / l * w * 0.5;
        self.quad(a + n, b + n, b - n, a - n, col);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: Color) {
        self.quad(vec2(x, y), vec2(x + w, y), vec2(x + w, y + h), vec2(x, y + h), col);
    }

    fn fan(&mut self, c: Vec2, rx: f32, ry: f32, n: usize, rot: f32, col: Color) {
        let o = self.reserve(n + 1, n * 3);
        self.vx(c, col);
        for k in 0..n {
            let a = rot + k as f32 / n as f32 * std::f32::consts::TAU;
            self.vx(c + vec2(a.cos() * rx, a.sin() * ry), col);
        }
        for k in 0..n {
            self.i.extend([o, o + 1 + k as u16, o + 1 + ((k + 1) % n) as u16]);
        }
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, col: Color) {
        self.fan(vec2(x, y), r, r, 14, 0.0, col);
    }

    pub fn ellipse(&mut self, x: f32, y: f32, w: f32, h: f32, col: Color) {
        self.fan(vec2(x, y), w, h, 16, 0.0, col);
    }

    pub fn finish(mut self) -> Vec<Mesh> {
        self.flush();
        self.meshes
    }
}

/// Сетка в памяти видеокарты: загружается один раз, рисуется одним вызовом.
struct GpuMesh {
    vb: mq::BufferId,
    ib: mq::BufferId,
    n: i32,
}

#[repr(C)]
struct GVert {
    pos: [f32; 2],
    color: [u8; 4],
}

struct Block {
    rect: Rect,
    layers: [Vec<GpuMesh>; LAYERS],
    /// 3D: рельеф и объёмный декор.
    terrain: Vec<crate::scene3d::Gpu3>,
    decor3: Vec<crate::scene3d::Gpu3>,
}

/// Что сейчас в кэше.
#[derive(Default)]
pub struct MapCache {
    probe: Option<(u64, u8, i32, u8)>,
    hash: u64,
    blocks: Vec<Block>,
    pipeline: Option<mq::Pipeline>,
    /// Сколько раз кэш собирался (для отладки производительности).
    pub rebuilds: u32,
}

const VERTEX: &str = r#"#version 100
attribute vec2 pos;
attribute vec4 color0;
uniform mat4 mvp;
varying lowp vec4 col;
void main() {
    gl_Position = mvp * vec4(pos, 0.0, 1.0);
    col = color0 / 255.0;
}
"#;

const FRAGMENT: &str = r#"#version 100
varying lowp vec4 col;
void main() {
    gl_FragColor = col;
}
"#;

fn ctx() -> &'static mut dyn mq::RenderingBackend {
    // SAFETY: доступ к контексту miniquad из главного потока, как в примерах macroquad.
    unsafe { get_internal_gl() }.quad_context
}

fn make_pipeline() -> mq::Pipeline {
    let ctx = ctx();
    let meta = mq::ShaderMeta { images: vec![], uniforms: mq::UniformBlockLayout { uniforms: vec![mq::UniformDesc::new("mvp", mq::UniformType::Mat4)] } };
    let shader = ctx.new_shader(mq::ShaderSource::Glsl { vertex: VERTEX, fragment: FRAGMENT }, meta).expect("шейдер карты");
    ctx.new_pipeline(
        &[mq::BufferLayout::default()],
        &[mq::VertexAttribute::new("pos", mq::VertexFormat::Float2), mq::VertexAttribute::new("color0", mq::VertexFormat::Byte4)],
        shader,
        mq::PipelineParams {
            color_blend: Some(mq::BlendState::new(mq::Equation::Add, mq::BlendFactor::Value(mq::BlendValue::SourceAlpha), mq::BlendFactor::OneMinusValue(mq::BlendValue::SourceAlpha))),
            alpha_blend: Some(mq::BlendState::new(mq::Equation::Add, mq::BlendFactor::Zero, mq::BlendFactor::One)),
            ..Default::default()
        },
    )
}

fn upload(m: Mesh) -> GpuMesh {
    let ctx = ctx();
    let verts: Vec<GVert> = m.vertices.iter().map(|v| GVert { pos: [v.position.x, v.position.y], color: v.color }).collect();
    let vb = ctx.new_buffer(mq::BufferType::VertexBuffer, mq::BufferUsage::Immutable, mq::BufferSource::slice(&verts));
    let ib = ctx.new_buffer(mq::BufferType::IndexBuffer, mq::BufferUsage::Immutable, mq::BufferSource::slice(&m.indices));
    GpuMesh { vb, ib, n: m.indices.len() as i32 }
}

impl Drop for MapCache {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Давность в ступенях 0..=8 (по 3 хода).
fn age_bucket(turns: u32) -> u8 {
    (turns / 3).min(8) as u8
}

/// Сосед клетки за ребром между углами `k` и `k + 1`.
pub fn edge_neighbor(h: Hex, k: usize) -> Hex {
    let mid = (corner(k) + corner(k + 1)) * 0.5;
    let target = hex_center(h) + mid * 2.0 * HEX;
    (0..6).map(|d| h.neighbor(d)).min_by(|a, b| hex_center(*a).distance(target).total_cmp(&hex_center(*b).distance(target))).unwrap_or(h)
}

/// Ступень масштаба: толщина линий в мировых единицах зависит от масштаба.
fn zoom_step(z: f32) -> i32 {
    (z.ln() / 1.25f32.ln()).round() as i32
}

impl MapCache {
    fn clear(&mut self) {
        let ctx = ctx();
        for mut b in self.blocks.drain(..) {
            crate::scene3d::free(&mut b.terrain);
            crate::scene3d::free(&mut b.decor3);
            for l in b.layers {
                for m in l {
                    ctx.delete_buffer(m.vb);
                    ctx.delete_buffer(m.ib);
                }
            }
        }
    }

    /// Пересобрать, если изменилась карта, туман, настройки или ступень масштаба.
    /// `age(i)` — сколько ходов клетка вне наблюдения (для выцветания памяти).
    pub fn ensure(&mut self, st: &GameState, viewer: Option<u8>, fog: &[u8], zoom: f32, grid: bool, decor: bool, three: bool, age: impl Fn(usize) -> u32) {
        // в 3D линии в мировых единицах: от масштаба не зависят
        let step = if three { 0 } else { zoom_step(zoom) };
        let flags = u8::from(grid) | (u8::from(decor) << 1) | (u8::from(three) << 2);
        let probe = (st.version, viewer.unwrap_or(255), step, flags);
        if self.probe == Some(probe) && !self.blocks.is_empty() {
            return;
        }
        self.probe = Some(probe);
        let mut hs = std::collections::hash_map::DefaultHasher::new();
        (st.map.tiles.len(), step, flags).hash(&mut hs);
        for (i, t) in st.map.tiles.iter().enumerate() {
            let empty: u8 = t.slots.iter().enumerate().fold(0, |m, (k, s)| m | (u8::from(*s == Slot::Empty) << k));
            let f = fog.get(i).copied().unwrap_or(2);
            (t.terrain, t.river, empty, f).hash(&mut hs);
            if f == 1 {
                age_bucket(age(i)).hash(&mut hs);
            }
        }
        let hash = hs.finish();
        if hash == self.hash && !self.blocks.is_empty() {
            return;
        }
        self.hash = hash;
        self.rebuild(st, fog, (1.25f32).powi(step), grid, decor, three, &age);
        self.rebuilds += 1;
    }

    fn rebuild(&mut self, st: &GameState, fog: &[u8], z: f32, grid: bool, show_decor: bool, three: bool, age: &dyn Fn(usize) -> u32) {
        // рисуем всё, что накопил macroquad, до работы с буферами напрямую
        unsafe { get_internal_gl() }.flush();
        self.clear();
        let s = HEX;
        let px = 1.0 / z;
        let mut builders: HashMap<(i32, i32), [Mb; LAYERS]> = HashMap::new();
        let mut b3: HashMap<(i32, i32), (crate::scene3d::Mb3, crate::scene3d::Mb3)> = HashMap::new();
        for i in 0..st.map.tiles.len() {
            let h = st.map.hex_at(i);
            let c = hex_center(h);
            let key = ((c.x / BLOCK).floor() as i32, (c.y / BLOCK).floor() as i32);
            let b = builders.entry(key).or_default();
            let t = &st.map.tiles[i];
            let f = fog.get(i).copied().unwrap_or(2);
            if three {
                let e = b3.entry(key).or_default();
                terrain3(&mut e.0, st, fog, i, h, c);
                if f > 0 && show_decor {
                    let hs = HexSurf::new(st, fog, h, c);
                    let gy = |q: Vec2| hs.at(q);
                    let y = tile_h(t.terrain, f);
                    for k in 0..6 {
                        if t.slots[k] == Slot::Empty {
                            let p = c + slot_centroid(k) * s;
                            crate::models3d::decor(&mut e.1, t.terrain, crate::view::ground(p, y), s * 0.42, (i * 6 + k) as u32, if f == 1 { 0.62 } else { 1.0 }, &gy);
                        }
                    }
                }
            }
            if f == 0 && three {
                // неразведанное — море облаков над картой
                let e = b3.entry(key).or_default();
                let r = |n: i32| (((h.q * 73 + h.r * 151 + n * 37).rem_euclid(101)) as f32) / 101.0;
                // крупные «гряды» облаков по низкочастотному шуму, чтобы не было однообразной россыпи
                let big = 0.8 + 0.35 * noise3(c * 0.45, 0.0);
                let puff = |mb: &mut crate::scene3d::Mb3, q: Vec2, y: f32, rr: f32, ry: f32, col: Color| {
                    let prof = [(rr, 0.0), (rr * 0.86, ry * 0.52), (rr * 0.48, ry * 0.9), (0.0, ry)];
                    mb.lathe(crate::view::ground(q, y), &prof, 10, col, false);
                };
                let white = Color::new(0.86, 0.89, 0.94, 1.0);
                let y0 = 7.0 + r(1) * 2.0;
                let jc = c + vec2(r(30) - 0.5, r(31) - 0.5) * s * 0.55;
                puff(&mut e.1, jc, y0, s * (0.85 + r(32) * 0.35) * big, s * (0.24 + r(33) * 0.14) * big, white);
                for n in 0..(1 + (r(34) > 0.55) as i32) {
                    let a = r(5 + n) * 6.28 + n as f32 * 3.1;
                    let q = c + vec2(a.cos(), a.sin()) * s * (0.3 + r(9 + n) * 0.25);
                    let col = shade(white, 0.97 + r(12 + n) * 0.05);
                    puff(&mut e.1, q, y0 + 1.0, s * (0.5 + r(18 + n) * 0.2) * big, s * (0.42 + r(21 + n) * 0.16) * big, col);
                }
                continue;
            }
            if f == 0 {
                fog_hex(&mut b[if three { Layer::Fog } else { Layer::Base } as usize], c, s, h);
                continue;
            }
            let base = terrain_color(t.terrain);
            for k in (0..6).filter(|_| !three) {
                b[Layer::Base as usize].tri(c, c + corner(k) * s, c + corner(k + 1) * s, shade(base, [1.0, 0.95, 0.91, 0.94, 0.97, 1.03][k]));
            }
            for k in (0..6).filter(|_| !three) {
                if t.slots[k] == Slot::Empty {
                    decor(&mut b[Layer::Decor as usize], t.terrain, c + slot_centroid(k) * s, s * 0.2, k, px);
                }
            }
            if t.river {
                let lines = &mut b[Layer::Lines as usize];
                let mut any = false;
                for k in 0..6 {
                    let n = h.neighbor(k);
                    if st.map.get(n).is_some_and(|t| t.river || t.terrain.is_water()) {
                        any = true;
                        let e = c + (hex_center(n) - c) * 0.5;
                        let mid = (c + e) * 0.5 + vec2(-(e - c).y, (e - c).x) * 0.12;
                        let (w1, w2) = (6.0f32.max(2.0 * px), 3.0f32.max(px));
                        lines.line(c, mid, w1, Color::from_rgba(40, 100, 170, 255));
                        lines.line(mid, e, w1, Color::from_rgba(40, 100, 170, 255));
                        lines.line(c, mid, w2, Color::from_rgba(90, 150, 215, 255));
                        lines.line(mid, e, w2, Color::from_rgba(90, 150, 215, 255));
                    }
                }
                if !any {
                    lines.circle(c.x, c.y, 5.0, Color::from_rgba(60, 120, 190, 255));
                }
            }
            if grid && t.terrain != Terrain::Water {
                for k in 0..6 {
                    if !three {
                        b[Layer::Spokes as usize].line(c, c + corner(k) * s, px, Color::new(0.0, 0.0, 0.0, 0.09));
                    }
                    b[Layer::Lines as usize].line(c + corner(k) * s, c + corner(k + 1) * s, px, Color::new(0.0, 0.0, 0.0, if three { 0.07 } else { 0.16 }));
                }
            }
            // прибой: светлая кромка воды у суши
            if t.terrain.is_water() && !three {
                for k in 0..6 {
                    // сосед за ребром k (между углами k и k+1)
                    let n = st.map.get(edge_neighbor(h, k));
                    if n.is_some_and(|n| !n.terrain.is_water()) {
                        let (a, bb) = (c + corner(k) * s * 0.94, c + corner(k + 1) * s * 0.94);
                        b[Layer::Lines as usize].line(a, bb, 3.0f32.max(1.5 * px), Color::new(0.85, 0.93, 1.0, 0.45));
                    }
                }
            }
            if f == 1 {
                // давно не виденное — темнее: память выцветает
                let d = Color::new(0.04, 0.06, 0.1, 0.34 + 0.025 * age_bucket(age(i)) as f32);
                for k in 0..6 {
                    b[Layer::Dark as usize].tri(c, c + corner(k) * s * 1.005, c + corner(k + 1) * s * 1.005, d);
                }
            }
        }
        let pad = HEX * 1.5;
        self.blocks = builders
            .into_iter()
            .map(|((bx, by), mbs)| Block {
                rect: Rect::new(bx as f32 * BLOCK - pad, by as f32 * BLOCK - pad, BLOCK + pad * 2.0, BLOCK + pad * 2.0),
                layers: mbs.map(|m| m.finish().into_iter().map(upload).collect()),
                terrain: b3.get_mut(&(bx, by)).map(|e| crate::scene3d::upload(std::mem::take(&mut e.0).finish())).unwrap_or_default(),
                decor3: b3.get_mut(&(bx, by)).map(|e| crate::scene3d::upload(std::mem::take(&mut e.1).finish())).unwrap_or_default(),
            })
            .collect();
    }

    /// Нарисовать слой видимых блоков (на глобусе — и его копии слева и справа).
    pub fn draw(&mut self, view: &View, wrap_w: f32, layer: Layer) {
        let (sw, sh) = (screen_width(), screen_height());
        let z = view.zoom;
        let copies: &[f32] = if wrap_w > 0.0 { &[-1.0, 0.0, 1.0] } else { &[0.0] };
        let shift = if wrap_w > 0.0 { (view.pos.x / wrap_w).round() * wrap_w } else { 0.0 };
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let pipeline = *self.pipeline.get_or_insert_with(make_pipeline);
        let ctx = gl.quad_context;
        ctx.begin_default_pass(mq::PassAction::Nothing);
        ctx.apply_pipeline(&pipeline);
        let ground = (!view.flat).then(|| (crate::view::GroundCam::new(view, 0.25).m, view.ground_rect(HEX)));
        for k in copies {
            let off = k * wrap_w + shift;
            let (vis, mvp) = match ground {
                // 3D: слой ложится на землю в перспективе
                Some((m, r)) => (Rect::new(r.x - off, r.y, r.w, r.h), m * Mat4::from_translation(vec3(off, off * 0.0, 0.0))),
                None => {
                    let vis = Rect::new(view.pos.x - off - sw / 2.0 / z, view.pos.y - sh / 2.0 / z, sw / z, sh / z);
                    (vis, Mat4::orthographic_rh_gl(vis.x, vis.x + vis.w, vis.y + vis.h, vis.y, -1.0, 1.0))
                }
            };
            ctx.apply_uniforms(mq::UniformsSource::table(&mvp));
            for b in self.blocks.iter().filter(|b| b.rect.overlaps(&vis)) {
                for m in &b.layers[layer as usize] {
                    ctx.apply_bindings(&mq::Bindings { vertex_buffers: vec![m.vb], index_buffer: m.ib, images: vec![] });
                    ctx.draw(0, m.n, 1);
                }
            }
        }
        ctx.end_render_pass();
    }
}

/// Неразведанная клетка: тёмный «облачный» покров.
fn fog_hex(b: &mut Mb, c: Vec2, s: f32, h: Hex) {
    let base = Color::new(0.085, 0.10, 0.13, 1.0);
    for k in 0..6 {
        let f = [1.0, 0.96, 0.93, 0.97, 1.02, 1.05][(k + (h.q.rem_euclid(3)) as usize) % 6];
        b.tri(c, c + corner(k) * s * 1.02, c + corner(k + 1) * s * 1.02, shade(base, f));
    }
    let seed = (h.q * 73 + h.r * 151).rem_euclid(97) as f32 / 97.0;
    let cloud = Color::new(0.16, 0.18, 0.22, 0.35);
    b.circle(c.x + (seed - 0.5) * s * 0.6, c.y - s * 0.15, s * (0.32 + seed * 0.1), cloud);
    b.circle(c.x - (seed - 0.3) * s * 0.5, c.y + s * 0.2, s * 0.26, cloud);
}

/// Мелкий декор местности в свободном слоте; `px` — один пиксель экрана в мировых единицах.
fn decor(b: &mut Mb, t: Terrain, p: Vec2, s: f32, k: usize, px: f32) {
    match t {
        Terrain::Forest => {
            for (dx, dy, f) in [(-0.45, 0.1, 0.9), (0.4, 0.2, 0.8), (0.0, -0.3, 1.0)] {
                let q = p + vec2(dx, dy) * s;
                b.rect(q.x - s * 0.06, q.y + s * 0.2 * f, s * 0.12, s * 0.22, Color::from_rgba(90, 60, 35, 255));
                b.tri(q + vec2(-0.35, 0.3) * s * f, q + vec2(0.35, 0.3) * s * f, q + vec2(0.0, -0.55) * s * f, Color::from_rgba(32, 78, 38, 255));
            }
        }
        Terrain::Hills => {
            b.tri(p + vec2(-0.8, 0.35) * s, p + vec2(0.8, 0.35) * s, p + vec2(0.0, -0.4) * s, Color::from_rgba(126, 116, 70, 255));
            b.tri(p + vec2(-0.3, -0.15) * s, p + vec2(0.3, -0.15) * s, p + vec2(0.0, -0.4) * s, Color::from_rgba(170, 160, 110, 255));
        }
        Terrain::Mountains => {
            b.tri(p + vec2(-0.9, 0.5) * s, p + vec2(0.9, 0.5) * s, p + vec2(0.0, -0.9) * s, Color::from_rgba(92, 88, 86, 255));
            b.tri(p + vec2(0.0, 0.5) * s, p + vec2(0.9, 0.5) * s, p + vec2(0.0, -0.9) * s, Color::from_rgba(78, 74, 72, 255));
            b.tri(p + vec2(-0.3, -0.43) * s, p + vec2(0.3, -0.43) * s, p + vec2(0.0, -0.9) * s, Color::from_rgba(240, 240, 245, 255));
        }
        Terrain::Water | Terrain::Ocean => {
            if k % 2 == 0 {
                let c = Color::from_rgba(120, 170, 220, 140);
                b.line(p + vec2(-0.5, 0.0) * s, p + vec2(0.0, -0.15) * s, 1.5 * px, c);
                b.line(p + vec2(0.0, -0.15) * s, p + vec2(0.5, 0.0) * s, 1.5 * px, c);
            }
        }
        Terrain::Desert => {
            if k % 2 == 1 {
                b.line(p + vec2(-0.6, 0.1) * s, p + vec2(0.6, -0.1) * s, 1.5 * px, Color::from_rgba(190, 165, 100, 200));
            }
        }
        Terrain::Plains => {
            if k % 3 == 0 {
                let c = Color::from_rgba(90, 130, 55, 220);
                b.line(p, p + vec2(-0.2, -0.4) * s, 1.2 * px, c);
                b.line(p, p + vec2(0.1, -0.45) * s, 1.2 * px, c);
                b.line(p, p + vec2(0.3, -0.3) * s, 1.2 * px, c);
            }
        }
        Terrain::Steppe => {
            if k % 2 == 0 {
                let c = Color::from_rgba(150, 140, 70, 220);
                b.line(p + vec2(-0.4, 0.0) * s, p + vec2(-0.2, -0.35) * s, 1.2 * px, c);
                b.line(p + vec2(0.1, 0.0) * s, p + vec2(0.25, -0.3) * s, 1.2 * px, c);
            }
        }
        Terrain::Swamp => {
            b.ellipse(p.x, p.y, s * 0.45, s * 0.18, Color::from_rgba(60, 90, 80, 200));
            b.line(p + vec2(0.2, -0.05) * s, p + vec2(0.25, -0.5) * s, 1.2 * px, Color::from_rgba(70, 100, 50, 255));
            b.line(p + vec2(-0.2, -0.05) * s, p + vec2(-0.3, -0.45) * s, 1.2 * px, Color::from_rgba(70, 100, 50, 255));
        }
        Terrain::Jungle => {
            for (dx, dy) in [(-0.4, 0.1), (0.35, 0.15), (0.0, -0.25)] {
                let q = p + vec2(dx, dy) * s;
                b.circle(q.x, q.y, s * 0.28, Color::from_rgba(24, 78, 34, 255));
                b.circle(q.x - s * 0.08, q.y - s * 0.08, s * 0.15, Color::from_rgba(44, 110, 50, 255));
            }
        }
        Terrain::Tundra => {
            if k % 2 == 1 {
                b.line(p + vec2(-0.5, 0.05) * s, p + vec2(0.5, -0.05) * s, 1.5 * px, Color::from_rgba(200, 205, 200, 220));
            }
        }
        Terrain::Ice => {
            if k % 2 == 0 {
                b.line(p + vec2(-0.4, -0.2) * s, p + vec2(0.3, 0.25) * s, 1.2 * px, Color::from_rgba(180, 200, 215, 255));
            }
        }
    }
}

/// Миникарта: одна сетка шестиугольников в мировых координатах, собирается при изменении мира.
#[derive(Default)]
pub struct MiniCache {
    key: Option<(u64, u8)>,
    meshes: Vec<GpuMesh>,
    pipeline: Option<mq::Pipeline>,
}

impl Drop for MiniCache {
    fn drop(&mut self) {
        let ctx = ctx();
        for m in self.meshes.drain(..) {
            ctx.delete_buffer(m.vb);
            ctx.delete_buffer(m.ib);
        }
    }
}

impl MiniCache {
    /// Пересобрать, если сменилась версия мира или зритель; `color(i)` — цвет клетки.
    pub fn ensure(&mut self, st: &GameState, viewer: Option<u8>, color: impl Fn(usize) -> Color) {
        let key = (st.version, viewer.unwrap_or(255));
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        unsafe { get_internal_gl() }.flush();
        let ctx = ctx();
        for m in self.meshes.drain(..) {
            ctx.delete_buffer(m.vb);
            ctx.delete_buffer(m.ib);
        }
        let mut b = Mb::default();
        for i in 0..st.map.tiles.len() {
            let c = hex_center(st.map.hex_at(i));
            b.fan(c, HEX * 1.08, HEX * 1.08, 6, std::f32::consts::PI / 6.0, color(i));
        }
        self.meshes = b.finish().into_iter().map(upload).collect();
    }

    /// Нарисовать: мировая точка `p` попадает в точку интерфейса `off + (p - world_min) * scale`.
    pub fn draw(&mut self, world_min: Vec2, scale: f32, off: Vec2) {
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let pipeline = *self.pipeline.get_or_insert_with(make_pipeline);
        let (sw, sh) = (screen_width(), screen_height());
        // интерфейс → пиксели экрана: u * k + начало интерфейса
        let k = crate::gfx::ui_scale();
        let o = crate::gfx::ui_origin();
        let s = scale * k;
        let t = (off - world_min * scale) * k + o;
        let mvp = Mat4::orthographic_rh_gl(0.0, sw, sh, 0.0, -1.0, 1.0) * Mat4::from_scale_rotation_translation(vec3(s, s, 1.0), Quat::IDENTITY, vec3(t.x, t.y, 0.0));
        let ctx = gl.quad_context;
        ctx.begin_default_pass(mq::PassAction::Nothing);
        ctx.apply_pipeline(&pipeline);
        ctx.apply_uniforms(mq::UniformsSource::table(&mvp));
        for m in &self.meshes {
            ctx.apply_bindings(&mq::Bindings { vertex_buffers: vec![m.vb], index_buffer: m.ib, images: vec![] });
            ctx.draw(0, m.n, 1);
        }
        ctx.end_render_pass();
    }
}

/// Высота поверхности клетки в 3D (неразведанные — ровная земля, чтобы не выдать берег).
pub fn tile_h(t: Terrain, fog: u8) -> f32 {
    if fog == 0 {
        return 0.0;
    }
    match t {
        Terrain::Ocean => -16.0,
        Terrain::Water => -9.0,
        Terrain::Swamp => -0.6,
        Terrain::Hills => 2.5,
        Terrain::Mountains => 4.0,
        Terrain::Ice => 1.0,
        Terrain::Forest | Terrain::Jungle => 0.4,
        _ => 0.0,
    }
}

/// Цвет поверхности на высоте `y`: под водой — песок и глубина, у кромки — пляж.
fn surface(base: Color, y: f32) -> Color {
    let sand = Color::new(0.80, 0.74, 0.54, 1.0);
    if y < -2.2 {
        let t = ((-2.2 - y) / 7.0).clamp(0.0, 1.0).sqrt();
        mix(sand, Color::new(0.10, 0.28, 0.36, 1.0), t)
    } else if y < -0.4 {
        mix(base, sand, 0.7)
    } else {
        base
    }
}

/// Небольшой шум цвета по месту, чтобы ровные равнины не были «пластиком».
fn jitter(p: Vec2) -> f32 {
    let x = (p.x * 0.731 + p.y * 1.371).sin() * 43758.547;
    0.965 + (x - x.floor()) * 0.07
}

/// Амплитуда мелкого рельефа (бугры, дюны, склоны) по типу местности.
fn tile_amp(t: Terrain, fog: u8) -> f32 {
    if fog == 0 {
        return 0.0;
    }
    match t {
        Terrain::Mountains => 3.2,
        Terrain::Hills => 1.8,
        Terrain::Desert => 0.9,
        Terrain::Ocean => 2.5,
        Terrain::Water => 1.6,
        Terrain::Ice => 0.7,
        Terrain::Forest | Terrain::Jungle | Terrain::Tundra => 0.55,
        Terrain::Swamp => 0.15,
        _ => 0.25,
    }
}

/// Палитра 3D-карты: основной и «вторичный» тон (пятна сухой травы, светлого песка и т. п.).
fn palette3(t: Terrain) -> (Color, Color) {
    let c = |r: f32, g: f32, b: f32| Color::new(r, g, b, 1.0);
    match t {
        Terrain::Plains => (c(0.45, 0.62, 0.27), c(0.60, 0.65, 0.31)),
        Terrain::Forest => (c(0.26, 0.43, 0.19), c(0.34, 0.47, 0.20)),
        Terrain::Jungle => (c(0.16, 0.39, 0.17), c(0.24, 0.47, 0.18)),
        Terrain::Hills => (c(0.52, 0.55, 0.31), c(0.63, 0.56, 0.36)),
        Terrain::Mountains => (c(0.50, 0.47, 0.44), c(0.40, 0.38, 0.37)),
        Terrain::Desert => (c(0.85, 0.72, 0.47), c(0.91, 0.80, 0.56)),
        Terrain::Steppe => (c(0.69, 0.66, 0.37), c(0.60, 0.62, 0.33)),
        Terrain::Tundra => (c(0.57, 0.61, 0.51), c(0.66, 0.66, 0.58)),
        Terrain::Swamp => (c(0.33, 0.42, 0.26), c(0.27, 0.36, 0.25)),
        Terrain::Ice => (c(0.90, 0.94, 0.98), c(0.80, 0.88, 0.95)),
        Terrain::Water => (c(0.20, 0.42, 0.48), c(0.22, 0.45, 0.50)),
        Terrain::Ocean => (c(0.10, 0.28, 0.38), c(0.12, 0.30, 0.40)),
    }
}

/// Гладкий шум мира в [-1, 1]; по X периодичен с шириной глобуса, чтобы шов не рвался.
fn noise3(p: Vec2, wrap: f32) -> f32 {
    let kx = |f: f32| if wrap > 0.0 { (wrap * f / std::f32::consts::TAU).round().max(1.0) * std::f32::consts::TAU / wrap } else { f };
    let (x, y) = (p.x, p.y);
    let a = (x * kx(0.061) + (y * 0.047).sin() * 1.7).sin() * (y * 0.067 + (x * kx(0.023)).sin() * 1.3).cos();
    let b = (x * kx(0.137) + y * 0.071 + 1.3).sin() * (y * 0.151 - (x * kx(0.051)).cos()).sin();
    let c = (x * kx(0.29) - y * 0.21 + 0.7).sin() * (y * 0.33 + x * kx(0.11)).cos();
    a * 0.55 + b * 0.30 + c * 0.15
}

fn smooth01(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Поверхность одной клетки: высота в любой точке (общая для сетки рельефа и для объектов).
struct HexSurf {
    c: Vec2,
    my: f32,
    amp: f32,
    nb: [f32; 6],
    namp: [f32; 6],
    wrap: f32,
}

const INNER: f32 = 0.55;

impl HexSurf {
    fn new(st: &GameState, fog: &[u8], h: Hex, c: Vec2) -> Self {
        let wrap = if st.map.wrap { st.map.width as f32 * HEX * 3f32.sqrt() } else { 0.0 };
        let f = st.map.index(h).map_or(0, |i| fog.get(i).copied().unwrap_or(2));
        let t = st.map.index(h).map(|i| st.map.tiles[i].terrain);
        let (my, amp) = match t {
            Some(t) => (tile_h(t, f), tile_amp(t, f)),
            None => (-16.0, 0.0),
        };
        let mut nb = [0.0; 6];
        let mut namp = [0.0; 6];
        for k in 0..6 {
            let n = edge_neighbor(h, k);
            match st.map.index(n) {
                Some(j) => {
                    let fj = fog.get(j).copied().unwrap_or(2);
                    nb[k] = tile_h(st.map.tiles[j].terrain, fj);
                    namp[k] = tile_amp(st.map.tiles[j].terrain, fj);
                }
                None => nb[k] = if f == 0 { 0.0 } else { -16.0 },
            }
        }
        HexSurf { c, my, amp, nb, namp, wrap }
    }

    /// Высота в точке сектора k с барицентрикой: r — доля к краю (0..1), t — вдоль края (0..1).
    fn at_rt(&self, k: usize, r: f32, t: f32, p: Vec2) -> f32 {
        let (k1, kp) = ((k + 1) % 6, (k + 5) % 6);
        let edge = |me: f32, v: &[f32; 6]| {
            let hk = (me + v[kp] + v[k]) / 3.0;
            let hk1 = (me + v[k] + v[k1]) / 3.0;
            let hm = (me + v[k]) * 0.5;
            if t < 0.5 { hk + (hm - hk) * t * 2.0 } else { hm + (hk1 - hm) * (t - 0.5) * 2.0 }
        };
        let w = smooth01((r - INNER) / (1.0 - INNER));
        let base = self.my + (edge(self.my, &self.nb) - self.my) * w;
        let amp = self.amp + (edge(self.amp, &self.namp) - self.amp) * w;
        base + amp * noise3(p, self.wrap)
    }

    /// Сектор и барицентрика точки p.
    fn locate(&self, p: Vec2) -> (usize, f32, f32) {
        let d = (p - self.c) / HEX;
        let ang = d.y.atan2(d.x).to_degrees() + 30.0;
        let k = (ang.rem_euclid(360.0) / 60.0).floor() as usize % 6;
        let (a, b) = (corner(k), corner(k + 1));
        // d = u*a + v*b
        let det = a.x * b.y - a.y * b.x;
        let u = (d.x * b.y - d.y * b.x) / det;
        let v = (a.x * d.y - a.y * d.x) / det;
        let r = (u + v).max(0.0);
        let t = if r > 1e-4 { v / r } else { 0.5 };
        (k, r.min(1.0), t.clamp(0.0, 1.0))
    }

    fn at(&self, p: Vec2) -> f32 {
        let (k, r, t) = self.locate(p);
        self.at_rt(k, r, t, p)
    }
}

/// Высота земли в мировой точке (для зданий и войск), без учёта воды.
pub fn ground_y(st: &GameState, fog: &[u8], p: Vec2) -> f32 {
    let h = Hex::from_pixel(p.x, p.y, HEX);
    HexSurf::new(st, fog, h, hex_center(h)).at(p)
}

/// Рельеф клетки: сетка по 9 граней на сектор, мелкие бугры по шуму, цвет плавно перетекает
/// в соседние ландшафты, крутые склоны — камень.
fn terrain3(mb: &mut crate::scene3d::Mb3, st: &GameState, fog: &[u8], i: usize, h: Hex, c: Vec2) {
    const N: usize = 3;
    let s = HEX;
    let t = &st.map.tiles[i];
    let f = fog.get(i).copied().unwrap_or(2);
    let hs = HexSurf::new(st, fog, h, c);
    let wet = |t: Terrain| matches!(t, Terrain::Water | Terrain::Ocean);
    let (pal, pal2) = palette3(t.terrain);
    let rock = Color::new(0.47, 0.44, 0.41, 1.0);
    let dark = Color::new(0.64, 0.70, 0.78, 1.0);
    let nbc: [Option<(Color, Color)>; 6] = std::array::from_fn(|k| {
        let j = st.map.index(edge_neighbor(h, k))?;
        let tj = st.map.tiles[j].terrain;
        (fog.get(j).copied().unwrap_or(2) > 0 && !wet(tj) && !wet(t.terrain)).then(|| palette3(tj))
    });
    for k in 0..6 {
        let ck = corner(k) * s;
        let ck1 = corner(k + 1) * s;
        let pt = |a: usize, b: usize| -> Vec3 {
            let p = c + ck * (a as f32 / N as f32) + ck1 * (b as f32 / N as f32);
            let r = (a + b) as f32 / N as f32;
            let tt = if a + b > 0 { b as f32 / (a + b) as f32 } else { 0.5 };
            crate::view::ground(p, hs.at_rt(k, r, tt, p))
        };
        let mut face = |p0: Vec3, p1: Vec3, p2: Vec3| {
            let cen = (p0 + p1 + p2) / 3.0;
            let cp = vec2(cen.x, cen.z);
            let col = if f == 0 {
                dark
            } else {
                // пятна второго тона и лёгкий шум яркости
                let patch = smooth01(noise3(cp * 0.55 + vec2(91.0, 17.0), 0.0) * 1.4 + 0.5);
                let mut col = mix(pal, pal2, patch);
                // переход к соседу у края
                let r = (cp - c).length() / s;
                if let Some((nc, nc2)) = nbc[k] {
                    let w = smooth01((r - 0.6) / 0.45) * 0.5;
                    col = mix(col, mix(nc, nc2, patch), w);
                }
                // крутизна: камень на склонах
                let n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
                let steep = smooth01((0.93 - n.y.abs()) / 0.18);
                if !wet(t.terrain) {
                    col = mix(col, rock, steep * 0.75);
                }
                // снег на вершинах гор и ледников
                if cen.y > 4.6 {
                    col = mix(col, Color::new(0.95, 0.96, 0.98, 1.0), smooth01((cen.y - 4.6) / 1.2) * (1.0 - steep * 0.6));
                }
                shade(surface(col, cen.y), 1.0 + (jitter(cp) - 1.0) * 0.35)
            };
            mb.tri(p0, p1, p2, col);
        };
        for a in 0..N {
            for b in 0..N - a {
                // «верхний» треугольник; порядок обхода — гранью вверх
                face(pt(a, b), pt(a, b + 1), pt(a + 1, b));
                if a + b + 2 <= N {
                    face(pt(a + 1, b), pt(a, b + 1), pt(a + 1, b + 1));
                }
            }
        }
    }
}

impl MapCache {
    /// 3D: рельеф видимых блоков.
    pub fn draw_terrain(&self, scene: &mut crate::scene3d::Scene, view: &View, wrap_w: f32) {
        self.draw3(scene, view, wrap_w, false);
    }

    /// 3D: деревья, горы и прочий объёмный декор.
    pub fn draw_decor(&self, scene: &mut crate::scene3d::Scene, view: &View, wrap_w: f32) {
        self.draw3(scene, view, wrap_w, true);
    }

    fn draw3(&self, scene: &mut crate::scene3d::Scene, view: &View, wrap_w: f32, decor: bool) {
        let r = view.ground_rect(HEX * 2.0);
        let copies: &[f32] = if wrap_w > 0.0 { &[-1.0, 0.0, 1.0] } else { &[0.0] };
        let shift = if wrap_w > 0.0 { (view.pos.x / wrap_w).round() * wrap_w } else { 0.0 };
        for k in copies {
            let off = k * wrap_w + shift;
            let vis = Rect::new(r.x - off, r.y, r.w, r.h);
            let meshes: Vec<&crate::scene3d::Gpu3> = self.blocks.iter().filter(|b| b.rect.overlaps(&vis)).flat_map(|b| if decor { b.decor3.iter() } else { b.terrain.iter() }).collect();
            scene.draw(view, &meshes, &[vec3(off, 0.0, 0.0)], crate::scene3d::Shade::Lit);
        }
    }
}
