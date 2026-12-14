//! Шрифты, масштаб интерфейса и виджеты (кнопки, переключатели, слайдеры, поля ввода).
//! Интерфейс рисуется в «логических» координатах: ширина экрана / масштаб UI.

use crate::theme::*;
use macroquad::prelude::*;
use std::cell::Cell;

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// Масштаб из настроек × плотность экрана платформы.
    static USER: Cell<f32> = const { Cell::new(1.0) };
    /// Безопасная зона (вырез камеры), px экрана: слева, сверху, справа, снизу.
    static SAFE: Cell<[f32; 4]> = const { Cell::new([0.0; 4]) };
}

/// Обновить отступы от выреза камеры (Android; раз в полсекунды хватает).
pub fn update_safe_area() {
    #[cfg(target_os = "android")]
    {
        thread_local!(static LAST: Cell<f64> = const { Cell::new(-10.0) });
        let now = get_time();
        if now - LAST.with(|c| c.get()) > 0.5 {
            LAST.with(|c| c.set(now));
            if let Some(v) = crate::android::safe_insets() {
                SAFE.with(|c| c.set(v));
            }
        }
    }
}

fn safe() -> [f32; 4] {
    SAFE.with(|c| c.get())
}

/// Левый верхний угол безопасной зоны, px экрана.
pub fn ui_origin() -> Vec2 {
    let s = safe();
    vec2(s[0], s[1])
}

/// Базовая плотность: на Android — DisplayMetrics.density, иначе 1.
pub fn platform_density() -> f32 {
    #[cfg(target_os = "android")]
    {
        thread_local!(static D: Cell<f32> = const { Cell::new(0.0) });
        let d = D.with(|c| c.get());
        if d > 0.0 {
            return d;
        }
        let d = crate::android::density().unwrap_or(2.0).clamp(1.0, 5.0);
        D.with(|c| c.set(d));
        return d;
    }
    #[allow(unreachable_code)]
    1.0
}

pub fn set_ui_scale(s: f32) {
    let k = s.clamp(0.6, 2.0) * platform_density();
    USER.with(|c| c.set(k));
    SCALE.with(|c| c.set(k));
}

/// Временно уменьшить масштаб, чтобы окно w×h целиком влезло в экран
/// (меню и большие окна на телефоне), и включить камеру интерфейса.
pub fn fit_ui(w: f32, h: f32) {
    let user = USER.with(|c| c.get());
    let s = safe();
    let k = user.min((screen_width() - s[0] - s[2]) / w).min((screen_height() - s[1] - s[3]) / h).max(0.3);
    SCALE.with(|c| c.set(k));
    begin_ui();
}

/// Вернуть обычный масштаб.
pub fn unfit_ui() {
    let user = USER.with(|c| c.get());
    SCALE.with(|c| c.set(user));
}

pub fn ui_scale() -> f32 {
    SCALE.with(|c| c.get())
}

/// Ширина экрана в координатах интерфейса.
pub fn uw() -> f32 {
    let s = safe();
    (screen_width() - s[0] - s[2]) / ui_scale()
}

pub fn uh() -> f32 {
    let s = safe();
    (screen_height() - s[1] - s[3]) / ui_scale()
}

/// Сколько логических единиц занимает отступ сверху (чтобы залить фон под вырезом).
pub fn ui_top_inset() -> f32 {
    safe()[1] / ui_scale()
}

pub fn umouse() -> Vec2 {
    (Vec2::from(mouse_position()) - ui_origin()) / ui_scale()
}

/// Экран вытянут по вертикали (телефон в портрете).
pub fn portrait() -> bool {
    screen_height() > screen_width() * 1.15
}

/// Узкая раскладка окон и меню: одна колонка.
pub fn narrow() -> bool {
    uw() < 640.0
}

/// Компактная раскладка: телефон, вертикальный экран, маленькое окно.
pub fn compact() -> bool {
    uw() < 900.0 || uh() < 560.0
}

thread_local!(static CLICK_USED: Cell<bool> = const { Cell::new(false) });

/// Начало кадра: нажатие ещё никем не использовано.
pub fn new_frame_input() {
    CLICK_USED.with(|c| c.set(false));
}

/// Нажатие левой кнопки (касание) в этом кадре, если его ещё не забрал другой
/// элемент. Забирает его: окно, открытое этим нажатием в том же кадре, его уже
/// не получит (иначе на телефоне выходил «двойной тап»).
pub fn left_click() -> bool {
    if is_mouse_button_pressed(MouseButton::Left) && !CLICK_USED.with(|c| c.get()) {
        CLICK_USED.with(|c| c.set(true));
        true
    } else {
        false
    }
}

pub fn uclick(r: Rect) -> bool {
    r.contains(umouse()) && left_click()
}

/// Включить систему координат интерфейса.
pub fn begin_ui() {
    let k = ui_scale();
    let o = ui_origin() / k;
    let mut cam = Camera2D::from_display_rect(Rect::new(-o.x, -o.y, screen_width() / k, screen_height() / k));
    cam.zoom.y = cam.zoom.y.abs();
    set_camera(&cam);
}

pub fn end_ui() {
    set_default_camera();
}

#[derive(Clone)]
pub struct Gfx {
    pub font: Font,
    pub bold: Font,
}

impl Gfx {
    pub fn load() -> Self {
        let mut font = load_ttf_font_from_bytes(include_bytes!("../../../assets/fonts/DejaVuSans.ttf")).expect("font");
        let mut bold = load_ttf_font_from_bytes(include_bytes!("../../../assets/fonts/DejaVuSans-Bold.ttf")).expect("font");
        font.set_filter(FilterMode::Linear);
        bold.set_filter(FilterMode::Linear);
        Gfx { font, bold }
    }

    fn f(&self, bold: bool) -> &Font {
        if bold {
            &self.bold
        } else {
            &self.font
        }
    }

    pub fn text(&self, s: &str, x: f32, y: f32, size: u16, color: Color, bold: bool) {
        let k = ui_scale();
        // выравнивание по настоящим пикселям экрана (с учётом DPI) — без размытия
        let px = k * macroquad::miniquad::window::dpi_scale();
        draw_text_ex(
            s,
            (x * px).round() / px,
            (y * px).round() / px,
            TextParams { font: Some(self.f(bold)), font_size: (size as f32 * k).round() as u16, font_scale: 1.0 / k, color, ..Default::default() },
        );
    }

    pub fn text_w(&self, s: &str, size: u16, bold: bool) -> f32 {
        let k = ui_scale();
        measure_text(s, Some(self.f(bold)), (size as f32 * k).round() as u16, 1.0 / k).width
    }

    pub fn text_c(&self, s: &str, cx: f32, cy: f32, size: u16, color: Color, bold: bool) {
        let w = self.text_w(s, size, bold);
        self.text(s, cx - w / 2.0, cy + size as f32 * 0.36, size, color, bold);
    }

    /// Размер шрифта и строка, которые помещаются в `max_w`: сначала шрифт
    /// уменьшается (не меньше 75%), потом хвост заменяется многоточием.
    pub fn fit(&self, s: &str, size: u16, max_w: f32, bold: bool) -> (u16, String) {
        if max_w <= 0.0 || self.text_w(s, size, bold) <= max_w {
            return (size, s.to_string());
        }
        let min = ((size as f32) * 0.75).round().max(8.0) as u16;
        let mut sz = size;
        while sz > min {
            sz -= 1;
            if self.text_w(s, sz, bold) <= max_w {
                return (sz, s.to_string());
            }
        }
        let chars: Vec<char> = s.chars().collect();
        let mut n = chars.len();
        while n > 0 {
            n -= 1;
            let cand: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
            if self.text_w(&cand, sz, bold) <= max_w {
                return (sz, cand);
            }
        }
        (sz, String::new())
    }

    /// Текст, ужатый до ширины `max_w` (см. [`Gfx::fit`]).
    pub fn text_fit(&self, s: &str, x: f32, y: f32, size: u16, max_w: f32, color: Color, bold: bool) {
        let (sz, t) = self.fit(s, size, max_w, bold);
        self.text(&t, x, y, sz, color, bold);
    }

    /// Текст по центру, ужатый до ширины `max_w`.
    pub fn text_c_fit(&self, s: &str, cx: f32, cy: f32, size: u16, max_w: f32, color: Color, bold: bool) {
        let (sz, t) = self.fit(s, size, max_w, bold);
        let w = self.text_w(&t, sz, bold);
        self.text(&t, cx - w / 2.0, cy + sz as f32 * 0.36, sz, color, bold);
    }

    pub fn wrap(&self, s: &str, size: u16, max_w: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in s.split('\n') {
            let mut cur = String::new();
            for w in para.split_whitespace() {
                let cand = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
                if self.text_w(&cand, size, false) > max_w && !cur.is_empty() {
                    lines.push(std::mem::replace(&mut cur, w.to_string()));
                } else {
                    cur = cand;
                }
            }
            lines.push(cur);
        }
        lines
    }

    pub fn button(&self, r: Rect, label: &str, enabled: bool) -> bool {
        self.button_sized(r, label, enabled, 14)
    }

    pub fn button_sized(&self, r: Rect, label: &str, enabled: bool, size: u16) -> bool {
        let hov = r.contains(umouse()) && enabled;
        draw_rectangle(r.x, r.y, r.w, r.h, if hov { PANEL_HI } else { Color::new(0.08, 0.15, 0.23, 1.0) });
        if hov {
            draw_rectangle(r.x, r.y, r.w, r.h * 0.5, Color::new(1.0, 1.0, 1.0, 0.04));
        }
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, if hov { GILT } else { GILT_DIM });
        self.text_c_fit(label, r.x + r.w / 2.0, r.y + r.h / 2.0, size, r.w - 8.0, if enabled { TEXT } else { TEXT_DIM }, true);
        let hit = hov && enabled && left_click();
        if hit {
            crate::audio::play(crate::audio::Sfx::Click);
        }
        hit
    }

    /// Переключатель. Возвращает true, если значение изменилось.
    pub fn toggle(&self, r: Rect, v: &mut bool) -> bool {
        let on = *v;
        let c = if on { Color::new(0.30, 0.55, 0.30, 1.0) } else { Color::new(0.16, 0.20, 0.26, 1.0) };
        let rad = r.h / 2.0;
        draw_circle(r.x + rad, r.y + rad, rad, c);
        draw_circle(r.x + r.w - rad, r.y + rad, rad, c);
        draw_rectangle(r.x + rad, r.y, r.w - 2.0 * rad, r.h, c);
        let kx = if on { r.x + r.w - rad } else { r.x + rad };
        draw_circle(kx, r.y + rad, rad - 3.0, if on { WHITE } else { TEXT_DIM });
        if uclick(r) {
            *v = !*v;
            crate::audio::play(crate::audio::Sfx::Click);
            return true;
        }
        false
    }

    /// Слайдер с шагом. Возвращает true при изменении.
    pub fn slider(&self, r: Rect, v: &mut f32, min: f32, max: f32, step: f32) -> bool {
        let t = ((*v - min) / (max - min)).clamp(0.0, 1.0);
        let y = r.y + r.h / 2.0;
        draw_rectangle(r.x, y - 3.0, r.w, 6.0, Color::new(0.16, 0.20, 0.26, 1.0));
        draw_rectangle(r.x, y - 3.0, r.w * t, 6.0, GILT_DIM);
        draw_circle(r.x + r.w * t, y, 9.0, GILT);
        let hit = Rect::new(r.x - 10.0, r.y, r.w + 20.0, r.h);
        if hit.contains(umouse()) && is_mouse_button_down(MouseButton::Left) {
            let nt = ((umouse().x - r.x) / r.w).clamp(0.0, 1.0);
            let nv = ((min + nt * (max - min)) / step).round() * step;
            if (nv - *v).abs() > f32::EPSILON {
                *v = nv;
                return true;
            }
        }
        false
    }

    /// Выбор из списка стрелками «‹ значение ›».
    pub fn choice(&self, r: Rect, idx: &mut usize, opts: &[&str]) -> bool {
        draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.07, 0.12, 0.19, 1.0));
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, GILT_DIM);
        let l = Rect::new(r.x, r.y, r.h, r.h);
        let rr = Rect::new(r.x + r.w - r.h, r.y, r.h, r.h);
        for (b, s) in [(l, "‹"), (rr, "›")] {
            let hov = b.contains(umouse());
            self.text_c(s, b.x + b.w / 2.0, b.y + b.h / 2.0 - 2.0, 22, if hov { GILT } else { TEXT_DIM }, true);
        }
        self.text_c(opts[*idx % opts.len()], r.x + r.w / 2.0, r.y + r.h / 2.0, 14, TEXT, true);
        if uclick(l) {
            *idx = (*idx + opts.len() - 1) % opts.len();
            crate::audio::play(crate::audio::Sfx::Click);
            return true;
        }
        if uclick(rr) || uclick(Rect::new(l.x + l.w, r.y, r.w - 2.0 * r.h, r.h)) {
            *idx = (*idx + 1) % opts.len();
            crate::audio::play(crate::audio::Sfx::Click);
            return true;
        }
        false
    }

    /// Поле ввода. `focus` — общий идентификатор активного поля.
    pub fn text_field(&self, r: Rect, s: &mut String, id: u32, focus: &mut Option<u32>, max: usize, allow: fn(char) -> bool) -> bool {
        let focused = *focus == Some(id);
        if is_mouse_button_pressed(MouseButton::Left) {
            if r.contains(umouse()) {
                *focus = Some(id);
            } else if focused {
                *focus = None;
            }
        }
        let focused = *focus == Some(id);
        #[cfg(target_os = "android")]
        if focused && is_mouse_button_pressed(MouseButton::Left) && r.contains(umouse()) {
            macroquad::miniquad::window::show_keyboard(true);
        }
        draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.03, 0.06, 0.1, 1.0));
        draw_rectangle_lines(r.x, r.y, r.w, r.h, if focused { 2.0 } else { 1.0 }, if focused { GILT } else { GILT_DIM });
        let mut changed = false;
        if focused {
            while let Some(c) = get_char_pressed() {
                if !c.is_control() && allow(c) && s.chars().count() < max {
                    s.push(c);
                    changed = true;
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                changed |= s.pop().is_some();
            }
            let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            if ctrl && is_key_pressed(KeyCode::V) {
                if let Some(clip) = macroquad::miniquad::window::clipboard_get() {
                    for c in clip.trim().chars().filter(|c| allow(*c) && !c.is_control()) {
                        if s.chars().count() < max {
                            s.push(c);
                        }
                    }
                    changed = true;
                }
            }
            if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Tab) {
                *focus = None;
            }
        }
        let caret = if focused && (get_time() * 2.0) as i64 % 2 == 0 { "|" } else { "" };
        self.text(&format!("{s}{caret}"), r.x + 10.0, r.y + r.h / 2.0 + 5.0, 15, TEXT, false);
        changed
    }
}

pub fn any_char(_: char) -> bool {
    true
}

pub fn addr_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '[' | ']')
}

pub fn digit_char(c: char) -> bool {
    c.is_ascii_digit()
}
