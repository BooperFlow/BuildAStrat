//! Понимать большую державу: слои карты, обзор (города, дивизии, аэродромы,
//! проекты), графики по ходам, справочник по всем правилам и сводка хода.

use crate::game::{Action, App, Frame, Selection};
use crate::gfx::*;
use crate::icons::*;
use crate::theme::*;
use crate::view::*;
use buildastrat_core::defs::{BuildingKind, Infra, UnitKind};
use buildastrat_core::tech::Tech;
use buildastrat_core::{GameState, Hex};
use macroquad::prelude::*;
use std::collections::HashMap;

/// Слои карты.
pub const LAYERS: [&str; 8] = ["Нет слоя", "Энергосеть", "Население", "Привлекательность", "Логистика", "Политика", "Фронт", "Давность разведки"];

fn tri_fill(c: Vec2, s: f32, col: Color) {
    for k in 0..6 {
        draw_triangle(c, c + corner(k) * s, c + corner(k + 1) * s, col);
    }
}

impl App {
    /// Чья клетка: ближайший город в 3 клетках (по видимым городам).
    pub fn control_map(&self, st: &GameState) -> HashMap<usize, u8> {
        let mut out: HashMap<usize, (i32, u8)> = HashMap::new();
        for b in st.buildings.values().filter(|b| b.kind.is_city()) {
            let r = if b.kind == BuildingKind::CityHall { 3 } else { 2 };
            for h in b.hex.range(r) {
                if let Some(i) = st.map.index(h) {
                    let d = st.map.dist(h, b.hex);
                    if out.get(&i).is_none_or(|x| d < x.0) {
                        out.insert(i, (d, b.owner));
                    }
                }
            }
        }
        out.into_iter().map(|(i, (_, o))| (i, o)).collect()
    }

    /// Нарисовать выбранный слой поверх местности.
    pub fn draw_layer(&self, st: &GameState, known: &[(usize, Hex, Vec2)], s: f32) {
        let Some(v) = self.backend.viewer() else { return };
        match self.layer {
            1 => {
                // энергосети: зелёная — избыток, красная — нехватка
                let comp = st.network_components(Infra::PowerLine, v);
                let status = self.econ.as_ref().map(|e| &e.2.status);
                let mut bal: HashMap<u32, i32> = HashMap::new();
                for b in st.buildings.values().filter(|b| b.owner == v) {
                    let Some(i) = st.map.index(b.hex) else { continue };
                    let on = status.and_then(|s| s.get(&b.id)).is_none_or(|s| s.active);
                    let d = b.kind.def();
                    *bal.entry(comp[i]).or_default() += if on { d.power_out } else { 0 } - d.power_in;
                }
                for &(i, _, c) in known {
                    if !st.map.tiles[i].has(Infra::PowerLine) || st.map.tiles[i].infra_by() != Some(v) {
                        continue;
                    }
                    let b = bal.get(&comp[i]).copied().unwrap_or(0);
                    tri_fill(c, s, if b >= 0 { Color::new(0.2, 0.9, 0.3, 0.30) } else { Color::new(1.0, 0.2, 0.15, 0.40) });
                }
            }
            2 | 3 => {
                let Some(e) = self.econ.as_ref() else { return };
                for &(i, h, c) in known {
                    let Some(city) = st.city_for(v, h).filter(|c| st.buildings.get(c).is_some_and(|b| st.map.dist(b.hex, h) <= 3)) else { continue };
                    let Some(r) = e.2.cities.get(&city) else { continue };
                    let col = if self.layer == 2 {
                        let fill = (r.pop as f32 / r.cap.max(1) as f32).clamp(0.0, 1.2);
                        Color::new(0.3, 0.5, 1.0, 0.12 + fill * 0.3)
                    } else if r.attract >= 2 {
                        Color::new(0.2, 0.9, 0.3, 0.12 + r.attract as f32 * 0.03)
                    } else if r.attract <= -2 {
                        Color::new(1.0, 0.25, 0.15, 0.12 - r.attract as f32 * 0.03)
                    } else {
                        Color::new(0.9, 0.9, 0.5, 0.12)
                    };
                    let _ = i;
                    tri_fill(c, s, col);
                }
            }
            4 => {
                // логистика: свои дороги и рельсы, связанные с городами; города без связи со столицей
                let road = st.road_connected(v);
                for &(i, _, c) in known {
                    let t = &st.map.tiles[i];
                    if t.infra_by() != Some(v) || !(t.has(Infra::Road) || t.has(Infra::Rail)) {
                        continue;
                    }
                    let col = if t.has(Infra::Rail) {
                        Color::new(0.95, 0.75, 0.2, 0.35)
                    } else if road[i] {
                        Color::new(0.2, 0.9, 0.3, 0.25)
                    } else {
                        Color::new(1.0, 0.25, 0.15, 0.35)
                    };
                    tri_fill(c, s, col);
                }
                for b in st.cities_of(v) {
                    if st.seat_city(v) != Some(b.id) && st.city_link(v, b.id).is_none() {
                        let c = self.hex_screen(b.hex);
                        draw_circle_lines(c.x, c.y, s * 1.1, 4.0, BAD);
                    }
                }
            }
            5 | 6 => {
                let ctl = self.control_map(st);
                for &(i, h, c) in known {
                    let Some(&o) = ctl.get(&i) else { continue };
                    if self.layer == 5 {
                        let mut col = rgb(st.players[o as usize].color);
                        col.a = if o == v { 0.22 } else if st.at_war(v, o) && st.victory.realistic { 0.38 } else { 0.18 };
                        tri_fill(c, s, col);
                    } else {
                        // линия фронта: соседние клетки воюющих держав
                        for k in 0..6 {
                            let n = st.map.canon(h.neighbor(k));
                            if let Some(&on) = st.map.index(n).and_then(|j| ctl.get(&j)) {
                                if on != o && st.at_war(o, on) && st.victory.realistic {
                                    let (a, b) = (c + corner(k) * s, c + corner(k + 1) * s);
                                    draw_line(a.x, a.y, b.x, b.y, 4.0, Color::new(0.9, 0.1, 0.1, 0.9));
                                }
                            }
                        }
                    }
                }
            }
            7 => {
                for &(i, _, c) in known {
                    if let Some(n) = st.seen_ago(v, i).filter(|n| *n > 0) {
                        tri_fill(c, s, Color::new(0.0, 0.0, 0.0, (n as f32 * 0.04).min(0.5)));
                        if s > 30.0 {
                            self.gfx.text_c(&n.to_string(), c.x, c.y, 12, TEXT_DIM, false);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Панель инструментов над миникартой: слои, обзор, графики, справочник.
    pub fn draw_toolbar(&self, st: &GameState, fr: &mut Frame, mm: Rect) {
        let labels = [("Слой ▾", 0u8), ("Обзор", 1), ("Графики", 2), ("Справочник", 3)];
        // справа сверху, под «Требует внимания»: не мешает кнопке хода и миникарте
        let need = labels.iter().map(|(l, _)| self.gfx.text_w(l, 11, true)).fold(0.0, f32::max) + 18.0;
        let w = if crate::gfx::compact() { (mm.w - 6.0 * 3.0) / 4.0 } else { ((mm.w - 6.0 * 3.0) / 4.0).max(need) };
        let y = if crate::gfx::compact() { mm.y - 34.0 } else { 38.0 + 46.0 };
        let x0 = if crate::gfx::compact() { mm.x } else { uw() - 10.0 - (w * 4.0 + 18.0) };
        for (k, (l, id)) in labels.iter().enumerate() {
            let r = Rect::new(x0 + k as f32 * (w + 6.0), y, w, 28.0);
            fr.rects.push(r);
            let label = if *id == 0 && self.layer > 0 { format!("{} ▾", LAYERS[self.layer as usize]) } else { l.to_string() };
            if self.gfx.button_sized(r, &label, true, 11) {
                fr.actions.push(match id {
                    0 => Action::Dropdown(if self.dropdown == Some((249, 11)) { None } else { Some((249, 11)) }),
                    1 => Action::Window(1),
                    2 => Action::Window(2),
                    _ => Action::Window(3),
                });
            }
            if *id == 0 && self.dropdown == Some((249, 11)) {
                let items = LAYERS.iter().enumerate().map(|(i, n)| (format!("{i} · {n}"), self.layer != i as u8, Action::Layer(i as u8))).collect();
                fr.overlay = Some((r, items));
            }
        }
        let _ = st;
    }

    /// Обзор державы: города, дивизии, аэродромы, проекты — щелчок ведёт к объекту.
    pub fn draw_outliner(&self, st: &GameState, fr: &mut Frame) {
        let Some(v) = self.backend.viewer() else { return };
        let r = self.modal(640.0_f32.min(uw() - 16.0), (uh() - 80.0).min(640.0));
        self.gfx.text("ОБЗОР ДЕРЖАВЫ", r.x + 24.0, r.y + 34.0, 20, GILT, true);
        let mut rows: Vec<(String, Color, Action)> = Vec::new();
        let econ = self.econ.as_ref().map(|e| &e.2);
        for c in st.cities_of(v) {
            let rep = econ.and_then(|e| e.cities.get(&c.id));
            let txt = match rep {
                Some(r) => format!("{} {} — жители {}/{}, работа {}/{}, привлекательность {:+}", if st.seat_city(v) == Some(c.id) { "★" } else { "·" }, c.name, r.pop, r.cap, r.jobs_used, r.jobs, r.attract),
                None => format!("· {}", c.name),
            };
            rows.push((txt, TEXT, Action::Focus(Selection::Building(c.id), hex_center(c.hex))));
        }
        let mut divs: Vec<u32> = st.units.values().filter(|u| u.owner == v).filter_map(|u| u.division).collect();
        divs.sort();
        divs.dedup();
        for d in divs {
            let us = st.division_units(d);
            if let Some(u) = us.first().and_then(|id| st.units.get(id)) {
                rows.push((format!("⚑ Дивизия из {} отрядов", us.len()), GILT, Action::Focus(Selection::Unit(u.id), hex_center(u.hex))));
            }
        }
        for b in st.buildings.values().filter(|b| b.owner == v && b.kind == BuildingKind::Airfield) {
            rows.push((format!("✈ Аэродром: самолётов {}", st.planes_at(b.id).len()), TEXT, Action::Focus(Selection::Building(b.id), hex_center(b.hex))));
        }
        let me = &st.players[v as usize];
        if let Some(p) = me.project {
            rows.push((format!("★ {}: готово через {} х.", p.kind.name(), p.done_at.saturating_sub(st.turn)), SCIENCE, Action::Tech(true)));
        }
        let idle = st.units.values().filter(|u| u.owner == v && u.aboard.is_none() && u.moves == u.kind.def().moves && !u.attacked && u.waypoint.is_none()).count();
        rows.push((format!("Юнитов без приказа: {idle} · всего войск: {}", st.units.values().filter(|u| u.owner == v).count()), TEXT_DIM, Action::Window(0)));
        let mut y = r.y + 56.0;
        for (t, c, a) in rows {
            if y > r.y + r.h - 60.0 {
                break;
            }
            let rr = Rect::new(r.x + 16.0, y, r.w - 32.0, 26.0);
            if rr.contains(umouse()) {
                draw_rectangle(rr.x, rr.y, rr.w, rr.h, PANEL_HI);
                if left_click() {
                    fr.actions.push(a);
                    fr.actions.push(Action::Window(0));
                }
            }
            self.gfx.text(&t, rr.x + 8.0, rr.y + 18.0, 13, c, false);
            y += 28.0;
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 80.0, r.y + r.h - 46.0, 160.0, 32.0), "Закрыть", true) {
            fr.actions.push(Action::Window(0));
        }
    }

    /// Графики по ходам: деньги, жители, армия, наука (чужие — по данным разведки).
    pub fn draw_graphs(&self, st: &GameState, fr: &mut Frame) {
        let r = self.modal(820.0_f32.min(uw() - 16.0), (uh() - 80.0).min(560.0));
        self.gfx.text("ГРАФИКИ", r.x + 24.0, r.y + 34.0, 20, GILT, true);
        self.gfx.text("Чужие державы — только то, что знает разведка", r.x + 160.0, r.y + 32.0, 12, TEXT_DIM, false);
        let h = &st.history;
        let charts: [(&str, fn(&buildastrat_core::state::TurnStats) -> &Vec<i64>); 4] = [("Деньги", |s| &s.money), ("Жители", |s| &s.pop), ("Армия", |s| &s.army), ("Наука", |s| &s.science)];
        let (cw, ch) = ((r.w - 72.0) / 2.0, (r.h - 130.0) / 2.0);
        for (k, (name, get)) in charts.iter().enumerate() {
            let cr = Rect::new(r.x + 24.0 + (k % 2) as f32 * (cw + 24.0), r.y + 56.0 + (k / 2) as f32 * (ch + 16.0), cw, ch);
            draw_rectangle(cr.x, cr.y, cr.w, cr.h, Color::new(0.03, 0.06, 0.1, 1.0));
            draw_rectangle_lines(cr.x, cr.y, cr.w, cr.h, 1.0, GILT_DIM);
            self.gfx.text(name, cr.x + 8.0, cr.y + 16.0, 13, GILT, true);
            if h.len() < 2 {
                continue;
            }
            let max = h.iter().flat_map(|s| get(s).iter().copied()).max().unwrap_or(1).max(1) as f32;
            for p in 0..st.players.len() {
                let col = rgb(st.players[p].color);
                let pts: Vec<Vec2> = h
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| get(s).get(p).map(|v| vec2(cr.x + 6.0 + (cr.w - 12.0) * i as f32 / (h.len() - 1) as f32, cr.y + cr.h - 6.0 - (cr.h - 28.0) * (*v as f32 / max))))
                    .collect();
                for w in pts.windows(2) {
                    draw_line(w[0].x, w[0].y, w[1].x, w[1].y, 2.0, col);
                }
            }
            self.gfx.text(&format!("до {}", max as i64), cr.x + cr.w - 70.0, cr.y + 16.0, 11, TEXT_DIM, false);
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 80.0, r.y + r.h - 46.0, 160.0, 32.0), "Закрыть", true) {
            fr.actions.push(Action::Window(0));
        }
    }

    /// Справочник: юниты, здания, технологии, механики.
    pub fn draw_handbook(&self, st: &GameState, fr: &mut Frame) {
        let r = self.modal(900.0_f32.min(uw() - 16.0), (uh() - 60.0).min(720.0));
        self.gfx.text("СПРАВОЧНИК", r.x + 24.0, r.y + 34.0, 20, GILT, true);
        let tabs = ["Юниты", "Здания", "Технологии", "Механики"];
        for (i, t) in tabs.iter().enumerate() {
            let tr = Rect::new(r.x + 200.0 + i as f32 * 120.0, r.y + 14.0, 112.0, 30.0);
            let label = if self.handbook_tab == i { format!("● {t}") } else { t.to_string() };
            if self.gfx.button_sized(tr, &label, true, 12) {
                fr.actions.push(Action::HandbookTab(i));
            }
        }
        let mut lines: Vec<(String, Color, Option<(bool, u32)>)> = Vec::new();
        match self.handbook_tab {
            0 => {
                for k in UnitKind::SHOP {
                    let d = k.def();
                    lines.push((format!("{} — {} $, {} снар., {} стали", d.name, d.cost, d.equipment, d.steel), GILT, Some((false, k as u32))));
                    lines.push((format!("  ОЗ {} · атака {} · бронебойность {} · защита {} · дальность {} · ход {} · обзор {}{}", d.hp, d.atk, d.pierce, d.def, d.range, d.moves / 2, d.sight, if d.armored { " · броня" } else { "" }), TEXT, None));
                    for l in self.gfx.wrap(d.desc, 12, r.w - 80.0) {
                        lines.push((format!("  {l}"), TEXT_DIM, None));
                    }
                    if let Some(t) = d.tech {
                        lines.push((format!("  Открывает: «{}»", t.def().name), SCIENCE, None));
                    }
                }
            }
            1 => {
                for k in BuildingKind::SHOP {
                    let d = k.def();
                    lines.push((format!("{} — {} $, {} стали, рабочих {}", d.name, d.cost, d.steel, d.workers), GILT, Some((true, k as u32))));
                    for l in self.gfx.wrap(d.desc, 12, r.w - 80.0) {
                        lines.push((format!("  {l}"), TEXT_DIM, None));
                    }
                }
            }
            2 => {
                let me = self.backend.viewer();
                for t in Tech::ALL {
                    let d = t.def();
                    let cost = me.map_or(d.cost, |v| st.research_cost(v, t));
                    lines.push((format!("{} ({}) — {cost} очков", d.name, d.year), GILT, None));
                    lines.push((format!("  {}", d.desc), TEXT_DIM, None));
                }
            }
            _ => {
                for (h, body) in MECHANICS {
                    lines.push((h.to_string(), GILT, None));
                    for l in self.gfx.wrap(body, 13, r.w - 80.0) {
                        lines.push((format!("  {l}"), TEXT, None));
                    }
                }
                // журнал изменений баланса — из файла баланса
                let log = buildastrat_core::balance::changelog();
                if !log.is_empty() {
                    lines.push(("Изменения баланса".to_string(), GILT, None));
                    for (ver, text) in log.iter().rev() {
                        for (n, l) in self.gfx.wrap(&format!("{ver}: {text}"), 13, r.w - 80.0).into_iter().enumerate() {
                            lines.push((format!("  {l}"), if n == 0 { TEXT } else { TEXT_DIM }, None));
                        }
                    }
                }
            }
        }
        let view = Rect::new(r.x + 16.0, r.y + 56.0, r.w - 32.0, r.h - 112.0);
        let row = 18.0;
        let max_scroll = (lines.len() as f32 * row - view.h).max(0.0);
        let scroll = self.handbook_scroll.clamp(0.0, max_scroll);
        if view.contains(umouse()) {
            let (_, wy) = mouse_wheel();
            if wy != 0.0 {
                fr.actions.push(Action::HandbookScroll((scroll - wy.signum() * row * 4.0).clamp(0.0, max_scroll)));
            }
        }
        for (i, (l, c, icon)) in lines.iter().enumerate() {
            let y = view.y + i as f32 * row - scroll;
            if y < view.y || y > view.y + view.h - row {
                continue;
            }
            let mut x = view.x + 8.0;
            if let Some((b, k)) = icon {
                let ic = vec2(x + 8.0, y + 6.0);
                if *b {
                    if let Some(kind) = BuildingKind::SHOP.iter().find(|x| **x as u32 == *k) {
                        building_icon(*kind, ic, 7.0);
                    }
                } else if let Some(kind) = UnitKind::SHOP.iter().find(|x| **x as u32 == *k) {
                    draw_circle(ic.x, ic.y, 8.0, GILT_DIM);
                    unit_icon(*kind, ic, 6.0, WHITE);
                }
                x += 22.0;
            }
            self.gfx.text(l, x, y + 12.0, if *c == GILT { 14 } else { 12 }, *c, *c == GILT);
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 80.0, r.y + r.h - 46.0, 160.0, 32.0), "Закрыть", true) {
            fr.actions.push(Action::Window(0));
        }
    }

    /// Сводка в начале хода: что случилось, пока вы ждали.
    pub fn draw_summary(&self, fr: &mut Frame) {
        let lines: Vec<&(String, Color)> = self.summary.iter().rev().take(14).collect();
        let h = 110.0 + lines.len() as f32 * 20.0;
        let r = self.modal(620.0_f32.min(uw() - 16.0), h);
        self.gfx.text("СВОДКА ХОДА", r.x + 24.0, r.y + 34.0, 20, GILT, true);
        let mut y = r.y + 60.0;
        for (t, c) in lines.into_iter().rev() {
            let t: String = t.chars().take(90).collect();
            self.gfx.text(&t, r.x + 24.0, y, 13, *c, false);
            y += 20.0;
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 80.0, r.y + r.h - 44.0, 160.0, 32.0), "Ясно", true) {
            fr.actions.push(Action::Window(0));
        }
    }
}

impl App {
    /// Хроника: карта городов и линий фронта по ходам (вся карта — после партии).
    pub fn draw_chronicle(&self, st: &GameState, fr: &mut Frame) {
        let r = self.modal((uw() - 40.0).min(1000.0), (uh() - 40.0).min(700.0));
        self.gfx.text("ХРОНИКА ПАРТИИ", r.x + 24.0, r.y + 34.0, 20, GILT, true);
        let h = &st.history;
        if h.is_empty() {
            return;
        }
        let t = self.chron.min(h.len() - 1);
        let snap = &h[t];
        self.gfx.text(&format!("Ход {} · {} год", snap.turn, buildastrat_core::war::FIRST_YEAR + snap.turn), r.x + 260.0, r.y + 32.0, 16, TEXT, true);
        let area = Rect::new(r.x + 20.0, r.y + 52.0, r.w - 40.0, r.h - 130.0);
        let (mn, mx) = st.map.hexes().map(hex_center).fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), c| (a.min(c), b.max(c)));
        let span = mx - mn + Vec2::splat(HEX * 2.0);
        let sc = (area.w / span.x).min(area.h / span.y);
        let off = vec2(area.x, area.y) + (vec2(area.w, area.h) - span * sc) * 0.5;
        // кому принадлежала земля: ближайший город того хода
        for (i, tile) in st.map.tiles.iter().enumerate() {
            let hx = st.map.hex_at(i);
            let c = off + (hex_center(hx) - mn + Vec2::splat(HEX)) * sc;
            let mut col = terrain_color(tile.terrain);
            if let Some((o, _)) = snap.cities.iter().filter(|(_, ch)| st.map.dist(*ch, hx) <= 3).min_by_key(|(_, ch)| st.map.dist(*ch, hx)) {
                let pc = rgb(st.players[*o as usize].color);
                col = Color::new(col.r * 0.5 + pc.r * 0.5, col.g * 0.5 + pc.g * 0.5, col.b * 0.5 + pc.b * 0.5, 1.0);
            }
            draw_poly(c.x, c.y, 6, HEX * sc * 1.05, 30.0, col);
        }
        for (o, ch) in &snap.cities {
            let c = off + (hex_center(*ch) - mn + Vec2::splat(HEX)) * sc;
            draw_circle(c.x, c.y, (HEX * sc * 0.6).max(3.0), rgb(st.players[*o as usize].color));
            draw_circle_lines(c.x, c.y, (HEX * sc * 0.6).max(3.0), 1.5, BLACK);
        }
        // ползунок времени
        let bar = Rect::new(r.x + 120.0, r.y + r.h - 64.0, r.w - 240.0, 20.0);
        draw_rectangle(bar.x, bar.y + 8.0, bar.w, 4.0, GILT_DIM);
        let k = t as f32 / (h.len() - 1).max(1) as f32;
        draw_circle(bar.x + bar.w * k, bar.y + 10.0, 8.0, GILT);
        if bar.contains(umouse()) && is_mouse_button_down(MouseButton::Left) {
            let nk = ((umouse().x - bar.x) / bar.w).clamp(0.0, 1.0);
            let nt = (nk * (h.len() - 1) as f32).round() as usize;
            if nt != t {
                fr.actions.push(Action::Chronicle(nt));
            }
        }
        if self.gfx.button(Rect::new(r.x + 20.0, r.y + r.h - 70.0, 90.0, 30.0), "◀", t > 0) {
            fr.actions.push(Action::Chronicle(t.saturating_sub(1)));
        }
        if self.gfx.button(Rect::new(r.x + r.w - 110.0, r.y + r.h - 70.0, 90.0, 30.0), "▶", t + 1 < h.len()) {
            fr.actions.push(Action::Chronicle(t + 1));
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 80.0, r.y + r.h - 38.0, 160.0, 30.0), "Закрыть", true) {
            fr.actions.push(Action::Window(0));
        }
    }
}

/// Справочник по механикам (кратко).
const MECHANICS: [(&str, &str); 13] = [
    ("Ремонт", "Повреждённое здание ремонтируется из меню «Действия»: каждый ход +25% прочности за деньги и сталь; пока рядом враг, ремонт стоит. Здание меньше чем с половиной прочности работает вполсилы."),
    ("Ход и приказы", "Все люди отдают приказы одновременно; после «Готово» они выполняются по порядку отдачи, затем ходят компьютеры. В реальном времени — без ходов, экономика считается циклами по 20 секунд."),
    ("Население", "Жители живут в городах: у каждого города своя вместимость, работа и привлекательность. Здания работают на город, в чьей зоне стоят. Жители переезжают по дорогам в лучшие города; потерянный город даёт беженцев; захваченные города нелояльны и платят меньше."),
    ("Логистика", "Заводы городов кладут товар на местный склад; в общий склад столицы его везут грузовики (12 ед., 4 клетки за ход) и поезда (40 ед., 12 клеток; нужен ж/д вокзал и у города, и у столицы). Склады ограничены — излишки пропадают. Враг у дороги перехватывает груз; подорванная дорога останавливает подвоз. Месторождения иссякают после 1000 единиц."),
    ("Энергия", "Станции питают свою сеть ЛЭП. При нехватке здания с половиной энергии работают на половинной мощности, без неё — стоят. Приоритет снабжения задаётся в дипломатии (политика). «Энергосистемы» +25% выработки, «Энергосбережение» −20% потребления."),
    ("Бой", "Против брони важна бронебойность. Защиту дают местность, реки, окопы (до +2, юнит должен постоять), ДОТ и город. Отвечают огнём все юниты атакованной клетки, артиллерию бьёт артиллерия. Крепкий отряд, разбитый одним ударом, отступает. Рядом с врагом движение останавливается (зона контроля)."),
    ("Дивизии", "До 6 отрядов в одной клетке сводятся в дивизию: она ходит целиком со скоростью самого медленного, урон считается по каждому отряду."),
    ("Авиация", "Самолёты базируются на аэродромах и авианосцах и действуют вылетами в радиусе 6–8 клеток (реактивные — дальше). Истребители, ПВО и зенитки сбивают их; шансы складываются, промахи копятся. Свои истребители сопровождения связывают истребители врага."),
    ("Флот", "Береговые батареи стреляют сами. Вражеский флот у порта или верфи — блокада. Корабли дальше 10 клеток от своих портов изнашиваются. Морские конвои возят товар между портами; их топят вражеские корабли."),
    ("Война и мир", "Войну объявляют; нападение без объявления и нарушение договора возможны, но дорого стоят. Мир — по военному счёту, затем перемирие. Есть пакты с денонсацией, гарантии, ультиматумы, нейтралитет, ленд-лиз, разведка, санкции ООН с правом вето."),
    ("Воля и столица", "Воля к сопротивлению падает от потерь, голода, оккупации, ударов; на нуле — капитуляция. Потеря мэрии переносит столицу в город; без городов воюют партизаны."),
    ("Наука", "Опережать своё время дорого, догонять — дешевле. Несколько направлений сразу (больше с НИИ и университетами). Бомба — только национальным «Атомным проектом»; есть космос и канал."),
    ("Победа", "Капитуляция или выбывание всех противников, победа коалиции, экономика (по желанию), очки к концу эпохи. Слишком много ядерных ударов — ядерная зима, проигрывают все."),
];
