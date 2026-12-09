#!/usr/bin/env python3
"""Measure one explicit command; no network, runner provisioning or billing API."""
import argparse
import datetime as dt
import json
import platform
import subprocess
import time
from pathlib import Path


def measure(command):
    started = dt.datetime.now(dt.timezone.utc).isoformat()
    start = time.monotonic()
    process = subprocess.run(command, check=False)
    return {"started_at_utc": started, "elapsed_seconds": round(time.monotonic() - start, 3), "exit_code": process.returncode}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--provider", required=True, choices=["github", "avrea", "local"])
    parser.add_argument("--cache-state", required=True, choices=["cold", "warm", "unknown"])
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        parser.error("supply a reviewed command after --")
    # Exclusive creation prevents accidental overwrite or a duplicate run with same output.
    with args.out.open("x", encoding="utf-8") as f:
        result = measure(command)
        report = dict(result, provider=args.provider, cache_state=args.cache_state, command=command, machine=platform.machine(), os=platform.system())
        json.dump(report, f, indent=2)
        f.write("\n")
    print(f"Benchmark: {result['elapsed_seconds']} s, exit {result['exit_code']}; report {args.out}")
    code = result["exit_code"]
    return 128 - code if code < 0 else code


if __name__ == "__main__":
    raise SystemExit(main())
