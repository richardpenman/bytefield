//! The lines of messages on the left, as the original draws them: who killed whom at the top, the round's news under them, then
//! what is said on the radio and in the chat. Each line has its side's small flag (the tickets') and colour; a white bar runs down
//! the left of each block.
//!
//! How it was found out: two videos of the original online, on Omaha Beach and on Kharkov, measured at 640×480; the names of the
//! weapons and the texts are the lexicon's, the colours `Menu.con`'s. Level 2.

use bevy::prelude::*;

use crate::assets::Cache;
use crate::gauges::{K, picture};
use crate::play::Game;

/// The blocks from the top: the kills, the news (flags, objectives), the talk.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Kills,
    News,
    Talk,
}

/// A block's place from the top (800×600), its most lines, and how often its oldest line goes, whatever its age. In the videos the kills
/// go at every fifth second for five minutes on end, and a piece of news alone stays 5 s. The talk goes at no beat that was made out:
/// ten waits of 8 to 22 s, the middle one 12 (HYPOTHESIS). Never more than these lines were seen at once.
struct Block {
    top: f32,
    most: usize,
    every: f64,
}

const BLOCKS: [Block; 3] = [Block { top: 102.0, most: 3, every: 5.0 }, Block { top: 158.0, most: 2, every: 5.0 }, Block { top: 199.0, most: 4, every: 12.0 }];
/// From a line to the next.
const LINE: f32 = 14.0;
const BAR_LEFT: f32 = 5.0;
const FLAG_LEFT: f32 = 10.0;
const TEXT_LEFT: f32 = 39.0;

#[derive(Clone, Debug, PartialEq)]
struct Line {
    /// whose: 1 the Axis, 2 the Allies, 0 nobody's (grey and without a flag)
    team: u32,
    text: String,
}

/// The lines there are, and when each block loses its oldest one (game time).
#[derive(Resource, Default)]
pub struct Messages {
    lines: [Vec<Line>; 3],
    next: [f64; 3],
}

impl Messages {
    pub fn say(&mut self, kind: Kind, team: u32, text: String) {
        let k = kind as usize;
        self.lines[k].push(Line { team, text });
        let over = self.lines[k].len().saturating_sub(BLOCKS[k].most);
        self.lines[k].drain(..over);
    }

    /// The oldest line of each block goes every so often, on a clock that starts with the first line of an empty block and that the
    /// next ones do not set back.
    fn pass(&mut self, now: f64) {
        for (k, b) in BLOCKS.iter().enumerate() {
            if self.lines[k].is_empty() {
                self.next[k] = now + b.every;
            } else if now >= self.next[k] {
                self.lines[k].remove(0);
                self.next[k] += b.every;
            }
        }
    }
}

/// `Game.setAxisRadioColor`, `setAlliedRadioColor` and `setNormalChatColor` (`Menu.con`).
pub fn color(team: u32) -> Color {
    match team {
        1 => Color::srgb(1.0, 0.35, 0.35),
        2 => Color::srgb(0.4, 0.6, 1.0),
        _ => Color::srgb(0.7, 0.7, 0.7),
    }
}

#[derive(Component)]
struct Bar(usize);
#[derive(Component)]
struct Flag(usize, usize);
#[derive(Component)]
struct Words(usize, usize);

pub struct MessagesPlugin;

impl Plugin for MessagesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Messages>().add_systems(Update, (setup.run_if(resource_added::<Game>), update.run_if(resource_exists::<Game>)).chain());
    }
}

fn setup(mut commands: Commands, mut messages: ResMut<Messages>) {
    *messages = Messages::default();
    let at = |left: f32, top: f32, w: f32, h: f32| Node { position_type: PositionType::Absolute, left: Val::Px(left * K), top: Val::Px(top * K), width: Val::Px(w * K), height: Val::Px(h * K), ..default() };
    for (k, b) in BLOCKS.iter().enumerate() {
        commands.spawn((at(BAR_LEFT, b.top + 1.0, 1.2, 0.0), BackgroundColor(Color::WHITE), Visibility::Hidden, Bar(k)));
        for n in 0..b.most {
            let top = b.top + n as f32 * LINE;
            commands.spawn((at(FLAG_LEFT, top + 1.0, 16.0, 16.0), ImageNode::default(), Visibility::Hidden, Flag(k, n)));
            commands.spawn((at(TEXT_LEFT, top + 3.0, 700.0, LINE), crate::bmfont::BmText::new("standard6", color(0), K, 700.0 * K, Justify::Left, true), Words(k, n)));
        }
    }
}

#[allow(clippy::type_complexity)]
fn update(
    g: Res<Game>,
    mut messages: ResMut<Messages>,
    mut cache: ResMut<Cache>,
    mut images: ResMut<Assets<Image>>,
    mut bars: Query<(&Bar, &mut Node, &mut Visibility), Without<Flag>>,
    mut flags: Query<(&Flag, &mut ImageNode, &mut Visibility), Without<Bar>>,
    mut words: Query<(&Words, &mut crate::bmfont::BmText)>,
) {
    let sim = &g.session.sim;
    messages.pass(sim.clock.time);
    for (b, mut node, mut v) in bars.iter_mut() {
        let n = messages.lines[b.0].len() as f32;
        node.set_if_neq(Node { height: Val::Px((n * LINE - 2.0).max(0.0) * K), ..node.clone() });
        v.set_if_neq(if n > 0.0 { Visibility::Inherited } else { Visibility::Hidden });
    }
    // (each side's soldier's `setTicketIcon`, as by the tickets)
    let icon = |team: u32| {
        let skins = &sim.modes.conquest.as_ref()?.teams.skins;
        let skin = skins.get((team as usize).checked_sub(1)?)?.as_deref()?;
        crate::gauges::arg(sim.world.db.object_template(skin)?, "ticketIcon")
    };
    for (f, mut image, mut v) in flags.iter_mut() {
        let pic = messages.lines[f.0].get(f.1).and_then(|l| icon(l.team)).and_then(|n| picture(&g, &mut cache, &mut images, &n));
        v.set_if_neq(if pic.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        if let Some(p) = pic.filter(|p| *p != image.image) {
            image.image = p;
        }
    }
    for (w, mut t) in words.iter_mut() {
        let (text, c) = messages.lines[w.0].get(w.1).map_or((String::new(), t.color), |l| (l.text.clone(), color(l.team)));
        if t.text != text || t.color != c {
            (t.text, t.color) = (text, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the kills of the video: the oldest goes every 5 s, a new line does not set the clock back, and a fourth pushes the first out.
    #[test]
    fn the_oldest_line_goes_every_five_seconds() {
        let mut m = Messages::default();
        let kills = |m: &Messages| m.lines[0].iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("");
        m.pass(100.0);
        for t in ["a", "b", "c", "d"] {
            m.say(Kind::Kills, 2, t.into());
        }
        assert_eq!(kills(&m), "bcd");
        m.pass(104.9);
        assert_eq!(kills(&m), "bcd");
        m.pass(105.0);
        assert_eq!(kills(&m), "cd");
        m.pass(109.0);
        m.say(Kind::Kills, 1, "e".into());
        m.pass(110.0);
        assert_eq!(kills(&m), "de");
    }

    /// A line alone in its block stays its whole time, whenever it comes, and the blocks do not touch each other's.
    #[test]
    fn a_line_alone_stays_its_whole_time() {
        let mut m = Messages::default();
        m.pass(103.0);
        m.say(Kind::News, 2, "n".into());
        m.say(Kind::Talk, 2, "t".into());
        m.pass(107.9);
        assert_eq!(m.lines[1].len(), 1);
        m.pass(108.0);
        assert_eq!((m.lines[1].len(), m.lines[2].len()), (0, 1));
        m.pass(115.0);
        assert!(m.lines[2].is_empty());
    }
}
