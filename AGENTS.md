# Instructions for AI agents (Codex, Claude Code, …)

**Read [docs/HANDOFF.md](docs/HANDOFF.md) first.** It has the project state, the release process, the decisions
the owner made and what is still unverified.

Non-negotiable rules (details in HANDOFF §1):

- Never upload personal data; source files are read-only; outputs go through `.part` + atomic rename.
- Reference genomes match by per-sequence MD5 and fail closed.
- No medical claims. Any new network activity must be documented in `docs/PRIVACY.md` and be switchable off.
- Changes go to `main` through pull requests. Never force-push or rewrite history.
- Do not change `productName`, `publisher` or `mainBinaryName` in `apps/desktop/src-tauri/tauri.conf.json`.
- Payment QR codes and crypto addresses change only after the verification in HANDOFF §5.6.
- The roadmap is a vision, not a promise; keep that wording wherever it appears.

Before every PR:

```bash
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test
pnpm -C apps/web typecheck && pnpm -C apps/web test && pnpm -C apps/web build
```

The owner reads Chinese; reply in Chinese unless asked otherwise.
