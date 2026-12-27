"""Collect fresh evidence. Reports are outputs, never test inputs."""
import argparse
import json
from pathlib import Path
import sys
import tempfile

from .catalog import ROOT, load, require
from .report import markdown, materials, report
from .runner import execute


def requirements(entries, catalog):
    gates = {}
    for entry in entries:
        key, _, level = entry.partition("=")
        require(key in catalog["scenarios"] and level in ("L1", "L2", "L3", "L4"),
                f"invalid requirement {entry!r}, expected SCENARIO=L1..L4")
        require(key not in gates, f"duplicate requirement {key!r}")
        gates[key] = int(level[1])
    return gates


def main():
    catalog = load()
    parser = argparse.ArgumentParser(description=__doc__)
    select = parser.add_mutually_exclusive_group()
    select.add_argument("--all", action="store_true", help="run all suites in sibling workspaces")
    select.add_argument("--suite", action="append", choices=list(catalog["suites"]),
                        help="repeat to combine suites (default: contracts)")
    floors = parser.add_mutually_exclusive_group()
    floors.add_argument("--require", action="append", default=[], metavar="SCENARIO=L3",
                        help="fail unless the scenario reaches at least the requested level")
    floors.add_argument("--require-all", choices=["L1", "L2", "L3", "L4"],
                        help="require the same minimum level for every scenario in the catalog")
    parser.add_argument("--output", type=Path, help="new output directory (default: target/conformance/RUN)")
    args = parser.parse_args()
    suites = list(catalog["suites"]) if args.all else (args.suite or ["contracts"])
    require(len(set(suites)) == len(suites), "duplicate suite")
    gates = (dict.fromkeys(catalog["scenarios"], int(args.require_all[1]))
             if args.require_all else requirements(args.require, catalog))
    inputs = materials(catalog)
    if args.output:
        output = args.output
        output.mkdir(parents=True, exist_ok=False)
    else:
        root = ROOT / "target" / "conformance"
        root.mkdir(parents=True, exist_ok=True)
        output = Path(tempfile.mkdtemp(dir=root))
    print(f"Conformance output: {output.resolve()}", file=sys.stderr, flush=True)
    outcomes, revisions = execute(catalog, suites)
    data = report(catalog, outcomes, revisions, suites, gates)
    require(load() == catalog and data["catalog_and_vectors_sha256"] == inputs["catalog_and_vectors_sha256"],
            "catalog or vectors changed during the run")
    (output / "report.md").write_text(markdown(data), encoding="utf-8")
    (output / "report.json").write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n",
                                        encoding="utf-8")
    print(json.dumps({key: data[key] for key in ("ok", "failed_probes", "unmet_requirements")}))
    return int(not data["ok"])


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError) as error:
        sys.exit(f"conformance: {error}")
