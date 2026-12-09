# AXXA.DEV / Peersus — Zero-Budget CI Starter Kit

**Version:** 1.0 | **Prepared:** 2026-11-26 | **Author:** ChatGPT (GPT-6.2, OpenAI)

Model-generated engineering proposal, specifically prepared for AXXA.DEV. Not an official Avrea or GitHub distribution, and not an audit of the live Peersus repository. Review before merging. No premium subscription, paid API, database, persistent runner, or additional server is required by these examples.

## Start here

1. Give the entire archive and `AGENT_HANDOFF.md` to the agent that can inspect Peersus. Ask it to perform Phase 0 first, without write access if possible.
2. Review `docs/ARCHITECTURE.md`, `docs/ZERO_BUDGET.md` and `docs/ROADMAP.md`. Do not copy the complete archive into a repository blindly.
3. Run `python3 -m unittest discover -s tests -v` locally from this directory. The scripts use only the Python standard library; the audit tool additionally uses the free GitHub CLI (`gh`).
4. After confirming repository visibility and billing, copy `templates/peersus/.github/workflows/runner-smoke.yml` into a test branch, merge only after review, then dispatch manually from the default branch. GitHub is the default; Avrea requires `CI_LAB_AVREA_ENABLED=true` in the reviewed public sandbox. A skipped smoke job is not evidence of success. This only checks runner availability, not Peersus.
5. Adapt `templates/peersus/.github/workflows/ci.yml` to the actual project. It intentionally requires `scripts/ci/verify.sh`, which the agent must write from verified build/test commands. Missing script fails the build. Do not configure it as required until validated.
6. Use `lab/` only in a reviewed, public sandbox repository if you want to experiment with queue failover. Do not enable it on untrusted branches or attach publishing, deployment or credentials.
7. Once Peersus is stable, consider the organization reusable workflow and onboarding template. Use a reviewed commit SHA, not an unpinned default branch.

## What is included

| Path | Purpose | Readiness |
| --- | --- | --- |
| `AGENT_HANDOFF.md` | Self-contained prompt for the implementation agent | Ready to hand off |
| `docs/ARCHITECTURE.md` | Design decisions and rationale | Review |
| `docs/ZERO_BUDGET.md` | Free-tier controls and cost policy | Review against account |
| `docs/FALLBACK.md` | Manual, preventive and automatic fallback | Design + isolated lab |
| `docs/CACHE_SECURITY.md` | Portable caches and security boundaries | Review |
| `docs/BENCHMARK.md` | Reproducible measurement plan | Ready to follow |
| `docs/ROADMAP.md` | Prioritized tasks, gates and rollout | Ready to hand off |
| `docs/REFERENCES.md` | Official references, verified facts and uncertainties | Ready |
| `templates/peersus/` | Manual smoke test and portable CI starter | Smoke ready for sandbox; CI needs adaptation |
| `templates/organization/` | Reusable workflow and onboarding example | Requires pilot and version pinning |
| `lab/` | Experimental bounded queue failover | Sandbox only; not production verified |
| `scripts/audit_runs.py` | Read-only GitHub job history and CSV export | Local; authentication required for private repos |
| `scripts/benchmark_command.py` | Time an explicitly selected project command and export JSON | Local or reviewed CI runner |
| `scripts/runner_policy.py` | Deterministic fail-closed routing reference | Locally tested; no provider integration |
| `config/policy.example.json` | Explicit cost and runner policy defaults | Example, not live settings |
| `tests/` | Offline unit tests | No network or credentials |

## Why this design

GitHub Actions remains the orchestrator. Standard hosted runners are free for public repositories; eligible private jobs consume plan allowances. Avrea is an optional accelerator, not a mandatory dependency. The first production phase uses GitHub by default and an explicit Avrea opt-in until cost and capacity signals are validated. A queued self-hosted job does not automatically move to a GitHub runner. The optional controller demonstrates a real cancel-and-redispatch mechanism, without pretending that it is a drop-in production PR fallback.

## Limits

No live code, organization permissions, account quota, runner availability, or actual benchmark results were inspected. Local tests validate logic, not GitHub/Avrea execution. The kit cannot guarantee zero charges; account-enforced limits, repository visibility, storage and provider policy must be verified. No secrets are included. No changes have been applied to your organization.
