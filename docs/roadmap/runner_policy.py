#!/usr/bin/env python3
"""Offline reference policy. No API, no reservations, no billing enforcement."""
import argparse
import json
import math
from pathlib import Path

GITHUB = "ubuntu-24.04"
AVREA = "avrea-ubuntu-24.04-2-vcpu"


def number(value):
    return type(value) in (int, float) and math.isfinite(value)


def select(facts):
    def github(reason):
        if facts.get("github_free_verified") is True:
            return {"provider": "github", "runner": GITHUB, "reason": reason}
        return {"provider": "stop", "runner": None, "reason": reason + "; GitHub free eligibility not verified"}

    mode = facts.get("mode", "auto")
    if mode not in ("auto", "github", "avrea"):
        return {"provider": "stop", "runner": None, "reason": "invalid mode"}
    if mode == "github":
        return github("manual GitHub selection")
    if facts.get("trusted_workload") is not True:
        return github("untrusted or unknown workload")
    if facts.get("avrea_enabled") is not True or facts.get("avrea_free_verified") is not True:
        return github("Avrea disabled or free eligibility unknown")
    if facts.get("capacity_verified") is not True or facts.get("provider_healthy") is not True:
        return github("Avrea capacity/health unavailable")
    age = facts.get("signal_age_seconds")
    if not number(age) or not 0 <= age <= 60:
        return github("stale or unknown capacity/budget signal")
    used, allowance, projected = (facts.get(k) for k in ("base_minutes_used", "base_minutes_allowance", "projected_base_minutes"))
    if not all(number(x) for x in (used, allowance, projected)) or used < 0 or allowance <= 0 or projected <= 0:
        return github("missing/invalid normalized billing facts")
    percent = 100 * (used + projected) / allowance
    if percent >= 90:
        return github("projected hard threshold reached")
    if percent >= 80 and facts.get("high_value_workload") is not True:
        return github("projected soft threshold; low/unknown benefit")
    if facts.get("high_value_workload") is not True and mode == "auto":
        return github("no measured acceleration benefit")
    return {"provider": "avrea", "runner": AVREA, "reason": "fresh verified capacity and projected free budget; not an atomic reservation"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("facts", type=Path, help="JSON file of verified facts, not credentials")
    args = parser.parse_args()
    facts = json.loads(args.facts.read_text())
    if not isinstance(facts, dict):
        parser.error("facts must be a JSON object")
    decision = select(facts)
    print(json.dumps(decision, indent=2))
    return 2 if decision["provider"] == "stop" else 0


if __name__ == "__main__":
    raise SystemExit(main())
