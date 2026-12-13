//! Окна: дерево исследований, дипломатия, подтверждение ядерного удара.

use crate::game::{Action, App, Frame};
use crate::gfx::*;
use crate::icons::*;
use crate::theme::*;
use buildastrat_core::defs::{BuildingKind, Infra, UnitKind};
use buildastrat_core::tech::Tech;
use buildastrat_core::{Command, GameState};
use macroquad::prelude::*;

/// Глубина технологии в дереве (номер колонки).
fn depth(t: Tech) -> usize {
    t.def().requires.iter().map(|r| depth(*r) + 1).max().unwrap_or(0)
}

/// Что открывает технология (для подписи в узле).
pub fn unlocks(t: Tech) -> (Vec<BuildingKind>, Vec<UnitKind>, Vec<Infra>) {
    let b = BuildingKind::SHOP.iter().copied().filter(|k| k.def().tech == Some(t)).collect();
    let u = UnitKind::SHOP.iter().copied().filter(|k| k.def().tech == Some(t)).collect();
    let i = Infra::ALL.iter().copied().filter(|k| k.tech() == t).collect();
    (b, u, i)
}

impl App {
    pub fn draw_tech_tree(&self, st: &GameState, fr: &mut Frame) {
        let Some(v) = self.backend.viewer() else { return };
        let me = &st.players[v as usize];
        let sci = self.econ.as_ref().map_or(0, |e| e.2.science);
        draw_rectangle(0.0, 0.0, uw(), uh(), Color::new(0.0, 0.02, 0.05, 0.85));
        let r = Rect::new(20.0, 50.0, uw() - 40.0, uh() - 70.0);
        fr.rects.push(r);
        panel(r);
        self.gfx.text("ДЕРЕВО ИССЛЕДОВАНИЙ", r.x + 24.0, r.y + 36.0, 22, GILT, true);
        let sub = if r.h > r.w { format!("Наука: +{sci} в ход · НИИ дают больше всего") } else { format!("Наука: +{sci} в ход · НИИ дают больше всего · выберите доступную технологию") };
        self.gfx.text(&sub, r.x + 24.0, r.y + 58.0, 13, TEXT_DIM, false);
        if self.gfx.button(Rect::new(r.x + r.w - 130.0, r.y + 14.0, 110.0, 30.0), "Закрыть", true) {
            fr.actions.push(Action::Tech(false));
        }

        let cols = Tech::ALL.iter().map(|t| depth(*t)).max().unwrap_or(0) + 1;
        // вертикальный экран: эпохи идут сверху вниз, а не слева направо
        let tall = r.h > r.w;
        // в вертикальном окне эпоха занимает несколько строк по per_row технологий
        let per_row = if tall { (((r.w - 36.0) / 202.0).floor() as usize).max(1) } else { usize::MAX };
        let nw = if tall { (r.w - 48.0 - 12.0 * (per_row as f32 - 1.0)) / per_row as f32 } else { 196.0 };
        let nh = 76.0;
        let gap_x = ((r.w - 60.0 - nw * cols as f32) / (cols as f32 - 1.0)).max(14.0);
        let lines: Vec<usize> = (0..cols).map(|c| Tech::ALL.iter().filter(|t| depth(**t) == c).count().div_ceil(per_row.min(16)).max(1)).collect();
        let total: f32 = lines.iter().map(|l| *l as f32 * (nh + 14.0) + 24.0).sum();
        let gap_y = ((r.h - 120.0 - total) / (cols as f32 - 1.0)).clamp(10.0, 40.0);
        let era_y = |c: usize| r.y + 104.0 + (0..c).map(|j| lines[j] as f32 * (nh + 14.0) + 24.0 + gap_y).sum::<f32>();
        let mut rows = vec![0usize; cols];
        let mut pos = std::collections::BTreeMap::new();
        for t in Tech::ALL {
            let c = depth(t);
            let (x, y) = if tall {
                (r.x + 24.0 + (rows[c] % per_row) as f32 * (nw + 12.0), era_y(c) + 20.0 + (rows[c] / per_row) as f32 * (nh + 14.0))
            } else {
                (r.x + 30.0 + c as f32 * (nw + gap_x), r.y + 100.0 + rows[c] as f32 * (nh + 26.0))
            };
            rows[c] += 1;
            pos.insert(t, Rect::new(x, y, nw, nh));
        }
        // связи
        for t in Tech::ALL {
            let to = pos[&t];
            for req in t.def().requires {
                let from = pos[req];
                let col = if me.knows(*req) { alpha(GILT, 0.8) } else { alpha(TEXT_DIM, 0.4) };
                if tall {
                    let (a, b) = (vec2(from.x + from.w / 2.0, from.y + from.h), vec2(to.x + to.w / 2.0, to.y));
                    let mid = b.y - 26.0;
                    draw_line(a.x, a.y, a.x, mid, 2.0, col);
                    draw_line(a.x, mid, b.x, mid, 2.0, col);
                    draw_line(b.x, mid, b.x, b.y, 2.0, col);
                } else {
                    let (a, b) = (vec2(from.x + from.w, from.y + from.h / 2.0), vec2(to.x, to.y + to.h / 2.0));
                    let mid = (a.x + b.x) / 2.0;
                    draw_line(a.x, a.y, mid, a.y, 2.0, col);
                    draw_line(mid, a.y, mid, b.y, 2.0, col);
                    draw_line(mid, b.y, b.x, b.y, 2.0, col);
                }
            }
        }
        // эпохи
        for c in 0..cols {
            let first = Tech::ALL.iter().filter(|t| depth(**t) == c).map(|t| t.def().year).min().unwrap_or(1900);
            if tall {
                self.gfx.text(&format!("{first}-е"), r.x + 24.0, era_y(c) + 12.0, 13, GILT_DIM, true);
            } else {
                let x = r.x + 30.0 + c as f32 * (nw + gap_x);
                self.gfx.text(&format!("{first}-е"), x, r.y + 90.0, 13, GILT_DIM, true);
            }
        }
        for t in Tech::ALL {
            let n = pos[&t];
            let d = t.def();
            let known = me.knows(t);
            let current = me.research == Some(t);
            let avail = st.can_research(v, t);
            let hov = n.contains(umouse());
            let bg = if known {
                Color::new(0.28, 0.23, 0.10, 1.0)
            } else if current {
                Color::new(0.10, 0.25, 0.38, 1.0)
            } else if avail {
                if hov { PANEL_HI } else { Color::new(0.08, 0.15, 0.23, 1.0) }
            } else {
                Color::new(0.06, 0.08, 0.11, 1.0)
            };
            draw_rectangle(n.x, n.y, n.w, n.h, bg);
            draw_rectangle_lines(n.x, n.y, n.w, n.h, if current { 2.5 } else { 1.5 }, if known { GILT } else if current { SCIENCE } else if avail { GILT_DIM } else { alpha(TEXT_DIM, 0.4) });
            let tc = if known || avail || current { TEXT } else { TEXT_DIM };
            self.gfx.text(d.name, n.x + 10.0, n.y + 20.0, 14, tc, true);
            self.gfx.text(&d.year.to_string(), n.x + n.w - 40.0, n.y + 38.0, 11, GILT_DIM, false);
            let status = if known {
                "изучено".to_string()
            } else {
                let left = if current { (d.cost - me.science).max(0) } else { d.cost };
                let turns = if sci > 0 { (left + sci - 1) / sci } else { 99 };
                format!("{} очков · ~{turns} х.", d.cost)
            };
            self.gfx.text(&status, n.x + 10.0, n.y + 38.0, 11, if known { GILT } else { TEXT_DIM }, false);
            if current {
                let f = (me.science as f32 / d.cost as f32).clamp(0.0, 1.0);
                draw_rectangle(n.x + 2.0, n.y + n.h - 5.0, (n.w - 4.0) * f, 3.0, SCIENCE);
            }
            // что открывает
            let (bs, us, is) = unlocks(t);
            let mut ix = n.x + 14.0;
            let iy = n.y + 58.0;
            for b in &bs {
                draw_rectangle(ix - 10.0, iy - 10.0, 20.0, 20.0, Color::from_rgba(225, 220, 204, 255));
                building_icon(*b, vec2(ix, iy), 8.0);
                ix += 24.0;
            }
            for u in &us {
                draw_circle(ix, iy, 10.0, rgb(me.color));
                unit_icon(*u, vec2(ix, iy), 7.0, WHITE);
                ix += 24.0;
            }
            for i in &is {
                let c = match i {
                    Infra::Road => GILT,
                    Infra::PowerLine => POWER,
                    Infra::WaterPipe => WATER,
                    Infra::OilPipe => FUEL,
                };
                draw_line(ix - 9.0, iy, ix + 9.0, iy, 4.0, c);
                ix += 24.0;
            }
            if t == Tech::NuclearWeapons {
                trefoil(vec2(ix, iy), 9.0, Color::new(0.95, 0.85, 0.1, 1.0), BLACK);
            }
            if hov {
                let mut tip = vec![(format!("{} ({})", d.name, d.year), GILT)];
                tip.extend(self.gfx.wrap(d.desc, 14, 320.0).into_iter().map(|l| (l, TEXT)));
                if !d.requires.is_empty() {
                    let names: Vec<&str> = d.requires.iter().map(|r| r.def().name).collect();
                    tip.push((format!("Требует: {}", names.join(", ")), TEXT_DIM));
                }
                if avail && !current {
                    tip.push(("Нажмите, чтобы исследовать".into(), SCIENCE));
                }
                fr.tooltip = tip;
                if avail && left_click() {
                    crate::audio::play(crate::audio::Sfx::Click);
                    fr.actions.push(Action::Cmd(Command::SetResearch { tech: t }));
                }
            }
        }
    }

    pub fn draw_diplomacy(&self, st: &GameState, fr: &mut Frame) {
        let Some(v) = self.backend.viewer() else { return };
        if let Some(p) = self.trade_with {
            self.draw_trade(st, v, p, fr);
            return;
        }
        let others: Vec<u8> = (0..st.players.len() as u8).filter(|p| *p != v).collect();
        // узкий экран: кнопки — второй строкой под именем
        let nr = narrow();
        let row_h = if nr { 100.0 } else { 64.0 };
        let w = if nr { uw() - 16.0 } else { 780.0 };
        let h = if nr { 130.0 } else { 110.0 } + others.len() as f32 * row_h + 40.0;
        draw_rectangle(-500.0, -500.0, uw() + 1000.0, uh() + 1000.0, Color::new(0.0, 0.02, 0.05, 0.75));
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        fr.rects.push(r);
        panel(r);
        self.gfx.text("ДИПЛОМАТИЯ", r.x + 24.0, r.y + 38.0, 22, GILT, true);
        let mut y = r.y + 62.0;
        for l in self.gfx.wrap("Союз только отмечает союзников; атака на союзника — с предупреждением.", 13, r.w - 48.0) {
            self.gfx.text(&l, r.x + 24.0, y, 13, TEXT_DIM, false);
            y += 17.0;
        }
        y += 4.0;
        for p in others {
            let pl = &st.players[p as usize];
            let rr = Rect::new(r.x + 20.0, y, r.w - 40.0, row_h - 8.0);
            draw_rectangle(rr.x, rr.y, rr.w, rr.h, Color::new(0.07, 0.12, 0.19, 1.0));
            draw_rectangle(rr.x + 12.0, rr.y + 18.0, 20.0, 20.0, rgb(pl.color));
            self.gfx.text(&pl.name, rr.x + 44.0, rr.y + 24.0, 16, TEXT, true);
            let kind = if pl.ai { "компьютер" } else if pl.away { "человек (не в сети)" } else { "человек" };
            self.gfx.text(kind, rr.x + 44.0, rr.y + 44.0, 12, TEXT_DIM, false);
            let ally = st.is_ally(v, p);
            let incoming = st.proposals.contains(&(p, v));
            let outgoing = st.proposals.contains(&(v, p));
            let (status, col) = if pl.defeated {
                ("выбыл", TEXT_DIM)
            } else if ally {
                ("союзник", ALLY)
            } else if incoming {
                ("предлагает союз", ALLY)
            } else if outgoing {
                ("ждёт ответа", GILT)
            } else {
                ("нейтралитет", TEXT)
            };
            if nr {
                self.gfx.text(status, rr.x + rr.w - 12.0 - self.gfx.text_w(status, 13, true), rr.y + 24.0, 13, col, true);
            } else {
                self.gfx.text(status, rr.x + 210.0, rr.y + 34.0, 13, col, true);
            }
            if !pl.defeated {
                let (b1, b2, b0) = if nr {
                    let bw = (rr.w - 48.0) / 3.0;
                    (Rect::new(rr.x + 24.0 + bw, rr.y + 54.0, bw, 34.0), Rect::new(rr.x + 36.0 + bw * 2.0, rr.y + 54.0, bw, 34.0), Rect::new(rr.x + 12.0, rr.y + 54.0, bw, 34.0))
                } else {
                    (Rect::new(rr.x + rr.w - 300.0, rr.y + 12.0, 140.0, 32.0), Rect::new(rr.x + rr.w - 150.0, rr.y + 12.0, 140.0, 32.0), Rect::new(rr.x + rr.w - 420.0, rr.y + 12.0, 110.0, 32.0))
                };
                // обмен: входящее предложение подсвечено
                let incoming_trade = st.trades.contains_key(&format!("{p}-{v}"));
                if self.gfx.button(b0, if incoming_trade { "Обмен ●" } else { "Обмен" }, true) {
                    fr.actions.push(Action::Trade(Some(p)));
                }
                if ally {
                    if self.gfx.button(b2, "Разорвать", true) {
                        fr.actions.push(Action::Cmd(Command::BreakAlliance { with: p }));
                    }
                } else if incoming {
                    if self.gfx.button(b1, "Принять", true) {
                        fr.actions.push(Action::Cmd(Command::AnswerAlliance { from: p, accept: true }));
                    }
                    if self.gfx.button(b2, "Отклонить", true) {
                        fr.actions.push(Action::Cmd(Command::AnswerAlliance { from: p, accept: false }));
                    }
                } else if self.gfx.button(b2, "Предложить союз", !outgoing) {
                    fr.actions.push(Action::Cmd(Command::ProposeAlliance { to: p }));
                }
            }
            y += row_h;
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 80.0, r.y + r.h - 46.0, 160.0, 32.0), "Закрыть", true) {
            fr.actions.push(Action::Diplomacy(false));
        }
    }

    /// Подтверждение ядерного удара.
    pub fn draw_nuke_confirm(&self, st: &GameState, target: buildastrat_core::Hex, fr: &mut Frame) {
        let Some(v) = self.backend.viewer() else { return };
        let blast = st.nuke_blast(v, target);
        draw_rectangle(0.0, 0.0, uw(), uh(), Color::new(0.1, 0.0, 0.0, 0.55));
        let r = Rect::new((uw() - 520.0) / 2.0, (uh() - 300.0) / 2.0, 520.0, 300.0);
        fr.rects.push(r);
        panel(r);
        trefoil(vec2(r.x + r.w / 2.0, r.y + 52.0), 26.0, Color::new(0.95, 0.85, 0.1, 1.0), BLACK);
        self.gfx.text_c("ЯДЕРНЫЙ УДАР", r.x + r.w / 2.0, r.y + 102.0, 22, BAD, true);
        let mut y = r.y + 140.0;
        for (l, c) in [
            (format!("Под ударом: {} клеток, юнитов {}, построек {}", blast.hexes.len(), blast.units, blast.buildings), TEXT),
            ("Всё в радиусе 1 будет уничтожено, земля заражена на 8 ходов".to_string(), TEXT_DIM),
            (if blast.hits_friends { "ВНИМАНИЕ: пострадают ваши или союзные объекты!".to_string() } else { String::new() }, BAD),
        ] {
            self.gfx.text_c(&l, r.x + r.w / 2.0, y, 14, c, c == BAD);
            y += 24.0;
        }
        if self.gfx.button(Rect::new(r.x + 40.0, r.y + r.h - 54.0, 200.0, 36.0), "Отмена", true) {
            fr.actions.push(Action::FriendlyFire(false));
        }
        if self.gfx.button(Rect::new(r.x + r.w - 240.0, r.y + r.h - 54.0, 200.0, 36.0), "Запуск", true) {
            fr.actions.push(Action::FriendlyFire(true));
        }
    }
}

impl App {
    /// Окно обмена с игроком `p`: входящее предложение и черновик своего.
    fn draw_trade(&self, st: &GameState, v: u8, p: u8, fr: &mut Frame) {
        use buildastrat_core::defs::Material;
        let nr = narrow();
        let w = if nr { uw() - 16.0 } else { 720.0 };
        let h = if nr { (uh() - 16.0).min(760.0) } else { 600.0 };
        draw_rectangle(-500.0, -500.0, uw() + 1000.0, uh() + 1000.0, Color::new(0.0, 0.02, 0.05, 0.75));
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        fr.rects.push(r);
        panel(r);
        let pl = &st.players[p as usize];
        self.gfx.text(&format!("ОБМЕН: {}", pl.name), r.x + 24.0, r.y + 38.0, 20, GILT, true);
        let me = &st.players[v as usize];
        let describe = |o: &buildastrat_core::TradeOffer, give: bool| -> String {
            let (s, m) = if give { (&o.give, o.give_money) } else { (&o.get, o.get_money) };
            let mut parts: Vec<String> = Vec::new();
            if m > 0 {
                parts.push(format!("{m} денег"));
            }
            for mt in Material::ALL {
                if s.get(mt) > 0 {
                    parts.push(format!("{} {}", s.get(mt), mt.name().to_lowercase()));
                }
            }
            if parts.is_empty() { "ничего".into() } else { parts.join(", ") }
        };
        let mut y = r.y + 58.0;
        // входящее предложение
        if let Some(o) = st.trades.get(&format!("{p}-{v}")) {
            draw_rectangle(r.x + 16.0, y, r.w - 32.0, 96.0, Color::new(0.10, 0.18, 0.14, 1.0));
            self.gfx.text(&format!("{} предлагает:", pl.name), r.x + 28.0, y + 20.0, 14, GOOD, true);
            let mut ly = y + 38.0;
            for l in self.gfx.wrap(&format!("отдаёт {} — хочет {}", describe(o, true), describe(o, false)), 13, r.w - 56.0).into_iter().take(2) {
                self.gfx.text(&l, r.x + 28.0, ly, 13, TEXT, false);
                ly += 17.0;
            }
            let bw = 150.0_f32.min((r.w - 72.0) / 2.0);
            if self.gfx.button(Rect::new(r.x + 28.0, y + 60.0, bw, 30.0), "Принять", true) {
                fr.actions.push(Action::Cmd(Command::AnswerTrade { from: p, accept: true }));
            }
            if self.gfx.button(Rect::new(r.x + 36.0 + bw, y + 60.0, bw, 30.0), "Отклонить", true) {
                fr.actions.push(Action::Cmd(Command::AnswerTrade { from: p, accept: false }));
            }
            y += 106.0;
        }
        // своё предложение, ждущее ответа
        if let Some(o) = st.trades.get(&format!("{v}-{p}")) {
            let t = format!("Ваше предложение ждёт ответа: {} за {}", describe(o, true), describe(o, false));
            let mut ly = y + 14.0;
            for l in self.gfx.wrap(&t, 13, r.w - 170.0).into_iter().take(2) {
                self.gfx.text(&l, r.x + 24.0, ly, 13, GILT, false);
                ly += 17.0;
            }
            if self.gfx.button(Rect::new(r.x + r.w - 136.0, y, 112.0, 30.0), "Отозвать", true) {
                fr.actions.push(Action::Cmd(Command::CancelTrade { to: p }));
            }
            y += 44.0;
        }
        // черновик: две колонки (на узком экране — друг под другом)
        let d = &self.trade_draft;
        let goods: Vec<(Option<Material>, &str)> = std::iter::once((None, "Деньги")).chain(Material::ALL.iter().filter(|m| **m != Material::Uranium).map(|m| (Some(*m), if *m == Material::Food { "Еда" } else { m.name() }))).collect();
        let row_h = 30.0;
        let col_w = if nr { r.w - 32.0 } else { (r.w - 48.0) / 2.0 };
        for (side, get) in [(0, false), (1, true)] {
            let (cx, cy) = if nr { (r.x + 16.0, y + side as f32 * (goods.len() as f32 * row_h + 30.0)) } else { (r.x + 16.0 + side as f32 * (col_w + 16.0), y) };
            self.gfx.text(if get { "Вы получаете" } else { "Вы отдаёте" }, cx + 4.0, cy + 18.0, 15, GILT, true);
            for (i, (g, name)) in goods.iter().enumerate() {
                let ry = cy + 26.0 + i as f32 * row_h;
                let (stock, money) = if get { (&d.get, d.get_money) } else { (&d.give, d.give_money) };
                let val = g.map_or(money, |m| stock.get(m));
                let have = g.map_or(me.money, |m| me.stock.get(m));
                self.gfx.text(name, cx + 4.0, ry + 20.0, 13, TEXT, false);
                if !get {
                    self.gfx.text(&format!("из {have}"), cx + 112.0, ry + 20.0, 11, TEXT_DIM, false);
                }
                let step = if g.is_none() { 10 } else { 1 };
                let bx = cx + col_w - 4.0;
                let bs = [(-10 * step, "−−"), (-step, "−"), (step, "+"), (10 * step, "++")];
                let vw = 46.0;
                let vx = bx - 4.0 * 34.0 - vw;
                self.gfx.text_c(&val.to_string(), vx + vw / 2.0 - 4.0, ry + 14.0, 14, if val > 0 { GILT } else { TEXT_DIM }, true);
                for (k, (dlt, l)) in bs.iter().enumerate() {
                    let br = Rect::new(vx + vw + k as f32 * 34.0 - 4.0, ry + 2.0, 32.0, row_h - 4.0);
                    let ok = !(*dlt > 0 && !get && val + dlt > have) && !(*dlt < 0 && val == 0);
                    if self.gfx.button(br, l, ok) {
                        fr.actions.push(Action::TradeEdit(get, *g, *dlt));
                    }
                }
            }
        }
        let by = r.y + r.h - 52.0;
        let bw = if nr { (r.w - 64.0) / 2.0 } else { 200.0 };
        if self.gfx.button(Rect::new(r.x + 24.0, by, bw, 36.0), "Назад", true) {
            fr.actions.push(Action::Trade(None));
        }
        if self.gfx.button(Rect::new(r.x + r.w - 24.0 - bw, by, bw, 36.0), "Предложить", !d.is_empty()) {
            fr.actions.push(Action::Cmd(Command::OfferTrade { to: p, offer: *d }));
            fr.actions.push(Action::Trade(None));
        }
    }
}
