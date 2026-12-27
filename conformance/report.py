"""Project observed results into cumulative, scenario-specific evidence levels."""
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
import platform
import sys

from .catalog import ROOT, TIERS, references, require, unique


STATUS = {"passed": "passed", "failed": "failed", "error": "error", "missing": "missing",
          "skipped": "skipped", "not_run": "not run"}
TARGETS = ("linux", "darwin", "win32")
LABELS = {"linux": "Linux", "darwin": "macOS", "win32": "Windows"}


def assess(catalog, outcomes):
    require(set(outcomes) == set(catalog["probes"]), "incomplete outcome set")
    require(set(outcomes.values()) <= set(STATUS), "unknown outcome")
    result = {}
    for key, scenario in catalog["scenarios"].items():
        capabilities = {k: catalog["capabilities"][k] for k in scenario["requires"]}
        levels = {}
        for tier in TIERS:
            if tier == "reference":
                expected = set(scenario[tier])
                gaps = [] if expected else ["reference"]
            else:
                expected = {p for cap in capabilities.values() for p in cap[tier]}
                gaps = [k for k, cap in capabilities.items() if not cap[tier]]
            levels[tier] = {
                "required": sorted(expected),
                "gaps": gaps,
                "unmet": sorted(p for p in expected if outcomes[p] != "passed"),
            }
        # No tier can substitute for an unproven prerequisite. L4 also needs
        # independent native, safety, resilience, load and real-model evidence.
        grade = 0
        for tier in levels.values():
            if tier["unmet"] or tier["gaps"]:
                break
            grade += 1
        observed = {outcomes[p] for tier in levels.values() for p in tier["required"]}
        if observed - {"passed", "not_run"}:
            state = "failed"
        elif "not_run" in observed:
            state = "partial" if "passed" in observed else "not_run"
        elif grade < 2:
            state = "gap"
        else:
            state = "verified"
        result[key] = {"level": grade, "state": state, "evidence": levels}
    return result


def materials(catalog):
    """Index the inputs. Only a matched test result can attest to an entire suite."""
    digest = hashlib.sha256(json.dumps(catalog, sort_keys=True).encode())
    vectors = {}
    adapters = {p["test"]: key for key, p in catalog["probes"].items() if p["suite"] == "contracts"}
    for path in sorted((ROOT / "crates/nuo-conformance/vectors").glob("*.json")):
        raw = path.read_bytes()
        digest.update(path.name.encode())
        digest.update(raw)
        doc = json.loads(raw, object_pairs_hook=unique)
        require(isinstance(doc, dict) and doc.get("suite") == path.stem and path.stem in adapters,
                f"{path.name}: missing matching contract test")
        cases = doc.get("cases")
        require(isinstance(cases, list) and cases and all(
            isinstance(c, dict) and isinstance(c.get("id"), str) and c["id"].strip() for c in cases
        ), f"{path.name}: invalid cases")
        ids = [case["id"] for case in cases]
        require(len(set(ids)) == len(ids), f"{path.name}: duplicate case ID")
        vectors[path.stem] = {"probe": adapters[path.stem], "case_ids": ids}
    require(vectors, "no contract vectors found")
    return {"catalog_and_vectors_sha256": digest.hexdigest(), "vectors": vectors}


def report(catalog, outcomes, workspaces, selected, gates):
    selected = list(selected)
    references(selected, catalog["suites"], "selected suites")
    outcomes = {key: outcomes[key] if probe["suite"] in selected else "not_run"
                for key, probe in catalog["probes"].items()}
    scenarios = assess(catalog, outcomes)
    failed = [k for k, p in catalog["probes"].items()
              if p["suite"] in selected and outcomes[k] != "passed"]
    unmet = [f"{key}=L{level}" for key, level in gates.items() if scenarios[key]["level"] < level]
    return {
        "version": 1, "finished_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "platform": sys.platform, "architecture": platform.machine(),
        **materials(catalog),
        "workspaces": workspaces, "suites": list(selected),
        "catalog": catalog, "probes": outcomes, "scenarios": scenarios, "required": gates,
        "failed_probes": failed, "unmet_requirements": unmet,
        "ok": bool(selected) and not failed and not unmet,
    }


def markdown(data):
    catalog, results, system = data["catalog"], data["probes"], data["platform"]
    targets = TARGETS if system in TARGETS else (*TARGETS, system)
    counts = Counter(results.values())
    summary = ", ".join(f"{n} {STATUS[k]}" for k, n in sorted(counts.items()))
    title = "Passed" if data["ok"] else "Failed"
    lines = ["# Nuo Scenario Evidence Report", "",
             f"{data['finished_utc']} · {LABELS.get(system, system)} · {data['architecture']}", "",
             f"**Run {title}** — {summary}.", "",
             "Covers only the selected suites. L0 indicates incomplete contract evidence, L1 means contract checks passed, "
             "L2 adds runtime verification, and L3 adds standalone plugin end-to-end verification. Platforms not run are marked —.",
             "Simulated models verify only the call chain. This report does not grant L4 production certification.", ""]
    if data["required"]:
        lines += ["Required: " + ", ".join(f"`{k}=L{v}`" for k, v in data["required"].items()) + ".", ""]
    if data["unmet_requirements"]:
        lines += ["**Unmet requirements:** " + ", ".join(data["unmet_requirements"]), ""]
    lines += ["## Scenario Matrix", "",
              "| Scenario | " + " | ".join(LABELS.get(t, t) for t in targets) + " | Acceptance Scope | Next Gap |",
              "| --- |" + " ---: |" * len(targets) + " --- | --- |"]
    for key, status in data["scenarios"].items():
        spec = catalog["scenarios"][key]
        level = status["level"]
        grade = f"L{level}" if status["state"] != "not_run" else "—"
        if status["state"] == "failed":
            grade += " ⚠"
        cells = " | ".join(grade if t == system else "—" for t in targets)
        reasons = []
        if level < len(TIERS):
            blocked = status["evidence"][TIERS[level]]
            for gap in blocked["gaps"]:
                reasons.append("missing standalone plugin test" if gap == "reference" else catalog["capabilities"][gap]["gap"])
            reasons += [f"{p} {STATUS[results[p]]}" for p in blocked["unmet"]]
        else:
            reasons.append("pending independent production acceptance")
        lines.append(f"| {spec['name']} `{key}` | {cells} | {spec['acceptance']} | {', '.join(reasons)} |")
    lines += ["", "## Capabilities and Tests", "", "| Capability | Contract | Runtime | Gap |", "| --- | --- | --- | --- |"]
    for cap in catalog["capabilities"].values():
        lines.append(f"| {cap['name']} | {', '.join(cap['contract']) or '—'} | "
                     f"{', '.join(cap['runtime']) or '—'} | {cap['gap'] or '—'} |")
    lines += ["", "## Probe Results", "", "| Probe | Suite | Result | Defined Assertion |", "| --- | --- | --- | --- |"]
    for key, probe in catalog["probes"].items():
        lines.append(f"| `{key}` | {probe['suite']} | {STATUS[results[key]]} | {probe['assertion']} |")
    lines += ["", "## Contract Test Vectors", "", "Each vector set is executed by a single probe; individual cases within a set are not counted as separate probes.", "",
              "| Dataset | Cases | Probe | Result |", "| --- | ---: | --- | --- |"]
    for name, vector in data["vectors"].items():
        key = vector["probe"]
        lines.append(f"| `{name}` | {len(vector['case_ids'])} | `{key}` | {STATUS[results[key]]} |")
    lines += ["", "## Provenance", "", f"Catalog and contract vectors digest: `{data['catalog_and_vectors_sha256']}`", "",
              "Path dependencies include workspace members and local patches. Lockfile digests and key package versions are recorded in the JSON report.", ""]
    for project, source in data["workspaces"].items():
        suffix = {None: "status unknown", True: "uncommitted changes", False: "clean working tree"}[source["dirty"]]
        lock = source["lock"]
        origins = sorted({p["origin"] for name, entries in lock["packages"].items()
                          if name.startswith("nuo-") for p in entries}) if lock else []
        summary = ", ".join({"path": "path dependency", "external": "external version"}.get(k, k) for k in origins)
        lines.append(f"- {project} `{source['commit'] or 'unknown'}` ({suffix}; Nuo deps: {summary or 'unknown'})")
    return "\n".join(lines) + "\n"
