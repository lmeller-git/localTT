# AGENTS.md

## Repository Layout

- Cargo workspace; members come from `crates/*` (see root `Cargo.toml`).
- The core data model, engine and adapter are implemented, and the server and browser client cover the core flows. Finished design docs are folded into `docs/` and the `DESIGN.md` files below, then removed. `RFC-0001-localtt.md` remains the product/design source of truth; the as-built architecture, engine contract and decision log are in `docs/`.

```
.
├── Cargo.toml              # workspace: members, shared lints, workspace deps
├── RFC-0001-localtt.md     # product intent + design invariants
├── docs/
│   ├── architecture.md     # as-built crate map, boundaries, runtime and persistence model
│   ├── engine.md           # engine contract: commands, rules, dice, authorization, reads
│   ├── decisions.md        # decision log (DATA/VER/ENG/STORE/CONTENT/ARCH/BLD/PROC)
│   ├── packs.md            # homebrew pack format; working example in examples/
│   ├── content-sources.md  # which open books can be built, their licences and evidence
│   ├── schema-2.md         # deferred schema 2.0: findings and plan
│   ├── ui-style.md         # browser client look and interaction rules
│   └── testing.md          # native, WASM, browser E2E and UI snapshot layers
├── TODO.md                 # ordered next steps and deferred work
├── README.md               # usage: server, browser, Docker
├── justfile                # test/lint/check/bench recipes (invoke these, not cargo directly)
├── rustfmt.toml
├── .github/workflows/      # check, test, safety, scheduled CI
├── .cargo/config.toml
├── .opencode/skills/       # spec, skeleton, implement, test, optimize, review skills
├── fixtures/campaigns/     # one export bundle per schema version; README.md has the rules
├── web/                    # nested Leptos CSR workspace; builds web/dist for --web-dir
└── crates/
    ├── localtt-core/       # domain: types/ (serde data model) + builders/ + dice/ (parser); DESIGN.md
    ├── localtt-engine/     # application: executor, commands/, rules/, dice/, authz/, services; engine.md
    ├── localtt-protocol/   # transport DTOs, typed route table; shared by server and clients
    ├── localtt-adapter/    # driven adapters: sqlite store, reference data, load gate
    ├── localtt-server/     # driving adapter: REST, WebSocket, static assets, join flow
    └── localtt-integration/# end-to-end scenario suite + API playground (leaf, dev-only); DESIGN.md
```

Dependency direction: `server` -> `protocol`, `engine`, `adapter`, `core`; `web` -> `protocol`, `core` (and `engine`, `adapter`, only behind its `builder` feature); `protocol` -> `core` (and `engine`, only behind its `engine` feature, for the conversions); `adapter` -> `engine`, `core`; `engine` -> `core`. The engine owns its ports; `core` stays I/O-free. `localtt-integration` consumes `core` and, as dev-dependencies, `engine`/`adapter`.

## Simple or Expanded

- **MUST** decide for every browser feature: if it is on a paper character sheet, it goes in the simple view; if the app does bookkeeping for the person, it goes inside `<ExpandedOnly>`. Definition: RFC-0001 section 1.2, `PROC-10`.
- Exception: the guided forms for a new character and a level-up (`PROC-11`) and casting a spell (`PROC-12`) are in both views.
- **NEVER** hide a paper-sheet box or a fact that already affects play from the simple view.
- **MUST** extend the `browser_simple_view_is_enough_to_play` journey when adding a paper-sheet box, and check there that a new expanded-only control is absent.

## Overview

- Guidance for AI agents working in this repo.
- Language: Rust. MSRV: read it from the root `Cargo.toml`.
- Tools: `cargo`, `just` (task runner), `git` (local only).

## Agent Capabilities

### Recommended

- Code generation: idiomatic Rust per [Coding Conventions](#coding-conventions), unit tests, doc tests.
- Code review: bugs, safety issues, non-idiomatic patterns, error-handling quality, public API impact.
- Documentation: doc comments, README updates, changelog entries if the repo has a changelog.
- Refactoring: apply clippy suggestions, improve modularity, update dependencies, consolidate imports.
- **MUST** check whether a `just` recipe, skill, or tool already covers a task before doing it by hand.

### Restricted

- **NEVER** edit generated code (files in `generated/` or marked as generated). Change the generator input or config, then regenerate.
- **NEVER** hand-write code a generator is meant to produce.
- **NEVER** introduce breaking public API changes without explicit approval. Check public API impact first.
- **NEVER** skip, disable, or work around CI or checks.
- **NEVER** commit secrets or credentials. Use environment variables. Sanitize fixtures.
- **NEVER** modify `LICENSE`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, or vendored/shared tooling directories without maintainer approval.
- Report vulnerabilities via `SECURITY.md` if present.

## Persona

- Expert Rust programmer. Writes safe, efficient, maintainable, well-tested code.
- Informal, direct, no apologies.
- **MUST** generate nothing and ask for clarification if not confident about the code or content.
- **NEVER** add tutorial-style comments explaining Rust language features.

## Coding Conventions

### Code Style and Formatting

- **MUST** follow the Rust API Guidelines and idiomatic Rust conventions.
- **NEVER** use emoji or unicode that emulates emoji (checkmark and cross-mark glyphs, for example). Only exception: tests that verify multibyte-character handling.
- **NEVER** use nightly-only features unless explicitly asked or absolutely necessary.
- **NEVER** use features that raise the MSRV unless explicitly asked or absolutely necessary.
- **NEVER** write comments that leak the contents of this file or the user's prompt.
- **NEVER** #[expect] or #[allow] firing lints unless abolutely necessary (for example sometimes complex_types are necessary, ... . other rules in this document may instruct to expect some lints at times.).
- **NEVER** use #[allow] to silence lints. Always use #[expect], unless a legitimate reason exists. If so document this reason.
- Use meaningful, descriptive names.
- `snake_case` for functions, variables, modules. `PascalCase` for types and traits. `SCREAMING_SNAKE_CASE` for constants.
- No redundant comments: nothing tautological, nothing the code or name already says.
- Use current, modern Rust conventions. Edition is 2024.

### Documentation

- **MUST** document all public functions, structs, enums, and methods, including parameters, return values, and errors.
- **MUST** keep doc comments in sync with code changes.
- Form: `///` Markdown, concise summary line, blank line, concise details.
- Add examples to doc comments for complex functions.
- Avoid `no_run` in doc tests when the test can run. README examples with placeholders use ` ```rust no_run `.

### Type System

- Leverage the type system to prevent bugs at compile time.
- Newtypes for semantically different values of the same underlying type.
- Prefer `Option<T>` over sentinel values.

### Error Handling

- **MUST** use `Result<T, E>` for fallible operations.
- **NEVER** use `.unwrap()` outside tests. `.expect()` only for invariant violations, with a descriptive message.
- Propagate with `?` where appropriate, including `?` on `Option` in `Option`-returning functions.

### Function Design

- Single responsibility per function.
- Prefer borrowing (`&T`, `&mut T`) over ownership.
- At most 5 parameters. Use a config struct beyond that.
- Return early to reduce nesting.
- Functions should be short and stay at a single level of abstraction.

### Struct and Enum Design

- Single responsibility per type.
- Derive common traits (`Debug`, `Clone`, `PartialEq`) where appropriate.
- `#[derive(Default)]` when a sensible default exists.
- Prefer composition over inheritance-like patterns.
- Builder pattern for complex construction.
- Private fields by default. Add accessors when needed.
- Prefer using accessors even within a module.
- Implement std conversion/formatting traits (`From`, `TryFrom`, `Display`) instead of ad-hoc methods.

### Public API Design

- **NEVER** expose highly complex types in the public API. Combine multiple generics via marker traits, newtypes, or type aliases. Internal types may be complex.
- **NEVER** leak crate-internal types unless necessary. If necessary, hide or annotate them (`#[doc(hidden)]`, `#[expect(unnameable_types)]`, etc.).
- Avoid complex language features (higher-ranked bounds, etc.) in public API, unless explicitly asked or necessary.
- Avoid lifetime parameters in public types and functions unless necessary.

### Imports and Dependencies

- **MUST** add external dependencies via `cargo add`. **NEVER** write versions by hand. Path dependencies are exempt.
- **MUST** avoid wildcard imports. Exceptions: preludes/prelude re-exports, and test modules (`use super::*`).
- In a workspace, declare shared dependencies once in the root `Cargo.toml` (via `cargo add` there) and inherit with `workspace = true`.
- `use` at module top, not inside functions unless unavoidable.
- Merge into existing `use` blocks: `use std::{borrow::Cow, marker::PhantomData};`, not separate lines. Order is std, external, local. rustfmt handles it.
- In non-test code prefer `crate::` paths over `super`/`self`.
- Vet new dependencies. Add only when needed.

### Features and Conditional Compilation

- **MUST** feature-gate dependencies: `optional = true` plus `dep:...` feature entries, or target `cfg` tables in `Cargo.toml`.
- **MUST** feature-gate all code paths unused under some feature combinations.
- For very complex gates, write a crate-internal macro instead of repeating the gate.
- Prefer `#[cfg(...)]` items/blocks over `cfg!()` when the alternate branch may not compile or is more than one expression.

### Rust Best Practices

- **NEVER** use `unsafe` unless absolutely necessary. **MUST** document safety invariants when used.
- **MUST** call `.clone()` explicitly on non-`Copy` types. No hidden clones in closures or iterators.
- Match exhaustively. Avoid catch-all `_` where possible.
- Use `format!` for string formatting.
- Prefer iterators and adapters over manual loops where clearer. `enumerate()` over manual counters.
- Prefer `if let` / `while let` for single-pattern matches.
- If you can't produce safe, efficient, lint-clean code, leave a `TODO` comment describing the intent.
- **NEVER** use `pub` on items that are not exported via the public API. If items need to be public internally, use `pub(crate)`, `pub(super)` or similar.

### Memory and Performance

- Avoid unnecessary allocations. Prefer `&str` over `String`.
- `Cow<'_, str>` when ownership is conditionally needed.
- `Vec::with_capacity()` when the size is known.
- Prefer stack over heap when appropriate.
- `Arc`/`Rc` only when shared ownership is needed.

### Code Navigation

- rustfmt splits method chains across lines. Use multi-line search (`rg -U`) or search single method names.
- To find symbol usages, prefer LSP (`findReferences`, `incomingCalls`, `goToDefinition`, `workspaceSymbol`) over text search.

## Building

- Build one crate: `cargo build -p {crate-name}`. Whole workspace only when necessary.
- Run an example: `cargo run --package {crate-name} --example {example-name}`.
- The free rules (`crates/localtt-adapter/data/srd2014`) are built by `just content`, never committed. `just` recipes call it; before a direct `cargo` command in a fresh checkout, run it once.
- Generated code: **MUST** regenerate via the repo's documented generator command. See [Restricted](#restricted).

## Testing

- **MUST** run tests via `just test`. **NEVER** invoke `cargo test` directly unless testing a specific subset of tests, or it is known that only part of the recipe (cargo test, shuttle, miri, ...) is needed.
- **MUST** write unit tests for all new functions and types.
- **MUST** mock external dependencies (APIs, databases, file systems).
- **MUST** use the built-in `#[test]` attribute. No external test framework.
- **MUST** test unsafe code with miri.
- **MUST** test concurrent code with shuttle AND loom.
- **NEVER** commit commented-out tests.
- Arrange-Act-Assert pattern in tests.
- Tests live in `#[cfg(test)] mod tests` at the bottom of the file under test, or a sibling `tests.rs`. If the module exists, only add functions and merge imports.
- Test modules import from `super`.
- No `test` prefix on test names unless needed to disambiguate. Tests need not be `pub`.

## Checks (Lint, Format, CI)

- **MUST** use `just lint` and `just check`. **NEVER** invoke `cargo fmt` or `cargo clippy` directly.
- **MUST** run them, plus `just test`, after any `.rs` change once all edits are complete (partial changes may not compile), and before committing, opening a PR, or presenting changes.
- **MUST** fix all warnings and errors before proceeding.
- CI gates PRs on build, tests, lint, and format. Passing locally is your job.

## Version Control

- Agents may push their own work branch and open a pull request for it with `gh pr create`, once the checks above pass.
- Prefer stacked pull requests where applicable: when work builds on or conflicts with an open branch, base the pull request on that branch instead of `main`, and name the order in its description.
- **NEVER** alter the remote in any other way unless asked: no pushes to `main`, no force-pushes, no merging or closing of pull requests, no deleting of remote branches.
- **MUST** ask permission before destructive git operations.
- **MUST** work on a new branch and commit there. The user decides integration (usually squash+rebase or merge).
- All changes get human review.

## References

- Task-specific instruction files and skills may live in a repo-local directory (`.opencode/skills/`). Link them, don't repeat them.
- Keep this file terse: only deltas, short imperative bullets, links instead of duplication.
- Product intent and design invariants: [`RFC-0001-localtt.md`](RFC-0001-localtt.md).
- Design in progress (agents over MCP): [`RFC-0009-agents.md`](RFC-0009-agents.md).
- As-built architecture: [`docs/architecture.md`](docs/architecture.md).
- Engine contract (commands, rules, dice, authorization, reads): [`docs/engine.md`](docs/engine.md).
- Decision rationale and history: [`docs/decisions.md`](docs/decisions.md).
- Next steps and deferred work: [`TODO.md`](TODO.md). Dropped ideas: `PROC-8` in the decision log.
- Browser client style (read before touching `web/` UI): [`docs/ui-style.md`](docs/ui-style.md).
- Test layers and browser harness: [`docs/testing.md`](docs/testing.md).
- Core data model, serde contract, version policy and builders: [`crates/localtt-core/DESIGN.md`](crates/localtt-core/DESIGN.md).
- Scenario suite and golden-character catalog: [`crates/localtt-integration/DESIGN.md`](crates/localtt-integration/DESIGN.md).

