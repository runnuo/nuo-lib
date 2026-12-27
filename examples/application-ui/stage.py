"""Build the dispatch form example as a standalone workflow package."""
import argparse
from pathlib import Path
import shutil
import sys

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE.parent))
from sdk_build import build


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new workflow root directory")
    destination = parser.parse_args().output
    if destination.exists() or destination.is_symlink():
        parser.error(f"refusing to overwrite {destination}")
    guest = build("nuo-app-sdk", "dispatch_form", wasm=True)
    destination.mkdir(parents=True)
    for name in ("plugin.toml", "example.toml", "cases.json"):
        shutil.copyfile(SOURCE / name, destination / name)
    shutil.copyfile(guest, destination / "app.wasm")
    print(destination)


if __name__ == "__main__":
    main()
