#!/usr/bin/env python3
"""Experimental, trusted public-repo smoke worker controller; not production PR CI."""
import json
import os
import re
import time
import urllib.error
import urllib.request

WORKFLOW = "ci-fallback-worker.yml"
LABELS = {"github": "ubuntu-24.04", "avrea": "avrea-ubuntu-24.04-2-vcpu"}


class UnsafeState(RuntimeError):
    pass


class API:
    def __init__(self, repo, token):
        if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo) or not token:
            raise UnsafeState("missing or invalid repository/token")
        self.base = f"https://api.github.com/repos/{repo}/actions/"
        self.token = token

    def call(self, method, path, body=None):
        # No automatic retries: ambiguous mutation can create an orphan.
        request = urllib.request.Request(self.base + path, method=method,
            data=None if body is None else json.dumps(body).encode(),
            headers={"Authorization": "Bearer " + self.token, "Accept": "application/vnd.github+json",
                     "X-GitHub-Api-Version": "2026-03-10", "Content-Type": "application/json",
                     "User-Agent": "axxa-ci-lab/1.0"})
        try:
            with urllib.request.urlopen(request, timeout=15) as response:
                raw = response.read()
                return response.status, json.loads(raw) if raw else {}
        except urllib.error.HTTPError as error:
            raise UnsafeState(f"GitHub API {method} {path}: HTTP {error.code}") from None

    def dispatch(self, provider, branch, sha):
        status, result = self.call("POST", f"workflows/{WORKFLOW}/dispatches", {"ref": branch, "inputs": {"provider": provider, "expected_sha": sha}})
        run_id = result.get("workflow_run_id")
        if status != 200 or type(run_id) is not int or run_id <= 0:
            raise UnsafeState("dispatch did not return a confirmed run ID; inspect for orphan")
        print(f"Dispatched {provider} worker run {run_id}", flush=True)
        return run_id

    def run(self, run_id):
        return self.call("GET", f"runs/{run_id}")[1]

    def jobs(self, run_id):
        return self.call("GET", f"runs/{run_id}/attempts/1/jobs?per_page=100")[1]

    def cancel(self, run_id):
        if self.call("POST", f"runs/{run_id}/cancel")[0] != 202:
            raise UnsafeState("cancellation not accepted")


def verify_run(run, run_id, sha, branch):
    if (run.get("id") != run_id or run.get("head_sha") != sha or run.get("head_branch") != branch or
        run.get("event") != "workflow_dispatch" or run.get("run_attempt") != 1 or
        str(run.get("path", "")).split("@")[0] != f".github/workflows/{WORKFLOW}"):
        raise UnsafeState(f"unexpected worker identity for {run_id}; inspect manually")


def single_job(payload, provider):
    jobs = payload.get("jobs", [])
    if not jobs and payload.get("total_count") == 0:
        return None
    if len(jobs) != 1 or payload.get("total_count") != 1:
        raise UnsafeState("expected exactly one independent worker job")
    job = jobs[0]
    if job.get("name") != "Lab worker" or LABELS[provider] not in (job.get("labels") or []):
        raise UnsafeState("unexpected worker name or runner label")
    return job


def completed(run, job):
    if run.get("conclusion") == "success" and job is not None and job.get("conclusion") == "success":
        return "success"
    raise UnsafeState(f"worker did not succeed: {run.get('conclusion')}; no automatic retry")


def monitor(api, run_id, provider, branch, sha, deadline, clock=time.monotonic, sleep=time.sleep, queue_limit=120, poll=10):
    queued_since = None
    observed_started = False
    while clock() < deadline:
        run = api.run(run_id)
        verify_run(run, run_id, sha, branch)
        job = single_job(api.jobs(run_id), provider)
        if run.get("status") == "completed":
            return completed(run, job)
        state = job.get("status") if job else None
        if state == "in_progress" or (job and job.get("runner_id")):
            observed_started = True
        queued = (provider == "avrea" and not observed_started and job is not None and state == "queued" and run.get("status") in ("queued", "in_progress"))
        if queued:
            if queued_since is None:
                queued_since = clock()
            if clock() - queued_since >= queue_limit:
                # Fresh check immediately before cancelling. A race still exists.
                last = api.run(run_id)
                verify_run(last, run_id, sha, branch)
                current_job = single_job(api.jobs(run_id), provider)
                if last.get("status") == "completed":
                    return completed(last, current_job)
                if current_job is None or current_job.get("status") != "queued" or current_job.get("runner_id") or last.get("status") not in ("queued", "in_progress"):
                    queued_since = None
                    sleep(poll)
                    continue
                print(f"Queue threshold reached; cancelling isolated worker {run_id}", flush=True)
                api.cancel(run_id)
                cancel_deadline = min(deadline, clock() + 90)
                while clock() < cancel_deadline:
                    result = api.run(run_id)
                    verify_run(result, run_id, sha, branch)
                    if result.get("status") == "completed":
                        if result.get("conclusion") == "cancelled":
                            return "queue_cancelled"
                        return completed(result, single_job(api.jobs(run_id), provider))
                    sleep(poll)
                raise UnsafeState("cancellation not confirmed; no fallback dispatched")
        else:
            queued_since = None
        sleep(poll)
    raise UnsafeState(f"controller deadline exceeded; inspect worker {run_id} for orphan")


def execute(api, provider, branch, sha, clock=time.monotonic, sleep=time.sleep, queue_limit=120, poll=10):
    if provider not in LABELS or not re.fullmatch(r"[0-9a-f]{40}", sha) or not branch:
        raise UnsafeState("invalid provider/branch/SHA")
    deadline = clock() + 14 * 60
    run_id = api.dispatch(provider, branch, sha)
    result = monitor(api, run_id, provider, branch, sha, deadline, clock, sleep, queue_limit, poll)
    if result == "queue_cancelled":
        if provider != "avrea":
            raise UnsafeState("unexpected fallback condition")
        run_id = api.dispatch("github", branch, sha)
        result = monitor(api, run_id, "github", branch, sha, deadline, clock, sleep, queue_limit, poll)
    if result != "success":
        raise UnsafeState("no successful worker")
    print(f"Verified smoke worker {run_id} succeeded", flush=True)


def main():
    provider = os.environ.get("LAB_PROVIDER", "github")
    if provider == "avrea" and os.environ.get("LAB_AVREA_ENABLED") != "true":
        raise UnsafeState("Avrea lab not enabled; check billing then set CI_LAB_AVREA_ENABLED")
    branch = os.environ["LAB_BRANCH"]
    if os.environ.get("GITHUB_REF") != "refs/heads/" + branch or os.environ.get("GITHUB_RUN_ATTEMPT") != "1":
        raise UnsafeState("only first-attempt default-branch lab dispatch allowed")
    api = API(os.environ["GITHUB_REPOSITORY"], os.environ["GH_TOKEN"])
    execute(api, provider, branch, os.environ["GITHUB_SHA"])


if __name__ == "__main__":
    main()
