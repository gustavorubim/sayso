## What this changes

<!-- One or two sentences. Link the issue: "Closes owner/repo#123". -->

## How I tested it

<!-- Which OS, which model, what you did. "Dictated into Notepad with Parakeet on Windows 11." -->

## Checklist

- [ ] The PR title is a Conventional Commit (`feat: …`, `fix: …`, `docs: …`)
- [ ] A bug fix has a test that fails without it; a new feature has tests for when it goes wrong, too
- [ ] `npm run check` passes (format, lint, types, interface tests)
- [ ] `npm run core:test`, `cargo fmt` and `cargo clippy -- -D warnings` are clean in `core/`
- [ ] Changes to recognition, audio handling or model settings: `npm run core:test:audio` passes
- [ ] User-facing changes are noted under "Unreleased" in `CHANGELOG.md`
- [ ] New settings, models or protocol methods are documented
