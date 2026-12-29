# Connectors: how Vabrik speaks with a service

`src/connect.rs` is a client for the Model Context Protocol over https, written from its public description
(modelcontextprotocol.io, versions 2026-07-28 and 2025-11-25). Fixed rules: SECURITY.md, rule 34.

## The two generations
- **2026-07-28**: every request says all by itself. `_meta` carries the version, who asks and what it can do; the heads
  `MCP-Protocol-Version`, `Mcp-Method` and `Mcp-Name` repeat it, and a tool can ask for more of them (`x-mcp-header`, sent as `Mcp-Param-...`).
- **Before**: `initialize` first, then `notifications/initialized`, and an `Mcp-Session-Id` with everything after that if the service gave one.

Vabrik asks in the new way first. An error with a number of the new version (-32020 to -32099) is an answer; anything else, and the old greeting
follows. What a service speaks is remembered while Vabrik runs. A session it has forgotten (404 or 400) begins anew once.
An answer is one JSON, or a stream of events that is read until the answer to this request is in it.

## Signing in
1. The service says 401, and where the page about its sign-in is (`resource_metadata`), else it is looked for under `/.well-known/`.
2. That page names who signs people in; their page names the addresses for the sign-in, for the pass and for registering.
3. Vabrik registers itself there (dynamic registration, a native program with a way back to 127.0.0.1), unless the owner pasted a client ID of their
   own. The same registration is used the next time.
4. The browser opens the page. The answer comes to a door of this PC; code, `state`, `iss` and PKCE are checked, `resource` is sent along.
5. A pass that is over is renewed by itself. Where that fails, the page says "Sign in".

## Which services want what
| | |
|---|---|
| Notion, Atlassian (Jira, Confluence), GitLab, Linear, Sentry, Figma | a press: they let programs register themselves. Figma may let in only those on its list |
| GitHub | a key that the owner makes there |
| Slack, Gmail, Google Calendar, Google Drive, Azure DevOps | a registration of the owner's own: client ID, and mostly a secret |

A registration of Vabrik's own at Google, Slack, Microsoft or GitHub would make those a press too. That needs an account and terms, so it is the
owner's to do.

## Not there yet
- Programs on this PC that speak the protocol over their standard input.
- Databases: each needs a driver or a server program, which is a download.
- Pictures and files in an answer; questions a service asks back in the middle of a call.
- Tried only with the stand-in `test/fake-mcp.mjs`, never with a real service.
