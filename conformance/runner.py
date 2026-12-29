"""Run exact tests and reconcile fresh nextest JUnit results with the catalog."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib
import xml.etree.ElementTree as ET

from .catalog import ROOT, require, unique

RUN_ERRORS = (OSError, ValueError, ET.ParseError, subprocess.SubprocessError)


def workspace_path(name):
    """Use linked hosts for local runs and plain sibling checkouts in CI."""
    if name == "nuo-lib":
        return ROOT
    if name in {"nuo-server", "nuo-cli", "nuo-desktop"}:
        local = ROOT.parent / f"{name}-local"
        if local.is_dir():
            return local
    return ROOT.parent / name


def verify_counts(node, cases):
    counts = {"tests": len(cases)}
    for tag, key in [("skipped", "skipped"), ("error", "errors"), ("failure", "failures")]:
        counts[key] = sum(case.find(tag) is not None for case in cases)
    for key, count in counts.items():
        require(node.get(key) == str(count), f"inconsistent JUnit {key} count")
    require(node.get("disabled", "0") == "0", "disabled tests in JUnit")


def case_status(case):
    if case.find("skipped") is not None or case.get("status", "run") != "run":
        return "skipped"
    if case.get("disabled", "false") != "false" or any(
        element.tag not in ("system-out", "system-err", "properties") for element in case
    ):
        return "failed"
    return "passed"


def reconcile(probes, path, exit_code):
    """A successful process alone cannot prove a case ran."""
    expected = {(p["binary"], p["test"]): key for key, p in probes.items()}
    root = ET.parse(path).getroot()
    require(root.tag == "testsuites", "unexpected JUnit document")
    verify_counts(root, root.findall("testsuite/testcase"))
    outcomes, seen = {}, set()
    for suite in root.findall("testsuite"):
        verify_counts(suite, suite.findall("testcase"))
        for case in suite.findall("testcase"):
            pair = (suite.get("name"), case.get("name"))
            require(pair not in seen, f"duplicate result {pair}")
            seen.add(pair)
            require(case.get("classname") == pair[0], f"inconsistent binary {pair}")
            status = case_status(case)
            # Nextest emits setup scripts as separate suites. They may block
            # the run but never count as evidence for a scenario.
            if pair[1] and pair[0] == f"@setup-script:{pair[1]}":
                require(status == "passed", f"unsuccessful setup {pair}")
                continue
            require(pair in expected, f"unexpected result {pair}")
            outcomes[expected[pair]] = status
    for key in probes:
        outcomes.setdefault(key, "missing")
    # A setup/teardown or process failure with superficially green test rows
    # cannot be used for promotion.
    if not any(status == "failed" for status in outcomes.values()):
        require(exit_code == 0 and all(root.get(k) == "0" for k in ("errors", "failures")),
                f"nextest did not complete successfully (exit {exit_code})")
    return outcomes


def lock_state(path):
    """Identify path dependencies and pins without disclosing local paths or Git URLs."""
    try:
        raw = (path / "Cargo.lock").read_bytes()
        packages = tomllib.loads(raw.decode())["package"]
    except (OSError, ValueError, KeyError):
        return None
    sources = {}
    for package in packages:
        name = package["name"]
        if name not in {"nuo-protocol", "nuo-ui-view", "nuo-agent", "nuo-tool-sdk", "nuo-app-sdk",
                        "optics-app", "netune"}:
            continue
        source = package.get("source")
        revision = re.search(r"#([a-f0-9]{40,64})$", source or "")
        origin = revision[1] if revision else ("external" if source else "path")
        sources.setdefault(name, []).append({"version": package["version"], "origin": origin})
    return {"sha256": hashlib.sha256(raw).hexdigest(), "packages": sources}


def git_state(path):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=path, text=True,
                                       stderr=subprocess.DEVNULL).strip()
    try:
        commit = git("rev-parse", "HEAD")
        dirty = bool(git("status", "--porcelain", "--untracked-files=normal"))
    except (OSError, subprocess.CalledProcessError):
        commit = dirty = None
    return {"commit": commit, "dirty": dirty, "lock": lock_state(path)}


def native_target(metadata):
    platforms = metadata.get("rust-build-meta", {}).get("platforms", {})
    host = platforms.get("host", {}).get("platform", {}).get("triple")
    require(host and isinstance(platforms.get("targets"), list), "missing nextest platform metadata")
    require(all(t.get("platform", {}).get("triple") == host for t in platforms["targets"]),
            "cross-target runs cannot supply native evidence")
    return host


def build_tests(workspace, env, probes, path):
    packages = sorted({p["binary"].split("::")[0] for p in probes.values()})
    command = ["cargo", "nextest", "list", "--locked", "--list-type", "binaries-only",
               "--message-format", "json", *(arg for pkg in packages for arg in ("-p", pkg))]
    with path.open("wb") as file:
        subprocess.run(command, cwd=workspace, env=env, stdout=file, check=True)
    host = native_target(json.loads(path.read_bytes()))
    runner = "CARGO_TARGET_" + host.upper().replace("-", "_") + "_RUNNER"
    require(not env.get(runner), "external target runners cannot supply native evidence")


def nextest(probes, profile, binaries):
    expr = " | ".join(f"(binary_id(={p['binary']}) & test(={p['test']}))" for p in probes.values())
    return ["cargo", "nextest", "run", "--binaries-metadata", str(binaries),
            "--tool-config-file", f"conformance:{profile}", "--profile", "conformance",
            "--no-tests", "fail", "--run-ignored", "all", "--no-fail-fast",
            "--retries", "0", "-E", expr]


def run_suite(spec, probes, evidence=None):
    workspace = workspace_path(spec["workspace"])
    require((workspace / "Cargo.toml").is_file(), f"missing workspace {spec['workspace']}")
    env = os.environ.copy()
    env.pop("NUO_TEST_CLIENT_EVIDENCE", None)
    if evidence is not None:
        env["NUO_TEST_CLIENT_EVIDENCE"] = str(evidence)
    for key, project in spec.get("roots", {}).items():
        env[key] = str(workspace_path(project))
    env["NUO_CONFORMANCE_FIXTURES"] = str(ROOT / "crates" / "nuo-conformance" / "vectors")
    with tempfile.TemporaryDirectory(prefix="nuo-conformance-") as temp:
        scratch = Path(temp).resolve()
        for fixture in spec["fixtures"]:
            stage = ROOT / "examples" / fixture / "stage.py"
            destination = scratch / fixture
            subprocess.run([sys.executable, str(stage), str(destination)],
                           cwd=ROOT, check=True, env=env)
            env[f"NUO_TEST_{fixture.upper().replace('-', '_')}_EXT"] = str(destination)
        junit = scratch / "results.xml"
        config = scratch / "profile.toml"
        config.write_text(
            "[profile.conformance.junit]\n"
            f"path = {json.dumps(junit.as_posix(), ensure_ascii=False)}\n"
            "store-success-output = false\nstore-failure-output = false\n", encoding="utf-8")
        binaries = scratch / "binaries.json"
        build_tests(workspace, env, probes, binaries)
        result = subprocess.run(nextest(probes, config, binaries), cwd=workspace, env=env)
        return reconcile(probes, junit, result.returncode)


def run_installed(suites, spec, probes):
    """Produce fresh receipts once. Both clients get identical private copies."""
    with tempfile.TemporaryDirectory(prefix="nuo-receipts-") as temp:
        scratch = Path(temp).resolve()
        producer = scratch / "host"
        producer.mkdir()
        host = {k: p for k, p in probes.items() if "client" not in p}
        results = run_suite(spec, host, producer)
        if any(results.get(key) != "passed" for key in host):
            return results

        receipts = {}
        for filename in ("setup.json", "answer.json", "view.json"):
            path = producer / filename
            require(not path.is_symlink() and path.is_file(), f"missing receipt {filename}")
            raw = path.read_bytes()
            receipt = json.loads(raw, object_pairs_hook=unique)
            require(isinstance(receipt, dict) and receipt, f"invalid receipt {filename}")
            receipts[filename] = raw

        for client in spec["clients"]:
            checks = {k: p for k, p in probes.items() if p.get("client") == client}
            try:
                folder = scratch / client
                folder.mkdir()
                for filename, raw in receipts.items():
                    (folder / filename).write_bytes(raw)
                results.update(run_suite(suites[client], checks, folder))
            except RUN_ERRORS as error:
                print(f"[installed/{client}] {error}", file=sys.stderr)
                results.update(dict.fromkeys(checks, "error"))
        return results


def execute(catalog, selected):
    outcomes = {key: "not_run" for key in catalog["probes"]}
    workspaces = {"nuo-lib": git_state(ROOT)}
    for name in selected:
        spec = catalog["suites"][name]
        for participant in (name, *spec.get("clients", [])):
            source = catalog["suites"][participant]
            for project in (source["workspace"], *source.get("roots", {}).values()):
                if project not in workspaces:
                    workspaces[project] = git_state(workspace_path(project))
        probes = {k: v for k, v in catalog["probes"].items() if v["suite"] == name}
        print(f"[{name}] {len(probes)} cases", file=sys.stderr, flush=True)
        try:
            if spec.get("clients"):
                outcomes.update(run_installed(catalog["suites"], spec, probes))
            else:
                outcomes.update(run_suite(spec, probes))
        except RUN_ERRORS as error:
            print(f"[{name}] {error}", file=sys.stderr)
            outcomes.update(dict.fromkeys(probes, "error"))
    return outcomes, workspaces
