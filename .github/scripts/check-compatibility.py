"""Compare the checked-in ADR 0005 snapshots with the current checkout."""

import argparse
import difflib
import json
import os
from pathlib import Path
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
BASELINES = Path("docs/compatibility")
NIGHTLY = "nightly-2026-05-29"
API_TARGET = "x86_64-pc-windows-msvc"


def run(*args, env=None):
    return subprocess.check_output(args, cwd=ROOT, env=env, encoding="utf-8")


def snapshots(surface):
    if surface == "schema":
        return {BASELINES / "project-schema.txt": run("cargo", "run", "--quiet", "--locked", "-p", "xtask", "--", "schema")}

    metadata = json.loads(run("cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"))
    packages = sorted(
        (package["name"], any("proc-macro" in target["kind"] for target in package["targets"]))
        for package in metadata["packages"]
        if package["id"] in metadata["workspace_members"]
        and Path(package["manifest_path"]).is_relative_to(ROOT / "crates")
        and any(set(target["kind"]) & {"lib", "proc-macro"} for target in package["targets"])
    )
    target = ROOT / "target" / "api-snapshots"
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), RUSTUP_TOOLCHAIN=NIGHTLY)
    lockfile = ROOT / "Cargo.lock"
    locked = lockfile.read_bytes()
    results = {}
    for package, proc_macro in packages:
        print(f"Snapshotting {package} on {API_TARGET}", flush=True)
        # Cargo builds procedural macros for the host even when --target is supplied.
        target_args = [] if proc_macro else ["--target", API_TARGET]
        output = run("cargo", "public-api", "-p", package, "--all-features", "--omit",
                     "blanket-impls", *target_args, "--color", "never", env=env)
        results[BASELINES / "api" / f"{package}.txt"] = output
    if lockfile.read_bytes() != locked:
        raise ValueError("Rust API snapshot generation changed Cargo.lock")
    return results


def changes(previous, current):
    old = set(previous.splitlines())
    new = set(current.splitlines())
    return old - new, new - old


def violations(previous, current, release, surface):
    if release == "major":
        return []
    removed, added = changes(previous, current)
    problems = [f"removed or changed: {line}" for line in sorted(removed)]
    if release == "patch":
        problems.extend(f"added: {line}" for line in sorted(added))
    elif surface == "schema":
        existing = {line.split(" ", 1)[0] for line in previous.splitlines()}
        for line in sorted(added):
            declaration, kind, *_ = line.split()
            if declaration in existing and kind not in {"optional-field", "variant"}:
                problems.append(f"non-additive schema change: {line}")
    else:
        owners = set(re.findall(r"^pub (?:unsafe )?(?:trait|enum|struct) ([\w:]+)", previous, re.M))
        restricted = set(re.findall(r"^pub (?:unsafe )?(?:trait|enum) ([\w:]+)", previous, re.M))
        for line in sorted(added):
            paths = re.findall(r"\b\w+(?:::\w+)+", line)
            owner = paths[0].rsplit("::", 1)[0] if paths else ""
            if owner in restricted or (owner in owners and re.match(r"^pub [\w:]+:", line)):
                problems.append(f"addition changes the contract of an existing type: {line}")
    return problems


def base_files(reference, surface):
    prefix = BASELINES / ("api" if surface == "api" else "project-schema.txt")
    names = run("git", "ls-tree", "-r", "--name-only", reference, "--", prefix.as_posix()).splitlines()
    return {Path(name): run("git", "show", f"{reference}:{name}") for name in names}


def version(text):
    return tuple(map(int, text.split(".")))


def release_class(reference):
    file = BASELINES / "release.json"
    current = json.loads((ROOT / file).read_text(encoding="utf-8"))
    workspace = json.loads(run("cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"))
    packages = {p["name"]: p["version"] for p in workspace["packages"]}
    if current["version"] != packages["engine-core"]:
        raise ValueError("release.json version must match the workspace version")
    release = current["class"]
    if release not in {"patch", "minor", "major"}:
        raise ValueError(f"unknown release class: {release}")
    previous = base_files(reference, "api") or base_files(reference, "schema")
    if not previous:
        return release
    base = json.loads(run("git", "show", f"{reference}:{file.as_posix()}"))
    before, after = version(base["version"]), version(current["version"])
    if after < before:
        raise ValueError("the release version regressed")
    if before == after:
        return "patch"
    compatibility_units = 2 if before[0] == 0 else 1
    breaking_bump = before[:compatibility_units] != after[:compatibility_units]
    additive_bump = breaking_bump or before[0] == 0 or before[:2] != after[:2]
    if (release == "major") != breaking_bump or (release == "minor" and not additive_bump):
        raise ValueError("the version bump does not match the declared ADR 0005 release class")
    return release


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("surface", choices=["api", "schema"])
    parser.add_argument("--against", default="HEAD", help="git ref containing the previous baselines")
    parser.add_argument("--update", action="store_true", help="write current snapshots for review")
    args = parser.parse_args()
    actual = snapshots(args.surface)
    baseline = {
        path: "\n".join(line.rstrip() for line in text.splitlines()) + "\n"
        for path, text in base_files(args.against, args.surface).items()
    }
    release = release_class(args.against)
    failed = False
    checked_in = set((ROOT / BASELINES / "api").glob("*.txt")) if args.surface == "api" else set()
    for stale in checked_in - {ROOT / path for path in actual}:
        print(f"Stale snapshot {stale.relative_to(ROOT)}", file=sys.stderr)
        failed = True
    for path in sorted(baseline.keys() | actual.keys()):
        existing = baseline.get(path, "")
        desired = "\n".join(line.rstrip() for line in actual[path].splitlines()) + "\n" if path in actual else ""
        if baseline:
            for error in violations(existing, desired, release, args.surface):
                print(f"{path} ({release}): {error}", file=sys.stderr)
                failed = True
        if path not in actual:
            continue
        output = ROOT / path
        if args.update:
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_text(desired, encoding="utf-8", newline="\n")
        elif not output.is_file() or output.read_text(encoding="utf-8") != desired:
            stored = output.read_text(encoding="utf-8") if output.is_file() else ""
            sys.stderr.writelines(difflib.unified_diff(
                stored.splitlines(keepends=True), desired.splitlines(keepends=True),
                str(path), "generated",
            ))
            print(f"{path}: regenerate with --update and review the ADR 0005 change", file=sys.stderr)
            failed = True
    return int(failed)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (subprocess.CalledProcessError, ValueError) as error:
        sys.exit(str(error))
