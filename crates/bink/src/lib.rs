//! Bink video and sound (`.bik`, versions f to k; RAD Game Tools' format of the game's movies and music), decoded without
//! any other program: the file ([`Bink`]), its picture ([`Video`]) and its sound ([`Audio`]).
//!
//! A safe port of ffmpeg's (n7.1) `libavformat/bink.c`, `libavcodec/bink.c`, `binkdsp.c`, `binkdata.h` and `binkaudio.c`:
//! Copyright (c) 2009 Konstantin Shishkov, (c) 2007-2011 Peter Ross, (c) 2009 Daniel Verkamp, LGPL-2.1-or-later
//! (CREDITS.md). Version b and Bink 2 are left out: no file of the game's is one.

mod audio;
mod bits;
mod tables;
mod video;

pub use audio::Audio;
pub use video::Video;

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

/// A sound track of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Track {
    pub rate: u32,
    pub channels: u16,
    /// its blocks are cosine transforms, a channel each (else Fourier ones, the channels in turn)
    pub dct: bool,
}

#[derive(Clone, Debug)]
pub struct Header {
    /// the signature's last letter (`f`, `i`…)
    pub version: u8,
    pub width: u32,
    pub height: u32,
    /// frames a second, as a fraction
    pub fps: (u32, u32),
    pub alpha: bool,
    pub tracks: Vec<Track>,
}

impl Header {
    pub fn fps(&self) -> f64 {
        self.fps.0 as f64 / self.fps.1 as f64
    }
}

/// An open file: its header, and where each frame's packet is.
pub struct Bink<R> {
    pub header: Header,
    packets: Vec<Range<u32>>,
    file: R,
}

/// A frame's bytes: each track's sound, then the picture.
pub struct Packet {
    bytes: Vec<u8>,
    sounds: Vec<Range<usize>>,
    picture: usize,
}

impl Packet {
    /// The sound of a track in this packet (empty: none).
    pub fn sound(&self, track: usize) -> &[u8] {
        self.sounds.get(track).map_or(&[], |r| &self.bytes[r.clone()])
    }

    pub fn picture(&self) -> &[u8] {
        &self.bytes[self.picture..]
    }
}

pub(crate) fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("bink: {what}"))
}

impl<R: Read + Seek> Bink<R> {
    pub fn open(mut file: R) -> io::Result<Bink<R>> {
        let len = file.seek(SeekFrom::End(0))?;
        file.seek(SeekFrom::Start(0))?;
        let mut words = |n: usize| -> io::Result<Vec<u32>> {
            let mut b = vec![0u8; 4 * n];
            file.read_exact(&mut b)?;
            Ok(b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect())
        };
        // signature, size, frames, the largest's size, (unknown), width, height, frames a second (two), flags, tracks
        let h = words(11)?;
        let [b'B', b'I', b'K', version @ (b'f' | b'g' | b'h' | b'i' | b'k')] = h[0].to_le_bytes() else { return Err(bad("not a .bik of version f to k")) };
        let (frames, width, height, tracks) = (h[2], h[5], h[6], h[10]);
        if frames > 1_000_000 || width == 0 || width > 7680 || height == 0 || height > 4800 || h[7] == 0 || h[8] == 0 || tracks > 256 {
            return Err(bad("a header out of range"));
        }
        if version == b'k' {
            words(1)?;
        }
        // each track's largest size, its rate and flags, its number
        let t = words(3 * tracks as usize)?;
        let tracks: Vec<Track> = t[tracks as usize..][..tracks as usize]
            .iter()
            .map(|t| Track { rate: t & 0xffff, channels: if t & 0x2000_0000 != 0 { 2 } else { 1 }, dct: t & 0x1000_0000 != 0 })
            .collect();
        if tracks.iter().any(|t| t.rate == 0) {
            return Err(bad("a sound track without a rate"));
        }
        // where each frame starts (bit 0: a key frame), and the end
        let end = u32::try_from(len).map_err(|_| bad("too long"))?;
        let mut at: Vec<u32> = words(frames as usize)?.into_iter().map(|p| p & !1).collect();
        at.push(h[1].saturating_add(8).min(end));
        if at.windows(2).any(|w| w[1] <= w[0]) {
            return Err(bad("a frame out of its place"));
        }
        let packets = at.windows(2).map(|w| w[0]..w[1]).collect();
        Ok(Bink { header: Header { version, width, height, fps: (h[7], h[8]), alpha: h[9] & 0x0010_0000 != 0, tracks }, packets, file })
    }

    pub fn frames(&self) -> usize {
        self.packets.len()
    }

    /// The bytes of frame `i`.
    pub fn packet(&mut self, i: usize) -> io::Result<Packet> {
        let r = self.packets.get(i).cloned().ok_or_else(|| bad("past the last frame"))?;
        let mut bytes = vec![0u8; r.len()];
        self.file.seek(SeekFrom::Start(r.start as u64))?;
        self.file.read_exact(&mut bytes)?;
        let (mut at, mut sounds) = (0, Vec::with_capacity(self.header.tracks.len()));
        for _ in &self.header.tracks {
            let n = bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).filter(|n| *n <= bytes.len() - at - 4).ok_or_else(|| bad("a sound longer than its frame"))?;
            sounds.push(at + 4..at + 4 + n);
            at += 4 + n;
        }
        Ok(Packet { bytes, sounds, picture: at })
    }
}
