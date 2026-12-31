//! Where a hit on the player comes from: the original's red arrow at the edge of the screen (`ingame_hit_indicator_64x128.tga`), one
//! of eight, for the front, the back, the sides and between.
//!
//! The arrows' places, sizes and turns are data, the nodes of `HitFromDir/HitFromDir` in `menu/InGame` (`menu.rfa`), numbered 1 to 8
//! clockwise from the front: level 1. That the arrow points at whoever fired is level 2, from the variable's name and that order.
// HYPOTHESIS: how long it lasts. The data has `HitFromDir/HitFromDirAlpha`, which the client fills, and `Game.setPlayerHitFlashTime` (2)
// in `Game/Init/Menu.con`, which nothing else explains; here it fades evenly over that time.
// HYPOTHESIS: a hit on the vehicle the player is in shows it too.
// TODO: a player on a server sees none: the server does not send the hits (nor does the soldier's voice hear them).

use bevy::prelude::*;
use bevy::ui::UiTransform;

use crate::assets::{Cache, to_bevy};
use crate::gauges::K;
use crate::play::Game;

const PICTURE: &str = "menu/Texture/ingame_hit_indicator_64x128";
/// Without `setPlayerHitFlashTime`, s.
const FLASH_S: f64 = 2.0;
/// The share of the picture's own opacity at its strongest.
const ALPHA: f32 = 0.5;

/// Each arrow, from the front clockwise: left, top, width and height on the original's 800×600 screen, and its turn, radians
/// counterclockwise (the picture points left).
const ARROWS: [([f32; 4], f32); 8] = [
    ([300.0, 30.0, 64.0, 128.0], -1.57),
    ([539.0, -174.0, 175.0, 500.0], 3.9),
    ([621.0, -7.0, 175.0, 500.0], -3.14),
    ([646.0, 142.0, 175.0, 500.0], 2.5),
    ([401.0, 238.0, 175.0, 500.0], 1.57),
    ([90.0, 279.0, 175.0, 500.0], 0.8),
    ([-3.0, 81.0, 175.0, 500.0], 0.0),
    ([-24.0, -70.0, 175.0, 500.0], -0.8),
];

#[derive(Component)]
struct Arrow(usize);

/// The last hit whose shooter is known.
#[derive(Default)]
struct Hit {
    /// the arrow, and when (the simulation's clock)
    now: Option<(usize, f64)>,
    seen: usize,
}

pub struct HitFromPlugin;

impl Plugin for HitFromPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (setup.run_if(resource_added::<Game>), update.run_if(resource_exists::<Game>)).chain());
    }
}

fn setup(mut commands: Commands, g: Res<Game>, mut cache: ResMut<Cache>, mut images: ResMut<Assets<Image>>) {
    let Some(picture) = cache.texture(&g.session.sim.world.vfs, PICTURE, &mut images) else { return };
    for (k, &([x, y, w, h], turn)) in ARROWS.iter().enumerate() {
        // (its middle at the same share of a wider screen, so that it stays at the edge)
        let node = Node {
            position_type: PositionType::Absolute,
            left: Val::Percent((x + w / 2.0) / 8.0),
            top: Val::Percent((y + h / 2.0) / 6.0),
            width: Val::Px(w * K),
            height: Val::Px(h * K),
            margin: UiRect { left: Val::Px(-w * K / 2.0), top: Val::Px(-h * K / 2.0), ..default() },
            ..default()
        };
        // (`UiTransform` turns clockwise)
        commands.spawn((node, ImageNode::new(picture.clone()), UiTransform { rotation: Rot2::radians(-turn), ..default() }, GlobalZIndex(-1), Visibility::Hidden, Arrow(k)));
    }
}

/// Which arrow points at what is `to` away from an eye that looks along `ahead` with `right` at its right hand (Bevy's axes): the
/// nearest of the eight, clockwise from the front.
fn arrow(to: Vec3, ahead: Vec3, right: Vec3) -> usize {
    // (looking straight down, `ahead` has no share on the ground: the right hand always does)
    let front = Vec3::Y.cross(right);
    let front = if front.dot(ahead) < -0.01 { -front } else { front };
    let turn = to.dot(right).atan2(to.dot(front));
    (turn / std::f32::consts::FRAC_PI_4).round().rem_euclid(8.0) as usize
}

fn update(g: Res<Game>, eye: Query<&Transform, With<crate::level::WorldCamera>>, mut hit: Local<Hit>, mut arrows: Query<(&Arrow, &mut ImageNode, &mut Visibility)>) {
    if g.is_added() {
        *hit = Hit { now: None, seen: 0 };
    }
    let sim = &g.session.sim;
    let time = sim.clock.time;
    let body = sim.players[g.player].soldier.filter(|_| sim.players[g.player].alive);
    let inside = body.and_then(|i| sim.vehicles[i].entry.inside);
    for e in bytefield_sim::log_since(&sim.journal.damage_log, sim.journal.log_base.damage, &mut hit.seen) {
        let mine = |v: usize| Some(v) == body || Some(v) == inside;
        let Some(by) = e.by.filter(|&b| mine(e.vehicle) && !mine(b) && e.amount > 0.0) else { continue };
        let (Some(from), Ok(eye)) = (sim.vehicles.get(by), eye.single()) else { continue };
        let to = to_bevy(from.craft.body.pos) - to_bevy(sim.vehicles[e.vehicle].craft.body.pos);
        hit.now = Some((arrow(to, *eye.forward(), *eye.right()), time));
    }
    let lasts = sim.world.db.globals.iter().rev().find(|c| c.command.eq_ignore_ascii_case("Game.setPlayerHitFlashTime")).and_then(|c| c.args.first()?.trim().parse().ok()).unwrap_or(FLASH_S);
    let shown = hit.now.filter(|_| body.is_some()).map(|(k, at)| (k, 1.0 - ((time - at) / lasts) as f32)).filter(|s| s.1 > 0.0);
    for (a, mut image, mut visible) in arrows.iter_mut() {
        let left = shown.filter(|s| s.0 == a.0).map(|s| s.1);
        let want = if left.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        if *visible != want {
            *visible = want;
        }
        if let Some(left) = left {
            image.color = Color::srgba(1.0, 0.0, 0.0, ALPHA * left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_points_at_who_fired() {
        // looking north (−z in Bevy), east at the right hand
        let of = |to: [f32; 3]| arrow(Vec3::from(to), Vec3::NEG_Z, Vec3::X);
        assert_eq!(of([0.0, 0.0, -50.0]), 0, "ahead");
        assert_eq!(of([50.0, 3.0, -50.0]), 1);
        assert_eq!(of([50.0, 0.0, 0.0]), 2, "at the right");
        assert_eq!(of([0.0, 0.0, 50.0]), 4, "behind");
        assert_eq!(of([-50.0, 0.0, 0.0]), 6, "at the left");
        assert_eq!(of([-50.0, 0.0, -50.0]), 7);
        // a little to the left of ahead is still ahead
        assert_eq!(of([-5.0, 0.0, -50.0]), 0);
        // looking at the ground, the same
        assert_eq!(arrow(Vec3::new(50.0, 0.0, 0.0), Vec3::NEG_Y, Vec3::X), 2);
    }

    /// Each arrow lies on its own side of the screen's middle and, turned, points that way.
    #[test]
    fn the_arrows_lie_where_they_point() {
        for (k, &([x, y, w, h], turn)) in ARROWS.iter().enumerate() {
            let out = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2);
            let at = Vec2::new(x + w / 2.0 - 400.0, y + h / 2.0 - 300.0).normalize();
            assert!(at.dot(out) > 0.7, "arrow {k} lies at {at}, not {out}");
            // (the picture points left; counterclockwise, on a screen whose y goes down)
            let points = Vec2::from_angle(std::f32::consts::PI - turn);
            assert!(points.dot(out) > 0.98, "arrow {k} points at {points}, not {out}");
        }
    }
}
