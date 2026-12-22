//! Трёхмерная отрисовка карты (включается в настройках: «Графика карты → Новая (3D)»).
//!
//! Порядок кадра:
//! 1. рельеф и водная гладь (освещение, глубина);
//! 2. «декали» на земле — обычное 2D-рисование в координатах карты через [`GroundCam`]:
//!    сети, подсветка, выделение, туман, тени;
//! 3. объёмные модели: декор, здания, юниты, транспорт;
//! 4. экранные значки над моделями: значки юнитов, полоски здоровья, баннеры, числа урона.

use crate::game::{App, Selection, Tool};
use crate::icons::*;
use crate::mapcache::{tile_h, Layer};
use crate::models3d as m3;
use crate::render::{fill_hex, hp_bar, infra_node, infra_segment, lane, line, tri, tri_outline};
use crate::scene3d::{Mb3, Shade};
use crate::theme::*;
use crate::view::*;
use buildastrat_core::{BuildingKind, GameState, Hex, Infra, Slot};
use macroquad::prelude::*;

/// Уровень воды: ниже — дно, выше — суша.
pub const WATER_LEVEL: f32 = -3.0;
/// Масштаб моделей зданий и юнитов.
const BK: f32 = 1.5;
const UK: f32 = 2.3;

/// Цвет фона за краем мира (глубокое море в дымке).
const DEEP: Color = Color::new(0.07, 0.17, 0.26, 1.0);

impl App {
    /// Высота поверхности (с водой) в центре клетки.
    fn surface_y(&self, st: &GameState, h: Hex, fog: &[u8]) -> f32 {
        match st.map.index(h) {
            Some(i) => tile_h(st.map.tiles[i].terrain, fog[i]).max(WATER_LEVEL),
            None => WATER_LEVEL,
        }
    }

    /// Мировая точка ближайшей к камере копии (глобус).
    fn near_copy(&self, p: Vec2) -> Vec2 {
        let mut p = p;
        if self.wrap_w > 0.0 {
            let d = p.x - self.view.pos.x;
            p.x -= (d / self.wrap_w).round() * self.wrap_w;
        }
        p
    }

    pub fn draw_map_3d(&self, st: &GameState) {
        let z = self.view.zoom;
        let s = HEX;
        let rect = self.view.ground_rect(HEX * 2.0);
        let copies: &[f32] = if self.wrap_w > 0.0 { &[-1.0, 0.0, 1.0] } else { &[0.0] };
        let shift = if self.wrap_w > 0.0 { (self.view.pos.x / self.wrap_w).round() * self.wrap_w } else { 0.0 };
        let visible: Vec<(usize, Hex, Vec2)> = (0..st.map.tiles.len())
            .flat_map(|i| copies.iter().map(move |k| (i, *k)))
            .filter_map(|(i, k)| {
                let h = st.map.hex_at(i);
                let c = hex_center(h) + vec2(k * self.wrap_w + shift, 0.0);
                rect.contains(c).then_some((i, h, c))
            })
            .collect();
        let detail = z > 0.42;
        let fog: Vec<u8> = (0..st.map.tiles.len()).map(|i| self.fog_state(st, i)).collect();
        let known: Vec<(usize, Hex, Vec2)> = visible.iter().copied().filter(|(i, _, _)| fog[*i] > 0).collect();
        let (show_grid, show_decor, show_banners) = (self.settings.show_grid, self.settings.show_decor, self.settings.show_banners);
        let viewer = self.backend.viewer();
        let time = self.time;
        let econ = self.econ.as_ref().map(|e| &e.2);

        clear_background(DEEP);

        // 1. Рельеф и вода.
        {
            let mut cache = self.map_cache.borrow_mut();
            cache.ensure(st, viewer, &fog, z, show_grid, show_decor, true, |i| viewer.and_then(|v| st.seen_ago(v, i)).unwrap_or(0));
            let mut scene = self.scene.borrow_mut();
            cache.draw_terrain(&mut scene, &self.view, self.wrap_w);
            scene.draw_water(&self.view, WATER_LEVEL);
        }

        // 2. Декали на земле.
        {
            let mut cache = self.map_cache.borrow_mut();
            if detail && show_grid {
                cache.draw(&self.view, self.wrap_w, Layer::Spokes);
            }
            cache.draw(&self.view, self.wrap_w, Layer::Lines);
        }
        set_camera(&GroundCam::new(&self.view, 0.3));
        self.ground_mode.set(true);
        self.draw_layer(st, &known, s);
        self.draw_ground(st, &fog, &known, &visible, detail, viewer);
        self.ground_mode.set(false);
        set_default_camera();
        {
            let mut cache = self.map_cache.borrow_mut();
            cache.draw(&self.view, self.wrap_w, Layer::Dark);
            cache.draw(&self.view, self.wrap_w, Layer::Fog);
        }
        // тени и подсветка поверх затемнения — чтобы выделение было видно и в «памяти»
        set_camera(&GroundCam::new(&self.view, 0.3));
        self.ground_mode.set(true);
        self.draw_shadows(st, &fog, &known, viewer);
        self.draw_highlights(st, &fog, viewer);
        self.ground_mode.set(false);
        set_default_camera();

        // 3. Объёмные модели.
        {
            let cache = self.map_cache.borrow();
            let mut scene = self.scene.borrow_mut();
            if show_decor {
                cache.draw_decor(&mut scene, &self.view, self.wrap_w);
            }
        }
        let mut mb = Mb3::default();
        let mut badges: Vec<(Vec2, &buildastrat_core::Unit, f32)> = Vec::new();
        let mut marks: Vec<(Vec2, f32, u32, u32)> = Vec::new(); // (точка, высота, id здания, стройка)
        // руины разрушенных мэрий
        for pl in &st.players {
            let Some(rh) = pl.old_capital else { continue };
            for &(i, _, c) in known.iter().filter(|(_, h, _)| *h == rh) {
                if st.map.tiles[i].slots.iter().any(|x| matches!(x, Slot::Building(_))) {
                    continue;
                }
                let y = tile_h(st.map.tiles[i].terrain, fog[i]).max(WATER_LEVEL);
                let mk = mb.mark();
                m3::ruins(&mut mb, ground(c, y), BK * 1.4, rgb(pl.color), time);
                if fog[i] == 1 {
                    mb.dim_since(mk, 0.6);
                }
            }
        }
        for &(i, h, c) in &known {
            let t = &st.map.tiles[i];
            let y = tile_h(t.terrain, fog[i]).max(WATER_LEVEL);
            let dim = fog[i] == 1;
            if let Slot::Building(id) = t.slots[0] {
                if let Some(b) = st.buildings.get(&id).filter(|b| b.kind.is_city()) {
                    let col = rgb(st.players[b.owner as usize].color);
                    let mk = mb.mark();
                    if b.kind == BuildingKind::CityHall {
                        m3::city_hall(&mut mb, ground(c, y), BK * 1.6, col, time);
                    } else {
                        m3::town(&mut mb, ground(c, y), BK * 1.5, col, time, b.id);
                    }
                    if dim {
                        mb.dim_since(mk, 0.6);
                    }
                    if b.hp * 2 < b.kind.def().hp && detail {
                        m3::fire(&mut mb, ground(c + vec2(8.0, -6.0), y + 4.0), BK, time, b.id);
                    }
                    continue;
                }
            }
            for k in 0..6 {
                let p = c + slot_centroid(k) * s;
                let face = slot_centroid(k).y.atan2(slot_centroid(k).x);
                match t.slots[k] {
                    Slot::Building(id) => {
                        let Some(b) = st.buildings.get(&id) else { continue };
                        let col = rgb(st.players[b.owner as usize].color);
                        let mk = mb.mark();
                        // постройки ставятся «лицом» к центру клетки
                        let rot = face + std::f32::consts::PI + (b.id % 3) as f32 * 0.0;
                        if b.building > 0 {
                            // стройка: фундамент, леса и кран
                            mb.hex_slab(ground(p, y), 7.5 * BK, 0.6, Color::new(0.62, 0.60, 0.56, 1.0));
                            let hgt = 3.0 + 5.0 / (b.building as f32 + 1.0);
                            m3::scaffold(&mut mb, ground(p, y + 0.6), BK * 0.75, hgt * 1.4);
                        } else {
                            m3::building(&mut mb, b.kind, ground(p, y), rot, BK, col, time, b.id);
                        }
                        if dim {
                            mb.dim_since(mk, 0.6);
                        }
                        let max = b.kind.def().hp;
                        if detail && b.hp * 2 < max && b.building == 0 {
                            m3::fire(&mut mb, ground(p, y + 3.0), BK, time, b.id);
                        }
                        marks.push((p, y, id, b.building.into()));
                    }
                    Slot::Unit(id) => {
                        let Some(u) = st.units.get(&id) else { continue };
                        if fog[i] < 2 && Some(u.owner) != viewer {
                            continue;
                        }
                        let (pp, rot) = match self.tweens.get(&id) {
                            Some((from, t0)) => {
                                let kk = ((self.time - t0) / 0.35).clamp(0.0, 1.0);
                                let kk = kk * kk * (3.0 - 2.0 * kk);
                                // откуда — та копия, что ближе к нынешнему месту (глобус)
                                let mut d0 = *from - p;
                                if self.wrap_w > 0.0 {
                                    d0.x -= (d0.x / self.wrap_w).round() * self.wrap_w;
                                }
                                let a = p + d0;
                                let d = p - a;
                                (a + d * kk, if d.length() > 0.1 { d.y.atan2(d.x) } else { face })
                            }
                            None => (p, face),
                        };
                        let uy = if u.kind.def().naval { WATER_LEVEL } else { y };
                        let col = rgb(st.players[u.owner as usize].color);
                        let bob = if u.kind.def().naval { (time * 1.3 + id as f32).sin() * 0.25 } else { 0.0 };
                        m3::unit(&mut mb, u.kind, ground(pp, uy + bob), rot, UK, col, time);
                        badges.push((pp, u, uy));
                    }
                    Slot::Empty => {}
                }
            }
            let _ = h;
        }
        // реальное время: юниты в своих точках
        if st.is_realtime() {
            for u in st.units.values().filter(|u| u.aboard.is_none()) {
                let Some((x, yy)) = u.pos else { continue };
                let seen = st.map.index(u.hex).is_some_and(|i| fog[i] == 2);
                if !seen && Some(u.owner) != viewer {
                    continue;
                }
                let p = self.near_copy(vec2(x, yy) * HEX);
                if !rect.contains(p) {
                    continue;
                }
                let rot = u.goal.map(|(gx, gy)| {
                    let d = self.near_copy(vec2(gx, gy) * HEX) - p;
                    d.y.atan2(d.x)
                }).unwrap_or(0.0);
                let uy = if u.kind.def().naval { WATER_LEVEL } else { self.surface_y(st, u.hex, &fog) };
                m3::unit(&mut mb, u.kind, ground(p, uy), rot, UK, rgb(st.players[u.owner as usize].color), time);
                badges.push((p, u, uy));
            }
        }
        // грузы в пути
        let mut cargo_marks: Vec<(Vec2, f32, buildastrat_core::defs::Material)> = Vec::new();
        if detail {
            for cv in &st.convoys {
                let f = st.map.index(cv.hex()).map_or(0, |i| fog[i]);
                if viewer.is_some_and(|v| v != cv.owner) && f < 2 {
                    continue;
                }
                let a = self.near_copy(hex_center(cv.hex()));
                let b = a + (hex_center(cv.next_hex()) - hex_center(cv.hex()));
                let lane_off = if cv.sea { Vec2::ZERO } else { lane(if cv.rail { Infra::Rail } else { Infra::Road }) * s };
                let spread = vec2(((cv.id % 5) as f32 - 2.0) * 0.12, ((cv.id / 5 % 3) as f32 - 1.0) * 0.14) * s;
                let p = a + (b - a) * cv.progress.clamp(0.0, 1.0) + lane_off + if cv.progress < 0.0 { spread } else { Vec2::ZERO };
                if !rect.contains(p) {
                    continue;
                }
                let d = b - a;
                let rot = if d.length() > 0.1 { d.y.atan2(d.x) } else { 0.0 };
                let kind = if cv.sea { 2 } else if cv.rail { 1 } else { 0 };
                let y = if cv.sea { WATER_LEVEL } else { self.surface_y(st, cv.hex(), &fog) };
                m3::vehicle(&mut mb, kind, ground(p, y + 0.3), rot, 1.3, rgb(st.players[cv.owner as usize].color));
                let main = buildastrat_core::defs::Material::ALL.into_iter().max_by_key(|m| cv.cargo.get(*m));
                if let Some(m) = main.filter(|m| cv.cargo.get(*m) > 0) {
                    cargo_marks.push((p, y + 7.0, m));
                }
            }
        }
        self.scene.borrow_mut().draw_dynamic(&self.view, mb, Shade::Lit);

        // 4. Экранные значки над моделями.
        self.draw_marks_3d(st, &marks, viewer, econ, detail);
        for (p, y, m) in cargo_marks {
            let q = self.view.w2s_h(p, y);
            let r = (0.075 * HEX * self.view.ppu(p)).max(5.0);
            draw_circle(q.x, q.y, r * 1.45, Color::new(0.97, 0.95, 0.9, 0.92));
            material_icon(m, q, r);
        }
        badges.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
        for (p, u, y) in badges {
            let k = self.view.ppu(p);
            let r = (0.17 * HEX * k).clamp(9.0, 26.0);
            let q = self.view.w2s_h(p, y + 9.0 * UK) - vec2(0.0, r * 0.6);
            // тонкая ножка от модели к значку
            let foot = self.view.w2s_h(p, y + 4.0 * UK);
            draw_line(foot.x, foot.y, q.x, q.y, 1.5, Color::new(0.05, 0.07, 0.1, 0.7));
            let selected = self.selection == Selection::Unit(u.id) || self.group.contains(&u.id);
            if selected {
                draw_circle_lines(q.x, q.y, r * 1.45, 2.5, GILT);
            }
            self.draw_unit_badge(st, u, q, r, viewer);
        }
        self.draw_screen_fx(st, &fog, viewer, show_banners, z);
    }

    /// Сети, нефть, зона стройки, досягаемость, фронт, заражение, логистика — на земле.
    fn draw_ground(&self, st: &GameState, fog: &[u8], known: &[(usize, Hex, Vec2)], visible: &[(usize, Hex, Vec2)], detail: bool, viewer: Option<u8>) {
        let s = HEX;
        // зона строительства у своих городов
        let building_tool = matches!(self.tool, Some(Tool::Build(_) | Tool::Infra(_) | Tool::Unit(_)));
        if let (true, Some(v)) = (building_tool, viewer) {
            let col = rgb(st.players[v as usize].color);
            for &(_, h, c) in known {
                if !st.in_reach(v, h) {
                    continue;
                }
                fill_hex(c, s, alpha(col, 0.10));
                for k in 0..6 {
                    if !st.in_reach(v, st.map.canon(h.neighbor(k))) {
                        line(c + corner(k) * s * 0.95, c + corner(k + 1) * s * 0.95, 3.0, alpha(col, 0.85));
                    }
                }
            }
        }
        // сети
        for kind in Infra::ALL {
            for &(i, h, c) in known {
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
                        let nc = c + (hex_center(h.neighbor(k)) - hex_center(h)) + lane(kind) * s;
                        infra_segment(kind, lc, (lc + nc) * 0.5, 1.0);
                    }
                }
                infra_node(kind, lc, 1.0, any);
            }
        }
        // нефть и залежи
        for &(i, _, c) in known {
            if st.map.tiles[i].oil {
                res_icon(Res::Crude, c + vec2(0.0, 0.42) * s, s * 0.11);
            }
            if let Some(d) = st.map.tiles[i].deposit {
                draw_circle(c.x, c.y - 0.42 * s, s * 0.13, Color::new(0.95, 0.92, 0.85, 0.85));
                deposit_icon(d, c + vec2(0.0, -0.42) * s, s * 0.11);
            }
        }
        // основания построек: площадка в цвете владельца
        for &(i, _, c) in known {
            let t = &st.map.tiles[i];
            if let Slot::Building(id) = t.slots[0] {
                if let Some(b) = st.buildings.get(&id).filter(|b| b.kind.is_city()) {
                    let col = rgb(st.players[b.owner as usize].color);
                    fill_hex(c, s * 0.9, Color::new(0.66, 0.64, 0.58, 0.85));
                    for k in 0..6 {
                        line(c + corner(k) * s * 0.9, c + corner(k + 1) * s * 0.9, 1.5, alpha(col, 0.6));
                    }
                    continue;
                }
            }
            for k in 0..6 {
                if let Slot::Building(id) = t.slots[k] {
                    let Some(b) = st.buildings.get(&id) else { continue };
                    let col = rgb(st.players[b.owner as usize].color);
                    let p = c + slot_centroid(k) * s;
                    draw_poly(p.x, p.y, 6, s * 0.29, 30.0, alpha(col, 0.55));
                    draw_poly(p.x, p.y, 6, s * 0.27, 30.0, Color::new(0.70, 0.68, 0.62, 0.9));
                }
            }
        }
        // радиоактивное заражение
        for &(i, h, c) in known {
            let t = &st.map.tiles[i];
            if t.fallout > 0 {
                fill_hex(c, s, Color::new(0.55, 0.75, 0.1, 0.18 + 0.03 * t.fallout as f32));
                if (h.q + h.r) % 2 == 0 {
                    trefoil(c + vec2(0.0, -0.45) * s, s * 0.13, Color::new(0.95, 0.85, 0.1, 0.9), Color::new(0.1, 0.1, 0.1, 0.9));
                }
            }
        }
        // мелкая логистика
        if detail {
            if let (Some(v), Some(e)) = (viewer, self.econ.as_ref().map(|e| &e.2)) {
                self.draw_deliveries(st, v, e, s, visible);
            }
        }
        // свои мины
        for &(i, _, c) in known {
            if st.map.tiles[i].mines.is_some() {
                draw_circle(c.x + s * 0.55, c.y + s * 0.55, s * 0.1, Color::new(0.85, 0.2, 0.1, 0.9));
                draw_circle(c.x + s * 0.55, c.y + s * 0.55, s * 0.04, BLACK);
            }
        }
    }

    /// Мягкие тени моделей на земле (солнце с северо-запада — тени к юго-востоку).
    fn draw_shadows(&self, st: &GameState, fog: &[u8], known: &[(usize, Hex, Vec2)], viewer: Option<u8>) {
        let s = HEX;
        let dir = vec2(0.70, -0.49);
        let sh = Color::new(0.0, 0.02, 0.05, 0.22);
        for &(i, _, c) in known {
            let t = &st.map.tiles[i];
            if t.terrain.is_water() && !t.slots.iter().any(|x| matches!(x, Slot::Building(_))) {
                continue;
            }
            if let Slot::Building(id) = t.slots[0] {
                if st.buildings.get(&id).is_some_and(|b| b.kind.is_city()) {
                    let q = c + dir * 12.0;
                    draw_poly(q.x, q.y, 10, s * 0.42, 0.0, sh);
                    continue;
                }
            }
            for k in 0..6 {
                let p = c + slot_centroid(k) * s;
                match t.slots[k] {
                    Slot::Building(id) => {
                        let hgt = st.buildings.get(&id).map_or(6.0, |b| match b.kind {
                            BuildingKind::Skyscraper => 30.0,
                            BuildingKind::Office | BuildingKind::PanelBlock | BuildingKind::PowerPlant | BuildingKind::CoalPlant | BuildingKind::NuclearPlant | BuildingKind::WindPlant => 16.0,
                            BuildingKind::Farm | BuildingKind::SolarPlant | BuildingKind::Airfield => 2.0,
                            _ => 7.0,
                        });
                        let q = p + dir * hgt * 0.35;
                        draw_poly(q.x, q.y, 8, s * 0.2 + hgt * 0.12, 0.0, sh);
                    }
                    Slot::Unit(id) => {
                        let Some(u) = st.units.get(&id) else { continue };
                        if (fog[i] < 2 && Some(u.owner) != viewer) || u.kind.def().naval {
                            continue;
                        }
                        let q = p + dir * 3.0;
                        draw_ellipse(q.x, q.y, s * 0.17, s * 0.11, 0.0, sh);
                    }
                    Slot::Empty => {}
                }
            }
        }
    }

    /// Досягаемость, цели атаки, фронт, выделение, наведение, метки, вспышки — на земле.
    fn draw_highlights(&self, st: &GameState, fog: &[u8], viewer: Option<u8>) {
        let s = HEX;
        let _ = fog;
        if let (Selection::Unit(uid), Some((_, _, reach)), false) = (self.selection, &self.reach, st.is_realtime()) {
            if let Some(u) = st.units.get(&uid) {
                let mine = viewer == Some(u.owner);
                if mine && u.moves > 0 {
                    for h in reach.keys() {
                        let c = self.hex_screen(*h);
                        if *h != u.hex {
                            fill_hex(c, s, Color::new(0.55, 0.85, 1.0, 0.24));
                        }
                        for k in 0..6 {
                            if !reach.contains_key(&h.neighbor(k)) {
                                line(c + corner(k) * s * 0.96, c + corner(k + 1) * s * 0.96, 3.0, Color::new(0.75, 0.95, 1.0, 0.95));
                            }
                        }
                    }
                }
                if mine && !u.attacked && u.moves > 0 {
                    for h in u.hex.range(u.kind.def().range) {
                        for k in 0..6 {
                            if st.check_attack(u.owner, uid, h, k, false).is_ok() {
                                let c = self.hex_screen(h);
                                tri(c, s, k, Color::new(1.0, 0.15, 0.1, 0.32));
                                tri_outline(c, s, k, 2.5, BAD);
                            }
                        }
                    }
                }
                if let (Some(w), true) = (u.waypoint, mine) {
                    let (a, b) = (self.hex_screen(u.hex), self.hex_screen(w));
                    line(a, b, 2.0, Color::new(1.0, 1.0, 1.0, 0.5));
                    draw_circle_lines(b.x, b.y, 6.0, 2.0, GILT);
                }
            }
        }
        // пути выбранных юнитов (реальное время)
        if st.is_realtime() {
            for u in st.units.values().filter(|u| Some(u.owner) == viewer && (self.selection == Selection::Unit(u.id) || self.group.contains(&u.id))) {
                let Some((x, y)) = u.pos else { continue };
                let mut prev = self.world_screen(vec2(x, y) * HEX);
                draw_circle_lines(prev.x, prev.y, s * 0.36, 2.5, GILT);
                for h in &u.path {
                    let q = self.hex_screen(*h);
                    line(prev, q, 2.0, Color::new(1.0, 1.0, 1.0, 0.55));
                    prev = q;
                }
                if let Some((gx, gy)) = u.goal {
                    let q = self.world_screen(vec2(gx, gy) * HEX);
                    line(prev, q, 2.0, Color::new(1.0, 1.0, 1.0, 0.55));
                    draw_circle_lines(q.x, q.y, 6.0, 2.0, GILT);
                }
            }
        }
        // линия фронта (те же рёбра, что и в плоском виде)
        if viewer.is_some() && !st.wars.is_empty() {
            {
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
            }
            let front = self.front.borrow();
            for (h, k) in &front.1 {
                let c = self.hex_screen(*h);
                let (a, b) = (c + corner(*k) * s, c + corner(*k + 1) * s);
                line(a, b, 7.0, Color::new(0.1, 0.02, 0.02, 0.7));
                line(a, b, 4.0, Color::new(0.9, 0.15, 0.1, 0.95));
            }
        }
        // выделение
        let sel_slots: Vec<(Hex, usize)> = match self.selection {
            Selection::Unit(id) => st.units.get(&id).filter(|_| !st.is_realtime()).map(|u| vec![(u.hex, u.slot as usize)]).unwrap_or_default(),
            Selection::Building(id) => st.buildings.get(&id).map(|b| if b.kind.is_city() { (0..6).map(|k| (b.hex, k)).collect() } else { vec![(b.hex, b.slot as usize)] }).unwrap_or_default(),
            _ => vec![],
        };
        for (h, k) in sel_slots {
            let c = self.hex_screen(h);
            tri(c, s, k, Color::new(1.0, 0.85, 0.4, 0.18));
            tri_outline(c, s, k, 3.0, GILT);
        }
        if let Selection::Tile(h) = self.selection {
            let c = self.hex_screen(h);
            for k in 0..6 {
                line(c + corner(k) * s, c + corner(k + 1) * s, 3.0, GILT);
            }
        }
        // наведение и инструмент
        if let Some((h, k)) = self.hover {
            let c = self.hex_screen(h);
            let v = viewer.unwrap_or(0);
            match self.tool {
                Some(Tool::Infra(kind)) => {
                    let ok = st.check_infra(v, kind, h).is_ok();
                    fill_hex(c, s, if ok { Color::new(0.3, 1.0, 0.4, 0.28) } else { Color::new(1.0, 0.2, 0.2, 0.28) });
                }
                Some(Tool::Bulldozer) => fill_hex(c, s, Color::new(1.0, 0.6, 0.1, 0.28)),
                Some(Tool::Build(kind)) => {
                    let ok = st.check_build(v, kind, h, k).is_ok();
                    tri(c, s, k, if ok { Color::new(0.3, 1.0, 0.4, 0.38) } else { Color::new(1.0, 0.2, 0.2, 0.38) });
                    building_icon(kind, c + slot_centroid(k) * s, s * 0.2);
                }
                Some(Tool::Unit(kind)) => {
                    let ok = st.check_buy_unit(v, kind, h, k).is_ok();
                    tri(c, s, k, if ok { Color::new(0.3, 1.0, 0.4, 0.38) } else { Color::new(1.0, 0.2, 0.2, 0.38) });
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
                    tri(c, s, k, if ok { Color::new(0.3, 1.0, 0.4, 0.38) } else { Color::new(1.0, 0.2, 0.2, 0.38) });
                }
                Some(Tool::AirMission(u)) => {
                    if let Some(pl) = st.units.get(&u) {
                        if let Some(b) = st.base_hex(pl) {
                            let r = st.air_radius(pl);
                            let bc = self.hex_screen(b);
                            draw_circle_lines(bc.x, bc.y, r as f32 * s * 1.73, 3.0, Color::new(0.6, 0.85, 1.0, 0.8));
                        }
                    }
                    let ok = st.check_air_mission(v, u, h, k, true).is_ok();
                    tri(c, s, k, if ok { Color::new(1.0, 0.5, 0.2, 0.4) } else { Color::new(0.5, 0.5, 0.5, 0.3) });
                }
                Some(Tool::Rebase(_)) | Some(Tool::Waypoint(_)) | Some(Tool::Rally(_)) => fill_hex(c, s, Color::new(0.6, 0.85, 1.0, 0.22)),
                Some(Tool::Canal) => {
                    let ok = st.check_project(v, buildastrat_core::research::Project::Canal(h)).is_ok();
                    fill_hex(c, s, if ok { Color::new(0.3, 0.6, 1.0, 0.35) } else { Color::new(1.0, 0.2, 0.2, 0.25) });
                }
                None => {
                    tri(c, s, k, Color::new(1.0, 1.0, 1.0, 0.18));
                    tri_outline(c, s, k, 1.5, Color::new(1.0, 1.0, 1.0, 0.5));
                }
            }
        }
        // метки союзников: круг на земле
        for (h, _, col, born) in &self.markers {
            let c = self.hex_screen(*h);
            let a = (1.0 - (self.time - born) / 40.0).clamp(0.2, 1.0);
            draw_circle_lines(c.x, c.y, s * 0.9, 3.0, alpha(*col, a));
        }
        // ядерные вспышки: ударная волна по земле
        for (pos, born) in self.blasts.iter().filter(|_| self.settings.animations) {
            let t = ((self.time - born) / 2.5).clamp(0.0, 1.0);
            let c = self.world_screen(*pos);
            let r = s * (0.5 + t * 2.6);
            draw_circle(c.x, c.y, r, Color::new(1.0, 0.95 - t * 0.5, 0.6 - t * 0.6, (1.0 - t) * 0.6));
            draw_circle_lines(c.x, c.y, r * 1.15, 6.0, Color::new(1.0, 0.6, 0.2, (1.0 - t) * 0.8));
        }
    }

    /// Значки над зданиями: стройка (ходов осталось), простой, здоровье.
    fn draw_marks_3d(&self, st: &GameState, marks: &[(Vec2, f32, u32, u32)], viewer: Option<u8>, econ: Option<&buildastrat_core::economy::EconomyReport>, detail: bool) {
        for &(p, y, id, building) in marks {
            let Some(b) = st.buildings.get(&id) else { continue };
            let k = self.view.ppu(p);
            let r = (0.25 * HEX * k).clamp(6.0, 40.0);
            let top = self.view.w2s_h(p, y + 14.0 * BK);
            if building > 0 && detail {
                let q = top;
                draw_circle(q.x, q.y, r * 0.42, Color::new(0.08, 0.08, 0.08, 0.6));
                draw_circle(q.x, q.y, r * 0.38, Color::new(0.95, 0.7, 0.15, 1.0));
                self.gfx.text_c(&building.to_string(), q.x, q.y + r * 0.02, ((r * 0.48) as u16).max(9), BLACK, true);
            }
            let inactive = building == 0 && Some(b.owner) == viewer && econ.and_then(|e| e.status.get(&id)).is_some_and(|s| !s.active);
            if inactive && detail {
                let q = top;
                draw_circle(q.x, q.y, r * 0.38, BAD);
                draw_rectangle(q.x - r * 0.06, q.y - r * 0.25, r * 0.12, r * 0.3, WHITE);
                draw_rectangle(q.x - r * 0.06, q.y + r * 0.1, r * 0.12, r * 0.12, WHITE);
            }
            let max = b.kind.def().hp;
            if b.hp < max {
                let q = self.view.w2s_h(p, y + 10.0 * BK);
                hp_bar(q, r * 1.6, b.hp as f32 / max as f32);
            }
        }
    }

    /// Баннеры городов, всплывающие числа, подписи инструментов, тон эпохи.
    fn draw_screen_fx(&self, st: &GameState, fog: &[u8], viewer: Option<u8>, show_banners: bool, z: f32) {
        let (sw, sh) = (screen_width(), screen_height());
        // подписи к инструменту под курсором
        if let Some((h, k)) = self.hover {
            let c = self.near_copy(hex_center(h));
            let v = viewer.unwrap_or(0);
            let q = self.view.w2s(c + vec2(0.0, HEX * 0.9));
            match self.tool {
                Some(Tool::Build(kind)) => {
                    if let Some(e) = self.econ.as_ref().map(|e| &e.2) {
                        let d = kind.def();
                        let free = e.power_prod - e.power_used;
                        let after = free + d.power_out - d.power_in;
                        let mut txt = format!("энергия {free:+} → {after:+}");
                        if d.workers > 0 {
                            txt += &format!(" · рабочих +{}", d.workers);
                        }
                        let w = self.gfx.text_w(&txt, 13, true);
                        draw_rectangle(q.x - w / 2.0 - 6.0, q.y - 2.0, w + 12.0, 20.0, Color::new(0.03, 0.06, 0.1, 0.75));
                        self.gfx.text(&txt, q.x - w / 2.0, q.y + 13.0, 13, if after < 0 { BAD } else { TEXT }, true);
                    }
                    let _ = k;
                }
                Some(Tool::AirMission(_)) => {
                    let t = st.air_threat(v, h);
                    if t.chance > 0.0 {
                        let txt = format!("риск {:.0}%", t.chance * 100.0);
                        let p = self.view.w2s(c - vec2(0.0, HEX * 0.6));
                        self.gfx.text(&txt, p.x - 20.0, p.y, 13, BAD, true);
                    }
                }
                _ => {}
            }
        }
        // метки союзников: флажок с подписью
        for (h, text, col, born) in &self.markers {
            let c = self.near_copy(hex_center(*h));
            let a = (1.0 - (self.time - born) / 40.0).clamp(0.2, 1.0);
            let base = self.view.w2s(c);
            let top = self.view.w2s_h(c, 30.0);
            draw_line(base.x, base.y, top.x, top.y, 2.0, alpha(*col, a));
            draw_triangle(top, top + vec2(16.0, 6.0), top + vec2(0.0, 12.0), alpha(*col, a));
            self.gfx.text(text, top.x + 18.0, top.y + 4.0, 13, alpha(TEXT, a), true);
        }
        // стиль карты по эпохе — в 3D мягче
        if self.settings.era_style {
            let year = st.year();
            let tint = if year < 1930 { Color::new(0.55, 0.42, 0.2, 0.06) } else if year < 1960 { Color::new(0.3, 0.4, 0.3, 0.04) } else { Color::new(0.0, 0.25, 0.4, 0.05) };
            draw_rectangle(0.0, 0.0, sw, sh, tint);
        }
        vignette(sw, sh);
        // ядерный гриб
        for (pos, born) in self.blasts.iter().filter(|_| self.settings.animations) {
            let t = ((self.time - born) / 2.5).clamp(0.0, 1.0);
            let c = self.near_copy(*pos);
            let k = self.view.ppu(c);
            let q = self.view.w2s_h(c, 20.0 + t * 60.0);
            draw_circle(q.x, q.y, HEX * k * (0.4 + t * 0.8), Color::new(1.0, 0.85 - t * 0.4, 0.5 - t * 0.4, (1.0 - t) * 0.8));
        }
        // всплывающие цифры урона
        for f in &self.floaters {
            let t = (self.time - f.born) / 1.6;
            let c = self.near_copy(f.pos);
            let p = self.view.w2s_h(c, 16.0) - vec2(0.0, t * 40.0);
            let a = (1.0 - t).clamp(0.0, 1.0);
            let w = self.gfx.text_w(&f.text, 22, true);
            self.gfx.text(&f.text, p.x - w / 2.0 + 1.5, p.y + 1.5, 22, Color::new(0.0, 0.0, 0.0, a * 0.8), true);
            self.gfx.text(&f.text, p.x - w / 2.0, p.y, 22, alpha(f.color, a), true);
        }
        // баннеры городов — над мэрией
        if z > 0.35 && show_banners {
            for b in st.buildings.values().filter(|b| b.kind.is_city() && st.map.index(b.hex).is_some_and(|i| fog[i] > 0)) {
                let c = self.near_copy(hex_center(b.hex));
                let q = self.view.w2s_h(c, 34.0);
                if q.x < -200.0 || q.y < -60.0 || q.x > sw + 200.0 || q.y > sh + 60.0 {
                    continue;
                }
                let p = &st.players[b.owner as usize];
                let col = rgb(p.color);
                let ally = viewer.is_some_and(|v| st.is_ally(v, b.owner));
                let mut label = if b.kind == BuildingKind::CityHall { format!("★ {} · {}", b.name, p.name) } else { format!("{} · {}", b.name, p.name) };
                if ally {
                    label.push_str(" · союзник");
                }
                let tw = self.gfx.text_w(&label, 13, true);
                let (w, hgt) = (tw + 18.0, 22.0);
                let (x, y) = (q.x - w / 2.0, q.y - hgt);
                draw_rectangle(x + 2.0, y + 3.0, w, hgt, Color::new(0.0, 0.0, 0.0, 0.35));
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

/// Затемнение по краям экрана — взгляд собирается к центру.
fn vignette(sw: f32, sh: f32) {
    use macroquad::models::{Mesh, Vertex};
    let edge = [0u8, 0, 0, 0];
    let dark = [0u8, 6, 14, 110];
    let (bw, bh) = (sw * 0.18, sh * 0.2);
    let v = |x: f32, y: f32, c: [u8; 4]| Vertex::new(x, y, 0.0, 0.0, 0.0, Color::from_rgba(c[0], c[1], c[2], c[3]));
    // внешний прямоугольник тёмный, внутренний прозрачный
    let o = [(0.0, 0.0), (sw, 0.0), (sw, sh), (0.0, sh)];
    let i = [(bw, bh), (sw - bw, bh), (sw - bw, sh - bh), (bw, sh - bh)];
    let mut vertices = Vec::new();
    for p in o {
        vertices.push(v(p.0, p.1, dark));
    }
    for p in i {
        vertices.push(v(p.0, p.1, edge));
    }
    let mut indices = Vec::new();
    for k in 0..4u16 {
        let n = (k + 1) % 4;
        indices.extend([k, n, 4 + n, k, 4 + n, 4 + k]);
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}
