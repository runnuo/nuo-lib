"""Build the source-audit workflow and stage the three source-review roles."""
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
    guest = build("nuo-app-sdk", "source_audit", wasm=True)
    destination.mkdir(parents=True)
    for name in (
        "plugin.toml",
        "agents/investigator/agent.toml",
        "agents/reader/agent.toml",
        "agents/reviewer/agent.toml",
        "workflows/source-audit/plugin.toml",
        "workflows/source-audit/example.toml",
    ):
        path = destination / name
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(SOURCE / name, path)
    shutil.copyfile(guest, destination / "workflows/source-audit/app.wasm")
    print(destination)


if __name__ == "__main__":
    main()
