//! The decoders on the game's own files: what they give is ffmpeg's, by its sums, and a broken file gives errors, not a crash.

use bytefield_bink::{Audio, Bink, Video};
use std::io::Cursor;

/// FNV-1a, to keep a sum here and not the game's data.
fn sum(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3))
}

const START: u64 = 0xcbf2_9ce4_8422_2325;

fn read(rel: &str) -> Option<Vec<u8>> {
    std::fs::read(bytefield_testdata::game().join("Mods/bf1942").join(rel)).ok()
}

/// The menu's background, its first 100 frames: every plane as ffmpeg n7.1's (compared whole, all 1892 frames).
#[test]
fn the_picture_is_ffmpegs() {
    let Some(b) = read("Movies/background.bik") else { return };
    let mut f = Bink::open(Cursor::new(b)).unwrap();
    assert_eq!((f.header.width, f.header.height, f.header.fps(), f.frames()), (320, 180, 25.0, 1892));
    let mut v = Video::new(&f.header);
    let mut h = START;
    for i in 0..100 {
        v.decode(f.packet(i).unwrap().picture()).unwrap();
        for p in 0..3 {
            for y in 0..if p == 0 { 180 } else { 90 } {
                h = sum(h, v.line(p, y));
            }
        }
    }
    assert_eq!(h, PICTURE, "{h:#x}");
}

/// Both kinds of sound have their length and stay within a little over full loudness.
#[test]
fn the_songs_are_whole() {
    for (rel, dct) in [("Music/Menu.bik", true), ("Music/Briefing.bik", false)] {
        let Some(b) = read(rel) else { continue };
        let mut f = Bink::open(Cursor::new(b)).unwrap();
        let t = f.header.tracks[0];
        assert_eq!((t.rate, t.channels, t.dct), (44100, 2, dct));
        let (mut a, mut out) = (Audio::new(&t), Vec::new());
        for i in 0..f.frames() {
            a.decode(f.packet(i).unwrap().sound(0), &mut out).unwrap();
        }
        let (long, movie) = (out.len() as f64 / 88200.0, f.frames() as f64 / f.header.fps());
        assert!((long - movie).abs() < 1.5, "{rel}: {long} s of {movie}");
        let most = out.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!((0.5..1.3).contains(&most), "{rel}: {most}");
    }
}

/// Bytes changed and files cut short: errors at most.
#[test]
fn a_broken_file_does_not_crash() {
    let mut x = 12345u32;
    let mut random = move || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (x >> 8) as usize
    };
    for (rel, many) in [("Movies/background.bik", 150), ("Music/Menu.bik", 60), ("Music/Briefing.bik", 60)] {
        let Some(good) = read(rel) else { continue };
        for round in 0..many {
            // (its first packets, and all in reach of the changes)
            let mut b = good[..good.len().min(300_000) - if round % 5 == 0 { random() % 200_000 } else { 0 }].to_vec();
            // the header's own bytes too, now and then
            let from = if round % 4 == 0 { 4 } else { Bink::open(Cursor::new(&good[..])).unwrap().frames() * 4 + 64 };
            for _ in 0..1 + random() % 40 {
                let at = from + random() % (b.len() - from);
                b[at] = random() as u8;
            }
            let Ok(mut f) = Bink::open(Cursor::new(b)) else { continue };
            // (a huge picture is allowed, but slow)
            if f.header.width * f.header.height > 1 << 20 {
                continue;
            }
            let (mut v, mut a, mut out) = (Video::new(&f.header), f.header.tracks.first().map(Audio::new), Vec::new());
            for i in 0..f.frames().min(40) {
                let Ok(p) = f.packet(i) else { continue };
                let _ = v.decode(p.picture());
                if let Some(a) = &mut a {
                    let _ = a.decode(p.sound(0), &mut out);
                }
            }
            v.rgba(&mut Vec::new());
        }
    }
}

const PICTURE: u64 = 0x42519aea42073c35;
