//! The camera's shake when a mounted gun fires: the weapon's `setFireCameraShakeAnimationState` names a state of the
//! `AnimationStateMachine` (`FireMachineGunShake`) whose `setCameraShake*` say how it moves. On screen only: the simulation's aim
//! does not move with it.
use super::*;
use bytefield_con::templates::TemplateDb;

/// One movement: how far, and how fast.
type Wave = [f32; 2];

/// A state's shake (its layer 0): the turns, in degrees, and how long after a shot it lasts.
// `setCameraShake<What> <layer> <size> <speed>` is size x sin(speed x time), in degrees and radians per second. Level 2: measured in
// 57 frames of a video of the original, a mounted MG42 at Omaha Beach firing with the gun held still. The view turns by up to 0.43 of the
// 0.5 of roll and as far as 0.25 of pitch and yaw go on its screen; it jumps nearly from end to end between frames 1/30 s
// apart, which rules out degrees per second; and the three turns go together as those speeds have them (0.09 off, against 0.15 when
// shuffled). The frame of a burst's first flash is still and the next is not: the time runs from the first shot. In a long burst the
// frames of the later flashes are not still, so a shot does not start it again. It is over within 0.1 s of the last flash.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Shake {
    roll: Wave,
    pitch: Wave,
    yaw: Wave,
    lasts: f32,
}

impl Shake {
    /// The shake of the state `name`, when some script gives it one.
    pub(super) fn of(db: &TemplateDb, name: &str) -> Option<Shake> {
        let (mut s, mut here, mut found) = (Shake::default(), false, false);
        for c in &db.globals {
            let command = c.command.to_ascii_lowercase();
            let Some(method) = command.strip_prefix("animationstatemachine.") else { continue };
            if matches!(method, "createstate" | "setactivestate") {
                here = c.args.first().is_some_and(|a| a.eq_ignore_ascii_case(name));
                continue;
            }
            if !here || c.args.first().is_none_or(|a| a != "0") {
                continue;
            }
            let num = |k: usize| c.args.get(k).and_then(|a| a.trim().parse::<f32>().ok()).unwrap_or(0.0);
            match method {
                "setcamerashakeroll" => s.roll = [num(1), num(2)],
                "setcamerashakepitch" => s.pitch = [num(1), num(2)],
                "setcamerashakeyaw" => s.yaw = [num(1), num(2)],
                "setcamerashaketimetoshake" => s.lasts = num(1),
                _ => continue,
            }
            found = true;
        }
        found.then_some(s)
    }

    /// The turn of the camera `t` seconds after the first shot.
    pub(super) fn turn(&self, t: f64) -> Quat {
        let a = |w: Wave| (w[0] as f64 * (w[1] as f64 * t).sin()).to_radians() as f32;
        Quat::from_euler(EulerRot::YXZ, a(self.yaw), a(self.pitch), a(self.roll))
    }
}

/// The shake of the guns at the player's seat.
#[derive(Default)]
pub(super) struct Shaker {
    /// the vehicle and seat it knows the guns of, and for each its shake and its time to the next shot at the last frame (it only
    /// grows at a shot)
    seat: Option<(usize, usize)>,
    guns: Vec<(usize, Shake, f32)>,
    /// what shakes now, what is left of it and how long it has, s
    now: Option<(Shake, f32, f64)>,
}

impl Shaker {
    /// One frame of `dt` seconds: the turn of the player's camera, if a gun of its seat fired a moment ago.
    pub(super) fn frame(&mut self, g: &Game, dt: f32) -> Option<Quat> {
        let sim = &g.session.sim;
        let p = &sim.players[g.player];
        let seat = p.soldier.filter(|_| p.alive).and_then(|i| Some((sim.vehicles[i].entry.inside?, sim.vehicles[i].entry.position)));
        let Some((k, at)) = seat else {
            *self = Shaker::default();
            return None;
        };
        let v = &sim.vehicles[k];
        if self.seat != seat {
            let shake = |name: &str| {
                let state = sim.world.db.object_template(name)?.get("setfirecamerashakeanimationstate")?.first()?;
                Shake::of(&sim.world.db, state)
            };
            let guns = v.weapons.iter().enumerate().filter(|(_, (part, _))| v.craft.parts[*part].seat == at);
            *self = Shaker { seat, guns: guns.filter_map(|(n, (_, w))| Some((n, shake(&w.template.name)?, w.fire))).collect(), now: None };
        }
        for (n, shake, wait) in &mut self.guns {
            let Some((_, w)) = v.weapons.get(*n) else { continue };
            if shot(wait, w.fire) {
                self.now = Some((*shake, shake.lasts, self.now.map_or(0.0, |n| n.2)));
            }
        }
        let (shake, left, since) = self.now?;
        self.now = (left > dt).then_some((shake, left - dt, since + dt as f64));
        // (not from outside: the original's third person is not known to)
        (!g.third_person).then(|| shake.turn(since))
    }
}

/// Whether a gun fired since the last look at it, `wait` its time to the next shot then and `now` that time now.
fn shot(wait: &mut f32, now: f32) -> bool {
    std::mem::replace(wait, now) < now
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_gun_shakes_the_camera_for_a_moment() {
        struct Mem;
        impl bytefield_con::ScriptFs for Mem {
            fn read(&self, _: &str) -> Option<Vec<u8>> {
                Some(b"AnimationStateMachine.createState Other\nAnimationStateMachine.setCameraShakeRoll 0 9 9\nAnimationStateMachine.createState GunShake\nAnimationStateMachine.setCameraShakeTimeToShake 0 0.1\nAnimationStateMachine.setCameraShakeRoll 0 0.5 800.0\nAnimationStateMachine.setCameraShakeYaw 0 0.25 700.0\nAnimationStateMachine.setCameraShakeYaw 1 5 5\nAnimationStateMachine.createState Still\n".to_vec())
            }
        }
        let mut it = bytefield_con::Interpreter::new(&Mem, Default::default());
        it.run_file("init.con", &[]);
        let s = Shake::of(&it.host, "gunshake").expect("its state");
        assert_eq!(s, Shake { roll: [0.5, 800.0], pitch: [0.0, 0.0], yaw: [0.25, 700.0], lasts: 0.1 });
        assert_eq!(Shake::of(&it.host, "Still"), None);
        // small, never still for long, and nothing at its start
        assert!(s.turn(0.0).angle_between(Quat::IDENTITY) < 1e-4);
        let turns: Vec<f32> = (1..120).map(|k| s.turn(k as f64 / 60.0).angle_between(Quat::IDENTITY).to_degrees()).collect();
        assert!(turns.iter().all(|a| *a <= 0.76) && turns.iter().any(|a| *a > 0.4), "{turns:?}");
        // a shot is when the time to the next one grows
        let mut wait = 0.0;
        assert_eq!([0.0, 0.1, 0.07, 0.03, 0.1].map(|now| shot(&mut wait, now)), [false, true, false, false, true]);
    }
}
