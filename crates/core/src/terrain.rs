//! Земля: прямая видимость (горы и холмы закрывают обзор), геологоразведка
//! скрытых залежей, осушение болот, вырубка лесов под застройку, следы войны,
//! названия городов.

use crate::command::GameEvent;
use crate::defs::{Infra, Terrain, UnitKind};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;
use crate::tech::Tech;

type R<T = ()> = Result<T, String>;

const NAME_HEADS: [&str; 24] = [
    "Ново", "Бело", "Красно", "Озёр", "Камен", "Яро", "Сосно", "Лужа", "Волжа", "Степно", "Зеле", "Ольхо", "Берёзо", "Дубро", "Сине", "Тихо", "Студе", "Ясно", "Медве", "Горо", "Лесо", "Речно", "Светло", "Добро",
];
const NAME_TAILS: [&str; 12] = ["град", "горск", "поль", "мир", "дол", "бор", "стан", "вец", "ск", "ово", "ница", "град-на-Реке"];

/// Название города по номеру и зерну мира (одинаково у всех клиентов).
pub fn city_name(seed: u64, id: u32) -> String {
    let mut r = crate::rng::Rng::new(seed ^ (id as u64).wrapping_mul(0x9E37_79B9));
    let h = NAME_HEADS[(r.next_u64() % NAME_HEADS.len() as u64) as usize];
    let t = NAME_TAILS[(r.next_u64() % NAME_TAILS.len() as u64) as usize];
    format!("{h}{t}")
}

impl GameState {
    /// Разведаны ли недра клетки игроком.
    pub fn surveyed_by(&self, p: PlayerId, hex: Hex) -> bool {
        let Some(i) = self.map.index(hex) else { return false };
        self.surveyed.get(p as usize).and_then(|e| e.get(i / 64)).is_some_and(|w| w >> (i % 64) & 1 == 1)
    }

    /// Отметить недра вокруг клетки разведанными.
    pub(crate) fn survey_area(&mut self, p: PlayerId, hex: Hex, r: i32) {
        let words = self.map.tiles.len().div_ceil(64);
        if self.surveyed.len() < self.players.len() {
            self.surveyed.resize(self.players.len(), vec![0; words]);
        }
        for h in hex.range(r) {
            if let Some(i) = self.map.index(h) {
                let e = &mut self.surveyed[p as usize];
                e.resize(words, 0);
                e[i / 64] |= 1 << (i % 64);
            }
        }
    }

    pub(crate) fn survey(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p || u.kind.def().naval || u.kind.def().air {
            return Err("Разведку недр ведут сухопутные отряды".into());
        }
        if !self.players[p as usize].knows(Tech::Geology) {
            return Err("Нужна «Геологоразведка»".into());
        }
        if u.attacked || u.moves <= 0 {
            return Err("Юнит уже действовал".into());
        }
        let h = u.hex;
        self.survey_area(p, h, 2);
        let u = self.units.get_mut(&unit).unwrap();
        u.attacked = true;
        u.moves = 0;
        Ok(vec![GameEvent::Surveyed { player: p, hex: h }])
    }

    /// Прямая видимость: на пути нет клетки выше и смотрящего, и цели.
    pub fn line_of_sight(&self, from: Hex, to: Hex) -> bool {
        let n = from.distance(to);
        if n <= 1 {
            return true;
        }
        let elev = |h: Hex| self.map.get(self.map.canon(h)).map_or(1, |t| t.terrain.elevation());
        let top = elev(from).max(elev(to));
        let (ax, ay) = from.to_pixel(1.0);
        let (bx, by) = to.to_pixel(1.0);
        (1..n).all(|i| {
            let t = i as f32 / n as f32;
            let h = Hex::from_pixel(ax + (bx - ax) * t + 1e-3, ay + (by - ay) * t + 1e-3, 1.0);
            elev(h) <= top
        })
    }

    /// Дальность стрельбы: артиллерия с холмов и гор бьёт на клетку дальше.
    pub fn effective_range(&self, u: &Unit) -> i32 {
        let r = u.kind.def().range;
        let high = self.map.get(u.hex).is_some_and(|t| t.terrain.elevation() >= 2);
        r + i32::from(r >= 2 && high && !u.kind.def().naval)
    }

    pub(crate) fn drain(&mut self, p: PlayerId, hex: Hex) -> R<Vec<GameEvent>> {
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        if t.terrain != Terrain::Swamp {
            return Err("Осушают только болота".into());
        }
        if !self.in_reach(p, hex) {
            return Err("Слишком далеко от ваших городов".into());
        }
        if !self.players[p as usize].knows(Tech::WaterSupply) {
            return Err("Нужно «Водоснабжение»".into());
        }
        if self.players[p as usize].money < 80 {
            return Err("Нужно 80 денег".into());
        }
        self.players[p as usize].money -= 80;
        self.map.get_mut(hex).unwrap().terrain = Terrain::Plains;
        Ok(vec![])
    }

    /// Медленные перемены земли: лес под застройкой вырубается, следы войны зарастают.
    pub(crate) fn land_round(&mut self) {
        for i in 0..self.map.tiles.len() {
            let t = &mut self.map.tiles[i];
            t.scar = t.scar.saturating_sub(1);
            if t.terrain == Terrain::Forest && t.slots.iter().filter(|s| matches!(s, Slot::Building(_))).count() >= 3 {
                t.terrain = Terrain::Plains;
            }
        }
    }

    /// Изнурение в суровом климате без снабжения.
    pub(crate) fn climate_attrition(&mut self, p: PlayerId) {
        let ids: Vec<u32> = self.units.values().filter(|u| u.owner == p && u.aboard.is_none() && !u.kind.def().naval && !u.kind.def().air).map(|u| u.id).collect();
        for id in ids {
            let harsh = self.map.get(self.units[&id].hex).is_some_and(|t| t.terrain.harsh());
            if harsh && !self.is_supplied(id) {
                let u = self.units.get_mut(&id).unwrap();
                u.hp = (u.hp - 1).max(1);
            }
        }
    }

    /// Мелкие суда ходят и по рекам.
    pub fn river_boat(&self, kind: UnitKind, hex: Hex) -> bool {
        let d = kind.def();
        d.naval && !d.deep && self.map.get(hex).is_some_and(|t| t.river && !t.terrain.is_water() && !t.has(Infra::Rail))
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn climate_los_and_geology() {
        let st = GameState::new(&GameConfig { players: vec![PlayerSetup::ai("a"), PlayerSetup::ai("b")], ..GameConfig::new(MapSize::Large, 3, vec![]) });
        let count = |t: Terrain| st.map.tiles.iter().filter(|x| x.terrain == t).count();
        assert!(count(Terrain::Ice) > 0 && count(Terrain::Tundra) > 0, "у полюсов льды и тундра");
        assert!(st.map.tiles.iter().any(|t| t.hidden), "часть недр скрыта");
        assert!(st.buildings.values().all(|b| !b.kind.is_city() || !b.name.is_empty()), "у городов есть названия");
        // гора между двумя равнинами закрывает обзор
        let mut st = GameState::new(&GameConfig::default());
        let a = Hex::from_offset(10, 10);
        let m = a.neighbor(0);
        let b = m.neighbor(0);
        for (h, t) in [(a, Terrain::Plains), (m, Terrain::Mountains), (b, Terrain::Plains)] {
            st.map.get_mut(h).unwrap().terrain = t;
        }
        assert!(!st.line_of_sight(a, b));
        st.map.get_mut(m).unwrap().terrain = Terrain::Plains;
        assert!(st.line_of_sight(a, b));
        // скрытая залежь видна только разведавшему
        let far = Hex::from_offset(20, 15);
        let t = st.map.get_mut(far).unwrap();
        t.deposit = Some(crate::defs::Deposit::Coal);
        t.hidden = true;
        let i = st.map.index(far).unwrap();
        st.explored[0][i / 64] |= 1 << (i % 64);
        assert!(st.view_for(0).map.get(far).unwrap().deposit.is_none());
        st.survey_area(0, far, 0);
        assert!(st.view_for(0).map.get(far).unwrap().deposit.is_some());
    }
}
