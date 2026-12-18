# Review instructions

Failure in this repository means one of these, and each is always Important:

- A credential leaves where it belongs: a token, key or `auth.json` content reaches a transcript, a log, an
  error message, a share, a remote client or another machine (0.43.0 shipped a share that exposed the azazel
  home).
- A path escapes its root: a share, the Files pane, `read`/`write` or a remote request reaches outside the
  folder it was given (`..`, symlinks, Windows drive letters, `\\?\`, 8.3 short names, alternate data streams).
- An agent can do more than the session allows: a way around a `deny` rule, the push guard, the kill guard,
  trust gating of project config, or permission modes.
- Work is lost: user files, sessions or uncommitted changes are deleted or overwritten without asking.
- The protocol changes without `cargo xtask rpc-schema` and the web types following it.

Rules for the review:

- A claim about behaviour needs a `path:line` as evidence; say what you inferred without reading.
- If a bug is part of a pattern, say so and name the other places, so every case gets fixed.
- Windows, Linux and macOS all ship: check paths built by joining strings, `\` vs `/`, long paths, and
  process handling per platform.
- Skip `Cargo.lock`, `bun.lock`, generated files (`docs/rpc.schema.json`, `web/src/lib/protocol/rpc.ts`,
  `crates/azazel-ai/src/providers/generated.rs`, the catalogue) and what clippy, fmt and docs-check already
  catch.
- Style and naming are Nits. Report five at most.
- One round: on a re-review, look only at what changed since the last one.
