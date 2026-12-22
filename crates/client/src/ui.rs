//! Интерфейс в духе Civilization VI: верхняя панель ресурсов, магазин слева внизу,
//! миникарта и круглая кнопка хода справа внизу, панель выбранного объекта.

use crate::icons::*;
use crate::theme::*;
use crate::view::*;
use crate::game::{Action, App, Frame, Request, Selection, Tool};
use crate::gfx::*;
use crate::settings::{key_name, Bind};
use buildastrat_core::defs::{BuildingDef, Requirement};
use buildastrat_core::tech::Tech;
use buildastrat_core::{BuildingKind, Command, GameState, Infra, Slot, UnitKind};
use macroquad::prelude::*;

/// Высота верхней панели: в компактной раскладке — две строки.
fn top_h() -> f32 {
    if compact() {
        70.0
    } else {
        38.0
    }
}

fn mouse() -> Vec2 {
    umouse()
}

fn clicked(r: Rect) -> bool {
    uclick(r)
}

fn fmt_moves(h: i32) -> String {
    if h % 2 == 0 {
        (h / 2).to_string()
    } else {
        format!("{},5", h / 2)
    }
}

fn signed(v: i64) -> String {
    if v >= 0 {
        format!("+{v}")
    } else {
        format!("−{}", -v)
    }
}

pub fn building_io(d: &BuildingDef) -> Vec<(Res, i64)> {
    let mut v = Vec::new();
    let mut push = |r, x: i64| {
        if x != 0 {
            v.push((r, x))
        }
    };
    push(Res::Power, d.power_out as i64 - d.power_in as i64);
    push(Res::Water, d.water_out as i64 - d.water_in as i64);
    push(Res::Crude, d.crude_out as i64 - d.crude_in as i64);
    push(Res::Fuel, d.fuel_out - d.fuel_in);
    push(Res::Money, d.money);
    push(Res::Science, d.science);
    push(Res::Population, d.housing);
    for (m, x) in d.io {
        if *m == buildastrat_core::defs::Material::Food {
            push(Res::Food, *x);
        }
    }
    v
}

fn res_name(r: Res) -> &'static str {
    match r {
        Res::Money => "деньги",
        Res::Power => "энергия",
        Res::Water => "вода",
        Res::Crude => "нефть",
        Res::Fuel => "топливо",
        Res::Population => "жители",
        Res::Science => "наука",
        Res::Steel => "сталь",
        Res::Food => "еда",
    }
}

impl App {
    /// Строка «иконка + число» для ресурсов, возвращает ширину.
    fn stat_row(&self, x: f32, y: f32, items: &[(Res, i64)], size: u16) -> f32 {
        let mut cx = x;
        let ic = size as f32 * 0.45;
        for &(r, v) in items {
            res_icon(r, vec2(cx + ic, y - size as f32 * 0.33), ic);
            let t = signed(v);
            let col = if v >= 0 { GOOD } else { BAD };
            self.gfx.text(&t, cx + ic * 2.0 + 3.0, y, size, col, true);
            cx += ic * 2.0 + 3.0 + self.gfx.text_w(&t, size, true) + 10.0;
        }
        cx - x
    }

    // ---------- главный вход ----------

    pub fn draw_ui(&self, st: &GameState, fr: &mut Frame, blocked: bool) {
        if let Some(d) = self.drag.as_ref().filter(|d| d.boxsel && d.moved) {
            let (a, b) = (d.start.min(Vec2::from(mouse_position())) - ui_origin(), d.start.max(Vec2::from(mouse_position())) - ui_origin());
            let k = ui_scale();
            draw_rectangle(a.x / k, a.y / k, (b.x - a.x) / k, (b.y - a.y) / k, Color::new(0.9, 0.8, 0.4, 0.12));
            draw_rectangle_lines(a.x / k, a.y / k, (b.x - a.x) / k, (b.y - a.y) / k, 1.5, GILT);
        }
        self.draw_top_bar(st, fr);
        if compact() {
            self.draw_compact_bar(fr);
        }
        if !compact() || self.shop_open {
            self.draw_shop(st, fr);
        }
        if !compact() || (self.mm_open && self.selection == Selection::None && !self.shop_open) {
            self.draw_minimap(st, fr);
            self.draw_toolbar(st, fr, Self::minimap_rect());
        }
        self.draw_end_turn(st, fr);
        self.draw_attention(st, fr);
        self.draw_selection(st, fr);
        if fr.overlay.is_some() {
            self.draw_dropdown(fr);
        }
        self.draw_notes();
        self.draw_tech_done(st, fr);
        // на телефоне нет наведения: подсказка клетки — только пока палец на экране
        let pointer = !cfg!(target_os = "android") || !touches().is_empty();
        if fr.tooltip.is_empty() && pointer {
            self.tile_tooltip(st, fr);
        }
        if !blocked && !self.paused {
            self.draw_tooltip(fr);
        }
        if let Some(n) = self.backend.net().filter(|n| n.reconnecting) {
            let r = self.modal(520.0, 170.0);
            self.gfx.text_c("СВЯЗЬ ПОТЕРЯНА", r.x + r.w / 2.0, r.y + 36.0, 20, BAD, true);
            self.gfx.text_c(&n.status, r.x + r.w / 2.0, r.y + 72.0, 14, TEXT, false);
            self.gfx.text_c("Пока вас нет, вашей державой управляет компьютер", r.x + r.w / 2.0, r.y + 96.0, 13, TEXT_DIM, false);
            if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 100.0, r.y + 120.0, 200.0, 34.0), "В главное меню", true) {
                fr.actions.push(Action::Request(Request::ToMenu));
            }
            return;
        }
        // большие окна на маленьком экране — уменьшаем, чтобы влезли целиком
        let modal = self.friendly_confirm.is_some() || self.show_tech || self.show_diplo || self.paused || self.handover.is_some() || st.is_over() || self.show_help || self.window != 0;
        if modal && compact() {
            if portrait() {
                // дерево — в две колонки по эпохам; остальные окна — узкие
                if self.show_tech && self.friendly_confirm.is_none() {
                    fit_ui(440.0, 1260.0);
                } else {
                    fit_ui(540.0, 900.0);
                }
            } else {
                fit_ui(1100.0, 720.0);
            }
        }
        if let Some(cmd) = &self.friendly_confirm {
            match cmd {
                Command::LaunchNuke { target, .. } => self.draw_nuke_confirm(st, *target, fr),
                _ if self.confirm_reason.is_some() => self.draw_war_confirm(st, cmd, fr),
                _ => self.draw_friendly_confirm(st, cmd, fr),
            }
            return;
        }
        if self.show_tech {
            self.draw_tech_tree(st, fr);
            self.draw_dropdown(fr);
            self.draw_tooltip(fr);
            return;
        }
        if self.show_diplo {
            self.draw_diplomacy(st, fr);
            return;
        }
        match self.window {
            1 => return self.draw_outliner(st, fr),
            2 => return self.draw_graphs(st, fr),
            3 => return self.draw_handbook(st, fr),
            4 => return self.draw_summary(fr),
            5 => return self.draw_chronicle(st, fr),
            _ => {}
        }
        if self.paused {
            self.draw_pause(fr);
        } else if let Some(p) = self.handover {
            self.draw_handover(st, p, fr);
        } else if st.is_over() {
            self.draw_victory(st, st.winner, fr);
        }
        if self.show_help {
            self.draw_help(fr);
        }
    }

    // ---------- «требует внимания» ----------

    /// Что требует внимания игрока: список-подсказка с переходом к объекту.
    fn attention_items(&self, st: &GameState) -> Vec<(String, Color, Action)> {
        let Some(v) = self.backend.viewer() else { return vec![] };
        let me = &st.players[v as usize];
        let mut out: Vec<(String, Color, Action)> = Vec::new();
        let at = |h: buildastrat_core::Hex| crate::view::hex_center(h);
        if me.research.is_none() && Tech::ALL.iter().any(|t| st.can_research(v, *t)) {
            out.push(("Не выбрано исследование".into(), SCIENCE, Action::Tech(true)));
        }
        let incoming = st.proposals.iter().any(|(_, to)| *to == v) || st.trades.keys().any(|k| k.ends_with(&format!("-{v}"))) || st.peace_offers.keys().any(|k| k.ends_with(&format!("-{v}"))) || st.pact_offers.iter().any(|(_, to)| *to == v);
        if incoming {
            out.push(("Вам сделали предложение — дипломатия".into(), ALLY, Action::Diplomacy(true)));
        }
        if let Some(e) = self.econ.as_ref().map(|e| &e.2) {
            let net = e.food_prod - e.food_need;
            if net < 0 && me.stock.food + net * 3 < 0 {
                out.push((format!("Скоро голод: еды на {} х.", (me.stock.food / -net).max(0)), BAD, Action::Tab(0)));
            }
            let mut idle: Vec<(&str, u32, buildastrat_core::Hex, &str)> = st
                .buildings
                .values()
                .filter(|b| b.owner == v && b.building == 0)
                .filter_map(|b| e.status.get(&b.id).filter(|s| !s.active).map(|s| (b.kind.def().name, b.id, b.hex, s.reason.unwrap_or("?"))))
                .collect();
            idle.sort_by_key(|x| x.1);
            let more = idle.len().saturating_sub(5);
            for (name, id, h, why) in idle.into_iter().take(5) {
                out.push((format!("{name}: {why}"), FUEL, Action::Focus(Selection::Building(id), at(h))));
            }
            if more > 0 {
                out.push((format!("…и ещё простаивающих зданий: {more}"), TEXT_DIM, Action::Dropdown(None)));
            }
        }
        // склады на пределе
        for c in st.cities_of(v) {
            let seat = st.seat_city(v) == Some(c.id);
            let (cap, stock) = if seat { (st.national_cap(v), me.stock) } else { (st.store_cap(v, c.id), c.store) };
            if buildastrat_core::defs::Material::ALL.iter().any(|m| stock.get(*m) * 10 >= cap * 9) {
                out.push((if seat { "Общий склад почти полон — постройте склад у столицы".into() } else { "Склад города почти полон — постройте склад".into() }, FUEL, Action::Focus(Selection::Building(c.id), at(c.hex))));
            }
            // рельсы до столицы есть, а поезда не ходят: нет вокзала
            if !seat && !st.trains_run(v, c.id) && st.link_path(v, c.hex, me.city_hall, true).is_some() {
                let at_seat = st.seat_city(v).is_some_and(|s| !st.has_station(v, s));
                let which = match (at_seat, !st.has_station(v, c.id)) {
                    (true, true) => "у города и у столицы",
                    (true, false) => "у столицы",
                    _ => "у города",
                };
                out.push((format!("Рельсы есть, но поезда не ходят: нужен ж/д вокзал {which}"), FUEL, Action::Focus(Selection::Building(c.id), at(c.hex))));
            }
            if !seat && st.city_link(v, c.id).is_none() {
                out.push(("Город без дороги в столицу — товары не вывозятся".into(), BAD, Action::Focus(Selection::Building(c.id), at(c.hex))));
            }
        }
        if !st.is_realtime() && self.my_turn_in(st) {
            let ready: Vec<&buildastrat_core::Unit> = st.units.values().filter(|u| u.owner == v && u.aboard.is_none() && u.moves > 0 && !u.attacked && u.moves == u.kind.def().moves).collect();
            if let Some(u) = ready.first() {
                out.push((format!("Юниты без приказа: {}", ready.len()), TEXT, Action::Focus(Selection::Unit(u.id), at(u.hex))));
            }
        }
        if st.victory.realistic {
            if me.will < 30 && !st.enemies_of(v).is_empty() {
                out.push((format!("Воля {}% — капитуляция близко, подумайте о мире", me.will), BAD, Action::Diplomacy(true)));
            }
            if let Some(h) = me.old_capital {
                out.push(("Мэрия разрушена — её можно восстановить".into(), GILT, Action::Focus(Selection::Tile(h), at(h))));
            }
            for (k, p) in &st.pacts {
                if let Some(u) = p.until {
                    if k.split('-').any(|x| x == v.to_string()) {
                        out.push((format!("Пакт денонсирован: истекает на ходу {u}"), BAD, Action::Diplomacy(true)));
                    }
                }
            }
        }
        out
    }

    fn draw_attention(&self, st: &GameState, fr: &mut Frame) {
        let items = self.attention_items(st);
        if items.is_empty() {
            return;
        }
        let label = format!("Требует внимания: {} {}", items.len(), if self.dropdown == Some((254, 4)) { "▴" } else { "▾" });
        let w = self.gfx.text_w(&label, 13, true) + 28.0;
        let r = Rect::new(uw() - w - 10.0, top_h() + 8.0, w, 30.0);
        fr.rects.push(r);
        let open = self.dropdown == Some((254, 4));
        if self.gfx.button_sized(r, &label, true, 13) {
            fr.actions.push(Action::Dropdown(if open { None } else { Some((254, 4)) }));
        }
        draw_circle(r.x + 4.0, r.y + 4.0, 5.0, if items.iter().any(|i| i.1 == BAD) { BAD } else { GILT });
        if open {
            fr.overlay = Some((r, items.into_iter().map(|(l, _, a)| (l, true, a)).collect()));
            self.draw_dropdown(fr);
        }
    }

    // ---------- верхняя панель ----------

    fn draw_top_bar(&self, st: &GameState, fr: &mut Frame) {
        let sw = uw();
        let th = top_h();
        let r = Rect::new(0.0, 0.0, sw, th);
        fr.rects.push(r);
        // фон заходит и под вырез камеры
        let ti = ui_top_inset();
        draw_rectangle(-200.0, -ti, sw + 400.0, th + ti, Color::new(0.04, 0.08, 0.13, 0.97));
        draw_rectangle(0.0, 0.0, sw, 17.0, Color::new(1.0, 1.0, 1.0, 0.03));
        draw_line(0.0, th, sw, th, 2.0, GILT_DIM);
        // в компактной раскладке правая группа — во второй строке
        let ry = if compact() { 32.0 } else { 0.0 };

        let Some(v) = self.backend.viewer() else { return };
        let p = &st.players[v as usize];
        let e = self.econ.as_ref().map(|e| &e.2);
        let mut x = if uw() < 640.0 { 8.0 } else { 14.0 };
        let y = 25.0;
        let mut item = |res: Res, main: String, extra: String, extra_col: Color, tip: &str| {
            let start = x;
            res_icon(res, vec2(x + 9.0, 19.0), 9.0);
            x += if uw() < 640.0 { 21.0 } else { 24.0 };
            self.gfx.text(&main, x, y, 17, TEXT, true);
            x += self.gfx.text_w(&main, 17, true) + 5.0;
            // узкий экран: без изменений за ход (они в подсказке по нажатию)
            let narrow = uw() < 640.0;
            if narrow {
                x -= 10.0;
            }
            if !extra.is_empty() && !narrow {
                self.gfx.text(&extra, x, y, 14, extra_col, false);
                x += self.gfx.text_w(&extra, 14, false);
            }
            x += if narrow { 10.0 } else { 22.0 };
            if Rect::new(start, 0.0, x - start, 38.0).contains(mouse()) {
                fr.tooltip = tip.lines().map(|l| (l.to_string(), TEXT)).collect();
            }
        };
        let col = |d: i64| if d >= 0 { GOOD } else { BAD };
        if let Some(e) = e {
            let md = e.money_delta();
            item(Res::Money, p.money.to_string(), format!("({})", signed(md)), col(md), &format!("Деньги\nДоход за год: +{}\nСодержание войск: −{}\n{}", e.income, e.upkeep, budget_note(st)));
            let fd = e.fuel_delta();
            item(Res::Fuel, p.fuel.to_string(), format!("({})", signed(fd)), col(fd), &format!("Топливо на складе\nНПЗ: +{}, ТЭС: −{}\nТехника тратит 1 за переход", e.fuel_prod, e.fuel_used));
            let fd = e.food_prod - e.food_need;
            let food = p.stock.food;
            let starving = food + fd < 0;
            let ftip = format!(
                "Продовольствие на складе\nФермы, промысел, города: +{}\nЕдят жители и войска: −{}{}",
                e.food_prod,
                e.food_need,
                if starving { "\nГОЛОД в конце хода: жители уйдут, войска ослабнут!" } else if fd < 0 { "\nЗапасы тают — постройте ферму или купите еду на рынке" } else { "" }
            );
            item(Res::Food, food.to_string(), format!("({})", signed(fd)), if starving { BAD } else { col(fd) }, &ftip);
            item(Res::Power, format!("{}/{}", e.power_used, e.power_prod), String::new(), TEXT, "Энергия: потребление / выработка\nРаспределяется по ЛЭП");
            if !compact() && (e.water_prod > 0 || e.water_used > 0) {
                item(Res::Water, format!("{}/{}", e.water_used, e.water_prod), String::new(), TEXT, "Вода: потребление / подача\nРаспределяется по водопроводу");
            }
            if !compact() && (e.crude_prod > 0 || e.crude_used > 0) {
                item(Res::Crude, format!("{}/{}", e.crude_used, e.crude_prod), String::new(), TEXT, "Сырая нефть: переработка / добыча\nИдёт по нефтепроводу");
            }
            let g = e.pop_growth;
            item(
                Res::Population,
                format!("{}/{}", e.population, e.pop_capacity),
                format!("({})", signed(g)),
                col(g),
                &format!(
                    "Население: жители / вместимость домов и городов\nНалоги: +{} в год (1 с жителя)\nРабочих нужно зданиям: {} (занято {})\nКаждый новый юнит — призыв жителей\nРост за год: {}",
                    e.taxes,
                    e.workers_needed,
                    e.workers_used,
                    signed(g)
                ),
            );
        }
        {
            let s = &p.stock;
            let md = |m| e.and_then(|e| e.materials.get(&m).copied()).unwrap_or(0);
            use buildastrat_core::defs::Material as M;
            let road = st.goods_in_transit(v);
            let road_total: i64 = M::ALL.iter().map(|m| road.get(*m)).sum();
            let tip = format!(
                "Общий склад державы (выпуск за год)\nСталь: {} ({})\nСнаряжение: {} ({})\nРуда: {} ({})\nУголь: {} ({})\nУран: {} ({})\nМест на складе: {} на товар\nВ пути из городов: {} ед.\nЗаводы городов кладут товар на местный склад;\nв столицу его везут грузовики и поезда",
                s.steel, signed(md(M::Steel)), s.equipment, signed(md(M::Equipment)), s.ore, signed(md(M::Ore)), s.coal, signed(md(M::Coal)), s.uranium, signed(md(M::Uranium)),
                st.national_cap(v), road_total
            );
            item(Res::Steel, format!("{} · {}", s.steel, s.equipment), format!("({}/{})", signed(md(M::Steel)), signed(md(M::Equipment))), TEXT_DIM, &tip);
        }
        if p.nukes > 0 || !p.assembling.is_empty() {
            let extra = if p.assembling.is_empty() { String::new() } else { format!("(+{} в сборке)", p.assembling.len()) };
            item(Res::Fuel, format!("☢ {}", p.nukes), extra, TEXT_DIM, "Ядерные ракеты на складе\nСборка занимает несколько ходов\nУдар: «Войска» → «Ядерный удар»");
        }
        drop(item);
        let left_end = x;

        // справа: ход и текущий игрок
        let cur = p;
        let help = Rect::new(sw - 40.0, 6.0 + ry, 30.0, 26.0);
        // на телефоне нет Esc: вместо справки — меню (пауза, сохранение, справка)
        if compact() {
            if self.gfx.button(help, "", true) {
                fr.actions.push(Action::Pause(true));
            }
            for k in 0..3 {
                draw_rectangle(help.x + 8.0, help.y + 7.0 + k as f32 * 5.5, help.w - 16.0, 2.5, TEXT);
            }
        } else if self.gfx.button(help, "?", true) {
            fr.actions.push(Action::Help);
        }
        // дипломатия (значок, если есть предложения нам)
        let incoming = st.proposals.iter().any(|(_, to)| *to == v)
            || st.trades.keys().any(|k| k.ends_with(&format!("-{v}")))
            || st.peace_offers.keys().any(|k| k.ends_with(&format!("-{v}")))
            || st.pact_offers.iter().any(|(_, to)| *to == v);
        let dr = Rect::new(sw - 172.0, 6.0 + ry, 124.0, 26.0);
        if self.gfx.button(dr, "Дипломатия", true) {
            fr.actions.push(Action::Diplomacy(true));
        }
        if incoming {
            draw_circle(dr.x + dr.w - 4.0, dr.y + 4.0, 6.0, ALLY);
        }
        // исследование (как в Civ VI — текущая технология и сколько ходов)
        let sci = e.map_or(0, |e| e.science);
        let (label, frac) = match p.research {
            Some(t) => {
                let d = t.def();
                let cost = st.research_cost(v, t);
                let left = (cost - p.science).max(0);
                let turns = if sci > 0 { (left + sci - 1) / sci } else { 99 };
                (format!("{} · {} х.", d.name, turns), p.science as f32 / cost as f32)
            }
            None => ("Выберите исследование".to_string(), 0.0),
        };
        // не влезает рядом с ресурсами — короче, только ходы
        // справа ещё нужно место под дату и имя игрока
        let right = self.gfx.text_w(&p.name, 16, true) + 50.0 + self.gfx.text_w(&st.date(), 16, true);
        let label = if !compact() && dr.x - self.gfx.text_w(&label, 13, true) - 54.0 - right < left_end {
            match p.research {
                Some(_) => label.rsplit(" · ").next().unwrap_or("").to_string(),
                None => "Наука".to_string(),
            }
        } else {
            label
        };
        let rw = self.gfx.text_w(&label, 13, true) + 46.0;
        let rr = Rect::new(dr.x - rw - 8.0, 5.0 + ry, rw, 28.0);
        let hov = rr.contains(mouse());
        draw_rectangle(rr.x, rr.y, rr.w, rr.h, if hov { PANEL_HI } else { Color::new(0.05, 0.12, 0.2, 1.0) });
        draw_rectangle(rr.x, rr.y + rr.h - 3.0, rr.w * frac.clamp(0.0, 1.0), 3.0, SCIENCE);
        draw_rectangle_lines(rr.x, rr.y, rr.w, rr.h, 1.0, if p.research.is_none() { SCIENCE } else { GILT_DIM });
        res_icon(Res::Science, vec2(rr.x + 15.0, rr.y + 14.0), 9.0);
        self.gfx.text(&label, rr.x + 30.0, rr.y + 19.0, 13, if p.research.is_none() { SCIENCE } else { TEXT }, true);
        if hov {
            fr.tooltip = vec![("Исследования".into(), SCIENCE), (format!("Наука: +{sci} в год (НИИ, города)"), TEXT), ("Нажмите, чтобы открыть дерево технологий".into(), TEXT_DIM)];
            if left_click() {
                fr.actions.push(Action::Tech(true));
            }
        }
        let t = format!("ХОД {} · {}", st.turn, st.date());
        let mut rx = rr.x - 14.0;
        // узкий экран: «ход / игрок» не влезает — пропускаем (видно в паузе)
        let lim = if compact() { 4.0 } else { left_end + 8.0 };
        let t = if rx - self.gfx.text_w(&cur.name, 16, true) - 36.0 - self.gfx.text_w(&t, 16, true) < lim { st.date() } else { t };
        if rx - self.gfx.text_w(&cur.name, 16, true) - 36.0 - self.gfx.text_w(&t, 16, true) < lim {
            return;
        }
        let nw = self.gfx.text_w(&cur.name, 16, true);
        rx -= nw;
        self.gfx.text(&cur.name, rx, y + ry, 16, rgb(cur.color), true);
        rx -= 20.0;
        draw_rectangle(rx, 12.0 + ry, 12.0, 12.0, rgb(cur.color));
        draw_rectangle_lines(rx, 12.0 + ry, 12.0, 12.0, 1.0, GILT);
        rx -= 16.0 + self.gfx.text_w(&t, 16, true);
        self.gfx.text(&t, rx, y + ry, 16, GILT, true);
        // воля к сопротивлению и столица (реалистичные правила)
        if st.victory.realistic && !compact() && left_end + self.gfx.text_w("Воля 100% !", 15, true) + 30.0 < rx {
            let will = p.will;
            let wc = if will >= 60 { GOOD } else if will >= 30 { GILT } else { BAD };
            let cap = if p.temp_since.is_some() { " !" } else { "" };
            let label = format!("Воля {will}%{cap}");
            let mut x = left_end;
            let start = x;
            draw_rectangle(x, 11.0, 4.0, 16.0, alpha(wc, 0.9));
            draw_triangle(vec2(x + 4.0, 11.0), vec2(x + 15.0, 15.0), vec2(x + 4.0, 19.0), wc);
            x += 20.0;
            self.gfx.text(&label, x, y, 15, wc, true);
            x += self.gfx.text_w(&label, 15, true) + 18.0;
            if Rect::new(start, 0.0, x - start, 38.0).contains(mouse()) {
                let mut tip = vec![
                    (format!("Воля к сопротивлению: {will}%"), wc),
                    ("На нуле держава капитулирует: города и постройки уходят победителю.".to_string(), TEXT),
                    ("Падает: потеря мэрии −35, города −15, отряда −2, голод −5,".to_string(), TEXT_DIM),
                    ("ядерный удар −20, оккупация, нехватка снаряжения, усталость от войны.".to_string(), TEXT_DIM),
                    ("Растёт: победы в бою, мирное время (+3 в год), низкие налоги.".to_string(), TEXT_DIM),
                ];
                if p.temp_since.is_some() && !st.building_at(p.city_hall, 0).is_some_and(|b| b.owner == v && b.kind.is_city()) {
                    tip.push(("Правительство в изгнании: городов нет, воюют партизаны. Колонисты могут основать новую столицу.".into(), BAD));
                } else if let Some(since) = p.temp_since {
                    tip.push((format!("Столица временная с хода {since}: постоянной станет через {} х. или после восстановления мэрии", (since + buildastrat_core::war::TEMP_CAPITAL_TURNS).saturating_sub(st.turn)), GILT));
                }
                fr.tooltip = tip;
            }
        }

    }

    // ---------- магазин (слева снизу) ----------

    fn draw_shop(&self, st: &GameState, fr: &mut Frame) {
        let Some(v) = self.backend.viewer() else { return };
        let my_turn = self.my_turn_in(st);
        let money = st.players[v as usize].money;
        enum Item {
            B(BuildingKind),
            I(Infra),
            Dozer,
            U(UnitKind),
            NukeBuy,
            NukeStrike,
            /// Подзаголовок группы.
            Head(&'static str),
            /// Мировой рынок: строка материала.
            Market(buildastrat_core::defs::Material),
        }
        use BuildingKind as B;
        let me = &st.players[v as usize];
        let bs = |ks: &[BuildingKind]| ks.iter().map(|k| Item::B(*k)).collect::<Vec<_>>();
        let items: Vec<Item> = match self.shop_tab {
            0 => {
                let mut v = vec![Item::Head("Жильё")];
                v.extend(bs(&[B::Barracks, B::Housing, B::PanelBlock, B::Skyscraper]));
                v.push(Item::Head("Услуги и наука"));
                v.extend(bs(&[B::Office, B::ResearchLab, B::University]));
                v.push(Item::Head("Продовольствие"));
                v.extend(bs(&[B::Farm, B::Fishery]));
                v
            }
            1 => {
                let mut v = vec![Item::Head("Без топлива")];
                v.extend(bs(&[B::HydroPlant, B::HydroDam, B::SolarPlant, B::WindPlant]));
                v.push(Item::Head("На топливе"));
                v.extend(bs(&[B::CoalPlant, B::Chp, B::PowerPlant, B::NuclearPlant]));
                v
            }
            2 => {
                let mut v = vec![Item::Head("Добыча и заводы")];
                v.extend(bs(&[B::Mine, B::SteelMill, B::MilitaryFactory, B::OilWell, B::Refinery, B::WaterPump]));
                v.push(Item::Head("Логистика"));
                v.extend(bs(&[B::Warehouse, B::RailStation]));
                v
            }
            3 => {
                let mut v = vec![Item::Head("Армия")];
                v.extend(bs(&[B::MilitaryBase, B::SupplyDepot, B::Bunker]));
                v.push(Item::Head("Авиация и ПВО"));
                v.extend(bs(&[B::Airfield, B::AirDefense]));
                v.push(Item::Head("Верфи и порты"));
                v.extend(bs(&[B::Shipyard, B::Port, B::CoastalBattery]));
                v.push(Item::Head("Ракеты"));
                v.extend(bs(&[B::MissileSilo, B::Abm]));
                v
            }
            4 => {
                let mut v = vec![Item::Head("Сухопутные")];
                v.extend(UnitKind::SHOP.iter().filter(|k| !k.def().naval && !k.def().air).map(|k| Item::U(*k)));
                v.push(Item::Head("Авиация (на аэродроме)"));
                v.extend(UnitKind::SHOP.iter().filter(|k| k.def().air).map(|k| Item::U(*k)));
                v.push(Item::Head("Флот"));
                v.extend(UnitKind::SHOP.iter().filter(|k| k.def().naval).map(|k| Item::U(*k)));
                if me.knows(Tech::NuclearWeapons) {
                    v.push(Item::Head("Ядерное оружие"));
                    v.push(Item::NukeBuy);
                    v.push(Item::NukeStrike);
                }
                v
            }
            5 => {
                let mut v = vec![Item::Head("Коммуникации")];
                v.extend(Infra::ALL.iter().map(|k| Item::I(*k)));
                v.push(Item::Dozer);
                v
            }
            _ => {
                let mut v = vec![Item::Head("Мировой рынок · сделки по 10")];
                v.extend(buildastrat_core::defs::Material::ALL.iter().map(|m| Item::Market(*m)));
                v
            }
        };
        // чего ещё не изучено
        let locked = |it: &Item| -> Option<Tech> {
            let t = match it {
                Item::B(k) => k.def().tech,
                Item::I(k) => Some(k.tech()),
                Item::U(k) => k.def().tech,
                _ => None,
            };
            t.filter(|t| !me.knows(*t))
        };
        // разделы сворачиваются: по щелчку на заголовке, а если всё не влезает —
        // все, кроме первого, свёрнуты сами (щелчок раскрывает)
        let avail_h = if compact() { Self::compact_bottom() - top_h() - 8.0 } else { uh() - top_h() - 20.0 } - 108.0;
        let all_rows = items.iter().filter(|i| !matches!(i, Item::Head(_))).count();
        let n_heads = items.len() - all_rows;
        let crowded = all_rows as f32 * 30.0 + n_heads as f32 * 22.0 > avail_h;
        let mut first = true;
        let mut hide = false;
        let mut shown: Vec<(Item, bool)> = Vec::new();
        for it in items {
            if let Item::Head(t) = it {
                let default = crowded && !first;
                first = false;
                hide = default != self.collapsed.contains(t);
                shown.push((it, hide));
            } else if !hide {
                shown.push((it, false));
            }
        }
        let items: Vec<Item> = shown.iter().map(|(i, _)| match i {
            Item::B(k) => Item::B(*k),
            Item::I(k) => Item::I(*k),
            Item::Dozer => Item::Dozer,
            Item::U(k) => Item::U(*k),
            Item::NukeBuy => Item::NukeBuy,
            Item::NukeStrike => Item::NukeStrike,
            Item::Head(t) => Item::Head(t),
            Item::Market(m) => Item::Market(*m),
        }).collect();
        let folded: Vec<bool> = shown.iter().map(|(_, h)| *h).collect();
        let rows = items.iter().filter(|i| !matches!(i, Item::Head(_))).count();
        let heads = items.len() - rows;
        let row_h: f32 = if rows > 9 { 35.0 } else { 42.0 };
        let head_h = 22.0;
        let w = 330.0_f32.min(uw() - 20.0);
        let top = 108.0;
        let (bottom, avail) = if compact() { (Self::compact_bottom(), Self::compact_bottom() - top_h() - 8.0) } else { (uh() - 10.0, uh() - top_h() - 20.0) };
        // не влезает по высоте — ужимаем строки
        let row_h = row_h.min(((avail - top - head_h * heads as f32 - 8.0) / rows as f32).max(26.0));
        let h = top + row_h * rows as f32 + head_h * heads as f32 + 8.0;
        let r = Rect::new(10.0, bottom - h, w, h);
        fr.rects.push(r);
        panel(r);
        self.gfx.text("МАГАЗИН", r.x + 14.0, r.y + 26.0, 18, GILT, true);
        if !my_turn {
            self.gfx.text("не ваш ход", r.x + w - 14.0 - self.gfx.text_w("не ваш ход", 13, false), r.y + 25.0, 13, TEXT_DIM, false);
        }
        // здания — по группам, плюс войска и сети; два ряда вкладок
        let tabs = ["Город", "Энергия", "Сырьё", "Военное", "Войска", "Сети", "Рынок"];
        let tw = (w - 28.0) / 4.0;
        for (i, t) in tabs.iter().enumerate() {
            let tr = Rect::new(r.x + 14.0 + (i % 4) as f32 * tw, r.y + 38.0 + (i / 4) as f32 * 32.0, tw - 4.0, 28.0);
            let act = i == self.shop_tab;
            let hov = tr.contains(mouse());
            draw_rectangle(tr.x, tr.y, tr.w, tr.h, if act { Color::new(0.20, 0.30, 0.42, 1.0) } else if hov { PANEL_HI } else { Color::new(0.07, 0.13, 0.2, 1.0) });
            draw_rectangle_lines(tr.x, tr.y, tr.w, tr.h, 1.5, if act { GILT } else { GILT_DIM });
            self.gfx.text_c(t, tr.x + tr.w / 2.0, tr.y + tr.h / 2.0, 13, if act { GILT } else { TEXT }, true);
            if clicked(tr) {
                fr.actions.push(Action::Tab(i));
            }
        }
        let mut y = r.y + top;
        for (idx, it) in items.iter().enumerate() {
            if let Item::Head(title) = it {
                let fold = folded[idx];
                let label = format!("{} {title}", if fold { "▸" } else { "▾" });
                let hr = Rect::new(r.x + 10.0, y, w - 20.0, head_h);
                let hov = hr.contains(mouse());
                self.gfx.text(&label, r.x + 14.0, y + 16.0, 13, if hov { GILT } else { GILT_DIM }, true);
                draw_line(r.x + 20.0 + self.gfx.text_w(&label, 13, true), y + 11.0, r.x + w - 14.0, y + 11.0, 1.0, alpha(GILT_DIM, 0.5));
                if clicked(hr) {
                    fr.actions.push(Action::Collapse(title));
                }
                y += head_h;
                continue;
            }
            let rr = Rect::new(r.x + 10.0, y, w - 20.0, row_h - 4.0);
            y += row_h;
            if let Item::Market(m) = it {
                // строка рынка: склад и две кнопки
                let m = *m;
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, Color::new(0.07, 0.12, 0.19, 1.0));
                let buy = st.market_deal(m, 10).0;
                let sell = st.market_deal(m, -10).0.max(1);
                let lvl = st.market_level(m);
                let name = if m == buildastrat_core::defs::Material::Food { "Еда" } else { m.name() };
                self.gfx.text(&format!("{name} · {}", me.stock.get(m)), rr.x + 10.0, rr.y + rr.h / 2.0 - 2.0, 14, TEXT, true);
                let trend = if lvl > 104 { format!(" · цены {lvl}% ↑") } else if lvl < 96 { format!(" · цены {lvl}% ↓") } else { String::new() };
                self.gfx.text(&format!("10 шт: купить {buy}, продать {sell}{trend}"), rr.x + 10.0, rr.y + rr.h / 2.0 + 12.0, 11, if lvl > 104 { BAD } else if lvl < 96 { GOOD } else { TEXT_DIM }, false);
                let bw = 50.0;
                let b1 = Rect::new(rr.x + rr.w - bw * 2.0 - 6.0, rr.y + 3.0, bw, rr.h - 6.0);
                let b2 = Rect::new(rr.x + rr.w - bw - 2.0, rr.y + 3.0, bw, rr.h - 6.0);
                let can_buy = my_turn && st.check_market(v, m, 10).is_ok();
                let can_sell = my_turn && st.check_market(v, m, -10).is_ok();
                if self.gfx.button(b1, "+10", can_buy) {
                    fr.actions.push(Action::Cmd(Command::Market { material: m, amount: 10 }));
                }
                if self.gfx.button(b2, "−10", can_sell) {
                    fr.actions.push(Action::Cmd(Command::Market { material: m, amount: -10 }));
                }
                if rr.contains(mouse()) {
                    fr.tooltip = vec![
                        (format!("{} на мировом рынке", m.name()), GILT),
                        (format!("Купить 10 — {buy} денег, продать 10 — {sell} денег"), TEXT),
                        (format!("Цены сейчас: {}% от обычных", lvl), TEXT),
                        ("Живой рынок: крупная покупка поднимает цену, распродажа роняет;".into(), TEXT_DIM),
                        ("за несколько ходов цены возвращаются к обычным.".into(), TEXT_DIM),
                        ("Рынок покупает дешевле, чем продаёт. Сделка выполняется вместе с ходом.".into(), TEXT_DIM),
                    ];
                }
                continue;
            }
            let (tool, name, cost, tip): (Tool, &str, i64, Vec<(String, Color)>) = match it {
                Item::Head(_) | Item::Market(_) => unreachable!(),
                Item::B(k) => {
                    let d = k.def();
                    let mut tip = vec![(d.name.to_string(), GILT)];
                    tip.extend(self.gfx.wrap(d.desc, 14, 300.0).into_iter().map(|l| (l, TEXT)));
                    let turns = st.construction_turns(*k);
                    tip.push((format!("Стройка: {turns} ход. (≈{} мес.)", turns as u32 * st.months as u32), COIN));
                    if let Some(v) = self.backend.viewer() {
                        let (busy, crews) = (st.under_construction(v), st.crews(v));
                        tip.push((format!("Стройбригады: занято {busy} из {crews}"), if busy >= crews { BAD } else { TEXT_DIM }));
                    }
                    for (res, val) in building_io(d) {
                        tip.push((format!("  {} {}", signed(val), res_name(res)), if val >= 0 { GOOD } else { BAD }));
                    }
                    match d.req {
                        Requirement::NearWater => tip.push(("Требует: водоём рядом".into(), WATER)),
                        Requirement::OnOil => tip.push(("Требует: месторождение нефти".into(), FUEL)),
                        Requirement::OnDeposit => tip.push(("Требует: залежь (железо, уголь, уран)".into(), TEXT)),
                        Requirement::Coastal => tip.push(("Требует: побережье моря".into(), WATER)),
                        Requirement::Fertile => tip.push(("Требует: равнина или река".into(), GOOD)),
                        Requirement::River => tip.push(("Требует: река в клетке".into(), WATER)),
                        Requirement::Windy => tip.push(("Требует: холмы или побережье".into(), TEXT)),
                        Requirement::Downtown => tip.push(("Требует: центр города — рядом с мэрией или городом".into(), GILT)),
                        Requirement::OnRail => tip.push(("Требует: железная дорога в клетке".into(), TEXT)),
                        Requirement::None => {}
                    }
                    if d.workers > 0 {
                        tip.push((format!("Рабочих: {}", d.workers), TEXT));
                    }
                    for (m, v) in d.io {
                        tip.push((format!("  {} {} в год", signed(*v), m.name().to_lowercase()), if *v >= 0 { GOOD } else { BAD }));
                    }
                    if d.steel > 0 {
                        tip.push((format!("Стоимость: {} денег + {} стали", d.cost, d.steel), TEXT));
                    }
                    tip.push(("Нужна дорога до города".into(), TEXT_DIM));
                    (Tool::Build(*k), d.name, d.cost, tip)
                }
                Item::I(k) => {
                    let mut tip = vec![(k.name().to_string(), GILT)];
                    tip.extend(self.gfx.wrap(k.desc(), 14, 300.0).into_iter().map(|l| (l, TEXT)));
                    if k.steel() > 0 {
                        tip.push((format!("Стоимость клетки: {} денег + {} стали", k.cost(), k.steel()), TEXT));
                    }
                    tip.push(("Зажмите ЛКМ и ведите, чтобы прокладывать".into(), TEXT_DIM));
                    (Tool::Infra(*k), k.name(), k.cost(), tip)
                }
                Item::Dozer => (Tool::Bulldozer, "Бульдозер", 0, vec![("Бульдозер".into(), GILT), ("Убирает ваши сети в клетке (кроме дороги у города).".into(), TEXT)]),
                Item::NukeBuy => (
                    Tool::Nuke,
                    "Собрать ракету",
                    buildastrat_core::state::NUKE_COST,
                    vec![
                        ("Ядерная ракета".into(), GILT),
                        (
                            format!(
                                "{} денег, {} топлива, {} урана, {} стали; нужна работающая шахта",
                                buildastrat_core::state::NUKE_COST,
                                buildastrat_core::state::NUKE_FUEL,
                                buildastrat_core::state::NUKE_URANIUM,
                                buildastrat_core::state::NUKE_STEEL
                            ),
                            TEXT,
                        ),
                        (format!("Сборка — {} хода", buildastrat_core::state::NUKE_ASSEMBLY), TEXT),
                        (format!("На складе: {}, в сборке: {}", me.nukes, me.assembling.len()), TEXT_DIM),
                        ("Удар по державе с ракетами — ответный удар по вашей столице".into(), BAD),
                    ],
                ),
                Item::NukeStrike => (
                    Tool::Nuke,
                    "Ядерный удар",
                    0,
                    vec![
                        ("Ядерный удар".into(), BAD),
                        (format!("Цель в радиусе {} клеток от шахты, разведанная", buildastrat_core::state::NUKE_RANGE), TEXT),
                        ("Уничтожает войска и постройки в радиусе 1, заражает землю".into(), TEXT),
                        ("Всегда с подтверждением".into(), TEXT_DIM),
                    ],
                ),
                Item::U(k) => {
                    let d = k.def();
                    let mut tip = vec![(d.name.to_string(), GILT)];
                    tip.extend(self.gfx.wrap(d.desc, 14, 300.0).into_iter().map(|l| (l, TEXT)));
                    tip.push((format!("ОЗ {}  Атака {}  Бронебойность {}  Защита {}  Дальность {}", d.hp, d.atk, d.pierce, d.def, d.range), TEXT));
                    if d.armored {
                        tip.push(("Бронированный: пехота его почти не пробивает; в лесу, холмах и городе слабее".into(), TEXT_DIM));
                    }
                    tip.push((format!("Ход {}  Содержание {}$/год", fmt_moves(d.moves), d.upkeep), TEXT));
                    let place = if d.air {
                        "Покупается на своём аэродроме (щёлкните по нему)"
                    } else if d.naval {
                        "Спускается на воду у верфи"
                    } else if d.needs_base {
                        "Ставится рядом с военной базой"
                    } else {
                        "Ставится рядом с мэрией или базой"
                    };
                    tip.push((place.into(), TEXT_DIM));
                    let price = st.unit_cost(v, *k);
                    if price > d.cost {
                        tip.push((format!("Новая модель: первые ходы дороже ({price} вместо {})", d.cost), FUEL));
                    }
                    (Tool::Unit(*k), d.name, price, tip)
                }
            };
            let active = self.tool == Some(tool) && !matches!(it, Item::NukeBuy);
            let hov = rr.contains(mouse());
            let lock = locked(it);
            draw_rectangle(rr.x, rr.y, rr.w, rr.h, if active { Color::new(0.25, 0.22, 0.12, 1.0) } else if hov { PANEL_HI } else { Color::new(0.07, 0.12, 0.19, 1.0) });
            draw_rectangle_lines(rr.x, rr.y, rr.w, rr.h, if active { 2.0 } else { 1.0 }, if active { GILT } else { alpha(GILT_DIM, 0.6) });
            // иконка
            let ic = vec2(rr.x + 20.0, rr.y + rr.h / 2.0);
            draw_rectangle(ic.x - 16.0, ic.y - 16.0, 32.0, 32.0, Color::from_rgba(225, 220, 204, 255));
            match it {
                Item::Market(_) => {}
                Item::B(k) => building_icon(*k, ic, 13.0),
                Item::I(k) => {
                    let lane = [ic - vec2(14.0, 0.0), ic + vec2(14.0, 0.0)];
                    let (c1, c2, t) = match k {
                        Infra::Road => (Color::from_rgba(60, 58, 55, 255), Color::from_rgba(230, 220, 160, 255), 10.0),
                        Infra::PowerLine => (Color::from_rgba(50, 50, 50, 255), POWER, 3.0),
                        Infra::WaterPipe => (Color::from_rgba(25, 55, 110, 255), WATER, 7.0),
                        Infra::OilPipe => (Color::from_rgba(120, 70, 30, 255), CRUDE, 7.0),
                        Infra::Rail => (Color::from_rgba(95, 70, 45, 255), Color::from_rgba(60, 60, 66, 255), 8.0),
                    };
                    draw_line(lane[0].x, lane[0].y, lane[1].x, lane[1].y, t, c1);
                    draw_line(lane[0].x, lane[0].y, lane[1].x, lane[1].y, (t * 0.4).max(1.0), c2);
                    if *k == Infra::PowerLine {
                        bolt(ic + vec2(0.0, -7.0), 5.0, POWER);
                    }
                }
                Item::Dozer => {
                    draw_rectangle(ic.x - 12.0, ic.y - 2.0, 18.0, 10.0, FUEL);
                    draw_rectangle(ic.x - 6.0, ic.y - 9.0, 8.0, 7.0, FUEL);
                    draw_rectangle(ic.x + 7.0, ic.y - 4.0, 4.0, 14.0, Color::from_rgba(80, 80, 80, 255));
                    draw_circle(ic.x - 8.0, ic.y + 10.0, 3.5, CRUDE);
                    draw_circle(ic.x + 2.0, ic.y + 10.0, 3.5, CRUDE);
                }
                Item::U(k) => {
                    draw_circle(ic.x, ic.y, 14.0, rgb(st.players[v as usize].color));
                    unit_icon(*k, ic, 10.0, WHITE);
                }
                Item::NukeBuy | Item::NukeStrike => trefoil(ic, 13.0, Color::new(0.95, 0.85, 0.1, 1.0), Color::new(0.1, 0.1, 0.1, 1.0)),
                Item::Head(_) => {}
            }
            let compact = row_h < 40.0;
            let (ny, sy) = if compact { (rr.y + 14.0, rr.y + 27.0) } else { (rr.y + 17.0, rr.y + 32.0) };
            self.gfx.text_fit(name, rr.x + 44.0, ny, if compact { 14 } else { 15 }, rr.w - 50.0 - if lock.is_some() { 0.0 } else { 70.0 }, if lock.is_some() { TEXT_DIM } else { TEXT }, true);
            if let Some(t) = lock {
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, Color::new(0.0, 0.0, 0.0, 0.35));
                self.gfx.text_fit(&format!("нужно: {} ({})", t.def().name, t.def().year), rr.x + 44.0, sy, 11, rr.w - 50.0, SCIENCE, false);
                if hov {
                    let mut tip = tip;
                    tip.insert(1, (format!("Откроется исследованием «{}»", t.def().name), SCIENCE));
                    fr.tooltip = tip;
                }
                continue;
            }
            match it {
                Item::B(k) => {
                    let w = self.stat_row(rr.x + 44.0, sy + 1.0, &building_io(k.def()), if compact { 11 } else { 12 });
                    if k.def().workers > 0 {
                        res_icon(Res::Population, vec2(rr.x + 50.0 + w, sy - 3.0), 5.0);
                        self.gfx.text(&format!("{}", k.def().workers), rr.x + 58.0 + w, sy + 1.0, 11, TEXT_DIM, true);
                    }
                }
                Item::U(k) => {
                    let d = k.def();
                    let mat = if d.steel > 0 { format!("{} стали", d.steel) } else { format!("{} снар.", d.equipment) };
                    self.gfx.text(&format!("Атк {} · Защ {} · Ход {} · {} чел. · {mat}", d.atk, d.def, fmt_moves(d.moves), d.recruits), rr.x + 44.0, sy, 11, TEXT_DIM, false);
                }
                Item::NukeBuy => self.gfx.text(&format!("на складе: {} · в сборке: {}", me.nukes, me.assembling.len()), rr.x + 44.0, sy, 11, TEXT_DIM, false),
                Item::NukeStrike => self.gfx.text("выбрать цель на карте", rr.x + 44.0, sy, 11, TEXT_DIM, false),
                _ => self.gfx.text("клетка", rr.x + 44.0, sy, 11, TEXT_DIM, false),
            }
            if cost > 0 {
                let ct = cost.to_string();
                let cw = self.gfx.text_w(&ct, 16, true);
                res_icon(Res::Money, vec2(rr.x + rr.w - cw - 22.0, rr.y + rr.h / 2.0), 7.0);
                self.gfx.text(&ct, rr.x + rr.w - cw - 8.0, rr.y + rr.h / 2.0 + 6.0, 16, if money >= cost { COIN } else { BAD }, true);
            }
            if hov {
                fr.tooltip = tip;
                if left_click() {
                    if matches!(it, Item::NukeBuy) {
                        fr.actions.push(Action::Cmd(Command::BuyNuke));
                    } else {
                        fr.actions.push(Action::Tool(if active { None } else { Some(tool) }));
                    }
                }
            }
        }
    }

    fn my_turn_in(&self, st: &GameState) -> bool {
        self.backend.viewer().is_some_and(|v| st.is_turn_of(v)) && self.handover.is_none()
    }

    // ---------- миникарта + кнопка хода (справа снизу) ----------

    pub fn minimap_rect() -> Rect {
        if compact() {
            let w = 200.0_f32.min(uw() * 0.5);
            return Rect::new(uw() - w - 10.0, Self::compact_bottom() - 140.0, w, 140.0);
        }
        Rect::new(uw() - 270.0, uh() - 190.0, 260.0, 180.0)
    }

    /// Компактная раскладка: нижняя граница панелей над нижней строкой кнопок.
    fn compact_bottom() -> f32 {
        uh() - 68.0
    }

    /// Кнопка хода: центр и радиус.
    fn end_turn_anchor() -> (Vec2, f32) {
        if compact() {
            let rad = 27.0;
            return (vec2(uw() - 14.0 - rad, uh() - 8.0 - rad - 2.0), rad);
        }
        let mm = Self::minimap_rect();
        let rad = 46.0;
        (vec2(uw() - 18.0 - rad, mm.y - 14.0 - rad), rad)
    }

    /// Нижняя строка телефона: «Магазин» и «Карта».
    fn draw_compact_bar(&self, fr: &mut Frame) {
        let y = uh() - 56.0;
        let shop = Rect::new(10.0, y, 96.0, 46.0);
        let map = Rect::new(112.0, y, 76.0, 46.0);
        for (r, label, on, act) in [(shop, "Магазин", self.shop_open, Action::ToggleShop), (map, "Карта", self.mm_open, Action::ToggleMap)] {
            fr.rects.push(r);
            draw_rectangle(r.x, r.y, r.w, r.h, if on { Color::new(0.20, 0.30, 0.42, 1.0) } else { PANEL });
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, if on { GILT } else { GILT_DIM });
            self.gfx.text_c(label, r.x + r.w / 2.0, r.y + r.h / 2.0, 15, if on { GILT } else { TEXT }, true);
            if clicked(r) {
                fr.actions.push(act);
            }
        }
    }

    fn draw_minimap(&self, st: &GameState, fr: &mut Frame) {
        let r = Self::minimap_rect();
        fr.rects.push(r);
        panel(r);
        let inner = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 16.0);
        let span = self.world_max - self.world_min;
        let scale = (inner.w / span.x).min(inner.h / span.y);
        let off = vec2(inner.x, inner.y) + (vec2(inner.w, inner.h) - span * scale) * 0.5;
        let to_mm = |p: Vec2| off + (p - self.world_min) * scale;
        draw_rectangle(inner.x, inner.y, inner.w, inner.h, OCEAN);
        let viewer = self.backend.viewer();
        {
            let mut mc = self.mini_cache.borrow_mut();
            mc.ensure(st, viewer, |i| {
                let t = &st.map.tiles[i];
                let fs = self.fog_state(st, i);
                let mut col = terrain_color(t.terrain);
                // клетки с постройками — цветом владельца
                if let Some(o) = t.slots.iter().find_map(|sl| if let Slot::Building(b) = sl { st.buildings.get(b).map(|b| b.owner) } else { None }) {
                    col = mix(col, rgb(st.players[o as usize].color), 0.6);
                }
                if fs == 0 {
                    Color::new(0.09, 0.11, 0.14, 1.0)
                } else if fs == 1 {
                    shade(col, 0.6)
                } else {
                    col
                }
            });
            mc.draw(self.world_min, scale, off);
        }
        for u in st.units.values().filter(|u| Some(u.owner) == viewer || st.map.index(u.hex).is_some_and(|i| self.fog_state(st, i) == 2)) {
            let c = to_mm(hex_center(u.hex));
            draw_circle(c.x, c.y, 2.2, WHITE);
            draw_circle(c.x, c.y, 1.5, rgb(st.players[u.owner as usize].color));
        }
        for b in st.buildings.values().filter(|b| b.kind == BuildingKind::CityHall && st.map.index(b.hex).is_some_and(|i| self.fog_state(st, i) > 0)) {
            star(to_mm(hex_center(b.hex)), 6.0, GILT);
        }
        if self.view.flat {
            let a = to_mm(self.view.s2w(vec2(0.0, 0.0))).max(vec2(inner.x, inner.y));
            let b = to_mm(self.view.s2w(vec2(screen_width(), screen_height()))).min(vec2(inner.x + inner.w, inner.y + inner.h));
            if b.x > a.x && b.y > a.y {
                draw_rectangle_lines(a.x, a.y, b.x - a.x, b.y - a.y, 1.5, WHITE);
            }
        } else {
            // в перспективе видимая область — трапеция (дальний край шире)
            let lo = vec2(inner.x, inner.y);
            let hi = vec2(inner.x + inner.w, inner.y + inner.h);
            let q = self.view.ground_quad().map(|p| to_mm(p).clamp(lo, hi));
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                draw_line(a.x, a.y, b.x, b.y, 1.5, WHITE);
            }
        }
        if inner.contains(mouse()) && is_mouse_button_down(MouseButton::Left) {
            fr.actions.push(Action::LookAt(self.world_min + (mouse() - off) / scale));
        }
    }

    /// Реальное время: вместо кнопки хода — таймер цикла экономики и скорость.
    fn draw_rt_clock(&self, st: &GameState, fr: &mut Frame) {
        let (c, rad) = Self::end_turn_anchor();
        let f = (st.clock / buildastrat_core::rts::ROUND_SECS).clamp(0.0, 1.0);
        let left = (buildastrat_core::rts::ROUND_SECS - st.clock).max(0.0);
        // на телефоне — без плашки; кнопки скорости слева от таймера
        let banner = if compact() {
            Rect::new(c.x - rad - 4.0 * 44.0 - 6.0, c.y - 18.0 + 36.0, 4.0 * 44.0, 0.0)
        } else {
            Rect::new(c.x - rad - 250.0 + 14.0, c.y - 22.0, 250.0, 44.0)
        };
        fr.rects.push(Rect::new(c.x - rad, c.y - rad, rad * 2.0, rad * 2.0));
        if !compact() {
            fr.rects.push(banner);
            draw_rectangle(banner.x, banner.y, banner.w, banner.h, PANEL);
            draw_rectangle_lines(banner.x, banner.y, banner.w, banner.h, 1.5, GILT_DIM);
            self.gfx.text(&format!("ЦИКЛ {} · RTS", st.turn), banner.x + 14.0, banner.y + 20.0, 14, GILT, true);
            self.gfx.text(&format!("доход и исследования через {left:.0} с"), banner.x + 14.0, banner.y + 36.0, 12, TEXT_DIM, false);
        }
        draw_circle(c.x, c.y, rad + 4.0, Color::new(0.03, 0.06, 0.1, 1.0));
        draw_circle(c.x, c.y, rad - 3.0, Color::new(0.10, 0.2, 0.3, 1.0));
        // кольцо прогресса цикла
        let n = 48;
        for i in 0..((n as f32 * f) as usize) {
            let a0 = (-90.0 + i as f32 * 360.0 / n as f32).to_radians();
            let a1 = (-90.0 + (i + 1) as f32 * 360.0 / n as f32).to_radians();
            draw_line(c.x + a0.cos() * rad, c.y + a0.sin() * rad, c.x + a1.cos() * rad, c.y + a1.sin() * rad, 6.0, GILT);
        }
        self.gfx.text_c(&format!("{left:.0}"), c.x, c.y, if compact() { 18 } else { 26 }, TEXT, true);
        // скорость (одиночная игра)
        // сетевая игра: пауза по просьбе (у каждого 3 паузы)
        if let Some(n) = self.backend.net() {
            let r = if compact() { Rect::new(196.0, uh() - 50.0, 120.0, 34.0) } else { Rect::new(banner.x, banner.y - 36.0, 150.0, 30.0) };
            fr.rects.push(r);
            if self.gfx.button(r, if n.paused { "Продолжить" } else { "Пауза (просьба)" }, true) {
                fr.actions.push(Action::NetPause(!n.paused));
            }
        }
        if let Some(sp) = self.backend.speed() {
            let opts = [(0.0, "‖"), (1.0, "x1"), (2.0, "x2"), (4.0, "x4")];
            for (i, (v, l)) in opts.iter().enumerate() {
                let r = if compact() {
                    // в нижней строке, если влезает справа от «Магазин/Карта»
                    let x = (banner.x + i as f32 * 44.0).max(196.0 + i as f32 * 44.0);
                    Rect::new(x, uh() - 50.0, 40.0, 34.0)
                } else {
                    Rect::new(banner.x + i as f32 * 52.0, banner.y - 36.0, 48.0, 30.0)
                };
                fr.rects.push(r);
                let act = (sp - v).abs() < 0.01;
                draw_rectangle(r.x, r.y, r.w, r.h, if act { Color::new(0.25, 0.22, 0.12, 1.0) } else { PANEL });
                if self.gfx.button(r, l, true) {
                    fr.actions.push(Action::Speed(*v));
                }
                if act {
                    draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, GILT);
                }
            }
        }
    }

    fn draw_end_turn(&self, st: &GameState, fr: &mut Frame) {
        if st.is_realtime() {
            self.draw_rt_clock(st, fr);
            return;
        }
        let (c, rad) = Self::end_turn_anchor();
        let my = self.my_turn_in(st);
        let ready_units = self.backend.viewer().map_or(0, |v| st.units.values().filter(|u| u.owner == v && u.moves > 0 && !u.attacked).count());
        let (title, sub) = if st.is_over() {
            ("ИГРА ОКОНЧЕНА".to_string(), String::new())
        } else if my {
            let key = key_name(self.settings.keys.get(Bind::EndTurn));
            if self.confirm_end.is_some() {
                ("ТОЧНО ЗАВЕРШИТЬ?".to_string(), format!("Ещё раз — конец хода  ·  {key}"))
            } else {
                let orders = self.backend.viewer().map_or(0, |v| st.orders_of(v));
                let mut sub = format!("Приказов: {orders}");
                if ready_units > 0 {
                    sub.push_str(&format!(" · свободных юнитов: {ready_units}"));
                }
                sub.push_str(&format!("  ·  {key}"));
                ("ГОТОВО — ВЫПОЛНИТЬ ПРИКАЗЫ".to_string(), sub)
            }
        } else if self.handover.is_some() && self.backend.viewer().is_some_and(|v| st.can_act(v)) {
            ("ПЕРЕДАЧА ХОДА".to_string(), "нажмите «Начать ход»".into())
        } else if st.bots_phase {
            (format!("ХОДИТ КОМПЬЮТЕР: {}", st.players[st.current as usize].name.to_uppercase()), "ожидание…".into())
        } else {
            // динамические ходы: ждём остальных людей
            let waiting = st.waiting_humans();
            let names: Vec<&str> = waiting.iter().map(|p| st.players[*p as usize].name.as_str()).collect();
            let humans = st.players.iter().filter(|p| !p.ai && !p.defeated && !p.away).count();
            ("ВЫ ГОТОВЫ — ЖДЁМ ДРУГИХ".to_string(), format!("Готовы {}/{} · ждём: {}", humans - waiting.len(), humans, names.join(", ")))
        };
        // телефон: короткая надпись без подсказки
        let (title, sub) = if compact() {
            let t = if title.starts_with("ТОЧНО") {
                "ТОЧНО?"
            } else if title.starts_with("ГОТОВО") {
                "ГОТОВО"
            } else if title.starts_with("ИГРА") {
                "КОНЕЦ"
            } else if title.starts_with("ПЕРЕДАЧА") {
                "ПЕРЕДАЧА"
            } else if title.starts_with("ХОДИТ") {
                "БОТЫ…"
            } else {
                "ЖДЁМ…"
            };
            (t.to_string(), String::new())
        } else {
            (title, sub)
        };
        let bw = if compact() {
            self.gfx.text_w(&title, 15, true) + 34.0
        } else {
            (self.gfx.text_w(&title, 15, true).max(self.gfx.text_w(&sub, 12, false)) + 40.0).max(200.0)
        };
        let banner = if compact() {
            Rect::new(c.x - rad - bw + 10.0, c.y - 18.0, bw, 36.0)
        } else {
            Rect::new(c.x - rad - bw + 14.0, c.y - 22.0, bw, 44.0)
        };
        draw_rectangle(banner.x, banner.y, banner.w, banner.h, PANEL);
        draw_rectangle_lines(banner.x, banner.y, banner.w, banner.h, 1.5, GILT_DIM);
        let ty = if compact() { banner.y + 23.0 } else { banner.y + 20.0 };
        self.gfx.text(&title, banner.x + 12.0, ty, 15, if my { GILT } else { TEXT_DIM }, true);
        self.gfx.text(&sub, banner.x + 14.0, banner.y + 36.0, 12, TEXT_DIM, false);
        // отмена последнего приказа (пока не нажато «Готово»)
        let orders = self.backend.viewer().map_or(0, |v| st.orders_of(v));
        if my && orders > 0 && !(compact() && self.shop_open) {
            let ur = if compact() { Rect::new(uw() - 130.0, Self::compact_bottom() - 36.0, 120.0, 32.0) } else { Rect::new(banner.x, banner.y - 36.0, 190.0, 30.0) };
            fr.rects.push(ur);
            if self.gfx.button(ur, if compact() { "↶ Отменить" } else { "↶ Отменить приказ" }, true) {
                fr.actions.push(Action::Cmd(Command::UndoOrder));
            }
            if ur.contains(mouse()) {
                fr.tooltip = vec![
                    ("Очередь приказов".into(), GILT),
                    ("Приказы всех игроков выполнятся по порядку, когда все нажмут «Готово».".into(), TEXT),
                    ("Если приказ к тому времени невозможен — он отменится с уведомлением.".into(), TEXT_DIM),
                ];
            }
        }
        let hov = c.distance(mouse()) < rad || banner.contains(mouse());
        fr.rects.push(banner);
        fr.rects.push(Rect::new(c.x - rad, c.y - rad, rad * 2.0, rad * 2.0));
        draw_circle(c.x, c.y, rad + 4.0, Color::new(0.03, 0.06, 0.1, 1.0));
        draw_circle(c.x, c.y, rad + 2.0, if my { GILT } else { GILT_DIM });
        draw_circle(c.x, c.y, rad - 3.0, if my && hov { Color::new(0.20, 0.36, 0.52, 1.0) } else if my { Color::new(0.12, 0.25, 0.38, 1.0) } else { Color::new(0.12, 0.14, 0.17, 1.0) });
        draw_circle_lines(c.x, c.y, rad - 9.0, 1.0, alpha(GILT, 0.4));
        let ac = if my { WHITE } else { TEXT_DIM };
        let k = rad / 46.0;
        draw_rectangle(c.x - 20.0 * k, c.y - 7.0 * k, 20.0 * k, 14.0 * k, ac);
        draw_triangle(c + vec2(0.0, -18.0) * k, c + vec2(0.0, 18.0) * k, c + vec2(22.0, 0.0) * k, ac);
        if my && hov && left_click() {
            fr.actions.push(Action::EndTurn);
        }
    }

    // ---------- панель выбора ----------

    /// Есть ли отменяемые приказы (над панелью выбора — кнопка «Отменить»).
    fn orders_pending(&self, st: &GameState) -> bool {
        !st.is_realtime() && self.my_turn_in(st) && self.backend.viewer().is_some_and(|v| st.orders_of(v) > 0)
    }

    fn draw_selection(&self, st: &GameState, fr: &mut Frame) {
        if self.selection == Selection::None {
            return;
        }
        let viewer = self.backend.viewer();
        let my_turn = self.my_turn_in(st);
        let mm = Self::minimap_rect();
        let w: f32 = if compact() { 380.0 } else { 470.0 };
        let r = if compact() {
            let w = w.min(uw() - 12.0);
            Rect::new((uw() - w) / 2.0, Self::compact_bottom() - 150.0 - if self.orders_pending(st) { 40.0 } else { 0.0 }, w, 150.0)
        } else {
            Rect::new((mm.x - w - 10.0).max(350.0), uh() - 160.0, w, 150.0)
        };
        fr.rects.push(r);
        panel(r);
        let pc = vec2(r.x + 58.0, r.y + 75.0);
        draw_circle(pc.x, pc.y, 47.0, GILT_DIM);
        draw_circle(pc.x, pc.y, 44.0, Color::new(0.08, 0.14, 0.22, 1.0));
        let tx = r.x + 118.0;
        let close = Rect::new(r.x + r.w - 30.0, r.y + 8.0, 22.0, 22.0);
        if self.gfx.button(close, "×", true) {
            fr.actions.push(Action::Select(Selection::None));
        }
        // меню действий — справа сверху, рядом с крестиком; текст не заходит под него
        let act = Rect::new(close.x - 6.0 - 138.0, r.y + 8.0, 138.0, 26.0);
        let full_w = r.x + r.w - 12.0 - tx;
        let title_w = act.x - 8.0 - tx;
        match self.selection {
            Selection::Unit(id) => {
                let Some(u) = st.units.get(&id) else { return };
                let d = u.kind.def();
                let col = rgb(st.players[u.owner as usize].color);
                draw_circle(pc.x, pc.y, 38.0, col);
                unit_icon(u.kind, pc, 26.0, WHITE);
                let title = if !self.group.is_empty() {
                    format!("{} + ещё {}", d.name, self.group.len())
                } else if let Some(div) = u.division {
                    format!("{} · дивизия ({})", d.name, st.division_units(div).len())
                } else {
                    d.name.to_string()
                };
                self.gfx.text_fit(&title, tx, r.y + 30.0, 20, title_w, GILT, true);
                self.gfx.text_fit(&st.players[u.owner as usize].name, tx, r.y + 48.0, 13, title_w, col, false);
                self.bar(tx, r.y + 58.0, 150.0, u.hp, d.hp, "ОЗ");
                let rank = match u.xp {
                    0..=1 => "",
                    2..=4 => " · ветеран",
                    _ => " · элита",
                };
                let dug = st.entrenchment(u);
                let dig = if dug > 0 { format!(" · окоп +{dug}") } else { String::new() };
                self.gfx.text_fit(&format!("Ход: {}/{}   Атк {}/{}   Защ {}{rank}{dig}", fmt_moves(u.moves), fmt_moves(d.moves), d.atk, d.pierce, st.defense_value(u)), tx, r.y + 92.0, 13, full_w, TEXT, false);
                let hint = if Some(u.owner) != viewer {
                    "Чужой юнит"
                } else if !my_turn {
                    "Ждите своего хода"
                } else if u.attacked {
                    "Юнит уже действовал в этом ходу"
                } else {
                    if compact() { "Удерживайте палец: идти / атаковать" } else if st.is_realtime() { "ПКМ: идти / атаковать · рамка ЛКМ — группа" } else { "ПКМ: идти / атаковать (своих — с подтверждением)" }
                };
                self.gfx.text_fit(hint, tx, r.y + 114.0, 13, full_w, TEXT_DIM, false);
                let supplied = st.is_supplied(id);
                let mut info = if supplied { "Снабжение: лечится (+4/ход)".to_string() } else { "Нет снабжения — здоровье не восстанавливается".to_string() };
                if d.uses_fuel {
                    info.push_str(" · тратит топливо");
                }
                self.gfx.text_fit(&info, tx, r.y + 132.0, 12, full_w, if supplied { GOOD } else { FUEL }, false);
                // действия юнита — в выпадающем меню
                if Some(u.owner) == viewer && my_turn {
                    let br = act;
                    let o = u.owner;
                    let mut items: Vec<(String, bool, Action)> = Vec::new();
                    if u.kind == UnitKind::Settlers {
                        items.push(("Основать город".into(), st.check_found_city(o, id).is_ok(), Action::Cmd(Command::FoundCity { unit: id })));
                    }
                    if st.check_sabotage(o, id).is_ok() {
                        items.push(("Уничтожить сети".into(), true, Action::Cmd(Command::Sabotage { unit: id })));
                    }
                    if st.players[o as usize].old_capital.is_some_and(|h| st.map.dist(h, u.hex) <= 1) {
                        items.push((format!("Восстановить мэрию ({} $)", buildastrat_core::war::REBUILD_COST), st.check_rebuild_capital(o).is_ok(), Action::Cmd(Command::RebuildCapital)));
                    }
                    if st.players[o as usize].knows(Tech::Geology) && !d.naval && !d.air {
                        items.push(("Геологоразведка вокруг".into(), !u.attacked && u.moves > 0, Action::Cmd(Command::Survey { unit: id })));
                    }
                    if matches!(u.kind, UnitKind::Sapper | UnitKind::PatrolBoat) {
                        items.push(("Поставить мины (2 снар.)".into(), st.check_lay_mines(o, id).is_ok(), Action::Cmd(Command::LayMines { unit: id })));
                        items.push(("Снять мины рядом".into(), !u.attacked, Action::Cmd(Command::ClearMines { unit: id })));
                    }
                    if u.kind == UnitKind::Saboteur {
                        items.push(("Подорвать здание".into(), st.check_raid(o, id).is_ok(), Action::Cmd(Command::Raid { unit: id })));
                    }
                    if let Ok(c) = st.check_modernize(o, id) {
                        items.push((format!("Модернизировать ({c})"), true, Action::Cmd(Command::Modernize { unit: id })));
                    }
                    if !d.air && !st.is_realtime() {
                        items.push(("Маршрут на несколько ходов…".into(), true, Action::Tool(Some(Tool::Waypoint(id)))));
                        if u.waypoint.is_some() {
                            items.push(("Снять маршрут".into(), true, Action::Cmd(Command::SetWaypoint { unit: id, hex: None })));
                        }
                    }
                    match u.division {
                        Some(_) => items.push(("Расформировать дивизию".into(), true, Action::Cmd(Command::DisbandDivision { unit: id }))),
                        None => {
                            let n = st.map.get(u.hex).map_or(0, |t| t.slots.iter().filter(|s| matches!(s, Slot::Unit(x) if st.units.get(x).is_some_and(|x| x.owner == o && !x.kind.def().naval))).count());
                            if n >= 2 && !d.naval {
                                items.push((format!("Сформировать дивизию ({n})"), true, Action::Cmd(Command::FormDivision { hex: u.hex })));
                            }
                        }
                    }
                    if !items.is_empty() {
                        let open = self.dropdown == Some((252, 6));
                        if self.gfx.button(br, if open { "Действия ▴" } else { "Действия ▾" }, true) {
                            fr.actions.push(Action::Dropdown(if open { None } else { Some((252, 6)) }));
                        }
                        if open {
                            fr.overlay = Some((br, items));
                        }
                    }
                    if d.hangar > 0 {
                        self.plane_strip(st, id, r, fr);
                    }
                    // груз транспорта: высадка
                    for (n, c) in u.cargo.iter().enumerate() {
                        let Some(cu) = st.units.get(c) else { continue };
                        let rr = Rect::new(r.x + 12.0 + n as f32 * 150.0, r.y - 34.0, 144.0, 28.0);
                        fr.rects.push(rr);
                        if self.gfx.button(rr, &format!("Высадить: {}", cu.kind.def().name), cu.moves > 0) {
                            fr.actions.push(Action::Tool(Some(Tool::Disembark(*c))));
                        }
                    }
                }
                if !u.cargo.is_empty() || d.capacity > 0 {
                    self.gfx.text_fit(&format!("Груз: {}/{} (ПКМ своим юнитом по кораблю — посадка)", u.cargo.len(), d.capacity), tx, r.y + 146.0, 11, full_w, TEXT_DIM, false);
                }
            }
            Selection::Building(id) => {
                let Some(b) = st.buildings.get(&id) else { return };
                let d = b.kind.def();
                let col = rgb(st.players[b.owner as usize].color);
                draw_circle(pc.x, pc.y, 38.0, Color::from_rgba(228, 222, 206, 255));
                if b.kind == BuildingKind::CityHall {
                    city_hall(pc + vec2(0.0, 10.0), 28.0, col);
                } else if b.kind == BuildingKind::Town {
                    town(pc + vec2(0.0, 10.0), 28.0, col);
                } else {
                    building_icon(b.kind, pc, 26.0);
                }
                // владелец, столица и запасы рудника — одной строкой под названием
                let mut sub = st.players[b.owner as usize].name.clone();
                let me_owner = viewer.filter(|v| *v == b.owner);
                if let Some(v) = me_owner {
                    let me = &st.players[v as usize];
                    if b.kind.is_city() && me.city_hall == b.hex {
                        sub += if me.temp_since.is_some() { " · временная столица" } else { " · столица" };
                    }
                }
                let mut sub_col = col;
                if b.kind == BuildingKind::Mine {
                    if let Some((dep, mined)) = st.map.get(b.hex).and_then(|t| t.deposit.map(|d| (d, t.mined))) {
                        let left = dep.capacity().saturating_sub(mined);
                        sub += &format!(" · запасы {left} из {}", dep.capacity());
                        if left < 30 {
                            sub_col = BAD;
                        }
                    }
                }
                let mut items: Vec<(String, bool, Action)> = Vec::new();
                if me_owner.is_some() && my_turn {
                    for to in GameState::upgrades(b.kind).iter() {
                        let ok = st.check_upgrade(b.owner, b.hex, b.slot as usize, *to);
                        items.push((format!("→ {}", to.def().name), ok.is_ok(), Action::Cmd(Command::Upgrade { hex: b.hex, slot: b.slot, to: *to })));
                    }
                }
                if let Some(v) = me_owner {
                    let me = &st.players[v as usize];
                    if me.city_hall != b.hex && me.temp_since.is_some() && b.kind == BuildingKind::Town {
                        let ok = st.check_move_capital(v, b.hex).is_ok() && my_turn;
                        items.push((format!("Перенести столицу ({})", buildastrat_core::war::MOVE_CAPITAL_COST), ok, Action::Cmd(Command::MoveCapital { hex: b.hex })));
                    }
                    if b.repairing {
                        items.push(("Остановить ремонт".into(), my_turn, Action::Cmd(Command::Repair { hex: b.hex, slot: b.slot })));
                    } else if b.hp < d.hp {
                        let (m, stl) = GameState::repair_step_cost(b.kind);
                        let steps = ((d.hp - b.hp) as f32 / (d.hp as f32 / 4.0).max(1.0)).ceil() as i64;
                        let steel = if stl > 0 { format!(", {} ст.", stl * steps) } else { String::new() };
                        items.push((format!("Ремонт: {} х., {} ${steel}", steps, m * steps), my_turn, Action::Cmd(Command::Repair { hex: b.hex, slot: b.slot })));
                    }
                    if !b.kind.is_city() {
                        items.push((format!("Снести (+{})", d.cost / 4), my_turn, Action::Cmd(Command::Demolish { hex: b.hex, slot: b.slot })));
                    }
                }
                let tw = if items.is_empty() { close.x - 8.0 - tx } else { title_w };
                self.gfx.text_fit(d.name, tx, r.y + 30.0, 20, tw, GILT, true);
                self.gfx.text_fit(&sub, tx, r.y + 48.0, 13, tw, sub_col, false);
                self.bar(tx, r.y + 58.0, 150.0, b.hp, d.hp, "Прочн.");
                if !items.is_empty() {
                    let open = self.dropdown == Some((252, 7));
                    if self.gfx.button(act, if open { "Действия ▴" } else { "Действия ▾" }, true) {
                        fr.actions.push(Action::Dropdown(if open { None } else { Some((252, 7)) }));
                    }
                    if act.contains(mouse()) && !open {
                        let mut tip = vec![("Действия со зданием".to_string(), GILT)];
                        for to in GameState::upgrades(b.kind).iter() {
                            if let Err(e) = st.check_upgrade(b.owner, b.hex, b.slot as usize, *to) {
                                tip.push((format!("«{}»: {e}", to.def().name), BAD));
                            } else {
                                tip.push((format!("«{}»: жители и работа остаются, платится разница", to.def().name), TEXT));
                            }
                        }
                        if let Some(v) = me_owner {
                            if let Err(e) = st.check_move_capital(v, b.hex) {
                                if st.players[v as usize].temp_since.is_some() && b.kind == BuildingKind::Town {
                                    tip.push((format!("Перенос столицы: {e}"), BAD));
                                }
                            }
                        }
                        fr.tooltip = tip;
                    }
                    if open {
                        fr.overlay = Some((act, items));
                    }
                }
                if me_owner.is_some() {
                    if let Some(s) = self.econ.as_ref().and_then(|e| e.2.status.get(&id)) {
                        let (mut t, c) = if b.building > 0 {
                            (format!("Строится: осталось {} ход. (≈{} мес.)", b.building, b.building as u32 * st.months as u32), COIN)
                        } else if s.active {
                            ("Работает".to_string(), GOOD)
                        } else {
                            (format!("Простаивает: {}", s.reason.unwrap_or("?")), BAD)
                        };
                        if b.repairing {
                            t += " · идёт ремонт (+25% за ход; стоит, пока рядом враг)";
                        } else if b.hp * 2 < d.hp && !b.kind.is_city() && d.housing == 0 {
                            t += " · нужен ремонт";
                        }
                        self.gfx.text_fit(&t, tx, r.y + 92.0, 14, full_w, c, true);
                    }
                }
                let w = self.stat_row(tx, r.y + 114.0, &building_io(d), 13);
                if d.workers > 0 {
                    res_icon(Res::Population, vec2(tx + w + 6.0, r.y + 110.0), 6.0);
                    self.gfx.text_fit(&format!("{} раб.", d.workers), tx + w + 15.0, r.y + 114.0, 12, full_w - w - 15.0, TEXT_DIM, false);
                }
                let mats: Vec<String> = d.io.iter().map(|(m, v)| format!("{} {}", signed(*v), m.name().to_lowercase())).collect();
                if !mats.is_empty() {
                    self.gfx.text_fit(&mats.join(" · "), tx, r.y + 134.0, 12, full_w, TEXT, false);
                }
                // город: жители, работа, привлекательность, склад и связь со столицей
                if b.kind.is_city() && Some(b.owner) == viewer {
                    if let Some(cr) = self.econ.as_ref().and_then(|e| e.2.cities.get(&id)) {
                        let seat = st.seat_city(b.owner) == Some(id);
                        let link = if seat {
                            "общий склад державы".to_string()
                        } else {
                            match st.city_link(b.owner, id) {
                                Some(true) => "в столицу — поездами".into(),
                                Some(false) if st.link_path(b.owner, b.hex, st.players[b.owner as usize].city_hall, true).is_some() => "в столицу — грузовиками (для поездов нужен ж/д вокзал)".into(),
                                Some(false) => "в столицу — грузовиками".into(),
                                None => "нет дороги в столицу!".into(),
                            }
                        };
                        let stock_total: i64 = buildastrat_core::defs::Material::ALL.iter().map(|m| b.store.get(*m)).sum();
                        // над панелью, но левее кнопки хода, чтобы не закрывать её
                        let rx = if compact() { r.x } else { r.x.min(Self::minimap_rect().x - 190.0 - r.w).max(350.0) };
                        let rr = Rect::new(rx, r.y - 82.0, r.w, 76.0);
                        fr.rects.push(rr);
                        panel(rr);
                        let tw = rr.w - 24.0;
                        self.gfx.text_fit(&format!("Жители {}/{} ({}) · работа {}/{} · лояльность {}%", cr.pop, cr.cap, signed(cr.growth), cr.jobs_used, cr.jobs, cr.loyalty), rr.x + 12.0, rr.y + 22.0, 13, tw, TEXT, false);
                        let ac = if cr.attract >= 2 { GOOD } else if cr.attract <= -2 { BAD } else { TEXT };
                        let why: Vec<String> = cr.reasons.iter().map(|(t, v)| format!("{t} {}", signed(*v as i64))).collect();
                        let atext = format!("Привлекательность {}: {}", signed(cr.attract as i64), if why.is_empty() { "обычный город".to_string() } else { why.join(", ") });
                        let lines = self.gfx.wrap(&atext, 12, tw);
                        let n_lines = lines.len().min(2);
                        for (n, l) in lines.iter().take(2).enumerate() {
                            let l = if n == 1 && lines.len() > 2 { format!("{l} …") } else { l.clone() };
                            self.gfx.text_fit(&l, rr.x + 12.0, rr.y + 41.0 + n as f32 * 15.0, 12, tw, ac, false);
                        }
                        let stext = if seat { format!("Склад: {link}") } else { format!("Склад {stock_total} ед. (мест {} на товар) · {link}", st.store_cap(b.owner, id)) };
                        let sy = rr.y + 41.0 + n_lines as f32 * 15.0 + 2.0;
                        self.gfx.text_fit(&stext, rr.x + 12.0, sy.max(rr.y + 60.0), 12, tw, if link.starts_with("нет") { BAD } else { TEXT_DIM }, false);
                    }
                }
                if me_owner.is_some() && my_turn {
                    if b.kind == BuildingKind::Airfield {
                        self.plane_strip(st, id, r, fr);
                        self.plane_shop(st, b, r, fr);
                    }
                    if matches!(b.kind, BuildingKind::MilitaryBase | BuildingKind::Shipyard) && !st.is_realtime() {
                        let rr = Rect::new(r.x + 12.0, r.y - 36.0, 170.0, 30.0);
                        let pr = Rect::new(r.x + 190.0, r.y - 36.0, 190.0, 30.0);
                        fr.rects.push(Rect::new(r.x, r.y - 36.0, 380.0, 30.0));
                        if self.gfx.button_sized(rr, if b.rally.is_some() { "Точка сбора ✓" } else { "Точка сбора…" }, true, 12) {
                            fr.actions.push(Action::Tool(Some(Tool::Rally(id))));
                        }
                        let open = self.dropdown == Some((248, 12));
                        let label = match b.produce {
                            Some(k) => format!("Выпуск: {} ▾", k.def().name),
                            None => "Постоянный выпуск ▾".to_string(),
                        };
                        if self.gfx.button_sized(pr, &label, true, 12) {
                            fr.actions.push(Action::Dropdown(if open { None } else { Some((248, 12)) }));
                        }
                        if open {
                            let naval = b.kind == BuildingKind::Shipyard;
                            let me = &st.players[b.owner as usize];
                            let mut items = vec![("Не выпускать".to_string(), b.produce.is_some(), Action::Cmd(Command::SetRally { building: id, hex: None, produce: Some(None) }))];
                            for k in UnitKind::SHOP.iter().filter(|k| k.def().naval == naval && !k.def().air && k.def().tech.is_none_or(|t| me.knows(t))) {
                                items.push((format!("Каждый ход: {} ({} $)", k.def().name, k.def().cost), true, Action::Cmd(Command::SetRally { building: id, hex: None, produce: Some(Some(*k)) })));
                            }
                            fr.overlay = Some((pr, items));
                        }
                    }
                }
            }
            Selection::Tile(h) => {
                let Some(t) = st.map.get(h) else { return };
                if st.map.index(h).is_some_and(|i| self.fog_state(st, i) == 0) {
                    draw_poly(pc.x, pc.y, 6, 36.0, 30.0, Color::new(0.09, 0.11, 0.14, 1.0));
                    self.gfx.text("Не разведано", tx, r.y + 30.0, 20, GILT, true);
                    self.gfx.text_fit("Отправьте сюда войска, чтобы увидеть местность", tx, r.y + 56.0, 13, full_w, TEXT_DIM, false);
                    return;
                }
                draw_poly(pc.x, pc.y, 6, 36.0, 30.0, terrain_color(t.terrain));
                if t.oil {
                    res_icon(Res::Crude, pc, 12.0);
                }
                self.gfx.text_fit(t.terrain.name(), tx, r.y + 30.0, 20, if viewer.is_some() { title_w } else { full_w }, GILT, true);
                let (note, col) = match viewer {
                    Some(v) if st.in_reach(v, h) => ("Можно строить: рядом ваш город", GOOD),
                    _ => ("Далеко от ваших городов", TEXT_DIM),
                };
                self.gfx.text_fit(note, tx, r.y + 50.0, 13, if viewer.is_some() { title_w } else { full_w }, col, false);
                let mut y = r.y + 72.0;
                let mut info = Vec::new();
                if t.oil {
                    info.push("Месторождение нефти".to_string());
                }
                if let Some(dep) = t.deposit {
                    info.push(format!("{}: запасы {} из {}", dep.name(), dep.capacity().saturating_sub(t.mined), dep.capacity()));
                }
                if let (Some(v), Some(i)) = (viewer, st.map.index(h)) {
                    if self.fog_state(st, i) == 1 {
                        match st.seen_ago(v, i) {
                            Some(n) => info.push(format!("Вне наблюдения: так было {n} х. назад")),
                            None => info.push("Вне наблюдения: показано последнее увиденное".into()),
                        }
                    }
                    if st.players[v as usize].old_capital == Some(h) {
                        info.push("Руины вашей мэрии".into());
                    }
                }
                if st.map.near_water(h) && t.terrain.buildable() {
                    info.push("Рядом водоём (можно насос)".into());
                }
                let nets: Vec<&str> = Infra::ALL.iter().filter(|k| t.has(**k)).map(|k| k.name()).collect();
                info.push(if nets.is_empty() { "Сетей нет".into() } else { format!("Сети: {}", nets.join(", ")) });
                info.push(match t.terrain.move_cost() {
                    Some(c) => format!("Стоимость хода {}, защита +{}", fmt_moves(c), t.terrain.defense_bonus()),
                    None => "Непроходимо".into(),
                });
                for l in info.into_iter().take(4) {
                    self.gfx.text_fit(&l, tx, y, 13, full_w, TEXT, false);
                    y += 18.0;
                }
                if let Some(v) = viewer {
                    let mut items = vec![("Метка союзникам".to_string(), true, Action::Cmd(Command::Marker { hex: h, text: "Внимание!".into() }))];
                    if t.terrain == buildastrat_core::Terrain::Swamp {
                        items.push(("Осушить болото (80)".into(), st.in_reach(v, h) && my_turn, Action::Cmd(Command::Drain { hex: h })));
                    }
                    let open = self.dropdown == Some((252, 8));
                    if self.gfx.button(act, if open { "Действия ▴" } else { "Действия ▾" }, true) {
                        fr.actions.push(Action::Dropdown(if open { None } else { Some((252, 8)) }));
                    }
                    if open {
                        fr.overlay = Some((act, items));
                    }
                }
            }
            Selection::None => {}
        }
    }

    /// Самолёты базы (аэродрома или авианосца): вылет и перебазирование.
    fn plane_strip(&self, st: &GameState, base: u32, r: Rect, fr: &mut Frame) {
        let planes = st.planes_at(base);
        if planes.is_empty() {
            return;
        }
        let w = 170.0;
        for (n, pid) in planes.iter().enumerate() {
            let Some(p) = st.units.get(pid) else { continue };
            let row = n / 3;
            let pr = Rect::new(r.x + (n % 3) as f32 * (w + 6.0), r.y - 40.0 - row as f32 * 36.0, w - 34.0, 30.0);
            let rb = Rect::new(pr.x + pr.w + 2.0, pr.y, 30.0, 30.0);
            fr.rects.push(Rect::new(pr.x, pr.y, w, 30.0));
            let label = format!("{} {}/{}", p.kind.def().name, p.hp, p.kind.def().hp);
            let active = self.tool == Some(Tool::AirMission(*pid));
            if self.gfx.button_sized(pr, &label, !p.attacked, 12) {
                // повторное нажатие — отменить вылет
                fr.actions.push(Action::Tool(if active { None } else { Some(Tool::AirMission(*pid)) }));
            }
            if active || self.tool == Some(Tool::Rebase(*pid)) {
                draw_rectangle_lines(pr.x - 2.0, pr.y - 2.0, w + 4.0, 34.0, 2.5, GILT);
            }
            if pr.contains(mouse()) {
                fr.tooltip = vec![
                    (p.kind.def().name.to_string(), GILT),
                    (if p.attacked { "Уже летал в этом ходу".to_string() } else { format!("Вылет: выберите цель в радиусе {} клеток", st.air_radius(p)) }, TEXT),
                    (p.kind.def().desc.to_string(), TEXT_DIM),
                ];
            }
            if self.gfx.button_sized(rb, "⇄", true, 14) {
                let on = self.tool == Some(Tool::Rebase(*pid));
                fr.actions.push(Action::Tool(if on { None } else { Some(Tool::Rebase(*pid)) }));
            }
            if rb.contains(mouse()) {
                fr.tooltip = vec![("Перебазировать на другой аэродром или авианосец".into(), TEXT)];
            }
        }
    }

    /// Выбор класса самолёта для покупки прямо на аэродроме.
    fn plane_shop(&self, st: &GameState, b: &buildastrat_core::Building, r: Rect, fr: &mut Frame) {
        use buildastrat_core::UnitKind as U;
        let rows = st.planes_at(b.id).len().div_ceil(3);
        let y = r.y - 40.0 - rows as f32 * 36.0;
        let kinds = [(U::ReconPlane, "Разведчик"), (U::Fighter, "Истребитель"), (U::GroundAttack, "Штурмовик"), (U::Bomber, "Бомбардир.")];
        let w = 140.0;
        for (n, (k, short)) in kinds.iter().enumerate() {
            let d = k.def();
            let rr = Rect::new(r.x + n as f32 * (w + 6.0), y, w, 30.0);
            fr.rects.push(rr);
            let known = d.tech.is_none_or(|t| st.players[b.owner as usize].knows(t));
            let ok = st.check_buy_unit(b.owner, *k, b.hex, b.slot as usize);
            if self.gfx.button_sized(rr, &format!("+ {short} · {}", st.unit_cost(b.owner, *k)), known && ok.is_ok(), 12) {
                fr.actions.push(Action::Cmd(Command::BuyUnit { kind: *k, hex: b.hex, slot: b.slot }));
            }
            if rr.contains(mouse()) {
                let why = if !known { d.tech.map(|t| format!("Нужно исследование «{}»", t.def().name)).unwrap_or_default() } else { ok.err().unwrap_or_else(|| "Купить на этот аэродром".into()) };
                fr.tooltip = vec![(d.name.to_string(), GILT), (why, TEXT), (d.desc.to_string(), TEXT_DIM)];
            }
        }
    }

    fn bar(&self, x: f32, y: f32, w: f32, v: i32, max: i32, label: &str) {
        let f = v as f32 / max as f32;
        draw_rectangle(x, y, w, 12.0, Color::new(0.0, 0.0, 0.0, 0.6));
        draw_rectangle(x, y, w * f.clamp(0.0, 1.0), 12.0, if f > 0.6 { GOOD } else if f > 0.3 { COIN } else { BAD });
        draw_rectangle_lines(x, y, w, 12.0, 1.0, GILT_DIM);
        self.gfx.text(&format!("{label} {v}/{max}"), x + w + 8.0, y + 11.0, 13, TEXT, false);
    }

    // ---------- уведомления, подсказки ----------

    /// Крупное уведомление: исследование завершено (8 секунд, по нажатию — дерево).
    fn draw_tech_done(&self, st: &GameState, fr: &mut Frame) {
        let Some((tech, at)) = self.tech_done else { return };
        let age = self.time - at;
        if age > 8.0 || self.show_tech {
            return;
        }
        let a = (1.0 - ((age - 7.0).max(0.0))).clamp(0.0, 1.0);
        let d = tech.def();
        let (bs, us, is) = crate::panels::unlocks(tech);
        let mut names: Vec<&str> = bs.iter().map(|b| b.def().name).collect();
        names.extend(us.iter().map(|u| u.def().name));
        names.extend(is.iter().map(|i| i.name()));
        let opens = if names.is_empty() { d.desc.to_string() } else { format!("Открывает: {}", names.join(", ")) };
        let w = 460.0_f32.min(uw() - 16.0);
        let lines = self.gfx.wrap(&opens, 13, w - 40.0);
        let h = 86.0 + lines.len().min(3) as f32 * 17.0;
        let r = Rect::new((uw() - w) / 2.0, top_h() + if compact() { 60.0 } else { 54.0 }, w, h);
        fr.rects.push(r);
        draw_rectangle(r.x, r.y, r.w, r.h, alpha(PANEL, 0.97 * a));
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, alpha(SCIENCE, a));
        self.gfx.text("ИССЛЕДОВАНИЕ ЗАВЕРШЕНО", r.x + 20.0, r.y + 24.0, 13, alpha(SCIENCE, a), true);
        self.gfx.text(d.name, r.x + 20.0, r.y + 48.0, 19, alpha(GILT, a), true);
        let mut y = r.y + 68.0;
        for l in lines.iter().take(3) {
            self.gfx.text(l, r.x + 20.0, y, 13, alpha(TEXT, a), false);
            y += 17.0;
        }
        let next = self.backend.viewer().and_then(|v| st.players[v as usize].research).is_none();
        let br = Rect::new(r.x + r.w - 150.0, r.y + 12.0, 136.0, 30.0);
        if self.gfx.button(br, if next { "Выбрать новое" } else { "Дерево" }, true) {
            fr.actions.push(Action::Tech(true));
        }
    }

    fn draw_notes(&self) {
        let x = uw() - 370.0;
        let mut y = top_h() + 10.0;
        for n in self.notes.iter().rev() {
            let age = self.time - n.born;
            let life = self.settings.notif_seconds;
            if age > life {
                continue;
            }
            let a = if age > life - 2.0 { (life - age) / 2.0 } else { 1.0 };
            draw_rectangle(x, y, 360.0, 28.0, alpha(PANEL, 0.9 * a));
            draw_rectangle(x, y, 4.0, 28.0, alpha(n.color, a));
            draw_rectangle_lines(x, y, 360.0, 28.0, 1.0, alpha(GILT_DIM, a));
            let mut t = n.text.clone();
            while self.gfx.text_w(&t, 14, false) > 340.0 && t.chars().count() > 4 {
                t = t.chars().take(t.chars().count() - 2).collect::<String>();
            }
            self.gfx.text(&t, x + 12.0, y + 19.0, 14, alpha(n.color, a), false);
            y += 32.0;
        }
    }

    fn tile_tooltip(&self, st: &GameState, fr: &mut Frame) {
        let Some((h, k)) = self.hover else { return };
        let Some(t) = st.map.get(h) else { return };
        let v = self.backend.viewer().unwrap_or(0);
        let check = match self.tool {
            Some(Tool::Build(kind)) => Some(st.check_build(v, kind, h, k)),
            Some(Tool::Unit(kind)) => Some(st.check_buy_unit(v, kind, h, k)),
            Some(Tool::Infra(kind)) => Some(st.check_infra(v, kind, h)),
            _ => None,
        };
        if let Some(res) = check {
            fr.tooltip = vec![match res {
                Ok(()) => ("✓ Можно разместить".into(), GOOD),
                Err(e) => (e, BAD),
            }];
            return;
        }
        // прогноз боя — сразу, без задержки
        if let Selection::Unit(uid) = self.selection {
            if st.units.get(&uid).is_some_and(|u| Some(u.owner) == self.backend.viewer()) && st.check_attack(v, uid, h, k, true).is_ok() {
                if let Some(pv) = st.preview_attack(uid, h, k) {
                    fr.tooltip = self.preview_lines(&pv, true);
                    return;
                }
            }
        }
        if self.time - self.hover_since < self.settings.tooltip_delay || self.drag.is_some() {
            return;
        }
        let fs = st.map.index(h).map_or(2, |i| self.fog_state(st, i));
        if fs == 0 {
            fr.tooltip = vec![("Не разведано".into(), TEXT_DIM)];
            return;
        }
        let mut tip = vec![(t.terrain.name().to_string(), GILT)];
        if fs == 1 {
            tip.push(("Туман войны: войска не видны".into(), TEXT_DIM));
        }
        if t.oil {
            tip.push(("Нефть".into(), FUEL));
        }
        match t.slots[k] {
            Slot::Building(id) => {
                if let Some(b) = st.buildings.get(&id) {
                    tip.push((format!("{} ({})", b.kind.def().name, st.players[b.owner as usize].name), TEXT));
                    if Some(b.owner) == self.backend.viewer() {
                        if let Some(s) = self.econ.as_ref().and_then(|e| e.2.status.get(&id)) {
                            tip.push(if s.active { ("Работает".into(), GOOD) } else { (s.reason.unwrap_or("Простаивает").into(), BAD) });
                        }
                    }
                }
            }
            Slot::Unit(id) if fs == 2 || st.units.get(&id).is_some_and(|u| Some(u.owner) == self.backend.viewer()) => {
                if let Some(u) = st.units.get(&id) {
                    tip.push((format!("{} ({}) ОЗ {}/{}", u.kind.def().name, st.players[u.owner as usize].name, u.hp, u.kind.def().hp), TEXT));
                }
            }
            _ => {}
        }
        let nets: Vec<&str> = Infra::ALL.iter().filter(|x| t.has(**x)).map(|x| x.name()).collect();
        if !nets.is_empty() {
            tip.push((nets.join(", "), TEXT_DIM));
        }
        fr.tooltip = tip;
    }

    fn draw_tooltip(&self, fr: &Frame) {
        if fr.tooltip.is_empty() {
            return;
        }
        let w = fr.tooltip.iter().map(|(l, _)| self.gfx.text_w(l, 14, false)).fold(0.0, f32::max) + 24.0;
        let h = fr.tooltip.len() as f32 * 19.0 + 14.0;
        let m = mouse();
        let x = (m.x + 18.0).min(uw() - w - 4.0);
        let y = (m.y + 18.0).min(uh() - h - 4.0);
        panel(Rect::new(x, y, w, h));
        for (i, (l, c)) in fr.tooltip.iter().enumerate() {
            self.gfx.text(l, x + 12.0, y + 22.0 + i as f32 * 19.0, 14, *c, i == 0);
        }
    }

    // ---------- оверлеи ----------

    pub fn modal(&self, w: f32, h: f32) -> Rect {
        draw_rectangle(0.0, 0.0, uw(), uh(), Color::new(0.0, 0.02, 0.05, 0.72));
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        panel(r);
        r
    }

    fn draw_handover(&self, st: &GameState, p: u8, fr: &mut Frame) {
        let r = self.modal(460.0, 190.0);
        let pl = &st.players[p as usize];
        self.gfx.text_c("ПЕРЕДАЧА ХОДА", r.x + r.w / 2.0, r.y + 32.0, 16, GILT_DIM, true);
        self.gfx.text_c(&pl.name, r.x + r.w / 2.0, r.y + 72.0, 32, rgb(pl.color), true);
        self.gfx.text_c(&format!("Ход {}", st.turn), r.x + r.w / 2.0, r.y + 106.0, 15, TEXT_DIM, false);
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 90.0, r.y + 130.0, 180.0, 36.0), "Начать ход", true) {
            fr.actions.push(Action::Handover);
        }
    }

    fn draw_victory(&self, st: &GameState, w: Option<u8>, fr: &mut Frame) {
        use buildastrat_core::war::VictoryReason;
        let reason = st.outcome.as_ref().map(|o| o.reason);
        let winners: Vec<u8> = st.outcome.as_ref().map_or(w.into_iter().collect(), |o| o.winners.clone());
        let table = reason == Some(VictoryReason::Date);
        let alive: Vec<u8> = (0..st.players.len() as u8).filter(|p| !st.players[*p as usize].defeated).collect();
        let h = 230.0 + if table { alive.len() as f32 * 24.0 + 30.0 } else { 0.0 } + if winners.len() > 1 { 30.0 * (winners.len() - 1) as f32 } else { 0.0 };
        let r = self.modal(520.0, h);
        let viewer = self.backend.viewer();
        let (title, col) = match reason {
            Some(VictoryReason::NuclearWinter) => ("ЯДЕРНАЯ ЗИМА", BAD),
            _ if viewer.is_some_and(|v| winners.contains(&v)) => ("ПОБЕДА", GILT),
            _ if viewer.is_some() && !winners.is_empty() => ("ПОРАЖЕНИЕ", BAD),
            _ => ("ПАРТИЯ ОКОНЧЕНА", GILT),
        };
        self.gfx.text_c(title, r.x + r.w / 2.0, r.y + 40.0, 28, col, true);
        let mut y = r.y + 74.0;
        if let Some(rs) = reason {
            self.gfx.text_c(rs.name(), r.x + r.w / 2.0, y, 15, TEXT, false);
            y += 32.0;
        }
        if winners.is_empty() {
            for l in self.gfx.wrap("Пепел закрыл солнце, урожаи погибли. В ядерной войне не бывает победителей.", 14, r.w - 60.0) {
                self.gfx.text_c(&l, r.x + r.w / 2.0, y, 14, TEXT_DIM, false);
                y += 20.0;
            }
        }
        for p in &winners {
            let pl = &st.players[*p as usize];
            self.gfx.text_c(&pl.name, r.x + r.w / 2.0, y + 6.0, 24, rgb(pl.color), true);
            y += 30.0;
        }
        if table {
            y += 8.0;
            self.gfx.text(&format!("Очки в {} году", st.year()), r.x + 40.0, y, 14, GILT, true);
            y += 22.0;
            let mut rows: Vec<(i64, u8)> = st.outcome.as_ref().map_or(Vec::new(), |o| o.scores.iter().map(|(p, s)| (*s, *p)).collect());
            rows.sort_by(|a, b| b.cmp(a));
            for (sc, p) in rows {
                let pl = &st.players[p as usize];
                self.gfx.text(&pl.name, r.x + 40.0, y, 14, rgb(pl.color), true);
                self.gfx.text(&format!("{sc}  (престиж {})", pl.prestige), r.x + 260.0, y, 14, TEXT, false);
                y += 24.0;
            }
        }
        self.gfx.text_c(&format!("Ходов сыграно: {} · {} год", st.turn, st.year()), r.x + r.w / 2.0, r.y + r.h - 70.0, 13, TEXT_DIM, false);
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 210.0, r.y + r.h - 52.0, 200.0, 36.0), "Хроника партии", !st.history.is_empty()) {
            fr.actions.push(Action::Chronicle(0));
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 + 10.0, r.y + r.h - 52.0, 200.0, 36.0), "В главное меню", true) {
            fr.actions.push(Action::Request(Request::ToMenu));
        }
    }

    fn draw_help(&self, fr: &mut Frame) {
        let k = |b: Bind| key_name(self.settings.keys.get(b));
        let lines: Vec<(String, Color)> = vec![
            ("Управление", GILT),
            ("ЛКМ — выбрать юнит/здание/клетку; перетаскивание — сдвиг карты", TEXT),
            ("ПКМ — приказ выбранному юниту: идти в слот или атаковать (наведите — прогноз боя)", TEXT),
            ("Атаковать можно и своих — после предупреждения (огонь по своим)", TEXT),
            (&*format!("Колесо — масштаб · {}{}{}{}/стрелки — камера · {} — к мэрии", k(Bind::Up), k(Bind::Left), k(Bind::Down), k(Bind::Right), k(Bind::Home)), TEXT),
            (&*format!("{} — следующий ход · Esc — отмена/меню · {} — справка · {} — экран", k(Bind::EndTurn), k(Bind::Help), k(Bind::Fullscreen)), TEXT),
            (&*format!("{} — быстрое сохранение · автосохранение в начале вашего хода", k(Bind::QuickSave)), TEXT),
            ("", TEXT),
            ("Экономика", GILT),
            ("Большая клетка = 6 маленьких: в каждой здание или юнит.", TEXT),
            ("Здание работает, только если его клетка связана ДОРОГОЙ с мэрией.", TEXT),
            ("ЛЭП, водопровод и нефтепровод объединяют клетки в сети;", TEXT),
            ("в пределах одной клетки здания делят ресурсы и без сетей.", TEXT),
            ("Цепочка: нефтевышка → нефтепровод → НПЗ (+вода, +энергия) → топливо", TEXT),
            ("→ ТЭС даёт много энергии; топливо нужно и технике.", TEXT),
            ("Доход начисляется в конце вашего хода.", TEXT),
            ("Границ нет: строить можно в 3 клетках от мэрии и в 2 от города.", TEXT),
            ("Еда: жители (1 на 2 человек) и войска (1 на юнит) едят каждый ход;", TEXT),
            ("фермы и рыбный промысел кормят. Голод — жители уходят, войска слабеют.", TEXT),
            ("Рынок (вкладка магазина) и обмен с игроками (дипломатия) — для торговли.", TEXT),
            ("Туман войны: видно всё рядом с вашими городами, зданиями и войсками.", TEXT),
            ("", TEXT),
            ("Ход: все люди одновременно отдают приказы; после «Готово» всех они", TEXT),
            ("выполняются по очереди (конфликтующий более поздний — отменяется), потом ходят боты.", TEXT),
            ("Население: дома дают жителей; жители платят налоги, работают и идут в армию.", TEXT),
            ("Юниты лечатся только в клетке опорного пункта (с дорогой) или базы; лечение тратит снаряжение.", TEXT),
            ("Колонисты основывают новые города; сети можно тянуть и по чужой земле.", TEXT),
            ("", TEXT),
            ("Война и мир (реалистичные правила)", GILT),
            ("Войну объявляют в окне дипломатии; нападение без объявления — с тяжёлыми последствиями.", TEXT),
            ("Пакт о ненападении можно денонсировать: он действует ещё 3 хода. Нарушение — вероломство.", TEXT),
            ("Потеря мэрии не конец: столица переезжает в город. Нет городов — воюют партизаны.", TEXT),
            ("Воля к сопротивлению на нуле — капитуляция. Мир заключают по военному счёту.", TEXT),
            ("Победа: противники капитулировали, победа коалиции, экономика или очки к концу эпохи.", GOOD),
            ("Ядерная зима (слишком много ударов) — проигрывают все.", BAD),
        ]
        .into_iter()
        .map(|(a, c)| (a.to_string(), c))
        .collect();
        let r = self.modal(680.0, lines.len() as f32 * 22.0 + 80.0);
        for (i, (l, c)) in lines.iter().enumerate() {
            self.gfx.text(l, r.x + 24.0, r.y + 36.0 + i as f32 * 22.0, if *c == GILT { 17 } else { 14 }, *c, *c == GILT);
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 60.0, r.y + r.h - 42.0, 120.0, 30.0), "Закрыть", true) {
            fr.actions.push(Action::Help);
        }
    }

    fn draw_pause(&self, fr: &mut Frame) {
        let hosting = self.server.is_some();
        let r = self.modal(380.0, 424.0);
        self.gfx.text_c("ПАУЗА", r.x + r.w / 2.0, r.y + 38.0, 22, GILT, true);
        if !self.backend.is_local() {
            self.gfx.text_c("сетевая игра продолжается", r.x + r.w / 2.0, r.y + 62.0, 12, TEXT_DIM, false);
        }
        let menu_label = if hosting { "В меню (сервер остановится)" } else { "В главное меню" };
        let save_label = if self.can_save() { "Сохранить игру" } else { "Сохранить (только хост)" };
        let items: [(&str, Action); 6] = [
            ("Продолжить", Action::Pause(false)),
            (save_label, Action::Save),
            ("Настройки", Action::Request(Request::Settings)),
            ("Справка", Action::Help),
            (menu_label, Action::Request(Request::ToMenu)),
            ("Выйти из игры", Action::Request(Request::Quit)),
        ];
        let mut y = r.y + 84.0;
        for (label, act) in items {
            let enabled = !matches!(act, Action::Save) || self.can_save();
            if self.gfx.button_sized(Rect::new(r.x + 40.0, y, r.w - 80.0, 44.0), label, enabled, 15) {
                if matches!(act, Action::Help) {
                    fr.actions.push(Action::Pause(false));
                }
                fr.actions.push(act);
            }
            y += 54.0;
        }
    }

    fn preview_lines(&self, pv: &buildastrat_core::AttackPreview, hint: bool) -> Vec<(String, Color)> {
        let mut t = vec![(
            if pv.friendly { format!("Огонь по своим: {}", pv.target_name) } else { format!("Атака: {}", pv.target_name) },
            if pv.friendly { FUEL } else { BAD },
        )];
        t.push((format!("Урон цели: −{}  →  {}/{}", pv.damage, pv.target_hp, pv.target_max), TEXT));
        if pv.kills {
            t.push(("Цель будет уничтожена".into(), GOOD));
        }
        if pv.retaliation > 0 {
            t.push((format!("Ответный огонь: −{}  →  {}/{}", pv.retaliation, pv.attacker_hp, pv.attacker_max), if pv.dies { BAD } else { TEXT_DIM }));
        } else if !pv.kills {
            t.push(("Без ответного огня".into(), TEXT_DIM));
        }
        if pv.dies {
            t.push(("Ваш юнит погибнет!".into(), BAD));
        }
        if hint {
            t.push((if pv.friendly { "ПКМ — атаковать (с подтверждением)" } else { "ПКМ — атаковать" }.into(), TEXT_DIM));
        }
        t
    }

    fn draw_friendly_confirm(&self, st: &GameState, cmd: &Command, fr: &mut Frame) {
        let Command::Attack { unit, hex, slot, .. } = *cmd else { return };
        let pv = st.preview_attack(unit, hex, slot as usize);
        let r = self.modal(520.0, 300.0);
        self.gfx.text_c("ОГОНЬ ПО СВОИМ", r.x + r.w / 2.0, r.y + 36.0, 20, FUEL, true);
        let attacker = st.units.get(&unit).map_or("Юнит", |u| u.kind.def().name);
        let mut y = r.y + 70.0;
        if let Some(pv) = &pv {
            let what = if pv.target_name.starts_with('«') { format!("ваше здание {}", pv.target_name) } else { format!("ваш отряд «{}»", pv.target_name) };
            self.gfx.text_c(&format!("«{attacker}» откроет огонь по своим: {what}."), r.x + r.w / 2.0, y, 15, TEXT, false);
            y += 30.0;
            for (l, c) in self.preview_lines(pv, false).into_iter().skip(1) {
                self.gfx.text_c(&l, r.x + r.w / 2.0, y, 14, c, false);
                y += 22.0;
            }
        }
        self.gfx.text_c("Это нельзя отменить.", r.x + r.w / 2.0, r.y + r.h - 76.0, 13, TEXT_DIM, false);
        if self.gfx.button(Rect::new(r.x + 40.0, r.y + r.h - 54.0, 200.0, 36.0), "Отмена", true) {
            fr.actions.push(Action::FriendlyFire(false));
        }
        if self.gfx.button(Rect::new(r.x + r.w - 240.0, r.y + r.h - 54.0, 200.0, 36.0), "Атаковать", true) {
            fr.actions.push(Action::FriendlyFire(true));
        }
    }
}

/// Когда придёт годовой бюджет (доходы, выпуск, наука, рост).
fn budget_note(st: &GameState) -> String {
    match st.turns_to_budget() {
        _ if st.turns_per_year() == 1 => "Бюджет — каждый ход".into(),
        0 => "Годовой бюджет — в конце этого хода".into(),
        n => format!("Годовой бюджет — в конце IV кв. (ещё {n} ход. после этого)"),
    }
}
