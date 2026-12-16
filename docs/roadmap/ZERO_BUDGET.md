# Zero-budget operating policy

**Target: zero additional spend, not zero resource consumption.**

## Verified provider facts (2026-11-26)

- GitHub standard hosted runners for public repositories are free and unlimited subject to usage policies and service limits. Standard Linux x64 public runners are listed as 4 vCPU, 16 GB RAM, 14 GB SSD; eligible private compute and storage are allowance-based. Larger runners are billable even for public repositories. [G1, G2]
- Avrea advertises 3,000 free base minutes each month. Runner sizes consume the allowance at different rates; the changelog explicitly gives 2,000 runtime minutes for 4 vCPU/8 GB or 1,000 for 8 vCPU/16 GB. Do not treat every runner minute as one base minute. [A1, A2]
- Avrea's October 30, 2026 policy states that organizations without a payment method have a hard free-minute limit, up to 64 concurrent vCPUs, up to two hours per job and 256 queued jobs; exhausted allowance can cancel new jobs while queued jobs wait for a reset or card. Free minutes apply to one organization per admin. Confirm account-specific limits. [A2]
- Avrea persistent disks are paid; reserved static IPs are paid. Avoid these and all sandboxes until their cost is understood. [A2, A5]

## Required before using Avrea

- Verify in the actual Avrea billing console that the organization qualifies for the allowance, has no payment method if you want its documented hard cap, and has no paid add-ons. Do not add a card just to bypass queue limits.
- Verify GitHub repository visibility, account plan, current usage, storage, and spending controls. Where available, use a $0 stopping budget for applicable metered products. An alert-only budget is not a hard cap.
- If a private repository has no free GitHub compute remaining and no safely available Avrea quota, pause builds or run tests locally; do not automatically route to a potentially billable runner.
- Check current allowance, reset date, runner rate ratios and concurrency. Do not automate billing settings or create paid resources.

## Proposed operating thresholds

| Verified Avrea base allowance used | Action |
| --- | --- |
| Below 80% | Allow only selected, benchmarked workloads |
| 80–89.99% | Only explicitly classified heavy/valuable workloads |
| 90% or above | Prefer eligible GitHub runner; stop if it cannot run free |
| Unknown or stale | Prefer eligible GitHub runner; stop otherwise |

Reserve projected consumption before admitting a job where practical. Concurrent requests may race; the thresholds are advisory and not a billing guarantee. An account-enforced hard cap remains essential. Actual usage may be delayed. Avoid using historical wall-clock duration as a billing signal.

## Configuration

`CI_PROVIDER=github` is the safe starter default. Set both `CI_AVREA_ENABLED=true` and `CI_PROVIDER=avrea` only after verifying the no-card/free entitlement and selecting an appropriate repository. Repository-level variable overrides may supersede organization variables; audit precedence. Set `CI_PROVIDER=github` and `CI_AVREA_ENABLED=false` before reaching the quota. The starter intentionally restricts Avrea to public repositories and does not enforce private GitHub quotas; do not enable it on private repositories until free eligibility is verified and appropriate safeguards are added. The optional lab requires a separate explicit `CI_LAB_AVREA_ENABLED=true` and public repository; it intentionally does not inspect billing.

The offline reference selector in `scripts/runner_policy.py` requires evidence of zero-cost eligibility, fresh authoritative capacity and a projected base-minute cost before choosing Avrea; no API adapter is implemented. For private GitHub compute it requires an explicit verified eligibility flag. Its output is a decision, not a reservation or budget cap. `config/policy.example.json` documents suggested defaults; the reference selector does not load that file. The separate `config/facts.example.json` is the selector input and defaults to stopping.

## Cost model

Use actual provider rates and measured execution times. For a runner whose base-minute multiplier is `m`, a job of `t` runtime minutes consumes approximately `m*t` base minutes (verify provider rounding and accounting). Sum per job, not per workflow wall time. Storage, artifacts and package registry usage need separate checks. Start with a small benchmark budget (e.g. 30 base minutes maximum, subject to the account allowance). No premium feature is required by this kit.

References: `REFERENCES.md`.
