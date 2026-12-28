# Vabrik playbooks

A playbook is a project's setup saved as one JSON file: the team, the rules it works under and the flow the architect
follows. Vabrik keeps them in `state\playbooks\` (one `.json` file each; this README is copied there too). You can
edit the files by hand: Vabrik reads the folder again every time it lists playbooks, and a file it cannot read is
listed with the reason instead of being used.

Where to use them:
- Sidebar, **Playbook ▾** next to "+ New project": pick one and the project is made at once in the folder shown in the
  sidebar, named after that folder (two clicks). If that does not work (no folder, say) the New project dialog opens
  with the playbook already picked.
- New project dialog: the **Playbook** list at the top.
- Team tab, **Playbooks**: Save this project as a playbook, Apply one to this project, Export to a file, Import a file.

## Format (version 1)

```json
{
  "format": "vabrik-playbook",
  "version": 1,
  "name": "Local only (Qwen executor + Glimmer judge)",
  "description": "one paragraph for the owner",
  "architect": {"provider": "local", "id": "ista-131k", "match": ["ista", "qwen"], "thinking": "high"},
  "dispatcher": null,
  "boundary": {"mode": "local-only", "providers": []},
  "roster": [
    {"name": "coder", "model": {"provider": "local", "id": "ista-131k", "match": ["qwen"]},
     "maxCopies": 1, "permission": "write", "thinking": "high", "job": "one line"}
  ],
  "contracts": {"coder": {"done": "definition of done", "parts": ["Files changed", "Tests run"]}},
  "rules": [
    {"role": "*", "kind": "edit-own-worktree", "default": true},
    {"role": "*", "kind": "test-command", "default": true},
    {"role": "coder", "kind": "command", "command": "python -m pytest -q"},
    {"role": "coder", "kind": "edit-file", "path": "docs\\CHANGELOG.md"}
  ],
  "policies": {"gitCommit": false},
  "tests": {"cmd": "python -m pytest -q", "timeoutS": 300},
  "holdoutCmd": "python {checks_file}",
  "queueMode": "click",
  "notesRefs": ["local/ista-131k"],
  "flow": ["step one", "step two"],
  "notes": "free text"
}
```

| Field | Meaning |
|---|---|
| `architect`, `dispatcher` | The model at the helm and the optional dispatcher (`null` = none). `provider` is `local`, `claude` or `gemini`. |
| `model.match` | Local models only: if the card `id` is not on this PC, the first local card whose id or label contains one of these words is used; else the first local card. Every substitution is shown after applying. |
| `boundary` | `local-only`, or `cloud-ok` with `providers` (`claude`, `gemini`). |
| `roster` | Roles as on the Team tab: `maxCopies` 1-16, `permission` read / write / run, `thinking`, `job` (one line). |
| `contracts` | Per role: `done` (definition of done) and `parts` (required report parts, up to 12). |
| `rules` | Approval rules. Kinds: `edit-own-worktree`, `test-command`, `command` (one exact command line), `edit-file` (one file, a path relative to the project folder). `"default": true` marks Vabrik's two default rules: a project applying the playbook keeps only the defaults the playbook lists. |
| `policies` | The project's own policy values (keys as on the Policies tab: `webCloud`, `localNetwork`, `gitCommit`, `openRunnable`, `subOwnNote`, `cliInstructions`). Keys left out are not changed (a new project keeps the app defaults). On a folder under a local-only root a playbook never turns a policy on. |
| `tests` | The project's test command and time limit (seconds), or `null`. |
| `holdoutCmd` | The hidden-checks command template; must contain `{checks_file}`. |
| `queueMode` | Merge queue: `click` (owner applies) or `auto` (applied when green). |
| `notesRefs` | Models whose owner's notes this playbook relies on. Only the reference is kept: the note text stays in the owner's notes on each PC. Applying lists which notes are missing here. |
| `flow` | Steps the architect follows by default. They go into its standing instructions with the project brief; a deviation is to be logged with `decision_log` and a reason. |
| `notes`, `description` | Text for the owner. |

Any other field is ignored (and listed when the file is imported).

## What a playbook never does

- **It never carries secrets.** Saving scans every text in the playbook with the egress secrets scan; a field that looks
  like a secret (a token in the test command, say) is left out and named in the result. Import and export refuse a file
  with such a field. Nothing else is copied from a project: no egress log, no false-positive list, no approvals log, no
  board, no brief, no owner's note text, no sign-in or key.
- **It never loosens a locked folder.** On a folder under a local-only root (the list is `localOnlyRoots` in `boundary.json`), applying a
  playbook keeps the project local-only, leaves out every cloud role (a cloud architect becomes a local one), never turns
  a policy on (web access, network for local agents and every other switch only stay as they are or go off), adds no
  command or single-file approval rule, and keeps the merge queue on owner click. Each of these is listed in the result.
- **It never acts by itself.** Applying changes only the project's setup; no model runs until you start a chat.
