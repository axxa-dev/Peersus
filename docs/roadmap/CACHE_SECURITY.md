# Caching, security and reliability checklist

## Cache

Avrea documents a transparent GitHub Actions cache for compatible actions, checkout acceleration, LFS, build and package caches. The dashboard shows 0 B / 25 GB, but that is not proof of broken caching. Confirm scope, cache eligibility and hit rate. The agent should inspect lockfiles and job logs before choosing tools.

| Cache | Initial decision |
| --- | --- |
| Language dependency cache | Enable only for actual lockfile and package manager; prefer setup action's supported cache |
| GitHub Actions cache | Use compatible maintained action; verify actual hit/miss on each provider |
| Checkout acceleration | Enable if available within free plan, measure checkout |
| LFS/submodule cache | Only if used; verify repository boundaries |
| Go/Bazel/Turborepo/compiler cache | Only if stack needs it; measure |
| Docker BuildKit cache | Evaluate for real Docker workload, verify supported backend and usage |
| Persistent disks | Disabled (paid; not needed) |

Use deterministic keys with OS, architecture, toolchain version, lockfile hash and build flags where appropriate. Cache dependencies rather than blindly caching installed trees. Ensure cold-cache correctness. Use supported action versions pinned to verified commit SHAs. Treat caches as potentially provider-local and untrusted data; do not assume Avrea and GitHub share entries. Never cache secrets, credentials, private config, signing keys or tokens. Avoid untrusted write access to privileged caches. Set artifact retention to the minimum useful period; do not use cache as a release artifact store. Do not configure private registries or tokens without reviewing security and cost.

## Security

- Default token permissions `contents: read`; scope write permissions to specific trusted jobs.
- `pull_request` for untrusted code, never execute PR code in a privileged `pull_request_target` or `workflow_run` context.
- GitHub-hosted runner for fork PRs in starter. No organization secrets on fork jobs. Avoid persistent self-hosted runners for untrusted public PRs.
- Pin external actions by reviewed full SHA. The starter pins checkout v7.0.1; review current security advisories and compatibility before adopting.
- Use `persist-credentials: false` on checkout unless explicitly needed. Never interpolate untrusted input into shell source; use environment variables and allowlists.
- Restrict workflow dispatch rights and runner labels. Require reviewed changes to central workflows. No broad PATs or `secrets: inherit` by default.
- Separate CI from releases and deployments; use protected environments, explicit permissions, and idempotent release behavior.
- Review Dependabot for workflows and dependencies; evaluate free public-repo native security features and local open-source scanning only after checking eligibility. No premium scanner assumed.
- Protect required checks; a skipped, cancelled or failed actual validation is not a substitute for successful CI. Validate rulesets and merge queue before enabling a new required check.
- Audit artifact integrity, SBOM and attestations if relevant and available at no additional cost.

## Reliability

Cancel superseded verification runs only, not releases. Choose sensible timeouts using measured p95, not arbitrary values. Test baseline with a known-good revision. Classify failures from logs; never alter assertions solely to increase success rate. Monitor queue, execution and end-to-end time separately.
