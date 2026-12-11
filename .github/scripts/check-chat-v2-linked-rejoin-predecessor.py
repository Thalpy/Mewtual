#!/usr/bin/env python3
"""Run a genuine A2 migration corpus against the pinned direct A2 App reader."""

from hashlib import sha256
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
import tempfile


REPO = Path(__file__).resolve().parents[2]
BASE = runpy.run_path(str(REPO / ".github/scripts/check-chat-v2-member-save.py"))
PREDECESSOR = "7cfacdf62b2b52a0cacdd5bfd86c6240a91d4db1"
PROBE = REPO / ".github/predecessor/linked_rejoin_gate.rs"
OLD_TEST = "crates/catcoms-app/tests/linked_rejoin_gate.rs"
NATIVE = "apps/desktop/src-tauri/Cargo.toml"
HEAD_TEST = "native_text::tests::linked_rejoin_predecessor::"
WRITTEN = re.compile(r"\blinked rejoin predecessor fixtures: (\d+) written$")
CHECKED = re.compile(r"\blinked rejoin predecessor gate: (\d+) fixtures checked$")
RECOVERED = re.compile(r"\blinked rejoin predecessor fixtures: (\d+) recovered$")
CUTS = ("claim", "stage", "selected-with-claim", "selected")
FIXTURE_COUNT = len(CUTS) + 2  # Ordinary donor and copied positive control.


def git(*args: str, cwd: Path = REPO) -> str:
    return subprocess.run(
        ["git", "-c", f"safe.directory={cwd}", "-c", "core.longpaths=true", *args],
        cwd=cwd, capture_output=True, text=True, check=True, timeout=120,
    ).stdout.strip()


def inventory(root: Path) -> dict:
    """Require the same tree, file contents and physical identities after refusal."""
    if root.is_symlink() or not root.is_dir():
        raise RuntimeError("unexpected fixture root")
    detail = root.lstat()
    selected = {".": ("directory", (detail.st_dev, detail.st_ino))}

    def visit(directory: Path, depth: int) -> None:
        if depth > 12 or directory.is_symlink():
            raise RuntimeError("unexpected fixture directory")
        for path in directory.iterdir():
            if len(selected) >= 256 or path.is_symlink():
                raise RuntimeError("unexpected fixture entry")
            detail = path.lstat()
            key = path.relative_to(root).as_posix()
            identity = (detail.st_dev, detail.st_ino)
            if path.is_dir():
                selected[key] = ("directory", identity)
                visit(path, depth + 1)
            elif path.is_file() and detail.st_size <= 32 * 1024 * 1024:
                with path.open("rb") as data:
                    selected[key] = ("file", identity, hashlib_digest(data))
            else:
                raise RuntimeError(f"unexpected fixture role: {key}")

    visit(root, 0)
    return selected


def hashlib_digest(data) -> str:
    digest = sha256()
    while chunk := data.read(64 * 1024):
        digest.update(chunk)
    return digest.hexdigest()


def run_case(name, command, cwd, env, logs, pattern, count):
    status, summaries, timed_out, markers = BASE["run_logged"](
        name, command, logs, cwd=cwd, env=env,
        limit=BASE["PREDECESSOR_TIMEOUT_SECONDS"], markers=(pattern,),
    )
    if timed_out:
        raise RuntimeError(f"{name} exceeded its deadline")
    BASE["validate"]("".join(summaries), status, 1)
    BASE["require_marker"](markers[0], (str(count),))


def head_command(name: str) -> list[str]:
    return [
        "cargo", "test", "--locked", "--manifest-path", NATIVE, "--lib",
        HEAD_TEST + name, "--", "--exact", "--ignored", "--nocapture", "--test-threads=1",
    ]


def verify_old_source(checkout: Path, probe: bytes) -> dict[str, str]:
    status = git("status", "--porcelain", "--untracked-files=all", cwd=checkout)
    if status != f"?? {OLD_TEST}" or (checkout / OLD_TEST).read_bytes() != probe:
        raise RuntimeError(f"predecessor source differs beyond the exact probe: {status}")
    identity = BASE["locked_source_identity"](checkout)
    if identity["source"] != PREDECESSOR:
        raise RuntimeError("predecessor is not at its pinned source revision")
    return identity


def run() -> None:
    logs = REPO / "logs/chat-v2-linked-rejoin-predecessor"
    logs.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="link12-", dir=os.environ.get("RUNNER_TEMP")) as temp:
        owned = Path(temp).resolve()
        fixtures = owned / "fixtures"
        fixtures.mkdir()
        checkout = owned / "old"
        head_target, old_target = owned / "head-target", owned / "old-target"
        env = dict(os.environ, MEWTUAL_LINKED_A2_FIXTURES=str(fixtures))
        head_env = dict(env, CARGO_TARGET_DIR=str(head_target), CARGO_BUILD_BUILD_DIR=str(head_target))
        old_env = dict(env, CARGO_TARGET_DIR=str(old_target), CARGO_BUILD_BUILD_DIR=str(old_target))
        run_case("generate", head_command("generate"), REPO, head_env, logs, WRITTEN, FIXTURE_COUNT)
        before = {cut: inventory(fixtures / cut) for cut in CUTS}

        # The Actions checkout can be shallow. Both paths still assert the exact SHA.
        exists = subprocess.run(
            ["git", "-c", f"safe.directory={REPO}", "cat-file", "-e", f"{PREDECESSOR}^{{commit}}"],
            cwd=REPO, capture_output=True, timeout=30, check=False,
        )
        if exists.returncode:
            git("fetch", "--no-tags", "--depth=1", "origin", PREDECESSOR)
        if checkout.resolve().parent != owned or checkout.exists():
            raise RuntimeError("predecessor checkout is outside the owned temporary tree")
        git("worktree", "add", "--detach", str(checkout), PREDECESSOR)
        cleanup_failures = []
        try:
            if git("status", "--porcelain", cwd=checkout) or (checkout / OLD_TEST).exists():
                raise RuntimeError("predecessor checkout is already modified")
            probe = PROBE.read_bytes()
            shutil.copyfile(PROBE, checkout / OLD_TEST)
            identity = verify_old_source(checkout, probe)
            run_case(
                "predecessor", [
                    "cargo", "test", "--locked", "-p", "catcoms-app", "--all-features",
                    "--test", "linked_rejoin_gate", "predecessor_refuses_the_linked_cuts",
                    "--", "--exact", "--nocapture", "--test-threads=1",
                ],
                checkout, old_env, logs, CHECKED, FIXTURE_COUNT,
            )
            if verify_old_source(checkout, probe) != identity:
                raise RuntimeError("predecessor source or dependency lock changed during execution")
            (logs / "predecessor-source.json").write_text(
                json.dumps(identity, indent=2) + "\n", encoding="utf-8",
            )
        finally:
            try:
                BASE["retire_old_source"](
                    lambda: git("worktree", "remove", "--force", str(checkout)),
                    lambda: None,
                    cleanup_failures, sys.exception(),
                )
            finally:
                if cleanup_failures:
                    (logs / "results.json").write_text(
                        json.dumps(cleanup_failures, indent=2) + "\n", encoding="utf-8",
                    )
        for cut, original in before.items():
            if inventory(fixtures / cut) != original:
                raise RuntimeError(f"the pinned predecessor changed the {cut} fixture")

        run_case("recover", head_command("recover"), REPO, head_env, logs, RECOVERED, len(CUTS))


def self_test() -> None:
    cases = (
        (WRITTEN, f"linked rejoin predecessor fixtures: {FIXTURE_COUNT} written", str(FIXTURE_COUNT)),
        (CHECKED, f"linked rejoin predecessor gate: {FIXTURE_COUNT} fixtures checked", str(FIXTURE_COUNT)),
        (RECOVERED, f"linked rejoin predecessor fixtures: {len(CUTS)} recovered", str(len(CUTS))),
    )
    for pattern, line, count in cases:
        match = pattern.search(f"test exact_case ... {line}")
        assert match is not None
        BASE["require_marker"]([match.groups()], (count,))
        for invalid in ("", line + "\n" + line, line.replace(count, "2")):
            found = [match.groups() for row in invalid.splitlines() if (match := pattern.search(row))]
            try:
                BASE["require_marker"](found, (count,))
            except RuntimeError:
                continue
            raise AssertionError("an absent, duplicate or incorrect count was accepted")

    with tempfile.TemporaryDirectory(prefix="link12-selftest-") as temp:
        root = Path(temp)
        selected = root / "selected"
        selected.mkdir()
        original = selected / "current"
        original.write_bytes(b"same bytes")
        baseline = inventory(selected)
        assert inventory(selected) == baseline
        replacement = root / "replacement"
        replacement.write_bytes(b"same bytes")
        replacement.replace(original)
        assert inventory(selected) != baseline
    print("Linked rejoin predecessor inventory and count checks passed.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:]:
        raise SystemExit("only --self-test is supported")
    else:
        run()
