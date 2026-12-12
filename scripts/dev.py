"""Build a native debug app with its pinned archive extractor, then run it."""
import argparse
import importlib.util
import json
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("sidecar", ROOT / "scripts/7zz-sidecar.py")
sidecar = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sidecar)


def build():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT))
    target = Path(metadata["target_directory"])
    subprocess.run(["cargo", "build", "--locked", "-p", "caskade-native"], cwd=ROOT, check=True)
    program = target / "debug" / ("caskade-native.exe" if sys.platform == "win32" else "caskade-native")
    if not program.is_file():
        raise SystemExit(f"Missing native build at {program}. Check CARGO_BUILD_TARGET.")
    sidecar.stage_dev(sidecar.prepare(sidecar.native_target()), target)
    return program


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-only", action="store_true")
    parser.add_argument("args", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if sys.platform.startswith("linux"):
        import fcntl

        with open("/tmp/caskade-heavy.lock", "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            program = build()
    else:
        program = build()
    if args.build_only:
        print(program)
        return 0
    forwarded = args.args[1:] if args.args[:1] == ["--"] else args.args
    return subprocess.call([str(program), *forwarded], cwd=ROOT)


if __name__ == "__main__":
    sys.exit(main())
