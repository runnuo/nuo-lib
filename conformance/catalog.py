"""One versioned input for the test selector, scenario matrix and gates."""
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1]
ID = re.compile(r"[a-z][a-z0-9-]*")
BINARY = re.compile(r"[a-z0-9_-]+(?:::(?:bin/)?[a-z0-9_-]+)?")
TEST = re.compile(r"[A-Za-z_0-9]+(?:::[A-Za-z_0-9]+)*")
TIERS = ("contract", "runtime", "reference")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate key: {key}")
        result[key] = value
    return result


def fields(row, expected, path):
    require(isinstance(row, dict) and set(row) == set(expected.split()),
            f"{path}: expected fields {expected}")


def label(value, path):
    require(isinstance(value, str) and value.strip() and value.isprintable() and "|" not in value,
            f"{path}: expected non-empty single-line text")


def references(names, pool, path, allow_empty=False):
    require(isinstance(names, list) and (names or allow_empty), f"{path}: invalid list")
    for name in names:
        require(isinstance(name, str) and name in pool, f"{path}: unknown reference {name!r}")
    require(len(names) == len(set(names)), f"{path}: duplicate reference")


def validate(data):
    fields(data, "version suites probes capabilities scenarios", "catalog")
    require(type(data["version"]) is int and data["version"] == 1, "unsupported catalog version")
    for section in ("suites", "probes", "capabilities", "scenarios"):
        rows = data[section]
        require(isinstance(rows, dict) and rows and all(ID.fullmatch(k) for k in rows),
                f"{section}: expected non-empty ID map")
    suites, probes = data["suites"], data["probes"]
    for name, row in suites.items():
        optional = [k for k in ("roots", "clients") if isinstance(row, dict) and k in row]
        fields(row, "workspace fixtures " + " ".join(optional), name)
        require(isinstance(row["workspace"], str) and ID.fullmatch(row["workspace"]),
                f"{name}: invalid workspace")
        roots = row.get("roots", {})
        require(isinstance(roots, dict) and all(
            re.fullmatch(r"NUO_[A-Z]+_ROOT", var) and isinstance(repo, str) and ID.fullmatch(repo)
            for var, repo in roots.items()), f"{name}: invalid workspace bindings")
        require(isinstance(row["fixtures"], list)
                and all(isinstance(f, str) and ID.fullmatch(f) for f in row["fixtures"])
                and len(set(row["fixtures"])) == len(row["fixtures"]), f"{name}: invalid fixtures")
        if "clients" in row:
            references(row["clients"], suites, name)
    for name, row in suites.items():
        for client in row.get("clients", []):
            require(not suites[client].get("clients") and suites[client]["workspace"] != row["workspace"],
                    f"{name}: invalid client suite")
    seen = set()
    for name, row in probes.items():
        client = isinstance(row, dict) and "client" in row
        fields(row, "suite binary test assertion" + (" client" if client else ""), name)
        references([row["suite"]], suites, name)
        for key, pattern in (("binary", BINARY), ("test", TEST)):
            require(isinstance(row[key], str) and pattern.fullmatch(row[key]), f"{name}: invalid {key}")
        label(row["assertion"], name)
        if client:
            references([row["client"]], suites[row["suite"]].get("clients", []), name)
        workspace = suites[row.get("client", row["suite"])]["workspace"]
        identity = (workspace, row["binary"], row["test"])
        require(identity not in seen, f"{name}: same test counted twice")
        seen.add(identity)
    require({r["suite"] for r in probes.values()} == set(suites), "unused suite")
    for name, row in suites.items():
        if "clients" in row:
            actual = {p.get("client") for p in probes.values() if p["suite"] == name}
            require(actual == {None, *row["clients"]}, f"{name}: missing producer or client checks")

    used = {tier: set() for tier in TIERS}
    for name, row in data["capabilities"].items():
        fields(row, "name contract runtime gap", name)
        label(row["name"], name)
        if row["gap"] is not None:
            label(row["gap"], name)
        for tier in TIERS[:2]:
            references(row[tier], probes, name, allow_empty=True)
            used[tier].update(row[tier])
        complete = bool(row["contract"] and row["runtime"])
        require(complete == (row["gap"] is None),
                f"{name}: mark a gap exactly when a layer is missing")
    referenced = set()
    for name, row in data["scenarios"].items():
        fields(row, "name requires reference acceptance", name)
        for key in ("name", "acceptance"):
            label(row[key], name)
        references(row["requires"], data["capabilities"], name)
        referenced.update(row["requires"])
        references(row["reference"], probes, name, allow_empty=True)
        used["reference"].update(row["reference"])
    require(referenced == set(data["capabilities"]), "unused capability")
    require(set.union(*used.values()) == set(probes), "unused probe")
    require(sum(map(len, used.values())) == len(probes), "one test cannot prove multiple levels")
    return data


def load(path=ROOT / "conformance" / "catalog.json"):
    return validate(json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique))
