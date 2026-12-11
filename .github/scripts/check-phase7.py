"""Exercise the packaged platformer and record the seven iteration budgets."""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
WINDOWS = os.name == "nt"
SUFFIX = ".exe" if WINDOWS else ""
PACKAGE_TARGET = "windows-x64" if WINDOWS else "linux-x64"
CARGO_TARGET = "x86_64-pc-windows-msvc" if WINDOWS else "x86_64-unknown-linux-gnu"
METRIC = re.compile(r"^([a-z][a-z-]+): ([\d.]+) ms \(budget < (\d+) ms", re.M)
BUDGETS = {
    "inspector-edit-to-present", "shader-reload-to-present", "asset-reload-to-present",
    "editor-play-to-present", "incremental-gameplay-build", "empty-editor-first-frame",
    "warm-gltf-import",
}


def record(command, name, output, env, cwd=ROOT):
    logfile = output / f"{name}.log"
    invocation = " ".join(map(str, command))
    print(f"{name}: {invocation}", flush=True)
    with logfile.open("wb") as log:
        log.write(f"{invocation}\n".encode("utf-8"))
        log.flush()
        try:
            process = subprocess.run(command, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=600)
            ok = process.returncode == 0
        except (OSError, subprocess.TimeoutExpired) as error:
            log.write(f"\n{error}\n".encode("utf-8"))
            ok = False
    text = logfile.read_text(encoding="utf-8", errors="replace")
    print("\n".join(text.splitlines()[-20:]) if ok else text, flush=True)
    return ok, text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, RUST_LOG="engine_render=debug", CARGO_INCREMENTAL="1")
    if not WINDOWS:
        runtime = output / "runtime"
        runtime.mkdir(mode=0o700)
        env["XDG_RUNTIME_DIR"] = str(runtime)
        env.pop("WAYLAND_DISPLAY", None)
        env.pop("WAYLAND_SOCKET", None)
    metadata = json.loads(subprocess.check_output(
        ("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"), cwd=ROOT, env=env,
    ))
    target = Path(metadata["target_directory"])
    tools = target / CARGO_TARGET / "release"
    platformer = output / "platformer-package" / f"platformer-3d{SUFFIX}"
    scene = ROOT / "templates" / "platformer-3d"
    editor = tools / f"engine-editor{SUFFIX}"
    cli = tools / f"engine-cli{SUFFIX}"
    report = {
        "runner": os.environ.get("RUNNER_NAME", "local"),
        "image": os.environ.get("ImageOS", platform.platform()),
        "image_version": os.environ.get("ImageVersion"),
        "architecture": platform.machine(),
        "logical_cpus": os.cpu_count(),
        "target": PACKAGE_TARGET,
        "revision": subprocess.check_output(("git", "rev-parse", "HEAD"), cwd=ROOT, text=True).strip(),
        "rust": subprocess.check_output(("rustc", "--version"), cwd=ROOT, text=True).strip(),
        "renderer": env.get("WGPU_BACKEND", "auto"),
        "display": "Windows desktop" if WINDOWS else env.get("DISPLAY"),
        "platformer_fixture": "templates/platformer-3d",
        "results": {},
        "budgets": {},
    }
    report_file = output / "report.json"

    def step(name, command, extra_env=None, cwd=ROOT):
        ok, text = record(command, name, output, extra_env or env, cwd)
        report["results"][name] = {"passed": ok, "log": f"{name}.log"}
        for operation, elapsed, budget in METRIC.findall(text):
            if operation in BUDGETS:
                report["budgets"][operation] = {"observed_ms": float(elapsed), "budget_ms": int(budget)}
        report_file.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        return ok

    if not step("build-desktop-fixtures", [
        "cargo", "build", "--locked", "--release", "--target", CARGO_TARGET,
        "-p", "engine-editor", "-p", "engine-cli", "-p", "engine-app",
        "--features", "engine-app/hot-reload", "--bins", "--example", "hot_reload",
    ]):
        return 1

    if step("package-platformer", [cli, "package", scene, "--target", PACKAGE_TARGET, "--out", platformer.parent]):
        fixture = output / "project.ron"
        # Exercise standalone Play with the retained distribution. Relative paths work
        # after copying all evidence to another machine.
        launch = platformer.relative_to(output).as_posix()
        fixture.write_text(
            f'(schema_version: 1, editor: (play: Some((executable: "{launch}", standalone: true))))\n',
            encoding="utf-8",
        )
        step("platformer-route", [platformer], dict(env, RGINE_VERIFY_PLATFORMER="1"), output)
        step("editor-inspector-and-play", [editor, "--iteration-check", fixture])
    step("cold-editor-start", [editor, "--startup-check"])
    step("asset-and-shader-reload", [sys.executable, ROOT / ".github/scripts/check-hot-reload.py",
                                     tools / "examples" / f"hot_reload{SUFFIX}", output / "reload-game.log"])
    step("incremental-gameplay-build", [sys.executable, ROOT / ".github/scripts/check-incremental-build.py"])
    step("warm-gltf-import", ["cargo", "test", "--locked", "--release", "--target", CARGO_TARGET, "-p", "engine-asset",
                              "--test", "gltf_prop", "measures_warm_reimport_of_ten_thousand_triangles",
                              "--", "--exact", "--nocapture"])
    missing = BUDGETS - report["budgets"].keys()
    if missing:
        print(f"Missing budget measurements: {', '.join(sorted(missing))}", file=sys.stderr)
    return int(bool(missing) or not all(step["passed"] for step in report["results"].values()))


if __name__ == "__main__":
    sys.exit(main())
