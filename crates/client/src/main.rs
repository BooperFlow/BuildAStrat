//! BuildAStrat — пошаговая стратегия в современном сеттинге.
//!
//! Запуск:
//!   buildastrat                         — игра на одном компьютере (hotseat), 2 игрока
//!   buildastrat --players 3 --seed 7    — 3 игрока, другая карта
//!   buildastrat --connect HOST:7777 --name Имя   — сетевая игра (см. buildastrat-server)
//!   --windowed                          — в окне (F11 — переключить)
//!   --no-update                         — не проверять обновления

mod backend;
mod icons;
mod render;
mod theme;
mod ui;
mod updater;
mod view;

use backend::{Backend, Feedback};
use buildastrat_core::{BuildingKind, Command, EconomyReport, GameConfig, GameEvent, Hex, Infra, Slot, UnitKind};
use macroquad::prelude::*;
use std::collections::HashMap;
use theme::*;
use view::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Build(BuildingKind),
    Infra(Infra),
    Bulldozer,
    Unit(UnitKind),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selection {
    None,
    Unit(u32),
    Building(u32),
    Tile(Hex),
}

pub struct Note {
    text: String,
    color: Color,
    born: f32,
}

struct Drag {
    start: Vec2,
    cam: Vec2,
    moved: bool,
    left: bool,
}

/// Действия, которые UI собирает за кадр и применяет после отрисовки.
pub enum Action {
    Cmd(Command),
    Tab(usize),
    Tool(Option<Tool>),
    Select(Selection),
    LookAt(Vec2),
    Handover,
    Help,
    Restart,
    Quit,
}

#[derive(Default)]
pub struct Frame {
    pub actions: Vec<Action>,
    pub rects: Vec<Rect>,
    pub tooltip: Vec<(String, Color)>,
}

pub struct App {
    backend: Backend,
    font: Font,
    bold: Font,
    view: View,
    tool: Option<Tool>,
    selection: Selection,
    shop_tab: usize,
    hover: Option<(Hex, usize)>,
    hover_since: f32,
    notes: Vec<Note>,
    econ: Option<(u64, u8, EconomyReport)>,
    reach: Option<(u64, u32, HashMap<Hex, i32>)>,
    drag: Option<Drag>,
    click: bool,
    handover: Option<u8>,
    last_turn: Option<(u8, u32)>,
    painted: Option<Hex>,
    show_help: bool,
    fullscreen: bool,
    ui_rects: Vec<Rect>,
    updater: updater::Updater,
    time: f32,
    world_min: Vec2,
    world_max: Vec2,
}

impl App {
    fn new(backend: Backend, updater: updater::Updater) -> Self {
        let mut font = load_ttf_font_from_bytes(include_bytes!("../../../assets/fonts/DejaVuSans.ttf")).expect("font");
        let mut bold = load_ttf_font_from_bytes(include_bytes!("../../../assets/fonts/DejaVuSans-Bold.ttf")).expect("font");
        font.set_filter(FilterMode::Linear);
        bold.set_filter(FilterMode::Linear);
        App {
            backend,
            font,
            bold,
            view: View { pos: Vec2::ZERO, zoom: 1.0 },
            tool: None,
            selection: Selection::None,
            shop_tab: 0,
            hover: None,
            hover_since: 0.0,
            notes: Vec::new(),
            econ: None,
            reach: None,
            drag: None,
            click: false,
            handover: None,
            last_turn: None,
            painted: None,
            show_help: false,
            fullscreen: !std::env::args().any(|a| a == "--windowed"),
            ui_rects: Vec::new(),
            updater,
            time: 0.0,
            world_min: Vec2::ZERO,
            world_max: Vec2::ONE,
        }
    }

    pub fn note(&mut self, text: impl Into<String>, color: Color) {
        self.notes.push(Note { text: text.into(), color, born: self.time });
        if self.notes.len() > 7 {
            self.notes.remove(0);
        }
    }

    fn my_turn(&self) -> bool {
        match (self.backend.state(), self.backend.viewer()) {
            (Some(st), Some(v)) => st.is_turn_of(v) && self.handover.is_none(),
            _ => false,
        }
    }

    fn frame(&mut self) {
        self.time += get_frame_time();
        clear_background(OCEAN);

        for fb in self.backend.poll() {
            match fb {
                Feedback::Error(e) => self.note(e, BAD),
                Feedback::Events(ev) => self.on_events(ev),
            }
        }
        if self.backend.state().is_none() {
            self.draw_waiting();
            return;
        }
        self.on_state_changes();
        self.refresh_caches();

        let mouse = Vec2::from(mouse_position());
        let modal = self.handover.is_some() || self.show_help || self.backend.state().is_some_and(|s| s.winner.is_some());
        let over_ui = modal || self.ui_rects.iter().any(|r| r.contains(mouse));
        self.update_camera(over_ui, modal);
        let cmds = if modal { Vec::new() } else { self.map_input(over_ui) };

        let mut fr = Frame::default();
        {
            let st = self.backend.state().unwrap();
            self.draw_map(st);
            self.draw_ui(st, &mut fr);
        }
        self.ui_rects = std::mem::take(&mut fr.rects);
        for c in cmds {
            self.backend.send(c);
        }
        for a in fr.actions {
            self.do_action(a);
        }
        self.hotkeys(modal);
    }

    fn on_events(&mut self, ev: Vec<GameEvent>) {
        let Some(st) = self.backend.state() else { return };
        let viewer = self.backend.viewer();
        let msgs: Vec<(String, Color)> = ev
            .iter()
            .filter(|e| !matches!(e, GameEvent::TurnStarted { .. }))
            .map(|e| {
                let col = match e {
                    GameEvent::UnitDestroyed { owner, .. } | GameEvent::BuildingDestroyed { owner, .. } if Some(*owner) == viewer => BAD,
                    GameEvent::PlayerDefeated { .. } | GameEvent::Victory { .. } => GILT,
                    _ => TEXT,
                };
                (e.describe(st), col)
            })
            .collect();
        for (m, c) in msgs {
            self.note(m, c);
        }
    }

    /// Смена хода: передача управления в hotseat, центрирование камеры.
    fn on_state_changes(&mut self) {
        let st = self.backend.state().unwrap();
        if self.last_turn.is_none() {
            let (mn, mx) = st.map.hexes().map(hex_center).fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), c| (a.min(c), b.max(c)));
            self.world_min = mn - Vec2::splat(HEX);
            self.world_max = mx + Vec2::splat(HEX);
        }
        let key = (st.current, st.turn);
        if self.last_turn != Some(key) {
            let first = self.last_turn.is_none();
            self.last_turn = Some(key);
            let cur = st.current;
            let viewer = self.backend.viewer().unwrap_or(cur);
            let look = hex_center(st.players[viewer as usize].city_hall);
            if self.backend.is_local() {
                if st.players.len() > 1 && st.winner.is_none() {
                    self.handover = Some(cur);
                }
                self.view.pos = look;
                self.selection = Selection::None;
                self.tool = None;
            } else if cur == viewer {
                if first {
                    self.view.pos = look;
                }
                self.notes.push(Note { text: "Ваш ход!".into(), color: GILT, born: self.time });
            } else if first {
                self.view.pos = look;
            }
        }
        // выделение могло исчезнуть (юнит погиб)
        match self.selection {
            Selection::Unit(id) if !st.units.contains_key(&id) => self.selection = Selection::None,
            Selection::Building(id) if !st.buildings.contains_key(&id) => self.selection = Selection::None,
            _ => {}
        }
    }

    fn refresh_caches(&mut self) {
        let st = self.backend.state().unwrap();
        if let Some(v) = self.backend.viewer() {
            if self.econ.as_ref().map(|e| (e.0, e.1)) != Some((st.version, v)) {
                self.econ = Some((st.version, v, st.economy(v)));
            }
        }
        if let Selection::Unit(id) = self.selection {
            if self.reach.as_ref().map(|r| (r.0, r.1)) != Some((st.version, id)) {
                self.reach = Some((st.version, id, st.reachable(id)));
            }
        } else {
            self.reach = None;
        }
    }

    fn update_camera(&mut self, over_ui: bool, modal: bool) {
        let dt = get_frame_time();
        let mouse = Vec2::from(mouse_position());
        if !modal {
            let mut d = Vec2::ZERO;
            if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) {
                d.y -= 1.0;
            }
            if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
                d.y += 1.0;
            }
            if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) {
                d.x -= 1.0;
            }
            if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) {
                d.x += 1.0;
            }
            self.view.pos += d * 750.0 * dt / self.view.zoom;
        }
        if !over_ui {
            let (_, wy) = mouse_wheel();
            if wy != 0.0 {
                let before = self.view.s2w(mouse);
                self.view.zoom = (self.view.zoom * if wy > 0.0 { 1.12 } else { 1.0 / 1.12 }).clamp(MIN_ZOOM, MAX_ZOOM);
                self.view.pos += before - self.view.s2w(mouse);
            }
            let left = is_mouse_button_pressed(MouseButton::Left) && self.tool.is_none();
            if left || is_mouse_button_pressed(MouseButton::Middle) {
                self.drag = Some(Drag { start: mouse, cam: self.view.pos, moved: false, left });
            }
        }
        if let Some(d) = &mut self.drag {
            let held = if d.left { is_mouse_button_down(MouseButton::Left) } else { is_mouse_button_down(MouseButton::Middle) };
            if held {
                if d.start.distance(mouse) > 6.0 {
                    d.moved = true;
                }
                if d.moved {
                    self.view.pos = d.cam - (mouse - d.start) / self.view.zoom;
                }
            } else {
                self.click = d.left && !d.moved;
                self.drag = None;
            }
        }
        self.view.pos = self.view.pos.clamp(self.world_min, self.world_max);
    }

    fn map_input(&mut self, over_ui: bool) -> Vec<Command> {
        let click = std::mem::take(&mut self.click);
        let st = self.backend.state().unwrap();
        let viewer = self.backend.viewer();
        let my_turn = viewer.is_some_and(|v| st.is_turn_of(v));
        let mouse = Vec2::from(mouse_position());
        let w = self.view.s2w(mouse);
        let hex = Hex::from_pixel(w.x, w.y, HEX);
        let c = hex_center(hex);
        let slot = Hex::slot_at(w.x - c.x, w.y - c.y);
        let hover = (!over_ui && st.map.get(hex).is_some()).then_some((hex, slot));
        if hover != self.hover {
            self.hover_since = self.time;
        }
        self.hover = hover;
        if !is_mouse_button_down(MouseButton::Left) {
            self.painted = None;
        }
        let mut out = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let Some((hex, slot)) = self.hover else { return out };
        let Some(v) = viewer else { return out };

        if let Some(tool) = self.tool {
            if is_mouse_button_pressed(MouseButton::Right) {
                self.tool = None;
                return out;
            }
            if !my_turn {
                return out;
            }
            let s8 = slot as u8;
            match tool {
                Tool::Infra(kind) => {
                    if is_mouse_button_down(MouseButton::Left) && self.painted != Some(hex) {
                        self.painted = Some(hex);
                        match st.check_infra(v, kind, hex) {
                            Ok(()) => out.push(Command::PlaceInfra { kind, hex }),
                            Err(e) if is_mouse_button_pressed(MouseButton::Left) => notes.push(e),
                            Err(_) => {}
                        }
                    }
                }
                Tool::Bulldozer => {
                    if is_mouse_button_down(MouseButton::Left) && self.painted != Some(hex) {
                        self.painted = Some(hex);
                        if st.map.get(hex).is_some_and(|t| t.infra != 0 && t.owner == Some(v)) {
                            out.push(Command::ClearInfra { hex });
                        }
                    }
                }
                Tool::Build(kind) if is_mouse_button_pressed(MouseButton::Left) => match st.check_build(v, kind, hex, slot) {
                    Ok(()) => out.push(Command::PlaceBuilding { kind, hex, slot: s8 }),
                    Err(e) => notes.push(e),
                },
                Tool::Unit(kind) if is_mouse_button_pressed(MouseButton::Left) => match st.check_buy_unit(v, kind, hex, slot) {
                    Ok(()) => out.push(Command::BuyUnit { kind, hex, slot: s8 }),
                    Err(e) => notes.push(e),
                },
                _ => {}
            }
        } else {
            if click {
                self.selection = match st.slot(hex, slot) {
                    Some(Slot::Unit(id)) => Selection::Unit(id),
                    Some(Slot::Building(id)) => Selection::Building(id),
                    _ => Selection::Tile(hex),
                };
            }
            if is_mouse_button_pressed(MouseButton::Right) {
                if let Selection::Unit(uid) = self.selection {
                    if my_turn && st.units.get(&uid).is_some_and(|u| u.owner == v) {
                        let s8 = slot as u8;
                        match st.slot(hex, slot) {
                            Some(Slot::Empty) => match st.check_move(v, uid, hex, slot) {
                                Ok(_) => out.push(Command::MoveUnit { unit: uid, hex, slot: s8 }),
                                Err(e) => notes.push(e),
                            },
                            Some(_) => match st.check_attack(v, uid, hex, slot) {
                                Ok(()) => out.push(Command::Attack { unit: uid, hex, slot: s8 }),
                                Err(e) => notes.push(e),
                            },
                            None => {}
                        }
                    }
                } else {
                    self.selection = Selection::None;
                }
            }
        }
        for n in notes {
            self.note(n, BAD);
        }
        out
    }

    fn hotkeys(&mut self, modal: bool) {
        if is_key_pressed(KeyCode::F11) {
            self.fullscreen = !self.fullscreen;
            set_fullscreen(self.fullscreen);
        }
        if is_key_pressed(KeyCode::F1) {
            self.show_help = !self.show_help;
        }
        if is_key_pressed(KeyCode::Escape) {
            if self.show_help {
                self.show_help = false;
            } else if self.tool.is_some() {
                self.tool = None;
            } else {
                self.selection = Selection::None;
            }
        }
        if modal {
            if self.handover.is_some() && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space)) {
                self.handover = None;
            }
            return;
        }
        if is_key_pressed(KeyCode::Enter) && self.my_turn() {
            self.end_turn();
        }
        if is_key_pressed(KeyCode::H) {
            if let (Some(st), Some(v)) = (self.backend.state(), self.backend.viewer()) {
                self.view.pos = hex_center(st.players[v as usize].city_hall);
            }
        }
    }

    fn end_turn(&mut self) {
        self.tool = None;
        self.selection = Selection::None;
        self.backend.send(Command::EndTurn);
    }

    fn do_action(&mut self, a: Action) {
        match a {
            Action::Cmd(Command::EndTurn) => self.end_turn(),
            Action::Cmd(c) => self.backend.send(c),
            Action::Tab(t) => {
                self.shop_tab = t;
                self.tool = None;
            }
            Action::Tool(t) => {
                self.tool = t;
                if t.is_some() {
                    self.selection = Selection::None;
                }
            }
            Action::Select(s) => self.selection = s,
            Action::LookAt(p) => self.view.pos = p.clamp(self.world_min, self.world_max),
            Action::Handover => self.handover = None,
            Action::Help => self.show_help = !self.show_help,
            Action::Restart => {
                let e = self.updater.restart();
                self.note(e, BAD);
            }
            Action::Quit => std::process::exit(0),
        }
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: format!("BuildAStrat {}", updater::VERSION),
        window_width: 1600,
        window_height: 900,
        window_resizable: true,
        fullscreen: !std::env::args().any(|a| a == "--windowed"),
        sample_count: 4,
        ..Default::default()
    }
}

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

#[macroquad::main(window_conf)]
async fn main() {
    let has = |f: &str| std::env::args().any(|a| a == f);
    let update_enabled = !has("--no-update") && !cfg!(debug_assertions) && std::env::var_os("BUILDASTRAT_NO_UPDATE").is_none();
    let updater = updater::Updater::start(update_enabled);

    let mut error = None;
    let backend = match arg("--connect") {
        Some(addr) => {
            let name = arg("--name").unwrap_or_else(|| std::env::var("USER").unwrap_or_else(|_| "Игрок".into()));
            Backend::connect(&addr, &name).unwrap_or_else(|e| {
                error = Some(e);
                Backend::local(&GameConfig::default())
            })
        }
        None => {
            let n: usize = arg("--players").and_then(|v| v.parse().ok()).unwrap_or(2).clamp(1, 4);
            let names = ["Синие", "Красные", "Зелёные", "Жёлтые"];
            let seed = arg("--seed").and_then(|v| v.parse().ok()).unwrap_or_else(|| {
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(2026)
            });
            Backend::local(&GameConfig { seed, players: names[..n].iter().map(|s| s.to_string()).collect(), ..GameConfig::default() })
        }
    };
    let mut app = App::new(backend, updater);
    if let Some(e) = error {
        app.note(e, BAD);
        app.note("Запущена локальная игра", TEXT_DIM);
    }
    // Отладка: BUILDASTRAT_SCREENSHOT=file.png — сохранить кадр и выйти.
    let shot = std::env::var("BUILDASTRAT_SCREENSHOT").ok();
    let mut frames = 0u32;
    loop {
        app.frame();
        frames += 1;
        if let Some(path) = &shot {
            if frames == 2 && std::env::var_os("BUILDASTRAT_DEMO").is_some() {
                demo_scene(&mut app);
            }
            if frames == 2 {
                app.handover = None;
                app.selection = app.backend.state().and_then(|s| s.units.keys().next().copied()).map(Selection::Unit).unwrap_or(Selection::None);
            }
            if frames == 40 {
                get_screen_data().export_png(path);
                return;
            }
        }
        next_frame().await;
    }
}

/// Отладочная сцена: нефтяная цепочка для проверки отрисовки.
fn demo_scene(app: &mut App) {
    let Some(st) = app.backend.local_state_mut() else { return };
    st.players[0].money = 10_000;
    let ch = st.players[0].city_hall;
    let mid = ch.neighbor(5);
    let oil = mid.neighbor(5);
    let pump = ch.neighbor(2);
    let mut cmds = Vec::new();
    for h in [ch, mid, oil, pump, ch.neighbor(1), ch.neighbor(0)] {
        for k in Infra::ALL {
            cmds.push(Command::PlaceInfra { kind: k, hex: h });
        }
    }
    use BuildingKind::*;
    for (kind, hex, slot) in [(SolarPlant, mid, 0), (SolarPlant, mid, 1), (PowerPlant, mid, 2), (Refinery, mid, 3), (WaterPump, pump, 0), (OilWell, oil, 0), (Housing, ch.neighbor(1), 0), (Housing, ch.neighbor(1), 1), (Office, ch.neighbor(1), 2), (MilitaryBase, ch.neighbor(0), 1), (Housing, ch.neighbor(4), 0)] {
        cmds.push(Command::PlaceBuilding { kind, hex, slot });
    }
    cmds.push(Command::BuyUnit { kind: UnitKind::Tank, hex: ch.neighbor(0), slot: 0 });
    for c in cmds {
        app.backend.send(c);
    }
    app.view.zoom = 1.3;
}
