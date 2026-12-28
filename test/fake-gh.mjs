// A stand-in for GitHub's command line (gh) in Vabrik's tests (selected by QD_GH, test mode only; it talks to nobody).
// Its first argument is a folder: prs.json there holds the pull requests, calls.jsonl every call, and these files change it:
//   signed-in   auth status succeeds     no-drafts   the repository's plan has no drafts     broken   pr create fails
import { existsSync, readFileSync, writeFileSync, appendFileSync } from "node:fs";
import path from "node:path";

const [dir, ...argv] = process.argv.slice(2);
const has = (f) => existsSync(path.join(dir, f)), file = path.join(dir, "prs.json");
const prs = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : [];
const after = (f) => { const i = argv.indexOf(f); return i < 0 ? "" : argv[i + 1]; };
const fail = (t) => { console.error(t); process.exit(1); };
appendFileSync(path.join(dir, "calls.jsonl"), JSON.stringify({ argv, prompt: process.env.GH_PROMPT_DISABLED || "" }) + "\n");

const cmd = argv.slice(0, 2).join(" ");
if (!has("signed-in")) fail("You are not logged into any GitHub hosts. To log in, run: gh auth login");
if (cmd === "auth status") { console.log("Logged in to " + after("--hostname")); process.exit(0); }
if (argv[0] === "api") { console.log(JSON.stringify(prs[0]?.lines || [])); process.exit(0); }
const pick = (p) => JSON.stringify(Object.fromEntries(after("--json").split(",").map((k) => [k, p[k] ?? null])));
if (cmd === "pr create") {
  if (has("broken")) fail("GraphQL: something went wrong (createPullRequest)");
  if (argv.includes("--draft") && has("no-drafts")) fail("GraphQL: Draft pull requests are not supported in this repository. (createPullRequest)");
  const number = 41 + prs.length, url = `https://${after("--repo")}/pull/${number}`;
  prs.push({ number, url, state: "OPEN", isDraft: argv.includes("--draft"), head: after("--head"), base: after("--base"), title: after("--title"), body: readFileSync(after("--body-file"), "utf8"),
    reviewDecision: "", mergeable: "MERGEABLE", statusCheckRollup: [], comments: [], reviews: [] });
  writeFileSync(file, JSON.stringify(prs));
  console.log("Creating pull request\n" + url);
} else if (cmd === "pr view") {
  const p = prs.find((p) => String(p.number) === argv[2]);
  p ? console.log(pick(p)) : fail("no pull requests found");
} else if (cmd === "pr list") {
  console.log("[" + prs.filter((p) => p.head === after("--head")).map(pick).join(",") + "]");
} else fail("fake gh: " + argv.join(" "));
