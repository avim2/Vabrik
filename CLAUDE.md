# Vabrik

Desktop app (Rust, egui) for working with local and cloud AI agents, its phone app (`android/`), the encrypted link between
devices (`odlink/`), the relay (`relay/`), and the updater and setup tool (`updates/`, Python).

Read the one that fits the change:
- [docs/PRODUCT.md](docs/PRODUCT.md): what it is for, decisions already made
- [docs/DESIGN.md](docs/DESIGN.md): colours, layout, wording
- [docs/SECURITY.md](docs/SECURITY.md): fixed rules, what needs no guarding, known gaps

Before calling anything done, follow the `verify` skill (`.claude/skills/verify/SKILL.md`).

- Build offline with `./cargo.sh ... --offline`. A new crate, font, model or engine is a download: ask the owner first.
- When one of these files no longer matches the app, correct it in the same commit.
