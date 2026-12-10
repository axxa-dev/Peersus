# Architecture decision record — AXXA.DEV CI

**Status:** Proposed | **Source:** ChatGPT (GPT-6.2), 2026-11-26

## Context and constraints

Peersus is the pilot for an intended portfolio of about 20 projects. The owner needs fast, reliable CI at zero additional spend. Avrea is accessible; Blacksmith onboarding is blocked. GitHub Actions remains the control plane. All project artifacts are to be in English. The repository's stack and visibility are not verified.

The supplied dashboard showed 56 runs over seven days, 55.4% success, 1h 59m duration, and 0 B out of 25 GB cache. This implies roughly 25 non-successful runs if the rate uses that denominator, but cancellations and actual failures must be distinguished. Duration may not equal billable job minutes. The dashboard alone cannot establish performance or a monthly forecast.

## Decision

```mermaid
flowchart TD
  E[Push / PR / manual] --> P[GitHub Actions policy]
  P -->|Default / fork / unknown capacity| G[GitHub standard Ubuntu]
  P -->|Verified budget + allowed capacity| A[Avrea pinned Ubuntu]
  A -->|Queue timeout in isolated worker lab| W[Cancel and confirm]
  W --> G
  G --> V[Same project-owned verification script]
  A --> V
  V --> C[Stable required CI result]
```

The queue arrow is a target architecture, not a native GitHub feature. The production starter uses manual selection only. The lab has a separate manually triggered controller and does not establish PR check equivalence.

| Decision | Why | Revisit when |
| --- | --- | --- |
| GitHub standard Linux default | No additional compute cost for public repos, native checks, minimal moving parts | Real measurements show meaningful benefit elsewhere |
| Avrea 2 or 4 vCPU selectively | Faster hardware/caches may reduce latency; larger runners consume allowance faster | Compare p50/p95 and normalized billing |
| Pin Ubuntu 24.04 on both | Minimize OS rollout drift | Project requires another image |
| No Blacksmith dependency | No access currently; avoid blocked rollout | Access granted and verified pricing |
| No proprietary CI migration | Same workflows on both providers | Explicit reason with proven portability |
| No paid persistent disks, static IPs or sandboxes | Cost and vendor lock-in | Owner explicitly approves spend |
| Project-owned verify script | Same correctness and tests across runners | Stack-specific requirements justify separate jobs |
| No release failover | Avoid duplicate publishing or deployment | Separate idempotent release design approved |

## Workflow layers

- Repository: event filters, project-specific setup, `scripts/ci/verify.sh`, test/build artifacts, required check names.
- Organization: reviewed reusable workflow, shared defaults, onboarding templates, pinned versions. Public reusable workflows may be consumed only when caller policy allows. Private GitHub Free repositories cannot access organization variables; configure repository variables if needed.
- Execution: GitHub standard runner, then optional Avrea. Treat images as similar, not identical. Test OS, CPU, memory, available disk, architecture and toolchain.
- Routing: simple manual variable first. An automatic selector needs a fresh authorized capacity/budget signal and must not confuse ephemeral runner absence with provider failure. A snapshot is not an atomic reservation.
- Results: one stable check tied to the actual revision and actual validation result. Do not mark a cancelled or skipped build as success. Verify PR merge refs, merge queues and branch protection before replacing existing checks.

## Workload allocation

Start with everything on GitHub. Move only measurable bottlenecks (heavy compilation, integration/E2E, Docker builds) to Avrea. Keep lint, metadata automation, dependency review and trusted release orchestration on GitHub unless evidence suggests otherwise. Fork PRs stay on GitHub in the starter. Never execute untrusted code with write tokens or secrets.

## Reusable workflow layout

Suggested organization repository: `axxa-dev/.github`, after checking what already exists. Put reusable workflows in `.github/workflows/`, starter templates in `workflow-templates/`. The organization example accepts a restricted provider choice and consumes the caller repository's verification script. Publish a reviewed version, resolve its full SHA, and pin callers. The caller's billing context applies. Keep independent release workflows with deliberate permission and concurrency policies.

## Non-goals

No generic self-hosted runner on a production VPS, no paid orchestration service, no persistent storage service, no production GitHub App until justified, no duplicated CI running merely for benchmarking on every commit. Do not make a private project public to save money without owner approval.
