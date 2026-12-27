//! The planes parked on a carrier's deck get away from it: down the lane left of the tower, one at a time. Coral_sea, whose two
//! carriers are anchored: its bomber stands askew behind the tower, and every pilot who followed its nose went over the side
//! short of flying speed; run parallel to the ship from there, it hit the tower, and two that left together met on the deck.
//! Skipped without the real data.
use bytefield_sim::round_events::RoundEvents;

const SECS: u64 = 45;

#[test]
fn bots_take_off_from_a_carrier() {
    let game = bytefield_testdata::require!(Base);
    let w = bytefield_sim::World::load(&game, "bf1942", "Coral_sea", "conquest").unwrap();
    let mut s = bytefield_sim::Sim::new(&w, 1.0 / 30.0);
    s.round.playing = true;
    s.start_conquest();
    s.enable_bots();
    for _ in 0..16 {
        s.join(0, true);
    }
    let mut e = RoundEvents::new();
    let mut flew = std::collections::BTreeSet::new();
    for _ in 0..SECS * 30 {
        s.step();
        e.step(&s);
        // (the decks are under 60 m)
        flew.extend(s.vehicles.iter().enumerate().filter(|(_, v)| v.in_world() && bytefield_sim::bot_api::VehicleClass::of(v).flies() && v.craft.body.pos[1] > 90.0).map(|(j, _)| j));
    }
    let e = e.finish(&s);
    let lost: Vec<_> = e["losses"].as_array().unwrap().iter().filter(|l| l["class"] == "plane" && l["source"] == "crash" && l["pos"][1].as_f64().unwrap() < 65.0).collect();
    assert!(lost.is_empty(), "lost at the deck: {lost:?}");
    assert!(flew.len() >= 4, "one of each kind at least gets up: {}", flew.len());
}
