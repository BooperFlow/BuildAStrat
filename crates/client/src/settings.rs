//! Настройки игры: хранятся в JSON (Linux: ~/.config/buildastrat, Windows: %APPDATA%\BuildAStrat).

use crate::gfx::*;
use crate::theme::*;
use buildastrat_core::MapSize;
use macroquad::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Клавиши, которые можно назначить.
pub const KEYS: &[(KeyCode, &str)] = &[
    (KeyCode::A, "A"), (KeyCode::B, "B"), (KeyCode::C, "C"), (KeyCode::D, "D"), (KeyCode::E, "E"), (KeyCode::F, "F"),
    (KeyCode::G, "G"), (KeyCode::H, "H"), (KeyCode::I, "I"), (KeyCode::J, "J"), (KeyCode::K, "K"), (KeyCode::L, "L"),
    (KeyCode::M, "M"), (KeyCode::N, "N"), (KeyCode::O, "O"), (KeyCode::P, "P"), (KeyCode::Q, "Q"), (KeyCode::R, "R"),
    (KeyCode::S, "S"), (KeyCode::T, "T"), (KeyCode::U, "U"), (KeyCode::V, "V"), (KeyCode::W, "W"), (KeyCode::X, "X"),
    (KeyCode::Y, "Y"), (KeyCode::Z, "Z"),
    (KeyCode::Key0, "0"), (KeyCode::Key1, "1"), (KeyCode::Key2, "2"), (KeyCode::Key3, "3"), (KeyCode::Key4, "4"),
    (KeyCode::Key5, "5"), (KeyCode::Key6, "6"), (KeyCode::Key7, "7"), (KeyCode::Key8, "8"), (KeyCode::Key9, "9"),
    (KeyCode::F1, "F1"), (KeyCode::F2, "F2"), (KeyCode::F3, "F3"), (KeyCode::F4, "F4"), (KeyCode::F5, "F5"),
    (KeyCode::F6, "F6"), (KeyCode::F7, "F7"), (KeyCode::F8, "F8"), (KeyCode::F9, "F9"), (KeyCode::F10, "F10"),
    (KeyCode::F11, "F11"), (KeyCode::F12, "F12"),
    (KeyCode::Up, "↑"), (KeyCode::Down, "↓"), (KeyCode::Left, "←"), (KeyCode::Right, "→"),
    (KeyCode::Space, "Пробел"), (KeyCode::Enter, "Enter"), (KeyCode::Tab, "Tab"), (KeyCode::Backspace, "Backspace"),
    (KeyCode::Insert, "Insert"), (KeyCode::Delete, "Delete"), (KeyCode::Home, "Home"), (KeyCode::End, "End"),
    (KeyCode::PageUp, "PageUp"), (KeyCode::PageDown, "PageDown"),
];

pub fn key_from(code: u16) -> Option<KeyCode> {
    KEYS.iter().map(|k| k.0).find(|k| *k as u16 == code)
}

pub fn key_name(code: u16) -> &'static str {
    KEYS.iter().find(|k| k.0 as u16 == code).map(|k| k.1).unwrap_or("—")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bind {
    EndTurn,
    Home,
    Up,
    Down,
    Left,
    Right,
    Help,
    Fullscreen,
    QuickSave,
}

impl Bind {
    pub const ALL: [Bind; 9] = [Bind::EndTurn, Bind::Home, Bind::Up, Bind::Down, Bind::Left, Bind::Right, Bind::Help, Bind::Fullscreen, Bind::QuickSave];

    pub fn name(self) -> &'static str {
        match self {
            Bind::EndTurn => "Следующий ход",
            Bind::Home => "Камера к мэрии",
            Bind::Up => "Камера вверх",
            Bind::Down => "Камера вниз",
            Bind::Left => "Камера влево",
            Bind::Right => "Камера вправо",
            Bind::Help => "Справка",
            Bind::Fullscreen => "Полный экран",
            Bind::QuickSave => "Быстрое сохранение",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyBinds {
    pub end_turn: u16,
    pub home: u16,
    pub up: u16,
    pub down: u16,
    pub left: u16,
    pub right: u16,
    pub help: u16,
    pub fullscreen: u16,
    pub quick_save: u16,
}

impl Default for KeyBinds {
    fn default() -> Self {
        KeyBinds {
            end_turn: KeyCode::Enter as u16,
            home: KeyCode::H as u16,
            up: KeyCode::W as u16,
            down: KeyCode::S as u16,
            left: KeyCode::A as u16,
            right: KeyCode::D as u16,
            help: KeyCode::F1 as u16,
            fullscreen: KeyCode::F11 as u16,
            quick_save: KeyCode::F5 as u16,
        }
    }
}

impl KeyBinds {
    pub fn get(&self, b: Bind) -> u16 {
        match b {
            Bind::EndTurn => self.end_turn,
            Bind::Home => self.home,
            Bind::Up => self.up,
            Bind::Down => self.down,
            Bind::Left => self.left,
            Bind::Right => self.right,
            Bind::Help => self.help,
            Bind::Fullscreen => self.fullscreen,
            Bind::QuickSave => self.quick_save,
        }
    }

    pub fn set(&mut self, b: Bind, k: u16) {
        *match b {
            Bind::EndTurn => &mut self.end_turn,
            Bind::Home => &mut self.home,
            Bind::Up => &mut self.up,
            Bind::Down => &mut self.down,
            Bind::Left => &mut self.left,
            Bind::Right => &mut self.right,
            Bind::Help => &mut self.help,
            Bind::Fullscreen => &mut self.fullscreen,
            Bind::QuickSave => &mut self.quick_save,
        } = k;
    }

    pub fn pressed(&self, b: Bind) -> bool {
        key_from(self.get(b)).is_some_and(is_key_pressed)
    }

    pub fn down(&self, b: Bind) -> bool {
        key_from(self.get(b)).is_some_and(is_key_down)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    // графика
    pub fullscreen: bool,
    pub vsync: bool,
    pub msaa: u8,
    pub ui_scale: f32,
    /// Версия значений по умолчанию для производительности (1 — MSAA выключено, 0.13).
    /// В старых файлах поля нет — тогда 0, и при загрузке применяется миграция.
    #[serde(default)]
    pub perf_defaults: u8,
    // звук
    pub master_volume: f32,
    pub music_volume: f32,
    pub sfx_volume: f32,
    // интерфейс
    pub show_grid: bool,
    pub show_decor: bool,
    pub show_banners: bool,
    pub tooltip_delay: f32,
    pub notif_seconds: f32,
    // камера и управление
    pub scroll_speed: f32,
    pub zoom_speed: f32,
    pub edge_scroll: bool,
    pub keys: KeyBinds,
    // игра
    pub confirm_end_turn: bool,
    pub confirm_friendly_fire: bool,
    pub autosave: bool,
    /// Автосохранение каждые N ходов.
    pub autosave_every: u32,
    /// Сколько автосохранений хранить.
    pub autosave_keep: u32,
    pub map_size: MapSize,
    // сеть и обновления
    pub port: u16,
    pub last_address: String,
    pub auto_update: bool,
    // новое в 0.12
    /// Анимации (выключены по умолчанию: игра должна идти плавно на любом устройстве).
    pub animations: bool,
    /// Стиль карты по эпохе: бумажная карта начала века, штабная, цифровой планшет.
    pub era_style: bool,
    /// При отдалении — условные военные знаки вместо значков.
    pub map_symbols: bool,
    /// Сводка событий в начале хода.
    pub turn_summary: bool,
    /// Палитра цветов держав для дальтоников.
    pub colorblind: bool,
    pub ambient_volume: f32,
    pub alert_volume: f32,
    /// Звук боёв по положению на экране; в тумане — тишина.
    pub positional_audio: bool,
    /// Без звука, когда окно не в фокусе.
    pub mute_unfocused: bool,
    /// Трёхмерная карта (перспектива, рельеф, модели); выключено — классическая плоская.
    pub graphics_3d: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let name = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "Игрок".into());
        Settings {
            name: name.chars().take(20).collect(),
            fullscreen: true,
            vsync: true,
            msaa: 0,
            perf_defaults: 1,
            ui_scale: 1.0,
            master_volume: 0.8,
            music_volume: 0.35,
            sfx_volume: 0.8,
            show_grid: true,
            show_decor: true,
            show_banners: true,
            tooltip_delay: 0.6,
            notif_seconds: 8.0,
            scroll_speed: 1.0,
            zoom_speed: 1.0,
            edge_scroll: false,
            keys: KeyBinds::default(),
            confirm_end_turn: true,
            confirm_friendly_fire: true,
            autosave: true,
            autosave_every: 1,
            autosave_keep: 5,
            map_size: MapSize::Medium,
            port: buildastrat_core::protocol::DEFAULT_PORT,
            last_address: String::new(),
            auto_update: true,
            animations: false,
            era_style: true,
            map_symbols: true,
            turn_summary: true,
            colorblind: false,
            ambient_volume: 0.4,
            alert_volume: 0.8,
            positional_audio: true,
            mute_unfocused: true,
            graphics_3d: true,
        }
    }
}

pub fn config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    return crate::android::files_dir().map(|d| d.join("config"));
    #[allow(unreachable_code)]
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("BuildAStrat"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|p| p.join("buildastrat"))
    }
}

impl Settings {
    pub fn load() -> Self {
        config_dir().and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok()).and_then(|s| Self::from_json(&s)).unwrap_or_default()
    }

    /// Разобрать сохранённые настройки и применить миграции.
    pub fn from_json(json: &str) -> Option<Self> {
        let mut s: Settings = serde_json::from_str(json).ok()?;
        // 0.13: сглаживание 4x на встроенной графике и экранах высокой плотности
        // втрое замедляло кадр — выключаем один раз, его можно включить в настройках
        if s.perf_defaults < 1 {
            s.msaa = 0;
            s.perf_defaults = 1;
        }
        Some(s)
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir().ok_or("нет папки настроек")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("settings.json"), json).map_err(|e| e.to_string())
    }
}

pub enum SettingsResult {
    Apply(Box<Settings>),
    Cancel,
    CheckUpdates,
}

/// Экран настроек (модальное окно).
pub struct SettingsUi {
    pub draft: Settings,
    original: Settings,
    tab: usize,
    capture: Option<Bind>,
    focus: Option<u32>,
}

const TABS: [&str; 6] = ["Графика", "Звук", "Интерфейс", "Управление", "Игра", "Сеть"];

impl SettingsUi {
    pub fn new(s: &Settings) -> Self {
        SettingsUi { draft: s.clone(), original: s.clone(), tab: 0, capture: None, focus: None }
    }

    /// Сколько места нужно окну (для подгонки масштаба на телефоне).
    pub fn need() -> (f32, f32) {
        if portrait() {
            (440.0, 900.0)
        } else {
            (1000.0, 720.0)
        }
    }

    pub fn frame(&mut self, g: &Gfx, update_status: &str) -> Option<SettingsResult> {
        draw_rectangle(-500.0, -500.0, uw() + 1000.0, uh() + 1000.0, Color::new(0.0, 0.02, 0.05, 0.75));
        // узкий экран: вкладки сверху в два ряда, поля — под подписями
        let nr = narrow();
        let (w, h) = if nr { (uw() - 16.0, uh() - 20.0) } else { (820.0_f32.min(uw() - 20.0), 600.0_f32.min(uh() - 20.0)) };
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        panel(r);
        g.text("НАСТРОЙКИ", r.x + 24.0, r.y + 38.0, 22, GILT, true);

        for (i, t) in TABS.iter().enumerate() {
            let tr = if nr {
                let tw = (w - 40.0) / 3.0;
                Rect::new(r.x + 20.0 + (i % 3) as f32 * tw, r.y + 56.0 + (i / 3) as f32 * 42.0, tw - 4.0, 38.0)
            } else {
                Rect::new(r.x + 20.0, r.y + 64.0 + i as f32 * 46.0, 170.0, 38.0)
            };
            let act = i == self.tab;
            let hov = tr.contains(umouse());
            draw_rectangle(tr.x, tr.y, tr.w, tr.h, if act { Color::new(0.20, 0.30, 0.42, 1.0) } else if hov { PANEL_HI } else { Color::new(0.07, 0.13, 0.2, 1.0) });
            draw_rectangle_lines(tr.x, tr.y, tr.w, tr.h, 1.5, if act { GILT } else { GILT_DIM });
            if nr {
                g.text_c(t, tr.x + tr.w / 2.0, tr.y + tr.h / 2.0, 15, if act { GILT } else { TEXT }, true);
            } else {
                g.text(t, tr.x + 16.0, tr.y + 25.0, 16, if act { GILT } else { TEXT }, true);
            }
            if uclick(tr) {
                self.tab = i;
                self.capture = None;
            }
        }

        let (cx, cw) = if nr { (r.x + 20.0, w - 40.0) } else { (r.x + 215.0, r.w - 240.0) };
        let mut y = r.y + if nr { 150.0 } else { 70.0 };
        let mut row = |g: &Gfx, label: &str, hint: &str| -> (f32, f32) {
            g.text(label, cx, y + 20.0, 16, TEXT, false);
            if nr {
                // подпись и подсказка сверху, поле — строкой ниже, справа
                let mut yy = y + 26.0;
                for l in g.wrap(hint, 12, cw) {
                    g.text(&l, cx, yy + 12.0, 12, TEXT_DIM, false);
                    yy += 16.0;
                }
                let ry = yy + 4.0;
                y = ry + 44.0;
                return (cx + cw - 280.0, ry);
            }
            if !hint.is_empty() {
                g.text(hint, cx, y + 38.0, 12, TEXT_DIM, false);
            }
            let ry = y;
            y += if hint.is_empty() { 44.0 } else { 54.0 };
            (cx + cw - 280.0, ry)
        };
        let d = &mut self.draft;
        let mut check_updates = false;
        match self.tab {
            0 => {
                let (x, yy) = row(g, "Графика карты", "3D: рельеф, свет, модели; 2D: как раньше");
                let mut gi = usize::from(!d.graphics_3d);
                if g.choice(Rect::new(x + 60.0, yy, 220.0, 32.0), &mut gi, &["Новая (3D)", "Классическая (2D)"]) {
                    d.graphics_3d = gi == 0;
                }
                let (x, yy) = row(g, "Полноэкранный режим", "");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.fullscreen);
                let (x, yy) = row(g, "Вертикальная синхронизация", "Ограничивает FPS частотой монитора (после перезапуска)");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.vsync);
                let (x, yy) = row(g, "Сглаживание (MSAA)", "Сглаживает края, но заметно нагружает встроенную графику; после перезапуска");
                let opts = ["Выкл", "2x", "4x", "8x"];
                let mut i = match d.msaa {
                    0 | 1 => 0,
                    2 => 1,
                    4 => 2,
                    _ => 3,
                };
                if g.choice(Rect::new(x + 80.0, yy, 200.0, 32.0), &mut i, &opts) {
                    d.msaa = [0, 2, 4, 8][i];
                }
                let (x, yy) = row(g, "Масштаб интерфейса и шрифта", "");
                g.slider(Rect::new(x + 60.0, yy + 2.0, 150.0, 30.0), &mut d.ui_scale, 0.7, 1.6, 0.05);
                g.text(&format!("{:.0}%", d.ui_scale * 100.0), x + 225.0, yy + 22.0, 15, TEXT, true);
                let (x, yy) = row(g, "Анимации", "Плавное движение, вспышки; выключены, чтобы игра шла ровно");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.animations);
                let (x, yy) = row(g, "Стиль карты по эпохе", "Бумага 1900-х, штабная карта 1940-х, цифровой экран 1970-х");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.era_style);
                let (x, yy) = row(g, "Условные знаки при отдалении", "Войска — военными знаками, мелочи скрыты");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.map_symbols);
            }
            1 => {
                for (label, v) in [("Общая громкость", &mut d.master_volume), ("Музыка", &mut d.music_volume), ("Эффекты", &mut d.sfx_volume), ("Фон (город, море, ветер)", &mut d.ambient_volume), ("Тревоги и сигналы", &mut d.alert_volume)] {
                    let (x, yy) = row(g, label, "");
                    if g.slider(Rect::new(x + 60.0, yy + 2.0, 150.0, 30.0), v, 0.0, 1.0, 0.05) {
                        crate::audio::play(crate::audio::Sfx::Click);
                    }
                    g.text(&format!("{:.0}%", *v * 100.0), x + 225.0, yy + 22.0, 15, TEXT, true);
                }
                let (x, yy) = row(g, "Звук по месту на экране", "Бои в тумане войны не слышны");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.positional_audio);
                let (x, yy) = row(g, "Тишина в фоне", "Когда окно игры не активно");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.mute_unfocused);
                g.text("Музыка и эффекты синтезируются прямо в игре.", cx, y + 16.0, 13, TEXT_DIM, false);
            }
            2 => {
                let (x, yy) = row(g, "Сетка клеток", "Контуры больших и маленьких клеток");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.show_grid);
                let (x, yy) = row(g, "Декор местности", "Деревья, горы, волны в пустых клетках");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.show_decor);
                let (x, yy) = row(g, "Баннеры мэрий", "");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.show_banners);
                let (x, yy) = row(g, "Задержка подсказок", "");
                g.slider(Rect::new(x + 60.0, yy + 2.0, 150.0, 30.0), &mut d.tooltip_delay, 0.0, 2.0, 0.1);
                g.text(&format!("{:.1} с", d.tooltip_delay), x + 225.0, yy + 22.0, 15, TEXT, true);
                let (x, yy) = row(g, "Сводка хода", "Окно с главными событиями в начале хода");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.turn_summary);
                let (x, yy) = row(g, "Цвета для дальтоников", "Цвета держав, различимые при нарушениях цветового зрения");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.colorblind);
                let (x, yy) = row(g, "Время уведомлений", "");
                g.slider(Rect::new(x + 60.0, yy + 2.0, 150.0, 30.0), &mut d.notif_seconds, 3.0, 20.0, 1.0);
                g.text(&format!("{:.0} с", d.notif_seconds), x + 225.0, yy + 22.0, 15, TEXT, true);
            }
            3 => {
                let (x, yy) = row(g, "Скорость камеры", "");
                g.slider(Rect::new(x + 60.0, yy + 2.0, 150.0, 30.0), &mut d.scroll_speed, 0.3, 3.0, 0.1);
                g.text(&format!("{:.1}x", d.scroll_speed), x + 225.0, yy + 22.0, 15, TEXT, true);
                let (x, yy) = row(g, "Скорость масштабирования", "");
                g.slider(Rect::new(x + 60.0, yy + 2.0, 150.0, 30.0), &mut d.zoom_speed, 0.3, 3.0, 0.1);
                g.text(&format!("{:.1}x", d.zoom_speed), x + 225.0, yy + 22.0, 15, TEXT, true);
                let (x, yy) = row(g, "Прокрутка у края экрана", "");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.edge_scroll);
                g.text("Клавиши (стрелки работают всегда, Esc — меню/отмена)", cx, y + 16.0, 13, TEXT_DIM, false);
                y += 26.0;
                for (i, b) in Bind::ALL.iter().enumerate() {
                    let col = i % 2;
                    let bx = cx + col as f32 * (cw / 2.0);
                    let by = y + (i / 2) as f32 * 40.0;
                    g.text(b.name(), bx, by + 21.0, 14, TEXT, false);
                    let br = Rect::new(bx + cw / 2.0 - 110.0, by, 96.0, 30.0);
                    let label = if self.capture == Some(*b) { "нажмите…".to_string() } else { key_name(d.keys.get(*b)).to_string() };
                    if g.button(br, &label, true) {
                        self.capture = Some(*b);
                    }
                }
                if let Some(b) = self.capture {
                    if let Some(k) = KEYS.iter().map(|k| k.0).find(|k| is_key_pressed(*k)) {
                        // клавиша уже занята — меняем местами
                        let code = k as u16;
                        if let Some(other) = Bind::ALL.iter().find(|o| **o != b && d.keys.get(**o) == code) {
                            let old = d.keys.get(b);
                            d.keys.set(*other, old);
                        }
                        d.keys.set(b, code);
                        self.capture = None;
                    } else if is_key_pressed(KeyCode::Escape) {
                        self.capture = None;
                    }
                }
            }
            4 => {
                let (x, yy) = row(g, "Ваше имя", "Показывается в сетевой игре");
                g.text_field(Rect::new(x + 30.0, yy, 250.0, 34.0), &mut d.name, 1, &mut self.focus, 20, any_char);
                let (x, yy) = row(g, "Размер карты по умолчанию", "");
                let opts: Vec<&str> = MapSize::ALL.iter().map(|m| m.name()).collect();
                let mut i = MapSize::ALL.iter().position(|m| *m == d.map_size).unwrap_or(1);
                if g.choice(Rect::new(x + 80.0, yy, 200.0, 32.0), &mut i, &opts) {
                    d.map_size = MapSize::ALL[i];
                }
                let (x, yy) = row(g, "Подтверждать конец хода", "Если у юнитов остались ходы");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.confirm_end_turn);
                let (x, yy) = row(g, "Предупреждать об атаке своих", "Окно подтверждения перед огнём по своим юнитам и зданиям");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.confirm_friendly_fire);
                let (x, yy) = row(g, "Автосохранение", "В начале хода; хранятся последние N файлов");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.autosave);
                if d.autosave {
                    let (x, yy) = row(g, "Сохранять каждые", "");
                    let every = [1u32, 2, 3, 5, 10];
                    let labels = ["1 ход", "2 хода", "3 хода", "5 ходов", "10 ходов"];
                    let mut i = every.iter().position(|e| *e == d.autosave_every).unwrap_or(0);
                    if g.choice(Rect::new(x + 80.0, yy, 200.0, 32.0), &mut i, &labels) {
                        d.autosave_every = every[i];
                    }
                    let (x, yy) = row(g, "Хранить автосохранений", "");
                    let mut keep = d.autosave_keep as f32;
                    if g.slider(Rect::new(x + 60.0, yy + 2.0, 150.0, 30.0), &mut keep, 1.0, 20.0, 1.0) {
                        d.autosave_keep = keep as u32;
                    }
                    g.text(&d.autosave_keep.to_string(), x + 225.0, yy + 22.0, 15, TEXT, true);
                }
            }
            _ => {
                let (x, yy) = row(g, "Порт сервера", "TCP-порт для «Создать сервер»");
                let mut port = d.port.to_string();
                if g.text_field(Rect::new(x + 150.0, yy, 130.0, 34.0), &mut port, 2, &mut self.focus, 5, digit_char) {
                    d.port = port.parse().unwrap_or(0);
                }
                let (x, yy) = row(g, "Автообновление", "Скачивать новые версии с GitHub при запуске");
                g.toggle(Rect::new(x + 228.0, yy + 4.0, 52.0, 26.0), &mut d.auto_update);
                let (x, yy) = row(g, &format!("Версия {}", crate::updater::VERSION), update_status);
                if g.button(Rect::new(x + 80.0, yy, 200.0, 32.0), "Проверить сейчас", true) {
                    check_updates = true;
                }
                if let Some(dir) = config_dir().filter(|_| !nr) {
                    g.text(&format!("Файл настроек: {}", dir.join("settings.json").display()), cx, y + 20.0, 12, TEXT_DIM, false);
                }
            }
        }
        if check_updates {
            return Some(SettingsResult::CheckUpdates);
        }

        // нижние кнопки
        let by = r.y + r.h - 56.0;
        // узкий экран: три равные кнопки
        let bw = (w - 48.0 - 16.0) / 3.0;
        let (b1, b2, b3) = if nr {
            (Rect::new(r.x + 24.0, by, bw, 38.0), Rect::new(r.x + 32.0 + bw, by, bw, 38.0), Rect::new(r.x + 40.0 + bw * 2.0, by, bw, 38.0))
        } else {
            (Rect::new(r.x + 24.0, by, 180.0, 36.0), Rect::new(r.x + r.w - 380.0, by, 170.0, 36.0), Rect::new(r.x + r.w - 200.0, by, 176.0, 36.0))
        };
        if g.button(b1, if nr { "Сброс" } else { "По умолчанию" }, true) {
            let name = self.draft.name.clone();
            self.draft = Settings { name, ..Settings::default() };
        }
        let changed = self.draft != self.original;
        if g.button(b2, "Отмена", true) || (is_key_pressed(KeyCode::Escape) && self.capture.is_none() && self.focus.is_none()) {
            return Some(SettingsResult::Cancel);
        }
        if g.button(b3, if changed { "Применить" } else { "Готово" }, true) {
            if self.draft.port == 0 {
                self.draft.port = buildastrat_core::protocol::DEFAULT_PORT;
            }
            return Some(SettingsResult::Apply(Box::new(self.draft.clone())));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn old_settings_turn_msaa_off_once() {
        let old = Settings::from_json(r#"{"msaa": 4, "vsync": true}"#).unwrap();
        assert_eq!((old.msaa, old.perf_defaults), (0, 1));
        // выбор игрока после миграции сохраняется
        let chosen = Settings::from_json(r#"{"msaa": 4, "perf_defaults": 1}"#).unwrap();
        assert_eq!(chosen.msaa, 4);
        assert_eq!(Settings::default().msaa, 0);
    }
}
