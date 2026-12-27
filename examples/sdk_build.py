"""Build an SDK example and resolve its output from Cargo's artifact stream."""
import json
from pathlib import Path
import subprocess
import sys


WORKSPACE = Path(__file__).resolve().parents[1]
WASM = "wasm32-unknown-unknown"


def build(package, example, *, wasm=False):
    command = [
        "cargo", "build", "--locked", "--message-format=json", "-j", "3",
        "-p", package, "--example", example,
    ]
    if wasm:
        command.extend(["--target", WASM, "--release"])
    elif package in ("nuo-tool-sdk", "nuo-provider-sdk"):
        command.extend(["--features", "plugin-runtime"])
    result = subprocess.run(command, cwd=WORKSPACE, stdout=subprocess.PIPE)
    output = None
    for line in result.stdout.splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-message":
            print(message["message"]["rendered"], file=sys.stderr)
        if message["reason"] != "compiler-artifact":
            continue
        target = message["target"]
        if target["name"] != example or "example" not in target["kind"]:
            continue
        if wasm:
            output = next((f for f in message["filenames"] if f.endswith(".wasm")), None)
        else:
            output = message["executable"]
    if result.returncode:
        raise SystemExit(result.returncode)
    if not output or not Path(output).is_file():
        raise SystemExit(f"Cargo did not produce the expected {example} artifact")
    return Path(output)


def stage_agent(source, agent, *, tool=None, shared_tools=(), assets=()):
    """Stage an agent and native tools, optionally reusing (source, package, example) triples."""
    import argparse
    import shutil

    parser = argparse.ArgumentParser(description=f"Stage the {source.name} extension")
    parser.add_argument("output", type=Path, help="new extension root directory")
    destination = parser.parse_args().output
    if destination.exists() or destination.is_symlink():
        parser.error(f"refusing to overwrite {destination}")
    tools = [(source, *tool)] if tool else []
    tools.extend(shared_tools)
    binaries = [
        (origin, package, example, build("nuo-tool-sdk", example))
        for origin, package, example in tools
    ]
    destination.mkdir(parents=True)
    for relative in ("plugin.toml", f"agents/{agent}/agent.toml", *assets):
        path = destination / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source / relative, path)
    for origin, package, example, binary in binaries:
        root = destination / "tools" / package
        (root / "bin").mkdir(parents=True)
        exe = f"{example}.exe" if binary.suffix.lower() == ".exe" else example
        manifest = (origin / "tools" / package / "tool.toml").read_text(encoding="utf-8")
        (root / "tool.toml").write_text(
            manifest.replace(f'"bin/{example}"', f'"bin/{exe}"'), encoding="utf-8"
        )
        shutil.copy2(binary, root / "bin" / exe)
    print(destination)
