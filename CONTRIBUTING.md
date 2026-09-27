# Contributing

Thanks for helping! GenomeDock is licensed under **AGPL-3.0-only**; by submitting a contribution you agree
to license it under the same terms and certify the [Developer Certificate of Origin](https://developercertificate.org/)
(add `Signed-off-by:` to your commits with `git commit -s`).

Before opening a pull request:

```bash
cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo test
pnpm -C apps/web typecheck && pnpm -C apps/web test && pnpm -C apps/web build
```

Ground rules (see docs/SPEC.md and docs/SECURITY.md): never re-implement CRAM/BAM codecs, never touch source
data, never upload personal data, never mark something as verified that was not checked, and add a
migration for every schema change. Please do not include real personal genome data in issues or tests.
