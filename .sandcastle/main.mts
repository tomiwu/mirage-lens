// mirage-lens Sandcastle loop (GATE=github): implement -> review -> local checks -> PR -> GitHub gate -> merge.
//
// Per iteration the host does these steps:
//   1. Pick the open issue with label "Sandcastle" that has no open "Blocked by #N" issue and no label
//      loop-failed, needs-validation, hardware. Highest priority first, then the lowest number.
//   2. Create a sandbox on the branch "sandcastle/issue-<N>-<time>". Run implementer, then reviewer.
//   3. Run the commands of .sandcastle/checks.json in the sandbox. A failure goes to the fixer (3 tries).
//   4. Push, open a PR, wait for the required GitHub checks on the exact head SHA.
//   5. Squash-merge with --match-head-commit. Never an admin override. Close the issue.
// One worker only (LOOP_WORKERS=1). Idle polls do not count toward MAX_ITERATIONS.
// Events go to LOOP_WEBHOOK_URL (host env, outside .sandcastle/.env). A failed POST never stops the loop.

import * as sandcastle from "@ai-hero/sandcastle";
import { podman } from "@ai-hero/sandcastle/sandboxes/podman";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { CLAUDE_LIMIT, READY_LABEL, fallbackChain, modelFamily, parseModelList, NET_BACKOFF_SECONDS, reviewVerdict, mergeAllowed, needsReReview, conflictAction, isConflicting, MAX_CONFLICT_FIXES, changesAction, reviewFindings, MAX_REVIEW_ROUNDS, MAX_INFRA_RERUNS, classifyCiFailure, effortFor, runIdOf, isTransientNetError, limitWait, phaseOfName, sleepUntil, writeStatus } from "./loop-policy.mts";
import { installRedactedConsole, redactLogDir } from "./redact.mts";

installRedactedConsole();

const PROJECT = process.env.PROJECT ?? "mirage-lens";
const REPO = process.env.GH_REPO ?? "tomiwu/mirage-lens";
process.env.GH_REPO = REPO;
const STATUS_FILE = process.env.STATUS_FILE ?? `/workspace/${PROJECT}-state/${PROJECT}-loop.status.json`;
const MAX_ITERATIONS = Number(process.env.MAX_ITERATIONS ?? "200");
const MAX_FIX_ATTEMPTS = Number(process.env.MAX_FIX_ATTEMPTS ?? "3");
const IDLE_POLL_MINUTES = Number(process.env.IDLE_POLL_MINUTES ?? "10");
const PHASE_IDLE_SECONDS = Number(process.env.PHASE_IDLE_SECONDS ?? "1200");
const CI_WAIT_MINUTES = Number(process.env.CI_WAIT_MINUTES ?? "30");
const CLAUDE_MODEL = process.env.CLAUDE_MODEL ?? "claude-sonnet-5-5";
const REVIEW_MODEL = process.env.REVIEW_MODEL ?? "opus";
const LIMIT_PAUSE_MINUTES = Number(process.env.LIMIT_PAUSE_MINUTES ?? "30");

// ---------- Cursor CLI fallback chain (blueprint v0.4) ----------
// Claude Code stays primary. On a Claude limit the loop uses the local Cursor CLI (`agent`, never cloud agents)
// in the order Hydrogen, Luna, Haiku 5.5, then the stronger set. It goes back to Claude when the reset time passes.
const AGENT_PRIMARY = process.env.AGENT_PRIMARY ?? "claude";
function cursorKeyReady(): boolean {
  if (process.env.CURSOR_FALLBACK === "0" || AGENT_PRIMARY !== "claude") return false;
  try {
    const line = readFileSync(".sandcastle/.env", "utf8").split("\n").find((l) => /^\s*CURSOR_API_KEY\s*=/.test(l)) ?? "";
    return line.replace(/^[^=]*=/, "").trim().length > 0;
  } catch {
    return false;
  }
}
const CURSOR_READY = cursorKeyReady();
function availableCursorModels(): Set<string> {
  // The list comes from the sandbox image. When it cannot be read, no filter is applied.
  const r = tryRun("podman", ["run", "--rm", "--env-file", ".sandcastle/.env", "--entrypoint", "agent", IMAGE, "--list-models"]);
  return r.ok ? parseModelList(r.out) : new Set();
}
const IMAGE = process.env.LOOP_IMAGE ?? "localhost/sandcastle:mirage-lens";
const cursorEffort = (e: string): "low" | "medium" | "high" | "xhigh" => (e === "max" ? "xhigh" : e === "low" || e === "medium" || e === "xhigh" ? e : "high");
const AVAILABLE_MODELS = CURSOR_READY ? availableCursorModels() : new Set<string>();
let agentIndex = 0; // 0 = Claude Code. 1.. = position in the fallback list of the current phase.
let claudeResetAtMs: number | undefined;
let lastAuthorFamily = modelFamily(CLAUDE_MODEL);
const REQUIRED_CHECKS = (process.env.REQUIRED_CHECKS ?? "fmt,clippy,test,crap,linux-core").split(",");
const LABEL = "Sandcastle";
const SKIP_LABELS = new Set(["loop-failed", "needs-validation", "hardware"]);
const WEBHOOK_URL = process.env.LOOP_WEBHOOK_URL ?? "";
const WEBHOOK_KEY = process.env.LOOP_WEBHOOK_KEY ?? "";
const BILLING = /billing|spending limit|payment|plan|quota|minutes/i;

// ---------- one worker only ----------
function assertOneWorker(): void {
  const workers = Number(process.env.LOOP_WORKERS ?? "1");
  if (workers === 1) return;
  const policy = existsSync(".sandcastle/loop-policy.json")
    ? JSON.parse(readFileSync(".sandcastle/loop-policy.json", "utf8"))
    : {};
  const rule = policy.ownerWorkersRule as { date?: string; workers?: number } | undefined;
  if (!rule?.date || rule.workers !== workers) {
    throw new Error(`LOOP_WORKERS=${workers} refused: no dated owner rule in .sandcastle/loop-policy.json`);
  }
}

// A gh call and a git network call retry on short network faults (EOF, 5xx, timeout, TLS).
// The wait blocks the host process on purpose: the loop has one worker and nothing else to do.
const NET_GIT = new Set(["push", "pull", "fetch", "clone", "ls-remote"]);
const isNetCall = (cmd: string, args: string[]): boolean =>
  cmd === "gh" || (cmd === "git" && NET_GIT.has(args[0] ?? ""));
function blockSeconds(n: number): void {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, n * 1000);
}
function withNetRetry<T>(cmd: string, args: string[], once: () => { value?: T; err?: unknown; text: string }): T {
  const label = `${cmd} ${args.slice(0, 2).join(" ")}`;
  for (let i = 0; ; i++) {
    const r = once();
    if (r.err === undefined) return r.value as T;
    if (!isNetCall(cmd, args) || !isTransientNetError(r.text) || i >= NET_BACKOFF_SECONDS.length) throw r.err;
    const wait = NET_BACKOFF_SECONDS[i];
    console.log(`${label} hit a network error (try ${i + 1}): ${r.text.slice(0, 160)}. Wait ${wait} s, then retry.`);
    blockSeconds(wait);
  }
}
function sh(cmd: string, args: string[], input?: string): string {
  return withNetRetry(cmd, args, () => {
    try {
      return { value: execFileSync(cmd, args, { encoding: "utf8", stdio: ["pipe", "pipe", "pipe"], input }).trim(), text: "" };
    } catch (e) {
      const text = `${(e as { stderr?: string }).stderr ?? ""}${(e as Error).message ?? ""}`;
      process.stderr.write(`${(e as { stderr?: string }).stderr ?? ""}`);
      return { err: e, text };
    }
  });
}
function tryRun(cmd: string, args: string[]): { ok: boolean; out: string } {
  try {
    return tryRunRetry(cmd, args);
  } catch (e) {
    return { ok: false, out: `${(e as Error).message}` };
  }
}
function tryRunRetry(cmd: string, args: string[]): { ok: boolean; out: string } {
  return withNetRetry(cmd, args, () => {
    const r = spawnSync(cmd, args, { encoding: "utf8" });
    const out = `${r.stdout ?? ""}${r.stderr ?? ""}`.trim();
    return r.status === 0 || !isTransientNetError(out) ? { value: { ok: r.status === 0, out }, text: out } : { err: new Error(out), text: out };
  });
}
async function retry<T>(what: string, fn: () => T, tries = 4): Promise<T> {
  for (let i = 1; ; i++) {
    try {
      return fn();
    } catch (e) {
      if (i >= tries) throw e;
      console.log(`${what} failed (try ${i}): ${`${e}`.slice(0, 160)}. Retry.`);
      await new Promise((r) => setTimeout(r, 2000 * 2 ** i));
    }
  }
}

// ---------- status, progress, events ----------
let currentIssue: number | null = null;
let lastProgressAt = new Date().toISOString();
function saveStatus(phase: string, note: string, startedAt = new Date().toISOString(), progress = false): void {
  if (progress) lastProgressAt = new Date().toISOString();
  writeStatus(STATUS_FILE, {
    phase,
    model: CLAUDE_MODEL,
    agent: "Claude Code",
    issue: currentIssue,
    startedAt,
    lastOutputAt: lastProgressAt,
    last_progress_at: lastProgressAt,
    pid: process.pid,
    note,
  });
}

type LoopEvent = "pr_opened" | "ci_failed" | "loop_idle" | "loop_crashed" | "done";
async function postEvent(event: LoopEvent, extra: { issue?: number; pr?: string } = {}): Promise<void> {
  if (!WEBHOOK_URL || !WEBHOOK_KEY) {
    console.log(`Webhook values are missing. Event ${event} is not sent.`);
    return;
  }
  try {
    const res = await fetch(WEBHOOK_URL, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${WEBHOOK_KEY}` },
      body: JSON.stringify({ source: "sandcastle-loop", project: PROJECT, event, ...extra, at: new Date().toISOString() }),
      signal: AbortSignal.timeout(20_000),
    });
    console.log(`Event ${event} sent: HTTP ${res.status}.`);
  } catch (e) {
    console.log(`Event ${event} not sent: ${`${e}`.slice(0, 200)}`);
  }
}

// ---------- logs ----------
function newestLog(name?: string): string | undefined {
  try {
    const dir = ".sandcastle/logs";
    return readdirSync(dir)
      .filter((f) => name && f.endsWith(`-${name}.log`))
      .map((f) => join(dir, f))
      .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
  } catch {
    return undefined;
  }
}
const logTail = (name?: string): string => {
  const f = newestLog(name);
  try {
    return f ? readFileSync(f, "utf8").slice(-4000) : "";
  } catch {
    return "";
  }
};

// ---------- issues ----------
interface Issue { number: number; title: string; body: string; labels: { name: string }[] }
const PRIORITY: Record<string, number> = { "priority: critical": 0, "priority: high": 1, "priority: medium": 2, "priority: low": 3 };
const priority = (i: Issue): number => {
  const v = i.labels.map((l) => PRIORITY[l.name]).filter((p) => p !== undefined);
  return v.length ? Math.min(...v) : PRIORITY["priority: medium"];
};
const blockersOf = (body: string): number[] =>
  [...body.matchAll(/Blocked by\s+((?:#\d+[\s,and]*)+)/gi)].flatMap((m) => [...m[1].matchAll(/#(\d+)/g)].map((n) => Number(n[1])));

function listOpen(): Issue[] {
  return JSON.parse(sh("gh", ["issue", "list", "--state", "open", "--limit", "200", "--json", "number,title,body,labels"]));
}

// Remove a stale `blocked` label when every blocker is closed.
function refreshBlockedLabels(open: Issue[]): void {
  const openNumbers = new Set(open.map((i) => i.number));
  for (const issue of open.filter((i) => i.labels.some((l) => l.name === "blocked"))) {
    if (blockersOf(issue.body).every((b) => !openNumbers.has(b))) {
      tryRun("gh", ["issue", "edit", String(issue.number), "--remove-label", "blocked"]);
    }
  }
}

function openSandcastleCount(open: Issue[]): number {
  return open.filter((i) => i.labels.some((l) => l.name === LABEL) && !i.labels.some((l) => SKIP_LABELS.has(l.name))).length;
}

function nextIssue(open: Issue[], merged: Set<number>): Issue | undefined {
  const openNumbers = new Set(open.map((i) => i.number).filter((n) => !merged.has(n)));
  const ready = open.filter(
    (i) =>
      !merged.has(i.number) &&
      i.labels.some((l) => l.name === LABEL) &&
      !i.labels.some((l) => SKIP_LABELS.has(l.name)) &&
      blockersOf(i.body).every((b) => !openNumbers.has(b)),
  );
  ready.sort((a, b) => priority(a) - priority(b) || a.number - b.number);
  return ready.find((i) => sh("gh", ["issue", "view", String(i.number), "--json", "state", "--jq", ".state"]) === "OPEN");
}

type Outcome = boolean | "waiting" | "blocked";

// ---------- agent phases ----------
type RunOptions = Omit<Parameters<sandcastle.Sandbox["run"]>[0], "agent">;

// Run one agent phase. Claude Code is primary. A Claude limit changes to the Cursor CLI fallback chain
// (blueprint v0.4). When every fallback model fails, the loop pauses until the Claude reset, as before.
async function runPhase(sandbox: sandcastle.Sandbox, options: RunOptions, checkLog = ""): Promise<Awaited<ReturnType<sandcastle.Sandbox["run"]>>> {
  const name = options.name ?? "phase";
  const phase = phaseOfName(name, checkLog);
  const isReviewer = name === "reviewer";
  const effort = effortFor(phase);
  const claudeModel = isReviewer ? REVIEW_MODEL : CLAUDE_MODEL;
  // The reviewer is a different model than the author during the fallback.
  const chain = CURSOR_READY ? fallbackChain(cursorEffort(effort), false, AVAILABLE_MODELS) : [];
  const fallbacks = isReviewer ? chain.filter((id) => modelFamily(id) !== lastAuthorFamily) : chain;
  let pauses = 0;
  for (let attempt = 1; ; attempt++) {
    // Go back to Claude when the reset time has passed.
    if (agentIndex > 0 && claudeResetAtMs !== undefined && Date.now() >= claudeResetAtMs) {
      console.log("The Claude limit reset time has passed. Go back to Claude Code.");
      agentIndex = 0;
      claudeResetAtMs = undefined;
    }
    if (agentIndex > fallbacks.length) agentIndex = 0;
    const onCursor = agentIndex > 0;
    const model = onCursor ? fallbacks[agentIndex - 1] : claudeModel;
    const agentName = onCursor ? `Cursor CLI (${model})` : `Claude Code (${model})`;
    const startedAt = new Date().toISOString();
    console.log(`Phase ${name}: ${agentName}${onCursor ? "" : `, effort ${effort}`}, attempt ${attempt}.`);
    saveStatus(name, agentName, startedAt, true);
    let seenSize = -1;
    const beat = setInterval(() => {
      const f = newestLog(name);
      try {
        const size = f ? statSync(f).size : 0;
        if (size !== seenSize) { seenSize = size; saveStatus(name, agentName, startedAt, true); }
        else saveStatus(name, agentName, startedAt, false);
      } catch { /* next beat */ }
    }, 30_000);
    let failure = "";
    let stalled = false;
    try {
      const result = await sandbox.run({
        idleTimeoutSeconds: PHASE_IDLE_SECONDS,
        ...options,
        agent: onCursor ? sandcastle.cursor(model) : sandcastle.claudeCode(model, { effort }),
      });
      if (onCursor || result.commits.length || !CLAUDE_LIMIT.test(logTail(name))) {
        if (!isReviewer) lastAuthorFamily = modelFamily(model);
        return result;
      }
      failure = logTail(name);
      stalled = true;
    } catch (error) {
      failure = `${error} ${logTail(name).slice(-600)}`;
      // A Cursor CLI error (limit, login, model not available) moves to the next fallback model.
      if (!onCursor && !CLAUDE_LIMIT.test(failure)) throw error;
      stalled = true;
    } finally {
      clearInterval(beat);
      redactLogDir(".sandcastle/logs");
    }
    if (!stalled) continue;
    if (!onCursor) {
      const wait = limitWait(failure, Date.now(), LIMIT_PAUSE_MINUTES);
      claudeResetAtMs = wait.untilMs;
      if (fallbacks.length > 0) {
        agentIndex = 1;
        console.log(`Claude limit until ${new Date(wait.untilMs).toISOString()} (${wait.reason}). Change to ${`Cursor CLI (${fallbacks[0]})`}.`);
        continue;
      }
    } else if (agentIndex < fallbacks.length) {
      agentIndex++;
      console.log(`${agentName} failed in ${name}: ${failure.slice(0, 200)}. Change to Cursor CLI (${fallbacks[agentIndex - 1]}).`);
      continue;
    }
    // No fallback model is left. Pause until the Claude reset (or a fixed pause), then start again with Claude.
    pauses++;
    const until = claudeResetAtMs ?? Date.now() + LIMIT_PAUSE_MINUTES * 60_000;
    console.log(`${onCursor ? "Every fallback model failed. " : ""}Claude limit. Pause until ${new Date(until).toISOString()} (pause ${pauses}).`);
    saveStatus("limit-pause", `until ${new Date(until).toISOString()}`, new Date().toISOString(), true);
    const keepAlive = setInterval(() => saveStatus("limit-pause", `until ${new Date(until).toISOString()}`, startedAt, true), 60_000);
    try { await sleepUntil(until); } finally { clearInterval(keepAlive); }
    agentIndex = 0;
    claudeResetAtMs = undefined;
  }
}

// ---------- checks ----------
interface ChecksFile { setup?: string; checks: [string, string][] }
const checksFile = (): ChecksFile => JSON.parse(readFileSync(".sandcastle/checks.json", "utf8"));

async function runChecks(sandbox: sandcastle.Sandbox): Promise<{ ok: boolean; log: string }> {
  const cfg = checksFile();
  let log = "";
  let ok = true;
  if (cfg.setup) {
    const setup = await sandbox.exec(`${cfg.setup} > /tmp/setup.log 2>&1; rc=$?; tail -n 60 /tmp/setup.log; exit $rc`);
    log += `## setup: ${cfg.setup}\n${setup.stdout}\n`;
    ok = setup.exitCode === 0;
  }
  for (const [name, cmd] of cfg.checks) {
    if (!ok) break;
    const r = await sandbox.exec(`${cmd} > /tmp/check.log 2>&1; rc=$?; tail -n 200 /tmp/check.log; exit $rc`);
    log += `## ${name}: ${cmd}\n${r.stdout}\n`;
    ok = r.exitCode === 0;
  }
  return { ok, log };
}

// ---------- reviewer approval and the ready-for-merge label ----------
// Merge rule (blueprint v0.3): squash-merge only when all required checks are green AND the PR has the
// label ready-for-merge. The loop adds the label only after the Opus reviewer writes "REVIEW: APPROVED".
// The approval is stored with the branch head SHA. A later commit on the branch makes it stale.
const APPROVALS_FILE = join(dirname(STATUS_FILE), `${PROJECT}-review-approvals.json`);
interface Approval { verdict: "approved" | "changes" | "none"; sha: string; rereviews?: number }
function readApprovals(): Record<string, Approval> {
  try {
    return JSON.parse(readFileSync(APPROVALS_FILE, "utf8")) as Record<string, Approval>;
  } catch {
    return {};
  }
}
function saveApproval(branch: string, a: Approval): void {
  const all = readApprovals();
  all[branch] = a;
  writeFileSync(`${APPROVALS_FILE}.new`, JSON.stringify(all, null, 1));
  renameSync(`${APPROVALS_FILE}.new`, APPROVALS_FILE);
}
function branchHead(branch: string): string {
  return tryRun("git", ["rev-parse", branch]).out;
}
function reviewerLog(branch: string): string {
  try {
    const dir = ".sandcastle/logs";
    const f = readdirSync(dir).filter((n) => n.startsWith(`${branch.replace(/\//g, "-")}-`) && n.endsWith("-reviewer.log"))
      .map((n) => join(dir, n)).sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
    return f ? readFileSync(f, "utf8") : "";
  } catch {
    return "";
  }
}
function recordReview(branch: string, rereview = false): void {
  const sha = branchHead(branch);
  const prev = readApprovals()[branch];
  const before = prev && prev.sha === sha ? (prev.rereviews ?? 0) : 0;
  const verdict = reviewVerdict(reviewerLog(branch));
  saveApproval(branch, { verdict, sha, rereviews: before + (rereview ? 1 : 0) });
  console.log(`Reviewer verdict for ${branch}: ${verdict}.`);
}
function reviewApproved(branch: string, headSha: string): boolean {
  const a = readApprovals()[branch];
  return !!a && a.verdict === "approved" && a.sha === headSha;
}
const prLabels = (url: string): string[] =>
  (JSON.parse(sh("gh", ["pr", "view", url, "--json", "labels", "--jq", "[.labels[].name]"])) as string[]);
function ensureReadyLabel(branch: string, url: string, headSha: string): void {
  if (prLabels(url).includes(READY_LABEL)) return;
  if (!reviewApproved(branch, headSha)) {
    console.log(`No approval of the Opus reviewer for ${headSha.slice(0, 8)} on ${branch}. Do not add ${READY_LABEL}.`);
    return;
  }
  const r = tryRun("gh", ["pr", "edit", url, "--add-label", READY_LABEL]);
  console.log(r.ok ? `Added the label ${READY_LABEL} to ${url}: the Opus reviewer approved.` : `Cannot add ${READY_LABEL}: ${r.out.slice(0, 160)}`);
}

// ---------- merge conflicts ----------
// A PR with a conflict gets no pull_request CI at all. Before the CI wait, and when no required job
// started, check the mergeable state. A conflict goes to the conflict-fixer (Claude Code Sonnet).
const CONFLICTS_FILE = join(dirname(STATUS_FILE), `${PROJECT}-conflict-fixes.json`);
function conflictAttempts(branch: string): number {
  try {
    return (JSON.parse(readFileSync(CONFLICTS_FILE, "utf8")) as Record<string, number>)[branch] ?? 0;
  } catch {
    return 0;
  }
}
function countConflictAttempt(branch: string): number {
  let all: Record<string, number> = {};
  try {
    all = JSON.parse(readFileSync(CONFLICTS_FILE, "utf8")) as Record<string, number>;
  } catch {
    all = {};
  }
  all[branch] = (all[branch] ?? 0) + 1;
  writeFileSync(`${CONFLICTS_FILE}.new`, JSON.stringify(all));
  renameSync(`${CONFLICTS_FILE}.new`, CONFLICTS_FILE);
  return all[branch];
}
/** GitHub computes mergeable lazily. Poll until it is not UNKNOWN (about 30 s). */
async function prConflict(url: string): Promise<boolean> {
  for (let i = 0; i < 6; i++) {
    const r = tryRun("gh", ["pr", "view", url, "--json", "mergeable,mergeStateStatus", "--jq", "[.mergeable, .mergeStateStatus] | @tsv"]);
    const [mergeable = "", state = ""] = r.out.split("\t");
    if (r.ok && mergeable && mergeable !== "UNKNOWN") return isConflicting(mergeable, state);
    await new Promise((res) => setTimeout(res, 5_000));
  }
  return false;
}
const branchContainsMain = (branch: string): boolean =>
  tryRun("git", ["merge-base", "--is-ancestor", "origin/main", branch]).ok;

/** Run the conflict-fixer in a sandbox and push. True when the branch then contains origin/main. */
async function fixConflict(branch: string, args: Record<string, string>): Promise<boolean> {
  tryRun("git", ["fetch", "origin", branch]);
  tryRun("git", ["fetch", "origin", "main"]);
  tryRun("git", ["branch", "-f", branch, `origin/${branch}`]);
  const box = await sandcastle.createSandbox({ branch, sandbox: podman(), hooks });
  try {
    await runPhase(box, { name: "conflict-fixer", maxIterations: 1, promptFile: "./.sandcastle/conflict-fix-prompt.md",
      promptArgs: { ...args, BASE: "origin/main" } });
  } finally {
    await box.close();
    redactLogDir(".sandcastle/logs");
  }
  const push = tryRun("git", ["push", "origin", branch]);
  if (!push.ok) {
    console.log(`Push of ${branch} failed: ${push.out.slice(0, 160)}`);
    return false;
  }
  tryRun("git", ["fetch", "origin", branch]);
  return branchContainsMain(`origin/${branch}`);
}

// ---------- changes requested by the reviewer ----------
// On verdict CHANGES_REQUESTED the loop saves the reviewer findings, runs an implementer "address-review"
// phase on the same branch, pushes, and runs the reviewer again on the new head. At most 2 rounds per issue.
const ROUNDS_FILE = join(dirname(STATUS_FILE), `${PROJECT}-review-rounds.json`);
function reviewRounds(branch: string): number {
  try {
    return (JSON.parse(readFileSync(ROUNDS_FILE, "utf8")) as Record<string, number>)[branch] ?? 0;
  } catch {
    return 0;
  }
}
function countReviewRound(branch: string): number {
  let all: Record<string, number> = {};
  try {
    all = JSON.parse(readFileSync(ROUNDS_FILE, "utf8")) as Record<string, number>;
  } catch {
    all = {};
  }
  all[branch] = (all[branch] ?? 0) + 1;
  writeFileSync(`${ROUNDS_FILE}.new`, JSON.stringify(all));
  renameSync(`${ROUNDS_FILE}.new`, ROUNDS_FILE);
  return all[branch];
}
const findingsFile = (branch: string): string =>
  join(dirname(STATUS_FILE), `${PROJECT}-review-findings-${branch.replace(/\//g, "-")}.md`);
function saveFindings(branch: string): void {
  writeFileSync(findingsFile(branch), reviewFindings(reviewerLog(branch)) || "The reviewer log is empty.");
}

/** One address-review round: address the findings, push, then review the new head again. */
async function addressReview(branch: string, args: Record<string, string>): Promise<void> {
  const n = countReviewRound(branch);
  console.log(`Address review round ${n} of ${MAX_REVIEW_ROUNDS} on ${branch}.`);
  saveFindings(branch);
  tryRun("git", ["fetch", "origin", branch]);
  tryRun("git", ["branch", "-f", branch, `origin/${branch}`]);
  const box = await sandcastle.createSandbox({ branch, sandbox: podman(), hooks });
  try {
    const dir = join(box.worktreePath, ".sandcastle", "context");
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "review-findings.md"), readFileSync(findingsFile(branch), "utf8"));
    await runPhase(box, { name: `address-review-${n}`, maxIterations: 1, promptFile: "./.sandcastle/address-review-prompt.md", promptArgs: args });
  } finally {
    await box.close();
    redactLogDir(".sandcastle/logs");
  }
  sh("git", ["push", "origin", branch]);
  // Review the new head again. The verdict is stored for the new head SHA.
  const box2 = await sandcastle.createSandbox({ branch, sandbox: podman(), hooks });
  try {
    await runPhase(box2, { name: "reviewer", maxIterations: 1, promptFile: "./.sandcastle/review-prompt.md", promptArgs: args });
  } finally {
    await box2.close();
    redactLogDir(".sandcastle/logs");
  }
  recordReview(branch, true);
  sh("git", ["push", "origin", branch]);
}

// ---------- GitHub gate on the exact head SHA ----------
interface CheckRun { name: string; status: string; conclusion: string | null; id: number; details_url: string }
function checkRuns(sha: string): CheckRun[] {
  const raw = sh("gh", ["api", `repos/${REPO}/commits/${sha}/check-runs?per_page=100`, "--jq",
    "[.check_runs[] | {name, status, conclusion, id, details_url}]"]);
  return JSON.parse(raw) as CheckRun[];
}
function annotationsText(sha: string): string {
  let runs: CheckRun[];
  try {
    runs = checkRuns(sha);
  } catch {
    return "";
  }
  return runs.map((r) => tryRun("gh", ["api", `repos/${REPO}/check-runs/${r.id}/annotations`, "--jq", ".[].message"]).out).join("\n").slice(0, 2000);
}

// ---------- runner-capacity failures ----------
// GitHub sometimes cancels a queued macOS job: "not acquired by Runner ... capacity constraints".
// That is not a code failure. Rerun the failed jobs (at most MAX_INFRA_RERUNS per head SHA) instead of a CI fixer.
const RERUNS_FILE = join(dirname(STATUS_FILE), `${PROJECT}-ci-reruns.json`);
// Per head SHA: how many reruns were requested, and the failed check-run ids that a rerun already covered.
// The old cancelled check runs stay "latest" until the rerun creates new ones, so they must not trigger a second rerun.
interface RerunRecord { count: number; ids: number[] }
function rerunRecord(sha: string): RerunRecord {
  try {
    return (JSON.parse(readFileSync(RERUNS_FILE, "utf8")) as Record<string, RerunRecord>)[sha] ?? { count: 0, ids: [] };
  } catch {
    return { count: 0, ids: [] };
  }
}
function saveRerunRecord(sha: string, rec: RerunRecord): void {
  let all: Record<string, RerunRecord> = {};
  try {
    all = JSON.parse(readFileSync(RERUNS_FILE, "utf8")) as Record<string, RerunRecord>;
  } catch {
    all = {};
  }
  all[sha] = rec;
  writeFileSync(`${RERUNS_FILE}.new`, JSON.stringify(all));
  renameSync(`${RERUNS_FILE}.new`, RERUNS_FILE);
}
const annotationsOf = (r: CheckRun): string =>
  tryRun("gh", ["api", `repos/${REPO}/check-runs/${r.id}/annotations`, "--jq", ".[].message"]).out;

type Gate = { state: "success" } | { state: "failed"; names: string[]; log: string } | { state: "blocker"; why: string } | { state: "timeout" };
async function waitForGate(sha: string): Promise<Gate> {
  const deadline = Date.now() + CI_WAIT_MINUTES * 60_000;
  const startedAt = Date.now();
  while (Date.now() < deadline) {
    await new Promise((r) => setTimeout(r, 20_000));
    saveStatus("ci-wait", `waiting for ${REQUIRED_CHECKS.join(",")} on ${sha.slice(0, 8)}`, new Date(startedAt).toISOString(), true);
    let runs: CheckRun[];
    try {
      runs = await retry("check-runs", () => checkRuns(sha));
    } catch (e) {
      // GitHub is down for longer than one retry round. Keep polling until the CI deadline.
      console.log(`check-runs still fails: ${`${e}`.slice(0, 160)}. Poll again.`);
      continue;
    }
    const latest = REQUIRED_CHECKS.map((n) => runs.filter((r) => r.name === n).sort((a, b) => b.id - a.id)[0]);
    const failed = latest.filter((r) => r && r.status === "completed" && !["success", "skipped"].includes(`${r.conclusion}`));
    if (failed.length) {
      const rec = rerunRecord(sha);
      const kind = classifyCiFailure(failed.map((r) => ({ name: r.name, annotations: annotationsOf(r) })), rec.count);
      if (kind === "infra") {
        if (failed.every((r) => rec.ids.includes(r.id))) continue; // A rerun already covers these check runs. Wait for the new ones.
        const runId = runIdOf(failed[0].details_url);
        const runStatus = runId ? tryRun("gh", ["api", `repos/${REPO}/actions/runs/${runId}`, "--jq", ".status"]).out : "";
        if (!runId || runStatus !== "completed") {
          // Another job of the same run is still queued. Rerun only after the run completes.
          continue;
        }
        const rr = tryRun("gh", ["run", "rerun", runId, "--failed"]);
        if (rr.ok) saveRerunRecord(sha, { count: rec.count + 1, ids: failed.map((r) => r.id) });
        console.log(`CI infrastructure failure (${failed.map((r) => r.name).join(", ")}): runner capacity. Rerun ${rec.count + (rr.ok ? 1 : 0)} of ${MAX_INFRA_RERUNS} for run ${runId}: ${rr.ok ? "requested" : rr.out.slice(0, 160)}. No CI fixer, no ci_failed event.`);
        continue;
      }
      return { state: "failed", names: failed.map((r) => r.name), log: failedLog(failed, sha) };
    }
    if (latest.every((r) => r && r.status === "completed")) return { state: "success" };
    // No job started after 5 minutes, or a billing/plan annotation: this is a blocker, not a code failure.
    if (Date.now() - startedAt > 5 * 60_000 && latest.every((r) => !r)) return { state: "blocker", why: "no required job started" };
    if (BILLING.test(annotationsText(sha)) && latest.some((r) => !r || r.status !== "completed")) {
      if (Date.now() - startedAt > 2 * 60_000) return { state: "blocker", why: "billing or plan annotation" };
    }
  }
  return { state: "timeout" };
}
function failedLog(runs: CheckRun[], sha: string): string {
  return runs.map((r) => {
    const raw = tryRun("gh", ["api", "--allow-escape-sequences", `repos/${REPO}/actions/jobs/${r.id}/logs`]).out;
    const clean = raw.replace(/\x1b\[[0-9;]*m/g, "").split("\n");
    return `## CI job ${r.name} (${sha.slice(0, 8)})\n${clean.slice(-150).join("\n")}`;
  }).join("\n").slice(-12000);
}

const prHead = (url: string): string => sh("gh", ["pr", "view", url, "--json", "headRefOid", "--jq", ".headRefOid"]);

const hooks = { sandbox: { onSandboxReady: [{ command: "cargo fetch --locked || true" }] } };

// ---------- main loop ----------
async function main(): Promise<void> {
  assertOneWorker();
  const merged = new Set<number>();
  // PRs with green CI but no ready-for-merge label. Skipped until the label appears (checked again after each idle poll).
  const waiting = new Set<number>();
  let idlePosted = false;
  let done = 0;
  console.log(`Loop ${PROJECT} starts. Repo ${REPO}. Max iterations ${MAX_ITERATIONS}. Workers 1.`);
  const chainText = CURSOR_READY ? fallbackChain("high", false, AVAILABLE_MODELS).map((m) => `Cursor CLI (${m})`).join(" -> ") : "";
  console.log(CURSOR_READY
    ? `Agent chain: Claude Code (${CLAUDE_MODEL}) -> ${chainText}. A Claude limit changes to the Cursor CLI until the reset. Reviewer on Claude Code: ${REVIEW_MODEL}; during the fallback the reviewer is a different model than the author.`
    : `Agent chain: Claude Code (${CLAUDE_MODEL}). Cursor CLI fallback is off (no CURSOR_API_KEY in .sandcastle/.env, or CURSOR_FALLBACK=0).`);
  while (done < MAX_ITERATIONS) {
    sh("git", ["checkout", "main"]);
    await retry("git pull", () => sh("git", ["pull", "--rebase", "origin", "main"]));
    const open = await retry("issue list", listOpen);
    refreshBlockedLabels(open);
    const issue = nextIssue(open, new Set([...merged, ...waiting]));
    if (!issue) {
      currentIssue = null;
      if (openSandcastleCount(open) === 0) { saveStatus("done", "no open Sandcastle issue", undefined, true); await postEvent("done"); return; }
      if (!idlePosted) { idlePosted = true; await postEvent("loop_idle"); }
      saveStatus("idle", waiting.size ? `waiting for the ${READY_LABEL} label on ${waiting.size} PR(s)` : "all open issues are blocked or failed", undefined, true);
      waiting.clear(); // Look again after the poll: a person can add the label.
      await sleepUntil(Date.now() + IDLE_POLL_MINUTES * 60_000, 15_000);
      continue;
    }
    idlePosted = false;
    done++;
    currentIssue = issue.number;
    console.log(`\n=== Iteration ${done}/${MAX_ITERATIONS}: issue #${issue.number} ${issue.title} ===\n`);
    saveStatus("pick", `issue #${issue.number}`, undefined, true);
    const ok = await handleIssue(issue);
    if (ok === "waiting" || ok === "blocked") waiting.add(issue.number);
    else if (ok) merged.add(issue.number);
  }
  await postEvent("done");
}

async function handleIssue(issue: Issue): Promise<Outcome> {
  const existing = JSON.parse(sh("gh", ["pr", "list", "--state", "open", "--json", "url,headRefName"]))
    .find((p: { headRefName: string }) => p.headRefName.startsWith(`sandcastle/issue-${issue.number}-`)) as { url: string; headRefName: string } | undefined;
  const branch = existing?.headRefName ?? `sandcastle/issue-${issue.number}-${Date.now()}`;
  const args = { PROJECT, ISSUE: String(issue.number), BRANCH: branch };
  let url = existing?.url ?? "";
  if (existing) {
    console.log(`Resume the open PR ${url}.`);
    tryRun("git", ["fetch", "origin", branch]);
    tryRun("git", ["branch", "-f", branch, `origin/${branch}`]);
  } else {
    const passed = await implement(issue, branch, args);
    if (!passed) return failIssue(issue, branch, "local checks failed");
    sh("git", ["push", "-u", "origin", branch]);
    url = sh("gh", ["pr", "create", "--base", "main", "--head", branch, "--title", issue.title,
      "--body", `This PR implements #${issue.number}.\n\n${sh("git", ["log", "--reverse", "--format=%B", `main..${branch}`]).slice(0, 6000)}\n\nCloses #${issue.number}`]);
    console.log(`PR: ${url}`);
    await postEvent("pr_opened", { issue: issue.number, pr: url });
  }
  return gateAndMerge(issue, branch, url, args);
}

async function implement(issue: Issue, branch: string, args: Record<string, string>): Promise<boolean> {
  const sandbox = await sandcastle.createSandbox({ branch, sandbox: podman(), hooks });
  try {
    const impl = await runPhase(sandbox, { name: "implementer", maxIterations: 1, promptFile: "./.sandcastle/implement-prompt.md", promptArgs: args });
    if (!impl.commits.length) { console.log(`No commits for #${issue.number}.`); return false; }
    await runPhase(sandbox, { name: "reviewer", maxIterations: 1, promptFile: "./.sandcastle/review-prompt.md", promptArgs: args });
    recordReview(branch);
    for (let attempt = 0; attempt <= MAX_FIX_ATTEMPTS; attempt++) {
      saveStatus("checks", `issue #${issue.number}, attempt ${attempt}`, undefined, true);
      const result = await runChecks(sandbox);
      if (result.ok) return true;
      console.log(`Checks failed for #${issue.number} (attempt ${attempt}).`);
      if (attempt === MAX_FIX_ATTEMPTS) return false;
      await runPhase(sandbox, { name: `fixer-${attempt + 1}`, maxIterations: 1, promptFile: "./.sandcastle/fix-prompt.md",
        promptArgs: { ...args, CHECK_LOG: result.log.slice(-12000) } }, result.log);
    }
    return false;
  } finally {
    await sandbox.close();
    redactLogDir(".sandcastle/logs");
  }
}

async function reReview(branch: string, args: Record<string, string>): Promise<void> {
  tryRun("git", ["fetch", "origin", branch]);
  tryRun("git", ["branch", "-f", branch, `origin/${branch}`]);
  const box = await sandcastle.createSandbox({ branch, sandbox: podman(), hooks });
  try {
    await runPhase(box, { name: "reviewer", maxIterations: 1, promptFile: "./.sandcastle/review-prompt.md", promptArgs: args });
  } finally {
    await box.close();
    redactLogDir(".sandcastle/logs");
  }
  recordReview(branch, true);
  sh("git", ["push", "origin", branch]);
}

/**
 * Check the PR for a merge conflict and fix it. Returns:
 * undefined: no conflict. "fixed": the conflict-fixer made the branch contain origin/main.
 * "blocked": the conflict stays after MAX_CONFLICT_FIXES attempts. The issue is skipped, the loop continues.
 */
async function handleConflict(issue: Issue, branch: string, url: string, args: Record<string, string>): Promise<undefined | "fixed" | "blocked"> {
  const action = conflictAction(await prConflict(url), conflictAttempts(branch));
  if (action === "none") return undefined;
  if (action === "blocker") {
    console.log(`BLOCKER for ${url}: merge conflict with main after ${MAX_CONFLICT_FIXES} conflict-fix attempts. Skip issue #${issue.number}.`);
    await postEvent("ci_failed", { issue: issue.number, pr: url });
    saveStatus("blocked", `merge conflict on ${url}`, undefined, true);
    return "blocked";
  }
  const n = countConflictAttempt(branch);
  console.log(`Merge conflict on ${url}. Run the conflict-fixer (attempt ${n} of ${MAX_CONFLICT_FIXES}).`);
  const ok = await fixConflict(branch, args);
  if (ok) {
    console.log(`The conflict on ${url} is resolved. The new head needs CI and a new review.`);
    return "fixed";
  }
  console.log(`The conflict-fixer did not resolve the conflict on ${url}.`);
  return undefined; // The next loop turn checks again, until the attempts are used up.
}

async function gateAndMerge(issue: Issue, branch: string, url: string, args: Record<string, string>): Promise<Outcome> {
  let attempt = 0;
  // Address-review rounds and conflict fixes do not use up the CI-fixer attempts.
  for (let step = 0; step < 12 && attempt <= MAX_FIX_ATTEMPTS; step++) {
    // A PR with a conflict gets no CI. Fix the conflict before the CI wait.
    const before = await handleConflict(issue, branch, url, args);
    if (before === "blocked") return "blocked";
    if (before === "fixed") continue; // New head SHA: check the conflict state and CI again.
    const sha = prHead(url);
    const gate = await waitForGate(sha);
    if (gate.state === "success") {
      // The label is added only after the Opus reviewer approved this exact head. Then the label is read again right before the merge.
      ensureReadyLabel(branch, url, sha);
      if (!mergeAllowed(true, prLabels(url))) {
        if (needsReReview(readApprovals()[branch], sha) && attempt < MAX_FIX_ATTEMPTS) {
          console.log(`CI is green on ${url}, but there is no reviewer verdict for ${sha.slice(0, 8)}. Run the Opus reviewer again.`);
          await reReview(branch, args);
          continue; // The reviewer can add commits. Check CI and the verdict again on the new head.
        }
        // The reviewer requested changes for this head: address the findings, then review again.
        const act = changesAction(readApprovals()[branch], sha, reviewRounds(branch));
        if (act === "address") {
          await addressReview(branch, args);
          continue; // The new head needs CI, and the new verdict decides the next step.
        }
        if (act === "exhausted") {
          console.log(`REVIEW ROUNDS USED UP for ${url}: the reviewer still requests changes after ${MAX_REVIEW_ROUNDS} rounds. Leave the PR open with no label. A person must decide.`);
          await postEvent("ci_failed", { issue: issue.number, pr: url });
          saveStatus("blocked", `review changes requested after ${MAX_REVIEW_ROUNDS} rounds on ${url}`, undefined, true);
          return "blocked";
        }
        console.log(`CI is green on ${url}, but the PR has no ${READY_LABEL} label. Do not merge. Wait for the label.`);
        return "waiting";
      }
      const merge = tryRun("gh", ["pr", "merge", url, "--squash", "--delete-branch", "--match-head-commit", sha]);
      console.log(merge.ok ? `Merged ${url}.` : `Merge failed: ${merge.out.slice(0, 300)}`);
      if (!merge.ok) continue; // The head changed or main moved: check again on the new head SHA.
      if (sh("gh", ["issue", "view", String(issue.number), "--json", "state", "--jq", ".state"]) !== "CLOSED") {
        sh("gh", ["issue", "close", String(issue.number), "--comment", `Merged in ${url}.`]);
      }
      tryRun("git", ["branch", "-D", branch]);
      return true;
    }
    if (gate.state === "blocker") {
      // A conflict is the usual cause of "no required job started". Try the conflict-fixer first.
      const fixed = await handleConflict(issue, branch, url, args);
      if (fixed === "fixed") continue;
      if (fixed === "blocked") return "blocked";
      // A blocker on one PR does not stop the loop. Skip the issue and report it.
      console.log(`BLOCKER for ${url}: ${gate.why}. Skip issue #${issue.number}. The loop continues.`);
      await postEvent("ci_failed", { issue: issue.number, pr: url });
      saveStatus("blocked", `${gate.why} on ${url}`, undefined, true);
      return "blocked";
    }
    if (gate.state === "timeout") { console.log(`CI wait timed out for ${url}.`); continue; }
    await postEvent("ci_failed", { issue: issue.number, pr: url });
    if (attempt === MAX_FIX_ATTEMPTS) break;
    attempt++;
    console.log(`CI failed (${gate.names.join(", ")}). Run the CI fixer (attempt ${attempt}).`);
    tryRun("git", ["fetch", "origin", branch]);
    tryRun("git", ["branch", "-f", branch, `origin/${branch}`]);
    const box = await sandcastle.createSandbox({ branch, sandbox: podman(), hooks });
    try {
      await runPhase(box, { name: `ci-fixer-${attempt}`, maxIterations: 1, promptFile: "./.sandcastle/fix-prompt.md",
        promptArgs: { ...args, CHECK_LOG: gate.log } }, gate.log);
    } finally {
      await box.close();
      redactLogDir(".sandcastle/logs");
    }
    sh("git", ["push", "origin", branch]);
  }
  return failIssue(issue, branch, "the GitHub gate did not pass");
}

function failIssue(issue: Issue, branch: string, why: string): boolean {
  console.log(`Issue #${issue.number} failed: ${why}.`);
  tryRun("gh", ["issue", "edit", String(issue.number), "--add-label", "loop-failed"]);
  tryRun("gh", ["issue", "comment", String(issue.number), "--body", `Sandcastle stopped on this issue: ${why}. Branch: \`${branch}\`. The label \`loop-failed\` keeps the loop away until a person removes it.`]);
  tryRun("git", ["push", "origin", branch]);
  return false;
}

try {
  await main();
  console.log("\nAll done.");
} catch (error) {
  console.log(`Loop crashed: ${`${error}`.slice(0, 500)}`);
  saveStatus("crashed", `${error}`.slice(0, 200), undefined, false);
  await postEvent("loop_crashed", currentIssue ? { issue: currentIssue } : {});
  process.exitCode = 1;
}
