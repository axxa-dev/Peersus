# Benchmark plan (no additional paid tools)

## Baseline

Use a reviewed known-good commit, same Ubuntu version, x64 architecture, runtime versions, lockfiles, build/test commands, environment and artifact policy. Do not benchmark release/publish operations. Record repository visibility and actual provider allowance. Start with GitHub standard `ubuntu-24.04`; compare Avrea `avrea-ubuntu-24.04-2-vcpu` and `avrea-ubuntu-24.04-4-vcpu` only if free quota allows. Consider 4 vCPU/8 GB variant if memory data justifies it. Do not default to 8/16 vCPU.

## Procedure

1. Run the manual smoke workflow on GitHub, then Avrea with explicit opt-in. This measures provisioning only, not project speed.
2. Audit actual workflows and establish project-specific verification commands. Ensure both runners produce the same result.
3. Benchmark at least three samples per selected runner when allowance permits. Run sequentially, alternate providers, and record cache states. Start small: stop if the pre-approved benchmark base-minute budget is reached.
4. Cold cache: use a new controlled key or cache disabled for that benchmark; do not delete shared caches. Warm cache: repeat identical keys. Record cache hit/miss and any provider-side package caches that remain warm; do not claim fully cold if those cannot be cleared.
5. Record queue time, setup, checkout, dependencies, compile, tests, upload and total end-to-end latency. Use `/usr/bin/time -v` for individual Linux commands if available; note peak RSS is command-level, not whole-run VM usage. Use runner metrics for CPU/memory/disk if available. GitHub job timestamps are approximate; actual start may not mean a runner began executing user commands.
6. Compare median and range (p95 only meaningful with adequate sample size). Select the fastest *cost-eligible* option based on end-to-end latency and normalized allowance consumed. Do not conflate failed fast jobs with successful fast jobs.

## Local read-only history collection

```sh
gh auth status
python3 scripts/audit_runs.py --repo axxa-dev/Peersus --limit 15 --out peersus-ci-history.csv
```

The script collects recent workflow runs and latest-attempt job metadata using `gh api`, not logs, and writes CSV. It makes one list request per run plus pagination, with a capped sample. It does not modify GitHub, request secrets, or run jobs. Job names and URLs may disclose repository metadata; review output before sharing. No exact queue/billing data is invented. Missing timestamps are blank. Private repository access depends on your existing credentials.

## Time a known-safe project command

Run this only after the agent has reviewed the project command (it executes the command you supply; no shell is invoked by the wrapper). Use unique output paths and the same verified revision on both providers. The report contains local runtime only, not queue time or billing.

```sh
python3 scripts/benchmark_command.py --provider github --cache-state warm --out benchmark-github.json -- bash scripts/ci/verify.sh
```

The wrapper executes exactly once and records exit status and elapsed time. It returns the underlying failure status; it does not silently ignore test errors. Repeat manually within the approved free-minute budget. Do not pass secrets as command arguments, because they appear in the report.

## Report template

| Runner | SHA | Cache state | n | Median total | Median job | Range | Base minutes | Result |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| GitHub 24.04 | TBD | Cold | TBD | TBD | TBD | TBD | 0 compute cost if public | TBD |
| GitHub 24.04 | TBD | Warm | TBD | TBD | TBD | TBD | TBD | TBD |
| Avrea 2 vCPU | TBD | Cold | TBD | TBD | TBD | TBD | TBD | TBD |
| Avrea 2 vCPU | TBD | Warm | TBD | TBD | TBD | TBD | TBD | TBD |
| Avrea 4 vCPU | TBD | Cold | TBD | TBD | TBD | TBD | TBD | TBD |
| Avrea 4 vCPU | TBD | Warm | TBD | TBD | TBD | TBD | TBD | TBD |

Choose Avrea only if the benefit is measurable, the allowance remains safe, and reliability is not worse. Proposed initial target: meaningful 20%+ reduction in median end-to-end latency; not a guarantee or requirement to force migration.
