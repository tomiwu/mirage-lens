# Context

You work on `{{PROJECT}}`, issue #{{ISSUE}}, branch `{{BRANCH}}`. Do only this issue.

The host writes the full issue (body and comments) to `.sandcastle/context/issue.json` (git-ignored). If the text below is cut, read that file.

<!-- inline-start: .sandcastle/context/issue.json -->

!`mkdir -p .sandcastle/context && printf '*\n' > .sandcastle/context/.gitignore && gh issue view {{ISSUE}} --json number,title,body,comments --jq '{number, title, body, comments: [.comments[].body]}' > .sandcastle/context/issue.json && head -c 15000 .sandcastle/context/issue.json && echo && echo "[Full issue: .sandcastle/context/issue.json ($(wc -c < .sandcastle/context/issue.json) bytes).]"`

<!-- inline-end -->

## Recent commits

!`git log --oneline -10`

# Task

1. Read the issue and its acceptance criteria. Read `CLAUDE.md`, `docs/CODING_STANDARDS.md` and the sections of `docs/PRD.md` that the issue names (always read "Test decisions").
2. Read the source files and the tests that the change touches.
3. Use Red-Green-Refactor: a failing test first, then the code.
4. Run `scripts/precommit.sh`. Fix all failures. Every function must have CRAP below 6 (CC 4 or less, every branch tested).
5. Make one commit. Start the message with `RALPH: #{{ISSUE}}`. Write the task, the key decisions and the files changed.
6. End the commit message with `## Verification`: the exact command, and a fenced block with the last lines of its real output (copy them, do not write them).

# Facts that the code does not show

- mirage-lens is a desktop viewer for the Mirage vision model. RTSP video comes in. An overlay of all model outputs goes on the video (see `docs/overview.md`).
- The loop runs on Linux in a container. The scope of `scripts/precommit.sh` there is every crate except `lens-viewer`. Put platform-specific code in `lens-viewer`, or behind a cargo feature that is off by default (`engine` in `lens-cactus`, `h264` is on in `lens-rtsp`).
- There is no web search. Read crate source in `~/.cargo/registry/src/*/<crate>-<version>/`. Use the exact versions in the issue text and in `CLAUDE.md`. Commit `Cargo.lock`.
- Code, comments, commits and docs are English (ASD-STE100).
- Tests use no network, no camera, no model weights, no engine and no real sleeps. Use the fakes, generated frames, injected clocks and invented data (`192.0.2.x` addresses). The real Mirage output fixture is `crates/lens-core/tests/data/mirage_raw_outputs.json`.
- No secret, real IP address, camera image or hotel data anywhere. Never print a secret.
- The host pushes and opens the PR. Do not edit `docs/PRD.md`, `.sandcastle/` or `.github/` unless the issue tells you to. If the PRD or the CI must change, describe the change with `gh issue comment {{ISSUE}}`.
- If you cannot continue, write the reason with `gh issue comment {{ISSUE}}`.

When you are done, output:

<promise>COMPLETE</promise>
