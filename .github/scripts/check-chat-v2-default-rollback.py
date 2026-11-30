"""Check populated archive rollback and legacy TCP with a pinned main binary."""

import json
import os
from pathlib import Path
import re
import runpy
import sys
import tempfile

REPO = Path(__file__).resolve().parents[2]
GUARD = runpy.run_path(str(REPO / ".github/scripts/check-chat-v2-member-save.py"))
PIN = "95763d15bc259faf5fbe35146da9a6927046d23d"
PROBE = "crates/catcoms-app/tests/text_history_rollback.rs"
CASE = (
    "native_text::tests::chat_bubbles::"
    "native_text_offline_bubbles_merge_through_the_only_remaining_tcp_bridge"
)
NETWORK_CASE = (
    "native_text::tests::chat_bubbles::rollback::"
    "native_text_reserved_requests_against_pinned_main_preserve_legacy_chat"
)
ARTIFACT = re.compile(
    r'^(?=.*"reason":"compiler-artifact")(?=.*"name":"text_history_rollback")(\{.*\})$'
)
PROOF = re.compile(r"^(pinned main refused populated Text Chat V2 and preserved its files)$")
NETWORK_PROOF = re.compile(r"^(pinned main rejected Text Chat V2 traffic and received legacy chat)$")


def git(*arguments, cwd=REPO):
    return GUARD["git"]("-c", f"safe.directory={cwd}", "-c", "core.longpaths=true",
                        *arguments, cwd=cwd)


def check_native(executable, logs, name, case, marker, *extra):
    command = [
        "cargo", "test", "--locked", "--manifest-path", "apps/desktop/src-tauri/Cargo.toml",
        "--lib", "--", "--exact", case, "--nocapture", "--test-threads=1", *extra,
    ]
    code, summaries, timed_out, markers = GUARD["run_logged"](
        name, command, logs, limit=45 * 60,
        env=dict(os.environ, MEWTUAL_TEXT_ROLLBACK_PROBE=str(executable)), markers=(marker,),
    )
    if timed_out:
        raise RuntimeError(f"{case} exceeded its deadline")
    GUARD["validate"]("".join(summaries), code, 1)
    if len(markers[0]) != 1:
        raise RuntimeError(f"{case} did not report one predecessor result")


def run():
    logs = REPO / "logs/chat-v2-native-gates"
    logs.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="cv2-rollback-", dir=os.environ.get("RUNNER_TEMP")) as tmp:
        owned = Path(tmp).resolve()
        old = owned / "p"
        target = owned / "old-target"
        if old.resolve().parent != owned or old.exists():
            raise RuntimeError("predecessor path is outside its owned temporary directory")
        git("fetch", "--no-tags", "--depth=1", "origin", PIN)
        git("worktree", "add", "--detach", str(old), PIN)
        try:
            if git("rev-parse", "HEAD", cwd=old) != PIN or git("status", "--porcelain", cwd=old):
                raise RuntimeError("rollback source is not the clean pinned main commit")
            probe = old / PROBE
            if probe.exists():
                raise RuntimeError("rollback probe must be the only addition to pinned main")
            probe.write_bytes((REPO / ".github/predecessor/text_history_rollback.rs").read_bytes())
            env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target))
            command = [
                "cargo", "test", "--locked", "-p", "catcoms-app", "--test", "text_history_rollback",
                "--no-run", "--message-format=json",
            ]
            code, _, timed_out, markers = GUARD["run_logged"](
                "text-rollback-main-build", command, logs, cwd=old, env=env,
                limit=45 * 60, markers=(ARTIFACT,),
            )
            if code or timed_out or len(markers[0]) != 1:
                raise RuntimeError("pinned main build did not produce exactly one probe artifact")
            artifact = json.loads(markers[0][0][0])
            executable = Path(artifact["executable"]).resolve(strict=True)
            if artifact["target"]["kind"] != ["test"] or not executable.is_relative_to(target):
                raise RuntimeError("the rollback probe must come from its isolated test target")
            if git("status", "--porcelain", "--untracked-files=all", cwd=old) != f"?? {PROBE}":
                raise RuntimeError("pinned main changed beyond the test probe")

            check_native(executable, logs, "text-default-rollback", CASE, PROOF)
            check_native(executable, logs, "text-mixed-tcp", NETWORK_CASE, NETWORK_PROOF, "--ignored")
        finally:
            def remove():
                if old.resolve().parent != owned:
                    raise RuntimeError("refusing to remove a worktree outside the owned directory")
                git("worktree", "remove", "--force", str(old))

            GUARD["retire_old_source"](remove, lambda: None, [], sys.exception())


if __name__ == "__main__":
    run()
