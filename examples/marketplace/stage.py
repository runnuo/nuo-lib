"""Build a standalone native tool from this example's C source."""
import argparse
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new package directory")
    destination = parser.parse_args().output
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        parser.error("the isolated tool example requires Linux x86_64")
    if destination.exists() or destination.is_symlink():
        parser.error(f"refusing to overwrite {destination}")
    source = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory() as temp:
        binary = Path(temp) / "sealed-math"
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-Os",
                        "-static", "-s", str(source / "probe.c"), "-o", str(binary)],
                       check=True)
        destination.mkdir(parents=True)
        (destination / "bin").mkdir()
        shutil.copy2(binary, destination / "bin" / binary.name)
        shutil.copyfile(source / "tool.toml", destination / "tool.toml")
    print(destination)


if __name__ == "__main__":
    main()
