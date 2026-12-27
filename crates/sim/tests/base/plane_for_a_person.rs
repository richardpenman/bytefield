//! On a carrier (Coral_sea) the bots leave a plane for a person. Skipped without the real data.

/// With a person on foot on the deck, one plane waits for him: the bots, who spawn at the stick of the carrier's planes the moment
/// there is one, leave him the nearest, and go on taking the others.
#[test]
fn a_plane_on_the_carrier_waits_for_a_person() {
    let game = bytefield_testdata::require!(Base);
    let w = bytefield_sim::World::load(&game, "bf1942", "Coral_sea", "conquest").unwrap();
    let mut s = bytefield_sim::Sim::new(&w, 1.0 / 30.0);
    s.round.playing = true;
    s.start_conquest();
    s.enable_bots();
    for _ in 0..15 {
        s.join(0, true);
    }
    let me = s.join_person(1);
    let on_foot = |s: &bytefield_sim::Sim| s.players[me].alive && s.players[me].soldier.is_some_and(|i| s.vehicles[i].entry.inside.is_none());
    let (mut waits, mut stolen, mut by_bots) = (0, Vec::new(), std::collections::BTreeSet::new());
    let mut held: Option<usize> = None;
    for t in 0..60 * 30 {
        s.step();
        by_bots.extend(s.vehicles.iter().enumerate().filter(|(_, v)| v.in_world() && v.entry.driver.is_some() && bytefield_sim::bot_api::VehicleClass::of(v).flies()).map(|(j, _)| j));
        if !on_foot(&s) {
            held = None;
            continue;
        }
        if let Some(j) = held
            && s.vehicles[j].entry.driver.is_some()
        {
            stolen.push((t, j));
        }
        held = s.kept_for_people().first().copied();
        waits += held.is_some() as u32;
    }
    assert!(on_foot(&s), "the person stands on the deck; its groups: {:?}", s.spawn_groups(me));
    assert!(stolen.is_empty(), "taken by a bot from under his nose (tick, plane): {stolen:?}");
    assert!(waits > 30 * 30, "a plane is there for him most of the time: {waits} ticks");
    assert!(by_bots.len() >= 4, "the bots still fly: {}", by_bots.len());
}
