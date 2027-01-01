//! The player's own hits: four short white dashes around the cross, between its arms, that come at once and fade away.
//!
//! The original has had them since its patch 1.2 ("crosshairs blink with a small dot in the crosshair and additional cross-lines when
//! the server registers a successful hit", its notes). Their places, size, colour and fading are measured on a player's video of the
//! original in 1080p (archive.org, `youtube-CL_hD0WilSA`, 105.1 s and 118 s), scaled by the arms of the cross beside them: level 2. The
//! cross's own dot is the same before, during and after.
// HYPOTHESIS: they fade evenly over one second. In the video they are strong at once, half gone after half a second and last seen after
// some 0.8 s; the node's colour effect in `menu/InGame` is multiplied by a variable called `CrossHair/HitIndicationTime`, 1 at first.
// HYPOTHESIS: a hit on anything that takes damage shows them, a friend or an empty vehicle too; and with every kind of cross.
// TODO: a player on a server sees none: the server does not send the hits.

use bevy::prelude::*;
use bevy::ui::UiTransform;

use crate::play::Game;

/// How long they take to fade, s.
const FADE_S: f64 = 1.0;
/// From the cross's middle to a dash's, along each axis, and a dash's length and thickness, in the cross's pixels.
const OFF: f32 = 13.5;
const LONG: f32 = 5.0;
const THICK: f32 = 1.5;

#[derive(Component)]
pub struct Dash;

/// The dashes, children of the cross (whose dot goes from 0 to 2: its middle is at 1).
pub fn dashes() -> [impl Bundle; 4] {
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y): (f32, f32)| {
        let node = Node {
            position_type: PositionType::Absolute,
            left: Val::Px(1.0 + x * OFF - LONG / 2.0),
            top: Val::Px(1.0 + y * OFF - THICK / 2.0),
            width: Val::Px(LONG),
            height: Val::Px(THICK),
            ..default()
        };
        // (each points at the middle)
        let turn = Rot2::radians(x * y * std::f32::consts::FRAC_PI_4);
        (node, UiTransform { rotation: turn, ..default() }, BackgroundColor(Color::NONE), Dash)
    })
}

/// How strong they are `since` the last hit, 0 to 1.
fn strength(since: f64) -> f32 {
    (1.0 - since / FADE_S).clamp(0.0, 1.0) as f32
}

/// Whether what `by` did to `victim` is a hit of the player's, whose soldier and vehicle are `mine`.
pub fn hits(by: Option<usize>, victim: usize, amount: f32, mine: [Option<usize>; 2]) -> bool {
    amount > 0.0 && by.is_some() && mine.contains(&by) && !mine.contains(&Some(victim))
}

pub struct HitMarkPlugin;

impl Plugin for HitMarkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, update.run_if(resource_exists::<Game>));
    }
}

/// The last hit, and how much of the log was read.
#[derive(Default)]
struct Last {
    at: Option<f64>,
    seen: usize,
}

fn update(g: Res<Game>, mut last: Local<Last>, mut dashes: Query<&mut BackgroundColor, With<Dash>>) {
    if g.is_added() {
        *last = Last::default();
    }
    let sim = &g.session.sim;
    let body = sim.players[g.player].soldier;
    let mine = [body, body.and_then(|i| sim.vehicles[i].entry.inside)];
    for e in bytefield_sim::log_since(&sim.journal.damage_log, sim.journal.log_base.damage, &mut last.seen) {
        if hits(e.by, e.vehicle, e.amount, mine) {
            last.at = Some(sim.clock.time);
        }
    }
    let want = Color::WHITE.with_alpha(last.at.map_or(0.0, |at| strength(sim.clock.time - at)));
    for mut c in dashes.iter_mut() {
        if c.0 != want {
            c.0 = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_players_own_hits_show() {
        let (soldier, tank) = (Some(3), Some(8));
        assert!(hits(Some(3), 5, 10.0, [soldier, None]));
        assert!(hits(Some(8), 5, 10.0, [soldier, tank]), "with its vehicle's gun");
        assert!(!hits(Some(4), 5, 10.0, [soldier, None]), "another's");
        assert!(!hits(None, 5, 10.0, [soldier, None]), "nobody's, on foot");
        assert!(!hits(Some(3), 3, 10.0, [soldier, None]), "itself");
        assert!(!hits(Some(3), 8, 10.0, [soldier, tank]), "its own vehicle");
        assert!(!hits(Some(3), 5, 0.0, [soldier, None]), "no damage");
    }

    #[test]
    fn they_come_at_once_and_fade() {
        assert_eq!(strength(0.0), 1.0);
        assert_eq!(strength(0.5), 0.5);
        assert_eq!(strength(5.0), 0.0);
    }
}
