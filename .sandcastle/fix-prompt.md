# Task

You work on `{{PROJECT}}`, issue #{{ISSUE}}, branch `{{BRANCH}}`. A check failed. Fix the cause so that all checks pass.

## Check output

<!-- inline-start: the check output (run the check again for the full log) -->

```
{{CHECK_LOG}}
```

<!-- inline-end -->

# Rules

- Fix the cause. Do not remove or weaken a test. Do not add `#[allow(...)]` to hide a clippy finding, and do not lower a threshold (the CRAP threshold stays 5.99).
- Format failure: run `cargo fmt --all`. Do not format by hand.
- CRAP failure: lower the complexity of the named function (split it, use a table) and test every branch. Do not exclude a file.
- Clippy failure: fix the code.
- A CI failure on macOS that you cannot reproduce on Linux: read the log, find the platform difference, and fix the code. Keep platform code thin.
- Run `scripts/precommit.sh`. Make one commit that starts with `RALPH: #{{ISSUE}} fix`, in English (ASD-STE100). Add a `## Verification` section with the command and its real output when no commit has one yet.
- The host pushes. Do not edit `docs/PRD.md` or `.sandcastle/`. Edit `.github/` only when the issue tells you to.

When you are done, output:

<promise>COMPLETE</promise>
