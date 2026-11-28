"""Check the actual ActionV1 reader against RangesV2 vaults before recovering them."""

from hashlib import sha256
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import stat
import subprocess
import sys
import tempfile


REPO = Path(__file__).resolve().parents[2]
INDEXED = runpy.run_path(str(REPO / ".github/scripts/check-chat-v2-indexed-archive-predecessor.py"))
BASE = INDEXED["BASE"]
git = INDEXED["git"]
PREDECESSOR = "4f1294c37bfb9164ca43726d040c316b1dbb3a56"
PROBE = REPO / ".github/predecessor/ranges_archive_gate.rs"
OLD_TEST = "crates/catcoms-app/tests/ranges_archive_gate.rs"
HEAD_CASES = INDEXED["CASES"] + "ranges::predecessor::"
CASES = ("id8", "action-v1", "claim", "declaration-stage", "selected", "join-stage")
WRITTEN = re.compile(r"\branges archive predecessor fixtures: (\d+) written$")
CONTROLS = re.compile(r"\branges archive predecessor: (\d+) controls opened$")
REFUSED = re.compile(r"\branges archive predecessor: (\d+) fixtures refused by (\d+) openers$")
RECOVERED = re.compile(r"\branges archive predecessor fixtures: (\d+) recovered$")


def inventory(root: Path) -> dict:
    """Record bounded exact name/byte/identity evidence with no symlink walk."""
    entries = {}

    def visit(path: Path, depth: int) -> None:
        if depth > 12 or len(entries) >= 256:
            raise RuntimeError("unexpected RangesV2 fixture extent")
        data = path.lstat()
        name = path.relative_to(root).as_posix()
        if getattr(data, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise RuntimeError(f"unexpected fixture reparse point: {name}")
        identity = (data.st_dev, data.st_ino)
        if not data.st_ino:
            raise RuntimeError(f"unavailable native fixture identity: {name}")
        if stat.S_ISDIR(data.st_mode):
            entries[name] = ("directory", identity)
            for child in path.iterdir():
                visit(child, depth + 1)
        elif stat.S_ISREG(data.st_mode) and data.st_size <= 32 * 1024 * 1024:
            digest = sha256()
            with path.open("rb") as content:
                remaining = data.st_size
                while remaining:
                    piece = content.read(min(64 * 1024, remaining))
                    if not piece:
                        raise RuntimeError(f"fixture shortened while observing {name}")
                    digest.update(piece)
                    remaining -= len(piece)
                if content.read(1):
                    raise RuntimeError(f"fixture grew while observing {name}")
            entries[name] = ("file", identity, digest.hexdigest())
        else:
            raise RuntimeError(f"unexpected fixture role: {name}")

    visit(root, 0)
    return entries


def cohort(name, command, cwd, env, logs, count, markers):
    patterns = tuple(pattern for pattern, _ in markers)
    exit_code, summaries, timed_out, results = BASE["run_logged"](
        name, command, logs, cwd=cwd, env=env,
        limit=BASE["PREDECESSOR_TIMEOUT_SECONDS"], markers=patterns,
    )
    if timed_out:
        raise RuntimeError(f"{name} exceeded its deadline")
    BASE["validate"]("".join(summaries), exit_code, count)
    for found, (_, expected) in zip(results, markers, strict=True):
        BASE["require_marker"](found, expected)


def head_command(test: str) -> list[str]:
    return [
        "cargo", "test", "--locked", "-p", "catcoms-app", "--all-features", "--lib",
        HEAD_CASES + test, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1",
    ]


def require_old_source(checkout: Path, probe: bytes) -> dict[str, str]:
    status = git("status", "--porcelain", "--untracked-files=all", cwd=checkout)
    if status != f"?? {OLD_TEST}" or (checkout / OLD_TEST).read_bytes() != probe:
        raise RuntimeError(f"predecessor source differs beyond the exact probe: {status!r}")
    identity = BASE["locked_source_identity"](checkout)
    if identity["source"] != PREDECESSOR:
        raise RuntimeError("predecessor is not at its pinned source revision")
    return identity


def run() -> None:
    logs = REPO / "logs/chat-v2-ranges-archive-predecessor"
    logs.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="rng13-", dir=os.environ.get("RUNNER_TEMP")) as temp:
        owned = Path(temp).resolve()
        fixtures = owned / "fixtures"
        checkout = owned / "old"
        head_target, old_target = owned / "head-target", owned / "old-target"
        env = dict(os.environ, MEWTUAL_RANGES_ARCHIVE_FIXTURES=str(fixtures))
        head_env = dict(env, CARGO_TARGET_DIR=str(head_target), CARGO_BUILD_BUILD_DIR=str(head_target))
        old_env = dict(env, CARGO_TARGET_DIR=str(old_target), CARGO_BUILD_BUILD_DIR=str(old_target))
        cohort("generate", head_command("generate"), REPO, head_env, logs, 1, ((WRITTEN, ("6",)),))
        if {path.name for path in fixtures.iterdir()} != set(CASES):
            raise RuntimeError("the generated fixture corpus differs from the six required vaults")
        before = {name: inventory(fixtures / name) for name in CASES}

        # Shallow CI checkouts can fetch this one immutable SHA. The only old
        # source addition is the public-API test probe, and targets are disjoint.
        present = subprocess.run(
            ["git", "-c", f"safe.directory={REPO}", "cat-file", "-e", f"{PREDECESSOR}^{{commit}}"],
            cwd=REPO, capture_output=True, timeout=30, check=False,
        )
        if present.returncode:
            git("fetch", "--no-tags", "--depth=1", "origin", PREDECESSOR)
        if checkout.resolve().parent != owned or checkout.exists():
            raise RuntimeError("predecessor checkout is outside the owned temporary tree")
        git("worktree", "add", "--detach", str(checkout), PREDECESSOR)
        cleanup = []
        try:
            if git("status", "--porcelain", cwd=checkout) or (checkout / OLD_TEST).exists():
                raise RuntimeError("predecessor checkout is already modified")
            probe = PROBE.read_bytes()
            shutil.copyfile(PROBE, checkout / OLD_TEST)
            identity = require_old_source(checkout, probe)
            cohort(
                "predecessor",
                ["cargo", "test", "--locked", "-p", "catcoms-app", "--all-features",
                 "--test", "ranges_archive_gate", "--", "--nocapture", "--test-threads=1"],
                checkout, old_env, logs, 2, ((CONTROLS, ("2",)), (REFUSED, ("4", "2"))),
            )
            if require_old_source(checkout, probe) != identity:
                raise RuntimeError("predecessor source or dependency lock changed during its test")
            (logs / "predecessor-source.json").write_text(
                json.dumps(dict(identity, probe_sha256=sha256(probe).hexdigest()), indent=2) + "\n",
                encoding="utf-8",
            )
        finally:
            try:
                BASE["retire_old_source"](
                    lambda: git("worktree", "remove", "--force", str(checkout)),
                    lambda: None, cleanup, sys.exception(),
                )
            finally:
                if cleanup:
                    (logs / "results.json").write_text(
                        json.dumps(cleanup, indent=2) + "\n", encoding="utf-8",
                    )
        for name, original in before.items():
            if inventory(fixtures / name) != original:
                raise RuntimeError(f"predecessor changed fixture names, bytes or identities: {name}")
        cohort("recover", head_command("recover"), REPO, head_env, logs, 1, ((RECOVERED, ("4",)),))


def self_test() -> None:
    for pattern, line, expected in (
        (WRITTEN, "ranges archive predecessor fixtures: 6 written", ("6",)),
        (CONTROLS, "ranges archive predecessor: 2 controls opened", ("2",)),
        (REFUSED, "ranges archive predecessor: 4 fixtures refused by 2 openers", ("4", "2")),
        (RECOVERED, "ranges archive predecessor fixtures: 4 recovered", ("4",)),
    ):
        def find(output):
            return [match.groups() for row in output.splitlines() if (match := pattern.search(row))]

        BASE["require_marker"](find(f"test exact_case ... {line}\n"), expected)
        for invalid in ("", line + "\n" + line, line.replace(expected[0], "1")):
            try:
                BASE["require_marker"](find(invalid), expected)
            except RuntimeError:
                continue
            raise AssertionError("accepted an absent, duplicate or incorrect count")

    with tempfile.TemporaryDirectory(prefix="rng13-selftest-") as temp:
        root = Path(temp)
        fixture = root / "selected"
        fixture.mkdir()
        current = fixture / "current"
        current.write_bytes(b"same bytes")
        before = inventory(fixture)
        assert inventory(fixture) == before
        replacement = root / "replacement"
        replacement.write_bytes(b"same bytes")
        replacement.replace(current)
        assert current.read_bytes() == b"same bytes"
        assert inventory(fixture) != before
    print("RangesV2 predecessor count and physical inventory checks passed.")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif sys.argv[1:]:
        raise SystemExit("only --self-test is supported")
    else:
        run()
