//! The players' names in the world, in brackets at their place on the screen: one's own side's in blue for everybody near, an
//! enemy's in red while the player looks at him or at the vehicle he is in.
//!
//! How it was found out: the distances are the game's `ServerSettings.con`'s (`ServerNameTagDistance` 50 and
//! `ServerNameTagDistanceScope` 300) and the vehicles' offsets their `NameTagOffset`. The rest is from players' videos of the original
//! on archive.org, level 2: `youtube-jtF4-NPaHDE` has a teammate's name over his head and a Tiger's on its turret, both at once (83 s),
//! and an enemy close by but off the cross without one (73 to 75 s); `youtube-IKQCLYHPv0s` an enemy ship's captain's through the
//! periscope until he dies (130 to 133 s); `youtube-7y0eW_gkLxk` teammates' over the walls they stand behind (150 and 180 s).

use bevy::prelude::*;
use bytefield_sim::damage::{server_settings, server_settings_file};
use bytefield_sim::projectile::Projectile;

use crate::assets::to_bevy;
use crate::bmfont::BmText;
use crate::gauges::K;
use crate::play::{Game, PlayCamera};

/// How far the names are seen, m, and how far through a scope or a periscope.
// TODO: a server's own, which its snapshots do not carry: here it is this computer's file.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    near: f32,
    scope: f32,
}

impl Default for Reach {
    /// The game's `ServerSettings.con`.
    fn default() -> Self {
        Reach { near: 50.0, scope: 300.0 }
    }
}

impl Reach {
    pub fn of(game: &std::path::Path, mod_name: &str) -> Reach {
        server_settings_file(game, mod_name).map_or_else(Reach::default, |t| Reach::from_con(&t))
    }

    fn from_con(text: &str) -> Reach {
        let mut r = Reach::default();
        for (name, v) in server_settings(text) {
            let slot = match name.as_str() {
                "servernametagdistance" => &mut r.near,
                "servernametagdistancescope" => &mut r.scope,
                _ => continue,
            };
            if let Ok(v) = v.parse::<f32>() {
                *slot = v.max(0.0);
            }
        }
        r
    }
}

/// How high over a player's place the name is, m: over a soldier's head by 0.7 m, and on the roof of the Tiger's turret.
// HYPOTHESIS: the same on foot and in any vehicle, before its `NameTagOffset`.
const UP: f32 = 1.5;
/// How long an enemy's name stays once the cross has left him, s (the Tiger's was there with the cross on the ground before it).
// HYPOTHESIS: the time.
const STAYS: f64 = 1.0;
/// Names at once: more than there are players near.
const MOST: usize = 64;
/// The width a name is centred in and its height (800×600).
const BOX: [f32; 2] = [300.0, 14.0];

/// Measured on the videos' dark places; the letters have no dark edge, unlike the messages'.
fn color(own: bool) -> Color {
    if own { Color::srgb(0.25, 0.3, 0.95) } else { Color::srgb(0.9, 0.12, 0.15) }
}

#[derive(Component)]
struct Name(usize);

/// The vehicle or soldier the player looked at last, and when.
#[derive(Default)]
struct Looked(Option<(usize, f64)>);

pub struct NamesPlugin;

impl Plugin for NamesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Reach>()
            .add_systems(Update, setup.run_if(resource_added::<Game>))
            // (once the camera is where this frame is seen from)
            .add_systems(PostUpdate, update.before(bevy::ui::UiSystems::Prepare).run_if(resource_exists::<Game>));
    }
}

fn setup(mut commands: Commands) {
    for n in 0..MOST {
        let node = Node { position_type: PositionType::Absolute, width: Val::Px(BOX[0] * K), height: Val::Px(BOX[1] * K), ..default() };
        commands.spawn((node, BmText::new("standard6", color(true), K, BOX[0] * K, Justify::Center, false), GlobalZIndex(-1), Visibility::Hidden, Name(n)));
    }
}

/// Whether a name is shown: `own` side's within `reach`, an enemy's only if `looked` at as well.
fn shown(own: bool, far: f32, reach: f32, looked: bool) -> bool {
    far <= reach && (own || looked)
}

/// Through a periscope: the driver of a submarine, in first person.
fn periscope(g: &Game) -> bool {
    let sim = &g.session.sim;
    let Some(s) = sim.players[g.player].soldier.map(|i| &sim.vehicles[i]) else { return false };
    !g.third_person && s.entry.position == 0 && s.entry.inside.is_some_and(|k| sim.vehicles[k].entry.submarine.is_some())
}

/// A template's `NameTagOffset`, in the vehicle's axes.
fn offset(g: &Game, template: &str) -> [f32; 3] {
    let read = || {
        let text = crate::gauges::arg(g.session.sim.world.db.object_template(template)?, "nametagoffset")?;
        let v: Vec<f32> = text.split('/').filter_map(|x| x.trim().parse().ok()).collect();
        <[f32; 3]>::try_from(v).ok()
    };
    read().unwrap_or_default()
}

fn update(
    g: Res<Game>,
    reach: Res<Reach>,
    mut lexicon: Local<Option<bytefield_formats::lexicon::Lexicon>>,
    cam: Query<(&Camera, &Transform), With<PlayCamera>>,
    mut looked: Local<Looked>,
    mut names: Query<(&Name, &mut Node, &mut BmText, &mut Visibility)>,
) {
    let sim = &g.session.sim;
    if g.is_added() {
        (looked.0, *lexicon) = (None, None);
    }
    let now = sim.clock.time;
    let mut list: Vec<(f32, Vec2, bool, String)> = Vec::new();
    let me = &sim.players[g.player];
    if let (Some(i), Ok((camera, at))) = (me.soldier.filter(|_| !g.dead()), cam.single()) {
        let lex = lexicon.get_or_insert_with(|| crate::lang::load(&sim.world.vfs));
        let scoped = crate::play::zoom(&g).is_some_and(|z| z.scope) || periscope(&g);
        let reach = if scoped { reach.scope } else { reach.near };
        let eye = at.translation;
        let mine = sim.vehicles[i].entry.inside;
        // what is on the cross: a vehicle, or a soldier (one on a seat that shows him is his vehicle)
        let skip: Vec<usize> = match mine {
            Some(k) => sim.vehicles[k].entry.occupants.iter().flatten().copied().chain([k, i]).collect(),
            None => vec![i],
        };
        let sim_v = |v: Vec3| [v.x, v.y, -v.z];
        let hit = Projectile::sight_on(&sim.world.level, sim.obstacles(), &sim.vehicles, sim_v(eye), sim_v(at.forward().as_vec3() * reach), &skip);
        if let Some(k) = hit.and_then(|h| h.1) {
            looked.0 = Some((sim.vehicles[k].entry.inside.unwrap_or(k), now));
        }
        looked.0 = looked.0.filter(|l| now - l.1 <= STAYS);
        for (k, p) in sim.players.iter().enumerate().filter(|(k, p)| *k != g.player && p.alive && (1..=2).contains(&p.team)) {
            let Some(s) = p.soldier.map(|s| &sim.vehicles[s]) else { continue };
            let inside = s.entry.inside;
            // (one's own crew's would be in the way)
            if inside.is_some() && inside == mine {
                continue;
            }
            let on = inside.or(p.soldier);
            let v = inside.map_or(s, |k| &sim.vehicles[k]);
            let pco = inside.and_then(|k| sim.vehicles[k].entry.seats.get(s.entry.position)).map_or([0.0; 3], |x| offset(&g, &x.pco));
            let (b, rows, past) = (&s.craft.body, &v.craft.body.rows, (1.0 - g.alpha) * crate::play::TICK as f32);
            // (between the last two ticks, as it is drawn)
            let place: [f32; 3] = std::array::from_fn(|j| b.pos[j] + (0..3).map(|a| pco[a] * rows[a][j]).sum::<f32>() - v.craft.body.vel[j] * past);
            let place = to_bevy(place) + Vec3::Y * UP;
            let own = p.team == me.team;
            let far = eye.distance(to_bevy(b.pos));
            if !shown(own, far, reach, looked.0.is_some_and(|l| Some(l.0) == on)) {
                continue;
            }
            // (one beside the screen has a place too)
            let on_screen = |p: &Vec2| camera.logical_viewport_rect().is_some_and(|r| r.inflate(BOX[0] * K / 2.0).contains(*p));
            if let Some(px) = camera.world_to_viewport(&GlobalTransform::from(*at), place).ok().filter(on_screen) {
                list.push((far, px, own, format!("[{}]", crate::hud::who(&g, lex, k))));
            }
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    for (n, mut node, mut t, mut v) in names.iter_mut() {
        let Some((_, px, own, text)) = list.get(n.0) else {
            v.set_if_neq(Visibility::Hidden);
            continue;
        };
        v.set_if_neq(Visibility::Inherited);
        // (on whole pixels: between two the letters blur)
        let (left, top) = (Val::Px((px.x - BOX[0] * K / 2.0).round()), Val::Px((px.y - BOX[1] * K / 2.0).round()));
        if node.left != left || node.top != top {
            (node.left, node.top) = (left, top);
        }
        if t.text != *text || t.color != color(*own) {
            (t.text, t.color) = (text.clone(), color(*own));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_s_settings_say_how_far() {
        assert_eq!(Reach::from_con("game.serverName \"x\"\n"), Reach { near: 50.0, scope: 300.0 });
        assert_eq!(Reach::from_con("game.ServerNameTagDistance 80\ngame.setServerNameTagDistanceScope 200\n"), Reach { near: 80.0, scope: 200.0 });
    }

    #[test]
    fn an_enemy_s_name_wants_a_look_at_him() {
        assert!(shown(true, 49.0, 50.0, false), "a teammate near");
        assert!(!shown(true, 51.0, 50.0, true), "a teammate far");
        assert!(!shown(false, 10.0, 50.0, false), "an enemy off the cross");
        assert!(shown(false, 250.0, 300.0, true), "an enemy in the scope");
    }
}
