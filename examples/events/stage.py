"""Build Inventory Relay as two independently installable workflows."""
import argparse
from pathlib import Path
import shutil
import sys

SOURCE = Path(__file__).resolve().parent
sys.path.insert(0, str(SOURCE.parent))
from sdk_build import build


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory for source/ and follower/")
    destination = parser.parse_args().output
    if destination.exists() or destination.is_symlink():
        parser.error(f"refusing to overwrite {destination}")
    guests = {
        "source": build("nuo-app-sdk", "stock_signal", wasm=True),
        "follower": build("nuo-app-sdk", "stock_follow", wasm=True),
    }
    destination.mkdir(parents=True)
    for name, guest in guests.items():
        package = destination / name
        package.mkdir()
        for filename in ("plugin.toml", "cases.json"):
            shutil.copyfile(SOURCE / name / filename, package / filename)
        shutil.copyfile(guest, package / "app.wasm")
    print(destination)


if __name__ == "__main__":
    main()
