# Validation report

Prepared by ChatGPT (GPT-6.2), 2026-11-26.

- 28 offline Python unit tests passed, covering reference routing, budget thresholds, unknown/stale data, fork policy, read-only CSV helpers, local timing, simulated queue fallback, cancellation confirmation, actual failure, revision mismatch and cancellation races.
- All six workflow YAML files parsed successfully with a YAML parser, and all JSON files parsed. This is syntax parsing, not full GitHub Actions schema validation; actionlint was not installed in the generation environment.
- The example facts file correctly returns `stop` with exit code 2. The benchmark wrapper completed a local trivial command. These are not Peersus performance measurements.
- No live GitHub API request, Avrea job, billing setting, or Peersus workflow was executed. Queue controller tests use fake APIs, not the provider. Agent must validate end-to-end behavior and security in an eligible sandbox.
- The organization onboarding template includes an intentional SHA placeholder and the Peersus CI starter requires an actual project verification script. These are not production-ready drop-ins.
