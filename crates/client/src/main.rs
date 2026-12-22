//! BuildAStrat — пошаговая стратегия в современном сеттинге.
//!
//! Запуск без аргументов открывает главное меню. Для быстрого старта:
//!   --connect HOST[:PORT] [--password P]  — сразу подключиться к серверу
//!   --windowed              — в окне (F11 — переключить)
//!   --no-update             — не проверять обновления

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "android")]
mod android;
mod audio;
mod backend;
mod game;
mod gfx;
mod icons;
mod info;
mod mapcache;
mod models3d;
mod menu;
mod netinfo;
mod panels;
mod render;
mod render3d;
mod scene3d;
mod saves;
mod settings;
mod theme;
mod touch;
mod ui;
mod updater;
mod view;

use backend::Backend;
use game::{App, Request};
use gfx::*;
use macroquad::miniquad::conf::{Icon, Platform};
use macroquad::prelude::*;
use menu::{Lobby, LobbyOut, Menu, MenuOut};
use settings::{Settings, SettingsResult, SettingsUi};
use theme::*;
use updater::{UpdateStatus, Updater};

enum Screen {
    Menu,
    Lobby(Box<Lobby>),
    Game(Box<App>),
}

struct Shell {
    audio: Option<audio::Audio>,
    gfx: Gfx,
    settings: Settings,
    updater: Updater,
    menu: Menu,
    screen: Screen,
    settings_ui: Option<SettingsUi>,
}

fn has_flag(f: &str) -> bool {
    std::env::args().any(|a| a == f)
}

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

impl Shell {
    fn new() -> Self {
        let settings = Settings::load();
        set_ui_scale(settings.ui_scale);
        let updater = Updater::new();
        let enabled = settings.auto_update && !has_flag("--no-update") && !cfg!(debug_assertions) && std::env::var_os("BUILDASTRAT_NO_UPDATE").is_none();
        if enabled {
            updater.check();
        }
        let gfx = Gfx::load();
        // сохранения прошлых версий переписываются в текущий формат (копии — в saves/backup)
        let moved = saves::migrate_location();
        let upgraded = saves::upgrade_all();
        let mut menu = Menu::new(&settings);
        if moved > 0 {
            menu.info(format!("Сохранения перенесены в папку игры: {moved}"));
        } else if upgraded > 0 {
            menu.info(format!("Сохранения обновлены до версии {}: {upgraded} (старые копии — в saves/backup)", updater::VERSION));
        }
        let mut shell = Shell { audio: None, gfx, settings, updater, menu, screen: Screen::Menu, settings_ui: None };
        if let Some(addr) = arg("--connect") {
            let name = arg("--name").unwrap_or_else(|| shell.settings.name.clone());
            let pw = arg("--password").unwrap_or_default();
            shell.screen = Screen::Lobby(Box::new(Lobby::new(Backend::connect(&addr, &name, &pw), None, !pw.is_empty())));
        }
        shell
    }

    fn save(&mut self) {
        if let Err(e) = self.settings.save() {
            self.menu.error(format!("Не удалось сохранить настройки: {e}"));
        }
    }

    fn frame(&mut self) {
        new_frame_input();
        touch::update();
        update_safe_area();
        let blocked = self.settings_ui.is_some();
        let upd = self.updater.status();
        match &mut self.screen {
            Screen::Menu => {
                clear_background(OCEAN);
                self.menu.draw_bg();
                let (w, h) = self.menu.need();
                fit_ui(w, h);
                let out = if blocked { None } else { self.menu.frame(&self.gfx, &mut self.settings, &upd) };
                end_ui();
                unfit_ui();
                if let Some(o) = out {
                    self.on_menu(o);
                }
            }
            Screen::Lobby(lobby) => {
                clear_background(OCEAN);
                self.menu.draw_bg();
                if portrait() {
                    fit_ui(440.0, 720.0);
                } else {
                    fit_ui(1000.0, 720.0);
                }
                let (out, errors) = lobby.frame(&self.gfx);
                end_ui();
                unfit_ui();
                for e in errors {
                    self.menu.error(e);
                }
                match out {
                    Some(LobbyOut::Started) => {
                        let Screen::Lobby(l) = std::mem::replace(&mut self.screen, Screen::Menu) else { unreachable!() };
                        let Lobby { backend, server, .. } = *l;
                        self.screen = Screen::Game(Box::new(App::new(backend, self.gfx.clone(), self.settings.clone(), server)));
                    }
                    Some(LobbyOut::Leave) => {
                        self.screen = Screen::Menu;
                        self.menu.refresh();
                    }
                    None => {}
                }
            }
            Screen::Game(app) => {
                app.frame(blocked);
                // F11 в игре меняет настройку — держим копии в согласии
                self.settings.fullscreen = app.settings.fullscreen;
                match app.request.take() {
                    Some(Request::Settings) => self.settings_ui = Some(SettingsUi::new(&self.settings)),
                    Some(Request::ToMenu) => {
                        // хост уходит — партия сохраняется, чтобы её можно было продолжить со всеми
                        if app.server.is_some() && app.backend.state().is_some_and(|s| !s.is_over()) {
                            app.save_game(Some("host-left"), true);
                        }
                        self.screen = Screen::Menu;
                        self.menu.refresh();
                    }
                    Some(Request::Quit) => std::process::exit(0),
                    None => {}
                }
            }
        }

        let (nw, nh) = SettingsUi::need();
        fit_ui(nw, nh);
        if let Some(ui) = &mut self.settings_ui {
            match ui.frame(&self.gfx, &upd.describe()) {
                Some(SettingsResult::Apply(s)) => {
                    self.settings_ui = None;
                    self.apply_settings(*s);
                }
                Some(SettingsResult::Cancel) => self.settings_ui = None,
                Some(SettingsResult::CheckUpdates) => self.updater.check(),
                None => {}
            }
        }
        end_ui();
        unfit_ui();
        // баннер обновления — в обычном масштабе
        begin_ui();
        self.update_banner(&upd);
        end_ui();
        if let Some(a) = &mut self.audio {
            let s = &self.settings;
            let muted = s.mute_unfocused && !a.focused();
            if matches!(self.screen, Screen::Menu) {
                audio::set_mood(audio::Mood::Peace);
            }
            a.update(audio::Volumes { master: s.master_volume, music: s.music_volume, sfx: s.sfx_volume, alerts: s.alert_volume, muted }, get_frame_time());
        }
    }

    fn on_menu(&mut self, out: MenuOut) {
        match out {
            MenuOut::Local(cfg) => {
                self.save();
                let backend = Backend::local(&cfg);
                self.screen = Screen::Game(Box::new(App::new(backend, self.gfx.clone(), self.settings.clone(), None)));
            }
            MenuOut::Host(cfg) => {
                self.save();
                let port = cfg.port;
                let pw = cfg.password.clone();
                match buildastrat_server::start(cfg) {
                    Ok(handle) => {
                        let backend = Backend::connect(&format!("127.0.0.1:{}", handle.port), &self.settings.name, &pw);
                        self.screen = Screen::Lobby(Box::new(Lobby::new(backend, Some(handle), !pw.is_empty())));
                    }
                    Err(e) => self.menu.error(format!("Не удалось открыть порт {port}: {e}")),
                }
            }
            MenuOut::Join(addr, pw, spectate) => {
                self.save();
                let backend = if spectate { Backend::spectate(&addr, &self.settings.name, &pw) } else { Backend::connect(&addr, &self.settings.name, &pw) };
                self.screen = Screen::Lobby(Box::new(Lobby::new(backend, None, !pw.is_empty())));
            }
            MenuOut::LoadLocal(path) => match saves::load(&path) {
                Ok(f) => {
                    let backend = Backend::local_state(f.state);
                    self.screen = Screen::Game(Box::new(App::new(backend, self.gfx.clone(), self.settings.clone(), None)));
                }
                Err(e) => self.menu.error(format!("Не удалось загрузить: {e}")),
            },
            MenuOut::LoadHost(path) => match saves::load(&path) {
                Ok(f) => {
                    let humans = f.state.players.iter().filter(|p| !p.ai && !p.defeated).count().max(1);
                    let cfg = buildastrat_server::ServerConfig {
                        port: self.settings.port,
                        max_humans: humans,
                        ai: 0,
                        auto_start: false,
                        log: false,
                        load: Some(Box::new(f.state)),
                        password: self.menu.host_password(),
                        ..Default::default()
                    };
                    self.on_menu(MenuOut::Host(cfg));
                }
                Err(e) => self.menu.error(format!("Не удалось загрузить: {e}")),
            },
            MenuOut::Settings => self.settings_ui = Some(SettingsUi::new(&self.settings)),
            MenuOut::Quit => std::process::exit(0),
        }
    }

    fn apply_settings(&mut self, new: Settings) {
        let old = std::mem::replace(&mut self.settings, new);
        if old.fullscreen != self.settings.fullscreen {
            set_fullscreen(self.settings.fullscreen);
        }
        set_ui_scale(self.settings.ui_scale);
        if self.settings.auto_update && !old.auto_update {
            self.updater.check();
        }
        let restart = old.vsync != self.settings.vsync || old.msaa != self.settings.msaa;
        self.save();
        match &mut self.screen {
            Screen::Game(app) => {
                app.settings = self.settings.clone();
                if restart {
                    app.note("Сглаживание и VSync применятся после перезапуска", GILT);
                }
            }
            _ if restart => self.menu.error("Сглаживание и VSync применятся после перезапуска"),
            _ => {}
        }
    }

    fn update_banner(&mut self, upd: &UpdateStatus) {
        let UpdateStatus::Ready(v) = upd else { return };
        let w = 460.0_f32.min(uw() - 12.0);
        let y = if compact() { 78.0 } else { 46.0 };
        let r = Rect::new((uw() - w) / 2.0, y, w, 46.0);
        panel(r);
        self.gfx.text(&format!("Загружена версия {v}"), r.x + 16.0, r.y + 29.0, 15, GILT, true);
        let label = if cfg!(target_os = "android") { "Установить" } else { "Перезапустить" };
        if self.gfx.button(Rect::new(r.x + w - 160.0, r.y + 8.0, 148.0, 30.0), label, true) {
            let e = self.updater.restart();
            self.menu.error(e);
        }
    }
}

fn window_conf() -> Conf {
    let s = Settings::load();
    // отладка: BUILDASTRAT_WINDOW=411x914 — окно размером с телефон
    let size = std::env::var("BUILDASTRAT_WINDOW").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    let (ww, wh) = size.unwrap_or((1600, 900));
    Conf {
        window_title: "BuildAStrat".to_string(),
        window_width: ww,
        window_height: wh,
        window_resizable: true,
        // Windows: без этого при масштабе 125–150% система растягивает картинку и текст «мылится»
        high_dpi: true,
        fullscreen: s.fullscreen && !has_flag("--windowed") && size.is_none(),
        sample_count: std::env::var("BUILDASTRAT_MSAA").ok().and_then(|v| v.parse().ok()).unwrap_or(s.msaa.max(1) as i32),
        icon: Some(Icon {
            small: *include_bytes!("../../../assets/icon/icon_16.rgba"),
            medium: *include_bytes!("../../../assets/icon/icon_32.rgba"),
            big: *include_bytes!("../../../assets/icon/icon_64.rgba"),
        }),
        platform: Platform { linux_wm_class: "buildastrat", swap_interval: Some(if s.vsync && std::env::var_os("BUILDASTRAT_BENCH").is_none() { 1 } else { 0 }), ..Default::default() },
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut shell = Shell::new();
    // экран не должен быть чёрным, пока синтезируется звук
    clear_background(OCEAN);
    begin_ui();
    shell.gfx.text_c("Загрузка…", uw() / 2.0, uh() / 2.0, 20, TEXT_DIM, false);
    end_ui();
    next_frame().await;
    shell.audio = Some(audio::Audio::load().await);
    // Отладка: BUILDASTRAT_SCREENSHOT=file.png [BUILDASTRAT_SCREEN=menu|single|multi|settings|game]
    let shot = std::env::var("BUILDASTRAT_SCREENSHOT").ok();
    let mut frames = 0u32;
    loop {
        shell.frame();
        if let Some(a) = &mut shell.audio {
            a.poll_loading().await;
        }
        frames += 1;
        if let Some(path) = &shot {
            if frames == 2 {
                debug_screen(&mut shell);
            }
            if frames == 40 {
                get_screen_data().export_png(path);
                if std::env::var_os("BUILDASTRAT_BENCH").is_some() {
                    // замер: средняя длительность кадра за 200 кадров
                    let t0 = get_time();
                    for _ in 0..200 {
                        shell.frame();
                        next_frame().await;
                    }
                    eprintln!("кадр: {:.2} мс", (get_time() - t0) * 1000.0 / 200.0);
                }
                return;
            }
        }
        next_frame().await;
    }
}

fn debug_screen(shell: &mut Shell) {
    match std::env::var("BUILDASTRAT_SCREEN").as_deref() {
        Ok("settings") => shell.settings_ui = Some(SettingsUi::new(&shell.settings)),
        Ok("game") | Ok("pause") => {
            let mut cfg = buildastrat_core::GameConfig::default();
            // BUILDASTRAT_MAP=80x50 — большая карта (замер производительности)
            if let Some((w, h)) = std::env::var("BUILDASTRAT_MAP").ok().and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))) {
                cfg.width = w;
                cfg.height = h;
                cfg.fog = false;
            }
            // BUILDASTRAT_LOAD=save.json — открыть сохранение
            let mut backend = match std::env::var("BUILDASTRAT_LOAD").ok().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|j| buildastrat_core::save::parse_save(&j).ok()) {
                Some(sf) => Backend::local_state(sf.state),
                None => Backend::local(&cfg),
            };
            // BUILDASTRAT_SHOWCASE=1 — все виды зданий и юнитов вокруг столицы (проверка моделей)
            if std::env::var_os("BUILDASTRAT_SHOWCASE").is_some() {
                if let Backend::Local { state, .. } = &mut backend {
                    showcase(state);
                }
                backend.refresh_view();
            }
            let mut app = App::new(backend, shell.gfx.clone(), shell.settings.clone(), None);
            // BUILDASTRAT_FLAT=1 — классическая плоская карта (сравнение с 3D)
            if std::env::var_os("BUILDASTRAT_FLAT").is_some() {
                app.settings.graphics_3d = false;
            }
            app.paused = std::env::var("BUILDASTRAT_SCREEN").as_deref() == Ok("pause");
            app.shop_open = std::env::var_os("BUILDASTRAT_SHOP").is_some();
            app.mm_open = std::env::var_os("BUILDASTRAT_MINIMAP").is_some();
            if let Some(w) = std::env::var("BUILDASTRAT_WINDOW").ok().and_then(|v| v.parse().ok()) {
                app.window = w;
            }
            if let Some(l) = std::env::var("BUILDASTRAT_LAYER").ok().and_then(|v| v.parse().ok()) {
                app.layer = l;
            }
            if let Some(t) = std::env::var("BUILDASTRAT_TAB").ok().and_then(|v| v.parse().ok()) {
                app.shop_tab = t;
                app.handbook_tab = t;
            }
            if let Some(z) = std::env::var("BUILDASTRAT_ZOOM").ok().and_then(|v| v.parse().ok()) {
                app.view.zoom = z;
            }
            if std::env::var_os("BUILDASTRAT_SELECT").is_some() {
                let sel = app.backend.state().map(|st| {
                    let ch = st.players[0].city_hall;
                    match std::env::var("BUILDASTRAT_SELECT").as_deref() {
                        Ok("unit") => game::Selection::Unit(st.units.values().find(|u| u.owner == 0).unwrap().id),
                        Ok("airfield") => game::Selection::Building(st.buildings.values().find(|b| b.owner == 0 && b.kind == buildastrat_core::BuildingKind::Airfield).unwrap().id),
                        _ => game::Selection::Building(st.buildings.values().find(|b| b.hex == ch).unwrap().id),
                    }
                });
                if let Some(s) = sel {
                    app.selection = s;
                }
            }
            shell.screen = Screen::Game(Box::new(app));
        }
        Ok("host") => shell.on_menu(MenuOut::Host(buildastrat_server::ServerConfig {
            port: 7799,
            ai: 1,
            auto_start: false,
            log: false,
            password: "demo".into(),
            ..Default::default()
        })),
        Ok("fog") => {
            let cfg = buildastrat_core::GameConfig::default();
            let mut b = Backend::local(&cfg);
            if let Backend::Local { state, .. } = &mut b {
                // разведать путь к врагу, чтобы были видны все три состояния тумана
                let (a, e) = (state.players[0].city_hall, state.players[1].city_hall);
                let uid = *state.units.keys().next().unwrap();
                let hex = a.neighbor(0).neighbor(0).neighbor(0).neighbor(0);
                if let Some(u) = state.units.get_mut(&uid) {
                    let old = (u.hex, u.slot);
                    u.hex = hex;
                    u.slot = 0;
                    state.map.get_mut(old.0).unwrap().slots[old.1 as usize] = buildastrat_core::Slot::Empty;
                    state.map.get_mut(hex).unwrap().slots[0] = buildastrat_core::Slot::Unit(uid);
                }
                let _ = e;
                state.apply(0, &buildastrat_core::Command::PlaceInfra { kind: buildastrat_core::Infra::Road, hex: a.neighbor(1) }).ok();
                if let Some(u) = state.units.get_mut(&uid) {
                    let old = (u.hex, u.slot);
                    let back = old.0.neighbor(3).neighbor(3);
                    u.hex = back;
                    state.map.get_mut(old.0).unwrap().slots[old.1 as usize] = buildastrat_core::Slot::Empty;
                    state.map.get_mut(back).unwrap().slots[0] = buildastrat_core::Slot::Unit(uid);
                }
                state.apply(0, &buildastrat_core::Command::PlaceInfra { kind: buildastrat_core::Infra::Road, hex: a.neighbor(2) }).ok();
            }
            shell.screen = Screen::Game(Box::new(App::new(b, shell.gfx.clone(), shell.settings.clone(), None)));
        }
        Ok("friendly") => {
            let cfg = buildastrat_core::GameConfig::default();
            let mut b = Backend::local(&cfg);
            let mut cmd = None;
            if let Backend::Local { state, .. } = &mut b {
                let ids: Vec<u32> = state.units.values().filter(|u| u.owner == 0).map(|u| u.id).collect();
                let (a, u2) = (ids[0], ids[1]);
                let target = state.units[&a].hex;
                let (oh, os) = (state.units[&u2].hex, state.units[&u2].slot as usize);
                let free = (0..6).find(|&k| state.map.get(target).unwrap().slots[k] == buildastrat_core::Slot::Empty).unwrap();
                state.map.get_mut(oh).unwrap().slots[os] = buildastrat_core::Slot::Empty;
                state.map.get_mut(target).unwrap().slots[free] = buildastrat_core::Slot::Unit(u2);
                let u = state.units.get_mut(&u2).unwrap();
                u.hex = target;
                u.slot = free as u8;
                cmd = Some((u2, buildastrat_core::Command::Attack { unit: u2, hex: target, slot: state.units[&a].slot, force: true }, target));
            }
            b.refresh_view();
            let mut app = App::new(b, shell.gfx.clone(), shell.settings.clone(), None);
            if let Some((u2, c, target)) = cmd {
                app.selection = game::Selection::Unit(u2);
                app.friendly_confirm = Some(c);
                app.floaters.push(game::Floater { pos: view::hex_center(target.neighbor(0)), text: "−5".into(), color: Color::new(1.0, 0.3, 0.25, 1.0), born: 0.0 });
            }
            shell.screen = Screen::Game(Box::new(app));
        }
        Ok("tech") | Ok("diplo") | Ok("orders") | Ok("trade") | Ok("market") | Ok("techdone") | Ok("peace") | Ok("declare") | Ok("over") => {
            let which = std::env::var("BUILDASTRAT_SCREEN").unwrap_or_default();
            let cfg = buildastrat_core::GameConfig {
                players: vec![
                    buildastrat_core::PlayerSetup::human("Синие"),
                    buildastrat_core::PlayerSetup::ai("Красные"),
                    buildastrat_core::PlayerSetup::human("Зелёные"),
                ],
                ..Default::default()
            };
            let mut b = Backend::local(&cfg);
            if let Backend::Local { state, .. } = &mut b {
                let me = &mut state.players[0];
                me.techs.extend([buildastrat_core::tech::Tech::WaterSupply, buildastrat_core::tech::Tech::OilDrilling, buildastrat_core::tech::Tech::MilitaryScience]);
                me.research = Some(buildastrat_core::tech::Tech::Refining);
                me.science = 30;
                state.alliances.insert((0, 1));
                state.proposals.insert((2, 0));
                let mut o = buildastrat_core::TradeOffer::default();
                o.give.food = 20;
                o.get.steel = 5;
                state.trades.insert("2-0".into(), o);
                if which == "diplo" || which == "peace" || which == "over" {
                    state.wars.insert((0, 2));
                    state.war_score.insert("0-2".into(), 40);
                    state.war_score.insert("2-0".into(), 12);
                    state.peace_offers.insert("2-0".into(), buildastrat_core::war::PeaceTerms { cities: vec![], money: 60 });
                    state.players[2].will = 64;
                    state.relations.insert("0-2".into(), -45);
                    state.relations.insert("0-1".into(), 30);
                    state.players[0].will = 82;
                }
                if which == "over" {
                    state.turn = 101;
                    state.outcome = Some(buildastrat_core::war::Outcome { winners: vec![0], reason: buildastrat_core::war::VictoryReason::Date, scores: vec![(0, 812), (2, 640), (1, 455)] });
                    state.winner = Some(0);
                }
            }
            if which == "orders" {
                // запланировать постройку и движение
                let st = b.state().unwrap().clone();
                let ch = st.players[0].city_hall;
                b.send(buildastrat_core::Command::PlaceInfra { kind: buildastrat_core::Infra::Road, hex: ch.neighbor(1) });
                b.send(buildastrat_core::Command::PlaceBuilding { kind: buildastrat_core::BuildingKind::ResearchLab, hex: ch.neighbor(1), slot: 0 });
            }
            b.refresh_view();
            let mut app = App::new(b, shell.gfx.clone(), shell.settings.clone(), None);
            app.show_tech = which == "tech";
            app.show_diplo = which == "diplo" || which == "trade" || which == "peace";
            if which == "diplo" {
                app.dropdown = Some((2, 2));
            }
            if which == "peace" {
                app.peace_with = Some(2);
                app.peace_draft.money = 200;
            }
            if which == "declare" {
                app.friendly_confirm = Some(buildastrat_core::Command::DeclareWar { on: 2, force: false });
                app.confirm_reason = Some(buildastrat_core::war::NEED_DECLARE.into());
            }
            if which == "trade" {
                app.trade_with = Some(2);
                app.trade_draft.give.ore = 10;
                app.trade_draft.get_money = 40;
            }
            if which == "market" {
                app.shop_tab = 6;
                app.shop_open = true;
            }
            if which == "techdone" {
                app.tech_done = Some((buildastrat_core::tech::Tech::WaterSupply, 0.0));
            }
            shell.screen = Screen::Game(Box::new(app));
        }
        Ok("rts") => {
            let cfg = buildastrat_core::GameConfig { mode: buildastrat_core::GameMode::RealTime, ..Default::default() };
            let mut b = Backend::local(&cfg);
            if let Backend::Local { state, .. } = &mut b {
                // отправить своих юнитов в поход и прокрутить 6 секунд
                let ids: Vec<u32> = state.units.values().filter(|u| u.owner == 0).map(|u| u.id).collect();
                let ch = state.players[0].city_hall;
                let (x, y) = ch.neighbor(1).neighbor(1).to_pixel(1.0);
                for id in &ids {
                    let _ = state.apply(0, &buildastrat_core::Command::MoveTo { unit: *id, x, y });
                }
                for _ in 0..30 {
                    state.tick(0.2);
                }
            }
            b.refresh_view();
            let mut app = App::new(b, shell.gfx.clone(), shell.settings.clone(), None);
            if let Some(st) = app.backend.state() {
                let ids: Vec<u32> = st.units.values().filter(|u| u.owner == 0).map(|u| u.id).collect();
                app.selection = game::Selection::Unit(ids[0]);
                app.group = ids[1..].to_vec();
            }
            shell.screen = Screen::Game(Box::new(app));
        }
        Ok("loadonly") => {
            shell.menu.refresh();
            shell.menu.debug_page("load");
        }
        Ok("load") => {
            let mut st = buildastrat_core::GameState::new(&buildastrat_core::GameConfig::default());
            st.apply(0, &buildastrat_core::Command::EndTurn).ok();
            st.run_ai();
            saves::save(&st, false, Some(saves::AUTOSAVE)).ok();
            saves::save(&st, true, None).ok();
            shell.menu.refresh();
            shell.menu.debug_page("load");
        }
        Ok(p) => shell.menu.debug_page(p),
        _ => {}
    }
}

/// Отладка: по одному зданию каждого вида и по одному юниту каждого рода вокруг столицы.
fn showcase(st: &mut buildastrat_core::GameState) {
    use buildastrat_core::{BuildingKind as B, Slot, Terrain, UnitKind as U};
    let cap = st.players[0].city_hall;
    let kinds = [
        B::Housing, B::Barracks, B::PanelBlock, B::Skyscraper, B::Office, B::University, B::ResearchLab, B::PowerPlant, B::CoalPlant, B::Chp, B::NuclearPlant, B::SolarPlant,
        B::WindPlant, B::HydroPlant, B::HydroDam, B::WaterPump, B::OilWell, B::Refinery, B::Mine, B::SteelMill, B::MilitaryFactory, B::MilitaryBase, B::SupplyDepot, B::Bunker,
        B::AirDefense, B::CoastalBattery, B::Abm, B::MissileSilo, B::Shipyard, B::Port, B::Fishery, B::Warehouse, B::Farm, B::Airfield, B::RailStation,
    ];
    let units = [U::Infantry, U::Apc, U::Tank, U::Artillery, U::Settlers, U::AntiTank, U::Reservists, U::Sapper, U::Saboteur, U::RocketArtillery, U::TacticalMissile, U::AaGun, U::ReconPlane, U::Fighter, U::Bomber, U::GroundAttack];
    let ships = [U::Battleship, U::Carrier, U::Ssbn, U::PatrolBoat, U::Transport, U::Destroyer, U::Submarine, U::Cruiser];
    // клетки по кольцам вокруг столицы
    let mut ring: Vec<buildastrat_core::Hex> = cap.range(3).filter(|h| *h != cap && st.map.get(*h).is_some()).collect();
    ring.sort_by_key(|h| (h.distance(cap), h.r, h.q));
    let mut slots = ring.iter().flat_map(|h| (0..6u8).map(move |k| (*h, k)));
    for (n, kind) in kinds.iter().enumerate() {
        let Some((h, k)) = slots.next() else { break };
        let t = st.map.get_mut(h).unwrap();
        if matches!(t.slots[k as usize], Slot::Unit(_)) {
            continue;
        }
        if t.terrain.is_water() {
            t.terrain = Terrain::Plains;
        }
        let id = st.next_id;
        st.next_id += 1;
        let hp = kind.def().hp;
        st.buildings.insert(id, buildastrat_core::Building { id, kind: *kind, owner: 0, hex: h, slot: k, hp: if n % 9 == 4 { hp / 3 } else { hp }, pop: 0, loyalty: 100, store: Default::default(), name: String::new(), rally: None, produce: None, repairing: false, building: if n == 2 { 3 } else { 0 } });
        st.map.get_mut(h).unwrap().slots[k as usize] = Slot::Building(id);
    }
    for kind in units {
        let Some((h, k)) = slots.next() else { break };
        if st.map.get(h).is_some_and(|t| t.slots[k as usize] == Slot::Empty) {
            if st.map.get(h).unwrap().terrain.is_water() {
                st.map.get_mut(h).unwrap().terrain = Terrain::Plains;
            }
            st.spawn_unit_debug(kind, 0, h, k);
        }
    }
    // море для кораблей: клетки к югу
    let sea: Vec<buildastrat_core::Hex> = (0..3).map(|i| cap.neighbor(1).neighbor(1).neighbor(1).neighbor(1).neighbor(if i == 0 { 1 } else { 0 })).collect();
    let mut sea_slots = sea.iter().flat_map(|h| (0..6u8).map(move |k| (*h, k)));
    for h in &sea {
        if let Some(t) = st.map.get_mut(*h) {
            t.terrain = Terrain::Water;
            t.slots = [Slot::Empty; 6];
        }
    }
    for kind in ships {
        let Some((h, k)) = sea_slots.next() else { break };
        if st.map.get(h).is_some() {
            st.spawn_unit_debug(kind, 0, h, k);
        }
    }
    st.version += 1;
}
