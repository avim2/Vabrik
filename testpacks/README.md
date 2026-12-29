# Test packs

A test pack is a folder of known-answer tasks. "Try this roster on a test pack" (project Team tab) runs the project's
roster on every task and records each result on the scoreboard (source "test-pack"), so the roster's model suggestions
have measured numbers before real work does.

## Format

    <pack>\
      <task>\            one folder per task (sorted by name)
        TASK.md          what to do; given to the role as its brief
        check.cmd        the known answer: exit code 0 = pass, anything else = fail
        check.sh         the same for Linux (may be started: chmod +x)
        ...              any files the task starts from

The first 8 lines of TASK.md may carry settings:

    kind: code | review | reading | design | writing | other   (default code; picks the role and the scoreboard kind)
    role: <roster role name>                                  (optional: use this role instead of the kind's)
    timeout: <seconds>                                        (time limit of check.cmd, default 600)

## What happens on a run

1. The pack is copied to `state\testpacks\<run>\` and committed to a fresh git repository there; the pack folder itself
   is never touched.
2. A scratch project on that copy gets the roster; each task is delegated to its role (writers get their own worktree,
   as in any project). The role is told to work only in its task's folder.
3. `check.cmd` runs in the task's folder of the role's worktree (`cmd /D /S /C .\check.cmd`, the time limit above).
4. Pass = the role finished and check.cmd exited 0. One scoreboard record per task, with model, role, kind, time, tokens
   and cost; `state\testpacks\<run>\results.json` keeps the run. The scratch project and its worktrees are removed.

Everything stays on this PC unless a role's model is a cloud model (then its sends go through the Egress checks).

## The example pack

`example\` has three tiny tasks (a sum, a one-word fix, a short note). Each TASK.md ends with one `@...` line: a
directive for Vabrik's stand-in model (test\fake-claude.mjs) used by the self-test. A real model can ignore it; leave
such lines out of real packs.