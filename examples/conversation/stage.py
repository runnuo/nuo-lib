"""Stage only Studio Chat's declarative provider in a new directory."""
import argparse
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new provider root directory")
    parser.add_argument("--port", type=int, default=18765, help="loopback service port")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("expected port 1 through 65535")
    if args.output.exists() or args.output.is_symlink():
        parser.error(f"refusing to overwrite {args.output}")
    manifest = Path(__file__).with_name("provider.toml").read_text(encoding="utf-8")
    manifest = manifest.replace("127.0.0.1:18765/", f"127.0.0.1:{args.port}/")
    args.output.mkdir(parents=True)
    (args.output / "provider.toml").write_text(manifest, encoding="utf-8")
    print(args.output)


if __name__ == "__main__":
    main()
