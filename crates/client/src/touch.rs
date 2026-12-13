//! Сенсорное управление (телефон): касание = левая кнопка (macroquad сам
//! превращает касание в мышь), долгое нажатие = правая кнопка (приказ),
//! два пальца = сдвиг карты и масштаб щипком.

use macroquad::prelude::*;
use std::cell::RefCell;

/// Сколько держать палец для «правого клика», секунд.
const LONG_PRESS: f32 = 0.45;
/// Насколько палец может сдвинуться, чтобы это ещё было нажатием, px.
const SLOP: f32 = 14.0;

#[derive(Default)]
struct State {
    /// Начало текущего касания одним пальцем: позиция и время.
    start: Option<(Vec2, f64)>,
    /// Долгое нажатие уже сработало / касание стало жестом — клик не засчитывать.
    consumed: bool,
    long_fired_now: bool,
    /// Прошлый кадр щипка: центр и расстояние между пальцами.
    pinch: Option<(Vec2, f32)>,
    /// Итог кадра: сдвиг центра (px экрана) и множитель масштаба.
    gesture: Option<(Vec2, Vec2, f32)>,
}

thread_local!(static S: RefCell<State> = RefCell::new(State::default()));

/// Обновить раз за кадр, до обработки ввода.
pub fn update() {
    let ts = touches();
    S.with(|s| {
        let mut s = s.borrow_mut();
        s.long_fired_now = false;
        s.gesture = None;
        let active: Vec<&Touch> = ts.iter().filter(|t| !matches!(t.phase, TouchPhase::Ended | TouchPhase::Cancelled)).collect();
        match active.len() {
            0 => {
                s.start = None;
                s.pinch = None;
                // consumed держим до следующего касания: отпускание после жеста — не клик
                if ts.is_empty() {
                    s.consumed = false;
                }
            }
            1 => {
                s.pinch = None;
                let p = active[0].position;
                match s.start {
                    None => {
                        s.start = Some((p, get_time()));
                        s.consumed = false;
                    }
                    Some((p0, t0)) => {
                        if p.distance(p0) > SLOP {
                            s.start = Some((p, f64::INFINITY)); // уже тянут — долгого нажатия не будет
                        } else if !s.consumed && t0.is_finite() && get_time() - t0 > LONG_PRESS as f64 {
                            s.consumed = true;
                            s.long_fired_now = true;
                        }
                    }
                }
            }
            _ => {
                s.consumed = true;
                s.start = None;
                let (a, b) = (active[0].position, active[1].position);
                let c = (a + b) * 0.5;
                let d = a.distance(b).max(1.0);
                if let Some((c0, d0)) = s.pinch {
                    s.gesture = Some((c, c - c0, d / d0));
                }
                s.pinch = Some((c, d));
            }
        }
    });
}

/// Сработало долгое нажатие (как правая кнопка мыши в этом кадре).
pub fn long_press() -> bool {
    S.with(|s| s.borrow().long_fired_now)
}

/// Текущее касание — жест или долгое нажатие: отпускание не считать кликом.
pub fn consumed() -> bool {
    S.with(|s| s.borrow().consumed)
}

/// Два пальца: (центр, сдвиг центра, множитель масштаба) за этот кадр.
pub fn pinch() -> Option<(Vec2, Vec2, f32)> {
    S.with(|s| s.borrow().gesture)
}

/// Идёт жест двумя пальцами.
pub fn multi() -> bool {
    S.with(|s| s.borrow().pinch.is_some())
}

/// Правая кнопка мыши или долгое нажатие пальцем.
pub fn rmb_pressed() -> bool {
    is_mouse_button_pressed(MouseButton::Right) || long_press()
}
