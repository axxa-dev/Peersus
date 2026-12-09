# Agent task: Peersus CI/CD audit and zero-budget implementation

Prepared by ChatGPT (GPT-6.2, OpenAI), 2026-11-26, for AXXA.DEV. Treat this as a model-generated engineering handoff, not verified repository analysis.

## Role and objective

Act as a senior platform engineer and CI/CD security specialist. Inspect Peersus in axxa-dev, identify the actual stack and current pipeline, and propose the simplest reliable, fast, zero-additional-cost CI architecture. Peersus is the pilot for roughly 20 future projects. Use English for code, documentation, comments, reports, PRs and commits. Do not require a premium AI plan, paid CI service, extra VPS or database. Blacksmith access is pending; do not depend on it. Avrea works now; GitHub Actions remains the orchestrator and GitHub-hosted runners remain the baseline/fallback.

## Inputs and evidence

Read README and all docs in this kit. Dashboard snapshot: 56 runs/7 days, 55.4% success, 119 minutes duration, 0/25 GB displayed cache. Verify the scope; do not assume this equals Peersus billing or 25 actual failures. Verify source tree and actual workflow logs. Public docs in `docs/REFERENCES.md` support provider facts; confirm live account settings separately. The local scripts and lab are examples, not production-validated integrations.

## Phase 0 — Read-only, before edits

Inspect repository visibility, default branch, all workflows (including hidden files), existing axxa-dev/.github, rulesets, merge queue, required checks, runner setup, repository variables, package manifests/lockfiles, runtime and compiler versions, services, Dockerfiles, scripts, tests, artifacts, releases/deployment, submodules/LFS, current caching, historical job logs, failure reasons and permissions. Use `scripts/audit_runs.py` if useful. Never print secrets or request unnecessary permissions. Do not guess the stack. Report findings with paths, revisions and run IDs. Distinguish build/test errors, infra errors, configuration, cancellation and timeout.

Check Avrea account free eligibility, no-card hard cap, actual current usage, runner-size normalization, concurrency and queue caps, reset date, and cache cost. Check GitHub plan, visibility, compute/storage and spending controls. Never add a card, enable paid resources, or make private code public to save money. If no verified free route exists, stop and explain.

## Phase 1 — Portable CI baseline

Use GitHub standard hosted Linux as the initial baseline (choose OS/architecture based on evidence). Adapt the starter workflow to actual Peersus commands; implement its project-owned verification script, preserving existing test semantics. Remove duplicate push/PR work only when safe. Add cancellation of superseded verification runs, reasonable measured timeouts, deterministic dependency cache keys and least-privilege tokens. Keep release/deployment independent. Preserve required check names or coordinate migration; verify fork PR and merge queue behavior if applicable. Never declare a skipped build successful. Do not disable checks to improve success statistics.

## Phase 2 — Evidence-driven Avrea optimization

Benchmark identical SHA/workload/OS/toolchain on GitHub, Avrea 2 and 4 vCPU (larger only when justified). Record cold/warm cache, queue/setup/checkout/deps/build/test/upload, total latency, CPU/RAM/disk and normalized cost. Start with a small approved free-minute budget. Measure several samples where practical. Use the actual stack-specific caches and compatible maintained actions; no paid disks or static IPs. Keep GitHub for lightweight or no-benefit jobs. Use Avrea only if it is measurably beneficial and within verified free allowance.

## Phase 3 — Fallback, explicitly separate from build failures

First implement manual `CI_PROVIDER` override with GitHub default and document fresh-run recovery. Review account plan limitations on org variables. For automatic preventive routing, inspect official Avrea OpenAPI/CLI for authenticated usage and capacity signals. Do not invent endpoints or infer ephemeral capacity from a runner list. Use fresh authoritative facts, projected cost and headroom; unknown => verified free GitHub or stop. The provided offline policy is illustrative, not a reservation.

For actual queue saturation, GitHub multiple runner labels are AND, not fallback; execution timeout is not queue timeout. Evaluate `lab/` in a public sandbox, using its isolated manually dispatched smoke worker. The controller uses GitHub API dispatch run IDs, polls only its own worker, cancels after 120 seconds continuously observed queued, confirms cancellation, and dispatches GitHub exactly once. Validate API version, token, runner labels and cancellation semantics in sandbox. Do not activate for production until stable required check association and same source SHA are proven. Controller must not execute untrusted PR code with write tokens. Do not retry test/compile/security failures, spontaneous user cancellations, superseded revisions or releases. Handle races and orphans, ambiguous dispatch responses, API limits, budget and GitHub unavailability; no infinite loops. If production automatic fallback is too complex, keep GitHub default, preventive routing where verified, and manual recovery. State that limitation plainly.

## Phase 4 — Organization standards

After pilot validation, consolidate common deterministic logic in versioned `axxa-dev/.github` reusable workflows with reviewed full SHA pins. Keep repo-specific scripts and event semantics local. Evaluate onboarding templates and selected repository access. Private GitHub Free repos require repo variables. Roll out incrementally; do not overwrite existing workflows, rules or org settings. No secret inheritance by default.

## Deliverables

Produce a concise `CI_AUDIT.md` with evidence and failure classification, `CI_ARCHITECTURE.md` with alternatives and decision, `CI_BENCHMARKS.md` with measurements and gaps, `RUNNER_POLICY.md` with budget and failover semantics, `ROADMAP.md` with prioritized actionable tasks, a rollback guide and proposed patches. Use existing conventions rather than creating redundant documents. Include exact workflow paths, a diff, test commands, expected effects, risks, and open questions. Do not claim a result without execution evidence. Compare options with explicit cost and complexity tradeoffs. Use the included tests as a starting point.

## Authorization boundary

Read-only discovery first. Present findings and proposed changes before org-wide or destructive changes. Work on an isolated branch/patch, no force push, no deployment, no new paid resources, no changes to billing or permissions without authorization. Do not ask for broad PATs. No production watchdog with privileged actions token until trust model and required check behavior are reviewed. Do not treat this model-generated template as evidence that Peersus uses a particular stack.

## Acceptance

Known-good GitHub and Avrea runs with same revision/results; cold-cache correctness; measurable warm-cache or runner improvement; manual override; safe behavior when Avrea unavailable/full/unknown/exhausted; stable required checks; actual test failure stays failed; safe fork PRs; no duplicate publishing; no hidden spend; no infinite retry; reproducible audit and rollback. Automatic fallback is optional for initial rollout, but explain exactly what is and is not implemented. Prioritize correctness, security and zero cost, then reliability and speed. Start by returning Phase 0 findings and a ranked plan, not by blindly installing the archive.
