"""Build a standalone reorder workflow with the offline SDK stock reader."""
import argparse
from pathlib import Path
import shutil
import sys

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE.parent))
from sdk_build import build


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new extension root directory")
    destination = parser.parse_args().output
    if destination.exists() or destination.is_symlink():
        parser.error(f"refusing to overwrite {destination}")

    reader = build("nuo-tool-sdk", "stock_reader")
    guest = build("nuo-app-sdk", "reorder_plan", wasm=True)
    destination.mkdir(parents=True)
    for relative in (
        "plugin.toml",
        "agents/coordinator/agent.toml",
        "agents/counter/agent.toml",
        "agents/planner/agent.toml",
        "agents/reviewer/agent.toml",
        "workflows/reorder-plan/plugin.toml",
    ):
        path = destination / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(SOURCE / relative, path)
    shutil.copyfile(guest, destination / "workflows/reorder-plan/app.wasm")

    tool = destination / "tools/stock-reader"
    (tool / "bin").mkdir(parents=True)
    manifest = (SOURCE.parent / "stock/tools/stock-reader/tool.toml").read_text(encoding="utf-8")
    (tool / "tool.toml").write_text(
        manifest.replace('"bin/stock_reader"', f'"bin/{reader.name}"'), encoding="utf-8"
    )
    shutil.copy2(reader, tool / "bin" / reader.name)
    print(destination)


if __name__ == "__main__":
    main()
