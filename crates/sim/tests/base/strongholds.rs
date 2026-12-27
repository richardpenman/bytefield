//! Battle_of_Britain in conquest: the Allies' spawn points are on the factory and the radar towers. Skipped without the real data.

/// The five are found; with them all destroyed the Allies can spawn no more, and lose the round, the Axis's tickets hardly touched.
#[test]
fn the_side_without_its_strongholds_loses() {
    let game = bytefield_testdata::require!(Base);
    let w = bytefield_sim::World::load(&game, "bf1942", "Battle_of_Britain", "conquest").unwrap();
    let mut s = bytefield_sim::Sim::new(&w, 1.0 / 30.0);
    s.round.playing = true;
    s.start_conquest();
    s.join(1, true);
    for _ in 0..300 {
        s.step();
    }
    let seen = s.strongholds();
    assert_eq!(seen.len(), 5, "{seen:?}");
    assert!(seen.iter().all(|x| x.2 == 2), "all the Allies': {seen:?}");
    for (v, _, _) in &seen {
        s.give_damage(*v, 1.0e6, bytefield_sim::damage::Source::Kill);
    }
    for _ in 0..30 * 90 {
        s.step();
        if s.modes.conquest.as_ref().unwrap().winner.is_some() || s.round.round_end.is_some() {
            break;
        }
    }
    let c = s.modes.conquest.as_ref().unwrap();
    assert_eq!(c.tickets[1], 0, "the Allies' tickets: {:?}", c.tickets);
    assert!(c.tickets[0] > 0);
}
