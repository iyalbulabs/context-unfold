# Contributing to Context Unfold

Welcome! Iyalbu Labs builds free, open-source engineering tools. This project is currently at specification stage; early feedback and evidence are particularly valuable.

## Where to start
- Discuss a reproducible problem or design change in a GitHub issue before major implementation work.
- Read [the specification](docs/SPEC.md), especially the evidence semantics, non-goals, privacy requirements and release gates.
- Provide minimal, sanitized test fixtures; distinguish actual observed evidence from synthetic fixtures and estimates.
- Explain why a proposed change matters, how it is validated, and how it affects adapter compatibility and performance.

## Engineering rules
- No additional model inference, prompt injection, or hidden agent calls in the observability pipeline or CI.
- Prefer deterministic analysis and transparent provenance; unknown must remain unknown.
- Protect sensitive local data. Do not commit real private transcripts, credentials, proprietary source or personal information.
- Include automated tests for parsers, schema changes, redaction and regression cases. Respect dependency and upstream licenses.
- Keep pull requests focused and reviewable. Be constructive and respectful.

## Licensing
Contributions are accepted under the repository's [MIT license](LICENSE). There is **no separate contributor license agreement (CLA)**. Submit only material that you have the rights to contribute under MIT. Third-party materials remain subject to their applicable licenses.

## Branch protection

Work in a fork and submit a focused pull request to main. Direct pushes to main are restricted to the administrator. Non-admin PRs require one approving review, resolved conversations, and stale approvals are dismissed after new commits. The administrator can bypass this during initial development. Force pushes and deletions are disabled in the branch rule.
