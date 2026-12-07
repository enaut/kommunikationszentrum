---
name: merge
description: >-
  Prepare and publish a GitHub pull request for explicitly requested changes in the Kommunikationszentrum repository, then leave it open for manual review. Use only when the user explicitly invokes this skill or requests this workflow; do not invoke for review or preparation alone.
disable-model-invocation: true
---

# Prepare a pull request for manual review

Treat invocation as authorization to prepare and publish a GitHub pull request, not to merge it. The PR must remain open for a human to review and decide what happens next.

## Preflight

1. Identify the exact requested changes and their current state. Inspect the repository, current branch, working tree, diff, and relevant commit history. Read the applicable `AGENTS.md`, `.github/copilot-instructions.md`, and any component-specific instructions for changed paths.
2. Preserve all unrelated changes. Do not discard, overwrite, reset, or include unrelated user work. If the requested changes cannot be safely separated from unrelated edits, or their intended scope is unclear, stop and ask the user.
3. Confirm the GitHub CLI is available and authenticated, and confirm the Git remote maps to `enaut/kommunikationszentrum`. The intended PR base is the repository's current default branch, presently `main`; re-check it rather than assuming it has not changed. If access or repository identity cannot be verified, stop.
4. Check the current repository and destination rules relevant to creating a PR, including required checks, review requirements, and merge-queue policy. Report any constraints that affect the PR; do not bypass protections or treat missing, pending, failing, or unverifiable required checks as passed.

## Prepare and publish

1. If the changes are uncommitted, make a topic branch without disturbing the working tree, then stage and commit only changes that clearly belong to the request. Use a descriptive branch name consistent with the change (`feat/` or `fix/` when applicable) and a concise commit subject that describes the change. Do not invent an issue number or title convention. If a necessary commit message or scope is ambiguous, ask.
2. If the work is already on a feature branch, keep its existing history. Update it against the current destination without rewriting published history. Resolve straightforward conflicts only when the intended result is unambiguous. For ambiguous conflicts, stop and ask the user; do not guess or stage unrelated resolutions.
3. Run relevant checks before publication, based on the changed components and their applicable instructions. For server changes, run `cargo test -p spacetime-module` as documented in [docs/src/development/server.md](../../../docs/src/development/server.md#testing). For documentation changes, run `mdbook build` from `docs/`, as the documentation workflow does in [`.github/workflows/deploy-docs.yaml`](../../../.github/workflows/deploy-docs.yaml). For Admin changes, use the documented Dioxus build process in [docs/src/setup/admin-interface.md](../../../docs/src/setup/admin-interface.md) and `.github/copilot-instructions.md`; do not use Cargo to build or launch the Admin app. Run other checks only when their exact invocation is established by applicable project instructions or configuration. Do not use production services or mutate production data for routine validation.
4. The project instructions require asking whether to update the mdBook documentation after significant changes, and also whether to update `.github/copilot-instructions.md` for architectural changes. Ask only when those conditions apply, honor the user's answer, and complete any requested updates before continuing.
5. Push the topic branch and create or update a GitHub PR targeting the verified default branch. Explain the change accurately in the title and description, and link a relevant issue only when one is known. Create it ready for manual review unless the user requested a draft. Do not claim checks or reviews have passed before verifying them.
6. Verify that the PR exists, targets the intended base, contains exactly the requested changes, and is open. Review its diff and ensure no unrelated work was included.

## Handle Greptile and CodeRabbit AI findings

1. Inspect the PR's CI/check results and review comments from Greptile and CodeRabbit AI for the current PR head. Wait for those checks when practical, but do not wait indefinitely; if they remain pending or unavailable, leave the PR open and report that their results are not yet known.
2. Verify each reported finding against the current code and diff. Focus on actionable, unresolved findings; distinguish them from informational suggestions, stale comments, already-resolved threads, and false positives.
3. When either bot reports an actionable finding, pause implementation and load the `grilling` skill. Present the verified findings with enough context to make a decision, then ask the user how they want each addressed. Gather independent choices in the same round and follow the grilling skill's question-and-wait process. Do not silently choose a fix or dismiss a finding on the user's behalf.
4. After the user chooses a resolution, implement only the agreed changes, run the relevant checks, and update the same PR. Re-check the bots' feedback for the new head. If they report new actionable findings, return to the grilling step before making further changes. If the user chooses to defer or retain a finding, leave it visible for manual review and report it clearly.

## Finish

Stop when the PR is verified open for manual review and the available check/bot results and any unresolved findings have been reported. Leave the PR open. Do not merge it, close it, submit it to a merge queue, or approve it; the human reviewer decides the next action.
