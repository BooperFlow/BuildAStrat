//! Трёхмерная сцена: сетки с нормалями и цветом, освещение солнцем и небом,
//! дымка вдали, анимированная вода. Рисуется прямо через miniquad с буфером глубины.
//!
//! Шейдеры на GLSL 100: работают и на GLES2 (телефоны), и на настольном OpenGL.

use crate::view::View;
use macroquad::miniquad as mq;
use macroquad::prelude::*;

/// Вершина освещаемой сетки.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct V3 {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [u8; 4],
}

/// Индексы 16-битные: на один буфер не больше стольких вершин.
const MAX_V: usize = 65000;

/// Направление на солнце (к свету): светит с юго-запада сверху, со стороны камеры — фасады освещены.
pub fn sun() -> Vec3 {
    vec3(-0.55, 0.78, 0.38).normalize()
}

fn c4(c: Color) -> [u8; 4] {
    [(c.r.clamp(0.0, 1.0) * 255.0) as u8, (c.g.clamp(0.0, 1.0) * 255.0) as u8, (c.b.clamp(0.0, 1.0) * 255.0) as u8, (c.a.clamp(0.0, 1.0) * 255.0) as u8]
}

/// Построитель трёхмерных сеток из простых тел.
#[derive(Default)]
pub struct Mb3 {
    pub chunks: Vec<(Vec<V3>, Vec<u16>)>,
    v: Vec<V3>,
    i: Vec<u16>,
}

impl Mb3 {
    fn reserve(&mut self, nv: usize) -> u16 {
        if self.v.len() + nv > MAX_V {
            self.flush();
        }
        self.v.len() as u16
    }

    fn flush(&mut self) {
        if !self.i.is_empty() {
            self.chunks.push((std::mem::take(&mut self.v), std::mem::take(&mut self.i)));
        } else {
            self.v.clear();
        }
    }

    pub fn finish(mut self) -> Vec<(Vec<V3>, Vec<u16>)> {
        self.flush();
        self.chunks
    }

    /// Метка текущего конца сетки (для [`Mb3::dim_since`]).
    pub fn mark(&self) -> (usize, usize) {
        (self.chunks.len(), self.v.len())
    }

    /// Затемнить всё, что добавлено после метки (объекты в «памяти» тумана).
    pub fn dim_since(&mut self, m: (usize, usize), f: f32) {
        let sc = |v: &mut V3| {
            for c in &mut v.color[..3] {
                *c = (*c as f32 * f) as u8;
            }
        };
        for (ci, (v, _)) in self.chunks.iter_mut().enumerate().skip(m.0) {
            let from = if ci == m.0 { m.1 } else { 0 };
            v.iter_mut().skip(from).for_each(sc);
        }
        let from = if self.chunks.len() == m.0 { m.1 } else { 0 };
        self.v.iter_mut().skip(from).for_each(sc);
    }

    pub fn is_empty(&self) -> bool {
        self.v.is_empty() && self.chunks.is_empty()
    }

    /// Вершины и треугольники как есть (для рельефа со сглаженными нормалями).
    pub fn raw(&mut self, verts: &[V3], idx: &[u16]) {
        let o = self.reserve(verts.len());
        self.v.extend_from_slice(verts);
        self.i.extend(idx.iter().map(|k| k + o));
    }

    /// Плоский треугольник (нормаль по граням, против часовой — лицом наружу).
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, col: Color) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let o = self.reserve(3);
        let cc = c4(col);
        for p in [a, b, c] {
            self.v.push(V3 { pos: p.into(), normal: n.into(), color: cc });
        }
        self.i.extend([o, o + 1, o + 2]);
    }

    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, col: Color) {
        let n = (b - a).cross(d - a).normalize_or_zero();
        let o = self.reserve(4);
        let cc = c4(col);
        for p in [a, b, c, d] {
            self.v.push(V3 { pos: p.into(), normal: n.into(), color: cc });
        }
        self.i.extend([o, o + 1, o + 2, o, o + 2, o + 3]);
    }

    /// Параллелепипед: центр основания `base`, размеры `size` (x, высота, z), поворот `rot` вокруг вертикали.
    pub fn bx(&mut self, base: Vec3, size: Vec3, rot: f32, col: Color) {
        self.box_shaded(base, size, rot, col, col);
    }

    /// Параллелепипед с отдельным цветом крыши.
    pub fn box_shaded(&mut self, base: Vec3, size: Vec3, rot: f32, col: Color, top: Color) {
        let (s, c) = rot.sin_cos();
        let h = size * 0.5;
        let p = |x: f32, y: f32, z: f32| base + vec3(x * c - z * s, y, x * s + z * c);
        let (x0, x1, z0, z1, y0, y1) = (-h.x, h.x, -h.z, h.z, 0.0, size.y);
        // верх
        self.quad(p(x0, y1, z0), p(x0, y1, z1), p(x1, y1, z1), p(x1, y1, z0), top);
        // стороны
        self.quad(p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1), p(x0, y1, z1), col);
        self.quad(p(x1, y0, z0), p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0), col);
        self.quad(p(x1, y0, z1), p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1), col);
        self.quad(p(x0, y0, z0), p(x0, y0, z1), p(x0, y1, z1), p(x0, y1, z0), col);
    }

    /// Двускатная крыша над прямоугольником `size.x × size.z` на высоте `base.y`, конёк вдоль x.
    pub fn gable(&mut self, base: Vec3, size: Vec3, rot: f32, col: Color) {
        let (s, c) = rot.sin_cos();
        let h = size * 0.5;
        let p = |x: f32, y: f32, z: f32| base + vec3(x * c - z * s, y, x * s + z * c);
        let (o, r) = (1.08, size.y);
        self.quad(p(-h.x * o, 0.0, h.z * o), p(h.x * o, 0.0, h.z * o), p(h.x * o, r, 0.0), p(-h.x * o, r, 0.0), col);
        self.quad(p(h.x * o, 0.0, -h.z * o), p(-h.x * o, 0.0, -h.z * o), p(-h.x * o, r, 0.0), p(h.x * o, r, 0.0), shade_c(col, 0.92));
        self.tri(p(h.x, 0.0, h.z), p(h.x, 0.0, -h.z), p(h.x, r, 0.0), shade_c(col, 0.85));
        self.tri(p(-h.x, 0.0, -h.z), p(-h.x, 0.0, h.z), p(-h.x, r, 0.0), shade_c(col, 0.85));
    }

    /// Пирамида (`n` граней) или усечённый конус, если `r1 > 0`.
    pub fn cone(&mut self, base: Vec3, r0: f32, r1: f32, height: f32, n: usize, rot: f32, col: Color) {
        let n = n.max(3);
        let ring = |r: f32, y: f32, k: usize| {
            let a = rot + k as f32 / n as f32 * std::f32::consts::TAU;
            base + vec3(a.cos() * r, y, a.sin() * r)
        };
        let top = base + vec3(0.0, height, 0.0);
        for k in 0..n {
            let (a, b) = (ring(r0, 0.0, k), ring(r0, 0.0, k + 1));
            if r1 <= 0.0 {
                self.tri(a, top, b, col);
            } else {
                let (c, d) = (ring(r1, height, k + 1), ring(r1, height, k));
                self.quad(b, a, d, c, col);
                self.tri(top, c, d, col);
            }
        }
    }

    /// Цилиндр с гладкими боками.
    pub fn cyl(&mut self, base: Vec3, r: f32, height: f32, n: usize, col: Color) {
        self.lathe(base, &[(r, 0.0), (r, height)], n, col, true);
    }

    /// Тело вращения по профилю (радиус, высота) снизу вверх; `cap` — закрыть верх.
    pub fn lathe(&mut self, base: Vec3, prof: &[(f32, f32)], n: usize, col: Color, cap: bool) {
        let n = n.max(3);
        let cc = c4(col);
        for w in prof.windows(2) {
            let ((r0, y0), (r1, y1)) = (w[0], w[1]);
            let slope = (r0 - r1) / (y1 - y0).max(1e-4);
            let o = self.reserve((n + 1) * 2);
            for k in 0..=n {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                let (s, c) = a.sin_cos();
                let nrm = vec3(c, slope, s).normalize();
                self.v.push(V3 { pos: (base + vec3(c * r0, y0, s * r0)).into(), normal: nrm.into(), color: cc });
                self.v.push(V3 { pos: (base + vec3(c * r1, y1, s * r1)).into(), normal: nrm.into(), color: cc });
            }
            for k in 0..n as u16 {
                let (a, b, c, d) = (o + k * 2, o + k * 2 + 1, o + k * 2 + 3, o + k * 2 + 2);
                self.i.extend([a, b, c, a, c, d]);
            }
        }
        if cap {
            if let Some(&(r, y)) = prof.last() {
                if r > 0.0 {
                    let o = self.reserve(n + 1);
                    let top = shade_c(col, 1.05);
                    self.v.push(V3 { pos: (base + vec3(0.0, y, 0.0)).into(), normal: [0.0, 1.0, 0.0], color: c4(top) });
                    for k in 0..n {
                        let a = k as f32 / n as f32 * std::f32::consts::TAU;
                        self.v.push(V3 { pos: (base + vec3(a.cos() * r, y, a.sin() * r)).into(), normal: [0.0, 1.0, 0.0], color: c4(top) });
                    }
                    for k in 0..n as u16 {
                        self.i.extend([o, o + 1 + (k + 1) % n as u16, o + 1 + k]);
                    }
                }
            }
        }
    }

    /// Полусфера-купол.
    pub fn dome(&mut self, base: Vec3, r: f32, n: usize, col: Color) {
        let prof: Vec<(f32, f32)> = (0..=4).map(|k| {
            let a = k as f32 / 4.0 * std::f32::consts::FRAC_PI_2;
            (a.cos() * r, a.sin() * r)
        }).collect();
        self.lathe(base, &prof, n, col, false);
    }

    /// Шар (низкополигональный).
    pub fn ball(&mut self, c: Vec3, r: f32, col: Color) {
        let prof: Vec<(f32, f32)> = (0..=6).map(|k| {
            let a = -std::f32::consts::FRAC_PI_2 + k as f32 / 6.0 * std::f32::consts::PI;
            (a.cos() * r, a.sin() * r)
        }).collect();
        self.lathe(c, &prof, 8, col, false);
    }

    /// Брус между двумя точками (провод, ствол орудия, мачта) квадратного сечения.
    pub fn beam(&mut self, a: Vec3, b: Vec3, w: f32, col: Color) {
        let d = b - a;
        let l = d.length();
        if l < 1e-4 {
            return;
        }
        let f = d / l;
        let up = if f.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let r = f.cross(up).normalize() * w * 0.5;
        let u = r.cross(f).normalize() * w * 0.5;
        let corners = [r + u, -r + u, -r - u, r - u];
        for k in 0..4 {
            let (p, q) = (corners[k], corners[(k + 1) % 4]);
            self.quad(a + p, b + p, b + q, a + q, col);
        }
        self.quad(b + corners[0], b + corners[3], b + corners[2], b + corners[1], col);
    }


    /// Гранёный «камень/крона»: огранённый эллипсоид из 24 граней, верх светлее низа.
    pub fn blob(&mut self, c: Vec3, r: f32, ry: f32, rot: f32, col: Color) {
        let ring = |rr: f32, y: f32, k: usize, off: f32| {
            let a = rot + off + k as f32 / 6.0 * std::f32::consts::TAU;
            c + vec3(a.cos() * rr, y, a.sin() * rr)
        };
        let top = c + vec3(0.0, ry, 0.0);
        let bot = c + vec3(0.0, -ry * 0.55, 0.0);
        let (hi, lo) = (shade_c(col, 1.12), shade_c(col, 0.86));
        let o = std::f32::consts::PI / 6.0;
        for k in 0..6 {
            let (a, b) = (ring(r * 0.72, ry * 0.5, k, 0.0), ring(r * 0.72, ry * 0.5, k + 1, 0.0));
            let (m, n) = (ring(r, -ry * 0.1, k, o), ring(r, -ry * 0.1, k + 1, o));
            self.tri(a, top, b, hi);
            self.tri(a, b, m, col);
            self.tri(m, n, bot, lo);
        }
        // зазоры между кольцами закрывают нижние треугольники соседних секторов
        for k in 0..6 {
            let a = ring(r * 0.72, ry * 0.5, k, 0.0);
            let (pm, m) = (ring(r, -ry * 0.1, k + 5, o), ring(r, -ry * 0.1, k, o));
            self.tri(a, m, pm, shade_c(col, 0.95));
        }
    }
    /// Шестиугольная плита (основание здания, площадка).
    pub fn hex_slab(&mut self, base: Vec3, r: f32, h: f32, col: Color) {
        self.cone(base, r, r, h, 6, std::f32::consts::PI / 6.0, col);
    }
}

pub fn shade_c(c: Color, f: f32) -> Color {
    Color::new((c.r * f).min(1.0), (c.g * f).min(1.0), (c.b * f).min(1.0), c.a)
}

/// Сетка в видеопамяти.
pub struct Gpu3 {
    vb: mq::BufferId,
    ib: mq::BufferId,
    n: i32,
}

fn ctx() -> &'static mut dyn mq::RenderingBackend {
    // SAFETY: контекст miniquad из главного потока, как в примерах macroquad.
    unsafe { get_internal_gl() }.quad_context
}

pub fn upload(chunks: Vec<(Vec<V3>, Vec<u16>)>) -> Vec<Gpu3> {
    let ctx = ctx();
    chunks
        .into_iter()
        .filter(|(_, i)| !i.is_empty())
        .map(|(v, i)| Gpu3 {
            vb: ctx.new_buffer(mq::BufferType::VertexBuffer, mq::BufferUsage::Immutable, mq::BufferSource::slice(&v)),
            ib: ctx.new_buffer(mq::BufferType::IndexBuffer, mq::BufferUsage::Immutable, mq::BufferSource::slice(&i)),
            n: i.len() as i32,
        })
        .collect()
}

pub fn free(ms: &mut Vec<Gpu3>) {
    let ctx = ctx();
    for m in ms.drain(..) {
        ctx.delete_buffer(m.vb);
        ctx.delete_buffer(m.ib);
    }
}

const LIT_VS: &str = r#"#version 100
attribute vec3 pos;
attribute vec3 normal;
attribute vec4 color0;
uniform mat4 mvp;
uniform vec3 offset;
uniform vec3 sun;
uniform vec3 eye;
uniform vec4 haze;
uniform float time;
varying lowp vec4 col;
varying mediump float fog;
void main() {
    vec3 p = pos + offset;
    gl_Position = mvp * vec4(p, 1.0);
    vec3 n = normalize(normal);
    float d = max(dot(n, sun), 0.0);
    float hemi = 0.5 + 0.5 * n.y;
    vec3 c = color0.rgb / 255.0;
    // небо — холодный свет сверху, отражённый от земли — тёплый снизу, солнце — тёплое
    vec3 amb = mix(vec3(0.33, 0.29, 0.25), vec3(0.50, 0.57, 0.70), hemi);
    vec3 lit = c * (amb + vec3(1.0, 0.91, 0.76) * d * 0.78);
    // мягкий блик сверху для объёма
    vec3 v = normalize(eye - p);
    float rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.12;
    col = vec4(lit + rim, color0.a / 255.0);
    float dist = length(eye - p);
    fog = clamp((dist - haze.x) / haze.y, 0.0, 0.55);
}
"#;

const LIT_FS: &str = r#"#version 100
precision mediump float;
varying lowp vec4 col;
varying mediump float fog;
uniform vec4 fogcol;
// цветокоррекция: чуть насыщеннее, мягкий S-контраст, тёплый оттенок
vec3 grade(vec3 c) {
    float l = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(vec3(l), c, 1.12);
    c = clamp(c, 0.0, 1.0);
    c = mix(c, c * c * (3.0 - 2.0 * c), 0.22);
    return c * vec3(1.02, 1.0, 0.97);
}
void main() {
    gl_FragColor = vec4(grade(mix(col.rgb, fogcol.rgb, fog)), col.a);
}
"#;

const WATER_VS: &str = r#"#version 100
attribute vec3 pos;
attribute vec3 normal;
attribute vec4 color0;
uniform mat4 mvp;
uniform vec3 offset;
uniform vec3 sun;
uniform vec3 eye;
uniform vec4 haze;
uniform float time;
varying highp vec2 wp;
varying highp vec3 tov;
void main() {
    vec3 p = pos + offset;
    gl_Position = mvp * vec4(p, 1.0);
    wp = p.xz;
    tov = eye - p;

}
"#;

const WATER_FS: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying highp vec2 wp;
varying highp vec3 tov;
uniform vec4 haze;
uniform vec3 sun;
uniform float time;
uniform vec4 fogcol;
// цветокоррекция: чуть насыщеннее, мягкий S-контраст, тёплый оттенок
vec3 grade(vec3 c) {
    float l = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(vec3(l), c, 1.12);
    c = clamp(c, 0.0, 1.0);
    c = mix(c, c * c * (3.0 - 2.0 * c), 0.22);
    return c * vec3(1.02, 1.0, 0.97);
}
void main() {
    // несколько бегущих волн дают нормаль поверхности
    vec2 p = mod(wp, 6283.0);
    float t = time;
    vec2 g = vec2(0.0);
    g += vec2(0.8, 0.6) * cos(dot(p, vec2(0.8, 0.6)) * 0.045 + t * 1.1) * 0.30;
    g += vec2(-0.5, 0.86) * cos(dot(p, vec2(-0.5, 0.86)) * 0.07 + t * 1.6) * 0.20;
    g += vec2(0.96, -0.28) * cos(dot(p, vec2(0.96, -0.28)) * 0.12 + t * 2.3) * 0.12;
    g += vec2(0.1, -0.99) * cos(dot(p, vec2(0.1, -0.99)) * 0.21 + t * 3.1) * 0.07;
    vec3 n = normalize(vec3(-g.x, 1.0, -g.y));
    vec3 v = normalize(tov);
    float fog = clamp((length(tov) - haze.x) / haze.y, 0.0, 0.55);
    float fres = pow(1.0 - max(dot(n, v), 0.0), 4.0);
    vec3 deep = vec3(0.02, 0.19, 0.34);
    vec3 sky = vec3(0.55, 0.72, 0.86);
    vec3 c = mix(deep, sky, 0.06 + fres * 0.5);
    vec3 h = normalize(sun + v);
    float spec = pow(max(dot(n, h), 0.0), 90.0) * 1.1;
    float dif = max(dot(n, sun), 0.0);
    c = c * (0.75 + 0.3 * dif) + vec3(1.0, 0.95, 0.85) * spec;
    float a = 0.80 + fres * 0.18;
    gl_FragColor = vec4(grade(mix(c, fogcol.rgb, fog)), a);
}
"#;

fn uniforms() -> Vec<mq::UniformDesc> {
    vec![
        mq::UniformDesc::new("mvp", mq::UniformType::Mat4),
        mq::UniformDesc::new("offset", mq::UniformType::Float3),
        mq::UniformDesc::new("sun", mq::UniformType::Float3),
        mq::UniformDesc::new("eye", mq::UniformType::Float3),
        mq::UniformDesc::new("haze", mq::UniformType::Float4),
        mq::UniformDesc::new("fogcol", mq::UniformType::Float4),
        mq::UniformDesc::new("time", mq::UniformType::Float1),
    ]
}

#[repr(C)]
struct Uniforms {
    mvp: Mat4,
    offset: [f32; 3],
    sun: [f32; 3],
    eye: [f32; 3],
    haze: [f32; 4],
    fogcol: [f32; 4],
    time: f32,
}

fn pipeline(vs: &str, fs: &str, depth_write: bool) -> mq::Pipeline {
    let ctx = ctx();
    let meta = mq::ShaderMeta { images: vec![], uniforms: mq::UniformBlockLayout { uniforms: uniforms() } };
    let shader = ctx.new_shader(mq::ShaderSource::Glsl { vertex: vs, fragment: fs }, meta).expect("шейдер 3D");
    ctx.new_pipeline(
        &[mq::BufferLayout::default()],
        &[
            mq::VertexAttribute::new("pos", mq::VertexFormat::Float3),
            mq::VertexAttribute::new("normal", mq::VertexFormat::Float3),
            mq::VertexAttribute::new("color0", mq::VertexFormat::Byte4),
        ],
        shader,
        mq::PipelineParams {
            depth_test: mq::Comparison::LessOrEqual,
            depth_write,
            color_blend: Some(mq::BlendState::new(mq::Equation::Add, mq::BlendFactor::Value(mq::BlendValue::SourceAlpha), mq::BlendFactor::OneMinusValue(mq::BlendValue::SourceAlpha))),
            alpha_blend: Some(mq::BlendState::new(mq::Equation::Add, mq::BlendFactor::Zero, mq::BlendFactor::One)),
            ..Default::default()
        },
    )
}

/// Какой шейдер.
#[derive(Clone, Copy, PartialEq)]
pub enum Shade {
    Lit,
    Water,
}

/// Общие ресурсы сцены: шейдеры и буферы для сеток, которые меняются каждый кадр.
#[derive(Default)]
pub struct Scene {
    lit: Option<mq::Pipeline>,
    water: Option<mq::Pipeline>,
    /// Буферы «на кадр»: переиспользуются, растут по необходимости.
    pool: Vec<(mq::BufferId, mq::BufferId, usize, usize)>,
    plane: Vec<Gpu3>,
}

impl Drop for Scene {
    fn drop(&mut self) {
        let ctx = ctx();
        for (vb, ib, _, _) in self.pool.drain(..) {
            ctx.delete_buffer(vb);
            ctx.delete_buffer(ib);
        }
        free(&mut self.plane);
    }
}

/// Цвет дымки у дальнего края.
pub const HAZE: Color = Color::new(0.58, 0.66, 0.74, 1.0);

impl Scene {
    fn pipe(&mut self, s: Shade) -> mq::Pipeline {
        match s {
            Shade::Lit => *self.lit.get_or_insert_with(|| pipeline(LIT_VS, LIT_FS, true)),
            Shade::Water => *self.water.get_or_insert_with(|| pipeline(WATER_VS, WATER_FS, true)),
        }
    }

    fn uniforms(view: &View, offset: Vec3) -> Uniforms {
        let d = view.dist();
        Uniforms {
            mvp: view.view_proj(),
            offset: offset.into(),
            sun: sun().into(),
            eye: view.eye().into(),
            haze: [d * 1.05, d * 2.2, 0.0, 0.0],
            fogcol: [HAZE.r, HAZE.g, HAZE.b, 1.0],
            time: get_time() as f32,
        }
    }

    /// Нарисовать готовые сетки (по копии на каждое смещение — для глобуса).
    pub fn draw(&mut self, view: &View, meshes: &[&Gpu3], offsets: &[Vec3], shade: Shade) {
        if meshes.is_empty() {
            return;
        }
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let p = self.pipe(shade);
        let ctx = gl.quad_context;
        ctx.begin_default_pass(mq::PassAction::Nothing);
        ctx.apply_pipeline(&p);
        for &ox in offsets {
            ctx.apply_uniforms(mq::UniformsSource::table(&Self::uniforms(view, ox)));
            for m in meshes {
                ctx.apply_bindings(&mq::Bindings { vertex_buffers: vec![m.vb], index_buffer: m.ib, images: vec![] });
                ctx.draw(0, m.n, 1);
            }
        }
        ctx.end_render_pass();
    }

    /// Нарисовать сетку, собранную в этом кадре (юниты, здания, анимация).
    pub fn draw_dynamic(&mut self, view: &View, mb: Mb3, shade: Shade) {
        let chunks = mb.finish();
        if chunks.is_empty() {
            return;
        }
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let p = self.pipe(shade);
        let ctx = gl.quad_context;
        // буферы пула подходящего размера
        while self.pool.len() < chunks.len() {
            self.pool.push((ctx.new_buffer(mq::BufferType::VertexBuffer, mq::BufferUsage::Stream, mq::BufferSource::empty::<V3>(MAX_V)), ctx.new_buffer(mq::BufferType::IndexBuffer, mq::BufferUsage::Stream, mq::BufferSource::empty::<u16>(MAX_V * 6)), MAX_V, MAX_V * 6));
        }
        for (k, (v, i)) in chunks.iter().enumerate() {
            let e = &mut self.pool[k];
            if i.len() > e.3 {
                ctx.delete_buffer(e.1);
                e.3 = i.len().next_power_of_two();
                e.1 = ctx.new_buffer(mq::BufferType::IndexBuffer, mq::BufferUsage::Stream, mq::BufferSource::empty::<u16>(e.3));
            }
            ctx.buffer_update(e.0, mq::BufferSource::slice(v));
            ctx.buffer_update(e.1, mq::BufferSource::slice(i));
        }
        ctx.begin_default_pass(mq::PassAction::Nothing);
        ctx.apply_pipeline(&p);
        ctx.apply_uniforms(mq::UniformsSource::table(&Self::uniforms(view, Vec3::ZERO)));
        for (k, (_, i)) in chunks.iter().enumerate() {
            let e = &self.pool[k];
            ctx.apply_bindings(&mq::Bindings { vertex_buffers: vec![e.0], index_buffer: e.1, images: vec![] });
            ctx.draw(0, i.len() as i32, 1);
        }
        ctx.end_render_pass();
    }

    /// Водная гладь на уровне `level` под всей видимой областью.
    pub fn draw_water(&mut self, view: &View, level: f32) {
        if self.plane.is_empty() {
            // сетка 1×1, растягивается через смещение не получится — строим большой квадрат с запасом
            let mut mb = Mb3::default();
            let r = 1.0e5;
            mb.quad(vec3(-r, 0.0, -r), vec3(-r, 0.0, r), vec3(r, 0.0, r), vec3(r, 0.0, -r), WHITE);
            self.plane = upload(mb.finish());
        }
        let planes: Vec<Gpu3> = std::mem::take(&mut self.plane);
        {
            let refs: Vec<&Gpu3> = planes.iter().collect();
            self.draw(view, &refs, &[vec3(view.pos.x, level, view.pos.y)], Shade::Water);
        }

        self.plane = planes;
    }
}
