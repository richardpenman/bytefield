//! Single player: the original's campaign and its instant battles (`SkirmishMenu`), on the levels that have a setup for one
//! (`SinglePlayerAllied.con` and `SinglePlayerAxis.con`, one for the player's side).
//!
//! The order of the campaign's battles and its rules are the manual's ("Missions (in order of play)", "Campaign Scoring"): the same
//! sixteen for both sides, one after another; a battle lost does not stop it, and the last one can be played again for a better result.
//! What a battle was worth is the manual's table: the share of its tickets that the winner has left. After it comes the debriefing
//! ([`Outcome`], the menu's `Page::Debriefing`): go on, fight it again or leave it there.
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

    /// Which of the level's four texts about its end is this one's (`game.set<side>Debriefing<this>`); a draw has none.
    /// HYPOTHESIS: a total victory or defeat has the major one's (the levels have no other).
    pub fn text(self) -> Option<&'static str> {
        match self {
            Rating::TotalVictory | Rating::MajorVictory => Some("MajorVictory"),
            Rating::MinorVictory => Some("MinorVictory"),
            Rating::Draw => None,
            Rating::MinorDefeat => Some("MinorDefeat"),
            Rating::MajorDefeat | Rating::TotalDefeat => Some("MajorDefeat"),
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

/// How hard a single player's battle is (`SINGLEPLAYER_DIFFICULTY`). The manual says what it is made of: the bots' skills, the tickets the
/// player's own death costs, and how many enemies there are for each friend.
// HYPOTHESIS: the numbers of each: the manual gives none, and the game's settings only keep the level of each (2 by default).
// TODO: its IMPOSSIBLE, which only the three sliders can set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    const ALL: [(Difficulty, &str, &str); 3] = [(Difficulty::Easy, "easy", "SINGLEPLAYER_EASY"), (Difficulty::Normal, "normal", "SINGLEPLAYER_NORMAL"), (Difficulty::Hard, "hard", "SINGLEPLAYER_HARD")];

    /// By its name in the settings and on the command line (`--difficulty hard`).
    pub fn by_name(s: &str) -> Option<Difficulty> {
        Difficulty::ALL.iter().find(|d| d.1.eq_ignore_ascii_case(s)).map(|d| d.0)
    }

    pub fn name(self) -> &'static str {
        Difficulty::ALL[self as usize].1
    }

    /// The lexicon's key of its name.
    pub fn key(self) -> &'static str {
        Difficulty::ALL[self as usize].2
    }

    /// The next one, or the one before; the last one's next is itself.
    pub fn step(self, d: i32) -> Difficulty {
        Difficulty::ALL[(self as i32 + d).clamp(0, 2) as usize].0
    }

    /// The bots' mind (`bytefield_sim::bots::mind`), both sides'.
    pub fn mind(self) -> &'static str {
        ["bots:rookie", "bots", "bots:veteran"][self as usize]
    }

    /// Gives the bots of `sim` their mind for this, after `enable_bots`.
    pub fn set_minds(self, sim: &mut bytefield_sim::Sim, level: &str) {
        if self != Difficulty::Normal {
            for team in [1, 2] {
                sim.set_minds(team, bytefield_sim::bots::mind(self.mind(), level, 0));
            }
        }
    }

    pub fn tickets_per_death(self) -> i32 {
        [1, 2, 3][self as usize]
    }

    /// The share of the players each team gets, for a player of `team`.
    pub fn team_ratio(self, team: u32) -> [f32; 2] {
        let enemies = [0.75, 1.0, 1.5][self as usize];
        if team == 1 { [1.0, enemies] } else { [enemies, 1.0] }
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

    /// Every battle was fought.
    pub fn over(&self) -> bool {
        self.results.len() == BATTLES.len()
    }

    /// How well it goes, for the status bar: 0, every battle lost totally, to 1, every one won totally.
    // HYPOTHESIS: the manual says only that the battles make up the campaign's overall score; here it is their mean.
    pub fn standing(&self) -> f32 {
        let worth = |r: &Rating| Rating::ALL.iter().position(|e| e.0 == *r).map_or(0.0, |i| 1.0 - i as f32 / 6.0);
        self.results.iter().map(worth).sum::<f32>() / self.results.len().max(1) as f32
    }

    /// The campaign, once over, was won.
    // HYPOTHESIS: with more than half of its score.
    pub fn won(&self) -> bool {
        self.standing() > 0.5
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

/// What the debriefing says of a battle that is over.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub battle: Option<usize>,
    pub team: u32,
    pub level: String,
    pub rating: Rating,
    /// each side's tickets left, and its flag's picture
    pub tickets: [i32; 2],
    pub flags: [Option<String>; 2],
    /// the three best of both sides
    pub best: Vec<Best>,
    /// the player's place among all, from 0
    pub place: usize,
    /// the player's own numbers: a text's key and its value
    pub numbers: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug)]
pub struct Best {
    pub name: String,
    pub team: u32,
    pub score: i32,
    pub kills: u32,
    pub deaths: u32,
}

impl Outcome {
    fn of(g: &Game, playing: &Playing, rating: Rating, tickets: [i32; 2]) -> Outcome {
        let sim = &g.session.sim;
        let lex = crate::lang::load(&sim.world.vfs);
        let mut order: Vec<usize> = (0..sim.players.len()).collect();
        order.sort_by_key(|&k| (-sim.players[k].score, sim.players[k].deaths, k));
        let me = &sim.players[g.player];
        let best = order.iter().take(3).map(|&k| (k, &sim.players[k])).map(|(k, p)| Best { name: crate::hud::who(g, &lex, k), team: p.team, score: p.score, kills: p.kills, deaths: p.deaths }).collect();
        let numbers = vec![
            ("COL_HEADING_SCORE", me.score.to_string()),
            ("COL_HEADING_KILLS", me.kills.to_string()),
            ("COL_HEADING_DEATHS", me.deaths.to_string()),
            ("DEBRIEFING_CONTROLPOINTS_TAKEN", me.captures.to_string()),
            ("DEBRIEFING_BULLETS_FIRED", playing.fired.to_string()),
            ("DEBRIEFING_BULLETS_HIT", playing.hit.to_string()),
            ("DEBRIEFING_HIT_RATIO", hit_ratio(playing.hit, playing.fired)),
        ];
        Outcome {
            battle: playing.battle,
            team: playing.team,
            level: sim.world.level.name.clone(),
            rating,
            tickets,
            flags: [0, 1].map(|t| crate::briefing::flag_picture(g, t)),
            best,
            place: order.iter().position(|&k| k == g.player).unwrap_or(usize::MAX),
            numbers,
        }
    }
}

/// (an explosion can hit several: no more than all)
fn hit_ratio(hit: u32, fired: u32) -> String {
    format!("{:.0}%", (hit as f32 / fired.max(1) as f32).min(1.0) * 100.0)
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
    /// its end, once it came
    outcome: Option<Outcome>,
    /// the player's shots and hits, and how much of the logs was read
    fired: u32,
    hit: u32,
    seen: [usize; 2],
}

impl Playing {
    pub fn new(battle: Option<usize>, team: u32) -> Playing {
        Playing { battle, team, began: None, outcome: None, fired: 0, hit: 0, seen: [0; 2] }
    }
}

pub struct CampaignPlugin;

impl Plugin for CampaignPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, follow.run_if(resource_exists::<Playing>).run_if(resource_exists::<Game>).run_if(not(resource_exists::<Teardown>)));
    }
}

/// A battle has one round: as it ends its result is kept, and after the end's wait the menu comes back with the debriefing.
fn follow(mut commands: Commands, mut playing: ResMut<Playing>, g: Res<Game>, mut settings: ResMut<Settings>, round: Option<Res<Round>>) {
    if g.is_added() {
        // (chosen in the menu over another round: what was read until now was that one's)
        *playing = Playing::new(playing.battle, playing.team);
    }
    let sim = &g.session.sim;
    let Some(c) = sim.modes.conquest.as_ref() else { return };
    let began = *playing.began.get_or_insert(c.tickets);
    if sim.round.round_end.is_some() {
        if playing.outcome.is_none() {
            let r = Rating::of(playing.team, c.winner.unwrap_or(0), c.tickets, began);
            info!("single player: {r:?}, tickets {:?} of {began:?}", c.tickets);
            playing.outcome = Some(Outcome::of(&g, &playing, r, c.tickets));
            if let Some(k) = playing.battle {
                settings.campaign.fought(playing.team, k, r);
                settings.save();
            }
        }
        return;
    }
    let Some(outcome) = playing.outcome.clone() else {
        let body = sim.players[g.player].soldier;
        let mine = [body, body.and_then(|i| sim.vehicles[i].entry.inside)];
        let p = &mut *playing;
        p.fired += bytefield_sim::log_since(&sim.journal.fired, sim.journal.log_base.fired, &mut p.seen[0]).iter().filter(|f| mine.contains(&Some(f.1))).count() as u32;
        p.hit += bytefield_sim::log_since(&sim.journal.damage_log, sim.journal.log_base.damage, &mut p.seen[1]).iter().filter(|e| crate::hit_mark::hits(e.by, e.vehicle, e.amount, mine)).count() as u32;
        return;
    };
    let Some(r) = round else { return };
    match Menu::new(r.game.clone(), &r.mod_name, Page::Debriefing, None, &settings) {
        Ok(mut m) => {
            m.outcome = Some(outcome);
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
    fn a_harder_battle_is_harder_in_every_part() {
        let [easy, normal, hard] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];
        assert!(easy.tickets_per_death() < normal.tickets_per_death() && normal.tickets_per_death() < hard.tickets_per_death());
        assert_eq!(normal.team_ratio(1), [1.0, 1.0]);
        assert_eq!((hard.team_ratio(1), hard.team_ratio(2)), ([1.0, 1.5], [1.5, 1.0]), "more enemies for either side");
        for d in [easy, normal, hard] {
            assert!(bytefield_sim::bots::is_name(d.mind()), "{}", d.mind());
            assert_eq!(Difficulty::by_name(d.name()), Some(d));
        }
        assert_eq!((easy.step(-1), easy.step(1), hard.step(1)), (easy, normal, hard));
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
    fn the_standing_is_the_battles_mean() {
        let of = |results: &[Rating]| Progress { team: 1, results: results.to_vec() }.standing();
        assert_eq!(of(&[Rating::TotalVictory]), 1.0);
        assert_eq!(of(&[Rating::TotalVictory, Rating::TotalDefeat]), 0.5);
        assert_eq!(of(&[Rating::Draw]), 0.5);
        assert_eq!(of(&[]), 0.0);
        assert!(!Progress::default().over() && Progress { team: 1, results: vec![Rating::Draw; 16] }.over());
        let all = |r: Rating| Progress { team: 1, results: vec![r; 16] }.won();
        assert!(all(Rating::ALL[0].0) && !all(Rating::Draw) && !all(Rating::ALL[6].0));
    }

    #[test]
    fn the_hit_ratio_is_a_share() {
        assert_eq!(hit_ratio(1, 4), "25%");
        assert_eq!(hit_ratio(0, 0), "0%");
        assert_eq!(hit_ratio(5, 2), "100%", "a grenade among several");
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
