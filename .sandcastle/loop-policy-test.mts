// Unit tests for loop-policy.mts. No network, no git. Run: npx tsx .sandcastle/loop-policy-test.mts
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  agentBeforePhase,
  effortFor,
  isFormatOnlyFailure,
  isTransientNetError,
  classifyCiFailure,
  isCapacityOnly,
  runIdOf,
  mergeAllowed,
  needsReReview,
  conflictAction,
  changesAction,
  fallbackChain,
  reviewerFallback,
  modelFamily,
  parseModelList,
  reviewFindings,
  isConflicting,
  reviewVerdict,
  limitWait,
  nextAgentAfterStall,
  parseResetAt,
  phaseOfName,
  sleepUntil,
  writeStatus,
} from "./loop-policy.mts";

let fails = 0;
const check = (name: string, ok: boolean, detail = "") => {
  if (ok) console.log(`ok   ${name}`);
  else {
    console.log(`FAIL ${name}${detail ? `: ${detail}` : ""}`);
    fails++;
  }
};
const iso = (ms: number | undefined) =>
  ms === undefined ? "undefined" : new Date(ms).toISOString();

// 2026-11-13 09:32 UTC (10:32 CET).
const now = Date.UTC(2026, 10, 13, 9, 32);
const msg = "You've hit your 5-hour limit · resets 1:30pm (UTC)";
check(
  "reset: 1:30pm (UTC) today",
  iso(parseResetAt(msg, now)) === "2026-11-13T13:30:00.000Z",
  iso(parseResetAt(msg, now)),
);
check(
  "reset: 3:30am (UTC) is tomorrow",
  iso(parseResetAt("resets 3:30am (UTC)", now)) === "2026-11-14T03:30:00.000Z",
  iso(parseResetAt("resets 3:30am (UTC)", now)),
);
check(
  "reset: 18:50 Europe/Warsaw (CET, UTC+1)",
  iso(parseResetAt("resets 18:50 (Europe/Warsaw)", now)) ===
    "2026-11-13T17:50:00.000Z",
  iso(parseResetAt("resets 18:50 (Europe/Warsaw)", now)),
);
check(
  "reset: 7pm without a zone is UTC",
  iso(parseResetAt("limit · resets 7pm", now)) === "2026-11-13T19:00:00.000Z",
);
check(
  "reset: 12am is midnight",
  iso(parseResetAt("resets 12am (UTC)", now)) === "2026-11-14T00:00:00.000Z",
);
check(
  "reset: relative 'resets in 2 hours'",
  parseResetAt("It resets in 2 hours.", now) === now + 7_200_000,
);
check(
  "reset: relative 'resets in 1 day'",
  parseResetAt("It resets in 1 day.", now) === now + 86_400_000,
);
check(
  "reset: no time -> undefined",
  parseResetAt("rate limit, try later", now) === undefined,
);
check(
  "reset: a bare number is not a time",
  parseResetAt("the counter resets 3 times", now) === undefined,
);
check(
  "reset: unknown zone -> undefined",
  parseResetAt("resets 6:30pm (Mars/Olympus)", now) === undefined,
);

const w = limitWait(msg, now, 30);
check(
  "wait: until reset + 2 min",
  iso(w.untilMs) === "2026-11-13T13:32:00.000Z",
  iso(w.untilMs),
);
check(
  "wait: no reset -> fixed pause",
  limitWait("overloaded", now, 30).untilMs === now + 30 * 60_000,
);
check(
  "wait: capped at 6 h",
  limitWait("It resets in 3 days.", now, 30).untilMs === now + 6 * 3_600_000,
);

const chain = [
  "Claude Code (claude-opus-5-5)",
  "Claude Code (claude-sonnet-5-5)",
  "Cursor CLI (composer-2.5)",
  "Cursor CLI (cursor-grok-4.5-high)",
];
check(
  "chain: Claude limit on Opus skips Sonnet",
  nextAgentAfterStall(chain, 0, msg) === 2,
);
check(
  "chain: other Opus error -> Sonnet",
  nextAgentAfterStall(chain, 0, "model not found") === 1,
);
check(
  "chain: Composer stall -> Grok",
  nextAgentAfterStall(chain, 2, "usage limit") === 3,
);
check("chain: last agent -> -1", nextAgentAfterStall(chain, 3, "x") === -1);
check(
  "chain: Claude-only chain + limit -> -1 (pause)",
  nextAgentAfterStall(["Claude Code (claude-fable-5-2)"], 0, msg) === -1,
);
check(
  "back to Claude after the reset",
  agentBeforePhase(chain, 2, now - 1, now) === 0,
);
check(
  "stay on Composer before the reset",
  agentBeforePhase(chain, 2, now + 60_000, now) === 2,
);
check(
  "stay on Claude when no limit is known",
  agentBeforePhase(chain, 1, undefined, now) === 1,
);

const fmtLog =
  "== fmt\nDiff in /home/agent/crates/ui/src/lib.rs at line 4:\n-fn a(){}\n+fn a() {}\n";
const clippyLog =
  "error: this `if` has identical blocks\n  = help: for further information visit https://rust-lang.github.io/rust-clippy/master/index.html#if_same_then_else\n  = note: `-D clippy::if-same-then-else` implied by `-D warnings`";
const testLog =
  "test widgets::clothes ... FAILED\ntest result: FAILED. 1 passed; 1 failed";
check("format-only: rustfmt diff", isFormatOnlyFailure(fmtLog));
check("format-only: clippy lint", isFormatOnlyFailure(clippyLog));
check(
  "format-only: failed test is not format-only",
  !isFormatOnlyFailure(`${fmtLog}${testLog}`),
);
check(
  "format-only: compile error is not format-only",
  !isFormatOnlyFailure(
    "error[E0004]: non-exhaustive patterns: `DrawPart::Chrome` not covered",
  ),
);
check("effort: implementer high", effortFor("implementer", {}) === "high");
check("effort: format fixer low", effortFor("fixer-format", {}) === "low");
check(
  "effort: env override",
  effortFor("reviewer", { EFFORT_REVIEWER: "xhigh" }) === "xhigh",
);
check(
  "effort: bad env value ignored",
  effortFor("fixer", { EFFORT_FIXER: "turbo" }) === "medium",
);
check(
  "phase: fixer with fmt log -> fixer-format",
  phaseOfName("fixer-1", fmtLog) === "fixer-format",
);
check(
  "phase: fixer with test log -> fixer",
  phaseOfName("fixer-2", testLog) === "fixer",
);

const dir = mkdtempSync(join(tmpdir(), "loop-policy-"));
const f = join(dir, "status.json");
writeStatus(f, {
  phase: "implementer",
  model: "claude-opus-5-5",
  agent: "Claude Code (claude-opus-5-5)",
  issue: 236,
  startedAt: "x",
  lastOutputAt: null,
  pid: 1,
});
const s = JSON.parse(readFileSync(f, "utf8"));
check(
  "status: JSON with phase, model, issue, startedAt, lastOutputAt",
  s.phase === "implementer" &&
    s.model === "claude-opus-5-5" &&
    s.issue === 236 &&
    "lastOutputAt" in s &&
    typeof s.updatedAt === "string",
);

const t0 = Date.now();
await sleepUntil(t0 + 120, 20);
check("sleepUntil: wall-clock deadline reached", Date.now() - t0 >= 120);
await sleepUntil(t0 - 1000);
check("sleepUntil: past deadline returns at once", Date.now() - t0 < 1000);

check("net: unexpected EOF is transient", isTransientNetError('Get "https://api.github.com/x": unexpected EOF'));
check("net: HTTP 504 is transient", isTransientNetError("gh: HTTP 504: Gateway Timeout"));
check("net: TLS handshake timeout is transient", isTransientNetError("net/http: TLS handshake timeout"));
check("net: HTTP 404 is not transient", !isTransientNetError("gh: Not Found (HTTP 404)"));
check("net: merge conflict is not transient", !isTransientNetError("Pull request is not mergeable"));

const CAP = "The job was not acquired by Runner of type hosted even after multiple attempts\nDue to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times.";
check("capacity: the runner-acquisition annotation is capacity-only", isCapacityOnly(CAP));
check("capacity: empty text is not capacity-only", !isCapacityOnly(""));
check("capacity: a test failure line makes it not capacity-only", !isCapacityOnly(`${CAP}\nassertion failed: left == right`));
check("classify: all failed checks capacity, no rerun yet -> infra", classifyCiFailure([{ name: "test", annotations: CAP }], 0) === "infra");
check("classify: two failed checks, both capacity -> infra", classifyCiFailure([{ name: "test", annotations: CAP }, { name: "fmt", annotations: CAP }], 2) === "infra");
check("classify: one real failure among capacity -> real", classifyCiFailure([{ name: "test", annotations: CAP }, { name: "fmt", annotations: "cargo fmt failed" }], 0) === "real");
check("classify: after 3 reruns -> real", classifyCiFailure([{ name: "test", annotations: CAP }], 3) === "real");
check("classify: no failed check -> real", classifyCiFailure([], 0) === "real");
check("runIdOf: reads the run id", runIdOf("https://github.com/tomiwu/mirage-lens/actions/runs/48588120277/job/149300176654") === "48588120277");
check("runIdOf: other URL is undefined", runIdOf("https://example.com/x") === undefined);

check("verdict: approved", reviewVerdict("done\nREVIEW: APPROVED\n<promise>COMPLETE</promise>") === "approved");
check("verdict: changes requested", reviewVerdict("REVIEW: CHANGES_REQUESTED") === "changes");
check("verdict: the last line wins", reviewVerdict("REVIEW: APPROVED\nREVIEW: CHANGES_REQUESTED") === "changes");
check("verdict: markdown bold and quote", reviewVerdict("**REVIEW: APPROVED**") === "approved");
check("verdict: missing is none", reviewVerdict("Agent stopped") === "none");
check("verdict: a mention inside a sentence is none", reviewVerdict("I would write REVIEW: APPROVED here") === "none");
check("merge: green and label", mergeAllowed(true, ["ready-for-merge"]));
check("merge: green without label is refused", !mergeAllowed(true, ["Sandcastle"]));
check("merge: label without green is refused", !mergeAllowed(false, ["ready-for-merge"]));

check("re-review: no stored verdict", needsReReview(undefined, "abc"));
check("re-review: verdict none for this head", needsReReview({ verdict: "none", sha: "abc" }, "abc"));
check("re-review: stale verdict for an older head", needsReReview({ verdict: "approved", sha: "old" }, "abc"));
check("re-review: approved for this head, no", !needsReReview({ verdict: "approved", sha: "abc" }, "abc"));
check("re-review: changes for this head, no", !needsReReview({ verdict: "changes", sha: "abc" }, "abc"));

check("re-review: only one re-review per head", !needsReReview({ verdict: "none", sha: "abc", rereviews: 1 }, "abc"));

check("conflict: mergeable CONFLICTING", isConflicting("CONFLICTING", "DIRTY"));
check("conflict: mergeStateStatus DIRTY", isConflicting("UNKNOWN", "DIRTY"));
check("conflict: UNKNOWN is not a conflict", !isConflicting("UNKNOWN", "UNKNOWN"));
check("conflict: MERGEABLE BLOCKED is not a conflict", !isConflicting("MERGEABLE", "BLOCKED"));
check("conflict action: first attempt fixes", conflictAction(true, 0) === "fix");
check("conflict action: second attempt fixes", conflictAction(true, 1) === "fix");
check("conflict action: after 2 attempts blocker", conflictAction(true, 2) === "blocker");
check("conflict action: no conflict", conflictAction(false, 0) === "none");

check("changes: stored changes for this head, no round yet -> address", changesAction({ verdict: "changes", sha: "abc" }, "abc", 0) === "address");
check("changes: one round done -> address", changesAction({ verdict: "changes", sha: "abc" }, "abc", 1) === "address");
check("changes: two rounds done -> exhausted", changesAction({ verdict: "changes", sha: "abc" }, "abc", 2) === "exhausted");
check("changes: approved -> none", changesAction({ verdict: "approved", sha: "abc" }, "abc", 0) === "none");
check("changes: stale verdict for an older head -> none", changesAction({ verdict: "changes", sha: "old" }, "abc", 0) === "none");
check("changes: no stored verdict -> none", changesAction(undefined, "abc", 0) === "none");
check("findings: keeps the tail", reviewFindings("a".repeat(50) + "END", 10).endsWith("END"));
check("findings: strips colour codes", reviewFindings("\u001b[31mred\u001b[0m") === "red");

const ALL = new Set(["gemini-4-hydrogen-high", "gpt-6-luna-high", "claude-haiku-5-5-high", "gemini-4-neon-high", "gpt-6.1-sol-high", "claude-sonnet-5-5-high", "claude-opus-5-5-high"]);
const fbChain = fallbackChain("high", false, ALL);
check("chain: order is Hydrogen, Luna, Haiku, Neon, Sol, Sonnet, Opus", fbChain.join(",") === "gemini-4-hydrogen-high,gpt-6-luna-high,claude-haiku-5-5-high,gemini-4-neon-high,gpt-6.1-sol-high,claude-sonnet-5-5-high,claude-opus-5-5-high");
check("chain: stronger reasoning starts at the strong set", fallbackChain("high", true, ALL).join(",") === "gemini-4-neon-high,gpt-6.1-sol-high,claude-sonnet-5-5-high,claude-opus-5-5-high");
check("chain: no composer, no grok, no -fast", !fbChain.some((id) => /composer|grok|-fast/.test(id)));
check("chain: effort is part of the id", fallbackChain("medium", false)[0] === "gemini-4-hydrogen-medium");
check("chain: a model missing from the list is skipped", fallbackChain("high", false, new Set(["gpt-6-luna-high"])).join(",") === "gpt-6-luna-high");
check("reviewer: differs from a Hydrogen author", reviewerFallback(fbChain, "gemini-4-hydrogen") === "gpt-6-luna-high");
check("reviewer: differs from a Luna author", reviewerFallback(fbChain, "gpt-6-luna") === "gemini-4-hydrogen-high");
check("reviewer: skips the author's family in the middle", reviewerFallback(["claude-haiku-5-5-high", "gemini-4-neon-high"], "claude-haiku-5-5") === "gemini-4-neon-high");
check("reviewer: none when every model is the author's family", reviewerFallback(["gpt-6-luna-high"], "gpt-6-luna") === undefined);
check("family: Claude Code opus alias", modelFamily("opus") === "claude-opus-5-5");
check("family: Claude Code sonnet id", modelFamily("claude-sonnet-5-5") === "claude-sonnet-5-5");
check("family: cursor id with effort", modelFamily("claude-haiku-5-5-high") === "claude-haiku-5-5");
check("family: dotted id", modelFamily("gpt-6.1-sol-high") === "gpt-6.1-sol");
const listed = parseModelList("Available models\n\nauto - Auto (default)\ngemini-4-hydrogen-high - Gemini 4 Hydrogen High\ngpt-6.1-sol-low - GPT-6.1 Sol Low\n");
check("list: parses ids", listed.has("gemini-4-hydrogen-high") && listed.has("gpt-6.1-sol-low") && listed.has("auto") && listed.size === 3);

if (fails) {
  console.log(`\n${fails} loop-policy test(s) failed.`);
  process.exit(1);
}
console.log("\nAll loop-policy tests passed.");
