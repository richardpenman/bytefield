//! The player is hit: the whole screen, the HUD too, is red for an instant, the more the worse the hit.
//!
//! Measured on a player's video of the original (archive.org, `youtube-fKqDXtSa16g`), level 2: pure red over everything for two
//! pictures of the video's 30 a second, as opaque as the share of the health that was lost: 0.31 for 0.28 (93.7 s), 0.37 for 0.37
//! (201.8 s), and 0.7 for a death in full health (163 s), taken as the most. `Game.setPlayerHitFlashTime 2` (`Game/Init/Menu.con`) fits
//! that as a number of frames. `menu/InGame` has eight red arrows for where a hit comes from (`HitFromDir`) as well: at none of those
//! three does the original show one, so there are none here.
// HYPOTHESIS: whatever takes health away does it (a fall, drowning): only shots and explosions were seen.

use bevy::prelude::*;

use crate::play::Game;

/// How long it lasts, s: two frames of 30 a second (and one picture at least, however slow they come).
const LASTS_S: f64 = 2.0 / 30.0;
/// The most opaque it gets.
const MOST: f32 = 0.7;

#[derive(Component)]
struct Flash;

/// The health of the player's soldier as it was seen last (the soldier, and its share), and the flash there is: since when, how opaque.
#[derive(Default)]
struct State {
    health: Option<(usize, f32)>,
    flash: Option<(f64, f32)>,
}

pub struct HitFlashPlugin;

impl Plugin for HitFlashPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (setup.run_if(resource_added::<Game>), update.run_if(resource_exists::<Game>)).chain());
    }
}

fn setup(mut commands: Commands) {
    // (over the spawn screen, under the menu; a plain node lets the clicks through)
    let all = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    commands.spawn((all, BackgroundColor(Color::NONE), GlobalZIndex(12), Flash));
}

/// The share of its health a soldier lost from one look to the next: `now` is `None` when it is dead or gone. Another soldier (it
/// spawned again) lost nothing.
fn lost(before: Option<(usize, f32)>, now: Option<(usize, f32)>) -> f32 {
    match (before, now) {
        (Some((a, was)), Some((b, is))) if a == b => (was - is).max(0.0),
        (Some((_, was)), None) => was,
        _ => 0.0,
    }
}

fn update(g: Res<Game>, mut s: Local<State>, mut flash: Query<&mut BackgroundColor, With<Flash>>) {
    if g.is_added() {
        *s = State::default();
    }
    let sim = &g.session.sim;
    let time = sim.clock.time;
    let p = &sim.players[g.player];
    let now = p.soldier.filter(|_| p.alive).and_then(|i| sim.vehicles[i].armor.as_ref().map(|a| (i, (a.hp / a.max_hp).clamp(0.0, 1.0))));
    let share = lost(s.health, now);
    s.health = now;
    if share > 0.0 {
        s.flash = Some((time, share.min(MOST)));
    }
    s.flash = s.flash.filter(|f| time - f.0 < LASTS_S - 1e-6);
    let want = s.flash.map_or(Color::NONE, |f| Color::srgba(1.0, 0.0, 0.0, f.1));
    for mut c in flash.iter_mut() {
        if c.0 != want {
            c.0 = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_as_strong_as_the_hit() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
        assert!(near(lost(Some((3, 1.0)), Some((3, 0.72))), 0.28));
        assert!(near(lost(Some((3, 0.4)), None), 0.4), "killed by it");
        assert!(near(lost(Some((3, 0.5)), Some((3, 0.8))), 0.0), "healed");
        assert!(near(lost(None, Some((3, 1.0))), 0.0), "spawned");
        assert!(near(lost(Some((3, 1.0)), Some((9, 0.5))), 0.0), "another soldier");
        assert!(near(lost(None, None), 0.0), "dead since long ago");
    }
}
