"""Enforce nuo-lib boundaries using this workspace's own Cargo graph."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ALLOWED = {
    "nuo-app-sdk": [],
    "nuo-conformance": ["nuo-app-sdk", "nuo-protocol", "nuo-tool-sdk"],
    "nuo-file-walk": [],
    "nuo-host": ["nuo-protocol"],
    "nuo-model-wire": ["nuo-protocol", "nuo-tool-sdk"],
    "nuo-protocol": ["nuo-ui-view"],
    "nuo-provider-sdk": [],
    "nuo-tool-macros": [],
    "nuo-ui-view": [],
    "nuo-tool-sdk": ["nuo-protocol", "nuo-tool-macros", "nuo-ui-view"],
}


def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, text=True)


packages = json.loads(cargo("metadata", "--locked", "--no-deps", "--format-version", "1"))["packages"]
names = {p["name"] for p in packages}
if names != ALLOWED.keys():
    raise SystemExit(f"unreviewed workspace membership change: {names ^ ALLOWED.keys()}")
for package in packages:
    name = package["name"]
    deps = package["dependencies"]
    for dep in deps:
        target = dep["name"]
        if name == "nuo-protocol" and dep["kind"] != "dev" and target in {
            "netune", "tokio", "tracing-subscriber", "tracing-appender"
        }:
            raise SystemExit(f"protocol cannot depend on {target}")
        if not target.startswith("nuo-"):
            continue
        if target not in ALLOWED[name]:
            raise SystemExit(f"forbidden dependency: {name} -> {target}")
        source = ROOT
        if dep.get("path") != str(source / "crates" / target):
            raise SystemExit(f"{name} must use the local source of {target}")

tree = cargo("tree", "--locked", "--workspace", "-e", "normal", "--prefix", "none")
resolved = {line.split()[0] for line in tree.splitlines() if line.strip()}
forbidden = resolved.intersection(["nuo-agent", "nuo-context", "nuo-workspace", "nuo-model-routing", "nuo-agent-tools", "nuo-skills", "nuo-tool-execution", "nuo-authorization", "nuo-server", "nuo-plugin-host", "nuo-sessions", "nuo-wire-server", "nuo-persistence"])
if forbidden:
    raise SystemExit(f"forbidden runtime dependencies: {sorted(forbidden)}")
print(f"{len(names)} nuo-lib workspace packages passed dependency checks")
