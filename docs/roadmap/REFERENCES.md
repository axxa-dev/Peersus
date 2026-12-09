# References and evidence register

Checked against public documentation on 2026-11-26. Account-specific behavior remains unverified. The kit paraphrases the sources rather than reproducing provider documentation.

| ID | Source | What it supports |
| --- | --- | --- |
| G1 | https://docs.github.com/en/actions/how-tos/write-workflows/choose-where-workflows-run/choose-the-runner-for-a-job | Public standard runner specs/free usage and label semantics |
| G2 | https://docs.github.com/en/billing/concepts/product-billing/github-actions | Compute/storage billing, private allowance, larger runner charges |
| G3 | https://docs.github.com/en/actions/reference/limits | 24-hour self-hosted queue limit |
| G4 | https://docs.github.com/en/actions/reference/runners/self-hosted-runners | Self-hosted runner routing |
| G5 | https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-variables | Organization variable restriction for private GitHub Free repositories |
| G6 | https://docs.github.com/en/actions/reference/workflows-and-actions/reusing-workflow-configurations | Reusable workflow access and runner context |
| G7 | https://docs.github.com/en/rest/actions/workflows | Dispatch response with run ID (2026-03-10 API example) |
| G8 | https://docs.github.com/en/rest/actions/workflow-runs | Run cancellation and permissions |
| G9 | https://docs.github.com/en/rest/actions/workflow-jobs | Read-only jobs listing |
| G10 | https://docs.github.com/en/actions/concepts/security/github_token | workflow_dispatch exception to recursion prevention |
| G11 | https://github.com/actions/checkout/commit/3d3c42e5aac5ba805825da76410c181273ba90b1 | Reviewed source reference for checkout v7.0.1 pin (not a security audit) |
| A1 | https://avrea.com/payment-terms | 3,000 free monthly base minutes, usage-based pricing |
| A2 | https://docs.avrea.com/changelog/ | Oct 30 no-card hard limits, Oct 19 weighted minutes, Nov 23 API schema, Nov 2 paid disks |
| A3 | https://docs.avrea.com/runners/ | Pinned Ubuntu labels and usage-dependent concurrency |
| A4 | https://docs.avrea.com/cache/overview/ | Transparent cache types |
| A5 | https://docs.avrea.com/static-ip/ | Paid reserved static IPs |
| A6 | https://docs.avrea.com/right-sizing/ | Runner utilization recommendations |
| A7 | https://docs.avrea.com/openapi.json | Published API schema URL; endpoint semantics not verified in this project |
| A8 | https://docs.avrea.com/cache/packages/overview/ | Package cache support and configuration |

## Unknowns to resolve

- Peersus stack, public/private status, existing workflows, check rules, logs, baseline and org policies.
- Avrea organization entitlement, payment method, current allowance, actual concurrency cap, API/CLI permissions and real-time capacity signals.
- GitHub account plan, spending controls, storage and free compute available for any private repositories.
- Live behavior of the lab with the documented API version and token permission policies.
- Actual performance, cache hits, provider-specific image differences, precise queue and cost metrics.

Model-authored proposals: 80/90% budget thresholds, 120-second queue grace, 10-second polling, one automatic retry in the lab, GitHub-default routing and organization rollout structure. These are not provider defaults or measured outcomes.
