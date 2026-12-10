# Task

You work on `{{PROJECT}}`, issue #{{ISSUE}}, branch `{{BRANCH}}`. The pull request has a merge conflict with `{{BASE}}`. GitHub starts no CI for a pull request with a conflict. Other pull requests changed the same files.

# Steps

1. Run `git fetch origin main`, then `git merge --no-edit {{BASE}}`. Do not rebase. Do not reset. Do not force-push.
2. Resolve each conflict. Keep the intent of BOTH sides: the work of this issue and the work that is already on `{{BASE}}`. Do not drop code or tests from either side. If both sides add code at the same place, keep both.
3. Run `scripts/precommit.sh`. Fix every failure that the merge caused.
4. Commit the merge with the message `RALPH: #{{ISSUE}} merge {{BASE}}` and a `## Verification` section with the command `scripts/precommit.sh` and the tail of its real output.

The host pushes the branch. Do not push. Do not edit `docs/PRD.md`, `.sandcastle/` or `.github/`.

When you are done, output <promise>COMPLETE</promise>.
