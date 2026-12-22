//! Отрисовка карты. Всё в экранных координатах, только видимые клетки.

use crate::icons::*;
use crate::theme::*;
use crate::view::*;
use crate::game::{App, Selection, Tool};
use crate::mapcache::Layer;
use buildastrat_core::{BuildingKind, GameState, Hex, Infra, Slot};
use macroquad::prelude::*;

pub(crate) fn tri(c: Vec2, s: f32, k: usize, col: Color) {
    draw_triangle(c, c + corner(k) * s, c + corner(k + 1) * s, col);
}

pub(crate) fn fill_hex(c: Vec2, s: f32, col: Color) {
    (0..6).for_each(|k| tri(c, s, k, col));
}

pub(crate) fn tri_outline(c: Vec2, s: f32, k: usize, t: f32, col: Color) {
    let (a, b) = (c + corner(k) * s * 0.97, c + corner(k + 1) * s * 0.97);
    let cc = c + (corner(k) + corner(k + 1)) * s * 0.06;
    for (p, q) in [(cc, a), (a, b), (b, cc)] {
        draw_line(p.x, p.y, q.x, q.y, t, col);
    }
}

pub(crate) fn line(a: Vec2, b: Vec2, t: f32, col: Color) {
    draw_line(a.x, a.y, b.x, b.y, t, col);
}

/// Смещение «полосы» каждой сети от центра клетки, чтобы сети не накладывались.
pub(crate) fn lane(kind: Infra) -> Vec2 {
    match kind {
        Infra::Road => vec2(0.0, 0.0),
        Infra::PowerLine => vec2(0.0, -0.24),
        Infra::WaterPipe => vec2(-0.2, 0.13),
        Infra::OilPipe => vec2(0.2, 0.13),
        Infra::Rail => vec2(0.0, 0.26),
    }
}

impl App {
    pub fn draw_map(&self, st: &GameState) {
        if !self.view.flat {
            return self.draw_map_3d(st);
        }
        let z = self.view.zoom;
        let s = HEX * z;
        let (sw, sh) = (screen_width(), screen_height());
        // на глобусе карта рисуется копиями слева и справа
        let copies: &[f32] = if self.wrap_w > 0.0 { &[-1.0, 0.0, 1.0] } else { &[0.0] };
        let visible: Vec<(usize, Hex, Vec2)> = (0..st.map.tiles.len())
            .flat_map(|i| copies.iter().map(move |k| (i, *k)))
            .filter_map(|(i, k)| {
                let h = st.map.hex_at(i);
                let shift = (self.view.pos.x / self.wrap_w.max(1.0)).round() * self.wrap_w;
                let c = self.view.w2s(hex_center(h) + vec2(k * self.wrap_w + shift, 0.0));
                (c.x > -s * 1.5 && c.y > -s * 1.5 && c.x < sw + s * 1.5 && c.y < sh + s * 1.5).then_some((i, h, c))
            })
            .collect();
        let detail = z > 0.42;
        let fog: Vec<u8> = (0..st.map.tiles.len()).map(|i| self.fog_state(st, i)).collect();
        let visible: Vec<(usize, Hex, Vec2)> = visible.into_iter().collect();
        let known: Vec<(usize, Hex, Vec2)> = visible.iter().copied().filter(|(i, _, _)| fog[*i] > 0).collect();
        let (show_grid, show_decor, show_banners) = (self.settings.show_grid, self.settings.show_decor, self.settings.show_banners);
        let viewer = self.backend.viewer();

        // 1–3. Местность, декор, реки и сетка — из кэша (готовые сетки, только видимые блоки).
        {
            let mut cache = self.map_cache.borrow_mut();
            cache.ensure(st, viewer, &fog, z, show_grid, show_decor, false, |i| viewer.and_then(|v| st.seen_ago(v, i)).unwrap_or(0));
            cache.draw(&self.view, self.wrap_w, Layer::Base);
            if detail && show_decor {
                cache.draw(&self.view, self.wrap_w, Layer::Decor);
            }
        }
        self.draw_layer(st, &known, s);
        {
            let mut cache = self.map_cache.borrow_mut();
            if detail && show_grid {
                cache.draw(&self.view, self.wrap_w, Layer::Spokes);
            }
            cache.draw(&self.view, self.wrap_w, Layer::Lines);
        }
        // руины разрушенных мэрий (статичные, без анимации)
        for pl in &st.players {
            let Some(rh) = pl.old_capital else { continue };
            for &(i, h, c) in known.iter().filter(|(_, h, _)| *h == rh) {
                if st.map.tiles[i].slots.iter().any(|x| matches!(x, Slot::Building(_))) {
                    continue;
                }
                let _ = h;
                let stone = Color::from_rgba(150, 140, 125, 255);
                let dark = Color::from_rgba(80, 74, 66, 255);
                for (dx, dy, r) in [(-0.35, 0.2, 0.22), (0.1, 0.3, 0.26), (0.38, 0.05, 0.18), (-0.1, -0.2, 0.2), (0.25, -0.35, 0.14)] {
                    draw_poly(c.x + dx * s, c.y + dy * s, 5, r * s, 17.0, if r > 0.2 { stone } else { dark });
                }
                // обломок колонны и флаг владельца
                draw_rectangle(c.x - 0.5 * s, c.y - 0.45 * s, 0.1 * s, 0.4 * s, Color::from_rgba(200, 192, 172, 255));
                draw_line(c.x + 0.5 * s, c.y - 0.1 * s, c.x + 0.5 * s, c.y - 0.6 * s, 1.5, dark);
                draw_rectangle(c.x + 0.5 * s, c.y - 0.6 * s, 0.22 * s, 0.13 * s, rgb(pl.color));
            }
        }
        // 4. Границ нет. При выбранной постройке — зона строительства у своих городов.
        let building_tool = matches!(self.tool, Some(Tool::Build(_) | Tool::Infra(_) | Tool::Unit(_)));
        if let (true, Some(v)) = (building_tool, viewer) {
            let col = rgb(st.players[v as usize].color);
            for &(_, h, c) in &known {
                if !st.in_reach(v, h) {
                    continue;
                }
                fill_hex(c, s, alpha(col, 0.08));
                for k in 0..6 {
                    if !st.in_reach(v, st.map.canon(h.neighbor(k))) {
                        line(c + corner(k) * s * 0.95, c + corner(k + 1) * s * 0.95, (3.0 * z).max(1.5), alpha(col, 0.75));
                    }
                }
            }
        }
        // 5. Сети.
        for kind in Infra::ALL {
            for &(i, h, c) in &known {
                let t = &st.map.tiles[i];
                if !t.has(kind) {
                    continue;
                }
                let lc = c + lane(kind) * s;
                let mut any = false;
                for k in 0..6 {
                    let nb = h.neighbor(k);
                    if st.map.get(nb).is_some_and(|n| n.has(kind)) && st.map.index(nb).is_some_and(|j| fog[j] > 0) {
                        any = true;
                        let nc = c + (hex_center(h.neighbor(k)) - hex_center(h)) * z + lane(kind) * s;
                        infra_segment(kind, lc, (lc + nc) * 0.5, z);
                    }
                }
                infra_node(kind, lc, z, any);
            }
        }
        // 6. Нефть.
        for &(i, _, c) in &known {
            if st.map.tiles[i].oil {
                res_icon(Res::Crude, c + vec2(0.0, 0.42) * s, s * 0.11);
            }
            if let Some(d) = st.map.tiles[i].deposit {
                if detail {
                    draw_circle(c.x, c.y - 0.42 * s, s * 0.13, Color::new(0.95, 0.92, 0.85, 0.85));
                }
                deposit_icon(d, c + vec2(0.0, -0.42) * s, s * 0.11);
            }
        }
        // 7. Подсветка: досягаемость выбранного юнита, цели атаки.
        if let (Selection::Unit(uid), Some((_, _, reach)), false) = (self.selection, &self.reach, st.is_realtime()) {
            if let Some(u) = st.units.get(&uid) {
                let mine = viewer == Some(u.owner);
                if mine && u.moves > 0 {
                    for h in reach.keys() {
                        let c = self.hex_screen(*h);
                        if *h != u.hex {
                            fill_hex(c, s, Color::new(0.55, 0.85, 1.0, 0.22));
                        }
                        // контур зоны хода
                        for k in 0..6 {
                            if !reach.contains_key(&h.neighbor(k)) {
                                line(c + corner(k) * s * 0.96, c + corner(k + 1) * s * 0.96, (3.0 * z).max(2.0), Color::new(0.75, 0.95, 1.0, 0.9));
                            }
                        }
                    }
                }
                if mine && !u.attacked && u.moves > 0 {
                    for h in u.hex.range(u.kind.def().range) {
                        for k in 0..6 {
                            if st.check_attack(u.owner, uid, h, k, false).is_ok() {
                                let c = self.hex_screen(h);
                                tri(c, s, k, Color::new(1.0, 0.15, 0.1, 0.30));
                                tri_outline(c, s, k, 2.5, BAD);
                            }
                        }
                    }
                }
            }
        }
        // 8. Содержимое слотов.
        let econ = self.econ.as_ref().map(|e| &e.2);
        for &(i, h, c) in &known {
            let t = &st.map.tiles[i];
            if let Slot::Building(id) = t.slots[0] {
                if let Some(b) = st.buildings.get(&id).filter(|b| b.kind.is_city()) {
                    let col = rgb(st.players[b.owner as usize].color);
                    if b.kind == BuildingKind::CityHall {
                        city_hall(c + vec2(0.0, 0.2) * s, s * 0.6, col);
                    } else {
                        town(c + vec2(0.0, 0.25) * s, s * 0.55, col);
                    }
                    continue;
                }
            }
            for k in 0..6 {
                let p = c + slot_centroid(k) * s;
                let r = s * 0.25;
                match t.slots[k] {
                    Slot::Building(id) => {
                        let Some(b) = st.buildings.get(&id) else { continue };
                        let col = rgb(st.players[b.owner as usize].color);
                        draw_poly(p.x, p.y, 6, r * 1.22, 30.0, col);
                        draw_poly(p.x, p.y, 6, r * 1.05, 30.0, Color::from_rgba(232, 226, 210, 255));
                        building_icon(b.kind, p, r * 0.78);
                        if b.building > 0 {
                            // стройка: леса поверх здания и сколько ходов осталось
                            draw_poly(p.x, p.y, 6, r * 1.05, 30.0, Color::new(0.93, 0.9, 0.82, 0.55));
                            let wood = Color::new(0.55, 0.38, 0.2, 0.95);
                            for dx in [-0.6, 0.0, 0.6] {
                                line(p + vec2(dx * r, -0.75 * r), p + vec2(dx * r, 0.75 * r), (r * 0.09).max(1.0), wood);
                            }
                            for dy in [-0.4, 0.2] {
                                line(p + vec2(-0.75 * r, dy * r), p + vec2(0.75 * r, dy * r), (r * 0.09).max(1.0), wood);
                            }
                            line(p + vec2(-0.6 * r, 0.75 * r), p + vec2(0.6 * r, -0.75 * r), (r * 0.06).max(1.0), wood);
                            if detail {
                                let q = p + vec2(r * 0.85, -r * 0.85);
                                draw_circle(q.x, q.y, r * 0.4, Color::new(0.95, 0.7, 0.15, 1.0));
                                self.gfx.text_c(&b.building.to_string(), q.x, q.y + r * 0.17, ((r * 0.5) as u16).max(9), BLACK, true);
                            }
                        }
                        let inactive = b.building == 0 && Some(b.owner) == viewer && econ.and_then(|e| e.status.get(&id)).is_some_and(|s| !s.active);
                        if inactive && detail {
                            let q = p + vec2(r * 0.85, -r * 0.85);
                            draw_circle(q.x, q.y, r * 0.38, BAD);
                            draw_rectangle(q.x - r * 0.06, q.y - r * 0.25, r * 0.12, r * 0.3, WHITE);
                            draw_rectangle(q.x - r * 0.06, q.y + r * 0.1, r * 0.12, r * 0.12, WHITE);
                        }
                        let max = b.kind.def().hp;
                        if b.hp < max {
                            hp_bar(p + vec2(0.0, r * 1.25), r * 1.8, b.hp as f32 / max as f32);
                        }
                        // следы войны: над сильно повреждённым зданием — дым и огонь (статично)
                        if detail && b.hp * 2 < max {
                            for (dx, dy, rr) in [(0.0, -1.2, 0.42), (0.35, -1.6, 0.34), (-0.1, -1.95, 0.27)] {
                                draw_circle(p.x + dx * r, p.y + dy * r, rr * r, Color::new(0.25, 0.25, 0.27, 0.55));
                            }
                            draw_circle(p.x + r * 0.45, p.y - r * 0.5, r * 0.2, Color::new(1.0, 0.55, 0.1, 0.9));
                        }
                    }
                    Slot::Unit(id) => {
                        let Some(u) = st.units.get(&id) else { continue };
                        if fog[i] < 2 && Some(u.owner) != viewer {
                            continue;
                        }
                        // маршрут своего юнита
                        if let (Some(w), true) = (u.waypoint, Some(u.owner) == viewer) {
                            let q = self.hex_screen(w);
                            line(p, q, 1.5, Color::new(1.0, 1.0, 1.0, 0.35));
                            draw_circle_lines(q.x, q.y, 5.0, 1.5, GILT);
                        }
                        let p = match self.tweens.get(&id) {
                            Some((from, t0)) => {
                                let k = ((self.time - t0) / 0.35).clamp(0.0, 1.0);
                                let k = k * k * (3.0 - 2.0 * k);
                                let a = self.world_screen(*from);
                                a + (p - a) * k
                            }
                            None => p,
                        };
                        self.draw_unit_badge(st, u, p, r, viewer);
                    }
                    Slot::Empty => {}
                }
            }
            let _ = h;
        }
        // реальное время: юниты в своих точках
        if st.is_realtime() {
            let r = s * 0.25;
            for u in st.units.values().filter(|u| u.aboard.is_none()) {
                let Some((x, y)) = u.pos else { continue };
                let seen = st.map.index(u.hex).is_some_and(|i| fog[i] == 2);
                if !seen && Some(u.owner) != viewer {
                    continue;
                }
                let p = self.world_screen(vec2(x, y) * HEX);
                if p.x < -s || p.y < -s || p.x > sw + s || p.y > sh + s {
                    continue;
                }
                // путь выбранных своих юнитов
                let selected = self.selection == Selection::Unit(u.id) || self.group.contains(&u.id);
                if selected && Some(u.owner) == viewer {
                    let mut prev = p;
                    for h in &u.path {
                        let q = self.hex_screen(*h);
                        line(prev, q, 2.0, Color::new(1.0, 1.0, 1.0, 0.5));
                        prev = q;
                    }
                    if let Some((gx, gy)) = u.goal {
                        let q = self.world_screen(vec2(gx, gy) * HEX);
                        line(prev, q, 2.0, Color::new(1.0, 1.0, 1.0, 0.5));
                        draw_circle_lines(q.x, q.y, 6.0, 2.0, GILT);
                    }
                    draw_circle_lines(p.x, p.y, r * 1.45, 2.5, GILT);
                }
                self.draw_unit_badge(st, u, p, r, viewer);
            }
        }
        // линия фронта между воюющими: кто стоит в клетке (войска, иначе постройки)
        if viewer.is_some() && !st.wars.is_empty() {
            let mut front = self.front.borrow_mut();
            if front.0 != st.version || st.version == 0 {
                let ctrl = |h: Hex| -> Option<u8> {
                    let i = st.map.index(h)?;
                    if fog[i] == 0 {
                        return None;
                    }
                    let t = &st.map.tiles[i];
                    let unit = t.slots.iter().find_map(|x| if let Slot::Unit(u) = x { st.units.get(u).filter(|u| fog[i] == 2 || Some(u.owner) == viewer).map(|u| u.owner) } else { None });
                    unit.or_else(|| t.slots.iter().find_map(|x| if let Slot::Building(b) = x { st.buildings.get(b).map(|b| b.owner) } else { None }))
                };
                let mut edges = Vec::new();
                for i in 0..st.map.tiles.len() {
                    let h = st.map.hex_at(i);
                    let Some(a) = ctrl(h) else { continue };
                    for k in 0..6 {
                        let n = crate::mapcache::edge_neighbor(h, k);
                        if let Some(b) = ctrl(st.map.canon(n)) {
                            if a < b && st.at_war(a, b) {
                                edges.push((h, k));
                            }
                        }
                    }
                }
                *front = (st.version, edges);
            }
            for (h, k) in &front.1 {
                let c = self.hex_screen(*h);
                let (a, b) = (c + corner(*k) * s, c + corner(*k + 1) * s);
                line(a, b, (7.0 * z).max(3.0), Color::new(0.1, 0.02, 0.02, 0.7));
                line(a, b, (4.0 * z).max(2.0), Color::new(0.9, 0.15, 0.1, 0.95));
            }
        }
        // радиоактивное заражение
        for &(i, h, c) in &known {
            let t = &st.map.tiles[i];
            if t.fallout > 0 {
                let a = 0.18 + 0.03 * t.fallout as f32;
                fill_hex(c, s, Color::new(0.55, 0.75, 0.1, a));
                for k in 0..6 {
                    let p1 = c + corner(k) * s * 0.85;
                    let p2 = c + corner(k + 1) * s * 0.85;
                    line(p1, (p1 + p2) * 0.5 + (c - (p1 + p2) * 0.5) * 0.2, 2.0, Color::new(0.1, 0.1, 0.0, 0.35));
                }
                if detail && (h.q + h.r) % 2 == 0 {
                    trefoil(c + vec2(0.0, -0.45) * s, s * 0.13, Color::new(0.95, 0.85, 0.1, 0.9), Color::new(0.1, 0.1, 0.1, 0.9));
                }
            }
        }
        // разведано, но не видно сейчас — затемняем
        self.map_cache.borrow_mut().draw(&self.view, self.wrap_w, Layer::Dark);
        // мелкая логистика: товары от своих зданий на склад города и сырьё обратно на заводы
        if detail {
            if let (Some(v), Some(e)) = (viewer, econ) {
                self.draw_deliveries(st, v, e, s, &visible);
            }
        }
        // грузы в пути: грузовики, поезда и морские конвои (неуправляемые) со значком груза
        if detail {
            for cv in &st.convoys {
                let fog = st.map.index(cv.hex()).map_or(0, |i| fog[i]);
                if viewer.is_some_and(|v| v != cv.owner) && fog < 2 {
                    continue;
                }
                let (a, b) = (self.hex_screen(cv.hex()), self.hex_screen(cv.next_hex()));
                let lane_off = if cv.sea { vec2(0.0, 0.0) } else { lane(if cv.rail { Infra::Rail } else { Infra::Road }) * s };
                // машины в одной клетке не слипаются
                let spread = vec2(((cv.id % 5) as f32 - 2.0) * 0.12, ((cv.id / 5 % 3) as f32 - 1.0) * 0.14) * s;
                let p = a + (b - a) * cv.progress.clamp(0.0, 1.0) + lane_off + if cv.progress < 0.0 { spread } else { Vec2::ZERO };
                let col = rgb(st.players[cv.owner as usize].color);
                let dir = if b.x < a.x { -1.0 } else { 1.0 };
                // подложка, чтобы машина не терялась на дорогах и сетях
                let kind = if cv.sea { 2 } else if cv.rail { 1 } else { 0 };
                let hw = if kind == 1 { 0.44 } else { 0.32 } * s;
                draw_rectangle(p.x - hw, p.y - 0.16 * s, hw * 2.0, 0.32 * s, Color::new(0.97, 0.95, 0.9, 0.85));
                draw_rectangle_lines(p.x - hw, p.y - 0.16 * s, hw * 2.0, 0.32 * s, 1.5, Color::new(0.1, 0.1, 0.1, 0.8));
                vehicle(kind, p, dir, s, col);
                let main = buildastrat_core::defs::Material::ALL.into_iter().max_by_key(|m| cv.cargo.get(*m));
                if let Some(m) = main.filter(|m| cv.cargo.get(*m) > 0) {
                    let q = p + vec2(0.0, -0.3 * s);
                    draw_circle(q.x, q.y, 0.11 * s, Color::new(0.97, 0.95, 0.9, 0.95));
                    material_icon(m, q, 0.075 * s);
                }
            }
        }
        // 9. Выделение и наведение.
        let sel_slots: Vec<(Hex, usize)> = match self.selection {
            Selection::Unit(id) => st.units.get(&id).filter(|_| !st.is_realtime()).map(|u| vec![(u.hex, u.slot as usize)]).unwrap_or_default(),
            Selection::Building(id) => st
                .buildings
                .get(&id)
                .map(|b| if b.kind.is_city() { (0..6).map(|k| (b.hex, k)).collect() } else { vec![(b.hex, b.slot as usize)] })
                .unwrap_or_default(),
            _ => vec![],
        };
        for (h, k) in sel_slots {
            tri_outline(self.hex_screen(h), s, k, 3.0, GILT);
        }
        if let Selection::Tile(h) = self.selection {
            let c = self.hex_screen(h);
            for k in 0..6 {
                line(c + corner(k) * s, c + corner(k + 1) * s, 3.0, GILT);
            }
        }
        if let Some((h, k)) = self.hover {
            let c = self.hex_screen(h);
            let v = viewer.unwrap_or(0);
            match self.tool {
                Some(Tool::Infra(kind)) => {
                    let ok = st.check_infra(v, kind, h).is_ok();
                    fill_hex(c, s, if ok { Color::new(0.3, 1.0, 0.4, 0.25) } else { Color::new(1.0, 0.2, 0.2, 0.25) });
                }
                Some(Tool::Bulldozer) => fill_hex(c, s, Color::new(1.0, 0.6, 0.1, 0.25)),
                Some(Tool::Build(kind)) => {
                    let ok = st.check_build(v, kind, h, k).is_ok();
                    tri(c, s, k, if ok { Color::new(0.3, 1.0, 0.4, 0.35) } else { Color::new(1.0, 0.2, 0.2, 0.35) });
                    let p = c + slot_centroid(k) * s;
                    building_icon(kind, p, s * 0.2);
                    // прогноз: энергия и рабочие после постройки
                    if let Some(e) = self.econ.as_ref().map(|e| &e.2) {
                        let d = kind.def();
                        let free = e.power_prod - e.power_used;
                        let after = free + d.power_out - d.power_in;
                        let mut txt = format!("энергия {free:+} → {after:+}");
                        if d.workers > 0 {
                            txt += &format!(" · рабочих +{}", d.workers);
                        }
                        let col = if after < 0 { BAD } else { TEXT };
                        self.gfx.text(&txt, c.x - 60.0, c.y + s * 0.9, 13, col, true);
                    }
                }
                Some(Tool::Unit(kind)) => {
                    let ok = st.check_buy_unit(v, kind, h, k).is_ok();
                    tri(c, s, k, if ok { Color::new(0.3, 1.0, 0.4, 0.35) } else { Color::new(1.0, 0.2, 0.2, 0.35) });
                }
                Some(Tool::Nuke) => {
                    let ok = !matches!(st.check_launch(v, h, true), Err(_));
                    let col = if ok { Color::new(1.0, 0.25, 0.1, 0.35) } else { Color::new(0.5, 0.5, 0.5, 0.3) };
                    for x in h.range(1) {
                        fill_hex(self.hex_screen(x), s, col);
                    }
                    trefoil(c, s * 0.3, Color::new(0.95, 0.85, 0.1, 0.95), Color::new(0.1, 0.1, 0.1, 0.95));
                }
                Some(Tool::Disembark(u)) => {
                    let ok = st.check_disembark(v, u, h, k).is_ok();
                    tri(c, s, k, if ok { Color::new(0.3, 1.0, 0.4, 0.35) } else { Color::new(1.0, 0.2, 0.2, 0.35) });
                }
                Some(Tool::AirMission(u)) => {
                    // радиус вылета и угроза ПВО над целью
                    if let Some(pl) = st.units.get(&u) {
                        if let Some(b) = st.base_hex(pl) {
                            let r = st.air_radius(pl);
                            let bc = self.hex_screen(b);
                            draw_circle_lines(bc.x, bc.y, r as f32 * s * 1.73, 2.0, Color::new(0.6, 0.85, 1.0, 0.7));
                        }
                    }
                    let ok = st.check_air_mission(v, u, h, k, true).is_ok();
                    tri(c, s, k, if ok { Color::new(1.0, 0.5, 0.2, 0.4) } else { Color::new(0.5, 0.5, 0.5, 0.3) });
                    let t = st.air_threat(v, h);
                    if t.chance > 0.0 {
                        let txt = format!("риск {:.0}%", t.chance * 100.0);
                        self.gfx.text(&txt, c.x - 20.0, c.y - s * 0.6, 13, BAD, true);
                    }
                }
                Some(Tool::Rebase(_)) | Some(Tool::Waypoint(_)) | Some(Tool::Rally(_)) => fill_hex(c, s, Color::new(0.6, 0.85, 1.0, 0.2)),
                Some(Tool::Canal) => {
                    let ok = st.check_project(v, buildastrat_core::research::Project::Canal(h)).is_ok();
                    fill_hex(c, s, if ok { Color::new(0.3, 0.6, 1.0, 0.35) } else { Color::new(1.0, 0.2, 0.2, 0.25) });
                }
                None => tri(c, s, k, Color::new(1.0, 1.0, 1.0, 0.16)),
            }
        }
        // метки союзников
        for (h, text, col, born) in &self.markers {
            let c = self.hex_screen(*h);
            let a = (1.0 - (self.time - born) / 40.0).clamp(0.2, 1.0);
            draw_circle_lines(c.x, c.y, s * 0.9, 3.0, alpha(*col, a));
            draw_line(c.x, c.y - s * 0.9, c.x, c.y - s * 1.6, 2.0, alpha(*col, a));
            draw_triangle(vec2(c.x, c.y - s * 1.6), vec2(c.x + s * 0.5, c.y - s * 1.4), vec2(c.x, c.y - s * 1.2), alpha(*col, a));
            self.gfx.text(text, c.x + 6.0, c.y - s * 1.65, 13, alpha(TEXT, a), true);
        }
        // свои мины (видны только хозяину)
        for &(i, _, c) in known.iter().filter(|_| detail) {
            if st.map.tiles[i].mines.is_some() {
                draw_circle(c.x + s * 0.55, c.y + s * 0.55, s * 0.1, Color::new(0.85, 0.2, 0.1, 0.9));
                draw_circle(c.x + s * 0.55, c.y + s * 0.55, s * 0.04, BLACK);
            }
        }
        // стиль карты по эпохе: бумага начала века, штабная карта, цифровой экран
        if self.settings.era_style {
            let year = st.year();
            let tint = if year < 1930 {
                Color::new(0.55, 0.42, 0.2, 0.10)
            } else if year < 1960 {
                Color::new(0.3, 0.4, 0.3, 0.07)
            } else {
                Color::new(0.0, 0.25, 0.4, 0.08)
            };
            draw_rectangle(0.0, 0.0, sw, sh, tint);
        }
        // ядерные вспышки (вспышка — только с анимациями)
        for (pos, born) in self.blasts.iter().filter(|_| self.settings.animations) {
            let t = ((self.time - born) / 2.5).clamp(0.0, 1.0);
            let c = self.world_screen(*pos);
            let r = s * (0.5 + t * 2.6);
            draw_circle(c.x, c.y, r, Color::new(1.0, 0.95 - t * 0.5, 0.6 - t * 0.6, (1.0 - t) * 0.75));
            draw_circle_lines(c.x, c.y, r * 1.15, 6.0 * z, Color::new(1.0, 0.6, 0.2, (1.0 - t) * 0.8));
        }
        // всплывающие цифры урона
        for f in &self.floaters {
            let t = (self.time - f.born) / 1.6;
            let p = self.world_screen(f.pos) - vec2(0.0, s * 0.3 + t * 40.0);
            let a = (1.0 - t).clamp(0.0, 1.0);
            let size = 22;
            let w = self.gfx.text_w(&f.text, size, true);
            self.gfx.text(&f.text, p.x - w / 2.0 + 1.5, p.y + 1.5, size, Color::new(0.0, 0.0, 0.0, a * 0.8), true);
            self.gfx.text(&f.text, p.x - w / 2.0, p.y, size, alpha(f.color, a), true);
        }
        // 10. Баннеры мэрий (как городские баннеры Civ VI).
        if z > 0.35 && show_banners {
            for b in st.buildings.values().filter(|b| b.kind.is_city() && st.map.index(b.hex).is_some_and(|i| fog[i] > 0)) {
                let c = self.hex_screen(b.hex);
                let p = &st.players[b.owner as usize];
                let col = rgb(p.color);
                let ally = viewer.is_some_and(|v| st.is_ally(v, b.owner));
                let mut label = if b.kind == BuildingKind::CityHall { format!("★ {} · {}", b.name, p.name) } else { format!("{} · {}", b.name, p.name) };
                if ally {
                    label.push_str(" · союзник");
                }
                let tw = self.gfx.text_w(&label, 13, true);
                let (w, hgt) = (tw + 18.0, 22.0);
                let (x, y) = (c.x - w / 2.0, c.y - s * 0.97);
                draw_rectangle(x, y, w, hgt, shade(col, 0.55));
                draw_rectangle(x, y, w, hgt * 0.5, alpha(col, 0.5));
                draw_rectangle_lines(x, y, w, hgt, 1.5, if ally { ALLY } else { GILT });
                self.gfx.text(&label, x + 9.0, y + 15.0, 13, TEXT, true);
                let f = b.hp as f32 / b.kind.def().hp as f32;
                draw_rectangle(x + 2.0, y + hgt - 4.0, (w - 4.0) * f.clamp(0.0, 1.0), 3.0, if f > 0.6 { GOOD } else if f > 0.3 { COIN } else { BAD });
            }
        }
    }
}

pub(crate) fn hp_bar(center: Vec2, w: f32, f: f32) {
    let h = (w * 0.09).clamp(3.0, 6.0);
    draw_rectangle(center.x - w / 2.0 - 1.0, center.y - 1.0, w + 2.0, h + 2.0, BLACK);
    let col = if f > 0.6 { GOOD } else if f > 0.3 { COIN } else { BAD };
    draw_rectangle(center.x - w / 2.0, center.y, w * f.clamp(0.0, 1.0), h, col);
}

pub(crate) fn infra_segment(kind: Infra, a: Vec2, b: Vec2, z: f32) {
    match kind {
        Infra::Road => {
            line(a, b, 9.0 * z, Color::from_rgba(60, 58, 55, 255));
            line(a, b, 7.0 * z, Color::from_rgba(92, 90, 86, 255));
            line(a, b, 1.0 * z, Color::from_rgba(230, 220, 160, 200));
        }
        Infra::PowerLine => {
            line(a, b, 2.0 * z, Color::from_rgba(40, 40, 40, 230));
            line(a + vec2(0.0, 2.0 * z), b + vec2(0.0, 2.0 * z), 1.0 * z, alpha(POWER, 0.8));
        }
        Infra::WaterPipe => {
            line(a, b, 5.0 * z, Color::from_rgba(25, 55, 110, 255));
            line(a, b, 3.0 * z, WATER);
        }
        Infra::OilPipe => {
            line(a, b, 5.0 * z, Color::from_rgba(120, 70, 30, 255));
            line(a, b, 3.0 * z, Color::from_rgba(35, 30, 28, 255));
        }
        Infra::Rail => {
            // шпалы и два рельса
            let d = b - a;
            let len = d.length().max(0.001);
            let n = vec2(-d.y, d.x) / len;
            let ties = (len / (6.0 * z)).ceil().max(1.0) as i32;
            for k in 0..=ties {
                let p = a + d * (k as f32 / ties as f32);
                line(p - n * 3.5 * z, p + n * 3.5 * z, 1.6 * z, Color::from_rgba(95, 70, 45, 255));
            }
            line(a - n * 2.0 * z, b - n * 2.0 * z, 1.2 * z, Color::from_rgba(60, 60, 66, 255));
            line(a + n * 2.0 * z, b + n * 2.0 * z, 1.2 * z, Color::from_rgba(60, 60, 66, 255));
        }
    }
}

pub(crate) fn infra_node(kind: Infra, p: Vec2, z: f32, connected: bool) {
    match kind {
        Infra::Road => draw_circle(p.x, p.y, 4.5 * z, Color::from_rgba(92, 90, 86, 255)),
        Infra::PowerLine => {
            draw_rectangle(p.x - 3.0 * z, p.y - 5.0 * z, 6.0 * z, 10.0 * z, Color::from_rgba(70, 70, 70, 255));
            draw_rectangle(p.x - 6.0 * z, p.y - 4.0 * z, 12.0 * z, 2.0 * z, Color::from_rgba(70, 70, 70, 255));
            if !connected {
                bolt(p + vec2(0.0, -10.0 * z), 4.0 * z, POWER);
            }
        }
        Infra::WaterPipe => draw_circle(p.x, p.y, 4.0 * z, WATER),
        Infra::OilPipe => draw_circle(p.x, p.y, 4.0 * z, Color::from_rgba(120, 70, 30, 255)),
        Infra::Rail => draw_rectangle(p.x - 3.0 * z, p.y - 3.0 * z, 6.0 * z, 6.0 * z, Color::from_rgba(70, 60, 50, 255)),
    }
}

impl App {
    /// Экранная точка мировой позиции; на глобусе — ближайшая к камере копия.
    pub fn world_screen(&self, p: Vec2) -> Vec2 {
        let mut p = p;
        if self.wrap_w > 0.0 {
            let d = p.x - self.view.pos.x;
            p.x -= (d / self.wrap_w).round() * self.wrap_w;
        }
        if self.ground_mode.get() {
            return p;
        }
        self.view.w2s(p)
    }

    pub fn hex_screen(&self, h: Hex) -> Vec2 {
        self.world_screen(hex_center(h))
    }
}

impl App {
    /// Круглый значок юнита (как в Civ VI) с полоской здоровья.
    pub(crate) fn draw_unit_badge(&self, st: &GameState, u: &buildastrat_core::Unit, p: Vec2, r: f32, viewer: Option<u8>) {
        let col = rgb(st.players[u.owner as usize].color);
        let ready = !st.is_realtime() && Some(u.owner) == viewer && st.can_act(u.owner) && (u.moves > 0 && !u.attacked);
        let ally = viewer.is_some_and(|v| st.is_ally(v, u.owner));
        if ready {
            draw_circle(p.x, p.y, r * 1.22, GILT);
        } else if ally {
            draw_circle(p.x, p.y, r * 1.24, ALLY);
        }
        // при отдалении — условный военный знак (прямоугольник с символом рода войск)
        if self.settings.map_symbols && self.view.zoom <= 0.42 {
            let (w, h) = (r * 2.2, r * 1.5);
            draw_rectangle(p.x - w / 2.0, p.y - h / 2.0, w, h, col);
            draw_rectangle_lines(p.x - w / 2.0, p.y - h / 2.0, w, h, 2.0, Color::new(0.05, 0.07, 0.1, 1.0));
            let ink = WHITE;
            let d = u.kind.def();
            let (x0, y0, x1, y1) = (p.x - w / 2.0, p.y - h / 2.0, p.x + w / 2.0, p.y + h / 2.0);
            if d.naval {
                draw_line(x0 + w * 0.2, p.y + h * 0.15, x1 - w * 0.2, p.y + h * 0.15, 2.0, ink);
                draw_line(x0 + w * 0.3, p.y - h * 0.15, x1 - w * 0.3, p.y - h * 0.15, 2.0, ink);
            } else if d.armored {
                draw_ellipse_lines(p.x, p.y, w * 0.32, h * 0.25, 0.0, 2.0, ink);
            } else if d.range >= 2 {
                draw_circle(p.x, p.y, h * 0.16, ink);
            } else if d.pierce >= 8 {
                draw_line(x0 + w * 0.2, y1 - h * 0.2, p.x, y0 + h * 0.2, 2.0, ink);
                draw_line(p.x, y0 + h * 0.2, x1 - w * 0.2, y1 - h * 0.2, 2.0, ink);
            } else {
                draw_line(x0, y0, x1, y1, 2.0, ink);
                draw_line(x0, y1, x1, y0, 2.0, ink);
            }
            if u.division.is_some() {
                draw_line(p.x - w * 0.2, y0 - 3.0, p.x + w * 0.2, y0 - 3.0, 2.0, ink);
            }
            return;
        }
        draw_circle(p.x, p.y, r * 1.08, Color::new(0.05, 0.07, 0.1, 1.0));
        draw_circle(p.x, p.y, r * 0.98, col);
        draw_circle_lines(p.x, p.y, r * 0.98, 1.0, shade(col, 1.4));
        unit_icon(u.kind, p, r * 0.72, WHITE);
        if u.division.is_some() {
            draw_circle(p.x - r * 0.8, p.y - r * 0.8, r * 0.3, GILT);
        }
        if !u.cargo.is_empty() {
            draw_circle(p.x + r * 0.8, p.y - r * 0.8, r * 0.35, GILT);
            self.gfx.text_c(&u.cargo.len().to_string(), p.x + r * 0.8, p.y - r * 0.8, 11, BLACK, true);
        }
        let max = u.kind.def().hp;
        if u.hp < max {
            hp_bar(p + vec2(0.0, r * 1.3), r * 1.8, u.hp as f32 / max as f32);
        }
    }
}

/// Транспорт с грузом: 0 — грузовик, 1 — поезд, 2 — грузовое судно; `dir` — куда смотрит.
fn vehicle(kind: u8, p: Vec2, dir: f32, s: f32, col: Color) {
    let x = |dx: f32| p.x + dx * dir * s;
    let dark = shade(col, 0.55);
    match kind {
        0 => {
            // кузов и кабина
            draw_rectangle(x(-0.2).min(x(0.06)), p.y - 0.09 * s, 0.26 * s, 0.16 * s, col);
            draw_rectangle(x(0.08).min(x(0.2)), p.y - 0.05 * s, 0.12 * s, 0.12 * s, dark);
            draw_circle(x(-0.12), p.y + 0.09 * s, 0.045 * s, BLACK);
            draw_circle(x(0.13), p.y + 0.09 * s, 0.045 * s, BLACK);
        }
        1 => {
            // паровоз и два вагона
            for k in 0..3 {
                let cx = -0.34 + k as f32 * 0.25;
                let c = if k == 2 { dark } else { col };
                draw_rectangle(x(cx).min(x(cx + 0.21)), p.y - 0.08 * s, 0.21 * s, 0.15 * s, c);
                draw_circle(x(cx + 0.05), p.y + 0.09 * s, 0.035 * s, BLACK);
                draw_circle(x(cx + 0.16), p.y + 0.09 * s, 0.035 * s, BLACK);
            }
        }
        _ => {
            // корпус и надстройка
            let (a, b, c, d) = (vec2(x(-0.3), p.y - 0.02 * s), vec2(x(0.36), p.y - 0.02 * s), vec2(x(0.26), p.y + 0.1 * s), vec2(x(-0.24), p.y + 0.1 * s));
            draw_triangle(a, b, c, dark);
            draw_triangle(a, c, d, dark);
            draw_rectangle(x(-0.2).min(x(0.0)), p.y - 0.12 * s, 0.2 * s, 0.1 * s, col);
            draw_rectangle(x(0.04).min(x(0.12)), p.y - 0.2 * s, 0.08 * s, 0.18 * s, shade(col, 0.8));
        }
    }
}

impl App {
    /// Мелкая логистика своей державы: значок товара идёт от работающего здания на ближайший
    /// склад его города (или в мэрию), а сырьё для завода — обратно. С анимациями значки
    /// движутся, без них стоят на полпути, чтобы было видно, куда что идёт.
    pub(crate) fn draw_deliveries(&self, st: &GameState, v: u8, e: &buildastrat_core::economy::EconomyReport, s: f32, visible: &[(usize, Hex, Vec2)]) {
        use buildastrat_core::defs::Material;
        let shown: std::collections::HashSet<Hex> = visible.iter().map(|x| x.1).collect();
        let t = if self.settings.animations { get_time() as f32 * 0.4 } else { 0.0 };
        let mut stores: std::collections::BTreeMap<u32, Vec<Vec2>> = Default::default();
        for b in st.buildings.values().filter(|b| b.owner == v && b.kind == BuildingKind::Warehouse) {
            if let Some(c) = st.city_for(v, b.hex) {
                stores.entry(c).or_default().push(self.hex_screen(b.hex) + slot_centroid(b.slot as usize) * s);
            }
        }
        let mut drawn = 0;
        for b in st.buildings.values().filter(|b| b.owner == v && !b.kind.is_city()) {
            if drawn > 160 {
                break;
            }
            if !e.status.get(&b.id).is_some_and(|x| x.active) {
                continue;
            }
            let mut goods: Vec<(Material, bool)> = b.kind.def().io.iter().map(|(m, q)| (*m, *q > 0)).collect();
            if b.kind == BuildingKind::Mine {
                if let Some(d) = st.map.get(b.hex).and_then(|t| t.deposit) {
                    goods.push((d.material(), true));
                }
            }
            if goods.is_empty() {
                continue;
            }
            let Some(city) = st.city_for(v, b.hex) else { continue };
            let Some(cb) = st.buildings.get(&city) else { continue };
            if !shown.contains(&b.hex) && !shown.contains(&cb.hex) {
                continue;
            }
            let from = self.hex_screen(b.hex) + slot_centroid(b.slot as usize) * s;
            let to = stores
                .get(&city)
                .and_then(|w| w.iter().min_by(|a, c| a.distance(from).total_cmp(&c.distance(from))).copied())
                .unwrap_or_else(|| self.hex_screen(cb.hex));
            if to.distance(from) < s * 0.3 {
                continue;
            }
            // выпуск везут настоящие грузовики; значками — только сырьё со склада на завод
            for (j, (m, out)) in goods.into_iter().enumerate().filter(|(_, (_, out))| !*out) {
                let seed = (b.id as f32 * 0.618 + j as f32 * 0.37).fract();
                let k = if self.settings.animations { (t + seed).fract() } else { 0.35 + 0.3 * seed };
                let (a, c) = if out { (from, to) } else { (to, from) };
                let q = a + (c - a) * k;
                draw_circle(q.x, q.y, 0.085 * s, Color::new(0.15, 0.13, 0.1, 0.55));
                draw_circle(q.x, q.y, 0.07 * s, Color::new(0.97, 0.95, 0.9, 0.95));
                material_icon(m, q, 0.05 * s);
                drawn += 1;
            }
        }
    }
}
