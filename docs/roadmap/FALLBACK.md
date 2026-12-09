# Runner failover design

## Reality check

`runs-on: [avrea-ubuntu-24.04-2-vcpu, ubuntu-24.04]` requires a matching runner with both labels; it is not an OR expression. `timeout-minutes` bounds execution after runner assignment, not the entire self-hosted queue wait. GitHub documents a 24-hour self-hosted queue limit. A fallback job with `if: failure()` cannot rescue a primary that is still queued, and retrying every test failure is incorrect.

## Stage 1: operational manual override (production starting point)

1. Set repository or approved organization variables `CI_PROVIDER=github` and `CI_AVREA_ENABLED=false`. The second is the opt-in kill switch. The next fresh workflow chooses GitHub. In the starter, manual dispatch input explicitly overrides the variable; select `github`.
2. Cancel the queued Avrea run from Actions. Confirm it is cancelled before replacing it; do not cancel releases blindly.
3. Trigger a new eligible run on the intended revision. Do not assume rerunning an existing workflow re-evaluates changed configuration, or that a manual dispatch checks the PR merge SHA. For an open PR, generate a fresh PR event using the normal review process, or have the agent implement a safe same-SHA check workflow. If branch has moved, verify the new revision explicitly.
4. Keep required check names and conditions stable; inspect the merge box. Never bypass required CI to recover from a provider issue.

CLI examples (authorized operator, review the actual repo/run first):

```sh
gh variable set CI_PROVIDER --repo axxa-dev/Peersus --body github
gh variable set CI_AVREA_ENABLED --repo axxa-dev/Peersus --body false
gh run view RUN_ID --repo axxa-dev/Peersus
gh run cancel RUN_ID --repo axxa-dev/Peersus
# Only for a reviewed manual workflow and the intended branch:
gh workflow run runner-smoke.yml --repo axxa-dev/Peersus --ref main -f provider=github
```

Organization variable: `gh variable set CI_PROVIDER --org axxa-dev --visibility selected --repos Peersus --body github` (requires permission and may alter selected visibility; do not run blindly). Free private repos require local variables. Verify actual default branch name.

## Stage 2: preventive routing

Implement a lightweight trusted routing job only after a reliable signal exists. Avrea published its API schema at `https://docs.avrea.com/openapi.json`; inspect it and the documented CLI/billing endpoints. No capacity API semantics or permission model have been verified for this account. The reference selector accepts externally collected facts, does not invent endpoints. Require freshness, projected cost, provider availability and sufficient headroom. If any fact is unavailable, route to verified free GitHub or stop. GitHub self-hosted runner listings are not proof of Avrea available capacity. Use bounded checks, a circuit breaker, and no privileged token in fork code. A routing decision is not a reservation; simultaneous jobs can still saturate a provider.

## Stage 3: experimental queue watchdog (included)

`lab/` is an isolated, manually dispatched public-repository smoke-test prototype. The GitHub-hosted controller uses only repository `GITHUB_TOKEN` with `actions: write` to dispatch and cancel its own single-job workers. The worker uses no secrets, no checkout, no deployment, and only smoke commands. The controller checks the exact workflow run ID returned by the documented 2026-03-10 dispatch API and verifies the branch head SHA and attempt. Only the controller's own worker may be cancelled. If the Avrea job is continuously observed queued for 120 seconds, it requests cancellation, waits for a terminal cancelled result, and dispatches exactly one GitHub worker. A completed failure or spontaneous cancellation is not retried. The controller fails if evidence is missing or ambiguous. If a job starts during the cancel race, it may have executed part of its read-only workload; never use this design for side effects.

### Sandbox setup

Use an existing public sandbox (do not publish private code). Copy the two `lab/.github/workflows/*.yml` files and `lab/scripts/queue_controller.py` into it at the indicated paths, review, and merge to its trusted default branch. GitHub requires workflow_dispatch definitions on the default branch. Enable Avrea for this sandbox only if eligible. Verify no payment method/paid features and sufficient free quota. Set repository variable `CI_LAB_AVREA_ENABLED=true` to opt in. Dispatch `CI fallback lab` with `provider=github` first, then `provider=avrea` only if appropriate. Do not intentionally flood provider queues; mock unit tests simulate saturation. Disable/remove the variable after experiments. If the controller is cancelled or loses API access, manually inspect child run IDs in logs and cancel orphaned workers if required.

### Known lab limitations

- Public, trusted default branch, manual event only. No production PR or merge queue equivalence, no production cache or project build. Do not make the lab check required.
- GitHub-hosted controller itself can queue. Dispatch may fail or return a response without an ID; it fails closed and may leave an orphan. Network/API failure or parent cancellation may leave a child queued. No cross-run atomic lease or persistent state. Check logs; never replay a mutating request after an ambiguous response.
- A queued job cancelled by the provider before the threshold is ambiguous; the lab intentionally fails rather than treating it as infrastructure. Provider budget exhaustion should be handled preventively or manually until evidence is trustworthy.
- Cancellation operates on the entire isolated worker run, not an individual job. Controller verifies final result; no force-cancel. Child workflow must not have a concurrency gate, dependencies, environment approval or multiple jobs, because these would confuse queue detection.
- The threshold measures continuous observed queued state, not exact provider queue age. Worker execution may begin between polling and cancellation. An in-progress run is not retried on arbitrary failure. Controller polls for a bounded period; GitHub API availability is not guaranteed.
- The API contract and labels were checked in docs, not exercised against GitHub/Avrea. Offline tests are simulations. No live claims.

## Production acceptance before automatic fallback

Demonstrate stable required checks on the original SHA, including fork PRs and merge queues. Use native GitHub path for untrusted forks; avoid giving an actions-write token to untrusted code. If an external GitHub App is needed, scope to the pilot and use a narrowly authorized controller. Separate control and data planes. Validate cancellation races, parent cancellation/orphans, deduplication, ambiguous API outcomes, head moves, permissions, quota, controller outage, actual test failure and user cancellation. Never use failover for deployment or release. If the complexity outweighs the benefit, retain manual + preventive routing.
