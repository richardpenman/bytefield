/// Bits from the lowest of each byte on. Past the end they are zeros, and `left` goes negative.
pub struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Bits<'a> {
        Bits { data, pos: 0 }
    }

    pub fn left(&self) -> isize {
        self.data.len() as isize * 8 - self.pos as isize
    }

    /// The next `n` bits (25 at most) without taking them.
    #[inline]
    pub fn peek(&self, n: u32) -> u32 {
        let at = self.pos >> 3;
        let word = match self.data.get(at..at + 4) {
            Some(b) => u32::from_le_bytes(b.try_into().unwrap()),
            None => self.data.get(at..).unwrap_or(&[]).iter().rev().fold(0, |w, b| w << 8 | *b as u32),
        };
        word >> (self.pos & 7) & ((1 << n) - 1)
    }

    #[inline]
    pub fn skip(&mut self, n: u32) {
        self.pos += n as usize;
    }

    #[inline]
    pub fn get(&mut self, n: u32) -> u32 {
        let v = self.peek(n);
        self.skip(n);
        v
    }

    #[inline]
    pub fn bit(&mut self) -> bool {
        self.get(1) != 0
    }

    /// `v`, made negative if the next bit says so.
    #[inline]
    pub fn sign(&mut self, v: i32) -> i32 {
        if self.bit() { -v } else { v }
    }

    /// On to the next whole 32 bits.
    pub fn align32(&mut self) {
        self.pos = self.pos.next_multiple_of(32);
    }
}
