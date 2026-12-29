---
name: release-review
description: Review a release candidate for compatibility, verification and rollback readiness.
metadata:
  version: "1.0.0"
---

# Review a release candidate

Identify the candidate revision, its intended consumers and the previous release.
Compare public contracts, persisted formats and default behavior. For each
breaking change, identify a migration path or a deployment order.

Check the recorded test results for each supported target. Distinguish executed
checks from planned checks. Flag missing evidence and failed checks.

Describe what a rollback would restore and which data changes would survive it.
Report blockers first, followed by evidence and remaining uncertainty. Leave
the release and deployment state unchanged.
