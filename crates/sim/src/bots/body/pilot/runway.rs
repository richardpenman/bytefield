//! On the ground: the runway it picks (wherever it can run without crashing), the run and the rotation; it gives up stuck.
use super::*;
use super::super::dist3;
use crate::bot_api::VehicleSeen;

/// How far `p` is along the ship at `ship` heading `d`, towards the end it runs to, and how far to the right of its middle line, m.
pub(super) fn along_deck(ship: [f32; 3], d: [f32; 2], end: f32, p: [f32; 3]) -> (f32, f32) {
    let (x, z) = (p[0] - ship[0], p[2] - ship[2]);
    let d = [d[0] * end, d[1] * end];
    (x * d[0] + z * d[1], x * d[1] - z * d[0])
}

/// The ship a plane at `pos` stands on: of those within reach the biggest (down the lane of the destroyer that sails by the Shokaku on
/// Midway, every plane went over the side), and of two alike the nearest.
fn deck_under(ships: &[VehicleSeen], pos: [f32; 3]) -> Option<&VehicleSeen> {
    let d = |o: &VehicleSeen| flat(o.pos, [pos[0], pos[2]]);
    // (by its size, not its class: the Hornet is anchored, and what cannot sail is no `Ship` to the simulation)
    ships.iter().filter(|o| !o.class.flies() && o.radius > DECK_SHIP_M && d(o) < o.radius + DECK_PAST_M).max_by(|a, b| a.radius.total_cmp(&b.radius).then(d(b).total_cmp(&d(a))))
}

/// Whether the wheel is doing its work, though the nose is still swinging away from a heading it is `e` degrees off: it turned `turn`
/// degrees since the last look, clearly less than the `last` before that. A plane that swings past the heading it turned to goes on for a
/// second; taken for a wheel that turns the other way, it was steered further round (Wake's Corsairs, until they stuck, in every round).
pub(super) fn steadies(e: f32, turn: f32, last: f32) -> bool {
    (turn - last) * e.signum() > STEADIES_DEG
}

impl Pilot {
    /// On the ground (or a deck), the run to take off. Returns whether it is advisable to jump (stuck for a while).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn taxi(&mut self, v: &BotView, i: &Inside, axes: &mut Vec<(usize, f32)>, maps: &Arc<Maps>, a: &Attitude) -> bool {
        let Attitude { pos, vel, s, f, pit, kind, dpit, drol, below, .. } = *a;
        // the runway: wherever you can run without crashing, as close as possible to where it is looking
        // (a craft that lifts off by itself does not come here with bots: [`Pilot::vtol_takeoff`]; a run out of a hangar does not
        // work: from GC_Hoth's every way out is shut within 40-95 m at the belly's height and the run needs ~45 m to rotate)
        let eye = [pos[0], pos[1] + 2.0, pos[2]];
        let again = self.short_run.is_some_and(|p| flat(p, [pos[0], pos[2]]) > RUN_LOOK_M && s < RUN_LOOK_SPEED);
        // (looked at once a second while it waits for the plane in its way)
        if self.runway.is_none() && self.wait_look.is_some_and(|t| v.time < t) {
            axes.retain(|x| x.0 != axis::THROTTLE);
            axes.push((axis::THROTTLE, 0.0));
            return false;
        }
        if self.runway.is_none() || again {
            let (c, sn) = (f[2] / f[0].hypot(f[2]).max(1e-3), f[0] / f[0].hypot(f[2]).max(1e-3));
            let seen_ones = v.vehicles();
            let maps = maps.clone();
            // on a deck the map says nothing: what is below is not where it goes
            let under_cover_now = pos[1] - below > 5.0;
            let grid = if under_cover_now { None } else { maps.tank(v) };
            // the metres that can be run in that direction without crashing (`gone`: once the other aircraft standing about have left)
            let free = |g: f32, gone: bool| -> f32 {
                let (gs, gc) = g.to_radians().sin_cos();
                let dir = [sn * gc + c * gs, c * gc - sn * gs];
                let side_ = [dir[1], -dir[0]];
                let mut l = RUNWAY_LENGTH;
                if let Some(m) = grid {
                    let mut t = 12.0;
                    while t < RUNWAY_LENGTH {
                        let mut with_nothing = true;
                        for w in [-4.0f32, 0.0, 4.0] {
                            let (x, z) = (pos[0] + dir[0] * t + side_[0] * w, pos[2] + dir[1] * t + side_[1] * w);
                            // (what is under water is blocked on the map, but you fly over it)
                            with_nothing &= m.clear(x, z) || Pilot::ground(v, x, z) < pos[1] - 6.0;
                        }
                        if !with_nothing {
                            l = t;
                            break;
                        }
                        t += 4.0;
                    }
                }
                // (what the map does not say, the view does; also to the sides, which the wings take up)
                // (on a deck it leaves straight ahead, and to the sides is the ship itself)
                let wides: &[f32] = if under_cover_now { &[0.0] } else { &[0.0, -WING_SPAN, WING_SPAN] };
                for &w in wides {
                    let a = [eye[0] + side_[0] * w, eye[1], eye[2] + side_[1] * w];
                    if self.reads_run && !under_cover_now {
                        // (along the ground: over a level line, the rise of a metre or two at the end of the Philippines' airfield was a
                        // wall 40 m off, and the fighter swerved 30° off the strip and went over the shore too slow, every time)
                        let (mut from, mut t) = (a, 0.0);
                        while t < l {
                            t += RUN_STEP_M;
                            let (x, z) = (a[0] + dir[0] * t, a[2] + dir[1] * t);
                            let to = [x, (Pilot::ground(v, x, z) + 2.0).max(from[1] - RUN_FALL * RUN_STEP_M), z];
                            if to[1] - from[1] > RUN_RISE * RUN_STEP_M || v.hidden(from, to) {
                                l = l.min((t - RUN_STEP_M).max(1.0));
                                break;
                            }
                            from = to;
                        }
                    } else if v.hidden(a, [a[0] + dir[0] * l, a[1], a[2] + dir[1] * l]) {
                        l = l.min(40.0);
                    }
                }
                // neither the map nor other vehicles in between (parked ones are not reported by `hidden`)
                for o in &seen_ones {
                    let a = [o.pos[0] - pos[0], o.pos[2] - pos[2]];
                    let t = a[0] * dir[0] + a[1] * dir[1];
                    if o.vehicle != i.vehicle && !(gone && o.class.flies()) && o.radius < 25.0 && (6.0..l).contains(&t) && (a[0] * dir[1] - a[1] * dir[0]).abs() < 4.0 + 0.5 * o.radius.min(15.0) && (o.pos[1] - pos[1]).abs() < 8.0 {
                        l = t;
                    }
                }
                l
            };
            let candidates = [0.0f32, 15.0, -15.0, 30.0, -30.0, 45.0, -45.0, 60.0, -60.0, 90.0, -90.0, 120.0, -120.0, 150.0, -150.0, 180.0];
            // on a ship's deck, down a lane along the ship: a plane parked askew that ran off along its own nose went over the side short of
            // flying speed (the Hornet's SBD on Coral_sea, nose 15° off the deck's line: every one of them into the sea at the same spot,
            // with its two aboard), and one that ran parallel to the ship from where it stands, 7 m off the middle, hit the tower
            if self.reads_run && under_cover_now {
                self.lane = deck_under(&seen_ones, pos).and_then(|o| {
                    let d = v.vehicle_heading(o.vehicle)?;
                    let askew = angle_between(f, d).abs();
                    let end = if askew > 90.0 { -1.0 } else { 1.0 };
                    if askew > DECK_ASKEW && askew < 180.0 - DECK_ASKEW {
                        return None;
                    }
                    // (running to the stern, the ship's left is on its right)
                    let lane = -DECK_LANE_M * end;
                    Some((o.vehicle, end, lane))
                });
            }
            let (enough, turn_m) = if self.reads_run && !under_cover_now { (RUN_ENOUGH_M, RUN_TURN_M) } else { (RUNWAY_LENGTH, 0.0) };
            let candidates = if again { (1..=14).map(|k| if k % 2 == 0 { -2.5 } else { 2.5 } * (k + k % 2) as f32).collect() } else { candidates.to_vec() };
            let mut best = (candidates[0], f32::MIN);
            if again && let Some(r) = self.runway {
                // (the one it is on, worth a little more than it is)
                let g = angle_between(f, r);
                best = (g, free(g, false) + RUN_BETTER_M);
            }
            for &g in &candidates {
                let l = free(g, false);
                if trace_air() {
                    eprintln!("  run {g:.0}°: {l:.0} m");
                }
                if l >= enough {
                    best = (g, l);
                    break;
                }
                if l - turn_m * g.abs() > best.1 - turn_m * best.0.abs() + 1.0 {
                    best = (g, l);
                }
            }
            // only another aircraft in its way: it lets that one go first. Turning to go round it, its wing met it (Battleaxe's second Bf 109,
            // twice a round), and off on a short run beside it, it met what stands there (Wake's first bomber, every round)
            if self.reads_run && !under_cover_now && !again && best.1 < enough {
                let since = *self.wait_since.get_or_insert(v.time);
                let clear = |g: &f32| free(*g, true) >= enough.min(best.1 + RUN_WAIT_BETTER_M);
                if v.time - since < RUN_WAIT_S && candidates.iter().any(clear) {
                    self.wait_look = Some(v.time + 1.0);
                    axes.retain(|x| x.0 != axis::THROTTLE);
                    axes.push((axis::THROTTLE, 0.0));
                    if trace_air() {
                        eprintln!("runway t={:.0} {} waits: {:.0} m free at best", v.time, v.me.player, best.1);
                    }
                    return false;
                }
                // (it did not go: this one leaves it at that, unless the run it has is long enough to be flying)
                if v.time - since >= RUN_WAIT_S && best.1 < RUN_LEAST_M {
                    self.wait_look = Some(v.time + 1.0);
                    return true;
                }
            }
            self.short_run = (self.reads_run && !under_cover_now && best.1 < enough).then_some(pos);
            let (gs, gc) = best.0.to_radians().sin_cos();
            self.runway = Some([sn * gc + c * gs, c * gc - sn * gs]);
            // (a new heading is a new error: compared with the old one's, the wheel looked reversed and it steered away)
            self.wheel = None;
            if trace_air() {
                eprintln!("runway t={:.0} {} {} at {:?}: {:.0}° off its nose, {:.0} m free{}", v.time, v.me.player, i.template, pos.map(|x| x as i32), best.0, best.1, self.lane.map_or(String::new(), |l| format!(", down a deck's lane {:.0} m off its middle", l.2)));
            }
        }
        // (the lane is the ship's, which may be under way: what it rolls at is over the deck)
        let mut roll = s;
        if let Some((ship, end, lane)) = self.lane
            && let (Some(o), Some(d)) = (v.vehicle(ship), v.vehicle_heading(ship))
        {
            roll = dist3(vel, o.velocity);
            // one at a time: two that started together met where their lanes came together
            let busy = || {
                v.vehicles().iter().any(|p| {
                    let (t, _) = along_deck(pos, d, end, p.pos);
                    p.class.flies() && p.vehicle != i.vehicle && !p.driver_free && !p.kept && (p.pos[1] - pos[1]).abs() < 8.0 && flat(p.pos, [o.pos[0], o.pos[2]]) < o.radius + DECK_PAST_M && (dist3(p.velocity, o.velocity) > 2.0 || t > 0.0)
                })
            };
            if roll < 2.0 && v.time - *self.lane_since.get_or_insert(v.time) < DECK_WAIT_S && busy() {
                axes.retain(|x| x.0 != axis::THROTTLE);
                axes.push((axis::THROTTLE, 0.0));
                return false;
            }
            let (_, off) = along_deck(o.pos, d, end, pos);
            let (d, back) = ([d[0] * end, d[1] * end], lane - off);
            let to = [d[0] * DECK_LEAD_M + d[1] * back, d[1] * DECK_LEAD_M - d[0] * back];
            let l = to[0].hypot(to[1]);
            self.runway = Some([to[0] / l, to[1] / l]);
        }
        let runway = self.runway.unwrap_or([f[0], f[2]]);
        let e = angle_between(f, runway);
        if trace_air() && v.time.fract() < v.dt as f64 {
            eprintln!("run t={:.0} {} at {:.0},{:.1},{:.0} v {s:.0} {e:.0}° off the runway, pitch {pit:.0}, {:.0} m over what is below", v.time, v.me.player, pos[0], pos[1], pos[2], pos[1] - below);
        }
        // (some tail wheels turn the opposite way to the rudder: it watches what it does and corrects)
        if v.time >= self.look_wheel {
            let (nose, last) = self.nose_turn.unwrap_or((f, 0.0));
            let turn = angle_between(nose, [f[0], f[2]]);
            self.nose_turn = Some((f, turn));
            if let Some((t, before)) = self.wheel
                && v.time > t
                && roll > 2.0
                && e.abs() > before.abs() + 0.5
                && e.abs() > 3.0
                && !(self.reads_run && steadies(e, turn, last))
            {
                self.wheel_sign = -self.wheel_sign;
            }
            self.wheel = Some((v.time, e));
            self.look_wheel = v.time + 0.5;
        }
        let sign = if roll < 20.0 { self.wheel_sign } else { 1.0 };
        // (easing off as the nose comes round, or it swings past, and back, wider each time: Wake's Corsairs wove into a house at 28 m/s; the plain bot does not)
        let rate = self.last_nose.replace(f).map_or(0.0, |n| angle_between(n, [f[0], f[2]]) / v.dt as f32);
        let ease = if self.reads_run { RUN_EASE_S * rate } else { 0.0 };
        axes.push((axis::YAW, sign * ((e - ease) / 15.0).clamp(-1.0, 1.0)));
        // with something ahead it does not manage to take off: better to brake to turn
        if e.abs() > 25.0 {
            axes.retain(|x| x.0 != axis::THROTTLE);
            axes.push((axis::THROTTLE, if roll > 8.0 { 0.0 } else { 0.5 }));
        }
        // an obstacle or a dead end: after a while it gives up
        if roll < 2.0 {
            let since = *self.stopped_since.get_or_insert(v.time);
            if v.time - since > 25.0 {
                return true;
            }
        } else {
            self.stopped_since = None;
        }
        let ahead_obstacle = s > 12.0 && v.hidden(eye, [eye[0] + vel[0] * 2.5, eye[1] + vel[1] * 2.5, eye[2] + vel[2] * 2.5]);
        let throws = s > V_ROTATE || (ahead_obstacle && s > V_LOST);
        let cab = if throws { 0.08 * ((if ahead_obstacle { 25.0 } else { 15.0 }) - pit) - 0.03 * dpit } else { 0.0 };
        axes.push((PITCH, PITCH_SIGN * cab.clamp(-1.0, 1.0)));
        axes.push((BANK, (0.03 * kind + 0.01 * drol).clamp(-1.0, 1.0)));
        return false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Swinging past the heading (the turns of Wake's Corsair, by the half second) is not a wheel that turns the other way.
    #[test]
    fn a_swing_that_slows_down_is_no_reversed_wheel() {
        assert!(steadies(-9.3, 6.8, 10.7) && steadies(9.3, -6.8, -10.7));
        // from a stand, or as fast as before, or faster: it is the wheel
        assert!(!steadies(-9.3, 6.8, 0.0) && !steadies(-9.3, 6.8, 6.8) && !steadies(9.3, -10.7, -6.8));
    }

    /// Between a carrier and the destroyer beside it, nearer by its middle, it is the carrier; between two carriers, the nearer one.
    #[test]
    fn it_stands_on_the_carrier_not_on_its_escort() {
        let ship = |vehicle: usize, x: f32, radius: f32| VehicleSeen { vehicle, template: String::new(), class: crate::bot_api::VehicleClass::Ship, pos: [x, 20.0, 0.0], team: 1, driver_free: true, kept: false, seats: 1, velocity: [0.0; 3], health: 1.0, radius, free_to_ride: false, fixed: false, floats: true, free_seats: Vec::new() };
        let at = |ships: &[VehicleSeen]| deck_under(ships, [100.0, 34.0, 0.0]).map(|o| o.vehicle);
        assert_eq!(at(&[ship(1, 64.0, 80.0), ship(2, 140.0, 141.0)]), Some(2));
        assert_eq!(at(&[ship(1, 300.0, 158.0), ship(2, 140.0, 158.0)]), Some(2));
        assert_eq!(at(&[ship(1, 100.0, 12.0)]), None, "a boat has no deck");
    }

    /// Along a ship heading +x, its right is -z; running to its stern, both turn round.
    #[test]
    fn a_deck_has_a_length_and_a_side() {
        let (ship, p) = ([100.0, 0.0, 50.0], [70.0, 20.0, 43.0]);
        assert_eq!(along_deck(ship, [1.0, 0.0], 1.0, p), (-30.0, 7.0));
        assert_eq!(along_deck(ship, [1.0, 0.0], -1.0, p), (30.0, -7.0));
    }
}
