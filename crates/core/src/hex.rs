//! Гексагональные координаты (axial, «острый верх»).
//!
//! Большая клетка (гекс) делится на 6 треугольных маленьких клеток — слотов.
//! Слот `i` смотрит на соседа в направлении `DIRS[i]`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Hex {
    pub q: i32,
    pub r: i32,
}

/// Направления по часовой стрелке на экране (ось Y вниз), начиная с востока.
pub const DIRS: [Hex; 6] = [
    Hex { q: 1, r: 0 },  // В
    Hex { q: 0, r: 1 },  // ЮВ
    Hex { q: -1, r: 1 }, // ЮЗ
    Hex { q: -1, r: 0 }, // З
    Hex { q: 0, r: -1 }, // СЗ
    Hex { q: 1, r: -1 }, // СВ
];

const SQRT3: f32 = 1.732_050_8;

impl Hex {
    pub const fn new(q: i32, r: i32) -> Self {
        Hex { q, r }
    }

    pub fn neighbor(self, dir: usize) -> Hex {
        let d = DIRS[dir % 6];
        Hex::new(self.q + d.q, self.r + d.r)
    }

    pub fn neighbors(self) -> [Hex; 6] {
        std::array::from_fn(|i| self.neighbor(i))
    }

    pub fn distance(self, o: Hex) -> i32 {
        let dq = self.q - o.q;
        let dr = self.r - o.r;
        (dq.abs() + dr.abs() + (dq + dr).abs()) / 2
    }

    /// Все гексы в радиусе `radius` (включая центр).
    pub fn range(self, radius: i32) -> impl Iterator<Item = Hex> {
        (-radius..=radius).flat_map(move |dq| {
            let lo = (-radius).max(-dq - radius);
            let hi = radius.min(-dq + radius);
            (lo..=hi).map(move |dr| Hex::new(self.q + dq, self.r + dr))
        })
    }

    /// Смещённые координаты «odd-r» -> axial.
    pub fn from_offset(col: i32, row: i32) -> Hex {
        Hex::new(col - (row - (row & 1)) / 2, row)
    }

    pub fn to_offset(self) -> (i32, i32) {
        (self.q + (self.r - (self.r & 1)) / 2, self.r)
    }

    pub fn to_pixel(self, size: f32) -> (f32, f32) {
        (
            size * SQRT3 * (self.q as f32 + self.r as f32 / 2.0),
            size * 1.5 * self.r as f32,
        )
    }

    pub fn from_pixel(x: f32, y: f32, size: f32) -> Hex {
        let q = (SQRT3 / 3.0 * x - y / 3.0) / size;
        let r = (2.0 / 3.0 * y) / size;
        let s = -q - r;
        let (mut rq, mut rr, rs) = (q.round(), r.round(), s.round());
        let (dq, dr, ds) = ((rq - q).abs(), (rr - r).abs(), (rs - s).abs());
        if dq > dr && dq > ds {
            rq = -rr - rs;
        } else if dr > ds {
            rr = -rq - rs;
        }
        Hex::new(rq as i32, rr as i32)
    }

    /// Смещение угла `i` (0..6) от центра. Слот `i` — треугольник (центр, угол i, угол i+1).
    pub fn corner_offset(i: usize, size: f32) -> (f32, f32) {
        let a = (60.0 * i as f32 - 30.0).to_radians();
        (size * a.cos(), size * a.sin())
    }

    /// Номер слота по смещению от центра гекса.
    pub fn slot_at(dx: f32, dy: f32) -> usize {
        let mut a = dy.atan2(dx).to_degrees();
        if a < 0.0 {
            a += 360.0;
        }
        (((a + 30.0) / 60.0).floor() as usize) % 6
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_roundtrip() {
        for row in 0..10 {
            for col in 0..10 {
                assert_eq!(Hex::from_offset(col, row).to_offset(), (col, row));
            }
        }
    }

    #[test]
    fn pixel_roundtrip_and_slots_face_neighbors() {
        let h = Hex::new(3, -2);
        let (x, y) = h.to_pixel(40.0);
        assert_eq!(Hex::from_pixel(x, y, 40.0), h);
        for i in 0..6 {
            let n = h.neighbor(i);
            let (nx, ny) = n.to_pixel(40.0);
            assert_eq!(Hex::slot_at(nx - x, ny - y), i);
            assert_eq!(h.distance(n), 1);
        }
        assert_eq!(h.range(2).count(), 19);
    }
}
