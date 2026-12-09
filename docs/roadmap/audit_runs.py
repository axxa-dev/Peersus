#!/usr/bin/env python3
"""Read-only GitHub Actions job history via the authenticated, free gh CLI."""
import argparse
import csv
import datetime as dt
import json
import re
import subprocess
from pathlib import Path

FIELDS = ["run_id", "run_attempt", "workflow", "event", "head_sha", "run_conclusion", "job_id", "job_name", "job_status", "job_conclusion", "labels", "runner_name", "created_at", "started_at", "completed_at", "created_to_start_s_approx", "start_to_end_s_approx", "url"]


def elapsed(a, b):
    try:
        seconds = (dt.datetime.fromisoformat(b.replace("Z", "+00:00")) - dt.datetime.fromisoformat(a.replace("Z", "+00:00"))).total_seconds()
        return round(seconds, 1) if seconds >= 0 else ""
    except (AttributeError, ValueError, TypeError, OverflowError):
        return ""


def gh(endpoint, paginate=False):
    cmd = ["gh", "api", "--method", "GET", endpoint]
    if paginate:
        cmd.extend(["--paginate", "--slurp"])
    return json.loads(subprocess.check_output(cmd, text=True, timeout=120))


def row(run, job):
    start, end, created = job.get("started_at"), job.get("completed_at"), job.get("created_at")
    return dict(run_id=run.get("id"), run_attempt=run.get("run_attempt"), workflow=run.get("name"), event=run.get("event"), head_sha=run.get("head_sha"), run_conclusion=run.get("conclusion"), job_id=job.get("id"), job_name=job.get("name"), job_status=job.get("status"), job_conclusion=job.get("conclusion"), labels=";".join(job.get("labels") or []), runner_name=job.get("runner_name"), created_at=created, started_at=start, completed_at=end, created_to_start_s_approx=elapsed(created, start), start_to_end_s_approx=elapsed(start, end), url=job.get("html_url"))


def safe_cell(value):
    # Avoid spreadsheet formula injection from attacker-controlled names.
    if isinstance(value, str) and value.lstrip().startswith(("=", "+", "-", "@")):
        return "'" + value
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--limit", type=int, default=15)
    parser.add_argument("--out", type=Path, default=Path("ci-history.csv"))
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", args.repo) or not 1 <= args.limit <= 50:
        parser.error("Use OWNER/REPO and a limit between 1 and 50")
    prefix = f"repos/{args.repo}/actions/runs"
    runs = gh(f"{prefix}?per_page={args.limit}")["workflow_runs"]
    rows = []
    for run in runs:
        attempt = int(run["run_attempt"])
        pages = gh(f"{prefix}/{int(run['id'])}/attempts/{attempt}/jobs?per_page=100", True)
        for page in pages:
            rows.extend(row(run, j) for j in page["jobs"])
    with args.out.open("x", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, fieldnames=FIELDS)
        writer.writeheader()
        writer.writerows({k: safe_cell(v) for k, v in r.items()} for r in rows)
    print(f"Exported {len(rows)} jobs from {len(runs)} runs to {args.out}. No GitHub writes performed.")


if __name__ == "__main__":
    main()
