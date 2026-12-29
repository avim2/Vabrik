// A stand-in for GitHub's command line (gh) in Vabrik's tests (selected by QD_GH, test mode only; it talks to nobody).
// Its first argument is a folder: prs.json there holds the pull requests, calls.jsonl every call, and these files change it:
//   signed-in   auth status succeeds     no-drafts   the repository's plan has no drafts     broken   pr create fails
//   rules       the repository does not let anybody merge yet     host.txt   the folder of the repository (else host.git beside this one)
// Merging really merges, in that repository: as one commit, only when the commit that was named is still the newest.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync, appendFileSync } from "node:fs";
import path from "node:path";

const [dir, ...argv] = process.argv.slice(2);
const has = (f) => existsSync(path.join(dir, f)), file = path.join(dir, "prs.json");
const prs = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : [];
const after = (f) => { const i = argv.indexOf(f); return i < 0 ? "" : argv[i + 1]; };
const fail = (t) => { console.error(t); process.exit(1); };
appendFileSync(path.join(dir, "calls.jsonl"), JSON.stringify({ argv, prompt: process.env.GH_PROMPT_DISABLED || "" }) + "\n");

const cmd = argv.slice(0, 2).join(" ");
const host = has("host.txt") ? readFileSync(path.join(dir, "host.txt"), "utf8").trim() : path.join(dir, "..", "host.git");
const git = (...a) => { const r = spawnSync("git", ["--git-dir", host, "-c", "user.name=host", "-c", "user.email=host@example.invalid", ...a], { encoding: "utf8", windowsHide: true }); return r.status === 0 ? r.stdout.trim() : null; };
// how it stands now: its newest commit, and whether it fits (a test may have set something else than MERGEABLE)
const fresh = (p) => {
  const head = git("rev-parse", "--verify", "-q", "refs/heads/" + p.head) || "";
  const fits = !head || git("merge-tree", "--write-tree", "refs/heads/" + p.base, head) !== null;
  return { author: { login: "owner" }, ...p, headRefOid: p.headRefOid || head, mergeable: p.mergeable === "MERGEABLE" && !fits ? "CONFLICTING" : p.mergeable };
};
if (!has("signed-in")) fail("You are not logged into any GitHub hosts. To log in, run: gh auth login");
if (cmd === "auth status") { console.log("Logged in to " + after("--hostname")); process.exit(0); }
if (argv[0] === "api") { console.log(JSON.stringify(prs[0]?.lines || [])); process.exit(0); }
const pick = (p) => JSON.stringify(Object.fromEntries(after("--json").split(",").map((k) => [k, fresh(p)[k] ?? null])));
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
} else if (cmd === "pr ready" || cmd === "pr merge") {
  const p = prs.find((p) => String(p.number) === argv[2]);
  if (!p) fail("no pull requests found");
  if (cmd === "pr ready") p.isDraft = false;
  else {
    const f = fresh(p), tree = git("merge-tree", "--write-tree", "refs/heads/" + p.base, f.headRefOid);
    if (has("rules")) fail("X Pull request is not mergeable: the base branch policy prohibits the merge.");
    if (p.isDraft) fail("GraphQL: Pull Request is still a draft (mergePullRequest)");
    if (after("--match-head-commit") !== f.headRefOid) fail("GraphQL: Head branch was modified. Review and try the merge again. (mergePullRequest)");
    if (!tree || !argv.includes("--squash")) fail("GraphQL: Pull Request is not mergeable (mergePullRequest)");
    git("update-ref", "refs/heads/" + p.base, git("commit-tree", tree.split("\n")[0], "-p", "refs/heads/" + p.base, "-m", `${p.title} (#${p.number})`));
    p.state = "MERGED";
  }
  writeFileSync(file, JSON.stringify(prs));
} else if (cmd === "repo view") {
  console.log(JSON.stringify({ squashMergeAllowed: true, mergeCommitAllowed: false, rebaseMergeAllowed: true }));
} else if (cmd === "run view") {
  console.log("build\ttest\t2026-12-28T10:00:00.1234567Z \u001b[31mexpected 3 but got 4\u001b[0m\nbuild\ttest\t2026-12-28T10:00:01.1234567Z Process completed with exit code 1.");
} else if (cmd === "pr list") {
  console.log("[" + prs.filter((p) => p.head === after("--head")).map(pick).join(",") + "]");
} else fail("fake gh: " + argv.join(" "));
