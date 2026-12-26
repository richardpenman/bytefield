//! The triangles into the heightfield, span for span as rerecast's `Heightfield::rasterize_triangles` puts them (its
//! arithmetic, step by step: the mesh, and the cached ones, stay the same; `the_spans_are_rerecasts`), in about a third of
//! the time: that call was two thirds of a tile's build. What it saves: the corners as plain numbers instead of vectors
//! (without SIMD, as in a browser, those cost the most), only x and y once a row is cut, a row's last cell taken whole, and a
//! span grown where it is instead of taken out and put back.
use glam::Vec3A;
use rerecast::{AreaType, Heightfield, Span, SpanKey, TriMesh};

/// A convex polygon being cut: a triangle cut by the four sides of a cell has seven corners at most.
#[derive(Clone, Copy)]
struct Cut<const N: usize> {
    v: [[f32; N]; 8],
    n: usize,
}

impl<const N: usize> Cut<N> {
    const EMPTY: Self = Cut { v: [[0.0; N]; 8], n: 0 };

    #[inline(always)]
    fn push(&mut self, p: [f32; N]) {
        debug_assert!(self.n < 8);
        self.v[self.n & 7] = p;
        self.n += 1;
    }

    /// Cuts it at `at` along `axis`: the part below into `low`, the part above into `high` (a corner on the cut in both).
    #[inline(always)]
    fn split(&self, axis: usize, at: f32, low: &mut Self, high: &mut Self) {
        (low.n, high.n) = (0, 0);
        if self.n == 0 {
            return;
        }
        let mut b = self.v[(self.n - 1) & 7];
        let mut db = at - b[axis];
        for a in &self.v[..self.n.min(8)] {
            let da = at - a[axis];
            if (da >= 0.0) != (db >= 0.0) {
                let s = db / (db - da);
                let mut p = [0.0; N];
                for k in 0..N {
                    p[k] = b[k] + (a[k] - b[k]) * s;
                }
                low.push(p);
                high.push(p);
                if da > 0.0 {
                    low.push(*a);
                } else if da < 0.0 {
                    high.push(*a);
                }
            } else {
                if da >= 0.0 {
                    low.push(*a);
                }
                if da <= 0.0 {
                    high.push(*a);
                }
            }
            (b, db) = (*a, da);
        }
    }
}

/// Adds the mesh's triangles; spans whose tops are within `climb` keep the walkable one's area as they join.
pub(super) fn triangles(hf: &mut Heightfield, mesh: &TriMesh, climb: u16) {
    for (t, &area) in mesh.indices.iter().zip(&mesh.area_types) {
        triangle(hf, [t.x, t.y, t.z].map(|k| mesh.vertices[k as usize]), area, climb);
    }
}

fn triangle(hf: &mut Heightfield, t: [Vec3A; 3], area: AreaType, climb: u16) {
    let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
    let (min, max) = (hf.aabb.min, hf.aabb.max);
    if lo.x > max.x || hi.x < min.x || lo.y > max.y || hi.y < min.y || lo.z > max.z || hi.z < min.z {
        return;
    }
    let (cs, inv_cs, inv_ch) = (hf.cell_size, 1.0 / hf.cell_size, 1.0 / hf.cell_height);
    let (w, h) = (hf.width as i32, hf.height as i32);
    let by = max.y - min.y;
    // (from −1: what lies before the first row and column is cut off, not put in them)
    let z0 = (((lo.z - min.z) * inv_cs) as i32).clamp(-1, h - 1);
    let z1 = (((hi.z - min.z) * inv_cs) as i32).clamp(0, h - 1);
    let mut left = Cut::<3>::EMPTY;
    t.iter().for_each(|v| left.push(v.to_array()));
    let (mut row, mut rest) = (Cut::<3>::EMPTY, Cut::<3>::EMPTY);
    for z in z0..=z1 {
        left.split(2, min.z + z as f32 * cs + cs, &mut row, &mut rest);
        std::mem::swap(&mut left, &mut rest);
        if row.n < 3 || z < 0 {
            continue;
        }
        let (mut x_lo, mut x_hi) = (row.v[0][0], row.v[0][0]);
        for v in &row.v[1..row.n.min(8)] {
            x_lo = x_lo.min(v[0]);
            x_hi = x_hi.max(v[0]);
        }
        let x0 = ((x_lo - min.x) * inv_cs) as i32;
        let x1 = ((x_hi - min.x) * inv_cs) as i32;
        if x1 < 0 || x0 >= w {
            continue;
        }
        let (x0, x1) = (x0.clamp(-1, w - 1), x1.clamp(0, w - 1));
        let mut left = Cut::<2>::EMPTY;
        row.v[..row.n.min(8)].iter().for_each(|v| left.push([v[0], v[1]]));
        let (mut cell, mut rest) = (Cut::<2>::EMPTY, Cut::<2>::EMPTY);
        for x in x0..=x1 {
            let at = min.x + x as f32 * cs + cs;
            if x == x1 && left.v[..left.n.min(8)].iter().all(|v| at - v[0] >= 0.0) {
                // (the row's last cell: all that is left lies in it)
                std::mem::swap(&mut cell, &mut left);
            } else {
                left.split(0, at, &mut cell, &mut rest);
                std::mem::swap(&mut left, &mut rest);
            }
            if cell.n < 3 || x < 0 {
                continue;
            }
            let (mut lo, mut hi) = (cell.v[0][1], cell.v[0][1]);
            for v in &cell.v[1..cell.n.min(8)] {
                lo = lo.min(v[1]);
                hi = hi.max(v[1]);
            }
            let (lo, hi) = (lo - min.y, hi - min.y);
            if hi < 0.0 || lo > by {
                continue;
            }
            // (down and up to whole cells; neither is negative, so the cast rounds down)
            let (lo, hi) = (lo.max(0.0) * inv_ch, hi.min(by) * inv_ch);
            let bottom = (lo as i32).clamp(0, u16::MAX as i32 - 1);
            let top = (hi as i32 + ((hi as i32 as f32) < hi) as i32).clamp(bottom + 1, u16::MAX as i32);
            add(hf, x as usize + z as usize * w as usize, Span { min: bottom as u16, max: top as u16, area, next: None }, climb);
        }
    }
}

/// Puts a span in its column, joined with those it touches.
#[inline]
fn add(hf: &mut Heightfield, column: usize, mut new: Span, climb: u16) {
    let mut before: Option<SpanKey> = None;
    // the first one it touched: it grows into the joined span, and the others it touches go
    let mut grown: Option<SpanKey> = None;
    let mut at = hf.spans[column];
    while let Some(key) = at {
        let s = &hf.allocated_spans[key];
        if s.min > new.max {
            break;
        }
        at = s.next;
        if s.max < new.min {
            before = Some(key);
            continue;
        }
        new.min = new.min.min(s.min);
        new.max = new.max.max(s.max);
        if new.max - s.max <= climb {
            new.area = AreaType(new.area.0.max(s.area.0));
        }
        match grown {
            None => grown = Some(key),
            Some(_) => {
                hf.allocated_spans.remove(key);
            }
        }
    }
    new.next = at;
    match (grown, before) {
        (Some(g), _) => hf.allocated_spans[g] = new,
        (None, b) => {
            let key = hf.allocated_spans.insert(new);
            match b {
                Some(b) => hf.allocated_spans[b].next = Some(key),
                None => hf.spans[column] = Some(key),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{UVec3, Vec3};
    use rerecast::HeightfieldBuilder;

    /// Each column's spans from the bottom up.
    fn columns(hf: &Heightfield) -> Vec<Vec<(u16, u16, u8)>> {
        hf.spans
            .iter()
            .map(|&s| std::iter::successors(s, |&k| hf.allocated_spans[k].next).map(|k| &hf.allocated_spans[k]).map(|s| (s.min, s.max, s.area.0)).collect())
            .collect()
    }

    #[test]
    fn the_spans_are_rerecasts() {
        // triangles of every size and slope, some flat, some upright, some with corners on the grid, in and out of the box
        let mut seed = 7u32;
        let mut r = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) % n
        };
        for round in 0..60 {
            let mut m = TriMesh::default();
            for k in 0..150u32 {
                let size = [1.0, 4.0, 40.0][(k % 3) as usize];
                let mut f = |span: f32| r(100_001) as f32 / 100_000.0 * span;
                let c = [f(44.0) - 6.0, f(24.0) - 2.0, f(44.0) - 6.0];
                for _ in 0..3 {
                    let mut v = [c[0] + f(size) - size / 2.0, c[1] + f(size) - size / 2.0, c[2] + f(size) - size / 2.0];
                    match k % 5 {
                        0 => v = v.map(|c| (c * 4.0).round() / 4.0),
                        1 => v[1] = c[1],
                        2 => v[0] = c[0],
                        _ => {}
                    }
                    m.vertices.push(Vec3A::from_array(v));
                }
                m.indices.push(UVec3::new(3 * k, 3 * k + 1, 3 * k + 2));
                m.area_types.push(AreaType([0, 255, 255, 3][r(4) as usize]));
            }
            let hf = || HeightfieldBuilder { aabb: rerecast::Aabb3d { min: Vec3::new(0.3 * round as f32, 0.0, 0.0), max: Vec3::new(0.3 * round as f32 + 32.0, 20.0, 32.0) }, cell_size: 0.25, cell_height: 0.1 }.build().unwrap();
            let (mut ours, mut theirs) = (hf(), hf());
            triangles(&mut ours, &m, 4);
            theirs.rasterize_triangles(&m, 4).unwrap();
            let (a, b) = (columns(&ours), columns(&theirs));
            assert!(a.iter().map(Vec::len).sum::<usize>() > 1000);
            assert!(a == b, "round {round}: {:?}", a.iter().zip(&b).enumerate().find(|(_, (a, b))| a != b));
        }
    }
}
