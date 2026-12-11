# Task

You work on `{{PROJECT}}`, issue #{{ISSUE}}, branch `{{BRANCH}}`. The Opus reviewer requested changes. Address the findings of the reviewer.

## Reviewer findings

The findings are in the file `.sandcastle/context/review-findings.md`. Read it fully first.

# Steps

1. Read `.sandcastle/context/review-findings.md` and the issue. List each open finding.
2. Fix each finding that code can fix. Add or change tests where a finding asks for it.
3. If a finding needs a decision by a person (for example a conflict with the issue text or the PRD that code cannot solve), do not invent the decision. Write it in the commit message under `## Open decision`.
4. Run `scripts/precommit.sh`. Fix every failure.
5. Commit with a message that starts with `RALPH: #{{ISSUE}} address review` and has a `## Verification` section with the command and the tail of its real output.
6. If no change is possible, do not make an empty commit. Write the reason in your answer.

Do not push. Do not edit `docs/PRD.md`, `.sandcastle/` or `.github/`.

When you are done, output <promise>COMPLETE</promise>.
