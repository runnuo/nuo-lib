"""Stage only the Studio Computer provider declaration, without owner grants."""
import argparse
from pathlib import Path
import shutil


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new provider root directory")
    destination = parser.parse_args().output
    if destination.exists() or destination.is_symlink():
        parser.error(f"refusing to overwrite {destination}")
    destination.mkdir(parents=True)
    shutil.copyfile(Path(__file__).with_name("provider.toml"), destination / "provider.toml")
    print(destination)


if __name__ == "__main__":
    main()
