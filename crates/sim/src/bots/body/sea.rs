//! Where a boat can go: the level's water deep and wide enough for it, and the way over it to the shore nearest a goal. Without
//! it a boat steers straight at the flag, and stops at the first land in between (Invasion_of_the_Philippines: the destroyer sat for the
//! round off the first island taken, with the leaders of two squads aboard, while their flags were on the islands behind it).
//!
//! Only the terrain under the water counts: wrecks, piers and other ships are left to the helm, which backs off when it stops.
//! Whole numbers and ties by index: the same way for the same question.
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::{Arc, Mutex};

/// The side of a cell, m.
pub const CELL_M: f32 = 8.0;
/// The water a boat asks for under it, m, and how far from anything shallower it keeps, in cells: a small one, and a ship
/// ([`super::sailor::BIG_SHIP_RADIUS`]; the depth is what it takes for the shore, [`super::sailor::Sailor::arrive`]).
pub const SMALL: (f32, i32) = (1.5, 1);
pub const SHIP: (f32, i32) = (8.0, 3);
/// How far it looks for open water from where it is, cells: moored at a quay, or beached.
const NEAR_CELLS: i32 = 12;
/// How far ahead along its way it looks for a point it can steer straight at, cells.
const AHEAD_CELLS: usize = 30;
/// Landing sooner and walking the rest: what a metre on foot costs in metres of sailing (a landing craft does about 8 m/s, a soldier
/// about 4), and the most it walks, m. Without it a boat went right round Wake to the water nearest the flag, and landed half a minute
/// later than one that ran up the first beach.
const WALK_COST: f32 = 2.0;
const WALK_MOST_M: f32 = 400.0;
/// Ways kept: one a flag and stretch of water, and a map has fewer.
const KEPT: usize = 64;
const UNREACHED: u32 = u32::MAX;

/// What to steer at now, and how much is left to the end of the way over the water, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    pub next: [f32; 2],
    pub left_m: f32,
}

pub struct Sea {
    /// cells a side
    n: i32,
    /// the stretch of open water of each cell (0: closed)
    zone: Vec<u32>,
    /// the ways asked for, by the stretch of water and the goal's cell: the distance of each cell to the way's end, in tenths of a cell
    ways: Mutex<Vec<((u32, i32, i32), Arc<Way>)>>,
    /// its people get off on the shore and walk on (a small boat; a ship only comes as near as it can)
    lands: bool,
}

/// The way of every cell of a stretch of water to where it ends.
struct Way {
    /// what is left, tenths of a cell: over the water, and what is walked from there at [`WALK_COST`]
    left: Vec<u32>,
    /// the part over the water
    sail: Vec<u32>,
}

const AROUND: [(i32, i32, u32); 8] = [(1, 0, 10), (-1, 0, 10), (0, 1, 10), (0, -1, 10), (1, 1, 14), (1, -1, 14), (-1, 1, 14), (-1, -1, 14)];

impl Sea {
    /// The water of a square level `size` m a side, `depth(x, z)` deep, for a boat that asks for `needs` ([`SMALL`], [`SHIP`]).
    pub fn new(size: f32, needs: (f32, i32), depth: impl Fn(f32, f32) -> f32) -> Sea {
        let n = (size / CELL_M) as i32;
        let (q, far) = (0.25 * CELL_M, 0.75 * CELL_M);
        let wet: Vec<bool> = (0..n * n)
            .map(|i| {
                let (x, z) = ((i % n) as f32 * CELL_M, (i / n) as f32 * CELL_M);
                [(q, q), (far, q), (q, far), (far, far)].iter().all(|o| depth(x + o.0, z + o.1) >= needs.0)
            })
            .collect();
        let c = needs.1;
        // (past the edge there is no land to run into)
        let open = |i: i32| {
            let (x, z) = (i % n, i / n);
            (-c..=c).all(|b| (-c..=c).all(|a| { let (x, z) = (x + a, z + b); x < 0 || z < 0 || x >= n || z >= n || wet[(z * n + x) as usize] }))
        };
        let open: Vec<bool> = (0..n * n).map(|i| wet[i as usize] && open(i)).collect();
        let mut zone = vec![0u32; open.len()];
        let mut last = 0;
        for i in 0..open.len() {
            if !open[i] || zone[i] != 0 {
                continue;
            }
            last += 1;
            zone[i] = last;
            let mut todo = vec![i as i32];
            while let Some(k) = todo.pop() {
                for (a, b, _) in AROUND {
                    let (x, z) = (k % n + a, k / n + b);
                    if x >= 0 && z >= 0 && x < n && z < n {
                        let j = (z * n + x) as usize;
                        if open[j] && zone[j] == 0 {
                            zone[j] = last;
                            todo.push(j as i32);
                        }
                    }
                }
            }
        }
        Sea { n, zone, ways: Mutex::default(), lands: needs.1 <= SMALL.1 }
    }

    fn cell(&self, p: [f32; 2]) -> (i32, i32) {
        let c = |v: f32| ((v / CELL_M).floor() as i32).clamp(0, self.n - 1);
        (c(p[0]), c(p[1]))
    }

    fn middle(&self, i: usize) -> [f32; 2] {
        [(i as i32 % self.n) as f32 * CELL_M + 0.5 * CELL_M, (i as i32 / self.n) as f32 * CELL_M + 0.5 * CELL_M]
    }

    fn zone_at(&self, x: i32, z: i32) -> u32 {
        if x < 0 || z < 0 || x >= self.n || z >= self.n { 0 } else { self.zone[(z * self.n + x) as usize] }
    }

    /// The open cell nearest `p`, within [`NEAR_CELLS`].
    fn open_near(&self, p: [f32; 2]) -> Option<usize> {
        let (x, z) = self.cell(p);
        let r = NEAR_CELLS;
        (-r..=r).flat_map(|b| (-r..=r).map(move |a| (a, b))).filter(|&(a, b)| self.zone_at(x + a, z + b) != 0).min_by_key(|&(a, b)| (a * a + b * b, b, a)).map(|(a, b)| ((z + b) * self.n + x + a) as usize)
    }

    /// Every cell of the straight line between two points is open.
    fn clear(&self, a: [f32; 2], b: [f32; 2]) -> bool {
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        let k = (d / (0.5 * CELL_M)).ceil().max(1.0) as i32;
        (0..=k).all(|i| {
            let f = i as f32 / k as f32;
            let (x, z) = self.cell([a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])]);
            self.zone_at(x, z) != 0
        })
    }

    /// What is walked from a cell of open water by the shore to a goal on land, with no open water in between, m.
    fn walk(&self, i: usize, (tx, tz): (i32, i32)) -> Option<f32> {
        let (x, z) = (i as i32 % self.n, i as i32 / self.n);
        let (a, b) = (tx - x, tz - z);
        let m = (a as f32).hypot(b as f32) * CELL_M;
        if m > WALK_MOST_M || AROUND.iter().all(|o| self.zone_at(x + o.0, z + o.1) != 0) {
            return None;
        }
        // (the first two cells may still be its own water)
        let k = 2 * a.abs().max(b.abs());
        (4..=k).all(|j| self.zone_at(x + (a * j + a.signum() * k / 2) / k, z + (b * j + b.signum() * k / 2) / k) == 0).then_some(m)
    }

    /// The way of every cell of a stretch of water to its cell nearest the goal's, or to a shore nearer by from which one walks.
    fn way_to(&self, zone: u32, (tx, tz): (i32, i32)) -> Arc<Way> {
        let mut ways = self.ways.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = ways.iter().find(|w| w.0 == (zone, tx, tz)) {
            return w.1.clone();
        }
        let near = |i: usize| (i as i32 % self.n - tx).pow(2) + (i as i32 / self.n - tz).pow(2);
        let (mut far, mut sail) = (vec![UNREACHED; self.zone.len()], vec![0; self.zone.len()]);
        let mut todo = BinaryHeap::new();
        if let Some(end) = (0..far.len()).filter(|&i| self.zone[i] == zone).min_by_key(|&i| (near(i), i)) {
            let cost = |m: f32| (10.0 * WALK_COST * m / CELL_M) as u32;
            // (on land it is walked from there too: else that way would look shorter than it is)
            let on_land = self.lands && self.zone_at(tx, tz) == 0;
            far[end] = if on_land { cost((near(end) as f32).sqrt() * CELL_M) } else { 0 };
            todo.push(Reverse((far[end], end)));
            for i in (0..far.len()).filter(|&i| on_land && self.zone[i] == zone && i != end) {
                if let Some(m) = self.walk(i, (tx, tz)) {
                    far[i] = cost(m);
                    todo.push(Reverse((far[i], i)));
                }
            }
        }
        while let Some(Reverse((d, i))) = todo.pop() {
            if d > far[i] {
                continue;
            }
            let (x, z) = (i as i32 % self.n, i as i32 / self.n);
            for (a, b, cost) in AROUND {
                if self.zone_at(x + a, z + b) == 0 {
                    continue;
                }
                let j = ((z + b) * self.n + x + a) as usize;
                if d + cost < far[j] {
                    far[j] = d + cost;
                    sail[j] = sail[i] + cost;
                    todo.push(Reverse((d + cost, j)));
                }
            }
        }
        if ways.len() >= KEPT {
            ways.remove(0);
        }
        let way = Arc::new(Way { left: far, sail });
        ways.push(((zone, tx, tz), way.clone()));
        way
    }

    /// The course of a boat at `from` to the water nearest `to` that it can reach. `None` with no open water near it.
    pub fn course(&self, from: [f32; 2], to: [f32; 2]) -> Option<Course> {
        let start = self.open_near(from)?;
        let n = self.n;
        let way = self.way_to(self.zone[start], self.cell(to));
        let left_m = way.sail[start] as f32 * 0.1 * CELL_M;
        // (not in open water: out to it first)
        let (x, z) = self.cell(from);
        if self.zone_at(x, z) == 0 {
            return Some(Course { next: self.middle(start), left_m });
        }
        let (mut at, mut next) = (start, self.middle(start));
        for _ in 0..AHEAD_CELLS {
            let (x, z) = (at as i32 % n, at as i32 / n);
            let Some(j) = AROUND.iter().filter(|o| self.zone_at(x + o.0, z + o.1) != 0).map(|o| ((z + o.1) * n + x + o.0) as usize).min_by_key(|&j| (way.left[j], j)).filter(|&j| way.left[j] < way.left[at]) else { break };
            at = j;
            if self.clear(from, self.middle(j)) {
                next = self.middle(j);
            }
        }
        Some(Course { next, left_m })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 400 m of water, with an island across the middle that leaves a strait 80 m wide on its north side.
    fn strait() -> Sea {
        Sea::new(400.0, SMALL, |x, z| if (180.0..220.0).contains(&x) && z < 320.0 { -5.0 } else { 10.0 })
    }

    #[test]
    fn a_boat_goes_round_the_island() {
        let s = strait();
        let (mut at, to) = ([100.0, 60.0], [300.0, 60.0]);
        let first = s.course(at, to).unwrap();
        assert!(first.left_m > 500.0, "round by the strait, not the 200 m across: {}", first.left_m);
        let mut most = 0.0f32;
        for _ in 0..400 {
            let c = s.course(at, to).unwrap();
            if c.left_m < CELL_M {
                break;
            }
            let d = [c.next[0] - at[0], c.next[1] - at[1]];
            let l = d[0].hypot(d[1]).max(1e-3);
            at = [at[0] + d[0] / l * 4.0, at[1] + d[1] / l * 4.0];
            assert!(!((180.0..220.0).contains(&at[0]) && at[1] < 320.0), "ashore at {at:?}");
            most = most.max(at[1]);
        }
        assert!((at[0] - to[0]).hypot(at[1] - to[1]) < 2.0 * CELL_M, "arrives: {at:?}");
        assert!(most > 320.0);
    }

    /// A goal inland: to the water nearest it; from a beach: out to the open water first; with none near, no course.
    #[test]
    fn from_the_beach_and_to_the_shore() {
        let s = strait();
        let c = s.course([140.0, 60.0], [185.0, 100.0]).unwrap();
        assert!(c.left_m < 60.0, "the water on this side of the island is the nearest: {}", c.left_m);
        let c = s.course([184.0, 60.0], [100.0, 60.0]).unwrap();
        assert!(c.next[0] < 176.0, "off the beach: {:?}", c.next);
        let dry = Sea::new(400.0, SMALL, |_, _| -1.0);
        assert_eq!(dry.course([100.0, 100.0], [200.0, 200.0]), None);
        assert!(Sea::new(400.0, SHIP, |_, _| 5.0).course([100.0, 100.0], [200.0, 200.0]).is_none(), "too shallow for a ship");
    }

    /// A flag inland, nearer the far shore: it lands on this one and walks, rather than go round. A ship goes round to be nearest.
    #[test]
    fn it_lands_where_it_gets_there_soonest() {
        // an island 160 m wide and 600 m long, the flag 100 m in from this shore
        let depth = |x: f32, z: f32| if (300.0..460.0).contains(&x) && (100.0..700.0).contains(&z) { -5.0 } else { 20.0 };
        let (from, to) = ([100.0, 400.0], [400.0, 400.0]);
        let c = Sea::new(800.0, SMALL, depth).course(from, to).unwrap();
        assert!(c.left_m < 220.0 && c.next[0] < 300.0, "{c:?}");
        let c = Sea::new(800.0, (8.0, 3), depth).course(from, to).unwrap();
        assert!(c.left_m > 500.0, "{c:?}");
    }
}
