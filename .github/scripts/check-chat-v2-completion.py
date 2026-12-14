"""Reject incomplete joined-source evidence, even when an aggregate job reports success."""

import json
import os


JOBS = {
    "current_linux": "Linux",
    "current_windows": "Windows",
    "predecessors_linux": "Linux",
    "predecessors_windows": "Windows",
}


def verify(results, run, sha, scope, attempt):
    # A partial rerun can retain a successful sibling from an earlier attempt
    # of this run. Never borrow from another run, revision, scope or runner.
    if scope not in ("full", "fresh") or set(results) != set(JOBS):
        raise ValueError("Unexpected scope or missing/extra joined-source jobs")
    for job, runner in JOBS.items():
        result = results[job].get("result")
        proof = results[job].get("outputs", {}).get("proof")
        if scope == "fresh" and job.startswith("predecessors_"):
            if result != "skipped" or proof:
                raise ValueError(f"{job} must be skipped on a fresh-only dispatch")
            continue
        identity, _, recorded = (proof or "").rpartition("/")
        if (result != "success" or identity != f"{job}/{runner}/{run}/{sha}/{scope}"
                or not recorded.isdecimal() or not 1 <= int(recorded) <= attempt):
            raise ValueError(f"{job} lacks matching completion evidence ({result})")


def self_test():
    def reject(results, run="42", sha="abc", scope="full"):
        try:
            verify(results, run, sha, scope, 1)
        except ValueError:
            return
        raise AssertionError("Incomplete joined-source evidence was accepted")

    full = {
        job: {"result": "success", "outputs": {"proof": f"{job}/{runner}/42/abc/full/1"}}
        for job, runner in JOBS.items()
    }
    verify(full, "42", "abc", "full", 1)
    reject(full, run="43")
    reject(full, sha="def")
    reject(full, scope="fresh")
    for job in JOBS:
        reject({key: value for key, value in full.items() if key != job})
        reject({**full, job: {"result": "success", "outputs": {}}})
        sibling = next(key for key in JOBS if key != job)
        reject({**full, job: full[sibling]})
        for result in ("failure", "cancelled", "skipped"):
            # Cancellation before assignment, or after an output was set.
            reject({**full, job: {"result": result}})
            reject({**full, job: {**full[job], "result": result}})
        # A rerun of just this job must supply its own matching proof.
        rerun = {**full, job: {
            "result": "success",
            "outputs": {"proof": f"{job}/{JOBS[job]}/42/abc/full/2"},
        }}
        reject(rerun)
        verify(rerun, "42", "abc", "full", 2)

    fresh = {
        "current_linux": {"result": "success", "outputs": {"proof": "current_linux/Linux/42/abc/fresh/1"}},
        "current_windows": {"result": "success", "outputs": {"proof": "current_windows/Windows/42/abc/fresh/1"}},
        "predecessors_linux": {"result": "skipped"},
        "predecessors_windows": {"result": "skipped"},
    }
    verify(fresh, "42", "abc", "fresh", 1)
    reject(fresh)
    reject({**fresh, "current_windows": full["current_windows"]}, scope="fresh")


if __name__ == "__main__":
    self_test()
    verify(json.loads(os.environ["JOB_RESULTS"]), os.environ["GITHUB_RUN_ID"],
           os.environ["GITHUB_SHA"], os.environ["COHORT_SCOPE"],
           int(os.environ["GITHUB_RUN_ATTEMPT"]))
