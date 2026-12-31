"""`tools/bots_compare.py`: what it counts in a round, and what it takes for a difference. Made-up rounds, no game data."""

import importlib.util
import random
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("bots_compare", Path(__file__).parents[2] / "tools/bots_compare.py")
bc = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(bc)


def death(team=1, mount="foot", killer=9, killer_team=2, killer_mount="foot", kit="X_Scout", killer_kit="X_AT", killer_vehicle=None):
    return {"team": team, "player": 1, "mount": mount, "kit": kit, "killer": killer, "killer_team": killer_team, "killer_mount": killer_mount, "killer_kit": killer_kit, "killer_vehicle": killer_vehicle}


def loss(t, pos, source="crash", cls="plane", by_team=None, by_mount=None):
    return {"t": t, "team": 1, "class": cls, "vehicle": "P1", "pos": pos, "source": source, "by_team": by_team, "by_mount": by_mount, "by_kit": "X_Engineer"}


def test_what_a_round_counts():
    events = {
        "deaths": [death(), death(mount="tank", killer_mount="plane", killer_vehicle="P1"), death(killer=None, killer_team=None), death(killer_team=1)],
        "losses": [loss(10, [0, 0, 0]), loss(10.2, [5, 0, 5]), loss(50, [0, 0, 0]), loss(60, [9, 9, 9], "hit", "tank", 2)],
        "captures": [{"to": 1}, {"to": 0}],
        "time": [[1, "plane", "P1", 120], [2, "foot", "X_Medic", 60]],
    }
    m = bc.metrics(events, {"events": [{"kind": "hopping", "dur": 7}]})
    assert (m["kills"], m["kills by antitank"], m["kills by plane"], m["killed as scout"], m["killed as tank"]) == (2, 1, 1, 1, 1)
    assert m["deaths with no killer: on foot"] == 1 and m["kills of its own side"] == 1
    assert (m["planes lost: collision"], m["planes lost: alone"], m["tanks lost: shot"], m["vehicles destroyed by engineer"]) == (2, 1, 1, 1)
    assert m["flags taken"] == 1 and m["minutes as plane"] == 2 and m["minutes as medic"] == 1 and m["odd: hopping, s"] == 7
    assert bc.vehicles(events)["P1"] == [1, 4, 2.0]


def rounds(rng, mean, n):
    return [{"planes lost: alone": max(0, round(rng.gauss(mean, 1.5))), "kills": round(rng.gauss(80, 12))} for _ in range(n)]


def judge(seed, before, after):
    rng = random.Random(seed)
    suspects = bc.suspects_of("M", rounds(rng, before, 4), rounds(rng, after, 4))
    return [v[0] for v in bc.verdicts(suspects, {"M": (rounds(rng, before, 8), rounds(rng, after, 8))})]


def test_a_regression_is_found_and_an_improvement_is_not_one():
    assert sum(judge(s, 1, 6) == ["worse"] for s in range(20)) >= 17
    assert not any("worse" in judge(s, 6, 1) for s in range(20))
    assert any(judge(s, 6, 1) == ["better"] for s in range(20))


def test_the_same_bots_with_other_luck_are_left_alone():
    assert sum("worse" in judge(s, 3, 3) for s in range(60)) <= 3


def test_over_all_the_maps_a_small_change_shows_and_luck_does_not():
    said = []
    for seed in range(20):
        rng = random.Random(seed)
        kills = lambda mean: [{"kills by tank": rng.gauss(mean, 6), "kills by scout": rng.gauss(30, 6)} for _ in range(3)]
        said.append({n: v for v, n, *_ in bc.overall([(kills(m), kills(m + 8)) for m in (10, 20, 40, 60, 30, 25)])})
    assert sum(s["kills by tank"] == "changed" for s in said) >= 18
    assert sum(s["kills by scout"] == "changed" for s in said) <= 4


def test_the_same_numbers_are_no_difference():
    same = [{"kills": 5}] * 3
    assert bc.overall([(same, same)])[0][0] == "not confirmed" and bc.suspects_of("M", same, same) == []


def test_places_where_vehicles_keep_getting_lost():
    r = ({}, {}, [("plane", [100, 5, 100]), ("plane", [110, 5, 95]), ("tank", [100, 5, 100])])
    assert bc.spots([r, r]) == [("plane", [100, 5, 100], 4)]


def test_kits_by_name():
    assert [bc.kit_of(n) for n in ("German_AT_Desert", "US_Scout", "Rus_Anti_Tank", "GB_Medic", "X_Engineer", None)] == ["antitank", "scout", "antitank", "medic", "engineer", "other kit"]


def test_what_stays_doubtful_is_said():
    """Midway's planes lost alone, before and after a change that did harm: too few rounds to prove it, and not to be passed over."""
    before = [{"planes lost: alone": n} for n in (9, 0, 1, 2, 3, 5, 1, 1)]
    after = [{"planes lost: alone": n} for n in (8, 9, 3, 2, 8, 2, 1, 3)]
    suspect = [("Midway", "planes lost: alone", 1)]
    assert bc.verdicts(suspect, {"Midway": (before, after)})[0][0] == "open"
    assert bc.verdicts(suspect, {"Midway": (after, before)})[0][0] == "not confirmed"
