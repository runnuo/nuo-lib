"""Build the SDK examples into a new stock extension source directory."""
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
    audit = build("nuo-app-sdk", "stock_audit", wasm=True)
    destination.mkdir(parents=True)
    for manifest in (
        "plugin.toml",
        "agents/storekeeper/agent.toml",
        "agents/auditor/agent.toml",
        "workflows/stock-audit/plugin.toml",
        "cases.json",
    ):
        path = destination / manifest
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(SOURCE / manifest, path)

    tool = destination / "tools/stock-reader"
    (tool / "bin").mkdir(parents=True)
    exe = "stock_reader.exe" if reader.suffix.lower() == ".exe" else "stock_reader"
    manifest = (SOURCE / "tools/stock-reader/tool.toml").read_text(encoding="utf-8")
    (tool / "tool.toml").write_text(
        manifest.replace('"bin/stock_reader"', f'"bin/{exe}"'), encoding="utf-8"
    )
    shutil.copy2(reader, tool / "bin" / exe)
    shutil.copyfile(audit, destination / "workflows/stock-audit/app.wasm")
    print(destination)


if __name__ == "__main__":
    main()
