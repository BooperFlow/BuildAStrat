//! Игровой экран: камера, ввод, выбор, приказы, пауза.

use crate::audio::{play, play_gain, Sfx};
use crate::backend::{Backend, Feedback};
use crate::gfx::*;
use crate::settings::{Bind, Settings};
use crate::theme::*;
use crate::view::*;
use buildastrat_core::{BuildingKind, Command, EconomyReport, GameEvent, Hex, Infra, Slot, UnitKind};
use buildastrat_server::ServerHandle;
use macroquad::prelude::*;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Build(BuildingKind),
    Infra(Infra),
    Bulldozer,
    Unit(UnitKind),
    /// Выбор цели ядерного удара.
    Nuke,
    /// Высадка юнита с транспорта: куда.
    Disembark(u32),
    /// Вылет самолёта: цель.
    AirMission(u32),
    /// Перебазировать самолёт: куда.
    Rebase(u32),
    /// Национальный проект «Канал»: где.
    Canal,
    /// Маршрут юнита на несколько ходов.
    Waypoint(u32),
    /// Точка сбора у базы.
    Rally(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selection {
    None,
    Unit(u32),
    Building(u32),
    Tile(Hex),
}

pub struct Note {
    pub text: String,
    pub color: Color,
    pub born: f32,
}

pub struct Drag {
    pub start: Vec2,
    cam: Vec2,
    pub moved: bool,
    left: bool,
    /// Реальное время: ЛКМ-рамка выделяет юнитов вместо сдвига карты.
    pub boxsel: bool,
}

/// Действия, которые UI собирает за кадр и применяет после отрисовки.
pub enum Action {
    Cmd(Command),
    EndTurn,
    Tab(usize),
    Tool(Option<Tool>),
    Select(Selection),
    LookAt(Vec2),
    Handover,
    Help,
    Pause(bool),
    Save,
    Tech(bool),
    Diplomacy(bool),
    /// Скорость времени (реальный режим, одиночная игра).
    Speed(f32),
    /// Ответ на предупреждение об атаке своих.
    FriendlyFire(bool),
    Request(Request),
    /// Открыть/закрыть окно обмена с игроком.
    Trade(Option<u8>),
    /// Изменить черновик обмена: (получаем?, товар: None — деньги, изменение).
    TradeEdit(bool, Option<buildastrat_core::defs::Material>, i64),
    /// Открыть/закрыть окно мирных переговоров.
    Peace(Option<u8>),
    /// Раскрыть/закрыть выпадающее меню.
    Dropdown(Option<(u8, u8)>),
    /// Окно условий ультиматума.
    UltimatumTo(u8),
    /// Окно «горячей линии».
    MessageTo(Option<u8>),
    /// Выбрать объект и показать его.
    Focus(Selection, Vec2),
    Layer(u8),
    /// Сетевая RTS: пауза по просьбе.
    NetPause(bool),
    /// Открыть окно (0 — закрыть).
    Window(u8),
    HandbookTab(usize),
    HandbookScroll(f32),
    /// Хроника партии: показать ход.
    Chronicle(usize),
    /// Свернуть/развернуть раздел магазина.
    Collapse(&'static str),
    /// Черновик мира: требовать/не требовать город.
    PeaceCity(Hex),
    /// Черновик мира: изменить репарации.
    PeaceMoney(i64),
    /// Спросить подтверждение команды (война, нарушение договора).
    Confirm(Command, String),
    /// Компактная раскладка: шторка магазина и миникарта.
    ToggleShop,
    ToggleMap,
}

/// Всплывающий текст над картой (урон и т.п.).
pub struct Floater {
    pub pos: Vec2,
    pub text: String,
    pub color: Color,
    pub born: f32,
}

/// Запросы к оболочке (меню, настройки, выход).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    Settings,
    ToMenu,
    Quit,
}

#[derive(Default)]
pub struct Frame {
    pub actions: Vec<Action>,
    pub rects: Vec<Rect>,
    pub tooltip: Vec<(String, Color)>,
    /// Раскрытое выпадающее меню: кнопка-якорь и пункты (подпись, доступен, действие).
    pub overlay: Option<(Rect, Vec<(String, bool, Action)>)>,
}

pub struct App {
    pub backend: Backend,
    pub gfx: Gfx,
    pub settings: Settings,
    pub server: Option<ServerHandle>,
    pub request: Option<Request>,
    pub view: View,
    pub tool: Option<Tool>,
    pub selection: Selection,
    pub shop_tab: usize,
    /// Компактная раскладка: открыт ли магазин и миникарта.
    pub shop_open: bool,
    pub mm_open: bool,
    pub hover: Option<(Hex, usize)>,
    pub hover_since: f32,
    pub notes: Vec<Note>,
    pub econ: Option<(u64, u8, EconomyReport)>,
    pub reach: Option<(u64, u32, HashMap<Hex, i32>)>,
    /// Видимость клеток для текущего зрителя (туман войны).
    pub vis: Option<(u64, u8, Vec<bool>)>,
    pub drag: Option<Drag>,
    click: bool,
    pub handover: Option<u8>,
    last_turn: Option<(u8, u32)>,
    painted: Option<Hex>,
    pub show_help: bool,
    pub paused: bool,
    pub confirm_end: Option<f32>,
    /// Атака своих, ожидающая подтверждения.
    pub friendly_confirm: Option<Command>,
    pub floaters: Vec<Floater>,
    pub show_tech: bool,
    pub show_diplo: bool,
    /// Окно обмена с игроком и черновик предложения.
    pub trade_with: Option<u8>,
    /// Только что завершённое исследование и когда (для крупного уведомления).
    pub tech_done: Option<(buildastrat_core::tech::Tech, f32)>,
    pub trade_draft: buildastrat_core::TradeOffer,
    /// Окно мирных переговоров с игроком и черновик условий.
    pub peace_with: Option<u8>,
    pub peace_draft: buildastrat_core::war::PeaceTerms,
    /// Почему спрашиваем подтверждение (объявление войны, нарушение договора).
    pub confirm_reason: Option<String>,
    /// Раскрытое выпадающее меню: (игрок, какое меню).
    pub dropdown: Option<(u8, u8)>,
    /// Слой карты (0 — нет).
    pub layer: u8,
    /// Открытое окно: 1 — обзор, 2 — графики, 3 — справочник, 4 — сводка хода.
    pub window: u8,
    pub handbook_tab: usize,
    pub handbook_scroll: f32,
    /// События с прошлой сводки хода.
    pub summary: Vec<(String, Color)>,
    /// Метки на карте: клетка, текст, цвет, когда появилась.
    pub markers: Vec<(Hex, String, Color, f32)>,
    /// Хроника: ход, который показываем.
    pub chron: usize,
    /// Окно условий — для ультиматума, а не для мира.
    pub ultimatum_mode: bool,
    /// «Горячая линия»: кому пишем и текст.
    pub msg_to: Option<u8>,
    pub msg_text: String,
    pub msg_focus: Option<u32>,
    /// Свёрнутые разделы магазина.
    pub collapsed: std::collections::HashSet<&'static str>,
    /// Вспышки ядерных взрывов: (центр, время).
    pub blasts: Vec<(Vec2, f32)>,
    autosave_pending: bool,
    ui_rects: Vec<Rect>,
    pub time: f32,
    pub world_min: Vec2,
    pub world_max: Vec2,
    /// Ширина карты-глобуса в мировых единицах (0 — карта не замкнута).
    pub wrap_w: f32,
    /// Реальное время: другие выделенные юниты (кроме основного в `selection`).
    pub group: Vec<u32>,
    /// Кэш статичных слоёв карты (см. mapcache).
    pub map_cache: std::cell::RefCell<crate::mapcache::MapCache>,
    pub mini_cache: std::cell::RefCell<crate::mapcache::MiniCache>,
    /// Линия фронта: версия мира и рёбра (клетка, номер ребра) между воюющими.
    pub front: std::cell::RefCell<(u64, Vec<(Hex, usize)>)>,
    /// Где юниты были в прошлой версии мира (для плавного перемещения).
    prev_units: HashMap<u32, (Hex, u8)>,
    prev_version: u64,
    /// Плавное перемещение (только с анимациями): откуда (мир) и когда началось.
    pub tweens: HashMap<u32, (Vec2, f32)>,
    /// 3D: шейдеры и буферы сцены.
    pub scene: std::cell::RefCell<crate::scene3d::Scene>,
    /// 3D: идёт рисование «на земле» — hex_screen отдаёт мировые координаты.
    pub ground_mode: std::cell::Cell<bool>,
}

impl App {
    pub fn new(backend: Backend, gfx: Gfx, settings: Settings, server: Option<ServerHandle>) -> Self {
        let mut app = App {
            backend,
            gfx,
            settings,
            server,
            request: None,
            view: View { pos: Vec2::ZERO, zoom: crate::gfx::platform_density(), flat: false },
            tool: None,
            selection: Selection::None,
            shop_tab: 0,
            shop_open: false,
            mm_open: false,
            hover: None,
            hover_since: 0.0,
            notes: Vec::new(),
            econ: None,
            reach: None,
            vis: None,
            drag: None,
            click: false,
            handover: None,
            last_turn: None,
            painted: None,
            show_help: false,
            paused: false,
            confirm_end: None,
            friendly_confirm: None,
            floaters: Vec::new(),
            show_tech: false,
            show_diplo: false,
            trade_with: None,
            tech_done: None,
            trade_draft: Default::default(),
            peace_with: None,
            peace_draft: Default::default(),
            confirm_reason: None,
            dropdown: None,
            layer: 0,
            window: 0,
            handbook_tab: 0,
            handbook_scroll: 0.0,
            summary: Vec::new(),
            markers: Vec::new(),
            chron: 0,
            ultimatum_mode: false,
            msg_to: None,
            msg_text: String::new(),
            msg_focus: None,
            collapsed: Default::default(),
            blasts: Vec::new(),
            autosave_pending: false,
            ui_rects: Vec::new(),
            time: 0.0,
            world_min: Vec2::ZERO,
            world_max: Vec2::ONE,
            wrap_w: 0.0,
            group: Vec::new(),
            map_cache: Default::default(),
            mini_cache: Default::default(),
            front: Default::default(),
            prev_units: HashMap::new(),
            prev_version: u64::MAX,
            tweens: HashMap::new(),
            scene: Default::default(),
            ground_mode: Default::default(),
        };
        if app.server.is_some() {
            app.note("Вы — хост. Не закрывайте игру, пока идёт партия.", TEXT_DIM);
        }
        app
    }

    pub fn note(&mut self, text: impl Into<String>, color: Color) {
        self.notes.push(Note { text: text.into(), color, born: self.time });
        if self.notes.len() > 7 {
            self.notes.remove(0);
        }
    }

    pub fn my_turn(&self) -> bool {
        match (self.backend.state(), self.backend.viewer()) {
            (Some(st), Some(v)) => st.is_turn_of(v) && self.handover.is_none(),
            _ => false,
        }
    }

    /// `blocked` — поверх открыто окно оболочки (настройки).
    pub fn frame(&mut self, blocked: bool) {
        self.time += get_frame_time();
        self.view.flat = !self.settings.graphics_3d;
        crate::view::set_three_d(!self.view.flat);
        self.view.zoom = self.view.zoom.min(max_zoom());
        let now = self.time;
        self.floaters.retain(|f| now - f.born < 1.6);
        self.blasts.retain(|b| now - b.1 < 2.5);
        self.markers.retain(|m| now - m.3 < 40.0);
        clear_background(OCEAN);

        for fb in self.backend.poll() {
            match fb {
                Feedback::Error(e) => {
                    play(Sfx::Error);
                    self.note(e, BAD)
                }
                Feedback::Info(m) => {
                    play(Sfx::Notify);
                    self.note(m, GOOD)
                }
                Feedback::Events(ev) => self.on_events(ev),
            }
        }
        if self.backend.state().is_none() {
            return;
        }
        if self.settings.colorblind {
            // палитра Окабэ — Ито: различима при всех видах дальтонизма
            self.backend.recolor(&[[0, 114, 178], [230, 159, 0], [0, 158, 115], [240, 228, 66], [86, 180, 233], [213, 94, 0], [204, 121, 167], [150, 150, 150]]);
        }
        self.on_state_changes();
        self.plane_selected();
        self.update_mood();
        self.refresh_caches();
        if self.confirm_end.is_some_and(|t| self.time - t > 4.0) {
            self.confirm_end = None;
        }

        let mouse = umouse();
        let reconnecting = self.backend.net().is_some_and(|n| n.reconnecting);
        let modal = blocked || reconnecting || self.friendly_confirm.is_some() || self.show_tech || self.show_diplo || self.paused || self.handover.is_some() || self.show_help || self.backend.state().is_some_and(|s| s.is_over());
        let over_ui = modal || self.ui_rects.iter().any(|r| r.contains(mouse));
        self.update_camera(over_ui, modal);
        let cmds = if modal { Vec::new() } else { self.map_input(over_ui) };

        let mut fr = Frame::default();
        {
            let st = self.backend.state().unwrap();
            let t0 = get_time();
            self.draw_map(st);
            let t1 = get_time();
            begin_ui();
            self.draw_ui(st, &mut fr, blocked);
            end_ui();
            if std::env::var_os("BUILDASTRAT_PROFILE").is_some() {
                eprintln!("карта {:.2} мс, интерфейс {:.2} мс", (t1 - t0) * 1000.0, (get_time() - t1) * 1000.0);
            }
            unfit_ui();
        }
        self.ui_rects = std::mem::take(&mut fr.rects);
        for c in cmds {
            match c {
                Command::PlaceInfra { .. } | Command::ClearInfra { .. } => play(Sfx::Infra),
                Command::MoveUnit { .. } => play(Sfx::Move),
                _ => {}
            }
            self.backend.send(c);
        }
        for a in fr.actions {
            self.do_action(a);
        }
        // набор сообщения «горячей линии»
        if self.msg_to.is_some() {
            while let Some(c) = get_char_pressed() {
                if !c.is_control() && self.msg_text.chars().count() < 200 {
                    self.msg_text.push(c);
                }
            }
            if is_key_pressed(KeyCode::Backspace) {
                self.msg_text.pop();
            }
            if is_key_pressed(KeyCode::Enter) && !self.msg_text.trim().is_empty() {
                if let Some(to) = self.msg_to.take() {
                    let text = std::mem::take(&mut self.msg_text);
                    self.backend.send(Command::Message { to, text });
                }
            }
            return;
        }
        if !blocked {
            self.hotkeys(modal);
        }
    }

    fn on_events(&mut self, ev: Vec<GameEvent>) {
        let Some(st) = self.backend.state() else { return };
        let viewer = self.backend.viewer();
        for e in &ev {
            if let GameEvent::NukeLaunched { target, .. } = e {
                self.blasts.push((hex_center(*target), self.time));
                play_gain(Sfx::Explosion, self.sound_gain(*target).max(0.3));
            }
            if let GameEvent::Attack { hex, from, damage, retaliation, friendly, .. } = e {
                let seen = |h: &Hex| !st.fog || viewer.is_some_and(|v| st.map.index(*h).is_some_and(|i| st.visible_set(v)[i]));
                let col = if *friendly { Color::new(1.0, 0.6, 0.15, 1.0) } else { Color::new(1.0, 0.3, 0.25, 1.0) };
                if seen(hex) {
                    self.floaters.push(Floater { pos: hex_center(*hex), text: format!("−{damage}"), color: col, born: self.time });
                }
                if *retaliation > 0 && seen(from) {
                    self.floaters.push(Floater { pos: hex_center(*from) + vec2(0.0, 10.0), text: format!("−{retaliation}"), color: col, born: self.time });
                }
            }
            // звуки боя — только то, что игрок видит (или что касается его самого),
            // громкость по расстоянию до центра экрана: бои в тумане не слышны
            let vis_now = viewer.map(|v| st.visible_set(v));
            let seen = |h: &Hex| !st.fog || vis_now.as_ref().is_some_and(|vs| st.map.index(*h).is_some_and(|i| vs[i]));
            let gain = |h: &Hex| self.sound_gain(*h);
            let mine = |p: &u8| Some(*p) == viewer;
            let year = st.year();
            match e {
                GameEvent::Attack { attacker, unit, hex, from, .. } if seen(hex) || seen(from) || mine(attacker) => {
                    let at = if seen(from) { from } else { hex };
                    play_gain(attack_sound(*unit, year), gain(at).max(if mine(attacker) { 0.35 } else { 0.0 }));
                    if unit.def().air {
                        play_gain(if year >= 1950 { Sfx::Jet } else { Sfx::Plane }, gain(hex) * 0.7);
                    }
                }
                GameEvent::UnitDestroyed { owner, hex, .. } | GameEvent::BuildingDestroyed { owner, hex, .. } | GameEvent::MineHit { owner, hex, .. } | GameEvent::PlaneShotDown { owner, hex, .. }
                    if seen(hex) || mine(owner) =>
                {
                    play_gain(Sfx::Explosion, gain(hex).max(if mine(owner) { 0.35 } else { 0.0 }));
                }
                GameEvent::CoastalFire { hex, .. } if seen(hex) => play_gain(Sfx::NavalGun, gain(hex)),
                GameEvent::InfraDestroyed { owner, hex, .. } if seen(hex) || mine(owner) => play_gain(Sfx::Shot, gain(hex)),
                GameEvent::ReconFlight { player, hex } if mine(player) || seen(hex) => play_gain(if year >= 1950 { Sfx::Jet } else { Sfx::Plane }, gain(hex) * 0.6),
                _ => {}
            }
            let sfx = match e {
                GameEvent::Built { player, .. } | GameEvent::UnitBought { player, .. } if Some(*player) == viewer => Some(Sfx::Build),
                GameEvent::PlayerDefeated { .. } => Some(Sfx::Radio),
                GameEvent::Victory { .. } => Some(Sfx::Victory),
                GameEvent::PlayerLeft { .. } | GameEvent::PlayerReturned { .. } => Some(Sfx::Notify),
                GameEvent::TechLearned { player, .. } | GameEvent::CityFounded { player, .. } if Some(*player) == viewer => Some(Sfx::Victory),
                GameEvent::AllianceProposed { to, .. } if Some(*to) == viewer => Some(Sfx::Notify),
                GameEvent::AllianceFormed { .. } | GameEvent::AllianceBroken { .. } => Some(Sfx::Notify),
                GameEvent::OrderCancelled { player, .. } if Some(*player) == viewer => Some(Sfx::Error),
                GameEvent::Famine { player, .. } if Some(*player) == viewer => Some(Sfx::Alarm),
                GameEvent::TradeOffered { to, .. } if Some(*to) == viewer => Some(Sfx::Notify),
                GameEvent::TradeDone { .. } => Some(Sfx::Build),
                // большие новости — позывными радио
                GameEvent::WarDeclared { .. } | GameEvent::AllyJoinsWar { .. } | GameEvent::TreatyBroken { .. } | GameEvent::Capitulated { .. } | GameEvent::PeaceSigned { .. } => Some(Sfx::Radio),
                GameEvent::NukeLaunched { .. } | GameEvent::NukeRetaliation { .. } | GameEvent::NuclearWinterWarning { .. } => Some(Sfx::Siren),
                GameEvent::NukeIntercepted { .. } => Some(Sfx::Flak),
                GameEvent::PactSigned { .. } | GameEvent::CapitalRestored { .. } => Some(Sfx::Victory),
                GameEvent::PeaceProposed { to, .. } | GameEvent::PactProposed { to, .. } if Some(*to) == viewer => Some(Sfx::Notify),
                GameEvent::CapitalMoved { player, .. } | GameEvent::GovernmentInExile { player } if Some(*player) == viewer => Some(Sfx::Alarm),
                GameEvent::GameOver { .. } => Some(Sfx::Victory),
                GameEvent::AidArrived { to, .. } if Some(*to) == viewer => Some(Sfx::Build),
                GameEvent::HotLine { to, .. } if Some(*to) == viewer => Some(Sfx::Notify),
                GameEvent::ProjectDone { player, .. } if Some(*player) == viewer => Some(Sfx::Victory),
                GameEvent::UltimatumIssued { to, .. } if Some(*to) == viewer => Some(Sfx::Alarm),
                _ => None,
            };
            if let Some(x) = sfx {
                play(x);
            }
            if let GameEvent::Marker { from, hex, text } = e {
                let col = rgb(st.players[*from as usize].color);
                self.markers.push((*hex, text.clone(), col, self.time));
            }
            if let GameEvent::TechLearned { player, tech } = e {
                if Some(*player) == viewer {
                    self.tech_done = Some((*tech, self.time));
                }
            }
        }
        let msgs: Vec<(String, Color)> = ev
            .iter()
            .filter(|e| match e {
                GameEvent::TurnStarted { .. } => false,
                // чужую стройку и итоги чужих ходов не показываем
                GameEvent::Built { player, .. } | GameEvent::UnitBought { player, .. } | GameEvent::TurnEnded { player, .. } | GameEvent::NukeBuilt { player } => Some(*player) == viewer,
                GameEvent::TechLearned { player, .. } => Some(*player) == viewer,
                GameEvent::PlayerReady { player } => Some(*player) != viewer && !st.players[*player as usize].ai,
                GameEvent::OrderCancelled { player, .. } => Some(*player) == viewer,
                GameEvent::Famine { player, .. } => Some(*player) == viewer,
                GameEvent::TradeOffered { from, to } | GameEvent::TradeDone { from, to } | GameEvent::TradeDeclined { from, to } => Some(*from) == viewer || Some(*to) == viewer,
                // переговоры видят только их участники; войну, мир и договоры — все
                GameEvent::PeaceProposed { from, to }
                | GameEvent::PeaceDeclined { from, to }
                | GameEvent::PactProposed { from, to }
                | GameEvent::PactDeclined { from, to }
                | GameEvent::AidArrived { from, to } => Some(*from) == viewer || Some(*to) == viewer,
                GameEvent::DepositExhausted { player, .. } | GameEvent::StoreOverflow { player, .. } | GameEvent::Surveyed { player, .. } | GameEvent::ReconFlight { player, .. } => Some(*player) == viewer,
                GameEvent::HotLine { from, to, .. } | GameEvent::UltimatumIssued { from, to } => Some(*from) == viewer || Some(*to) == viewer,
                GameEvent::SpyCaught { spy, by } | GameEvent::TechStolen { by: spy, from: by, .. } => Some(*spy) == viewer || Some(*by) == viewer,
                GameEvent::MineHit { owner, hex, .. } | GameEvent::PlaneShotDown { owner, hex, .. } => Some(*owner) == viewer || !st.fog || viewer.is_some_and(|v| st.map.index(*hex).is_some_and(|i| st.visible_set(v)[i])),
                GameEvent::ConvoyCaptured { by, owner, .. } => Some(*by) == viewer || Some(*owner) == viewer,
                // о чужом перехвате ПРО знают все (взрыв в небе виден)
                // в тумане не рассказываем о чужих стычках вдали
                GameEvent::Attack { attacker, hex, .. } => Some(*attacker) == viewer || !st.fog || viewer.is_some_and(|v| st.map.index(*hex).is_some_and(|i| st.visible_set(v)[i])),
                _ => true,
            })
            .map(|e| {
                let col = match e {
                    GameEvent::UnitDestroyed { owner, .. } | GameEvent::BuildingDestroyed { owner, .. } if Some(*owner) == viewer => BAD,
                    GameEvent::Attack { attacker, .. } if Some(*attacker) != viewer => BAD,
                    GameEvent::PlayerDefeated { .. } | GameEvent::Victory { .. } | GameEvent::PlayerLeft { .. } | GameEvent::NukeLaunched { .. } => GILT,
                    GameEvent::TechLearned { .. } => SCIENCE,
                    GameEvent::OrderCancelled { .. } | GameEvent::Famine { .. } => BAD,
                    GameEvent::TradeOffered { .. } | GameEvent::TradeDone { .. } => ALLY,
                    GameEvent::AllianceFormed { .. } => ALLY,
                    GameEvent::AllianceProposed { to, .. } if Some(*to) == viewer => ALLY,
                    GameEvent::WarDeclared { .. } | GameEvent::AllyJoinsWar { .. } | GameEvent::TreatyBroken { .. } | GameEvent::NukeRetaliation { .. } | GameEvent::NuclearWinterWarning { .. } => BAD,
                    GameEvent::Capitulated { .. } | GameEvent::GameOver { .. } | GameEvent::CapitalMoved { .. } | GameEvent::GovernmentInExile { .. } => GILT,
                    GameEvent::PeaceSigned { .. } | GameEvent::PactSigned { .. } | GameEvent::PeaceProposed { .. } | GameEvent::PactProposed { .. } | GameEvent::AidArrived { .. } => ALLY,
                    GameEvent::NukeIntercepted { .. } | GameEvent::CapitalRestored { .. } => GOOD,
                    GameEvent::DepositExhausted { .. } | GameEvent::StoreOverflow { .. } => FUEL,
                    GameEvent::HotLine { .. } | GameEvent::TechGiven { .. } | GameEvent::Guaranteed { .. } => ALLY,
                    GameEvent::Sanctions { .. } | GameEvent::Coup { .. } | GameEvent::UltimatumIssued { .. } | GameEvent::GuaranteeHonored { .. } | GameEvent::UltimatumRejected { .. } => BAD,
                    GameEvent::ProjectDone { .. } | GameEvent::WorldBodyFounded { .. } | GameEvent::TechStolen { .. } => GILT,
                    GameEvent::PlaneShotDown { owner, .. } | GameEvent::MineHit { owner, .. } | GameEvent::UnitRetreated { owner, .. } if Some(*owner) == viewer => BAD,
                    GameEvent::ConvoyCaptured { by, .. } if Some(*by) == viewer => GOOD,
                    GameEvent::ConvoyCaptured { .. } => BAD,
                    _ => TEXT,
                };
                (e.describe(st), col)
            })
            .collect();
        let my_turn_starts = !st.is_realtime() && ev.iter().any(|e| matches!(e, GameEvent::TurnStarted { .. })) && viewer.is_some_and(|v| st.can_act(v));
        for (m, c) in msgs {
            // в сводку — только заметное (не итоги своего хода)
            if c != TEXT || m.contains('⚔') {
                self.summary.push((m.clone(), c));
            }
            self.note(m, c);
        }
        if self.summary.len() > 60 {
            let cut = self.summary.len() - 60;
            self.summary.drain(..cut);
        }
        if my_turn_starts && self.summary.len() >= 3 && self.window == 0 && self.settings.turn_summary {
            self.window = 4;
        }
    }

    /// Смена хода: передача управления в hotseat, центрирование камеры.
    fn on_state_changes(&mut self) {
        let st = self.backend.state().unwrap();
        if self.last_turn.is_none() {
            let (mn, mx) = st.map.hexes().map(hex_center).fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), c| (a.min(c), b.max(c)));
            self.world_min = mn - Vec2::splat(HEX);
            self.world_max = mx + Vec2::splat(HEX);
            self.wrap_w = if st.map.wrap { st.map.width as f32 * HEX * 3f32.sqrt() } else { 0.0 };
        }
        let key = (st.current, st.turn);
        if self.last_turn != Some(key) {
            let first = self.last_turn.is_none();
            let new_round = self.last_turn.is_some_and(|(_, t)| t != st.turn);
            self.last_turn = Some(key);
            let cur = st.current;
            let viewer = self.backend.viewer().unwrap_or(cur);
            let look = hex_center(st.players[viewer as usize].city_hall);
            let my_human_turn = !st.players[cur as usize].ai && (self.backend.is_local() || cur == viewer) && !st.is_over();
            // автосохранение — в начале каждого общего хода
            let every = self.settings.autosave_every.max(1);
            let autosave = new_round && self.settings.autosave && st.turn % every == 0 && (self.backend.is_local() || self.server.is_some());
            if (my_human_turn && !first && self.backend.is_local()) || (new_round && !self.backend.is_local()) {
                play(Sfx::YourTurn);
            }
            if self.backend.is_local() {
                if st.human_count() > 1 && !st.is_over() && !st.players[cur as usize].ai && !st.is_realtime() {
                    self.handover = Some(cur);
                }
                if first || st.human_count() > 1 {
                    self.view.pos = look;
                }
                self.tool = None;
                if st.human_count() > 1 {
                    self.selection = Selection::None;
                }
            } else {
                if first {
                    self.view.pos = look;
                }
                if new_round {
                    self.notes.push(Note { text: format!("Ход {} — все игроки ходят одновременно", st.turn), color: GILT, born: self.time });
                }
            }
            self.autosave_pending = autosave;
        }
        if autosave_due(self) {
            self.autosave();
        }
        let st = self.backend.state().unwrap();
        match self.selection {
            Selection::Unit(id) if !st.units.contains_key(&id) => self.selection = Selection::None,
            Selection::Building(id) if !st.buildings.contains_key(&id) => self.selection = Selection::None,
            _ => {}
        }
    }

    fn refresh_caches(&mut self) {
        // плавное перемещение юнитов (только с анимациями, в пошаговом режиме)
        if let Some(st) = self.backend.state() {
            if st.version != self.prev_version {
                if self.settings.animations && !st.is_realtime() && self.prev_version != u64::MAX {
                    for u in st.units.values() {
                        if let Some(&(h, k)) = self.prev_units.get(&u.id) {
                            if (h, k) != (u.hex, u.slot) && h.distance(u.hex) <= 6 {
                                let from = crate::view::hex_center(h) + crate::view::slot_centroid(k as usize) * crate::view::HEX;
                                self.tweens.insert(u.id, (from, self.time));
                            }
                        }
                    }
                }
                self.prev_units = st.units.values().map(|u| (u.id, (u.hex, u.slot))).collect();
                self.prev_version = st.version;
            }
            let now = self.time;
            self.tweens.retain(|_, (_, t)| now - *t < 0.4);
        }
        let st = self.backend.state().unwrap();
        if let Some(v) = self.backend.viewer() {
            if self.econ.as_ref().map(|e| (e.0, e.1)) != Some((st.version, v)) {
                self.econ = Some((st.version, v, st.economy(v)));
            }
        }
        if let Some(v) = self.backend.viewer() {
            if self.vis.as_ref().map(|e| (e.0, e.1)) != Some((st.version, v)) {
                self.vis = Some((st.version, v, st.visible_set(v)));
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
        let k = &self.settings.keys;
        if !modal {
            let mut d = Vec2::ZERO;
            if k.down(Bind::Up) || is_key_down(KeyCode::Up) {
                d.y -= 1.0;
            }
            if k.down(Bind::Down) || is_key_down(KeyCode::Down) {
                d.y += 1.0;
            }
            if k.down(Bind::Left) || is_key_down(KeyCode::Left) {
                d.x -= 1.0;
            }
            if k.down(Bind::Right) || is_key_down(KeyCode::Right) {
                d.x += 1.0;
            }
            if self.settings.edge_scroll && self.drag.is_none() {
                let m = 4.0;
                if mouse.x <= m {
                    d.x -= 1.0;
                }
                if mouse.x >= screen_width() - m {
                    d.x += 1.0;
                }
                if mouse.y <= m {
                    d.y -= 1.0;
                }
                if mouse.y >= screen_height() - m {
                    d.y += 1.0;
                }
            }
            self.view.pos += d * 750.0 * self.settings.scroll_speed * dt / self.view.zoom;
        }
        // два пальца: сдвиг и масштаб щипком (относительно центра между пальцами)
        if let Some((c, dc, f)) = crate::touch::pinch() {
            self.drag = None;
            let before = self.view.s2w(c);
            self.view.zoom = (self.view.zoom * f).clamp(min_zoom(), max_zoom());
            self.view.pos += before - self.view.s2w(c);
            self.view.pos -= dc / self.view.zoom;
        }
        if crate::touch::multi() {
            self.drag = None;
        }
        if !over_ui && !crate::touch::multi() {
            let (_, wy) = mouse_wheel();
            if wy != 0.0 {
                let before = self.view.s2w(mouse);
                let f = 1.0 + 0.12 * self.settings.zoom_speed;
                self.view.zoom = (self.view.zoom * if wy > 0.0 { f } else { 1.0 / f }).clamp(min_zoom(), max_zoom());
                self.view.pos += before - self.view.s2w(mouse);
            }
            let left = is_mouse_button_pressed(MouseButton::Left) && self.tool.is_none();
            let rt = self.backend.state().is_some_and(|s| s.is_realtime());
            if left || is_mouse_button_pressed(MouseButton::Middle) {
                self.drag = Some(Drag { start: mouse, cam: self.view.pos, moved: false, left, boxsel: left && rt });
            }
        }
        if let Some(d) = &mut self.drag {
            let held = if d.left { is_mouse_button_down(MouseButton::Left) } else { is_mouse_button_down(MouseButton::Middle) };
            if held {
                if d.start.distance(mouse) > 6.0 {
                    d.moved = true;
                }
                if d.moved && !d.boxsel {
                    if self.view.flat {
                        self.view.pos = d.cam - (mouse - d.start) / self.view.zoom;
                    } else {
                        // перспектива: точка земли под курсором остаётся под курсором
                        self.view.pos = d.cam;
                        let (a, b) = (self.view.s2w(d.start), self.view.s2w(mouse));
                        self.view.pos = d.cam + (a - b);
                    }
                }
            } else {
                self.click = d.left && !d.moved && !crate::touch::consumed();
                if d.boxsel && d.moved {
                    let (a, b) = (d.start.min(mouse), d.start.max(mouse));
                    self.select_box(Rect::new(a.x, a.y, b.x - a.x, b.y - a.y));
                }
                self.drag = None;
            }
        }
        self.clamp_view();
    }

    /// Камера: на глобусе по горизонтали без границ (с перескоком), по вертикали — в пределах карты.
    pub fn clamp_view(&mut self) {
        if self.wrap_w > 0.0 {
            let x = self.view.pos.x - self.world_min.x;
            self.view.pos.x = self.world_min.x + x.rem_euclid(self.wrap_w);
            self.view.pos.y = self.view.pos.y.clamp(self.world_min.y, self.world_max.y);
        } else {
            self.view.pos = self.view.pos.clamp(self.world_min, self.world_max);
        }
    }

    fn map_input(&mut self, over_ui: bool) -> Vec<Command> {
        let click = std::mem::take(&mut self.click);
        let st = self.backend.state().unwrap();
        let viewer = self.backend.viewer();
        let my_turn = viewer.is_some_and(|v| st.is_turn_of(v));
        let w = self.view.s2w(Vec2::from(mouse_position()));
        let raw = Hex::from_pixel(w.x, w.y, HEX);
        let c = hex_center(raw);
        let slot = Hex::slot_at(w.x - c.x, w.y - c.y);
        let hex = st.map.canon(raw);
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
        let s8 = slot as u8;

        if st.is_realtime() && self.tool.is_none() {
            let wp = w / HEX;
            // ближайший юнит под курсором (с учётом глобуса)
            let ww = st.map.width as f32 * 3f32.sqrt();
            let near = st
                .units
                .values()
                .filter(|u| u.aboard.is_none() && (u.owner == v || st.map.index(u.hex).is_some_and(|i| self.fog_state(st, i) == 2)))
                .filter_map(|u| {
                    let (x, y) = u.pos?;
                    let mut dx = x - wp.x;
                    if st.map.wrap {
                        dx -= (dx / ww).round() * ww;
                    }
                    let d = (dx * dx + (y - wp.y).powi(2)).sqrt();
                    (d < 0.32).then_some((d, u.id))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|x| x.1);
            if click {
                self.group.clear();
                self.selection = match (near, st.slot(hex, slot)) {
                    (Some(id), _) => Selection::Unit(id),
                    (None, Some(Slot::Building(id))) => Selection::Building(id),
                    _ => Selection::Tile(hex),
                };
            }
            if crate::touch::rmb_pressed() {
                let mut ids: Vec<u32> = self.group.clone();
                if let Selection::Unit(id) = self.selection {
                    ids.insert(0, id);
                }
                ids.retain(|id| st.units.get(id).is_some_and(|u| u.owner == v));
                if ids.is_empty() {
                    self.selection = Selection::None;
                } else if let Some(t) = near.filter(|t| !ids.contains(t)) {
                    let owner = st.units[&t].owner;
                    let friendly = owner == v || st.is_ally(owner, v);
                    let hostile_err = st.check_hostile_act(v, owner, false).err();
                    for id in &ids {
                        let cmd = Command::AttackUnit { unit: *id, target: t, force: friendly || hostile_err.is_some() };
                        if let Some(e) = &hostile_err {
                            // одна атака открывает войну; остальные отряды — после неё
                            self.friendly_confirm = Some(cmd);
                            self.confirm_reason = Some(e.clone());
                            break;
                        }
                        if friendly && self.settings.confirm_friendly_fire {
                            self.friendly_confirm = Some(cmd);
                            break;
                        }
                        out.push(cmd);
                    }
                } else if let Some(Slot::Building(b)) = st.slot(hex, slot).filter(|s| match s {
                    Slot::Building(b) => st.buildings.get(b).is_some_and(|b| b.owner != v && !st.is_ally(b.owner, v)),
                    _ => false,
                }) {
                    let owner = st.buildings[&b].owner;
                    let hostile_err = st.check_hostile_act(v, owner, false).err();
                    for id in &ids {
                        let cmd = Command::Attack { unit: *id, hex, slot: s8, force: hostile_err.is_some() };
                        if let Some(e) = &hostile_err {
                            self.friendly_confirm = Some(cmd);
                            self.confirm_reason = Some(e.clone());
                            break;
                        }
                        out.push(cmd);
                    }
                } else {
                    // марш группой: небольшой разнос, чтобы не слипаться
                    for (n, id) in ids.iter().enumerate() {
                        let a = n as f32 * 2.4;
                        let r = if n == 0 { 0.0 } else { 0.18 + 0.06 * (n / 6) as f32 };
                        out.push(Command::MoveTo { unit: *id, x: wp.x + a.cos() * r, y: wp.y + a.sin() * r });
                    }
                }
            }
            for n in notes {
                self.note(n, BAD);
            }
            return out;
        }
        if let Some(tool) = self.tool {
            if crate::touch::rmb_pressed() {
                self.tool = None;
                return out;
            }
            if !my_turn {
                return out;
            }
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
                Tool::Disembark(unit) if is_mouse_button_pressed(MouseButton::Left) => match st.check_disembark(v, unit, hex, slot) {
                    Ok(()) => {
                        out.push(Command::Disembark { unit, hex, slot: s8 });
                        self.tool = None;
                    }
                    Err(e) => notes.push(e),
                },
                Tool::Bulldozer => {
                    if is_mouse_button_down(MouseButton::Left) && self.painted != Some(hex) {
                        self.painted = Some(hex);
                        if st.map.get(hex).is_some_and(|t| t.infra != 0 && t.infra_by() == Some(v)) {
                            out.push(Command::ClearInfra { hex });
                        }
                    }
                }
                Tool::Build(kind) if is_mouse_button_pressed(MouseButton::Left) => match st.check_build(v, kind, hex, slot) {
                    Ok(()) => out.push(Command::PlaceBuilding { kind, hex, slot: s8 }),
                    Err(e) => notes.push(e),
                },
                Tool::Nuke if is_mouse_button_pressed(MouseButton::Left) => match st.check_launch(v, hex, false) {
                    Ok(_) => {
                        // удар — всегда через подтверждение
                        self.friendly_confirm = Some(Command::LaunchNuke { target: hex, force: false });
                    }
                    Err(e) if buildastrat_core::war::needs_confirm(&e) => match st.check_launch(v, hex, true) {
                        Ok(_) => self.friendly_confirm = Some(Command::LaunchNuke { target: hex, force: true }),
                        Err(e) => notes.push(e),
                    },
                    Err(e) => notes.push(e),
                },
                Tool::AirMission(unit) if is_mouse_button_pressed(MouseButton::Left) => match st.check_air_mission(v, unit, hex, slot, false) {
                    Ok(_) => {
                        out.push(Command::AirMission { unit, hex, slot: s8, force: false });
                        self.tool = None;
                    }
                    Err(e) if buildastrat_core::war::needs_confirm(&e) => {
                        self.friendly_confirm = Some(Command::AirMission { unit, hex, slot: s8, force: true });
                        self.confirm_reason = Some(e);
                        self.tool = None;
                    }
                    Err(e) => notes.push(e),
                },
                Tool::Rebase(unit) if is_mouse_button_pressed(MouseButton::Left) => {
                    // аэродром в клетке или свой авианосец
                    let to = st.airfield_at(v, hex).or_else(|| match st.slot(hex, slot) {
                        Some(Slot::Unit(c)) if st.units.get(&c).is_some_and(|c| c.owner == v && c.kind.def().hangar > 0) => Some(c),
                        _ => None,
                    });
                    match to.ok_or_else(|| "Щёлкните по своему аэродрому или авианосцу".to_string()).and_then(|t| st.check_rebase(v, unit, t).map(|_| t)) {
                        Ok(t) => {
                            out.push(Command::Rebase { unit, to: t });
                            self.tool = None;
                        }
                        Err(e) => notes.push(e),
                    }
                }
                Tool::Waypoint(unit) if is_mouse_button_pressed(MouseButton::Left) => {
                    out.push(Command::SetWaypoint { unit, hex: Some(hex) });
                    self.tool = None;
                }
                Tool::Rally(b) if is_mouse_button_pressed(MouseButton::Left) => {
                    out.push(Command::SetRally { building: b, hex: Some(hex), produce: None });
                    self.tool = None;
                }
                Tool::Canal if is_mouse_button_pressed(MouseButton::Left) => {
                    let pr = buildastrat_core::research::Project::Canal(hex);
                    match st.check_project(v, pr) {
                        Ok(()) => {
                            out.push(Command::StartProject { project: pr });
                            self.tool = None;
                        }
                        Err(e) => notes.push(e),
                    }
                }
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
            if crate::touch::rmb_pressed() {
                if let Selection::Unit(uid) = self.selection {
                    if my_turn && st.units.get(&uid).is_some_and(|u| u.owner == v) {
                        let div = st.units.get(&uid).and_then(|u| u.division);
                        match st.slot(hex, slot) {
                            // дивизия идёт целиком
                            Some(Slot::Empty) if div.is_some() && hex != st.units[&uid].hex => match st.check_move_division(v, uid, hex) {
                                Ok(_) => out.push(Command::MoveDivision { unit: uid, hex }),
                                Err(e) => notes.push(e),
                            },
                            Some(Slot::Empty) => match st.check_move(v, uid, hex, slot) {
                                Ok(_) => out.push(Command::MoveUnit { unit: uid, hex, slot: s8 }),
                                Err(e) => notes.push(e),
                            },
                            Some(Slot::Unit(t)) if st.units.get(&t).is_some_and(|tu| tu.owner == v && tu.kind.def().capacity > 0) && st.check_embark(v, uid, t).is_ok() => {
                                out.push(Command::Embark { unit: uid, transport: t });
                            }
                            Some(_) => match st.check_attack(v, uid, hex, slot, false) {
                                Ok(()) => out.push(Command::Attack { unit: uid, hex, slot: s8, force: false }),
                                // нападение без войны или вопреки договору — только с подтверждением
                                Err(e) if e != buildastrat_core::NEED_CONFIRM && buildastrat_core::war::needs_confirm(&e) => match st.check_attack(v, uid, hex, slot, true) {
                                    Ok(()) => {
                                        self.friendly_confirm = Some(Command::Attack { unit: uid, hex, slot: s8, force: true });
                                        self.confirm_reason = Some(e);
                                    }
                                    Err(e) => notes.push(e),
                                },
                                // свои: проверить, возможна ли атака вообще, и спросить
                                Err(e) if e == buildastrat_core::NEED_CONFIRM => match st.check_attack(v, uid, hex, slot, true) {
                                    Ok(()) => {
                                        let cmd = Command::Attack { unit: uid, hex, slot: s8, force: true };
                                        if self.settings.confirm_friendly_fire {
                                            self.friendly_confirm = Some(cmd);
                                        } else {
                                            out.push(cmd);
                                        }
                                    }
                                    Err(e) => notes.push(e),
                                },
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
        let keys = self.settings.keys.clone();
        if keys.pressed(Bind::Fullscreen) {
            self.settings.fullscreen = !self.settings.fullscreen;
            set_fullscreen(self.settings.fullscreen);
            let _ = self.settings.save();
        }
        if keys.pressed(Bind::Help) && !self.paused {
            self.show_help = !self.show_help;
        }
        // слои карты — цифрами, окна — буквами (вне окон и полей ввода)
        if !modal {
            let digits = [KeyCode::Key0, KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6, KeyCode::Key7];
            for (i, k) in digits.iter().enumerate() {
                if is_key_pressed(*k) {
                    self.layer = if self.layer == i as u8 { 0 } else { i as u8 };
                }
            }
            if is_key_pressed(KeyCode::O) {
                self.window = 1;
            }
            if is_key_pressed(KeyCode::G) {
                self.window = 2;
            }
            if is_key_pressed(KeyCode::J) {
                self.window = 3;
            }
        }
        if is_key_pressed(KeyCode::Escape) {
            if self.window != 0 {
                if self.window == 4 {
                    self.summary.clear();
                }
                self.window = 0;
                return;
            }
            if self.friendly_confirm.is_some() {
                self.friendly_confirm = None;
                self.confirm_reason = None;
            } else if self.show_tech || self.show_diplo {
                self.show_tech = false;
                self.show_diplo = false;
            } else if self.show_help {
                self.show_help = false;
            } else if self.handover.is_some() {
            } else if self.paused {
                self.paused = false;
            } else if self.tool.is_some() {
                self.tool = None;
            } else if self.selection != Selection::None {
                self.selection = Selection::None;
            } else {
                self.paused = true;
            }
            return;
        }
        if modal {
            if self.handover.is_some() && (is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space)) {
                self.handover = None;
            }
            return;
        }
        if keys.pressed(Bind::QuickSave) {
            self.save_game(None, false);
        }
        if keys.pressed(Bind::EndTurn) && self.my_turn() {
            self.end_turn();
        }
        if keys.pressed(Bind::Home) {
            if let (Some(st), Some(v)) = (self.backend.state(), self.backend.viewer()) {
                self.view.pos = hex_center(st.players[v as usize].city_hall);
            }
        }
    }

    pub fn ready_units(&self) -> usize {
        match (self.backend.state(), self.backend.viewer()) {
            (Some(st), Some(v)) => st.units.values().filter(|u| u.owner == v && u.moves > 0 && !u.attacked).count(),
            _ => 0,
        }
    }

    fn end_turn(&mut self) {
        if self.settings.confirm_end_turn && self.ready_units() > 0 && self.confirm_end.is_none() {
            self.confirm_end = Some(self.time);
            self.note("У юнитов остались ходы — нажмите ещё раз, чтобы завершить ход", GILT);
            return;
        }
        self.confirm_end = None;
        self.tool = None;
        self.selection = Selection::None;
        play(Sfx::EndTurn);
        self.backend.send(Command::EndTurn);
    }

    fn do_action(&mut self, a: Action) {
        match a {
            Action::EndTurn => self.end_turn(),
            Action::Cmd(c) => self.backend.send(c),
            Action::Tab(t) => {
                self.shop_tab = t;
                self.tool = None;
            }
            Action::Tool(t) => {
                if t == Some(Tool::Canal) {
                    self.show_tech = false;
                }
                self.tool = t;
                // самолёты базы: панель аэродрома остаётся, чтобы переключаться между ними
                if t.is_some() && !matches!(t, Some(Tool::AirMission(_) | Tool::Rebase(_))) {
                    self.selection = Selection::None;
                    // на телефоне шторка закрывается, чтобы открыть карту для постройки
                    if crate::gfx::compact() {
                        self.shop_open = false;
                    }
                }
            }
            Action::ToggleShop => {
                self.shop_open = !self.shop_open;
                if self.shop_open {
                    self.selection = Selection::None;
                }
            }
            Action::ToggleMap => self.mm_open = !self.mm_open,
            Action::Select(s) => self.selection = s,
            Action::LookAt(p) => {
                self.view.pos = p;
                self.clamp_view();
            }
            Action::Handover => self.handover = None,
            Action::Help => self.show_help = !self.show_help,
            Action::Pause(p) => self.paused = p,
            Action::Save => self.save_game(None, false),
            Action::Tech(v) => self.show_tech = v,
            Action::Speed(v) => self.backend.set_speed(v),
            Action::Diplomacy(v) => {
                self.show_diplo = v;
                self.dropdown = None;
                self.trade_with = None;
                self.peace_with = None;
            }
            Action::Peace(p) => {
                self.peace_with = p;
                self.peace_draft = Default::default();
                self.ultimatum_mode = false;
            }
            Action::UltimatumTo(p) => {
                self.peace_with = Some(p);
                self.peace_draft = Default::default();
                self.ultimatum_mode = true;
            }
            Action::MessageTo(p) => {
                self.msg_to = p;
                self.msg_text.clear();
                self.msg_focus = Some(1);
            }
            Action::PeaceCity(h) => {
                let c = &mut self.peace_draft.cities;
                if let Some(i) = c.iter().position(|x| *x == h) {
                    c.remove(i);
                } else {
                    c.push(h);
                }
            }
            Action::PeaceMoney(d) => self.peace_draft.money += d,
            Action::Dropdown(d) => self.dropdown = d,
            Action::NetPause(on) => self.backend.request_pause(on),
            Action::Layer(l) => {
                self.layer = l;
                self.dropdown = None;
            }
            Action::Window(w) => {
                if self.window == 4 && w == 0 {
                    self.summary.clear();
                }
                self.window = w;
                self.dropdown = None;
            }
            Action::HandbookTab(t) => {
                self.handbook_tab = t;
                self.handbook_scroll = 0.0;
            }
            Action::HandbookScroll(v) => self.handbook_scroll = v,
            Action::Chronicle(t) => {
                self.chron = t;
                self.window = 5;
            }
            Action::Focus(sel, p) => {
                self.selection = sel;
                self.view.pos = p;
                self.clamp_view();
            }
            Action::Collapse(k) => {
                if !self.collapsed.remove(k) {
                    self.collapsed.insert(k);
                }
            }
            Action::Confirm(cmd, why) => {
                self.friendly_confirm = Some(cmd);
                self.confirm_reason = Some(why);
            }
            Action::Trade(p) => {
                self.trade_with = p;
                self.trade_draft = Default::default();
            }
            Action::TradeEdit(get, good, d) => {
                let o = &mut self.trade_draft;
                let (stock, money) = if get { (&mut o.get, &mut o.get_money) } else { (&mut o.give, &mut o.give_money) };
                match good {
                    None => *money = (*money + d).max(0),
                    Some(m) => {
                        let v = (stock.get(m) + d).max(0);
                        stock.add(m, v - stock.get(m));
                    }
                }
            }
            Action::FriendlyFire(yes) => {
                self.confirm_reason = None;
                if let Some(cmd) = self.friendly_confirm.take() {
                    if yes {
                        if matches!(cmd, Command::LaunchNuke { .. }) {
                            self.tool = None;
                        }
                        self.backend.send(cmd);
                    }
                }
            }
            Action::Request(r) => self.request = Some(r),
        }
    }
}

fn autosave_due(app: &mut App) -> bool {
    std::mem::take(&mut app.autosave_pending)
}

impl App {
    /// Можно ли сохранить: локальная игра или хост (у него полное состояние сервера).
    pub fn can_save(&self) -> bool {
        self.backend.is_local() || self.server.is_some()
    }

    fn autosave(&mut self) {
        let state = if self.backend.is_local() { self.backend.real_state().cloned() } else { self.server.as_ref().and_then(|s| s.snapshot()) };
        if let Some(st) = state {
            if let Err(e) = crate::saves::autosave(&st, !self.backend.is_local(), self.settings.autosave_keep as usize) {
                self.note(format!("Автосохранение не удалось: {e}"), BAD);
            }
        }
    }

    pub fn save_game(&mut self, slot: Option<&str>, quiet: bool) {
        let state = if self.backend.is_local() { self.backend.real_state().cloned() } else { self.server.as_ref().and_then(|s| s.snapshot()) };
        let Some(state) = state else {
            if !quiet {
                play(Sfx::Error);
                self.note("Сохранять сетевую игру может только хост", BAD);
            }
            return;
        };
        match crate::saves::save(&state, !self.backend.is_local(), slot) {
            Ok(_) if !quiet => {
                play(Sfx::Save);
                self.note(format!("Игра сохранена (ход {})", state.turn), GOOD);
            }
            Ok(_) => {}
            Err(e) => self.note(format!("Не удалось сохранить: {e}"), BAD),
        }
    }

    /// Состояние клетки для зрителя: 0 — не разведана, 1 — разведана, 2 — видна.
    pub fn fog_state(&self, st: &buildastrat_core::GameState, idx: usize) -> u8 {
        let (Some(v), Some(vis)) = (self.backend.viewer(), self.vis.as_ref()) else { return 2 };
        if !st.fog || vis.2.get(idx).copied().unwrap_or(true) {
            2
        } else if st.is_explored(v, idx) {
            1
        } else {
            0
        }
    }
}

impl App {
    /// Реальное время: выделить своих юнитов в экранной рамке.
    fn select_box(&mut self, r: Rect) {
        let (Some(st), Some(v)) = (self.backend.state(), self.backend.viewer()) else { return };
        let mut ids: Vec<u32> = st
            .units
            .values()
            .filter(|u| u.owner == v && u.aboard.is_none())
            .filter(|u| u.pos.is_some_and(|(x, y)| r.contains(self.world_screen(vec2(x, y) * HEX))))
            .map(|u| u.id)
            .collect();
        if ids.is_empty() {
            return;
        }
        self.selection = Selection::Unit(ids.remove(0));
        self.group = ids;
        self.tool = None;
    }
}

/// Звук выстрела по роду войск и эпохе.
fn attack_sound(k: buildastrat_core::UnitKind, year: u32) -> Sfx {
    use buildastrat_core::UnitKind as U;
    let d = k.def();
    match k {
        U::AaGun => Sfx::Flak,
        U::Artillery | U::RocketArtillery | U::TacticalMissile => Sfx::Artillery,
        U::Tank | U::AntiTank => Sfx::TankGun,
        _ if d.naval => Sfx::NavalGun,
        _ if d.air => Sfx::Explosion,
        U::Apc => Sfx::MachineGun,
        // после «Автоматического оружия» пехота стреляет очередями
        _ if year >= 1942 => Sfx::MachineGun,
        _ => Sfx::Rifle,
    }
}

impl App {
    /// Музыка по обстановке: война, напряжённость (плохие отношения, ультиматум), мир.
    /// Самолёт выбран как отряд (из списков, обзора): открыть его базу с выбором
    /// самолётов и сразу назначить вылет этому самолёту.
    fn plane_selected(&mut self) {
        let Selection::Unit(id) = self.selection else { return };
        let Some(st) = self.backend.state() else { return };
        let Some(u) = st.units.get(&id).filter(|u| u.kind.def().air) else { return };
        let Some(base) = u.aboard else { return };
        let mine = self.backend.viewer() == Some(u.owner);
        let ready = mine && !u.attacked && st.is_turn_of(u.owner);
        self.selection = if st.buildings.contains_key(&base) { Selection::Building(base) } else { Selection::Unit(base) };
        if ready {
            self.tool = Some(Tool::AirMission(id));
        }
    }

    fn update_mood(&self) {
        use crate::audio::{set_mood, Mood};
        let (Some(st), Some(v)) = (self.backend.state(), self.backend.viewer()) else { return set_mood(Mood::Peace) };
        let mut mood = Mood::Peace;
        for p in st.players.iter().filter(|p| p.id != v && !p.defeated) {
            if st.at_war(v, p.id) {
                mood = Mood::War;
                break;
            }
            if st.relation(v, p.id) <= -40 || st.ultimatums.contains_key(&format!("{}-{v}", p.id)) {
                mood = Mood::Tension;
            }
        }
        set_mood(mood);
    }

    /// Громкость звука на клетке: тише к краю экрана и за ним, тише при отдалении камеры.
    pub fn sound_gain(&self, h: Hex) -> f32 {
        let p = self.hex_screen(h);
        let (sw, sh) = (screen_width(), screen_height());
        let c = vec2(sw, sh) * 0.5;
        let d = ((p - c) / c).length(); // 1 — край экрана
        let dist = if d <= 1.0 { 1.0 - 0.35 * d } else { (0.65 - (d - 1.0) * 0.5).max(0.0) };
        let zoom = (0.45 + 0.55 * (self.view.zoom / crate::view::max_zoom() * 2.4).min(1.0)).min(1.0);
        dist * zoom
    }
}
