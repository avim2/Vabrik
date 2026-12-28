// Stand-in for D:\Vabrik\chain\qchain.py, for the self-test and the window test (honoured only in test mode, through QD_CHAIN_CMD);
// the chain program itself is tested by qchain_test.py. Same command line (plan|run <repo> --request-file/--plan/--out ... --events), prints canned --events lines, and makes a real tiny git
// work copy so the app's diff and apply can be tested for real. Never touches a model or the network.
// Words in the request steer it:  UNCLEAN (plan does not lint clean)  SLOWPLAN / SLOWRUN (wait about two minutes so Stop can be tested)
//                                  FAILRUN (step 2 fails three times and the chain stops)
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

const a = process.argv.slice(2);
const mode = a[0], repo = path.resolve(a[1] || '.');
const opt = (k, d) => (a.includes(k) ? a[a.indexOf(k) + 1] : d);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const emit = (ev, kw = {}) => console.log(JSON.stringify({ ev, t: Math.round(Date.now() / 100) / 10, ...kw }));
// what is asked, with its pictures (their size on disk shows that they are there)
const given = a.includes('--request-file') ? JSON.parse(fs.readFileSync(opt('--request-file'), 'utf8')) : { request: opt('--request', '') };
const pictures = (given.pictures || []).map((p) => ({ ...p, bytes: fs.statSync(p.path).size }));
if (process.env.QD_STUB_LOG) fs.appendFileSync(process.env.QD_STUB_LOG, JSON.stringify({ mode, pid: process.pid, args: a, request: given.request, pictures, hasKey: Object.keys(process.env).some((k) => /KEY|TOKEN|SECRET/i.test(k)) }) + '\n');

const git = (args, cwd) => execFileSync('git', ['-c', 'user.name=stub', '-c', 'user.email=stub@local', '-c', 'core.autocrlf=false', ...args], { cwd, encoding: 'utf8' });
function makeWork() {
  const work = path.resolve(repo, '..', '..', 'stubwork', 'qc-' + Date.now() + '-' + Math.random().toString(16).slice(2, 6));
  fs.mkdirSync(path.dirname(work), { recursive: true });
  fs.cpSync(repo, work, { recursive: true, filter: (s) => !/[\\/](\.git|\.chain)([\\/]|$)/.test(s) });
  fs.mkdirSync(path.join(work, '.chain'), { recursive: true });
  fs.writeFileSync(path.join(work, '.gitignore'), '.chain/\n');
  git(['init', '-q'], work); git(['add', '-A'], work); git(['commit', '-qm', 'baseline'], work);
  emit('work', { path: work, baseline_tests: 'pass' });
  return work;
}
function session(work, name, text) {
  const d = path.join(work, '.chain', 'sessions', name); fs.mkdirSync(d, { recursive: true });
  const m = (message) => JSON.stringify({ type: 'message', message });
  fs.writeFileSync(path.join(d, '2026-01-01_' + name + '.jsonl'), [
    JSON.stringify({ type: 'session', id: 'stub-' + name, cwd: work }),
    m({ role: 'user', content: [{ type: 'text', text: 'Task for ' + name }] }),
    m({ role: 'assistant', content: [{ type: 'thinking', thinking: 'thinking about ' + name }, { type: 'text', text }, { type: 'toolCall', id: 'tc-' + name, name: 'edit', arguments: { path: 'src/a.txt' } }], stopReason: 'toolUse' }),
    m({ role: 'toolResult', toolCallId: 'tc-' + name, toolName: 'edit', content: [{ type: 'text', text: 'edit applied for ' + name }], isError: false }),
    m({ role: 'assistant', content: [{ type: 'text', text: 'Done with ' + name }], stopReason: 'stop' }),
  ].join('\n') + '\n');
  return d;
}
const STEPS = [
  { id: 1, goal: 'Append a line to src/a.txt', files: ['src/a.txt'], check: 'grep -q "line from step 1" src/a.txt', depends_on: [] },
  { id: 2, goal: 'Add src/new.txt', files: ['src/new.txt'], check: 'grep -q "new file" src/new.txt', depends_on: [1] },
  { id: 3, goal: 'Remove src/old.txt', files: ['src/old.txt'], check: 'node test/smoke.mjs 2>&1 | grep -q "PASS gone"', depends_on: [2] },
];
const ACC = { behaviour: 'a.txt has the line, new.txt exists, old.txt is gone', check: 'node test/smoke.mjs 2>&1 | grep -q "ALL PASS"' };

if (mode === 'plan') {
  const request = given.request;
  console.log('stub: planning for ' + path.basename(repo));
  const work = makeWork();
  emit('plan_question', { key: 'files' });
  if (request.includes('SLOWPLAN')) await sleep(120000);
  emit('plan_question', { key: 'plan' });
  const unclean = request.includes('UNCLEAN');
  const lint = unclean ? ['step 2: the check passes on the untouched code'] : [];
  emit('plan_lint', { problems: unclean ? lint : 'clean' });
  const plan = { acceptance: ACC, steps: unclean ? STEPS.slice(0, 2) : STEPS };
  fs.writeFileSync(opt('--out'), JSON.stringify({ request, plan, lint }, null, 1));
  emit('plan', { work, clean: !unclean, lint, acceptance: ACC, steps: plan.steps });
  console.log(unclean ? 'PLAN NOT CLEAN: ' + lint : 'PLAN: clean, 3 steps');
} else if (mode === 'run') {
  const pj = JSON.parse(fs.readFileSync(opt('--plan'), 'utf8'));
  const request = given.request || pj.request || '';
  console.log('stub: running ' + pj.plan.steps.length + ' steps');
  const work = makeWork();
  emit('plan', { work, clean: true, lint: [], acceptance: pj.plan.acceptance, steps: pj.plan.steps });
  emit('chain_start', { steps: pj.plan.steps.length, acceptance_fails_before: true });
  const root = git(['rev-list', '--max-parents=0', 'HEAD'], work).trim();
  const rd = (f) => path.join(work, f);
  const commit = (m) => { git(['add', '-A'], work); git(['commit', '-qm', m], work); };
  let passed = 0;
  for (let i = 1; i <= pj.plan.steps.length; i++) {
    const s = pj.plan.steps[i - 1];
    emit('step_start', { i, of: pj.plan.steps.length, goal: s.goal, files: s.files });
    if (request.includes('SLOWRUN') && i === 1) await sleep(120000);
    await sleep(120);
    if (i === 2 && request.includes('FAILRUN')) {
      for (let n = 1; n <= 3; n++) emit('step_try', { i, n, seconds: 1, changed: 'nothing', result: 'fail (check failed)', log: rd('.chain/step2-try' + n + '.log'), sessions: session(work, 'step2-try' + n, 'attempt ' + n + ' failed') });
      emit('chain_stopped', { step: 2, reason: 'step failed 3 attempts' });
      emit('done', { ok: false, work, steps_passed: 1, of: 3, suite: true });
      console.log('CHAIN: stopped; work copy ' + work);
      process.exit(0);
    }
    if (i === 2) emit('step_try', { i, n: 1, seconds: 3, changed: ['src/new.txt'], result: 'fail (check failed)', log: rd('.chain/step2-try1.log'), sessions: session(work, 'step2-try1', 'first attempt at step 2') });
    if (i === 1) fs.appendFileSync(rd('src/a.txt'), 'line from step 1\n');
    if (i === 2) fs.writeFileSync(rd('src/new.txt'), 'new file\n');
    if (i === 3) fs.rmSync(rd('src/old.txt'));
    commit('step ' + i);
    const n = i === 2 ? 2 : 1;
    emit('step_try', { i, n, seconds: 80 + i, changed: s.files, result: 'PASS', log: rd('.chain/step' + i + '-try' + n + '.log'), sessions: session(work, 'step' + i + '-try' + n, 'done step ' + i) });
    passed++;
  }
  emit('chain_done', { steps_passed: passed, of: pj.plan.steps.length, acceptance: true, suite: true });
  let gate = 'skipped';
  if (!a.includes('--no-gate')) {
    emit('review', { round: 1, answered: 3, findings: 1, acting: 1 });
    fs.appendFileSync(rd('src/a.txt'), 'review fix\n'); commit('repair: Missing review fix');
    emit('repair', { result: 'fixed', seconds: 12, title: 'Missing review fix', said: 'FIXED: added the line', round: 1, k: 1, sessions: session(work, 'repair1-1', 'repaired the finding') });
    emit('repair', { result: 'not real', seconds: 5, title: 'Imaginary problem', said: 'NOTREAL: the code already handles it', round: 1, k: 2, sessions: session(work, 'repair1-2', 'looked, nothing to fix') });
    emit('review', { round: 2, answered: 3, findings: 0, acting: 0 });
    gate = 'no breaking findings left';
    emit('gate_done', { verdict: gate, open_findings: [{ title: 'Style nit', severity: 'CLEANUP', symptom: 'a line is long', reviewers: [1, 2] }] });
  }
  emit('done', { ok: true, work, steps_passed: passed, of: pj.plan.steps.length, acceptance: true, suite: true, gate, root });
  console.log('DONE: steps 3/3 | work copy ' + work);
}
