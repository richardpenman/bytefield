"""Whether a change to the bots made anything worse: two versions of the code play the same rounds on every map and are set side by side.

    python3 -I python/tools/bots_compare.py <game> <before> [<after>] [--maps Midway,Wake] [--seeds 6] [--confirm 8]

<before> and <after> are git revisions; without <after>, it is the working tree as it stands (tracked files, committed or not). Each
is built once in a checkout of its own, with THIS tree's match runner and event recorder (`HARNESS`), so that an old version is measured
as a new one is.

The simulation is deterministic: the same build, map and seed give the same round to the last bit, on the same kind of machine
(`--check` plays some again and says so if not). A map where every round comes out identical was not touched by the change. But one
bot that steps aside sends the rest of its round another way, so on a map that WAS touched a single round proves nothing, and
the difference is judged over several, in two stages:

  1. Screening: every map, `--seeds` rounds. What looks different is a suspect, nothing more.
  2. Confirming: only the maps with a suspect, `--confirm` rounds with other seeds. Each suspect is judged on those alone, so that
     luck in the first stage does not count twice, and more strictly the more suspects there are.

Per map only the numbers that can be better or worse are judged (vehicles lost with nobody to blame, odd behaviour, kills by planes...).
The kills by and of each class are judged over all the maps together, where there are rounds enough to tell.

The rounds are kept in `--out` by the build that played them, so a second comparison against the same version plays only the new one's,
and a run that was stopped goes on where it was. The report goes to stdout and `<out>/report-<before>-<after>.md`; the exit code is 1 if
something got worse, 2 if a round failed. What looks worse both times without being proven is listed as not settled, and is no failure.
"""

import argparse
import hashlib
import itertools
import json
import math
import os
import random
import shutil
import statistics
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUNNER = "crates/sim/examples/tournament3.rs"
RECORDER = "crates/sim/src/round_events.rs"
WATCHER = "crates/sim/src/odd.rs"
HARNESS = (RUNNER, RECORDER, WATCHER)
CONFIRM_FROM = 101          # the confirming rounds' first seed: never one of the screening's
KITS = ("scout", "assault", "antitank", "medic", "engineer")
CLASSES = ("tank", "car", "plane", "ship", "submarine", "fixed", "helicopter", "airship", "walker", "other")
# Two aircraft lost within this long and this far of each other flew into each other.
PAIR_S, PAIR_M = 0.5, 20.0
# What makes a suspect: loosely for what may have got worse (a miss is final, a false one only costs the confirming rounds), strictly for
# what may have got better. On made-up rounds with crashes as uneven as the real ones, 6 screening rounds and 8 confirming ones find
# a map's crashes going from 0.6 to 3.75 a round 9 times in 10, from 3 to 6 one time in 3, and call bad luck worse 1 time in 100. (A real
# one, Midway's from 2.5 to 4.9, came out as "not settled".)
WORSE_P, BETTER_P = 0.11, 0.03
# Of what is said to be better or worse, at most this share may be luck.
FALSE_SHARE = 0.1
# A difference smaller than this share of the larger side is not worth a word, however sure.
LEAST_SHARE = 0.1
SPOT_M = 60.0


# ---- the numbers of a round ----

def kit_of(name):
    """The class of a kit, by its template's name (`German_AT_Desert`, `US_Scout`...)."""
    parts = (name or "").lower().replace("-", "_").split("_")
    n = "".join(parts)
    if "at" in parts or "antitank" in n:
        return "antitank"
    return next((k for k in KITS if k in n), "other kit")


def near(a, b, m):
    return math.dist(a, b) < m


def how_lost(x, losses):
    """`shot` (an enemy did it), `collision` (two aircraft together) or `alone` (crashed, drowned, burnt out: nobody else to blame)."""
    if x["by_team"] not in (None, x["team"]) and x["source"] != "crash":
        return "shot"
    air = ("plane", "helicopter")
    if x["class"] in air and any(y is not x and y["class"] in air and abs(y["t"] - x["t"]) < PAIR_S and near(x["pos"], y["pos"], PAIR_M) for y in losses):
        return "collision"
    return "alone"


def metrics(events, odd=None):
    """The numbers of a round, by name. One that never happened is missing, not 0."""
    m = {}

    def add(name, n=1):
        m[name] = m.get(name, 0) + n

    for d in events["deaths"]:
        add("deaths")
        killer = d["killer_team"]
        if killer is None:
            add(f"deaths with no killer: {'on foot' if d['mount'] == 'foot' else 'in a ' + d['mount']}")
        elif killer == d["team"]:
            add("kills of its own side" if d["killer"] != d["player"] else f"deaths with no killer: {'on foot' if d['mount'] == 'foot' else 'in a ' + d['mount']}")
        else:
            add("kills")
            by = d["killer_mount"] or "foot"
            add(f"kills by {kit_of(d.get('killer_kit')) if by == 'foot' else by}")
            add(f"killed as {kit_of(d.get('kit')) if d['mount'] == 'foot' else d['mount']}")
    for x in events["losses"]:
        how = how_lost(x, events["losses"])
        add(f"{x['class']}s lost")
        add(f"{x['class']}s lost: {how}")
        if how == "shot":
            by = x.get("by_mount") or "foot"
            add(f"vehicles destroyed by {kit_of(x.get('by_kit')) if by == 'foot' else by}")
    add("flags taken", sum(c["to"] in (1, 2) for c in events["captures"]))
    for _, mount, what, s in events.get("time", []):
        add(f"minutes as {kit_of(what) if mount == 'foot' else mount}", s / 60)
    for e in (odd or {}).get("events", []):
        add(f"odd: {e['kind']}, s", e["dur"])
    return m


def vehicles(events):
    """Per vehicle template: kills with it, how many were lost and the minutes in it."""
    v = {}
    for d in events["deaths"]:
        if d["killer_team"] not in (None, d["team"]) and d.get("killer_vehicle"):
            v.setdefault(d["killer_vehicle"], [0, 0, 0.0])[0] += 1
    for x in events["losses"]:
        v.setdefault(x.get("vehicle") or x["class"], [0, 0, 0.0])[1] += 1
    for _, mount, what, s in events.get("time", []):
        if mount != "foot":
            v.setdefault(what, [0, 0, 0.0])[2] += s / 60
    return v


def worse_if(name):
    """+1: more of it is worse, -1: less of it is, 0: neither by itself (one's kill is another's death)."""
    if name.startswith(("odd:", "deaths with no killer", "kills of its own side")) or name.endswith((": alone", ": collision")):
        return 1
    if name in ("flags taken", "kills by plane", "minutes as plane", "minutes as tank"):
        return -1
    return 0


# ---- telling a difference from luck ----

def p_value(before, after, sign=0, draws=20000):
    """How often chance alone parts two versions at least this far: shuffle which version each round is of, map by map (`before` and
    `after`: a list of rounds' numbers per map). All the ways when they are few. `sign`: only that far UP (+1) or DOWN (-1) counts."""
    groups = [(a + b, len(a)) for a, b in zip(before, after) if a]

    def gap(firsts):
        # after minus before, each map weighing the same
        d = sum((sum(every) - f) / (len(every) - n) - f / n for f, (every, n) in zip(firsts, groups))
        return sign * d if sign else abs(d)

    seen = gap([sum(every[:n]) for every, n in groups]) - 1e-9
    if len(groups) == 1 and math.comb(len(groups[0][0]), groups[0][1]) <= draws:
        ways = [gap([sum(c)]) >= seen for c in itertools.combinations(*groups[0])]
        return sum(ways) / len(ways)
    rng, draws = random.Random(1), draws // 5
    return (1 + sum(gap([sum(rng.sample(every, n)) for every, n in groups]) >= seen for _ in range(draws))) / (draws + 1)


def few_enough_wrong(ps, share=FALSE_SHARE):
    """Which of these hold, when at most this share of what is said to hold may be luck (Benjamini and Hochberg)."""
    order = sorted(range(len(ps)), key=lambda i: ps[i])
    last = max((k for k, i in enumerate(order) if ps[i] <= share * (k + 1) / len(ps)), default=-1)
    return [i in order[: last + 1] for i in range(len(ps))]


def word(name, a, b, holds):
    side = worse_if(name) * (b - a)
    return "not confirmed" if not holds else "worse" if side > 0 else "better" if side < 0 else "changed"


def matters(a, b):
    """Large enough to be worth a word, however sure: at least once every other round on one side, and `LEAST_SHARE` apart."""
    return max(a, b) >= 0.5 and abs(a - b) >= LEAST_SHARE * max(a, b)


def overall(sides):
    """Every number over all the maps together, from the screening alone: (verdict, name, before, after, p), a mean per round each.
    `sides`: per map (rounds before, rounds after)."""
    out = []
    for name in sorted({k for pair in sides for side in pair for r in side for k in r}):
        a, b = ([[r.get(name, 0) for r in pair[i]] for pair in sides] for i in (0, 1))
        ma, mb = (statistics.fmean([x for g in side for x in g]) for side in (a, b))
        out.append((name, ma, mb, 1.0 if a == b else p_value(a, b)))
    holds = few_enough_wrong([x[3] for x in out])
    return [(word(n, a, b, h and abs(a - b) >= LEAST_SHARE * max(a, b)), n, a, b, p) for (n, a, b, p), h in zip(out, holds)]


def suspects_of(level, before, after):
    """What looks better or worse on a map, only of the numbers that can be either: (map, name, which way)."""
    out = []
    for name in sorted({k for r in before + after for k in r if worse_if(k)}):
        a, b = [r.get(name, 0) for r in before], [r.get(name, 0) for r in after]
        ma, mb = statistics.fmean(a), statistics.fmean(b)
        sign = 1 if mb > ma else -1
        if matters(ma, mb) and p_value([a], [b], sign) <= (WORSE_P if sign == worse_if(name) else BETTER_P):
            out.append((level, name, sign))
    return out


def verdicts(suspects, fresh):
    """Each suspect judged on the confirming rounds alone, for a difference the same way; `fresh[map]` = (before, after)."""
    judged = []
    for level, name, sign in suspects:
        a, b = ([r.get(name, 0) for r in side] for side in fresh[level])
        judged.append((level, name, statistics.fmean(a), statistics.fmean(b), p_value([a], [b], sign)))
    holds = few_enough_wrong([x[4] for x in judged])

    def verdict(n, a, b, h):
        said = word(n, a, b, h and matters(a, b))
        # worse in both stages, but not by enough for so few rounds: that is not the same as fine
        return "open" if said == "not confirmed" and matters(a, b) and word(n, a, b, True) == "worse" else said

    return sorted((verdict(n, a, b, h), m, n, a, b, p) for (m, n, a, b, p), h in zip(judged, holds))


# ---- building and playing ----

def git(*a, cwd=ROOT):
    return subprocess.run(["git", *a], cwd=cwd, check=True, capture_output=True, text=True).stdout.strip()


def build(rev, out):
    """The match runner of a revision (`None`: the working tree), built with this tree's harness. Its name says what is in it."""
    sha = git("rev-parse", "--verify", f"{rev}^{{commit}}") if rev else git("stash", "create") or git("rev-parse", "HEAD")
    harness = {p: (ROOT / p).read_bytes() for p in HARNESS}
    # (by the code's tree, not the commit: the same working tree is the same version tomorrow)
    code = git("rev-parse", f"{sha}^{{tree}}") + "".join(hashlib.sha256(b).hexdigest() for b in harness.values())
    key = hashlib.sha256(code.encode()).hexdigest()[:12]
    exe = out / "bin" / key
    if exe.exists():
        return key, exe
    # One checkout and one target folder for all, one revision after the other: cargo rebuilds what the checkout touched. (Two checkouts
    # that share a target folder take each other's crates for their own.)
    tree = out / "tree"
    if not tree.exists():
        git("worktree", "prune")
        git("worktree", "add", "--detach", str(tree), sha)
    git("checkout", "--force", "--detach", sha, cwd=tree)
    for p, b in harness.items():
        (tree / p).write_bytes(b)
    lib = tree / "crates/sim/src/lib.rs"
    text = lib.read_text()
    if "pub mod odd;" not in text:
        lib.write_text(text.replace("pub mod round_events;", "pub mod odd;\npub mod round_events;"))
    print(f"building {rev or 'the working tree'} ({sha[:9]})", file=sys.stderr, flush=True)
    env = {**os.environ, "CARGO_TARGET_DIR": str(out / "target")}
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "bytefield-sim", "--example", "tournament3"], cwd=tree, env=env, check=True)
    exe.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(out / "target/release/examples/tournament3", exe)
    return key, exe


class Rounds:
    """The rounds played so far, on disk by build, map and seed."""

    def __init__(self, game, mod, out, minutes, players, jobs):
        self.game, self.mod, self.out, self.minutes, self.players, self.jobs = game, mod, out, minutes, players, jobs
        self.failed, self.lock, self.done = set(), threading.Lock(), 0
        self.read = {}

    def folder(self, key, level, seed):
        return self.out / "rounds" / key / f"{self.mod}-{self.minutes:g}m-{self.players}p" / f"{level}-{seed}"

    def files(self, folder):
        return [next(iter(folder.glob(f"{sub}/*.json")), None) for sub in ("events", "odd")]

    def play_one(self, exe, folder, level, seed):
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
        # (none of the traces and switches the environment may have: they would be part of the round)
        env = {k: v for k, v in os.environ.items() if not k.startswith("BYTEFIELD_")}
        cmd = [exe, self.game, "--maps", f"{self.mod}:{level}", "--seeds", 1, "--first-seed", seed, "--minutes", self.minutes, "--players", self.players, "--threads", 1, "--events", "--odd", "--out", folder]
        with open(folder / "log.txt", "w") as log:
            code = subprocess.run([str(c) for c in cmd], stdout=log, stderr=log, env=env).returncode
        if code == 0 and all(self.files(folder)):
            (folder / "done").touch()
        else:
            with self.lock:
                self.failed.add(f"{level} seed {seed}: see {folder}/log.txt")
        return code == 0

    def play(self, versions, levels, seeds):
        """Plays what is missing of each version, `jobs` at a time, a seed on every map before the next."""
        todo = [(exe, f, m, s) for s in seeds for m in levels for key, exe in versions if not ((f := self.folder(key, m, s)) / "done").exists()]
        with ThreadPoolExecutor(self.jobs) as pool:
            for n, _ in enumerate(pool.map(lambda j: self.play_one(*j), todo), 1):
                if n % 10 == 0 or n == len(todo):
                    print(f"{n} of {len(todo)} rounds", file=sys.stderr, flush=True)

    def bytes_of(self, key, level, seed):
        f = self.folder(key, level, seed)
        return b"".join(p.read_bytes() for p in self.files(f)) if (f / "done").exists() else None

    def events(self, key, level, seed):
        f = self.folder(key, level, seed)
        if not (f / "done").exists():
            return None
        if f not in self.read:
            events, odd = (json.loads(p.read_text()) for p in self.files(f))
            self.read[f] = (metrics(events, odd), vehicles(events), [(x["class"], x["pos"]) for x in events["losses"] if how_lost(x, events["losses"]) == "alone"])
        return self.read[f]

    def pairs(self, keys, level, seeds):
        """What both versions have played: (before, after), each a list of rounds."""
        both = [(a, b) for s in seeds if (a := self.events(keys[0], level, s)) and (b := self.events(keys[1], level, s))]
        return [a for a, _ in both], [b for _, b in both]

    def untouched(self, keys, level, seeds):
        return all((a := self.bytes_of(keys[0], level, s)) is not None and a == self.bytes_of(keys[1], level, s) for s in seeds)


def all_levels(game, mod):
    found = {p.stem for p in Path(game).rglob("*") if p.suffix.lower() == ".rfa" and p.parent.name.lower() == "levels" and mod.lower() in (q.name.lower() for q in p.parents)}
    return sorted(n for n in found if not (n[-4:-3] == "_" and n[-3:].isdigit()))


# ---- the report ----

def spots(rounds):
    """The places where vehicles keep getting lost with nobody to blame: (class, where, how many)."""
    left, out = [x for r in rounds for x in r[2]], []
    while left:
        c, at = max(left, key=lambda x: sum(y[0] == x[0] and near(x[1], y[1], SPOT_M) for y in left))
        here = [y for y in left if y[0] == c and near(at, y[1], SPOT_M)]
        if len(here) < 3:
            break
        out.append((c, [round(v) for v in at], len(here)))
        left = [y for y in left if y not in here]
    return out


def num(x):
    return f"{x:.0f}" if x >= 100 else f"{x:.1f}" if x >= 1 or x == 0 else f"{x:.2f}"


def table(head, rows):
    return "\n".join(["| " + " | ".join(head) + " |", "|" + "|".join("---" if i == 0 else "---:" for i in range(len(head))) + "|"] + ["| " + " | ".join(str(c) for c in r) + " |" for r in rows])


def report(names, rounds, keys, levels, untouched, seeds, suspects, judged, together, confirmed):
    out = [f"# Bots: {names[0]} against {names[1]}", ""]
    touched = [m for m in levels if m not in untouched]
    out += [f"{len(levels)} maps, {len(seeds)} rounds each per version, {rounds.minutes:g} minutes, {rounds.players} bots. Every round identical on {len(untouched)} maps" + (f": {', '.join(untouched)}." if untouched else "."), ""]
    out += ["## Verdict", ""]
    if judged:
        words = {"worse": "**WORSE**", "better": "better"}
        out += [f"Judged on {confirmed} other rounds a map per version, per round:", "", table(("map", "what", "before", "after", "p", "verdict"), [(m, n, num(a), num(b), f"{p:.3f}", words.get(v, v)) for v, m, n, a, b, p in judged if v not in ("not confirmed", "open")] or [("nothing", "", "", "", "", "")]), ""]
        if maybe := [x for x in judged if x[0] == "open"]:
            out += ["**Not settled:** worse in both stages, but it may still be luck. More rounds tell: `--maps " + ",".join(sorted({x[1] for x in maybe})) + f" --confirm {3 * confirmed}`.", "", table(("map", "what", "before", "after", "p"), [(m, n, num(a), num(b), f"{p:.3f}") for _, m, n, a, b, p in maybe]), ""]
        if n := sum(v[0] == "not confirmed" for v in judged):
            out += [f"{n} more looked different at first and could not be told from luck.", ""]
    elif suspects:
        out += ["Suspects, not confirmed (`--confirm 0`):", "", *(f"- {m}: {n}" for m, n, _ in suspects), ""]
    else:
        out += ["Nothing looks different." if touched else "No round changed at all.", ""]
    if not touched:
        return "\n".join(out)
    sides = [[r for m in touched for r in rounds.pairs(keys, m, seeds)[i]] for i in (0, 1)]
    said = lambda v: "" if v == "not confirmed" else "**WORSE**" if v == "worse" else v
    out += [f"## All {len(touched)} maps it touched together, per round ({len(sides[0])} rounds per version)", ""]
    out += [table(("what", "before", "after", "change", "p", "verdict"), [(n, num(a), num(b), f"{100 * (b - a) / a:+.0f} %" if a else "new", f"{p:.3f}", said(v)) for v, n, a, b, p in together]), ""]
    tot = lambda i, n, m: sum(r[0].get(n, 0) for r in rounds.pairs(keys, m, seeds)[i])
    cols = ("kills by plane", "planes lost", "planes lost: alone", "planes lost: collision", "kills by tank", "tanks lost", "flags taken")
    out += ["## Map by map (before → after)", "", table(("map", *cols), [(m, *(f"{num(tot(0, n, m))} → {num(tot(1, n, m))}" for n in cols)) for m in touched]), ""]
    v = [{}, {}]
    for i in (0, 1):
        for r in sides[i]:
            for name, x in r[1].items():
                v[i][name] = [p + q for p, q in zip(v[i].get(name, [0, 0, 0.0]), x)]
    out += ["## Vehicle by vehicle (before → after)", "", table(("vehicle", "kills", "lost", "minutes crewed"), [(n, *(f"{num(a[k])} → {num(b[k])}" for k in range(3))) for n in sorted(set(v[0]) | set(v[1])) for a, b in [(v[0].get(n, [0, 0, 0]), v[1].get(n, [0, 0, 0]))]]), ""]
    rows = [(m, c, at, n, sum(x[0] == c and near(x[1], at, SPOT_M) for r in before for x in r[2])) for m in touched for before, after in [rounds.pairs(keys, m, [*seeds, *range(CONFIRM_FROM, CONFIRM_FROM + confirmed)])] for c, at, n in spots(after)]
    if rows:
        out += ["## Places where the new version keeps losing vehicles with nobody to blame", "", table(("map", "what", "where", "after", "before"), rows), ""]
    return "\n".join(out)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("game")
    p.add_argument("before")
    p.add_argument("after", nargs="?")
    p.add_argument("--maps", help="these only (commas); without it, all the mod's")
    p.add_argument("--mod", default="bf1942")
    p.add_argument("--seeds", type=int, default=6)
    p.add_argument("--confirm", type=int, default=8)
    p.add_argument("--minutes", type=float, default=8)
    p.add_argument("--players", type=int, default=32)
    p.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    p.add_argument("--out", type=Path, default=ROOT / "data/out/bots_compare")
    p.add_argument("--check", type=int, default=2, metavar="N", help="play N of the rounds again and see that they come out the same")
    a = p.parse_args()
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    levels = a.maps.split(",") if a.maps else all_levels(a.game, a.mod)
    if not levels:
        sys.exit(f"no levels of {a.mod} in {a.game}")
    versions = [build(r, out) for r in (a.before, a.after)]
    keys = [k for k, _ in versions]
    names = [a.before, a.after or "the working tree"]
    rounds = Rounds(a.game, a.mod, out, a.minutes, a.players, a.jobs)
    seeds = range(1, a.seeds + 1)
    # (a map whose first two rounds are the same to the last bit was not touched: it plays no more)
    rounds.play(versions, levels, seeds[:2])
    untouched = [m for m in levels if rounds.untouched(keys, m, seeds[:2])]
    touched = [m for m in levels if m not in untouched]
    rounds.play(versions, touched, seeds[2:])
    for level, seed in [(m, s) for s in seeds for m in touched][: a.check]:
        want = rounds.bytes_of(keys[1], level, seed)
        again = out / "again"
        if want is not None and rounds.play_one(versions[1][1], again, level, seed) and b"".join(f.read_bytes() for f in rounds.files(again)) != want:
            sys.exit(f"{level} seed {seed} came out differently the second time: the simulation is not deterministic, and no comparison holds")
    screened = {m: tuple([r[0] for r in side] for side in rounds.pairs(keys, m, seeds)) for m in touched}
    screened = {m: s for m, s in screened.items() if s[0]}
    suspects = [x for m, s in screened.items() for x in suspects_of(m, *s)]
    together = overall(list(screened.values()))
    judged = []
    if a.confirm and suspects:
        fresh = range(CONFIRM_FROM, CONFIRM_FROM + a.confirm)
        maps = sorted({x[0] for x in suspects})
        print(f"{len(suspects)} suspects on {len(maps)} maps", file=sys.stderr, flush=True)
        rounds.play(versions, maps, fresh)
        played = {m: tuple([r[0] for r in side] for side in rounds.pairs(keys, m, fresh)) for m in maps}
        judged = verdicts([x for x in suspects if played[x[0]][0]], played)
    text = report(names, rounds, keys, levels, untouched, seeds, suspects, judged, together, a.confirm)
    if rounds.failed:
        text += "\n## Rounds that failed\n\n" + "\n".join(f"- {f}" for f in sorted(rounds.failed)) + "\n"
    (out / f"report-{keys[0]}-{keys[1]}.md").write_text(text)
    print(text)
    sys.exit(2 if rounds.failed else 1 if any(v[0] == "worse" for v in judged + together) else 0)


if __name__ == "__main__":
    main()
