//! Главное меню, настройка одиночной игры, сетевое меню и лобби.

use crate::backend::Backend;
use crate::gfx::*;
use crate::netinfo::{local_addrs, LocalAddr};
use crate::saves::{self, SaveInfo};
use std::path::PathBuf;
use crate::settings::Settings;
use crate::theme::*;
use crate::updater::{UpdateStatus, VERSION};
use crate::view::{corner, hex_center};
use buildastrat_core::state::PLAYER_COLORS;
use buildastrat_core::{GameConfig, Map, MapSize, PlayerSetup};
use buildastrat_server::{ServerConfig, ServerHandle};
use macroquad::prelude::*;

pub enum MenuOut {
    Local(GameConfig),
    LoadLocal(PathBuf),
    LoadHost(PathBuf),
    Host(ServerConfig),
    /// Адрес, пароль, зрителем.
    Join(String, String, bool),
    Settings,
    Quit,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Page {
    Main,
    Single,
    Multi,
    Load,
    /// Настройка мира (возврат — на `world_back`).
    World,
}

const SLOT_OPTS: [&str; 3] = ["Компьютер", "Человек (этот ПК)", "Закрыт"];

pub struct Menu {
    page: Page,
    bg: Map,
    logo: Texture2D,
    map_idx: usize,
    seed: String,
    slots: [usize; 3],
    host_humans: usize,
    host_ai: usize,
    port: String,
    address: String,
    host_pw: String,
    join_pw: String,
    focus: Option<u32>,
    fog: bool,
    host_fog: bool,
    /// Настройки генерации карты (общие для одиночной и сетевой игры).
    gen: buildastrat_core::map::MapGen,
    world_back: Page,
    /// Режим: пошаговый (false) или реальное время (true).
    realtime: bool,
    /// Условия победы: 0 — реалистичные до 2000 г., 1 — без даты, 2 — до 1950 г., 3 — классика.
    victory: usize,
    /// Экономическая победа.
    economic: bool,
    /// Длительность хода: 0 — месяц, 1 — квартал, 2 — полгода, 3 — год.
    pace: usize,
    /// Раскрытые разделы настройки мира: мир, правила, природа.
    world_open: [bool; 3],
    /// Сеть: таймер хода (индекс в списке) и команды.
    timer: usize,
    teams: bool,
    /// Вход зрителем.
    spectate: bool,
    /// Поиск серверов в локальной сети (идёт в фоне).
    lan: Option<std::sync::Arc<std::sync::Mutex<Option<Vec<(std::net::SocketAddr, serde_json::Value)>>>>>,
    /// Предпросмотр: ключ настроек и сгенерированная карта.
    preview: Option<(String, Map)>,
    saves: Vec<SaveInfo>,
    scroll: f32,
    confirm_delete: Option<PathBuf>,
    pub error: Option<(String, f64, Color)>,
}

pub fn random_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64 % 1_000_000).unwrap_or(2026)
}

pub fn logo() -> Texture2D {
    let t = Texture2D::from_file_with_format(include_bytes!("../../../assets/icon/icon_256.png"), Some(ImageFormat::Png));
    t.set_filter(FilterMode::Linear);
    t
}

/// Фон из сгенерированной карты, медленно плывущий.
pub fn draw_map_backdrop(map: &Map, t: f32) {
    // фон должен закрывать и высокий экран телефона
    let z = 0.9 * crate::gfx::platform_density().max(screen_height() / 1900.0);
    let s = crate::view::HEX * z;
    let off = vec2(-200.0 + (t * 8.0) % 600.0, -120.0);
    for (i, tile) in map.tiles.iter().enumerate() {
        let c = hex_center(map.hex_at(i)) * z + off;
        if c.x < -s * 2.0 || c.y < -s * 2.0 || c.x > screen_width() + s * 2.0 || c.y > screen_height() + s * 2.0 {
            continue;
        }
        let base = terrain_color(tile.terrain);
        for k in 0..6 {
            draw_triangle(c, c + corner(k) * s, c + corner(k + 1) * s, shade(base, [1.0, 0.95, 0.91, 0.94, 0.97, 1.03][k]));
        }
    }
    draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::new(0.02, 0.05, 0.09, 0.72));
}

impl Menu {
    pub fn new(settings: &Settings) -> Self {
        let (bg, _) = Map::generate(44, 30, random_seed(), 0);
        Menu {
            page: Page::Main,
            bg,
            logo: logo(),
            map_idx: MapSize::ALL.iter().position(|m| *m == settings.map_size).unwrap_or(1),
            seed: random_seed().to_string(),
            slots: [0, 2, 2],
            host_humans: 0,
            host_ai: 0,
            port: settings.port.to_string(),
            address: settings.last_address.clone(),
            host_pw: String::new(),
            join_pw: String::new(),
            focus: None,
            fog: true,
            host_fog: true,
            gen: Default::default(),
            world_back: Page::Single,
            realtime: false,
            victory: 0,
            economic: false,
            pace: 0,
            world_open: [true, true, !narrow()],
            timer: 0,
            teams: false,
            spectate: false,
            lan: None,
            preview: None,
            saves: saves::list(),
            scroll: 0.0,
            confirm_delete: None,
            error: None,
        }
    }

    /// Месяцев в ходе по настройке.
    pub fn months(&self) -> u8 {
        [1, 3, 6, 12][self.pace.min(3)]
    }

    /// Условия победы из настроек меню.
    pub fn victory_rules(&self) -> buildastrat_core::war::VictoryRules {
        use buildastrat_core::war::VictoryRules;
        let end_year = match self.victory {
            0 => Some(2000),
            2 => Some(1950),
            _ => None,
        };
        match self.victory {
            3 => VictoryRules::classic(),
            _ => VictoryRules { end_year, economic: self.economic, ..VictoryRules::realistic() },
        }
    }

    pub fn host_password(&self) -> String {
        self.host_pw.trim().to_string()
    }

    /// Перечитать список сохранений (после возврата в меню).
    pub fn refresh(&mut self) {
        self.saves = saves::list();
    }

    pub fn error(&mut self, e: impl Into<String>) {
        self.error = Some((e.into(), get_time(), BAD));
    }

    pub fn info(&mut self, m: impl Into<String>) {
        self.error = Some((m.into(), get_time(), GOOD));
    }

    /// Только для отладочных скриншотов.
    pub fn debug_page(&mut self, p: &str) {
        self.page = match p {
            "single" => Page::Single,
            "multi" => Page::Multi,
            "load" => Page::Load,
            "world" => {
                self.gen.world = buildastrat_core::map::WorldType::Archipelago;
                Page::World
            }
            _ => Page::Main,
        };
    }

    /// Сколько места нужно текущей странице (для подгонки масштаба на телефоне).
    pub fn need(&self) -> (f32, f32) {
        // телефон в портрете: страницы перестраиваются в одну колонку
        if portrait() {
            return match self.page {
                Page::Main => (440.0, 720.0),
                Page::Single => (440.0, 680.0),
                Page::Multi => (440.0, 960.0),
                Page::Load => (440.0, 760.0),
                Page::World => (440.0, 1000.0),
            };
        }
        match self.page {
            Page::Main => (460.0, 720.0),
            Page::Single => (680.0, 600.0),
            Page::Load => (900.0, 640.0),
            _ => (1000.0, 720.0),
        }
    }

    pub fn draw_bg(&self) {
        draw_map_backdrop(&self.bg, get_time() as f32);
    }

    /// Рисует меню (в координатах UI) и возвращает выбор игрока.
    pub fn frame(&mut self, g: &Gfx, settings: &mut Settings, upd: &UpdateStatus) -> Option<MenuOut> {
        let out = match self.page {
            Page::Main => self.main_page(g),
            Page::Single => self.single_page(g, settings),
            Page::Multi => self.multi_page(g, settings),
            Page::Load => self.load_page(g),
            Page::World => self.world_page(g),
        };
        let ver = format!("Версия {VERSION}");
        g.text(&ver, 16.0, uh() - 16.0, 13, TEXT_DIM, false);
        let us = upd.describe();
        // не влезает рядом с версией — строкой выше
        let uy = if g.text_w(&us, 13, false) + g.text_w(&ver, 13, false) + 48.0 > uw() { uh() - 36.0 } else { uh() - 16.0 };
        g.text(&us, uw() - g.text_w(&us, 13, false) - 16.0, uy, 13, TEXT_DIM, false);
        if let Some((e, t, col)) = &self.error {
            if get_time() - t < 8.0 {
                let w = g.text_w(e, 15, false) + 40.0;
                let r = Rect::new((uw() - w) / 2.0, uh() - 80.0, w, 40.0);
                panel(r);
                g.text_c(e, r.x + r.w / 2.0, r.y + r.h / 2.0, 15, *col, false);
            }
        }
        out
    }

    fn title(&self, g: &Gfx, y: f32) {
        let size = 150.0;
        draw_texture_ex(&self.logo, uw() / 2.0 - size / 2.0, y, WHITE, DrawTextureParams { dest_size: Some(vec2(size, size)), ..Default::default() });
        g.text_c("BUILDASTRAT", uw() / 2.0, y + size + 34.0, 46, GILT, true);
        g.text_c("пошаговая стратегия современности", uw() / 2.0, y + size + 74.0, 16, TEXT_DIM, false);
    }

    fn main_page(&mut self, g: &Gfx) -> Option<MenuOut> {
        let top = (uh() / 2.0 - 330.0).max(20.0);
        self.title(g, top);
        let bw = 340.0;
        let x = uw() / 2.0 - bw / 2.0;
        let mut y = top + 270.0;
        let mut out = None;
        let latest = self.saves.iter().find(|s| !s.finished && s.error.is_none()).map(|s| (s.path.clone(), s.label.clone(), s.saved_at));
        let has_saves = !self.saves.is_empty();
        let items: Vec<(&str, u8)> = [("Продолжить", 4), ("Одиночная игра", 0), ("Сетевая игра", 1), ("Загрузить игру", 5), ("Настройки", 2), ("Выход", 3)]
            .into_iter()
            .filter(|(_, a)| (*a != 4 || latest.is_some()) && (*a != 5 || has_saves))
            .collect();
        for (label, act) in items {
            if g.button_sized(Rect::new(x, y, bw, 50.0), label, true, 18) {
                match act {
                    0 => self.page = Page::Single,
                    1 => self.page = Page::Multi,
                    2 => out = Some(MenuOut::Settings),
                    4 => out = latest.as_ref().map(|l| MenuOut::LoadLocal(l.0.clone())),
                    5 => {
                        self.refresh();
                        self.scroll = 0.0;
                        self.page = Page::Load;
                    }
                    _ => out = Some(MenuOut::Quit),
                }
            }
            if act == 4 {
                if let Some((_, label, at)) = &latest {
                    g.text_c(&format!("{label} · {}", saves::ago(*at)), uw() / 2.0, y + 62.0, 12, TEXT_DIM, false);
                    y += 16.0;
                }
            }
            y += 60.0;
        }
        if is_key_pressed(KeyCode::Escape) {
            out = Some(MenuOut::Quit);
        }
        out
    }

    fn single_page(&mut self, g: &Gfx, settings: &Settings) -> Option<MenuOut> {
        let nr = narrow();
        let (w, h) = if nr { (uw() - 16.0, 640.0) } else { (660.0, 570.0) };
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        panel(r);
        g.text("ОДИНОЧНАЯ ИГРА", r.x + 28.0, r.y + 42.0, 22, GILT, true);
        let lx = r.x + 28.0;
        let chw = if nr { 200.0 } else { 300.0 };
        let cx = if nr { r.x + w - 28.0 - chw } else { r.x + 330.0 };
        let mut y = r.y + 70.0;

        g.text("Мир", lx, y + 22.0, 16, TEXT, false);
        g.text(&self.world_summary(), lx + 60.0, y + 22.0, 14, TEXT_DIM, false);
        let wb = if nr { Rect::new(lx, y + 34.0, w - 56.0, 38.0) } else { Rect::new(cx + 100.0, y, 200.0, 34.0) };
        if g.button(wb, "Настроить мир…", true) {
            self.world_back = Page::Single;
            self.page = Page::World;
        }
        y += if nr { 90.0 } else { 50.0 };
        g.text("Туман войны", lx, y + 20.0, 16, TEXT, false);
        g.toggle(Rect::new(if nr { cx + chw - 52.0 } else { cx }, y + 2.0, 52.0, 26.0), &mut self.fog);
        y += 48.0;

        g.text("Участники", lx, y + 16.0, 17, GILT, true);
        y += 32.0;
        let player_row = |y: f32, i: usize| {
            let c = PLAYER_COLORS[i];
            draw_rectangle(lx, y + 8.0, 18.0, 18.0, rgb(c));
            draw_rectangle_lines(lx, y + 8.0, 18.0, 18.0, 1.0, GILT);
        };
        player_row(y, 0);
        g.text(&format!("{} (вы)", settings.name), lx + 30.0, y + 23.0, 16, TEXT, true);
        g.text("Человек", cx + chw / 2.0 - 30.0, y + 23.0, 15, TEXT_DIM, false);
        y += 46.0;
        for i in 0..3 {
            player_row(y, i + 1);
            g.text(&format!("Игрок {}", i + 2), lx + 30.0, y + 23.0, 16, if self.slots[i] == 2 { TEXT_DIM } else { TEXT }, false);
            g.choice(Rect::new(cx, y, chw, 34.0), &mut self.slots[i], &SLOT_OPTS);
            y += 46.0;
        }
        for l in g.wrap("«Человек (этот ПК)» — игра по очереди за одним компьютером, ход передаётся с экраном-заставкой.", 13, w - 56.0) {
            g.text(&l, lx, y + 16.0, 13, TEXT_DIM, false);
            y += 18.0;
        }

        let players = 1 + self.slots.iter().filter(|s| **s != 2).count();
        let by = r.y + r.h - 60.0;
        let (bw1, bw2) = if nr { (130.0, 170.0) } else { (160.0, 200.0) };
        if g.button(Rect::new(r.x + 28.0, by, bw1, 38.0), "Назад", true) || (is_key_pressed(KeyCode::Escape) && self.focus.is_none()) {
            self.page = Page::Main;
        }
        if g.button_sized(Rect::new(r.x + r.w - 28.0 - bw2, by, bw2, 38.0), "Начать", players >= 2, 16) {
            let mut setups = vec![PlayerSetup::human(settings.name.clone())];
            let (mut ai_n, mut hum_n) = (0, 1);
            for s in self.slots {
                match s {
                    0 => {
                        ai_n += 1;
                        setups.push(PlayerSetup::ai(format!("Компьютер {ai_n}")));
                    }
                    1 => {
                        hum_n += 1;
                        setups.push(PlayerSetup::human(format!("Игрок {hum_n}")));
                    }
                    _ => {}
                }
            }
            let seed = self.seed.parse().unwrap_or_else(|_| random_seed());
            let mode = if self.realtime { buildastrat_core::GameMode::RealTime } else { buildastrat_core::GameMode::TurnBased };
            return Some(MenuOut::Local(GameConfig { fog: self.fog, gen: self.gen, mode, victory: self.victory_rules(), months: self.months(), ..GameConfig::new(MapSize::ALL[self.map_idx], seed, setups) }));
        }
        if players < 2 {
            g.text("Нужно хотя бы 2 участника", r.x + r.w - 228.0, by - 10.0, 13, BAD, false);
        }
        None
    }

    fn multi_page(&mut self, g: &Gfx, settings: &mut Settings) -> Option<MenuOut> {
        let nr = narrow();
        let (w, h) = if nr { (uw() - 16.0, 940.0) } else { (940.0_f32.min(uw() - 20.0), 660.0) };
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        panel(r);
        g.text("СЕТЕВАЯ ИГРА", r.x + 28.0, r.y + 42.0, 22, GILT, true);
        if nr {
            g.text("Ваше имя", r.x + 28.0, r.y + 80.0, 15, TEXT, false);
            g.text_field(Rect::new(r.x + 120.0, r.y + 58.0, w - 148.0, 34.0), &mut settings.name, 1, &mut self.focus, 20, any_char);
        } else {
            g.text("Ваше имя", r.x + w - 420.0, r.y + 38.0, 15, TEXT, false);
            g.text_field(Rect::new(r.x + w - 330.0, r.y + 16.0, 300.0, 34.0), &mut settings.name, 1, &mut self.focus, 20, any_char);
        }

        // узкий экран: «Создать» и «Подключиться» друг под другом
        let col = if nr { w - 56.0 } else { (w - 84.0) / 2.0 };
        let lx = r.x + 28.0;
        let top = r.y + if nr { 108.0 } else { 76.0 };
        let (rx, ctop) = if nr { (lx, top + 412.0) } else { (lx + col + 28.0, top) };
        // узкий экран: блок подключения ниже и короче
        let cbh = if nr { 340.0 } else { 400.0 };
        for (x, t, ty, bh) in [(lx, "Создать сервер", top, 400.0), (rx, "Подключиться", ctop, cbh)] {
            draw_rectangle_lines(x, ty, col, bh, 1.0, alpha(GILT, 0.4));
            g.text(t, x + 18.0, ty + 32.0, 18, GILT, true);
        }
        let mut out = None;

        // хост
        let fx = lx + col - 220.0;
        let mut y = top + 54.0;
        let humans = ["2", "3", "4", "5", "6", "7", "8"];
        g.text("Мест для людей", lx + 18.0, y + 22.0, 15, TEXT, false);
        g.choice(Rect::new(fx, y, 200.0, 34.0), &mut self.host_humans, &humans);
        y += 46.0;
        let max_ai = buildastrat_core::state::MAX_PLAYERS - (self.host_humans + 2);
        self.host_ai = self.host_ai.min(max_ai);
        let ai_opts: Vec<String> = (0..=max_ai).map(|i| i.to_string()).collect();
        let ai_refs: Vec<&str> = ai_opts.iter().map(|s| s.as_str()).collect();
        g.text("Компьютеров", lx + 18.0, y + 22.0, 15, TEXT, false);
        g.choice(Rect::new(fx, y, 200.0, 34.0), &mut self.host_ai, &ai_refs);
        y += 46.0;
        g.text("Мир", lx + 18.0, y + 22.0, 15, TEXT, false);
        if g.button(Rect::new(fx, y, 200.0, 34.0), "Настроить…", true) {
            self.world_back = Page::Multi;
            self.page = Page::World;
        }
        g.text(&self.world_summary(), lx + 18.0, y + 40.0, 11, TEXT_DIM, false);
        y += 46.0;
        g.text("Порт TCP", lx + 18.0, y + 22.0, 15, TEXT, false);
        g.text_field(Rect::new(fx, y, 200.0, 34.0), &mut self.port, 2, &mut self.focus, 5, digit_char);
        y += 46.0;
        g.text("Туман войны", lx + 18.0, y + 22.0, 15, TEXT, false);
        g.toggle(Rect::new(fx, y + 4.0, 52.0, 26.0), &mut self.host_fog);
        y += 46.0;
        g.text("Пароль комнаты", lx + 18.0, y + 16.0, 15, TEXT, false);
        g.text("необязательно", lx + 18.0, y + 32.0, 11, TEXT_DIM, false);
        g.text_field(Rect::new(fx, y, 200.0, 34.0), &mut self.host_pw, 4, &mut self.focus, 32, any_char);
        if g.button_sized(Rect::new(lx + 18.0, top + 344.0, col - 36.0, 42.0), "Создать сервер", true, 16) {
            match self.port.parse::<u16>() {
                Ok(p) if p > 0 => {
                    settings.port = p;
                    out = Some(MenuOut::Host(ServerConfig {
                        port: p,
                        max_humans: self.host_humans + 2,
                        ai: self.host_ai,
                        seed: self.seed.parse().unwrap_or_else(|_| random_seed()),
                        map: MapSize::ALL[self.map_idx],
                        fog: self.host_fog,
                        auto_start: false,
                        log: false,
                        load: None,
                        password: self.host_pw.trim().to_string(),
                        gen: self.gen,
                        autosave: None,
                        mode: if self.realtime { buildastrat_core::GameMode::RealTime } else { buildastrat_core::GameMode::TurnBased },
                        victory: self.victory_rules(),
                        turn_secs: [0, 60, 120, 300, 600][self.timer.min(4)],
                        teams: self.teams,
                        hot_join: true,
                        months: self.months(),
                    }));
                }
                _ => self.error("Неверный порт"),
            }
        }

        // клиент
        let mut y = ctop + 54.0;
        g.text("Адрес хоста (IP или IP:порт)", rx + 18.0, y + 16.0, 15, TEXT, false);
        y += 28.0;
        g.text_field(Rect::new(rx + 18.0, y, col - 36.0, 36.0), &mut self.address, 3, &mut self.focus, 60, addr_char);
        y += 52.0;
        for l in g.wrap("Пример: 192.168.1.10 или 100.101.102.103:7777. Порт по умолчанию — 7777.", 13, col - 36.0) {
            g.text(&l, rx + 18.0, y + 12.0, 13, TEXT_DIM, false);
            y += 18.0;
        }
        y += 14.0;
        g.text("Пароль комнаты (если задан)", rx + 18.0, y + 16.0, 15, TEXT, false);
        y += 26.0;
        g.text_field(Rect::new(rx + 18.0, y, col - 36.0, 36.0), &mut self.join_pw, 5, &mut self.focus, 32, any_char);
        y += 46.0;
        // поиск серверов в локальной сети и вход зрителем
        let half = (col - 46.0) / 2.0;
        let searching = self.lan.as_ref().is_some_and(|l| l.lock().is_ok_and(|x| x.is_none()));
        if g.button_sized(Rect::new(rx + 18.0, y, half, 32.0), if searching { "Ищем…" } else { "Найти в локальной сети" }, !searching, 12) {
            let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
            let s2 = slot.clone();
            std::thread::spawn(move || {
                let found = buildastrat_server::discover();
                if let Ok(mut x) = s2.lock() {
                    *x = Some(found);
                }
            });
            self.lan = Some(slot);
        }
        g.text("Зрителем", rx + 28.0 + half, y + 21.0, 14, TEXT, false);
        g.toggle(Rect::new(rx + col - 70.0, y + 3.0, 52.0, 26.0), &mut self.spectate);
        y += 38.0;
        let found: Vec<(std::net::SocketAddr, serde_json::Value)> = self.lan.as_ref().and_then(|l| l.lock().ok().and_then(|x| x.clone())).unwrap_or_default();
        if self.lan.is_some() && !searching && found.is_empty() {
            g.text("В локальной сети серверов не найдено", rx + 18.0, y + 14.0, 12, TEXT_DIM, false);
        }
        for (addr, v) in found.iter().take(2) {
            let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("Сервер");
            let pl = v.get("players").and_then(|x| x.as_u64()).unwrap_or(0);
            let mx = v.get("max").and_then(|x| x.as_u64()).unwrap_or(0);
            let started = v.get("started").and_then(|x| x.as_bool()).unwrap_or(false);
            let label = format!("{name} · {pl}/{mx}{} · {addr}", if started { " · идёт игра" } else { "" });
            if g.button_sized(Rect::new(rx + 18.0, y, col - 36.0, 28.0), &label, true, 12) {
                self.address = addr.to_string();
            }
            y += 32.0;
        }
        let can_join = !self.address.trim().is_empty();
        if g.button_sized(Rect::new(rx + 18.0, ctop + cbh - 56.0, col - 36.0, 42.0), "Подключиться", can_join, 16) || (can_join && self.focus == Some(3) && is_key_pressed(KeyCode::Enter)) {
            settings.last_address = self.address.trim().to_string();
            out = Some(MenuOut::Join(self.address.trim().to_string(), self.join_pw.trim().to_string(), self.spectate));
        }

        // справка о способах подключения (на узком экране — только про шифрование)
        let mut y = top + 418.0;
        if nr {
            y = ctop + cbh + 14.0;
            for l in g.wrap("Весь трафик зашифрован. Пароль комнаты не пустит посторонних.", 12, w - 56.0) {
                g.text(&l, lx, y + 8.0, 12, GOOD, false);
                y += 16.0;
            }
        }
        if !nr {
        g.text("Весь трафик зашифрован (Noise: X25519 + ChaCha20-Poly1305). Пароль комнаты не пустит посторонних и защитит от подмены сервера.", lx, y - 4.0, 12, GOOD, false);
        y += 10.0;
        let help = [
            ("Локальная сеть:", "все в одной Wi-Fi/LAN — подключайтесь по адресу «Локальная сеть» из лобби хоста."),
            ("Через VPN:", "Tailscale, ZeroTier, Radmin VPN или Hamachi — все входят в одну виртуальную сеть и подключаются по VPN-адресу хоста. Ничего настраивать на роутере не нужно."),
            ("Напрямую:", "откройте (пробросьте) TCP-порт на роутере хоста и подключайтесь по его внешнему IP."),
        ];
        for (t, d) in help {
            g.text(t, lx, y + 14.0, 14, GILT, true);
            let tw = g.text_w(t, 14, true) + 8.0;
            for (i, l) in g.wrap(d, 13, w - 56.0 - tw).into_iter().enumerate() {
                g.text(&l, lx + tw, y + 14.0 + i as f32 * 17.0, 13, TEXT, false);
                y += if i == 0 { 0.0 } else { 17.0 };
            }
            y += 24.0;
        }
        }

        let bw1 = if nr { 110.0 } else { 160.0 };
        if g.button(Rect::new(r.x + 28.0, r.y + r.h - 54.0, bw1, 36.0), "Назад", true) || (is_key_pressed(KeyCode::Escape) && self.focus.is_none()) {
            self.page = Page::Main;
        }
        let (cw2, cl) = if nr { (w - 56.0 - bw1 - 10.0, "Продолжить сохранённую…") } else { (300.0, "Продолжить сохранённую по сети…") };
        if g.button(Rect::new(r.x + r.w - 28.0 - cw2, r.y + r.h - 54.0, cw2, 36.0), cl, true) {
            self.refresh();
            self.scroll = 0.0;
            self.page = Page::Load;
        }
        out
    }

    fn world_summary(&self) -> String {
        let mode = if self.realtime { "реальное время" } else { ["ход — месяц", "ход — квартал", "ход — полгода", "ход — год"][self.pace.min(3)] };
        format!("{} · {} · {mode}", self.gen.world.name(), MapSize::ALL[self.map_idx].name())
    }

    fn world_page(&mut self, g: &Gfx) -> Option<MenuOut> {
        use buildastrat_core::map::{MapGen, WorldType};
        let nr = narrow();
        let (w, h) = if nr { (uw() - 16.0, (uh() - 16.0).min(1080.0)) } else { (980.0_f32.min(uw() - 20.0), 770.0_f32.min(uh() - 16.0)) };
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        panel(r);
        g.text("НАСТРОЙКА МИРА", r.x + 28.0, r.y + 42.0, 22, GILT, true);
        let lx = r.x + 28.0;
        // узкий экран: поля прижаты вправо, ширина 220 (вместо 260)
        let cx = if nr { r.x + w - 28.0 - 220.0 } else { r.x + 230.0 };
        let fw = if nr { 220.0 } else { 260.0 };
        let mut y = r.y + 70.0;
        // разделы сворачиваются: на узком экране «Природа» свёрнута сразу
        // правая колонка (широкий экран): «Природа» над предпросмотром
        let rx = r.x + 530.0;
        let rw = w - 558.0;
        let section = |g: &Gfx, x: f32, y: &mut f32, sw: f32, title: &str, open: &mut bool| {
            let hr = Rect::new(x - 6.0, *y, sw, 30.0);
            let hov = hr.contains(umouse());
            draw_rectangle(hr.x, hr.y, hr.w, hr.h, if hov { PANEL_HI } else { Color::new(0.07, 0.12, 0.19, 1.0) });
            g.text(&format!("{} {title}", if *open { "▾" } else { "▸" }), x, *y + 21.0, 16, GILT, true);
            if uclick(hr) {
                *open = !*open;
                crate::audio::play(crate::audio::Sfx::Click);
            }
            *y += 36.0;
        };
        let sec_w = if nr { w - 44.0 } else { 486.0 };
        let mut open = self.world_open;
        section(g, lx, &mut y, sec_w, "Мир", &mut open[0]);
        if open[0] {
            g.text("Тип мира", lx, y + 22.0, 15, TEXT, false);
            let names: Vec<&str> = WorldType::ALL.iter().map(|t| t.name()).collect();
            let mut wi = WorldType::ALL.iter().position(|t| *t == self.gen.world).unwrap_or(0);
            if g.choice(Rect::new(cx, y, fw, 34.0), &mut wi, &names) {
                self.gen.world = WorldType::ALL[wi];
            }
            y += 40.0;
            for l in g.wrap(self.gen.world.desc(), 12, if nr { w - 56.0 } else { 470.0 }) {
                g.text(&l, lx, y + 12.0, 12, TEXT_DIM, false);
                y += 16.0;
            }
            y += 6.0;
            g.text("Размер", lx, y + 22.0, 15, TEXT, false);
            let sizes: Vec<&str> = MapSize::ALL.iter().map(|m| m.name()).collect();
            g.choice(Rect::new(cx, y, fw, 34.0), &mut self.map_idx, &sizes);
            y += 40.0;
            g.text(if nr { "Глобус" } else { "Глобус (замкнут по горизонтали)" }, lx, y + 22.0, 15, TEXT, false);
            g.toggle(Rect::new(cx + fw - 52.0, y + 4.0, 52.0, 26.0), &mut self.gen.globe);
            y += 40.0;
            g.text("Зерно", lx, y + 22.0, 15, TEXT, false);
            g.text_field(Rect::new(cx, y, fw - 110.0, 34.0), &mut self.seed, 10, &mut self.focus, 9, digit_char);
            if g.button(Rect::new(cx + fw - 100.0, y, 100.0, 34.0), "Случайно", true) {
                self.seed = random_seed().to_string();
            }
            y += 46.0;
        }
        section(g, lx, &mut y, sec_w, "Правила", &mut open[1]);
        if open[1] {
            g.text("Режим игры", lx, y + 22.0, 15, TEXT, false);
            let mut mi = usize::from(self.realtime);
            if g.choice(Rect::new(cx, y, fw, 34.0), &mut mi, &["Пошаговый", "Реальное время (RTS)"]) {
                self.realtime = mi == 1;
            }
            y += 40.0;
            g.text("Ход длится", lx, y + 22.0, 15, TEXT, false);
            g.choice(Rect::new(cx, y, fw, 34.0), &mut self.pace, &["Месяц", "Квартал", "Полгода", "Год"]);
            y += 40.0;
            g.text("Победа", lx, y + 22.0, 15, TEXT, false);
            g.choice(Rect::new(cx, y, fw, 34.0), &mut self.victory, &["Реализм, до 2000 г.", "Реализм, без даты", "Реализм, до 1950 г.", "Классика (мэрия)"]);
            y += 40.0;
            let vdesc = if self.victory == 3 {
                "Потеря мэрии — поражение; война без объявления."
            } else {
                "Капитуляция, перенос столицы, войну объявляют, мир по военному счёту, коалиции, ядерная зима; к концу эпохи — победа по очкам."
            };
            for l in g.wrap(vdesc, 12, if nr { w - 56.0 } else { 470.0 }).into_iter().take(3) {
                g.text(&l, lx, y + 12.0, 12, TEXT_DIM, false);
                y += 16.0;
            }
            if self.victory != 3 {
                y += 4.0;
                g.text(if nr { "Экон. победа" } else { "Экономическая победа" }, lx, y + 22.0, 15, TEXT, false);
                g.toggle(Rect::new(cx + fw - 52.0, y + 4.0, 52.0, 26.0), &mut self.economic);
                y += 36.0;
            }
            if self.world_back == Page::Multi {
                g.text("Таймер хода (сеть)", lx, y + 22.0, 15, TEXT, false);
                g.choice(Rect::new(cx, y, fw, 34.0), &mut self.timer, &["Без таймера", "1 минута", "2 минуты", "5 минут", "10 минут"]);
                y += 40.0;
                g.text(if nr { "Команды 2 на 2" } else { "Команды: по двое в союзе" }, lx, y + 22.0, 15, TEXT, false);
                g.toggle(Rect::new(cx + fw - 52.0, y + 4.0, 52.0, 26.0), &mut self.teams);
                y += 36.0;
            }
            y += 6.0;
        }
        // «Природа»: на узком экране — дальше в той же колонке, на широком — справа сверху
        let (nx, nfw) = if nr { (lx, fw) } else { (rx, 230.0) };
        let ncx = if nr { cx } else { rx + rw - nfw };
        let mut ny = if nr { y } else { r.y + 70.0 };
        section(g, nx, &mut ny, if nr { sec_w } else { rw + 6.0 }, "Природа", &mut open[2]);
        if open[2] {
            let gen = &mut self.gen;
            for (label, v) in [("Вода", &mut gen.water), ("Рельеф (холмы, горы)", &mut gen.relief), ("Леса", &mut gen.forest), ("Пустыни", &mut gen.desert), ("Нефть", &mut gen.oil)] {
                g.text_fit(label, nx, ny + 22.0, 15, ncx - nx - 8.0, TEXT, false);
                let mut i = *v as usize;
                if g.choice(Rect::new(ncx, ny, nfw, 34.0), &mut i, &MapGen::LEVELS) {
                    *v = i as u8;
                }
                ny += 40.0;
            }
            if g.button(Rect::new(ncx + nfw - 140.0, ny, 140.0, 30.0), "Сбросить", true) {
                self.gen = MapGen::default();
            }
            ny += 38.0;
        }
        self.world_open = open;

        // предпросмотр: на широком экране — справа под «Природой», на узком — под разделами, если хватает места
        let bottom = r.y + h - 96.0;
        let pr = if nr { Rect::new(lx, ny + 6.0, w - 56.0, bottom - (ny + 6.0)) } else { Rect::new(rx, ny + 6.0, rw, bottom - (ny + 6.0)) };
        if pr.h >= 90.0 {
            self.draw_preview(g, pr);
        }

        if g.button(Rect::new(r.x + w - 228.0, r.y + h - 54.0, 200.0, 36.0), "Готово", true) || (is_key_pressed(KeyCode::Escape) && self.focus.is_none()) {
            self.page = self.world_back;
        }
        None
    }

    /// Предпросмотр карты по текущим настройкам в прямоугольнике `pr`.
    fn draw_preview(&mut self, g: &Gfx, pr: Rect) {
        draw_rectangle(pr.x, pr.y, pr.w, pr.h, OCEAN);
        draw_rectangle_lines(pr.x, pr.y, pr.w, pr.h, 1.5, GILT_DIM);
        let seed: u64 = self.seed.parse().unwrap_or(0);
        let key = format!("{:?}|{}|{}", self.gen, self.map_idx, seed);
        if self.preview.as_ref().is_none_or(|p| p.0 != key) {
            let (mw, mh) = MapSize::ALL[self.map_idx].dims();
            let (map, _) = Map::generate_with(mw, mh, seed, 2, &self.gen);
            self.preview = Some((key, map));
        }
        let map = &self.preview.as_ref().unwrap().1;
        let (mn, mx) = map.hexes().map(hex_center).fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), c| (a.min(c), b.max(c)));
        let span = mx - mn + Vec2::splat(crate::view::HEX * 2.0);
        let sc = ((pr.w - 16.0) / span.x).min((pr.h - 16.0) / span.y);
        let off = vec2(pr.x + 8.0, pr.y + 8.0) + (vec2(pr.w - 16.0, pr.h - 16.0) - span * sc) * 0.5;
        for (i, t) in map.tiles.iter().enumerate() {
            let c = off + (hex_center(map.hex_at(i)) - mn + Vec2::splat(crate::view::HEX)) * sc;
            draw_poly(c.x, c.y, 6, crate::view::HEX * sc * 1.06, 30.0, terrain_color(t.terrain));
            if t.oil && sc > 0.18 {
                draw_circle(c.x, c.y, (crate::view::HEX * sc * 0.25).max(1.2), CRUDE);
            }
            if t.river {
                draw_circle(c.x, c.y, (crate::view::HEX * sc * 0.3).max(1.0), Color::from_rgba(70, 130, 200, 255));
            }
        }
        g.text("Предпросмотр (столицы ставятся при старте)", pr.x, pr.y + pr.h + 18.0, 12, TEXT_DIM, false);

    }
}

impl Menu {
    fn load_page(&mut self, g: &Gfx) -> Option<MenuOut> {
        let nr = narrow();
        let (w, h) = if nr { (uw() - 16.0, uh() - 40.0) } else { (900.0_f32.min(uw() - 20.0), 620.0_f32.min(uh() - 40.0)) };
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        panel(r);
        g.text("ЗАГРУЗИТЬ ИГРУ", r.x + 28.0, r.y + 42.0, 22, GILT, true);
        if let Some(dir) = saves::saves_dir().filter(|_| !nr) {
            let t = dir.display().to_string();
            g.text(&t, r.x + w - 28.0 - g.text_w(&t, 12, false), r.y + 40.0, 12, TEXT_DIM, false);
        }
        let list = Rect::new(r.x + 20.0, r.y + 62.0, w - 40.0, h - 136.0);
        // узкий экран: кнопки строки — второй строкой
        let row_h = if nr { 112.0 } else { 74.0 };
        let max_scroll = (self.saves.len() as f32 * row_h - list.h).max(0.0);
        if list.contains(umouse()) {
            let (_, wy) = mouse_wheel();
            self.scroll = (self.scroll - wy.signum() * row_h * if wy != 0.0 { 1.0 } else { 0.0 }).clamp(0.0, max_scroll);
        }
        if self.saves.is_empty() {
            g.text_c("Сохранений пока нет", list.x + list.w / 2.0, list.y + 60.0, 16, TEXT_DIM, false);
        }
        let mut out = None;
        let mut delete: Option<PathBuf> = None;
        for (i, sv) in self.saves.iter().enumerate() {
            let y = list.y + i as f32 * row_h - self.scroll;
            if y < list.y - 1.0 || y + row_h - 6.0 > list.y + list.h + 1.0 {
                continue;
            }
            let rr = Rect::new(list.x, y, list.w, row_h - 8.0);
            draw_rectangle(rr.x, rr.y, rr.w, rr.h, if rr.contains(umouse()) { PANEL_HI } else { Color::new(0.07, 0.12, 0.19, 1.0) });
            draw_rectangle_lines(rr.x, rr.y, rr.w, rr.h, 1.0, alpha(GILT_DIM, 0.6));
            g.text(&sv.label, rr.x + 14.0, rr.y + 24.0, 15, TEXT, true);
            if let Some(err) = &sv.error {
                g.text(&sv.label, rr.x + 14.0, rr.y + 24.0, 15, TEXT_DIM, true);
                let mut e = err.clone();
                while g.text_w(&e, 13, false) > rr.w - 160.0 && e.chars().count() > 8 {
                    e = e.chars().take(e.chars().count() - 4).collect::<String>() + "…";
                }
                g.text(&e, rr.x + 14.0, rr.y + 46.0, 13, BAD, false);
                let confirm = self.confirm_delete.as_ref() == Some(&sv.path);
                if g.button(Rect::new(rr.x + rr.w - 104.0, rr.y + 16.0, 92.0, 34.0), if confirm { "Точно?" } else { "Удалить" }, true) {
                    if confirm {
                        delete = Some(sv.path.clone());
                    } else {
                        self.confirm_delete = Some(sv.path.clone());
                    }
                }
                continue;
            }
            let mut tags = vec![saves::ago(sv.saved_at)];
            if !sv.game_version.is_empty() && sv.game_version != crate::updater::VERSION {
                tags.push(format!("из версии {}", sv.game_version));
            }
            if sv.network {
                tags.push("сетевая".into());
            }
            if sv.finished {
                tags.push("завершена".into());
            }
            g.text(&tags.join(" · "), rr.x + 14.0, rr.y + 46.0, 13, TEXT_DIM, false);
            let mut px = rr.x + 14.0 + g.text_w(&tags.join(" · "), 13, false) + 20.0;
            for (name, ai, col) in sv.players.iter().filter(|_| !nr) {
                draw_rectangle(px, rr.y + 35.0, 12.0, 12.0, rgb(*col));
                let label = if *ai { format!("{name} (ИИ)") } else { name.clone() };
                g.text(&label, px + 17.0, rr.y + 46.0, 13, TEXT, false);
                px += g.text_w(&label, 13, false) + 32.0;
            }
            let (bx, byy) = if nr { (rr.x + 12.0, rr.y + 60.0) } else { (rr.x + rr.w - 330.0, rr.y + 16.0) };
            if g.button(Rect::new(bx, byy, 100.0, 34.0), "Играть", true) {
                out = Some(MenuOut::LoadLocal(sv.path.clone()));
            }
            if g.button(Rect::new(bx + 108.0, byy, 110.0, 34.0), "Как сервер", !sv.finished) {
                out = Some(MenuOut::LoadHost(sv.path.clone()));
            }
            let confirm = self.confirm_delete.as_ref() == Some(&sv.path);
            if g.button(Rect::new(bx + 226.0, byy, 92.0, 34.0), if confirm { "Точно?" } else { "Удалить" }, true) {
                if confirm {
                    delete = Some(sv.path.clone());
                } else {
                    self.confirm_delete = Some(sv.path.clone());
                }
            }
        }
        if let Some(p) = delete {
            if let Err(e) = saves::delete(&p) {
                self.error(format!("Не удалось удалить: {e}"));
            }
            self.confirm_delete = None;
            self.refresh();
        }
        if !nr {
            g.text("«Как сервер» — продолжить сетевую партию: игроки входят под своими прежними именами.", r.x + 28.0, r.y + h - 66.0, 13, TEXT_DIM, false);
        }
        if g.button(Rect::new(r.x + 28.0, r.y + h - 52.0, 160.0, 36.0), "Назад", true) || is_key_pressed(KeyCode::Escape) {
            self.page = Page::Main;
        }
        // на Android папку открыть нечем
        if !cfg!(target_os = "android") && g.button(Rect::new(r.x + w - 228.0, r.y + h - 52.0, 200.0, 36.0), "Открыть папку", true) {
            saves::open_folder();
        }
        out
    }
}

pub enum LobbyOut {
    Leave,
    Started,
}

/// Ожидание игроков перед сетевой партией.
pub struct Lobby {
    pub backend: Backend,
    pub server: Option<ServerHandle>,
    password: bool,
    addrs: Vec<LocalAddr>,
    copied: Option<(String, f64)>,
}

impl Lobby {
    pub fn new(backend: Backend, server: Option<ServerHandle>, password: bool) -> Self {
        let addrs = if server.is_some() { local_addrs() } else { Vec::new() };
        Lobby { backend, server, password, addrs, copied: None }
    }

    pub fn frame(&mut self, g: &Gfx) -> (Option<LobbyOut>, Vec<String>) {
        let errors: Vec<String> = self
            .backend
            .poll()
            .into_iter()
            .filter_map(|f| match f {
                crate::backend::Feedback::Error(e) => Some(e),
                _ => None,
            })
            .collect();
        if self.backend.state().is_some() {
            return (Some(LobbyOut::Started), errors);
        }
        let nr = narrow();
        let (w, h) = if nr { (uw() - 16.0, 700.0) } else { (760.0_f32.min(uw() - 20.0), 580.0) };
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        panel(r);
        g.text("ЛОББИ", r.x + 28.0, r.y + 42.0, 22, GILT, true);
        let sec = if self.password { "Зашифровано · пароль комнаты задан" } else { "Зашифровано · без пароля" };
        // узкий экран: значок шифрования — строкой ниже заголовка
        let (sx, sy) = if nr { (r.x + 50.0, r.y + 64.0) } else { (r.x + w - 28.0 - g.text_w(sec, 13, true), r.y + 39.0) };
        draw_rectangle(sx - 22.0, sy - 11.0, 12.0, 10.0, if self.password { GOOD } else { GILT });
        draw_circle_lines(sx - 16.0, sy - 11.0, 5.0, 2.0, if self.password { GOOD } else { GILT });
        g.text(sec, sx, sy, 13, if self.password { GOOD } else { GILT }, true);
        let net = self.backend.net();
        let lost = net.is_some_and(|n| n.lost);
        let has_lobby = net.is_some_and(|n| n.lobby.is_some());
        let mut y = r.y + if nr { 84.0 } else { 70.0 };

        if let Some(srv) = &self.server {
            for l in g.wrap(&format!("Сервер запущен на порту {}. Сообщите друзьям адрес:", srv.port), 15, w - 56.0) {
                g.text(&l, r.x + 28.0, y + 16.0, 15, TEXT, false);
                y += 20.0;
            }
            y += 10.0;
            if self.addrs.is_empty() {
                g.text("Сетевые адреса не найдены", r.x + 40.0, y + 16.0, 14, BAD, false);
                y += 26.0;
            }
            for a in self.addrs.iter().take(5) {
                let full = format!("{}:{}", a.ip, srv.port);
                let rr = Rect::new(r.x + 28.0, y, w - 56.0, 30.0);
                let hov = rr.contains(umouse());
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, if hov { PANEL_HI } else { Color::new(0.07, 0.12, 0.19, 1.0) });
                g.text(a.label, rr.x + 12.0, rr.y + 21.0, 14, if a.label == "Локальная сеть" { TEXT_DIM } else { GOOD }, true);
                g.text(&full, rr.x + if nr { 130.0 } else { 170.0 }, rr.y + 21.0, 15, TEXT, true);
                let copied = self.copied.as_ref().is_some_and(|(s, t)| *s == full && get_time() - t < 2.0);
                if !nr || copied {
                    g.text(if copied { "скопировано ✓" } else { "копировать" }, rr.x + rr.w - 120.0, rr.y + 21.0, 13, if copied { GOOD } else { TEXT_DIM }, false);
                }
                if uclick(rr) {
                    macroquad::miniquad::window::clipboard_set(&full);
                    self.copied = Some((full, get_time()));
                }
                y += 34.0;
            }
            for l in g.wrap("Друзья вне вашей сети: VPN-адрес (Tailscale/ZeroTier/Radmin) или внешний IP с открытым портом на роутере.", 13, w - 56.0) {
                g.text(&l, r.x + 28.0, y + 14.0, 13, TEXT_DIM, false);
                y += 17.0;
            }
            y += 14.0;
        }

        g.text("Игроки", r.x + 28.0, y + 18.0, 17, GILT, true);
        y += 30.0;
        let lobby = net.and_then(|n| n.lobby.clone()).unwrap_or_default();
        let _ = net;
        let mut i = 0;
        for name in &lobby.players {
            draw_rectangle(r.x + 28.0, y + 6.0, 16.0, 16.0, rgb(PLAYER_COLORS[i % 4]));
            g.text(name, r.x + 54.0, y + 20.0, 16, TEXT, true);
            if i == 0 {
                g.text("хост", r.x + 54.0 + g.text_w(name, 16, true) + 12.0, y + 20.0, 13, GILT, false);
            }
            i += 1;
            y += 28.0;
        }
        if !lobby.info.is_empty() {
            g.text(&format!("Настройки хоста: {}", lobby.info), r.x + 28.0, y + 16.0, 12, TEXT_DIM, false);
            y += 22.0;
        }
        if lobby.seats.is_empty() {
            for _ in lobby.players.len()..lobby.max {
                draw_rectangle_lines(r.x + 28.0, y + 6.0, 16.0, 16.0, 1.0, TEXT_DIM);
                g.text("свободно — ожидание…", r.x + 54.0, y + 20.0, 15, TEXT_DIM, false);
                y += 28.0;
            }
        } else {
            let free: Vec<&String> = lobby.seats.iter().filter(|s| !lobby.players.iter().any(|p| p.to_lowercase() == s.to_lowercase())).collect();
            if !free.is_empty() {
                let names: Vec<&str> = free.iter().map(|s| s.as_str()).collect();
                g.text(&format!("Ждём из сохранения: {}", names.join(", ")), r.x + 28.0, y + 20.0, 14, TEXT_DIM, false);
                y += 22.0;
                g.text("Незанятыми державами будет управлять компьютер, пока игрок не войдёт.", r.x + 28.0, y + 20.0, 13, TEXT_DIM, false);
                y += 28.0;
            }
        }
        for k in 0..lobby.ai {
            draw_rectangle(r.x + 28.0, y + 6.0, 16.0, 16.0, alpha(TEXT_DIM, 0.6));
            g.text(&format!("Компьютер {}", k + 1), r.x + 54.0, y + 20.0, 15, TEXT_DIM, false);
            y += 28.0;
        }
        g.text(self.backend.status(), r.x + 28.0, r.y + h - if nr { 124.0 } else { 76.0 }, 14, if lost { BAD } else { TEXT_DIM }, false);

        let by = r.y + h - 54.0;
        let mut out = None;
        if g.button(Rect::new(r.x + 28.0, by, if nr { 120.0 } else { 160.0 }, 36.0), "Выйти", true) || is_key_pressed(KeyCode::Escape) {
            out = Some(LobbyOut::Leave);
        }
        if lobby.host && !lost && lobby.seats.is_empty() {
            // узкий экран: боты — строкой выше кнопок
            let (bx, by) = if nr { (r.x + 28.0, by - 48.0) } else { (r.x + 300.0, by) };
            g.text(&format!("Боты: {}", lobby.ai), bx, by + 24.0, 15, TEXT, true);
            let free = 4usize.saturating_sub(lobby.players.len());
            if g.button(Rect::new(bx + 90.0, by, 70.0, 36.0), "− бот", lobby.ai > 0) {
                self.backend.set_bots(lobby.ai - 1);
            }
            if g.button(Rect::new(bx + 168.0, by, 70.0, 36.0), "+ бот", lobby.ai < free) {
                self.backend.set_bots(lobby.ai + 1);
            }
        }
        if lobby.host && !lost {
            // в загруженной партии отсутствующими державами временно управляет ИИ
            let ok = !lobby.seats.is_empty() || lobby.players.len() + lobby.ai >= 2;
            let sw = if nr { 180.0 } else { 210.0 };
            if g.button_sized(Rect::new(r.x + w - 28.0 - sw, by, sw, 36.0), "Начать игру", ok, 16) {
                self.backend.start_game();
            }
            if !ok {
                g.text("Нужно хотя бы 2 участника", r.x + w - 238.0, by - 10.0, 13, TEXT_DIM, false);
            }
        } else if !lost && has_lobby {
            g.text("Ожидаем, пока хост начнёт игру…", r.x + w - 300.0, by + 24.0, 14, TEXT_DIM, false);
        }
        (out, errors)
    }
}
