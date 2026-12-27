//! The placed pieces that turn by themselves (`scene::Draw::turning`: mills, radars), level by level, to go and look at them.
//!   cargo run --release -p bytefield-world --example turning_statics -- data/game bf1942 [level]
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [game, m, ..] = a.as_slice() else { panic!("usage: <game> <mod> [level]") };
    let (_, vfs) = bytefield_con::session::mount(Path::new(game), m).expect("mount");
    for (level, _) in bytefield_con::session::levels(&vfs) {
        if a.get(2).is_some_and(|l| !l.eq_ignore_ascii_case(&level)) {
            continue;
        }
        let db = bytefield_con::session::load(&vfs, Some(&level), "conquest").host.db;
        for d in bytefield_world::scene::expand_level(&db).draws.iter().filter(|d| d.turning.is_some()) {
            let p = d.world.0[3];
            println!("{level:<24} {:<28} {:8.1} {:7.1} {:8.1}", d.mesh, p[0], p[1], p[2]);
        }
    }
}
