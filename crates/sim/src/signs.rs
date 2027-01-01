//! The two round signs over the supply icons on the HUD's right: a white flag (`icon_flag.tga`) while the player is within reach of a
//! control point that is not its side's, and a skull (`icon_mine.tga`) near a mine of its side's.
//!
//! Seen in three players' videos of the original on archive.org, level 2. The flag (youtube-dgqMFMLIgts, Tobruk) is there from when he
//! comes to the point until "Allies captured the control point", on foot and in a tank; and for a German on the beach of Omaha
//! (youtube-fKqDXtSa16g), which only the Americans can take. The skull (youtube-CL_hD0WilSA, 71 s and 586 s) comes with the first mine
//! he lays, stays when he takes a tank, and goes as the mine does.
// HYPOTHESIS: the skull is for the mines of the whole side, and from `MINE_M` away: no video shows whose they are, or the distance.
// TODO: `icon_non_takeable_flag.tga`, the same flag struck out, is in none of the videos; perhaps for an enemy base, that nobody takes.

use crate::Sim;
use crate::vecmath::V3;

/// How near a mine is to be warned of, m.
const MINE_M: f32 = 20.0;

/// The signs there are for a player ([`Sim::signs`]).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Signs {
    pub flag: bool,
    pub mine: bool,
}

fn within(a: V3, b: V3, m: f32) -> bool {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>() <= m * m
}

impl Sim<'_> {
    pub fn signs(&self, player: usize) -> Signs {
        let p = &self.players[player];
        let Some(soldier) = p.soldier.filter(|_| p.alive).map(|i| &self.vehicles[i]) else { return Signs::default() };
        let at = soldier.entry.inside.map_or(soldier, |v| &self.vehicles[v]).craft.body.pos;
        // (one that never changes hands is no flag to take)
        let flag = self.modes.conquest.as_ref().is_some_and(|c| c.points.iter().any(|f| f.team != p.team && !f.template.unable_to_change_team && within(at, f.pos, f.template.radius)));
        let side = |owner: usize| self.vehicles.get(owner).is_some_and(|v| v.team == p.team);
        let mine = self.projectiles.iter().any(|q| q.alive() && q.owner.is_some_and(side) && q.template.name.eq_ignore_ascii_case("LandmineProjectile") && within(at, q.pos, MINE_M));
        Signs { flag, mine }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projectile::Shot;

    /// A round with one player of `team` on its feet.
    fn round<'a>(w: &'a crate::World, team: u32) -> (Sim<'a>, usize, usize) {
        let mut s = Sim::new(w, 1.0 / 30.0);
        s.round.playing = true;
        s.start_conquest();
        let p = s.join(team, true);
        for _ in 0..1800 {
            if s.players[p].alive {
                break;
            }
            s.step();
        }
        let body = s.players[p].soldier.filter(|_| s.players[p].alive).expect("it spawned");
        (s, p, body)
    }

    /// The beach of Omaha is nobody's at first, and only the Americans can take it: the sign is there for a German too, and goes once it
    /// is his side's.
    #[test]
    fn a_flag_that_is_not_ones_own_shows() {
        let Some(game) = bytefield_testdata::base() else { return };
        let w = crate::World::load(&game, "bf1942", "Omaha_Beach", "conquest").unwrap();
        let (mut s, p, body) = round(&w, 1);
        let beach = s.modes.conquest.as_ref().unwrap().points.iter().position(|f| f.template.only_takeable_by == 2).expect("the beach");
        let (at, r) = { let f = &s.modes.conquest.as_ref().unwrap().points[beach]; (f.pos, f.template.radius) };
        s.vehicles[body].craft.body.pos = [at[0] + r - 1.0, at[1], at[2]];
        assert!(s.signs(p).flag, "within its reach");
        s.vehicles[body].craft.body.pos = [at[0] + r + 1.0, at[1], at[2]];
        assert!(!s.signs(p).flag, "out of it");
        s.vehicles[body].craft.body.pos = at;
        s.modes.conquest.as_mut().unwrap().points[beach].team = 1;
        assert!(!s.signs(p).flag, "his side's");
        s.modes.conquest.as_mut().unwrap().points[beach].team = 2;
        assert!(s.signs(p).flag, "the enemy's");
        s.players[p].alive = false;
        assert_eq!(s.signs(p), Signs::default(), "dead");
    }

    #[test]
    fn a_mine_of_ones_own_side_shows_while_it_lies_there() {
        let Some(game) = bytefield_testdata::base() else { return };
        let w = crate::World::load(&game, "bf1942", "El_Alamein", "conquest").unwrap();
        let (mut s, p, body) = round(&w, 1);
        let at = s.vehicles[body].craft.body.pos;
        assert!(!s.signs(p).mine);
        let shot = Shot { pos: [at[0] + 10.0, at[1], at[2]], rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], vel: [0.0; 3], rotvel: [0.0; 3] };
        let k = s.add_projectile("LandmineProjectile", &shot).unwrap();
        assert!(!s.signs(p).mine, "nobody's");
        s.projectiles[k].owner = Some(body);
        assert!(s.signs(p).mine);
        s.projectiles[k].pos[0] += 15.0;
        assert!(!s.signs(p).mine, "too far");
        s.projectiles[k].pos = at;
        s.vehicles[body].team = 2;
        assert!(!s.signs(p).mine, "the enemy's is not given away");
        s.vehicles[body].team = 1;
        s.projectiles[k].end = Some(crate::projectile::End::Detonated);
        assert!(!s.signs(p).mine, "it went off");
    }
}
