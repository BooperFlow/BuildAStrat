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
        let sub = if r.h > r.w {
            format!("{} г. · наука +{sci} в год", st.year())
        } else {
            format!("Сейчас {} г. · наука +{sci} в год · опережать время дорого, догонять — дешевле", st.year())
        };
        self.gfx.text(&sub, r.x + 24.0, r.y + 58.0, 13, TEXT_DIM, false);
        if self.gfx.button(Rect::new(r.x + r.w - 130.0, r.y + 14.0, 110.0, 30.0), "Закрыть", true) {
            fr.actions.push(Action::Tech(false));
        }
        // направления, проекты, доктрина
        let busy = st.researching(v);
        let slots = st.research_slots(v);
        self.gfx.text(&format!("Направлений: {}/{slots} (больше — с НИИ и университетами)", busy.len()), r.x + 24.0, r.y + 78.0, 12, SCIENCE, false);
        {
            use buildastrat_core::research::Project;
            let pr = Rect::new(r.x + r.w - 380.0, r.y + 14.0, 120.0, 30.0);
            let open = self.dropdown == Some((251, 7));
            let label = match me.project {
                Some(ps) => format!("{} · {} х.", ps.kind.name(), ps.done_at.saturating_sub(st.turn)),
                None => "Проекты ▾".to_string(),
            };
            let pr = if me.project.is_some() { Rect::new(r.x + r.w - 470.0, pr.y, 210.0, 30.0) } else { pr };
            if self.gfx.button_sized(pr, &label, me.project.is_none(), 12) {
                fr.actions.push(Action::Dropdown(if open { None } else { Some((251, 7)) }));
            }
            if open {
                let mut items: Vec<(String, bool, Action)> = Vec::new();
                for p in [Project::AtomicBomb, Project::SpaceProgram] {
                    let (m, stl, u, t, _) = p.cost();
                    let t = t as i64 * st.turns_per_year();
                    let ok = st.check_project(v, p);
                    items.push((format!("{} — {m} $, {stl} ст.{}, {t} х.", p.name(), if u > 0 { format!(", {u} ур.") } else { String::new() }), ok.is_ok(), Action::Cmd(Command::StartProject { project: p })));
                }
                let (m, stl, _, t, techs) = Project::Canal(buildastrat_core::Hex::new(0, 0)).cost();
                let t = t as i64 * st.turns_per_year();
                let can = techs.iter().all(|x| me.knows(*x)) && me.project.is_none();
                items.push((format!("Канал… — {m} $, {stl} ст., {t} х. (выбрать место)"), can, Action::Tool(Some(crate::game::Tool::Canal))));
                fr.overlay = Some((pr, items));
            }
            let dr = Rect::new(r.x + r.w - 250.0, r.y + 14.0, 112.0, 30.0);
            let dopen = self.dropdown == Some((251, 8));
            let dl = me.doctrine.map_or("Доктрина ▾".to_string(), |d| d.name().to_string());
            if self.gfx.button_sized(dr, &dl, me.doctrine.is_none() && me.knows(Tech::MilitaryScience), 12) {
                fr.actions.push(Action::Dropdown(if dopen { None } else { Some((251, 8)) }));
            }
            if dr.contains(umouse()) {
                fr.tooltip = match me.doctrine {
                    Some(d) => vec![(d.name().into(), GILT), (d.desc().into(), TEXT)],
                    None => vec![("Военная доктрина".into(), GILT), ("Выбирается один раз после «Военного дела»".into(), TEXT)],
                };
            }
            if dopen {
                let items = buildastrat_core::army::Doctrine::ALL.iter().map(|d| (format!("{} — {}", d.name(), d.desc()), true, Action::Cmd(Command::SetDoctrine { doctrine: *d }))).collect();
                fr.overlay = Some((dr, items));
            }
        }

        let cols = Tech::ALL.iter().map(|t| depth(*t)).max().unwrap_or(0) + 1;
        // вертикальный экран: эпохи идут сверху вниз, а не слева направо
        let tall = r.h > r.w;
        // в вертикальном окне эпоха занимает несколько строк по per_row технологий
        let per_row = if tall { (((r.w - 36.0) / 202.0).floor() as usize).max(1) } else { usize::MAX };
        let nw = if tall { (r.w - 48.0 - 12.0 * (per_row as f32 - 1.0)) / per_row as f32 } else { 196.0 };
        // по высоте всё дерево должно влезать в окно: узлы ниже, если технологий в эпохе много
        let max_rows = (0..cols).map(|c| Tech::ALL.iter().filter(|t| depth(**t) == c).count()).max().unwrap_or(1).max(1) as f32;
        let step_y = if tall { 90.0 } else { ((r.h - 124.0) / max_rows).min(102.0) };
        let nh: f32 = if tall { 76.0 } else { (step_y - 8.0).clamp(58.0, 76.0) };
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
                (r.x + 30.0 + c as f32 * (nw + gap_x), r.y + 114.0 + rows[c] as f32 * step_y)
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
                self.gfx.text(&format!("{first}-е"), x, r.y + 106.0, 13, GILT_DIM, true);
            }
        }
        for t in Tech::ALL {
            let n = pos[&t];
            let d = t.def();
            let known = me.knows(t);
            let current = busy.contains(&t);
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
            self.gfx.text_fit(d.name, n.x + 10.0, n.y + 19.0, 14, n.w - 18.0, tc, true);
            self.gfx.text(&d.year.to_string(), n.x + n.w - 40.0, n.y + 35.0, 11, GILT_DIM, false);
            let cost = st.research_cost(v, t);
            let status = if known {
                "изучено".to_string()
            } else {
                let share = if busy.is_empty() { sci } else { sci / busy.len() as i64 };
                let left = if current { (cost - st.progress_of(v, t)).max(0) } else { cost };
                let sci = if current { share } else { sci };
                let turns = if sci > 0 { (left + sci - 1) / sci } else { 99 };
                format!("{cost} очков · ~{turns} х.")
            };
            self.gfx.text_fit(&status, n.x + 10.0, n.y + 35.0, 11, n.w - 58.0, if known { GILT } else { TEXT_DIM }, false);
            if current {
                let f = (st.progress_of(v, t) as f32 / cost as f32).clamp(0.0, 1.0);
                draw_rectangle(n.x + 2.0, n.y + n.h - 5.0, (n.w - 4.0) * f, 3.0, SCIENCE);
            }
            // что открывает
            let (bs, us, is) = unlocks(t);
            let mut ix = n.x + 14.0;
            let iy = n.y + (nh - 14.0).max(50.0);
            // значки не выходят за узел: при нехватке места сдвигаются плотнее
            let count = bs.len() + us.len() + is.len() + usize::from(t == Tech::NuclearWeapons);
            let step = if count > 1 { ((n.w - 28.0) / (count as f32 - 1.0)).min(24.0) } else { 24.0 };
            for b in &bs {
                draw_rectangle(ix - 10.0, iy - 10.0, 20.0, 20.0, Color::from_rgba(225, 220, 204, 255));
                building_icon(*b, vec2(ix, iy), 8.0);
                ix += step;
            }
            for u in &us {
                draw_circle(ix, iy, 10.0, rgb(me.color));
                unit_icon(*u, vec2(ix, iy), 7.0, WHITE);
                ix += step;
            }
            for i in &is {
                let c = match i {
                    Infra::Road => GILT,
                    Infra::PowerLine => POWER,
                    Infra::WaterPipe => WATER,
                    Infra::OilPipe => FUEL,
                    Infra::Rail => TEXT_DIM,
                };
                draw_line(ix - 9.0, iy, ix + 9.0, iy, 4.0, c);
                ix += step;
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
                if !known {
                    let ahead = d.year.saturating_sub(st.year());
                    let others = st.players.iter().filter(|o| o.id != v && !o.defeated && o.knows(t)).count();
                    tip.push((format!("Цена: {cost} (обычная {})", d.cost), TEXT));
                    if ahead > 0 {
                        tip.push((format!("Опережение времени на {ahead} лет: дороже (+10% за год, до ×3)"), BAD));
                    }
                    if others > 0 {
                        tip.push((format!("Уже известна {others} державам: дешевле (−20% за каждую)"), GOOD));
                    }
                }
                if t == Tech::NuclearWeapons && !known {
                    tip.push(("Только через национальный «Атомный проект»".into(), BAD));
                }
                if current {
                    tip.push(("Нажмите, чтобы снять с исследования".into(), SCIENCE));
                } else if avail {
                    tip.push(("Нажмите, чтобы исследовать (параллельно, если есть свободное направление)".into(), SCIENCE));
                }
                fr.tooltip = tip;
                if (avail || current) && left_click() {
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
        if let Some(p) = self.peace_with {
            self.draw_peace(st, v, p, fr);
            return;
        }
        if let Some(p) = self.msg_to {
            self.draw_hotline(st, p, fr);
            return;
        }
        let realistic = st.victory.realistic;
        let others: Vec<u8> = (0..st.players.len() as u8).filter(|p| *p != v).collect();
        // узкий экран: кнопки — в две строки под именем
        let nr = narrow();
        let row_h = if nr { 120.0 } else { 104.0 };
        let w = if nr { uw() - 16.0 } else { 900.0 };
        let policy_h = if realistic { 48.0 } else { 0.0 };
        let h = (if nr { 120.0 } else { 100.0 } + policy_h + others.len() as f32 * row_h + 40.0).min(uh() - 16.0);
        draw_rectangle(-500.0, -500.0, uw() + 1000.0, uh() + 1000.0, Color::new(0.0, 0.02, 0.05, 0.75));
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        fr.rects.push(r);
        panel(r);
        self.gfx.text("ДИПЛОМАТИЯ", r.x + 24.0, r.y + 38.0, 22, GILT, true);
        let me = &st.players[v as usize];
        let mut y = r.y + 50.0;
        if realistic {
            // форма правления, нейтралитет, международная организация
            let gov = format!("{}{}", me.government.name(), if me.neutral { " · нейтралитет" } else { "" });
            let gr = Rect::new(r.x + 250.0, r.y + 16.0, 220.0, 28.0);
            let gopen = self.dropdown == Some((250, 9));
            if self.gfx.button_sized(gr, &format!("{gov} ▾"), true, 12) {
                fr.actions.push(Action::Dropdown(if gopen { None } else { Some((250, 9)) }));
            }
            if gopen {
                use buildastrat_core::diplomacy::Government;
                let early = st.turn <= 3;
                let items = vec![
                    ("Демократия: войну без повода объявить труднее, демократии доверяют".to_string(), early && me.government != Government::Democracy, Action::Cmd(Command::SetGovernment { government: Government::Democracy })),
                    ("Диктатура: войны по своей воле, риск переворота".to_string(), early && me.government != Government::Dictatorship, Action::Cmd(Command::SetGovernment { government: Government::Dictatorship })),
                    (if me.neutral { "Отказаться от нейтралитета".to_string() } else { "Объявить нейтралитет".to_string() }, true, Action::Cmd(Command::SetNeutral { on: !me.neutral })),
                ];
                fr.overlay = Some((gr, items));
            }
            if let Some(w) = &st.world {
                let names: Vec<&str> = w.permanent.iter().map(|p| st.players[*p as usize].name.as_str()).collect();
                let mut t = format!("{}: постоянные члены СБ — {}", w.name(), names.join(", "));
                if st.sanctioned(v) {
                    t += &format!(" · против вас санкции до хода {}", me.sanctions_until);
                }
                self.gfx.text(&t, r.x + 24.0, r.y + r.h - 56.0, 12, if st.sanctioned(v) { BAD } else { TEXT_DIM }, false);
            }
            self.gfx.text(&format!("Доверие к вам: {} · воля {}%", me.trust, me.will), r.x + r.w - 24.0 - self.gfx.text_w(&format!("Доверие к вам: {} · воля {}%", me.trust, me.will), 13, false), r.y + 34.0, 13, TEXT_DIM, false);
            // политика: налоги и военная экономика (на узком экране — выпадающее меню)
            y += 6.0;
            let names = ["низкие", "обычные", "высокие"];
            if nr {
                let br = Rect::new(r.x + 24.0, y + 4.0, r.w - 48.0, 32.0);
                let open = self.dropdown == Some((255, 3));
                let label = format!("Налоги: {}{} {}", names[me.tax.min(2) as usize], if me.war_economy { " · военная экономика" } else { "" }, if open { "▴" } else { "▾" });
                if self.gfx.button(br, &label, true) {
                    fr.actions.push(Action::Dropdown(if open { None } else { Some((255, 3)) }));
                }
                if open {
                    let mut items: Vec<(String, bool, Action)> = names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| (format!("Налоги {n}"), me.tax != i as u8, Action::Cmd(Command::SetPolicy { tax: i as u8, war_economy: me.war_economy })))
                        .collect();
                    items.push((if me.war_economy { "Выключить военную экономику".into() } else { "Военная экономика".into() }, true, Action::Cmd(Command::SetPolicy { tax: me.tax, war_economy: !me.war_economy })));
                    for (i, n) in ["как обычно", "жильё", "промышленность", "армия"].iter().enumerate() {
                        items.push((format!("Энергия первым: {n}"), me.power_priority != i as u8, Action::Cmd(Command::SetPowerPriority { priority: i as u8 })));
                    }
                    fr.overlay = Some((br, items));
                }
            } else {
                self.gfx.text("Налоги:", r.x + 24.0, y + 22.0, 14, TEXT, true);
                let bw = 100.0;
                for (i, n) in names.iter().enumerate() {
                    let br = Rect::new(r.x + 90.0 + i as f32 * (bw + 6.0), y + 4.0, bw, 30.0);
                    let on = me.tax == i as u8;
                    if self.gfx.button(br, &if on { format!("● {n}") } else { n.to_string() }, !on) {
                        fr.actions.push(Action::Cmd(Command::SetPolicy { tax: i as u8, war_economy: me.war_economy }));
                    }
                    if br.contains(umouse()) {
                        fr.tooltip = vec![
                            ("Налоги".into(), GILT),
                            ("Низкие: 75% налогов, население растёт быстрее, воля +1 в год".into(), TEXT),
                            ("Обычные: 100%".into(), TEXT),
                            ("Высокие: 130% налогов, рост вдвое медленнее, воля −1 в год".into(), TEXT),
                        ];
                    }
                }
                let pp = Rect::new(r.x + 90.0 + 3.0 * (bw + 6.0) + 226.0, y + 4.0, 200.0, 30.0);
                let popen = self.dropdown == Some((250, 10));
                let pnames = ["как обычно", "жильё", "промышленность", "армия"];
                if self.gfx.button_sized(pp, &format!("Энергия: {} ▾", pnames[me.power_priority.min(3) as usize]), true, 12) {
                    fr.actions.push(Action::Dropdown(if popen { None } else { Some((250, 10)) }));
                }
                if popen {
                    let items = pnames.iter().enumerate().map(|(i, n)| (format!("При нехватке энергии первым — {n}"), me.power_priority != i as u8, Action::Cmd(Command::SetPowerPriority { priority: i as u8 }))).collect();
                    fr.overlay = Some((pp, items));
                }
                let we = Rect::new(r.x + 90.0 + 3.0 * (bw + 6.0) + 10.0, y + 4.0, 210.0, 30.0);
                if self.gfx.button(we, if me.war_economy { "● Военная экономика" } else { "Военная экономика" }, true) {
                    fr.actions.push(Action::Cmd(Command::SetPolicy { tax: me.tax, war_economy: !me.war_economy }));
                }
                if we.contains(umouse()) {
                    fr.tooltip = vec![
                        ("Военная экономика".into(), GILT),
                        ("Военные заводы дают в полтора раза больше снаряжения;".into(), GOOD),
                        ("налоги −20%, рост вдвое медленнее, воля −1 в год.".into(), BAD),
                    ];
                }
            }
            y += policy_h;
        }
        y += 4.0;
        for p in others {
            if y + row_h > r.y + r.h - 50.0 {
                break;
            }
            self.draw_diplo_row(st, v, p, Rect::new(r.x + 16.0, y, r.w - 32.0, row_h - 8.0), nr, fr);
            y += row_h;
        }
        if self.gfx.button(Rect::new(r.x + r.w / 2.0 - 80.0, r.y + r.h - 46.0, 160.0, 32.0), "Закрыть", true) {
            fr.actions.push(Action::Diplomacy(false));
        }
        self.draw_dropdown(fr);
    }

    /// Строка дипломатии: статус, отношения и кнопки для одной державы.
    #[allow(clippy::too_many_arguments)]
    fn draw_diplo_row(&self, st: &GameState, v: u8, p: u8, rr: Rect, nr: bool, fr: &mut Frame) {
        let realistic = st.victory.realistic;
        let pl = &st.players[p as usize];
        draw_rectangle(rr.x, rr.y, rr.w, rr.h, Color::new(0.07, 0.12, 0.19, 1.0));
        draw_rectangle(rr.x + 12.0, rr.y + 14.0, 20.0, 20.0, rgb(pl.color));
        self.gfx.text(&pl.name, rr.x + 44.0, rr.y + 22.0, 16, TEXT, true);
        let kind = if pl.ai {
            if realistic { format!("компьютер, {}", pl.personality.name()) } else { "компьютер".into() }
        } else if pl.away {
            "человек (не в сети)".into()
        } else {
            "человек".into()
        };
        self.gfx.text(&kind, rr.x + 44.0, rr.y + 40.0, 12, TEXT_DIM, false);
        let ally = st.is_ally(v, p);
        let war = realistic && st.at_war(v, p);
        let truce = st.truce_until(v, p);
        let pact = st.pact(v, p);
        let incoming = st.proposals.contains(&(p, v));
        let outgoing = st.proposals.contains(&(v, p));
        let (status, col) = if pl.defeated {
            (if pl.capitulated { "капитулировал".to_string() } else { "выбыл".to_string() }, TEXT_DIM)
        } else if ally {
            ("союзник".into(), ALLY)
        } else if war {
            ("ВОЙНА".into(), BAD)
        } else if let Some(t) = truce {
            (format!("перемирие до хода {t}"), GILT)
        } else if let Some(pc) = pact {
            match pc.until {
                Some(u) => (format!("пакт денонсирован, до хода {u}"), GILT),
                None => ("пакт о ненападении".into(), GOOD),
            }
        } else if incoming {
            ("предлагает союз".into(), ALLY)
        } else if outgoing {
            ("ждёт ответа на союз".into(), GILT)
        } else {
            (if realistic { "мир".into() } else { "нейтралитет".into() }, TEXT)
        };
        let sx = if nr { rr.x + rr.w - 12.0 - self.gfx.text_w(&status, 14, true) } else { rr.x + 250.0 };
        self.gfx.text(&status, sx, rr.y + 22.0, 14, col, true);
        if realistic && !pl.defeated {
            let rel = st.relation(v, p);
            let rc = if rel > 15 { GOOD } else if rel < -15 { BAD } else { TEXT };
            let intel = st.intel(v, p);
            let info = format!(
                "{} · отношения {}{rel} · доверие {} · воля {}% · счёт {}:{}{}{}",
                pl.government.name(),
                if rel > 0 { "+" } else { "" },
                pl.trust,
                pl.will,
                st.score_vs(v, p),
                st.score_vs(p, v),
                if intel > 0 { format!(" · агентура {intel}%") } else { String::new() },
                if st.sanctioned(p) { " · под санкциями" } else { "" }
            );
            let ix = if nr { rr.x + 44.0 } else { rr.x + 250.0 };
            let iy = if nr { rr.y + 58.0 } else { rr.y + 42.0 };
            self.gfx.text(&info, ix, iy, 12, rc, false);
            if Rect::new(ix, iy - 14.0, self.gfx.text_w(&info, 12, false), 18.0).contains(umouse()) {
                fr.tooltip = vec![
                    ("Отношения (−100…100)".into(), GILT),
                    ("Растут от торговли, договоров, общего врага; падают от войны и ударов.".into(), TEXT),
                    ("Старые обиды забываются медленно.".into(), TEXT_DIM),
                    ("Доверие (0–100): падает от нарушенных договоров и нападений без объявления.".into(), TEXT),
                    ("Счёт войны: ваши успехи против их успехов — от него зависят условия мира.".into(), TEXT),
                ];
            }
        }
        if pl.defeated {
            return;
        }
        // кнопки: обмен и два выпадающих меню, чтобы строка не разрасталась
        let by = if nr { rr.y + 70.0 } else { rr.y + 58.0 };
        let bw = ((rr.w - 48.0) / 4.0).min(220.0);
        let b0 = Rect::new(rr.x + 12.0, by, bw, 34.0);
        let incoming_trade = st.trades.contains_key(&format!("{p}-{v}"));
        if self.gfx.button(b0, if incoming_trade { "Обмен ●" } else if realistic { "Обмен / ленд-лиз" } else { "Обмен" }, !war) {
            fr.actions.push(Action::Trade(Some(p)));
        }
        // пункты меню «Договоры»
        let mut treaties: Vec<(String, bool, Action)> = Vec::new();
        if !war {
            if ally {
                treaties.push(("Разорвать союз".into(), true, Action::Cmd(Command::BreakAlliance { with: p })));
            } else if incoming {
                treaties.push(("Принять союз".into(), true, Action::Cmd(Command::AnswerAlliance { from: p, accept: true })));
                treaties.push(("Отклонить союз".into(), true, Action::Cmd(Command::AnswerAlliance { from: p, accept: false })));
            } else {
                treaties.push((if outgoing { "Союз: ждём ответа".into() } else { "Предложить союз".into() }, !outgoing, Action::Cmd(Command::ProposeAlliance { to: p })));
            }
        }
        let pact_in = st.pact_offers.contains(&(p, v));
        let pact_out = st.pact_offers.contains(&(v, p));
        if realistic && !war {
            match pact {
                Some(pc) if pc.until.is_none() => treaties.push(("Денонсировать пакт (ещё 3 хода)".into(), true, Action::Cmd(Command::DenouncePact { with: p }))),
                Some(_) => {}
                None if pact_in => {
                    treaties.push(("Принять пакт о ненападении".into(), true, Action::Cmd(Command::AnswerPact { from: p, accept: true })));
                    treaties.push(("Отклонить пакт".into(), true, Action::Cmd(Command::AnswerPact { from: p, accept: false })));
                }
                None if !ally => treaties.push((if pact_out { "Пакт: ждём ответа".into() } else { "Пакт о ненападении".into() }, !pact_out, Action::Cmd(Command::ProposePact { to: p }))),
                None => {}
            }
        }
        let t_badge = incoming || pact_in;
        // пункты меню «Война и мир»
        let mut warpeace: Vec<(String, bool, Action)> = Vec::new();
        let peace_in = st.peace_offers.get(&format!("{p}-{v}")).cloned();
        if realistic {
            if war {
                if let Some(t) = &peace_in {
                    let mut parts = Vec::new();
                    if !t.cities.is_empty() {
                        parts.push(format!("городов {}", t.cities.len()));
                    }
                    if t.money > 0 {
                        parts.push(format!("репарации {}", t.money));
                    }
                    if t.money < 0 {
                        parts.push(format!("вам заплатят {}", -t.money));
                    }
                    let terms = if parts.is_empty() { "без условий".to_string() } else { parts.join(", ") };
                    warpeace.push((format!("Принять мир: {terms}"), true, Action::Cmd(Command::AnswerPeace { from: p, accept: true })));
                    warpeace.push(("Отвергнуть мир".into(), true, Action::Cmd(Command::AnswerPeace { from: p, accept: false })));
                }
                warpeace.push(("Предложить мир…".into(), true, Action::Peace(Some(p))));
            } else if !ally {
                let act = match st.check_declare_war(v, p, false) {
                    Ok(()) => Some(Action::Confirm(Command::DeclareWar { on: p, force: false }, buildastrat_core::war::NEED_DECLARE.into())),
                    Err(e) if e == buildastrat_core::war::NEED_BREAK => Some(Action::Confirm(Command::DeclareWar { on: p, force: true }, e)),
                    Err(_) => None,
                };
                let ok = act.is_some();
                warpeace.push(("Объявить войну".into(), ok, act.unwrap_or(Action::Diplomacy(true))));
            }
        }
        let ult_in = st.ultimatums.get(&format!("{p}-{v}")).cloned();
        if realistic {
            if let Some(u) = &ult_in {
                warpeace.insert(0, (format!("Принять ультиматум (городов {}, {} $), срок до хода {}", u.terms.cities.len(), u.terms.money, u.deadline), true, Action::Cmd(Command::AnswerUltimatum { from: p, accept: true })));
                warpeace.insert(1, ("Отвергнуть ультиматум".into(), true, Action::Cmd(Command::AnswerUltimatum { from: p, accept: false })));
            }
            if !war && !ally {
                warpeace.push(("Предъявить ультиматум…".into(), !st.ultimatums.contains_key(&format!("{v}-{p}")), Action::UltimatumTo(p)));
            }
            let g = st.guarantees.contains(&(v, p));
            warpeace.push((if g { "Отозвать гарантию независимости".into() } else { "Гарантировать независимость".into() }, true, Action::Cmd(Command::Guarantee { target: p })));
        }
        let w_badge = peace_in.is_some() || ult_in.is_some();
        // разведка и связь
        let mut intel_items: Vec<(String, bool, Action)> = Vec::new();
        if realistic {
            let cur = me_budget(st, v, p);
            for (b, n) in [(0u8, "не вести"), (1, "агентура: 10 $/ход"), (2, "агентура: 20 $/ход"), (3, "агентура: 30 $/ход")] {
                intel_items.push((format!("{}{n}", if cur == b { "● " } else { "" }), cur != b, Action::Cmd(Command::SetIntel { target: p, budget: b })));
            }
            let steal = st.check_steal_tech(v, p);
            intel_items.push((match &steal { Ok(t) => format!("Украсть «{}» (риск провала 50%)", t.def().name), Err(e) => format!("Кража технологий: {e}") }, steal.is_ok(), Action::Cmd(Command::StealTech { from: p })));
            if ally {
                let me_pl = &st.players[v as usize];
                let gifts: Vec<Tech> = Tech::ALL.iter().copied().filter(|t| me_pl.knows(*t) && !pl.knows(*t) && *t != Tech::NuclearWeapons).collect();
                for t in gifts.into_iter().rev().take(3) {
                    intel_items.push((format!("Передать союзнику «{}»", t.def().name), true, Action::Cmd(Command::GiveTech { to: p, tech: t })));
                }
            }
        }
        if !pl.ai {
            intel_items.push(("Горячая линия: написать…".into(), true, Action::MessageTo(Some(p))));
        }
        let menus = [(1u8, "Договоры", treaties, t_badge), (2u8, "Война и мир", warpeace, w_badge), (3u8, "Разведка", intel_items, false)];
        let mut i = 0usize;
        for (id, title, items, badge) in menus {
            if items.is_empty() {
                continue;
            }
            let br = Rect::new(rr.x + 20.0 + (i + 1) as f32 * (bw + 8.0), by, bw, 34.0);
            let open = self.dropdown == Some((p, id));
            let label = format!("{title}{} {}", if badge { " ●" } else { "" }, if open { "▴" } else { "▾" });
            if self.gfx.button(br, &label, true) {
                fr.actions.push(Action::Dropdown(if open { None } else { Some((p, id)) }));
            }
            if open {
                fr.overlay = Some((br, items));
            }
            i += 1;
        }
    }

    /// Раскрытое выпадающее меню: рисуется поверх всего окна.
    pub fn draw_dropdown(&self, fr: &mut Frame) {
        let Some((anchor, items)) = fr.overlay.take() else { return };
        let w = items.iter().map(|(l, ..)| self.gfx.text_w(l, 14, true) + 32.0).fold(anchor.w, f32::max).min(uw() - 16.0);
        let h = items.len() as f32 * 38.0 + 8.0;
        let x = anchor.x.min(uw() - w - 8.0);
        let y = if anchor.y + anchor.h + h > uh() - 8.0 { anchor.y - h - 2.0 } else { anchor.y + anchor.h + 2.0 };
        let r = Rect::new(x, y, w, h);
        draw_rectangle(r.x + 4.0, r.y + 4.0, r.w, r.h, Color::new(0.0, 0.0, 0.0, 0.4));
        panel(r);
        fr.rects.push(r);
        let mut clicked = false;
        for (k, (label, enabled, act)) in items.into_iter().enumerate() {
            if self.gfx.button(Rect::new(r.x + 4.0, r.y + 4.0 + k as f32 * 38.0, r.w - 8.0, 34.0), &label, enabled) {
                fr.actions.push(act);
                clicked = true;
            }
        }
        // щелчок мимо или выбор — меню закрывается
        if clicked || (left_click() && !r.contains(umouse()) && !anchor.contains(umouse())) {
            fr.actions.push(Action::Dropdown(None));
        }
    }

    /// Окно мирных переговоров: какие города и репарации требовать.
    fn draw_peace(&self, st: &GameState, v: u8, p: u8, fr: &mut Frame) {
        let nr = narrow();
        let w = if nr { uw() - 16.0 } else { 640.0 };
        let towns: Vec<buildastrat_core::Hex> = {
            let seat = st.players[p as usize].city_hall;
            let mut t: Vec<_> = st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Town && b.hex != seat).map(|b| b.hex).collect();
            t.sort();
            t
        };
        let h = 330.0 + towns.len().min(6) as f32 * 36.0;
        draw_rectangle(-500.0, -500.0, uw() + 1000.0, uh() + 1000.0, Color::new(0.0, 0.02, 0.05, 0.75));
        let r = Rect::new((uw() - w) / 2.0, (uh() - h) / 2.0, w, h);
        fr.rects.push(r);
        panel(r);
        let pl = &st.players[p as usize];
        let ult = self.ultimatum_mode;
        self.gfx.text(&format!("{}: {}", if ult { "УЛЬТИМАТУМ" } else { "МИРНЫЕ ПЕРЕГОВОРЫ" }, pl.name.to_uppercase()), r.x + 24.0, r.y + 38.0, 20, GILT, true);
        let edge = (st.score_vs(v, p) - st.score_vs(p, v)).max(0);
        let d = &self.peace_draft;
        let mut y = r.y + 64.0;
        let intro = if ult {
            "Требование с крайним сроком в 3 хода. Примут — получите города и деньги без войны; отвергнут или промолчат — у вас законный повод для войны.".to_string()
        } else {
            format!("Военный перевес: {edge}. Город стоит 25 очков, каждые 10 денег репараций — 1 очко. Мир без условий можно предложить всегда.")
        };
        for l in self.gfx.wrap(&intro, 13, r.w - 48.0) {
            self.gfx.text(&l, r.x + 24.0, y, 13, TEXT_DIM, false);
            y += 18.0;
        }
        y += 8.0;
        self.gfx.text("Требовать города:", r.x + 24.0, y + 14.0, 14, TEXT, true);
        y += 24.0;
        if towns.is_empty() {
            self.gfx.text("у противника нет городов, кроме столицы", r.x + 24.0, y + 16.0, 13, TEXT_DIM, false);
            y += 30.0;
        }
        for (i, h) in towns.iter().take(6).enumerate() {
            let on = d.cities.contains(h);
            let br = Rect::new(r.x + 24.0, y + i as f32 * 36.0, r.w - 48.0, 30.0);
            let (c, rr) = h.to_offset();
            if self.gfx.button(br, &format!("{} Город ({c}, {rr})", if on { "☑" } else { "☐" }), true) {
                fr.actions.push(Action::PeaceCity(*h));
            }
        }
        y += towns.len().min(6) as f32 * 36.0 + 8.0;
        let money_text = if d.money >= 0 { format!("Репарации с них: {}", d.money) } else { format!("Вы платите: {}", -d.money) };
        self.gfx.text(&money_text, r.x + 24.0, y + 20.0, 14, if d.money >= 0 { GILT } else { BAD }, true);
        for (k, (dlt, l)) in [(-100i64, "−100"), (-10, "−10"), (10, "+10"), (100, "+100")].iter().enumerate() {
            let br = Rect::new(r.x + r.w - 24.0 - (4 - k) as f32 * 62.0, y, 58.0, 30.0);
            if self.gfx.button(br, l, true) {
                fr.actions.push(Action::PeaceMoney(*dlt));
            }
        }
        y += 44.0;
        let check = if ult {
            if d.value() == 0 {
                Err("Укажите требования".to_string())
            } else if d.money < 0 {
                Err("В ультиматуме можно только требовать".to_string())
            } else {
                Ok(())
            }
        } else {
            st.check_peace(v, p, d)
        };
        let (txt, col) = match &check {
            Ok(()) => (format!("Цена требований: {} из {edge}", d.value()), GOOD),
            Err(e) => (e.clone(), BAD),
        };
        for l in self.gfx.wrap(&txt, 13, r.w - 48.0) {
            self.gfx.text(&l, r.x + 24.0, y, 13, col, false);
            y += 18.0;
        }
        let by = r.y + r.h - 52.0;
        let bw = if nr { (r.w - 64.0) / 2.0 } else { 200.0 };
        if self.gfx.button(Rect::new(r.x + 24.0, by, bw, 36.0), "Назад", true) {
            fr.actions.push(Action::Peace(None));
        }
        if self.gfx.button(Rect::new(r.x + r.w - 24.0 - bw, by, bw, 36.0), if ult { "Предъявить" } else { "Предложить мир" }, check.is_ok()) {
            fr.actions.push(Action::Cmd(if ult { Command::Ultimatum { to: p, terms: d.clone() } } else { Command::ProposePeace { to: p, terms: d.clone() } }));
            fr.actions.push(Action::Peace(None));
        }
    }

    /// «Горячая линия»: личное сообщение игроку.
    fn draw_hotline(&self, st: &GameState, p: u8, fr: &mut Frame) {
        let w = if narrow() { uw() - 16.0 } else { 560.0 };
        let r = Rect::new((uw() - w) / 2.0, (uh() - 200.0) / 2.0, w, 200.0);
        draw_rectangle(-500.0, -500.0, uw() + 1000.0, uh() + 1000.0, Color::new(0.0, 0.02, 0.05, 0.75));
        fr.rects.push(r);
        panel(r);
        self.gfx.text(&format!("ГОРЯЧАЯ ЛИНИЯ: {}", st.players[p as usize].name), r.x + 24.0, r.y + 36.0, 18, GILT, true);
        self.gfx.text("Сообщение увидит только получатель", r.x + 24.0, r.y + 58.0, 12, TEXT_DIM, false);
        // поле ввода — в состоянии приложения (только чтение здесь; набор — в game.rs)
        let fr_rect = Rect::new(r.x + 24.0, r.y + 74.0, r.w - 48.0, 40.0);
        draw_rectangle(fr_rect.x, fr_rect.y, fr_rect.w, fr_rect.h, Color::new(0.02, 0.05, 0.09, 1.0));
        draw_rectangle_lines(fr_rect.x, fr_rect.y, fr_rect.w, fr_rect.h, 1.5, GILT);
        let shown: String = self.msg_text.chars().rev().take(60).collect::<Vec<_>>().into_iter().rev().collect();
        self.gfx.text(&format!("{shown}▏"), fr_rect.x + 10.0, fr_rect.y + 26.0, 15, TEXT, false);
        let bw = (r.w - 64.0) / 2.0;
        if self.gfx.button(Rect::new(r.x + 24.0, r.y + r.h - 52.0, bw, 34.0), "Отмена", true) {
            fr.actions.push(Action::MessageTo(None));
        }
        if self.gfx.button(Rect::new(r.x + r.w - 24.0 - bw, r.y + r.h - 52.0, bw, 34.0), "Отправить", !self.msg_text.trim().is_empty()) {
            fr.actions.push(Action::Cmd(Command::Message { to: p, text: self.msg_text.clone() }));
            fr.actions.push(Action::MessageTo(None));
        }
    }

    /// Подтверждение: объявление войны, нападение без объявления, нарушение договора.
    pub fn draw_war_confirm(&self, st: &GameState, cmd: &Command, fr: &mut Frame) {
        let Some(v) = self.backend.viewer() else { return };
        let reason = self.confirm_reason.clone().unwrap_or_default();
        let target = match *cmd {
            Command::DeclareWar { on, .. } => Some(on),
            Command::Attack { hex, slot, .. } => st.target_owner(hex, slot as usize),
            Command::AttackUnit { target, .. } => st.units.get(&target).map(|u| u.owner),
            _ => None,
        };
        let breach = reason == buildastrat_core::war::NEED_BREAK;
        let declare = matches!(cmd, Command::DeclareWar { .. });
        let name = target.and_then(|t| st.players.get(t as usize)).map_or("?".to_string(), |p| p.name.clone());
        let r = self.modal(600.0, 380.0);
        let title = if breach { "НАРУШЕНИЕ ДОГОВОРА" } else if declare { "ОБЪЯВЛЕНИЕ ВОЙНЫ" } else { "НАПАДЕНИЕ БЕЗ ОБЪЯВЛЕНИЯ ВОЙНЫ" };
        self.gfx.text_c(title, r.x + r.w / 2.0, r.y + 38.0, 20, BAD, true);
        let mut lines: Vec<(String, Color)> = vec![(if declare { format!("Вы объявляете войну державе {name}.") } else { format!("Вы нападаете на {name}, с которой у вас мир.") }, TEXT)];
        let cb = target.is_some_and(|t| st.casus_belli(v, t));
        if breach {
            lines.push(("Это вероломство: доверие к вам рухнет, договоры с вами".into(), BAD));
            lines.push(("долго не будут подписывать, жертва сплотится (воля +20),".into(), BAD));
            lines.push(("а её союзники вступят в войну. Зато удар будет внезапным.".into(), BAD));
            lines.push(("Честный путь: денонсировать пакт и подождать 3 хода.".into(), TEXT_DIM));
        } else if !declare {
            lines.push(("Внезапное нападение: доверие к вам упадёт, другие".into(), BAD));
            lines.push(("державы осудят его, воля жертвы вырастет.".into(), BAD));
            lines.push(("Честнее сначала объявить войну в окне дипломатии.".into(), TEXT_DIM));
        } else if cb {
            lines.push(("Повод для войны есть: они нападали на вас или союзников.".into(), GOOD));
        } else {
            lines.push(("Повода для войны нет: воля вашего народа −5, доверие −5.".into(), BAD));
        }
        lines.push(("Союзники противника вступят в войну на его стороне.".into(), TEXT_DIM));
        let mut y = r.y + 76.0;
        for (l, c) in lines {
            self.gfx.text_c(&l, r.x + r.w / 2.0, y, 14, c, false);
            y += 24.0;
        }
        if self.gfx.button(Rect::new(r.x + 40.0, r.y + r.h - 54.0, 220.0, 36.0), "Отмена", true) {
            fr.actions.push(Action::FriendlyFire(false));
        }
        if self.gfx.button(Rect::new(r.x + r.w - 260.0, r.y + r.h - 54.0, 220.0, 36.0), if declare { "Объявить войну" } else { "Напасть" }, true) {
            fr.actions.push(Action::FriendlyFire(true));
        }
    }

    /// Подтверждение ядерного удара.
    pub fn draw_nuke_confirm(&self, st: &GameState, target: buildastrat_core::Hex, fr: &mut Frame) {
        let Some(v) = self.backend.viewer() else { return };
        let blast = st.nuke_blast(v, target);
        draw_rectangle(0.0, 0.0, uw(), uh(), Color::new(0.1, 0.0, 0.0, 0.55));
        let r = Rect::new((uw() - 600.0) / 2.0, (uh() - 360.0) / 2.0, 600.0, 360.0);
        fr.rects.push(r);
        panel(r);
        trefoil(vec2(r.x + r.w / 2.0, r.y + 52.0), 26.0, Color::new(0.95, 0.85, 0.1, 1.0), BLACK);
        self.gfx.text_c("ЯДЕРНЫЙ УДАР", r.x + r.w / 2.0, r.y + 102.0, 22, BAD, true);
        let mut y = r.y + 140.0;
        let abm = st.abm_cover(v, target).map(|(o, n)| format!("Цель прикрыта ПРО ({n} сист.): шанс перехвата {:.0}%", st.intercept_chance(o, n) * 100.0));
        let retaliation = st.players.iter().any(|o| o.id != v && !o.defeated && (o.nukes > 0 || !o.assembling.is_empty()) && !st.is_ally(o.id, v));
        for (l, c) in [
            (format!("Под ударом: {} клеток, юнитов {}, построек {}", blast.hexes.len(), blast.units, blast.buildings), TEXT),
            ("Всё в радиусе 1 будет уничтожено, земля заражена на 8 ходов".to_string(), TEXT_DIM),
            (if blast.hits_friends { "ВНИМАНИЕ: пострадают ваши или союзные объекты!".to_string() } else { String::new() }, BAD),
            (abm.unwrap_or_default(), GILT),
            (if retaliation { "У других держав есть ракеты — возможен ответный удар по вашей столице".to_string() } else { String::new() }, BAD),
            (if st.victory.nuclear_winter { "Мир осудит удар. Слишком много ударов — ядерная зима для всех".to_string() } else { String::new() }, TEXT_DIM),
        ] {
            if l.is_empty() {
                continue;
            }
            self.gfx.text_c(&l, r.x + r.w / 2.0, y, 14, c, c == BAD);
            y += 22.0;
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
        // ленд-лиз: отдать без встречного платежа (идёт несколько ходов)
        let aid = d.get == Default::default() && d.get_money == 0 && (d.give_money > 0 || d.give != Default::default());
        if st.victory.realistic {
            let lr = if nr { Rect::new(r.x + 24.0, by - 44.0, r.w - 48.0, 36.0) } else { Rect::new(r.x + r.w / 2.0 - 110.0, by, 220.0, 36.0) };
            if self.gfx.button(lr, "Отправить ленд-лизом", aid && st.check_lend_lease(v, p, &d.give, d.give_money).is_ok()) {
                fr.actions.push(Action::Cmd(Command::LendLease { to: p, give: d.give, money: d.give_money }));
                fr.actions.push(Action::Trade(None));
            }
            if lr.contains(umouse()) {
                if let Ok(t) = st.check_lend_lease(v, p, &d.give, d.give_money) {
                    fr.tooltip = vec![("Ленд-лиз".into(), GILT), ("Помощь без вступления в войну: отданное придёт".into(), TEXT), (format!("к получателю на ходу {t}. Отношения улучшатся."), TEXT)];
                } else {
                    fr.tooltip = vec![("Ленд-лиз".into(), GILT), ("Заполните только «Вы отдаёте» — это и уйдёт в помощь".into(), TEXT_DIM)];
                }
            }
        }
    }
}

/// Бюджет разведки игрока против державы.
fn me_budget(st: &GameState, v: u8, p: u8) -> u8 {
    st.players[v as usize].intel_budget.get(&p).copied().unwrap_or(0)
}
