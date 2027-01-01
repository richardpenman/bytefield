//! Single player: the original's campaign and its instant battles (`SkirmishMenu`), on the levels that have a setup for one
//! (`SinglePlayerAllied.con` and `SinglePlayerAxis.con`, one for the player's side).
//!
//! The order of the campaign's battles and its rules are the manual's ("Missions (in order of play)", "Campaign Scoring"): the same
//! sixteen for both sides, one after another; a battle lost does not stop it, and the last one can be played again for a better result.
//! What a battle was worth is the manual's table: the share of its tickets that the winner has left.
// TODO: "losing too many battles will bring an end to the war early": how many is not known, so here it goes on to the last.

use bevy::prelude::*;

use crate::menu::{Menu, Page, Round, Teardown};
use crate::play::Game;
use crate::settings::Settings;

/// The battles in their order, by their levels' folders.
pub const BATTLES: [&str; 16] = [
    "Battleaxe", "Gazala", "Wake", "Kursk", "Tobruk", "Midway", "Stalingrad", "El_Alamein",
    "GuadalCanal", "Kharkov", "Omaha_Beach", "Bocage", "Market_Garden", "Battle_of_the_Bulge", "Berlin", "Iwo_Jima",
];

/// How a battle ended for the player's side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    TotalVictory,
    MajorVictory,
    MinorVictory,
    Draw,
    MinorDefeat,
    MajorDefeat,
    TotalDefeat,
}

impl Rating {
    const ALL: [(Rating, char, &str); 7] = [
        (Rating::TotalVictory, 'T', "DEBRIEFING_TOTAL_VICTORY"),
        (Rating::MajorVictory, 'V', "DEBRIEFING_MAJOR_VICTORY"),
        (Rating::MinorVictory, 'v', "DEBRIEFING_MINOR_VICTORY"),
        (Rating::Draw, '-', "DEBRIEFING_DRAW"),
        (Rating::MinorDefeat, 'd', "DEBRIEFING_MINOR_DEFEAT"),
        (Rating::MajorDefeat, 'D', "DEBRIEFING_MAJOR_DEFEAT"),
        (Rating::TotalDefeat, 't', "DEBRIEFING_TOTAL_DEFEAT"),
    ];

    /// Of a round that `winner` (1, 2, or 0 for a draw) won, for `team`: by how many of its tickets the winner has left, of those it began with.
    pub fn of(team: u32, winner: u8, left: [i32; 2], began: [i32; 2]) -> Rating {
        if !(1..=2).contains(&winner) {
            return Rating::Draw;
        }
        let w = winner as usize - 1;
        let share = left[w].max(0) as f32 / began[w].max(1) as f32;
        match (winner as u32 == team, share) {
            (true, s) if s >= 0.5 => Rating::TotalVictory,
            (true, s) if s >= 0.25 => Rating::MajorVictory,
            (true, _) => Rating::MinorVictory,
            (false, s) if s >= 0.5 => Rating::TotalDefeat,
            (false, s) if s >= 0.25 => Rating::MajorDefeat,
            (false, _) => Rating::MinorDefeat,
        }
    }

    fn entry(self) -> &'static (Rating, char, &'static str) {
        Rating::ALL.iter().find(|e| e.0 == self).expect("all are there")
    }

    /// The lexicon's key of its name.
    pub fn key(self) -> &'static str {
        self.entry().2
    }
}

/// How far the player's campaign has come: its side, and how each battle fought ended, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// 1 Axis, 2 Allied; 0 with none begun
    pub team: u32,
    pub results: Vec<Rating>,
}

impl Progress {
    /// As the settings keep it: the side and a letter for each battle (`2:TvD`); empty with none begun.
    pub fn write(&self) -> String {
        if self.team == 0 { String::new() } else { format!("{}:{}", self.team, self.results.iter().map(|r| r.entry().1).collect::<String>()) }
    }

    /// What [`Progress::write`] wrote; none begun from anything else.
    pub fn parse(s: &str) -> Progress {
        let read = || {
            let (team, results) = s.split_once(':')?;
            let team = team.parse().ok().filter(|t| (1..=2).contains(t))?;
            let results = results.chars().take(BATTLES.len()).map(|c| Rating::ALL.iter().find(|e| e.1 == c).map(|e| e.0)).collect::<Option<_>>()?;
            Some(Progress { team, results })
        };
        read().unwrap_or_default()
    }

    pub fn begun(&self) -> bool {
        self.team != 0
    }

    /// How many battles can be fought: those fought and the next.
    pub fn open(&self) -> usize {
        (self.results.len() + 1).min(BATTLES.len())
    }

    /// Battle `k` was fought for `team`: its result, in place of an earlier one's.
    pub fn fought(&mut self, team: u32, k: usize, r: Rating) {
        self.team = team;
        if let Some(old) = self.results.get_mut(k) {
            *old = r;
        } else if k == self.results.len() && k < BATTLES.len() {
            self.results.push(r);
        }
    }
}

/// The place of a level among the campaign's battles.
pub fn battle(level: &str) -> Option<usize> {
    BATTLES.iter().position(|b| b.eq_ignore_ascii_case(level))
}

/// The game mode (the level's script) of a single player's battle for `team`.
pub fn mode(team: u32) -> &'static str {
    if team == 1 { "singleplayeraxis" } else { "singleplayerallied" }
}

/// The round being played is a single player's: for the briefing, its result and the way back to the menu. The menu sets it as the
/// round is chosen.
#[derive(Resource)]
pub struct Playing {
    /// which of the campaign's battles; none: an instant battle
    pub battle: Option<usize>,
    pub team: u32,
    /// the tickets it began with
    began: Option<[i32; 2]>,
    over: bool,
}

impl Playing {
    pub fn new(battle: Option<usize>, team: u32) -> Playing {
        Playing { battle, team, began: None, over: false }
    }
}

pub struct CampaignPlugin;

impl Plugin for CampaignPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow.run_if(resource_exists::<Playing>).run_if(resource_exists::<Game>).run_if(not(resource_exists::<Teardown>)));
    }
}

/// A battle has one round: as it ends its result is kept, and after the end's wait the menu comes back.
fn follow(mut commands: Commands, mut playing: ResMut<Playing>, g: Res<Game>, mut settings: ResMut<Settings>, round: Option<Res<Round>>) {
    let sim = &g.session.sim;
    let Some(c) = sim.modes.conquest.as_ref() else { return };
    let began = *playing.began.get_or_insert(c.tickets);
    if sim.round.round_end.is_some() {
        if !playing.over {
            playing.over = true;
            let r = Rating::of(playing.team, c.winner.unwrap_or(0), c.tickets, began);
            info!("single player: {r:?}, tickets {:?} of {began:?}", c.tickets);
            if let Some(k) = playing.battle {
                settings.campaign.fought(playing.team, k, r);
                settings.save();
            }
        }
        return;
    }
    if !playing.over {
        return;
    }
    let Some(r) = round else { return };
    let page = if playing.battle.is_some() { Page::Campaign } else { Page::Skirmish };
    match Menu::new(r.game.clone(), &r.mod_name, page, None, &settings) {
        Ok(m) => {
            commands.insert_resource(m);
            commands.insert_resource(Teardown);
            commands.remove_resource::<Playing>();
        }
        Err(e) => warn!("menu: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_battle_is_rated_by_the_winners_tickets() {
        let r = |team, winner, axis, allied| Rating::of(team, winner, [axis, allied], [80, 120]);
        assert_eq!(r(1, 1, 40, 0), Rating::TotalVictory);
        assert_eq!(r(1, 1, 39, 0), Rating::MajorVictory);
        assert_eq!(r(1, 1, 19, 0), Rating::MinorVictory);
        assert_eq!(r(1, 2, 0, 29), Rating::MinorDefeat);
        assert_eq!(r(1, 2, 0, 30), Rating::MajorDefeat);
        assert_eq!(r(1, 2, 0, 60), Rating::TotalDefeat);
        assert_eq!(r(2, 2, 0, 60), Rating::TotalVictory, "the same round for the other side");
        assert_eq!(r(2, 0, 0, 0), Rating::Draw);
        assert_eq!(Rating::of(2, 2, [0, 0], [0, 0]), Rating::MinorVictory, "no tickets at all");
    }

    #[test]
    fn the_campaign_goes_on_win_or_lose() {
        let mut p = Progress::default();
        assert!(!p.begun() && p.open() == 1);
        p.fought(2, 0, Rating::TotalDefeat);
        assert!(p.begun() && p.open() == 2);
        p.fought(2, 1, Rating::MinorVictory);
        p.fought(2, 0, Rating::MajorVictory);
        assert_eq!(p.results, [Rating::MajorVictory, Rating::MinorVictory], "the first again, for a better result");
        p.fought(2, 9, Rating::Draw);
        assert_eq!(p.open(), 3, "not one that is not open yet");
        for k in 2..20 {
            p.fought(2, k, Rating::Draw);
        }
        assert_eq!((p.results.len(), p.open()), (16, 16));
    }

    #[test]
    fn the_progress_is_written_and_read() {
        let p = Progress { team: 1, results: Rating::ALL.iter().map(|e| e.0).collect() };
        assert_eq!(Progress::parse(&p.write()), p);
        let begun = Progress { team: 2, results: vec![] };
        assert_eq!(Progress::parse(&begun.write()), begun);
        for bad in ["", "x", "3:T", "0:", "2:Tx"] {
            assert_eq!(Progress::parse(bad), Progress::default(), "{bad:?}");
        }
    }

    /// Each battle's level has a setup for both sides, and it starts: both with tickets, soldiers' spawns and a flag.
    #[test]
    fn every_battle_has_its_setup() {
        let game = bytefield_testdata::require!(Base);
        for b in BATTLES {
            for team in [1, 2] {
                let w = bytefield_sim::World::load(&game, "bf1942", b, mode(team)).unwrap();
                let c = bytefield_sim::conquest::Conquest::from_db(&w.db);
                assert!(c.rules.tickets.iter().all(|t| *t > 0) && !c.points.is_empty() && !c.groups.is_empty(), "{b} for {team}: {:?}, {} flags, {} groups", c.rules.tickets, c.points.len(), c.groups.len());
            }
        }
    }
}
