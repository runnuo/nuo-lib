"""Build the standalone guest and the separate local owner adapter."""
import argparse
from pathlib import Path
import shutil
import sys

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE.parent))
from sdk_build import build


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory for workflow/ and owner/")
    destination = parser.parse_args().output
    if destination.exists() or destination.is_symlink():
        parser.error(f"refusing to overwrite {destination}")
    guest = build("nuo-app-sdk", "order_draft", wasm=True)
    adapter = build("nuo-host", "order_approval")
    workflow = destination / "workflow"
    owner = destination / "owner"
    workflow.mkdir(parents=True)
    owner.mkdir()
    for filename in ("plugin.toml", "example.toml", "cases.json"):
        shutil.copyfile(SOURCE / filename, workflow / filename)
    shutil.copyfile(guest, workflow / "app.wasm")
    shutil.copy2(adapter, owner / adapter.name)
    shutil.copyfile(SOURCE / "order_target.py", owner / "order_target.py")
    print(destination)


if __name__ == "__main__":
    main()
