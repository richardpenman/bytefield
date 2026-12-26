//! The picture: three planes (a fourth of opacity), in blocks of 8 by 8, each one filled, raw, moved from the frame before or
//! a cosine transform. What each kind of block needs comes apart from the rest, a row of blocks at a time (`Bundle`).

use crate::bits::Bits;
use crate::tables::*;
use crate::{Header, bad};
use std::io;

type Res<T> = io::Result<T>;

/// One plane, with whole blocks: its lines are longer than the picture's.
#[derive(Clone, Default)]
struct Plane {
    data: Vec<u8>,
    stride: usize,
    /// blocks across and down
    bw: usize,
    bh: usize,
}

/// Four-bit codes: which of the 16 trees, and what each of its leaves stands for.
#[derive(Clone, Copy, Default)]
struct Tree {
    n: usize,
    syms: [u8; 16],
}

/// One kind of data, decoded a row of blocks at a time and taken a value at a time.
#[derive(Clone, Default)]
struct Bundle {
    /// bits of the count that starts each row's
    len: u32,
    tree: Tree,
    data: Vec<i16>,
    /// up to where it is decoded (`None`: there is no more in this plane) and taken
    decoded: Option<usize>,
    taken: usize,
}

// the bundles, in the file's order
const BLOCK_TYPES: usize = 0;
const SUB_BLOCK_TYPES: usize = 1;
const COLORS: usize = 2;
const PATTERN: usize = 3;
const X_OFF: usize = 4;
const Y_OFF: usize = 5;
const INTRA_DC: usize = 6;
const INTER_DC: usize = 7;
const RUN: usize = 8;

// the blocks
const SKIP: i16 = 0;
const SCALED: i16 = 1;
const MOTION: i16 = 2;
const RUNS: i16 = 3;
const RESIDUE: i16 = 4;
const INTRA: i16 = 5;
const FILL: i16 = 6;
const INTER: i16 = 7;
const PATTERNED: i16 = 8;
const RAW: i16 = 9;

pub struct Video {
    version: u8,
    alpha: bool,
    pub width: usize,
    pub height: usize,
    /// Y, U, V and the opacity
    now: [Plane; 4],
    last: [Plane; 4],
    bundles: [Bundle; 9],
    col_high: [Tree; 16],
    col_last: usize,
    /// for each tree, by the next bits (as many as its longest code): the leaf, and its code's length
    codes: Vec<(u32, Vec<(u8, u8)>)>,
}

fn log2(v: usize) -> u32 {
    v.ilog2()
}

impl Video {
    pub fn new(h: &Header) -> Video {
        let (width, height) = (h.width as usize, h.height as usize);
        let plane = |half: bool, there: bool| {
            if !there {
                return Plane::default();
            }
            let (bw, bh) = if half { (width.div_ceil(16), height.div_ceil(16)) } else { (width.div_ceil(8), height.div_ceil(8)) };
            // (a block of 16 at the edge goes past an odd number of blocks)
            let stride = bw.next_multiple_of(2) * 8;
            Plane { data: vec![0; stride * bh.next_multiple_of(2) * 8], stride, bw, bh }
        };
        let now = [plane(false, true), plane(true, true), plane(true, true), plane(false, h.alpha)];
        let blocks = width.div_ceil(8) * height.div_ceil(8);
        let bundles = std::array::from_fn(|_| Bundle { data: vec![0; blocks.max(8) * 64], ..Default::default() });
        let codes = (0..16)
            .map(|t| {
                let most = TREE_LENS[t][15] as u32;
                let mut of = vec![(0u8, 0u8); 1 << most];
                for (i, (bits, len)) in TREE_BITS[t].iter().zip(TREE_LENS[t]).enumerate() {
                    for at in (*bits as usize..1 << most).step_by(1 << len) {
                        of[at] = (i as u8, len);
                    }
                }
                (most, of)
            })
            .collect();
        Video { version: h.version, alpha: h.alpha, width, height, last: now.clone(), now, bundles, col_high: Default::default(), col_last: 0, codes }
    }

    /// The next frame's picture, over the last one's (they go in order from the first).
    pub fn decode(&mut self, packet: &[u8]) -> Res<()> {
        std::mem::swap(&mut self.now, &mut self.last);
        let r = self.planes(packet);
        if r.is_err() {
            // the last whole picture again, for this frame and for the next one's motion
            self.now.clone_from(&self.last);
        }
        r
    }

    fn planes(&mut self, packet: &[u8]) -> Res<()> {
        let mut b = Bits::new(packet);
        if self.alpha {
            if self.version >= b'i' {
                b.skip(32);
            }
            self.plane(&mut b, 3)?;
        }
        if self.version >= b'i' {
            b.skip(32);
        }
        // (from version h on, V comes before U)
        for i in if self.version >= b'h' { [0, 2, 1] } else { [0, 1, 2] } {
            if b.left() <= 0 {
                // none left: as it was
                self.now[i].data.copy_from_slice(&self.last[i].data);
                continue;
            }
            self.plane(&mut b, i)?;
        }
        Ok(())
    }

    fn code(&self, b: &mut Bits, tree: &Tree) -> u8 {
        let (most, of) = &self.codes[tree.n];
        let (leaf, len) = of[b.peek(*most) as usize];
        b.skip(len as u32);
        tree.syms[leaf as usize]
    }

    /// The count that starts a row's data of a bundle: `None` if there is none to read.
    fn count(&mut self, b: &mut Bits, k: usize) -> Res<Option<(usize, usize)>> {
        let u = &mut self.bundles[k];
        let Some(at) = u.decoded.filter(|d| *d <= u.taken) else { return Ok(None) };
        let mut n = b.get(u.len) as usize;
        if self.version == b'k' && (k == BLOCK_TYPES || k == SUB_BLOCK_TYPES) && n != 0 {
            n ^= 0xbb;
        }
        if n == 0 {
            u.decoded = None;
            return Ok(None);
        }
        if at + n > u.data.len() {
            return Err(bad("more values than blocks"));
        }
        u.decoded = Some(at + n);
        Ok(Some((at, at + n)))
    }

    fn read_runs(&mut self, b: &mut Bits, k: usize) -> Res<()> {
        let Some((at, end)) = self.count(b, k)? else { return Ok(()) };
        if b.bit() {
            let v = b.get(4) as i16;
            self.bundles[k].data[at..end].fill(v);
        } else {
            let tree = self.bundles[k].tree;
            for i in at..end {
                self.bundles[k].data[i] = self.code(b, &tree) as i16;
            }
        }
        Ok(())
    }

    fn read_motion(&mut self, b: &mut Bits, k: usize) -> Res<()> {
        let Some((at, end)) = self.count(b, k)? else { return Ok(()) };
        let signed = |b: &mut Bits, v: i32| if v != 0 { b.sign(v) as i16 } else { 0 };
        if b.bit() {
            let v = b.get(4) as i32;
            let v = signed(b, v);
            self.bundles[k].data[at..end].fill(v);
        } else {
            let tree = self.bundles[k].tree;
            for i in at..end {
                let v = self.code(b, &tree) as i32;
                self.bundles[k].data[i] = signed(b, v);
            }
        }
        Ok(())
    }

    fn read_block_types(&mut self, b: &mut Bits, k: usize) -> Res<()> {
        let Some((at, end)) = self.count(b, k)? else { return Ok(()) };
        if b.bit() {
            let v = b.get(4) as i16;
            self.bundles[k].data[at..end].fill(v);
            return Ok(());
        }
        let tree = self.bundles[k].tree;
        let (mut i, mut last) = (at, 0);
        while i < end {
            let v = self.code(b, &tree);
            // (12 to 15: the last one again, so many times)
            let run = match v {
                12..=15 => [4, 8, 12, 32][v as usize - 12],
                _ => {
                    last = v as i16;
                    1
                }
            };
            if run > end - i {
                return Err(bad("too many block types"));
            }
            self.bundles[k].data[i..i + run].fill(last);
            i += run;
        }
        Ok(())
    }

    fn read_patterns(&mut self, b: &mut Bits) -> Res<()> {
        let Some((at, end)) = self.count(b, PATTERN)? else { return Ok(()) };
        let tree = self.bundles[PATTERN].tree;
        for i in at..end {
            let low = self.code(b, &tree);
            self.bundles[PATTERN].data[i] = (low | self.code(b, &tree) << 4) as i16;
        }
        Ok(())
    }

    fn read_colors(&mut self, b: &mut Bits) -> Res<()> {
        let Some((at, end)) = self.count(b, COLORS)? else { return Ok(()) };
        let same = b.bit();
        let tree = self.bundles[COLORS].tree;
        let mut one = |s: &mut Self| {
            let high = s.col_high[s.col_last];
            s.col_last = s.code(b, &high) as usize;
            let v = (s.col_last as u8) << 4 | s.code(b, &tree);
            if s.version < b'i' {
                // (sign and size, about 128)
                let m = (v & 0x7f) as i16;
                return (if v & 0x80 != 0 { 128 - m } else { 128 + m }) as u8 as i16;
            }
            v as i16
        };
        if same {
            let v = one(self);
            self.bundles[COLORS].data[at..end].fill(v);
        } else {
            for i in at..end {
                let v = one(self);
                self.bundles[COLORS].data[i] = v;
            }
        }
        Ok(())
    }

    fn read_dcs(&mut self, b: &mut Bits, k: usize, signed: bool) -> Res<()> {
        let Some((at, end)) = self.count(b, k)? else { return Ok(()) };
        let mut v = b.get(11 - signed as u32) as i32;
        if v != 0 && signed {
            v = b.sign(v);
        }
        let data = &mut self.bundles[k].data;
        data[at] = v as i16;
        // each from the one before, by eights with the same number of bits
        for eight in data[at + 1..end].chunks_mut(8) {
            let size = b.get(4);
            for d in eight {
                if size != 0 {
                    let by = b.get(size) as i32;
                    v += if by != 0 { b.sign(by) } else { 0 };
                    if i16::try_from(v).is_err() {
                        return Err(bad("a block's mean out of range"));
                    }
                }
                *d = v as i16;
            }
        }
        Ok(())
    }

    #[inline]
    fn value(&mut self, k: usize) -> Res<i16> {
        let u = &mut self.bundles[k];
        let v = u.data.get(u.taken).copied().ok_or_else(|| bad("no more values"))?;
        u.taken += 1;
        Ok(v)
    }

    fn plane(&mut self, b: &mut Bits, p: usize) -> Res<()> {
        // (out of `self` while its bundles are read)
        let mut to = std::mem::take(&mut self.now[p]);
        let from = std::mem::take(&mut self.last[p]);
        let r = self.blocks(b, &mut to, &from, p == 1 || p == 2);
        (self.now[p], self.last[p]) = (to, from);
        b.align32();
        r
    }

    fn blocks(&mut self, b: &mut Bits, to: &mut Plane, from: &Plane, half: bool) -> Res<()> {
        if self.version == b'k' && b.bit() {
            to.data.fill(b.get(8) as u8);
            return Ok(());
        }
        let (bw, bh, stride) = (to.bw, to.bh, to.stride);
        let width = (self.width >> half as usize).max(8).next_multiple_of(8);
        let types = log2((width >> 3) + 511) + 1;
        let lens = [types, log2((width >> 4) + 511) + 1, log2(bw * 64 + 511) + 1, log2((bw << 3) + 511) + 1, types, types, types, types, log2(bw * 48 + 511) + 1];
        for (k, len) in lens.into_iter().enumerate() {
            if k == COLORS {
                for i in 0..16 {
                    self.col_high[i] = read_tree(b);
                }
                self.col_last = 0;
            }
            if k != INTRA_DC && k != INTER_DC {
                self.bundles[k].tree = read_tree(b);
            }
            (self.bundles[k].len, self.bundles[k].decoded, self.bundles[k].taken) = (len, Some(0), 0);
        }
        // the last place a block may be moved from
        let far = (bw - 1 + stride * (bh - 1)) * 8;
        for by in 0..bh {
            self.read_block_types(b, BLOCK_TYPES)?;
            self.read_block_types(b, SUB_BLOCK_TYPES)?;
            self.read_colors(b)?;
            self.read_patterns(b)?;
            self.read_motion(b, X_OFF)?;
            self.read_motion(b, Y_OFF)?;
            self.read_dcs(b, INTRA_DC, false)?;
            self.read_dcs(b, INTER_DC, true)?;
            self.read_runs(b, RUN)?;
            let mut bx = 0;
            while bx < bw {
                let at = (by * stride + bx) * 8;
                let kind = self.value(BLOCK_TYPES)?;
                bx += 1;
                match kind {
                    SCALED => {
                        // (on an odd line or column: a part of one already drawn)
                        bx += 1;
                        if by & 1 == 0 && bx & 1 == 0 {
                            let kind = self.value(SUB_BLOCK_TYPES)?;
                            if !matches!(kind, RUNS | INTRA | FILL | PATTERNED | RAW) {
                                return Err(bad("a block of 16 of no kind"));
                            }
                            let small = self.block(b, kind)?;
                            for (y, line) in small.chunks_exact(8).enumerate() {
                                for l in [2 * y, 2 * y + 1] {
                                    for (two, v) in to.data[at + l * stride..][..16].chunks_exact_mut(2).zip(line) {
                                        two.fill(*v);
                                    }
                                }
                            }
                        }
                    }
                    SKIP => copy(to, from, at, at),
                    MOTION | RESIDUE | INTER => {
                        let (x, y) = (self.value(X_OFF)? as isize, self.value(Y_OFF)? as isize);
                        let src = usize::try_from(at as isize + x + y * stride as isize).ok().filter(|s| *s <= far).ok_or_else(|| bad("a block from out of the picture"))?;
                        copy(to, from, at, src);
                        let add = match kind {
                            RESIDUE => read_residue(b),
                            INTER => {
                                let mean = self.value(INTER_DC)?;
                                read_transform(b, mean, &INTER_QUANT)
                            }
                            _ => continue,
                        };
                        for (y, line) in add.chunks_exact(8).enumerate() {
                            for (d, v) in to.data[at + y * stride..][..8].iter_mut().zip(line) {
                                *d = d.wrapping_add(*v as u8);
                            }
                        }
                    }
                    _ => {
                        let block = self.block(b, kind)?;
                        for (y, line) in block.chunks_exact(8).enumerate() {
                            to.data[at + y * stride..][..8].copy_from_slice(line);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// A block that is drawn whatever was there.
    fn block(&mut self, b: &mut Bits, kind: i16) -> Res<[u8; 64]> {
        let mut out = [0u8; 64];
        match kind {
            RUNS => {
                let mut scan = PATTERNS[b.get(4) as usize].iter();
                let mut left = 64;
                // (the last one alone has no run)
                while left > 1 {
                    let run = self.value(RUN)? as usize + 1;
                    if run > left {
                        return Err(bad("a run out of its block"));
                    }
                    left -= run;
                    let one = if b.bit() { Some(self.value(COLORS)?) } else { None };
                    for at in scan.by_ref().take(run) {
                        out[*at as usize] = match one {
                            Some(v) => v,
                            None => self.value(COLORS)?,
                        } as u8;
                    }
                }
                if let Some(at) = scan.next() {
                    out[*at as usize] = self.value(COLORS)? as u8;
                }
            }
            INTRA => {
                let mean = self.value(INTRA_DC)?;
                for (o, v) in out.iter_mut().zip(read_transform(b, mean, &INTRA_QUANT)) {
                    *o = v as u8;
                }
            }
            FILL => out.fill(self.value(COLORS)? as u8),
            PATTERNED => {
                let two = [self.value(COLORS)? as u8, self.value(COLORS)? as u8];
                for line in out.chunks_exact_mut(8) {
                    let v = self.value(PATTERN)?;
                    for (i, o) in line.iter_mut().enumerate() {
                        *o = two[(v >> i & 1) as usize];
                    }
                }
            }
            RAW => {
                for o in &mut out {
                    *o = self.value(COLORS)? as u8;
                }
            }
            _ => return Err(bad("a block of no kind")),
        }
        Ok(out)
    }

    /// A line of a plane (0 to 2: Y, U, V; 3: the opacity) of the picture of now; U and V have half the lines.
    pub fn line(&self, plane: usize, y: usize) -> &[u8] {
        let p = &self.now[plane];
        let w = if plane == 1 || plane == 2 { self.width.div_ceil(2) } else { self.width };
        &p.data[y * p.stride..][..w]
    }

    /// The picture of now as RGBA, opaque unless the file has an opacity: BT.601's colours (of the short range, but version k's).
    pub fn rgba(&self, out: &mut Vec<u8>) {
        out.clear();
        out.reserve(self.width * self.height * 4);
        // (in 16ths of a bit: Y's gain, V's to red, U's and V's to green, U's to blue)
        let (black, k) = if self.version == b'k' { (0, [65536, 91881, 22554, 46802, 116130]) } else { (16, [76309, 104597, 25675, 53279, 132201]) };
        for y in 0..self.height {
            let (l, u, v) = (self.line(0, y), self.line(1, y / 2), self.line(2, y / 2));
            for x in 0..self.width {
                let (l, u, v) = ((l[x] as i32 - black) * k[0] + 32768, u[x / 2] as i32 - 128, v[x / 2] as i32 - 128);
                let c = |v: i32| (v >> 16).clamp(0, 255) as u8;
                out.extend([c(l + k[1] * v), c(l - k[2] * u - k[3] * v), c(l + k[4] * u), if self.alpha { self.line(3, y)[x] } else { 255 }]);
            }
        }
    }
}

fn copy(to: &mut Plane, from: &Plane, at: usize, src: usize) {
    for y in 0..8 {
        let l = y * to.stride;
        to.data[at + l..][..8].copy_from_slice(&from.data[src + l..][..8]);
    }
}

fn read_tree(b: &mut Bits) -> Tree {
    let mut t = Tree { n: b.get(4) as usize, syms: std::array::from_fn(|i| i as u8) };
    if t.n == 0 {
        return t;
    }
    if b.bit() {
        // the first ones named, then the rest in order
        let n = b.get(3) as usize + 1;
        let mut named = [false; 16];
        for s in &mut t.syms[..n] {
            *s = b.get(4) as u8;
            named[*s as usize] = true;
        }
        let rest = (0..16u8).filter(|s| !named[*s as usize]);
        for (s, r) in t.syms[n..].iter_mut().zip(rest) {
            *s = r;
        }
    } else {
        // merged two by two, a bit saying which list goes first
        for i in 0..=b.get(2) {
            let size = 1usize << i;
            let was = t.syms;
            for (out, two) in t.syms.chunks_exact_mut(2 * size).zip(was.chunks_exact(2 * size)) {
                let (mut l, mut r) = (0, 0);
                for o in out {
                    let right = l == size || (r < size && b.bit());
                    *o = if right { two[size + r] } else { two[l] };
                    if right { r += 1 } else { l += 1 }
                }
            }
        }
    }
    t
}

/// The places of a block's values yet to be read, as a list that grows at both ends: a place and what it stands for (0: a
/// square of 16, 1: its last three quarters, 2: four values, 3: one value; both 0: nothing).
struct Places {
    list: [(u8, u8); 192],
    start: usize,
    end: usize,
}

impl Places {
    fn new(first: &[(u8, u8)]) -> Places {
        let mut p = Places { list: [(0, 0); 192], start: 96, end: 96 + first.len() };
        p.list[96..][..first.len()].copy_from_slice(first);
        p
    }

    /// One pass over the list. `found(bits, place)` reads a value; `false` stops it all.
    #[inline]
    fn pass(&mut self, b: &mut Bits, mut found: impl FnMut(&mut Bits, usize) -> bool) -> bool {
        let mut i = self.start;
        while i < self.end {
            let (mut at, mode) = self.list[i];
            if (at, mode) == (0, 0) || !b.bit() {
                i += 1;
                continue;
            }
            match mode {
                0 | 2 => {
                    if mode == 0 {
                        self.list[i] = (at + 4, 1);
                    } else {
                        self.list[i] = (0, 0);
                        i += 1;
                    }
                    for _ in 0..4 {
                        if b.bit() {
                            self.start -= 1;
                            self.list[self.start] = (at, 3);
                        } else if !found(b, at as usize) {
                            return false;
                        }
                        at += 1;
                    }
                }
                1 => {
                    self.list[i].1 = 2;
                    for _ in 0..3 {
                        at += 4;
                        self.list[self.end] = (at, 2);
                        self.end += 1;
                    }
                }
                _ => {
                    if !found(b, at as usize) {
                        return false;
                    }
                    self.list[i] = (0, 0);
                    i += 1;
                }
            }
        }
        true
    }
}

/// A block's cosine transform, undone: what to put, or to add.
fn read_transform(b: &mut Bits, mean: i16, quant: &[[u32; 64]; 16]) -> [i32; 64] {
    let mut block = [0i32; 64];
    block[0] = mean as i32;
    let mut read = [0u8; 64];
    let mut n = 0;
    let mut places = Places::new(&[(4, 0), (24, 0), (44, 0), (1, 3), (2, 3), (3, 3)]);
    for bits in (0..b.get(4)).rev() {
        places.pass(b, |b, at| {
            let v = b.get(bits) | 1 << bits;
            block[SCAN[at] as usize] = b.sign(v as i32);
            read[n & 63] = at as u8;
            n += 1;
            true
        });
    }
    let quant = &quant[b.get(4) as usize];
    let scale = |v: i32, q: u32| (v as u32).wrapping_mul(q) as i32 >> 11;
    block[0] = scale(block[0], quant[0]);
    for at in read.iter().take(n).map(|a| *a as usize) {
        let v = &mut block[SCAN[at] as usize];
        *v = scale(*v, quant[at]);
    }
    untransform(&block)
}

/// What to add to a moved block, value by value, the high bits first.
fn read_residue(b: &mut Bits) -> [i32; 64] {
    let mut block = [0i32; 64];
    let mut left = b.get(7) as i32;
    let mut read: Vec<u8> = Vec::with_capacity(64);
    let mut places = Places::new(&[(4, 0), (24, 0), (44, 0), (0, 2)]);
    for bit in (0..=b.get(3)).rev() {
        let mask = 1 << bit;
        for at in &read {
            if b.bit() {
                let v = &mut block[*at as usize];
                *v += if *v < 0 { -mask } else { mask };
                left -= 1;
                if left < 0 {
                    return block;
                }
            }
        }
        let go = places.pass(b, |b, at| {
            read.push(SCAN[at]);
            block[SCAN[at] as usize] = b.sign(mask);
            left -= 1;
            left >= 0
        });
        if !go {
            break;
        }
    }
    block
}

/// Eight values back from their cosines.
#[inline]
fn eight(s: [i32; 8]) -> [i32; 8] {
    let mul = |x: i32, y: i32| x.wrapping_mul(y) >> 11;
    let (a0, a1) = (s[0].wrapping_add(s[4]), s[0].wrapping_sub(s[4]));
    let a2 = s[2].wrapping_add(s[6]);
    let a3 = mul(2896, s[2].wrapping_sub(s[6]));
    let (a4, a5) = (s[5].wrapping_add(s[3]), s[5].wrapping_sub(s[3]));
    let (a6, a7) = (s[1].wrapping_add(s[7]), s[1].wrapping_sub(s[7]));
    let b0 = a4.wrapping_add(a6);
    let b1 = mul(3784, a5.wrapping_add(a7));
    let b2 = mul(-5352, a5).wrapping_sub(b0).wrapping_add(b1);
    let b3 = mul(2896, a6.wrapping_sub(a4)).wrapping_sub(b2);
    let b4 = mul(2217, a7).wrapping_add(b3).wrapping_sub(b1);
    let (c0, c3) = (a0.wrapping_add(a2), a0.wrapping_sub(a2));
    let (c1, c2) = (a1.wrapping_add(a3).wrapping_sub(a2), a1.wrapping_sub(a3).wrapping_add(a2));
    [
        c0.wrapping_add(b0),
        c1.wrapping_add(b2),
        c2.wrapping_add(b3),
        c3.wrapping_sub(b4),
        c3.wrapping_add(b4),
        c2.wrapping_sub(b3),
        c1.wrapping_sub(b2),
        c0.wrapping_sub(b0),
    ]
}

fn untransform(block: &[i32; 64]) -> [i32; 64] {
    let mut t = [0i32; 64];
    for x in 0..8 {
        let s: [i32; 8] = std::array::from_fn(|y| block[x + 8 * y]);
        // (alone, a column's first is the whole of it)
        let d = if s[1..].iter().all(|v| *v == 0) { [s[0]; 8] } else { eight(s) };
        for (y, v) in d.into_iter().enumerate() {
            t[x + 8 * y] = v;
        }
    }
    for line in t.chunks_exact_mut(8) {
        let d = eight(line[..].try_into().unwrap());
        for (o, v) in line.iter_mut().zip(d) {
            *o = v.wrapping_add(0x7f) >> 8;
        }
    }
    t
}
