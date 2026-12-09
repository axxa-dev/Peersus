# Implementation roadmap / TODO

Owner: AXXA.DEV; pilot: Peersus. Author: ChatGPT (GPT-6.2). All statuses are unstarted unless independently verified.

## P0 — Read-only audit and no-spend gate

- [ ] Confirm repository visibility, default branch, workflow files, required check names and plan.
- [ ] Confirm Avrea free eligibility, no payment method/paid add-ons, current base usage and reset, GitHub billing/storage limits.
- [ ] Identify stack, lockfiles, runtime, build/test commands, Docker/services, artifacts, release and deployment paths.
- [ ] Inspect recent unsuccessful jobs and classify failure vs cancellation; collect baseline CSV.
- [ ] Produce evidence-based findings with file paths, workflow run IDs, and assumptions. No changes yet.

Exit: owner can distinguish verified data from proposals and approve a scoped pilot.

## P0 — Portable CI baseline

- [ ] Establish successful GitHub-hosted CI for a known-good revision.
- [ ] Implement project-owned `scripts/ci/verify.sh` or equivalent using existing commands.
- [ ] Review push/PR duplication, branch filters, path filters, merge queue, matrix, concurrency and timeouts.
- [ ] Add safe cache keys and validate cold-cache behavior.
- [ ] Preserve existing required checks until equivalent new checks are demonstrated.
- [ ] Pin dependencies and GitHub actions; restrict token permissions.

Exit: correct checks on push/PR (and merge queue if enabled), no unexpected spend, no skipped-test false positives.

## P1 — Avrea pilot and benchmarks

- [ ] Test GitHub and Avrea smoke manually on eligible public sandbox.
- [ ] Measure comparable 2/4 vCPU Avrea workloads against standard GitHub.
- [ ] Enable only applicable free cache features, measure hit rate.
- [ ] Confirm same results and artifacts across providers.
- [ ] Set repository-scoped provider variable; test manual disable and fresh-run recovery.

Exit: choose provider per workload using measured evidence. GitHub default unless Avrea has verified value.

## P1 — Fallback policy

- [ ] Review official Avrea API schema and CLI for fresh usage/capacity data; no invented endpoints.
- [ ] Test offline selector and implement trusted signal adapter only if support exists.
- [ ] Run isolated controller lab on a public sandbox, not production. Record API response behavior, permissions, cancellation, queue states.
- [ ] Test saturation via mocked API/controlled sandbox, not intentional load abuse.
- [ ] Verify same revision, stable required check semantics, bounded retries, race handling and orphan cleanup.
- [ ] Confirm safe behavior for unknown capacity, exhausted budget, unavailable GitHub, PR forks and user cancellation.
- [ ] Decide whether automatic queue fallback is worth maintaining; otherwise document preventive + manual fallback.

Exit: no false green check or uncontrolled duplicate execution. No deployment fallback. Production activation requires review.

## P2 — Organization standardization

- [ ] Audit existing axxa-dev/.github structure; avoid overwrites.
- [ ] Publish reviewed reusable workflow, pin exact revision in pilot caller.
- [ ] Add onboarding template and document provider override, repository variable constraints, rollback.
- [ ] Test one additional repository with a different stack before scaling.
- [ ] Roll out incrementally to remaining repositories; no mass settings change without approval.
- [ ] Review quota and latency periodically; remove obsolete workflows after migration.

## Acceptance matrix

| Case | Expected behavior |
| --- | --- |
| GitHub eligible, Avrea disabled | GitHub validation succeeds or reports actual failure |
| Avrea eligible and selected | Same validation, measurable value |
| Unknown/stale capacity or usage | Verified free GitHub, otherwise stop |
| Avrea queue timeout in lab | Cancel own worker, confirm, one GitHub worker |
| Avrea spontaneous cancellation | Fail closed; no blind retry |
| Actual test or build failure | Failed CI; no automatic fallback |
| User cancellation / new commit | No automatic resurrection; clean up orphan |
| API error / dispatch ambiguity | Fail closed, no blind mutating retry |
| Fork PR | GitHub, read-only token, no secrets |
| Branch moves | Do not report success for different SHA |
| Private quota exhausted | Stop unless another verified free route exists |
| Release/deployment | Never automatic failover |
