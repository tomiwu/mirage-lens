// Deterministic test: a sample log with fake secrets must come out clean.
// Run: npx tsx .sandcastle/redact-test.mts
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { redact, redactLogDir, REDACTED } from "./redact.mts";

// Fake values only. They are built from parts so that no scanner sees a real token shape in the repository.
const fakePat = ["github", "pat", "11AAAAAAA0", "abcdefghijklmnopqrstuvwxyz0123456789ABCD"].join("_");
const fakeGhp = ["ghp", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefgh12"].join("_");
const fakeClaude = ["sk", "ant", "oat01", "abcdefghijklmnopqrstuvwxyz012345"].join("-");
const fakeKey = "webhook-key-value-1234567890";
const env = { GH_TOKEN: fakePat, LOOP_WEBHOOK_KEY: fakeKey, CLAUDE_CODE_OAUTH_TOKEN: fakeClaude };

const sample = [
  `remote: using token ${fakePat}`,
  `curl -H "Authorization: Bearer ${fakeKey}" https://example.invalid/hook`,
  `other token ${fakeGhp} and ${fakeClaude}`,
  "plain line without a secret",
].join("\n");

const clean = redact(sample, env);
for (const secret of [fakePat, fakeGhp, fakeClaude, fakeKey]) {
  assert.equal(clean.includes(secret), false, `secret still in the log: ${secret.slice(0, 6)}...`);
}
assert.ok(clean.includes(REDACTED));
assert.ok(clean.includes("plain line without a secret"));

const dir = mkdtempSync(join(tmpdir(), "redact-"));
writeFileSync(join(dir, "a.log"), sample);
writeFileSync(join(dir, "b.log"), "nothing here");
assert.equal(redactLogDir(dir, env), 1);
assert.equal(readFileSync(join(dir, "a.log"), "utf8").includes(fakePat), false);
assert.equal(readFileSync(join(dir, "b.log"), "utf8"), "nothing here");
console.log("redact-test: ok");
