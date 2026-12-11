// Loop policy helpers (copied from the shared Sandcastle template, 2026-11-13).
// Pure functions, plus one atomic status-file writer.
// Change for mirage-lens: the status file always holds `last_progress_at` (blueprint v0.3).
// Self-test: `npx tsx .sandcastle/loop-policy-test.mts`.
import { renameSync, writeFileSync } from "node:fs";

export type Effort = "low" | "medium" | "high" | "xhigh" | "max";
export type Phase =
  | "implementer"
  | "xtensa-fixer"
  | "reviewer"
  | "fixer"
  | "fixer-format";

// ---------- 1. Limit-reset-aware wall-clock wait ----------

// The Claude subscription limit is shared by all Claude models (Opus, Sonnet, Fable).
// Text of a Claude limit: "You've hit your 5-hour limit · resets 6:30pm (UTC)".
export const CLAUDE_LIMIT =
  /hit your (?:[\w-]+ )?limit|usage limit|limit reached|rate limit|out of (?:extra )?usage/i;

export const isClaudeLabel = (label: string) => /^Claude Code\b/.test(label);

// Offset (ms) of an IANA time zone at a UTC instant. Unknown zone: undefined.
function zoneOffsetMs(utcMs: number, zone: string): number | undefined {
  let parts: Intl.DateTimeFormatPart[];
  try {
    parts = new Intl.DateTimeFormat("en-US", {
      timeZone: zone,
      hourCycle: "h23",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    }).formatToParts(new Date(utcMs));
  } catch {
    return undefined;
  }
  const n = (t: string) => Number(parts.find((p) => p.type === t)?.value);
  return (
    Date.UTC(
      n("year"),
      n("month") - 1,
      n("day"),
      n("hour"),
      n("minute"),
      n("second"),
    ) -
    Math.floor(utcMs / 1000) * 1000
  );
}

// The next instant after nowMs when the wall clock in `zone` shows hour:minute.
function nextWallTime(
  nowMs: number,
  hour: number,
  minute: number,
  zone: string,
): number | undefined {
  const off = zoneOffsetMs(nowMs, zone);
  if (off === undefined) return undefined;
  const local = new Date(nowMs + off);
  let guess =
    Date.UTC(
      local.getUTCFullYear(),
      local.getUTCMonth(),
      local.getUTCDate(),
      hour,
      minute,
    ) - off;
  const off2 = zoneOffsetMs(guess, zone);
  if (off2 !== undefined && off2 !== off) guess += off - off2;
  // A reset time in the past (more than 1 min ago) means the same time tomorrow.
  return guess < nowMs - 60_000 ? guess + 24 * 3600_000 : guess;
}

// Parse the reset time from a limit message. Returns epoch ms, or undefined.
// Formats: "resets 6:30pm (UTC)", "resets 18:30 (Europe/Warsaw)", "resets 7pm", "resets in 2 hours".
export function parseResetAt(text: string, nowMs: number): number | undefined {
  const rel = text.match(/resets? in (\d+) ?(minute|min|hour|hr|day)s?\b/i);
  if (rel) {
    const unit = rel[2].toLowerCase();
    const ms = unit.startsWith("m")
      ? 60_000
      : unit.startsWith("d")
        ? 86_400_000
        : 3_600_000;
    return nowMs + Number(rel[1]) * ms;
  }
  const abs = text.match(
    /resets?(?: at)? (\d{1,2})(?::(\d{2}))?(?: ?(am|pm))?(?: \(([A-Za-z_]+(?:\/[A-Za-z_]+)*)\))?/i,
  );
  if (!abs) return undefined;
  let hour = Number(abs[1]);
  const minute = Number(abs[2] ?? "0");
  const ampm = abs[3]?.toLowerCase();
  if (!abs[2] && !ampm) return undefined;
  if (ampm === "pm" && hour < 12) hour += 12;
  if (ampm === "am" && hour === 12) hour = 0;
  if (hour > 23 || minute > 59) return undefined;
  return nextWallTime(nowMs, hour, minute, abs[4] ?? "UTC");
}

export interface LimitWait {
  untilMs: number;
  reason: string;
}

// How long to wait after a Claude limit: until the parsed reset plus a margin, capped.
// No parsed reset: the fixed pause. Always a wall-clock deadline (a box pause does not freeze it).
export function limitWait(
  text: string,
  nowMs: number,
  pauseMinutes: number,
  maxHours = 6,
  marginMinutes = 2,
): LimitWait {
  const reset = parseResetAt(text, nowMs);
  if (reset === undefined)
    return {
      untilMs: nowMs + pauseMinutes * 60_000,
      reason: `no reset time in the message, fixed pause ${pauseMinutes} min`,
    };
  const until = Math.min(
    Math.max(reset, nowMs) + marginMinutes * 60_000,
    nowMs + maxHours * 3600_000,
  );
  return {
    untilMs: until,
    reason: `limit resets ${new Date(reset).toISOString()}`,
  };
}

// Next agent after a stall. A Claude limit skips the other Claude agents (same shared limit).
// Returns -1 when no agent is left (the caller pauses).
export function nextAgentAfterStall(
  labels: string[],
  index: number,
  failureText: string,
): number {
  if (isClaudeLabel(labels[index]) && CLAUDE_LIMIT.test(failureText)) {
    for (let i = index + 1; i < labels.length; i++)
      if (!isClaudeLabel(labels[i])) return i;
    return -1;
  }
  return index + 1 < labels.length ? index + 1 : -1;
}

// Before a phase: go back to the first agent (Claude) when its limit has reset.
export function agentBeforePhase(
  labels: string[],
  index: number,
  claudeResetAtMs: number | undefined,
  nowMs: number,
): number {
  if (claudeResetAtMs === undefined || isClaudeLabel(labels[index]))
    return index;
  return nowMs >= claudeResetAtMs ? 0 : index;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
// Wall-clock sleep: poll Date.now(), so a suspended box does not extend the wait.
export async function sleepUntil(
  deadlineMs: number,
  pollMs = 5_000,
): Promise<void> {
  for (;;) {
    const left = deadlineMs - Date.now();
    if (left <= 0) return;
    await sleep(Math.min(pollMs, left));
  }
}

// ---------- 9. Effort for each phase ----------

// A check log with only format or clippy failures (no failed test, no compile error).
export function isFormatOnlyFailure(log: string): boolean {
  const formatOrLint =
    /^Diff in |rustfmt|prettier|biome format|clippy::|eslint|^warning: /m.test(
      log,
    );
  const hard =
    /test result: FAILED|panicked at|error\[E\d{4}\]|\bFAILED\b|AssertionError|failures?:|coverage .*(below|less)|CRAP/i.test(
      log,
    );
  return formatOrLint && !hard;
}

const EFFORTS = new Set(["low", "medium", "high", "xhigh", "max"]);
// Effort per phase. Env overrides: EFFORT_IMPLEMENTER, EFFORT_REVIEWER, EFFORT_FIXER, EFFORT_FIXER_FORMAT.
export function effortFor(
  phase: Phase,
  env: Record<string, string | undefined> = process.env,
): Effort {
  const defaults: Record<Phase, Effort> = {
    implementer: "high",
    "xtensa-fixer": "medium",
    reviewer: "high",
    fixer: "medium",
    "fixer-format": "low",
  };
  const key = `EFFORT_${phase.toUpperCase().replace(/-/g, "_")}`;
  const v = env[key];
  return v && EFFORTS.has(v) ? (v as Effort) : defaults[phase];
}

export const phaseOfName = (name: string, checkLog = ""): Phase =>
  name === "implementer"
    ? "implementer"
    : name === "reviewer"
      ? "reviewer"
      : name.startsWith("xtensa-fixer")
        ? "xtensa-fixer"
        : isFormatOnlyFailure(checkLog)
          ? "fixer-format"
          : "fixer";

// ---------- Status file (replaces the one-line model file, which stays for old scripts) ----------

export interface LoopStatus {
  phase: string;
  model: string;
  agent: string;
  issue: number | null;
  startedAt: string;
  lastOutputAt: string | null;
  pid: number;
  /** Time of the last real progress (log growth, phase change). Health reads this field. */
  last_progress_at?: string;
  updatedAt?: string;
  note?: string;
}

// Atomic write (temp file + rename), mode 600. A failed write never stops the loop.
export function writeStatus(file: string, status: LoopStatus): void {
  try {
    const tmp = `${file}.tmp-${process.pid}`;
    writeFileSync(
      tmp,
      `${JSON.stringify({
          ...status,
          last_progress_at:
            status.last_progress_at ?? status.lastOutputAt ?? status.startedAt,
          updatedAt: new Date().toISOString(),
        }, null, 2)}\n`,
      { mode: 0o600 },
    );
    renameSync(tmp, file);
  } catch (e) {
    console.log(
      `Cannot write the status file ${file}: ${`${e}`.slice(0, 200)}`,
    );
  }
}

export const modelOfLabel = (label: string) =>
  label.match(/\(([^)]+)\)/)?.[1] ?? label;

/** Backoff in seconds between the tries of a GitHub or git network call. */
export const NET_BACKOFF_SECONDS = [5, 15, 30, 60, 120] as const;

/** True when the error text shows a short network or server fault that a retry can clear. */
export function isTransientNetError(text: string): boolean {
  return /unexpected EOF|\bEOF\b|HTTP 5\d\d|\b50[0-4]\b|Bad Gateway|Service Unavailable|Gateway Time-?out|timed? ?out|timeout|TLS|handshake|connection (reset|refused|closed)|ECONNRESET|ETIMEDOUT|EAI_AGAIN|temporary failure|could not resolve host|Could not read from remote|RPC failed|remote end hung up|early EOF|secondary rate limit|HTTP 429/i.test(
    text,
  );
}

/** At most this many `gh run rerun --failed` calls for one head SHA. After that, a failure is a real failure. */
export const MAX_INFRA_RERUNS = 3;

const CAPACITY_LINE = /not acquired by Runner|capacity constraints/i;

/** True when the annotation text shows a runner-capacity fault and nothing else. */
export function isCapacityOnly(annotations: string): boolean {
  const lines = annotations.split(/\r?\n/).map((l) => l.trim()).filter((l) => l !== "");
  return lines.length > 0 && lines.every((l) => CAPACITY_LINE.test(l));
}

export type FailedCheck = { name: string; annotations: string };

/**
 * infra: every failed check failed only because of runner acquisition or capacity, and a rerun is left.
 * real: a code failure, or the reruns for this head SHA are used up.
 */
export function classifyCiFailure(failed: FailedCheck[], rerunsSoFar: number): "infra" | "real" {
  if (failed.length === 0) return "real";
  if (!failed.every((f) => isCapacityOnly(f.annotations))) return "real";
  return rerunsSoFar < MAX_INFRA_RERUNS ? "infra" : "real";
}

/** The workflow run id in a check-run details URL, or undefined. */
export function runIdOf(detailsUrl: string): string | undefined {
  return /\/actions\/runs\/(\d+)/.exec(detailsUrl)?.[1];
}

/** The PR label that allows the squash merge. The loop adds it only after the Opus reviewer approves. */
export const READY_LABEL = "ready-for-merge";

export type ReviewVerdict = "approved" | "changes" | "none";

/**
 * The verdict of the reviewer: the LAST line of the form `REVIEW: APPROVED` or `REVIEW: CHANGES_REQUESTED`.
 * No such line means "none", which is not an approval.
 */
export function reviewVerdict(log: string): ReviewVerdict {
  let last: ReviewVerdict = "none";
  for (const m of log.matchAll(/^[ \t>*_`]*REVIEW:\s*(APPROVED|CHANGES_REQUESTED)\b/gim)) {
    last = m[1].toUpperCase() === "APPROVED" ? "approved" : "changes";
  }
  return last;
}

/** The squash merge needs green required checks and the ready-for-merge label on the PR. */
export function mergeAllowed(ciGreen: boolean, labels: readonly string[]): boolean {
  return ciGreen && labels.includes(READY_LABEL);
}

/**
 * True when a green PR has no reviewer verdict for its head SHA, so the loop runs the Opus reviewer again.
 * A stored verdict for another SHA is stale. A stored "changes" verdict is a verdict: no re-review.
 */
export function needsReReview(stored: { verdict: string; sha: string; rereviews?: number } | undefined, headSha: string): boolean {
  if (!stored || stored.sha !== headSha) return true;
  return stored.verdict === "none" && (stored.rereviews ?? 0) < 1;
}

/** At most this many conflict-fix phases for one PR. After that the conflict is a real blocker. */
export const MAX_CONFLICT_FIXES = 2;

/** True when GitHub reports a merge conflict. GitHub computes it lazily, so UNKNOWN is not a conflict. */
export function isConflicting(mergeable: string, mergeStateStatus: string): boolean {
  return mergeable.toUpperCase() === "CONFLICTING" || mergeStateStatus.toUpperCase() === "DIRTY";
}

export type ConflictAction = "fix" | "blocker" | "none";

/** What to do about a PR: fix a conflict while attempts remain, else mark a real blocker. */
export function conflictAction(conflicting: boolean, attemptsSoFar: number): ConflictAction {
  if (!conflicting) return "none";
  return attemptsSoFar < MAX_CONFLICT_FIXES ? "fix" : "blocker";
}

/** At most this many address-review rounds for one issue. */
export const MAX_REVIEW_ROUNDS = 2;

export type ChangesAction = "address" | "exhausted" | "none";

/**
 * What to do when a PR has no ready-for-merge label:
 * a stored "changes" verdict for the current head starts an address-review round while rounds remain.
 */
export function changesAction(stored: { verdict: string; sha: string } | undefined, headSha: string, roundsSoFar: number): ChangesAction {
  if (!stored || stored.verdict !== "changes" || stored.sha !== headSha) return "none";
  return roundsSoFar < MAX_REVIEW_ROUNDS ? "address" : "exhausted";
}

/** The reviewer findings: the reviewer log without the tool noise, cut to the last `max` characters. */
export function reviewFindings(log: string, max = 12000): string {
  const clean = log.replace(/\x1b\[[0-9;]*m/g, "").trim();
  return clean.length > max ? clean.slice(-max) : clean;
}

// ---------- Cursor CLI fallback chain (blueprint v0.4) ----------
export type CursorEffort = "low" | "medium" | "high" | "xhigh";

export interface FallbackModel {
  /** Model family without the effort suffix. */
  family: string;
  tier: "cheap" | "strong";
}

/** Fallback order: Hydrogen, then Luna, then Haiku 5.5, then the stronger set. */
export const FALLBACK_MODELS: readonly FallbackModel[] = [
  { family: "gemini-4-hydrogen", tier: "cheap" },
  { family: "gpt-6-luna", tier: "cheap" },
  { family: "claude-haiku-5-5", tier: "cheap" },
  { family: "gemini-4-neon", tier: "strong" },
  { family: "gpt-6.1-sol", tier: "strong" },
  { family: "claude-sonnet-5-5", tier: "strong" },
  { family: "claude-opus-5-5", tier: "strong" },
];

/** The Cursor CLI model id for a family and an effort. Never a -fast id. */
export const cursorModelId = (family: string, effort: CursorEffort): string => `${family}-${effort}`;

/** The family of a Cursor model id or a Claude Code model name, for the "reviewer differs" rule. */
export function modelFamily(id: string): string {
  const m = FALLBACK_MODELS.find((f) => id === f.family || id.startsWith(`${f.family}-`));
  if (m) return m.family;
  if (/opus/i.test(id)) return "claude-opus-5-5";
  if (/sonnet/i.test(id)) return "claude-sonnet-5-5";
  if (/haiku/i.test(id)) return "claude-haiku-5-5";
  return id;
}

/**
 * The fallback models to try, in order. A phase that needs stronger reasoning starts at the strong set.
 * `available` is the set of ids from `agent --list-models`; when it is empty, no filter is applied.
 */
export function fallbackChain(effort: CursorEffort, stronger: boolean, available: ReadonlySet<string> = new Set()): string[] {
  return FALLBACK_MODELS.filter((m) => !stronger || m.tier === "strong")
    .map((m) => cursorModelId(m.family, effort))
    .filter((id) => available.size === 0 || available.has(id));
}

/**
 * The reviewer model during the fallback: the first model of the chain whose family differs from the
 * author's family. Undefined when no such model exists.
 */
export function reviewerFallback(chain: readonly string[], authorFamily: string): string | undefined {
  return chain.find((id) => modelFamily(id) !== authorFamily);
}

/** Parse the ids from the output of `agent --list-models`. */
export function parseModelList(text: string): Set<string> {
  const ids = new Set<string>();
  for (const line of text.split(/\r?\n/)) {
    const m = /^\s*([a-z0-9][a-z0-9.\-]*)\s+-\s+/i.exec(line);
    if (m) ids.add(m[1]);
  }
  return ids;
}
