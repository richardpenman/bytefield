//! dump <file> yuv|pcm|rgba [frames] > out : as ffmpeg's rawvideo (yuv420p) or f32le, to compare. `time`: only decodes.
use bytefield_bink::*;
use std::io::Write;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut f = Bink::open(std::io::BufReader::new(std::fs::File::open(&a[1]).unwrap())).unwrap();
    let n = a.get(3).and_then(|n| n.parse().ok()).unwrap_or(usize::MAX).min(f.frames());
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    eprintln!("{:?} {} frames", f.header, f.frames());
    let t = std::time::Instant::now();
    let mut v = Video::new(&f.header);
    let mut s = f.header.tracks.first().map(Audio::new);
    let (mut buf, mut pcm) = (Vec::new(), Vec::new());
    for i in 0..n {
        let p = f.packet(i).unwrap();
        match a[2].as_str() {
            "pcm" => {
                pcm.clear();
                s.as_mut().unwrap().decode(p.sound(0), &mut pcm).unwrap();
                for x in &pcm { out.write_all(&x.to_le_bytes()).unwrap(); }
            }
            m => {
                v.decode(p.picture()).unwrap();
                match m {
                    "rgba" => { v.rgba(&mut buf); out.write_all(&buf).unwrap(); }
                    "yuv" => for q in 0..3 { let h = if q == 0 { v.height } else { v.height.div_ceil(2) }; for y in 0..h { out.write_all(v.line(q, y)).unwrap(); } },
                    _ => { v.rgba(&mut buf); }
                }
            }
        }
    }
    eprintln!("{n} frames in {:.2} s", t.elapsed().as_secs_f64());
}
