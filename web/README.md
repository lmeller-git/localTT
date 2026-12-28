# localtt web

The browser client for local-tt: a Leptos 0.8 CSR app built with Trunk. It is a
nested Cargo workspace and depends only on `localtt-protocol` and `localtt-core`.

With the feature `builder` it is the character builder, which needs no server: then it
also contains `localtt-engine` and `localtt-adapter`, and `src/builder/` answers the
requests inside the page (`ARCH-50`).

`just builder-build` builds it as one HTML file in `web/dist-page`, packed by
`examples/single_file.rs` (`ARCH-51`).

## Prerequisites

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
cargo install wasm-bindgen-cli --version 0.2.129 --locked
# A Firefox/geckodriver pair for the headless WASM test.
```

`wasm-bindgen-cli` must match the `wasm-bindgen` version in `Cargo.lock`; Trunk
downloads the matching CLI for `trunk serve` automatically. The headless test
runs through `wasm-bindgen-test-runner` and Firefox, configured by
`web/.cargo/config.toml`.

## Build and serve

```sh
trunk build
localtt serve --web-dir web/dist
```

The shell is served at `/`; `/api/v1/*` and `/ws` still require the bearer token
printed by the server. `--web-dir` is optional, so the server can run API-only.

## Tests

```sh
just web-test
just e2e
just ui-shot
```

Native tests cover the pure command, formatting and URL helpers. The headless
WASM tests mount the login shell and cover the auth, session-reset and roster
helpers, and run the rules and the PDF code inside the page. `just test` runs both layers with
the rest of the workspace. The browser E2E and UI snapshot suites need Firefox
and `geckodriver`, rebuild the assets, and write artifacts under `target/`. See
[`docs/testing.md`](../docs/testing.md) for the journeys, selectors and report
locations.
