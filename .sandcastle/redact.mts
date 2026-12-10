// Secret redaction for loop output. Pure functions plus one file helper.
// Rule (blueprint A3.4): before any loop log, crash file or tailed output is shown or written to a
// shared path, remove known secret values and token-shaped values.
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Names of environment variables whose values are secrets.
export const SECRET_ENV_NAMES = [
  "GH_TOKEN",
  "GITHUB_TOKEN",
  "CLAUDE_CODE_OAUTH_TOKEN",
  "ANTHROPIC_API_KEY",
  "CURSOR_API_KEY",
  "LOOP_WEBHOOK_KEY",
  "LOOP_WEBHOOK_URL",
];

const TOKEN_SHAPES: RegExp[] = [
  /github_pat_[A-Za-z0-9_]{20,}/g,
  /\bgh[pousr]_[A-Za-z0-9]{20,}/g,
  /\bsk-ant-[A-Za-z0-9_-]{20,}/g,
  /\bsk-[A-Za-z0-9_-]{32,}/g,
  /\bxai-[A-Za-z0-9]{20,}/g,
  /(Authorization:\s*Bearer\s+)[^\s"']+/gi,
];

export const REDACTED = "[REDACTED]";

// Values of the secret variables that are set and long enough to be a secret.
export function secretValues(env: Record<string, string | undefined>): string[] {
  return SECRET_ENV_NAMES.map((name) => env[name] ?? "").filter((v) => v.length >= 8);
}

export function redact(text: string, env: Record<string, string | undefined> = process.env): string {
  let out = text;
  for (const value of secretValues(env)) out = out.split(value).join(REDACTED);
  for (const shape of TOKEN_SHAPES) out = out.replace(shape, (m, prefix) => (prefix ? `${prefix}${REDACTED}` : REDACTED));
  return out;
}

// Rewrite the log files of a directory in place, when they hold a secret. Returns the file count changed.
export function redactLogDir(dir: string, env: Record<string, string | undefined> = process.env): number {
  let changed = 0;
  let names: string[] = [];
  try {
    names = readdirSync(dir);
  } catch {
    return 0;
  }
  for (const name of names) {
    const file = join(dir, name);
    try {
      if (!statSync(file).isFile()) continue;
      const before = readFileSync(file, "utf8");
      const after = redact(before, env);
      if (after !== before) {
        writeFileSync(file, after);
        changed++;
      }
    } catch {
      /* a log that cannot be read is not shown anywhere */
    }
  }
  return changed;
}

// Make console.log and console.error print redacted text.
export function installRedactedConsole(): void {
  for (const method of ["log", "error", "warn", "info"] as const) {
    const original = console[method].bind(console);
    console[method] = (...args: unknown[]) =>
      original(...args.map((a) => (typeof a === "string" ? redact(a) : a instanceof Error ? redact(`${a.stack ?? a}`) : a)));
  }
}
