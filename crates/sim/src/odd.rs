//! What looks odd in how a bot moves, step by step: what [`crate::dumb`], which looks once a second, cannot see. A weapon changed
//! again and again, hopping on the spot, the aim flicked from side to side, spinning, running to and fro, in and out of vehicles, and
//! an enemy in plain sight, ahead and near, that is not fired at.
//!
//! It only reads the sim ([`Watcher::step`] after each [`crate::Sim::step`]): the round is the same with or without it. [`Detector`]
//! sees neutral [`Look`]s, so it is tested without a round. Every event has its time, place and bot, to go and look at it.
//! The limits are ours: what a person watching would call odd, wide enough to leave out what a fight asks for.
use crate::Sim;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

/// This many changes of what is in the hand within this long, s.
pub const SWAPS: usize = 5;
pub const SWAPS_S: f64 = 4.0;
/// This many jumps within this long, s, none farther than this from the first, m.
pub const HOPS: usize = 3;
pub const HOPS_S: f64 = 6.0;
pub const HOPS_M: f32 = 3.0;
/// Upwards faster than this it jumped, m/s (a jump is [`crate::soldier::JUMP_SPEED`]; a step or a slope gives less).
pub const JUMP_VY: f32 = 4.0;
/// This many turns of the aim one way and back, each at least this wide, degrees, within this long, s.
pub const FLICKS: usize = 5;
pub const FLICK_DEG: f32 = 40.0;
pub const FLICKS_S: f64 = 3.0;
/// Turned this far, all one way, within this long, s.
pub const SPIN_DEG: f32 = 720.0;
pub const SPIN_S: f64 = 5.0;
/// This much ground covered on foot within this long, s, without leaving a circle this wide (its radius), m.
pub const PACE_PATH_M: f32 = 24.0;
pub const PACE_S: f64 = 10.0;
pub const PACE_M: f32 = 4.0;
/// This many times into a vehicle within this long, s.
pub const RIDES: usize = 3;
pub const RIDES_S: f64 = 20.0;
/// An enemy on foot this near, m, this far off its nose at most, degrees, in sight for this long without a shot, s.
pub const HOLD_M: f32 = 40.0;
pub const HOLD_DEG: f32 = 30.0;
pub const HOLD_S: f64 = 5.0;
/// It is in a fight if it fired this lately, s, or an enemy is this near, m.
pub const FIGHT_S: f64 = 4.0;
pub const FIGHT_M: f32 = 40.0;

/// One bot at one step.
#[derive(Debug, Clone, Default)]
pub struct Look {
    pub team: u32,
    pub pos: [f32; 3],
    /// upwards, m/s
    pub vy: f32,
    /// where it looks, degrees
    pub yaw: f32,
    /// what it has in its hand
    pub item: String,
    /// the vehicle it is in, and its template
    pub vehicle: Option<(usize, String)>,
    /// it fired in this step
    pub fired: bool,
    /// the distance of the nearest enemy, m
    pub enemy_m: Option<f32>,
    /// an enemy on foot in sight, ahead and near: how far, m (None: none, or not looked at in this step)
    pub sees: Option<Option<f32>>,
}

/// One odd thing, while it lasts and once over.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Event {
    pub t: f64,
    pub bot: usize,
    pub team: u32,
    pub kind: &'static str,
    pub pos: [i32; 3],
    /// how long, s, and how many times
    pub dur: f64,
    pub n: u32,
    pub fight: bool,
    pub detail: String,
}

#[derive(Default)]
struct Bot {
    last: Option<Look>,
    /// the times of the last changes, with what it changed to
    swaps: VecDeque<(f64, String)>,
    hops: VecDeque<(f64, [f32; 3])>,
    /// the turn under way since it last changed side, degrees with its sign, and the last ones that were wide
    turn: f32,
    flicks: VecDeque<f64>,
    turns: VecDeque<(f64, f32)>,
    /// where it was, some times a second
    trail: VecDeque<(f64, [f32; 3])>,
    rides: VecDeque<(f64, String)>,
    /// since when it sees an enemy and does not fire, and how near it was
    holds: Option<(f64, f32)>,
    fired_at: Option<f64>,
    alive_s: f64,
    /// what is going on, by kind, and until when
    open: BTreeMap<&'static str, (Event, f64)>,
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn drop_old<T>(q: &mut VecDeque<(f64, T)>, since: f64) {
    while q.front().is_some_and(|x| x.0 < since) {
        q.pop_front();
    }
}

/// See the module's comment. [`Detector::look`] for each bot alive at each step, in time order; [`Detector::gone`] when it is not.
#[derive(Default)]
pub struct Detector {
    bots: BTreeMap<usize, Bot>,
    events: Vec<Event>,
}

impl Detector {
    /// `kind` is seen at `t`: it starts, or goes on (seen again within `hold` seconds, it is the same one).
    fn seen(b: &mut Bot, events: &mut Vec<Event>, bot: usize, kind: &'static str, (t, since, hold): (f64, f64, f64), again: bool, l: &Look, fight: bool, detail: String) {
        if let Some((e, until)) = b.open.get_mut(kind) {
            if t <= *until {
                e.dur = t - e.t;
                e.n += again as u32;
                e.fight |= fight;
                *until = t + hold;
                return;
            }
            events.extend(b.open.remove(kind).map(|o| o.0));
        }
        let e = Event { t: since, bot, team: l.team, kind, pos: l.pos.map(|x| x.round() as i32), dur: t - since, n: 1, fight, detail };
        b.open.insert(kind, (e, t + hold));
    }

    pub fn look(&mut self, t: f64, bot: usize, l: &Look) {
        let b = self.bots.entry(bot).or_default();
        let ev = &mut self.events;
        if l.fired {
            b.fired_at = Some(t);
        }
        let fight = b.fired_at.is_some_and(|f| t - f < FIGHT_S) || l.enemy_m.is_some_and(|m| m < FIGHT_M);
        let Some(last) = b.last.replace(l.clone()) else { return };
        b.alive_s += 1.0 / 30.0;
        // into a vehicle
        if let Some((k, name)) = &l.vehicle
            && last.vehicle.as_ref().is_none_or(|v| v.0 != *k)
        {
            b.rides.push_back((t, name.clone()));
            drop_old(&mut b.rides, t - RIDES_S);
            if b.rides.len() >= RIDES {
                let d = b.rides.iter().map(|r| r.1.as_str()).collect::<Vec<_>>().join(", ");
                Self::seen(b, ev, bot, "in and out", (t, b.rides[0].0, RIDES_S), true, l, fight, d);
            }
        }
        if l.vehicle.is_some() || last.vehicle.is_some() {
            // (the rest is about one on foot)
            b.swaps.clear();
            b.hops.clear();
            b.flicks.clear();
            b.turns.clear();
            b.trail.clear();
            b.turn = 0.0;
            b.holds = None;
            return;
        }
        if l.item != last.item && !l.item.is_empty() && !last.item.is_empty() {
            b.swaps.push_back((t, l.item.clone()));
            drop_old(&mut b.swaps, t - SWAPS_S);
            if b.swaps.len() >= SWAPS {
                Self::seen(b, ev, bot, "swapping", (t, b.swaps[0].0, SWAPS_S), true, l, fight, format!("{} / {}", last.item, l.item));
            }
        }
        if l.vy > JUMP_VY && last.vy <= JUMP_VY {
            b.hops.push_back((t, l.pos));
            drop_old(&mut b.hops, t - HOPS_S);
            let near = b.hops.iter().filter(|h| flat(h.1, l.pos) < HOPS_M).count();
            if near >= HOPS {
                Self::seen(b, ev, bot, "hopping", (t, b.hops[0].0, HOPS_S), true, l, fight, l.item.clone());
            }
        }
        let d = (l.yaw - last.yaw + 540.0).rem_euclid(360.0) - 180.0;
        if d.abs() > 0.05 {
            if d * b.turn < 0.0 {
                b.turn = 0.0;
            }
            // (counted once, as it gets wide)
            if b.turn.abs() < FLICK_DEG && (b.turn + d).abs() >= FLICK_DEG {
                b.flicks.push_back(t);
                while b.flicks.front().is_some_and(|f| *f < t - FLICKS_S) {
                    b.flicks.pop_front();
                }
                if b.flicks.len() >= FLICKS {
                    Self::seen(b, ev, bot, "flicking", (t, b.flicks[0], FLICKS_S), true, l, fight, l.item.clone());
                }
            }
            b.turn += d;
        }
        b.turns.push_back((t, d));
        drop_old(&mut b.turns, t - SPIN_S);
        if b.turns.iter().map(|x| x.1).sum::<f32>().abs() >= SPIN_DEG {
            Self::seen(b, ev, bot, "spinning", (t, b.turns[0].0, SPIN_S), false, l, fight, l.item.clone());
        }
        // (a few times a second is enough, and the step's jitter adds no path)
        if b.trail.back().is_none_or(|p| t - p.0 >= 0.3) {
            b.trail.push_back((t, l.pos));
            drop_old(&mut b.trail, t - PACE_S);
            let path: f32 = b.trail.iter().zip(b.trail.iter().skip(1)).map(|(a, c)| flat(a.1, c.1)).sum();
            if path >= PACE_PATH_M {
                let n = b.trail.len() as f32;
                let mid = b.trail.iter().fold([0.0f32; 3], |m, p| [m[0] + p.1[0] / n, 0.0, m[2] + p.1[2] / n]);
                if b.trail.iter().all(|p| flat(p.1, mid) < PACE_M) {
                    Self::seen(b, ev, bot, "to and fro", (t, b.trail[0].0, PACE_S), false, l, fight, l.item.clone());
                }
            }
        }
        match l.sees {
            _ if l.fired => b.holds = None,
            Some(None) => b.holds = None,
            Some(Some(m)) => {
                let (since, near) = b.holds.map_or((t, m), |h| (h.0, h.1.min(m)));
                b.holds = Some((since, near));
                if t - since >= HOLD_S {
                    Self::seen(b, ev, bot, "holding fire", (t, since, 2.0), false, l, true, format!("{}, {near:.0} m", l.item));
                }
            }
            None => {}
        }
    }

    /// It is dead, or not in the round: what was going on is over.
    pub fn gone(&mut self, bot: usize) {
        let Some(b) = self.bots.get_mut(&bot).filter(|b| b.last.is_some()) else { return };
        self.events.extend(std::mem::take(&mut b.open).into_values().map(|o| o.0));
        *b = Bot { alive_s: b.alive_s, ..Bot::default() };
    }

    /// The events in order, and for each kind how many, their seconds, the bots that did it, and the share of the time alive.
    pub fn finish(mut self) -> Value {
        for k in self.bots.keys().copied().collect::<Vec<_>>() {
            self.gone(k);
        }
        self.events.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.bot.cmp(&b.bot)).then(a.kind.cmp(b.kind)));
        let alive: f64 = self.bots.values().map(|b| b.alive_s).sum();
        let mut kinds: BTreeMap<&str, (u32, f64, std::collections::BTreeSet<usize>)> = BTreeMap::new();
        for e in &self.events {
            let k = kinds.entry(e.kind).or_default();
            k.0 += 1;
            k.1 += e.dur;
            k.2.insert(e.bot);
        }
        let totals: BTreeMap<_, _> = kinds.into_iter().map(|(k, (n, s, who))| (k, json!({"events": n, "seconds": s.round(), "bots": who.len(), "% of time alive": (10_000.0 * s / alive.max(1.0)).round() / 100.0}))).collect();
        json!({"bot_minutes": (alive / 6.0).round() / 10.0, "totals": totals, "events": self.events})
    }
}

/// The [`Detector`] on a round.
#[derive(Default)]
pub struct Watcher {
    d: Detector,
    fired: usize,
}

impl Watcher {
    pub fn step(&mut self, s: &Sim) {
        let t = s.clock.steps as f64 / 30.0;
        let shots: std::collections::BTreeSet<usize> = crate::log_since(&s.journal.fired, s.journal.log_base.fired, &mut self.fired).iter().map(|f| f.1).collect();
        // (alive: the player, its soldier, its team, whether it is on foot)
        let live: Vec<(usize, usize, u32, bool)> = s.players.iter().enumerate().filter(|(_, p)| p.alive).filter_map(|(k, p)| Some((k, p.soldier?, p.team, s.vehicles.get(p.soldier?)?.entry.inside.is_none()))).collect();
        for (k, p) in s.players.iter().enumerate().filter(|(_, p)| p.ai) {
            let Some(&(_, i, team, _)) = live.iter().find(|l| l.0 == k) else {
                self.d.gone(k);
                continue;
            };
            let v = &s.vehicles[i];
            let Some(m) = v.soldier() else { continue };
            let inside = v.entry.inside.and_then(|j| Some((j, s.vehicles.get(j)?.template.clone())));
            let body = &v.craft.body;
            let mut near: Vec<(f32, usize, bool)> = live.iter().filter(|l| l.2 != team).map(|l| (flat(s.vehicles[l.1].craft.body.pos, body.pos), l.1, l.3)).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            // (its look, not its body: standing, the head turns first and the body follows in a jump)
            let f = m.view(body, [0.0; 2]).0[2];
            // (the lines of sight cost: twice a second, each bot in its own step, and the three nearest)
            let sees = (inside.is_none() && (s.clock.steps + k as u64) % 15 == 0).then(|| {
                let eye = [body.pos[0], body.pos[1] + 1.5, body.pos[2]];
                near.iter().filter(|e| e.2 && e.0 < HOLD_M).take(3).find(|e| {
                    let p = s.vehicles[e.1].craft.body.pos;
                    let (x, z) = (p[0] - body.pos[0], p[2] - body.pos[2]);
                    (x * f[0] + z * f[2]) / (x.hypot(z) * f[0].hypot(f[2])).max(1e-3) > HOLD_DEG.to_radians().cos() && !s.hidden(eye, [p[0], p[1] + 1.0, p[2]])
                }).map(|e| e.0)
            });
            let l = Look { team: p.team, pos: body.pos, vy: body.vel[1], yaw: f[0].atan2(f[2]).to_degrees(), item: m.item.clone(), vehicle: inside, fired: shots.contains(&i), enemy_m: near.first().map(|e| e.0), sees };
            self.d.look(t, k, &l);
        }
    }

    pub fn finish(self) -> Value {
        self.d.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twenty seconds of one bot, `f` telling what it does at each moment: the kinds seen, and how many events.
    fn kinds(f: impl Fn(f64) -> Look) -> Vec<(String, u64)> {
        let mut d = Detector::default();
        for k in 0..600 {
            let t = k as f64 / 30.0;
            d.look(t, 0, &f(t));
        }
        d.finish()["totals"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v["events"].as_u64().unwrap())).collect()
    }

    fn only(k: &str) -> Vec<(String, u64)> {
        vec![(k.to_string(), 1)]
    }

    #[test]
    fn what_a_player_does_is_not_odd() {
        // runs on, turns a corner every few seconds, jumps now and then, changes to the pistol and back once
        let a = kinds(|t| Look { pos: [5.0 * t as f32, 0.0, 0.0], yaw: 90.0 * ((t / 4.0) as i32 % 2) as f32, vy: if t % 5.0 < 0.2 { 6.0 } else { 0.0 }, item: if (8.0..12.0).contains(&t) { "pistol" } else { "rifle" }.into(), ..Look::default() });
        assert!(a.is_empty(), "{a:?}");
        // and stands with an enemy ahead, firing every second or two
        let a = kinds(|t| Look { item: "rifle".into(), fired: t % 1.5 < 0.03, enemy_m: Some(20.0), sees: Some(Some(20.0)), ..Look::default() });
        assert!(a.is_empty(), "{a:?}");
    }

    #[test]
    fn each_odd_thing_is_seen_once() {
        let rifle = || Look { item: "rifle".into(), ..Look::default() };
        assert_eq!(kinds(|t| Look { item: if (t * 3.0) as i32 % 2 == 0 { "bazooka" } else { "pistol" }.into(), ..Look::default() }), only("swapping"));
        assert_eq!(kinds(|t| Look { vy: if t % 1.5 < 0.2 { 6.0 } else { 0.0 }, ..rifle() }), only("hopping"));
        assert_eq!(kinds(|t| Look { yaw: 50.0 * (t as f32 * 8.0).sin(), ..rifle() }), only("flicking"));
        assert_eq!(kinds(|t| Look { yaw: (t as f32 * 200.0) % 360.0, ..rifle() }), only("spinning"));
        assert_eq!(kinds(|t| Look { pos: [3.0 * (t as f32 * 1.6).sin(), 0.0, 0.0], ..rifle() }), only("to and fro"));
        assert_eq!(kinds(|t| Look { vehicle: (t % 4.0 < 2.0).then(|| (7, "Willy".to_string())), ..rifle() }), only("in and out"));
        assert_eq!(kinds(|_| Look { sees: Some(Some(12.0)), ..rifle() }), only("holding fire"));
    }

    /// A death ends it, and the next life starts clean.
    #[test]
    fn a_death_ends_an_event() {
        let mut d = Detector::default();
        for k in 0..600 {
            let t = k as f64 / 30.0;
            if k == 300 {
                d.gone(0);
            }
            d.look(t, 0, &Look { vy: if t % 1.5 < 0.2 { 6.0 } else { 0.0 }, item: "rifle".into(), ..Look::default() });
        }
        assert_eq!(d.finish()["totals"]["hopping"]["events"], 2);
    }
}
