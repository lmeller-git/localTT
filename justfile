rules := "crates/localtt-adapter/data/srd2014"
mcp_url := "http://127.0.0.1:8787/mcp"

default:
    @just --list

# The free rules for tests and the builder page, built when they are missing or
# older than the converter. They are not part of the repository.
content:
    @[ -f {{rules}}/index.json ] && [ -z "$(find crates/localtt-adapter/src/reference -newer {{rules}}/index.json -print -quit)" ] || just content-build

content-build:
    cargo run --locked -p localtt-server --bin localtt -- packs build srd2014 --data target/content --out crates/localtt-adapter/data

# Delete whatever is built or downloaded, as if the repository was just cloned. Files that
# git does not know stay, and so do the packs and campaigns in the data directory.
clean:
    #!/usr/bin/env bash
    set -euo pipefail
    # Worktrees in target go first. Git refuses when one has changes, and then nothing else goes.
    trees=$(git worktree list --porcelain | sed -n 's/^worktree //p')
    while read -r tree; do
        case $tree in "$(pwd -P)"/target/*) git worktree remove "$tree" ;; esac
    done <<< "$trees"
    # The second f is for clones of other repositories in target.
    git clean -ffdXq -- target web crates
    rest=$(git status --short --ignored)
    [ -z "$rest" ] || printf 'These are yours and stay:\n%s\n' "$rest"

# Delete the data directory: every campaign, its backups and files, and all packs. Asks first.
clean-data:
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob
    dir="{{data_directory()}}/localtt"
    if [ ! -d "$dir" ]; then
        echo "There is no $dir."
        exit
    fi
    for lock in "$dir"/campaigns/*.lock; do
        if command -v flock > /dev/null && ! flock --nonblock "$lock" true; then
            echo "A server has ${lock%.lock} open. Stop it first." >&2
            exit 1
        fi
    done
    echo "This deletes $dir for good:"
    du -sh "$dir"/*
    echo "Nothing can bring these back:"
    printf '  %s\n' "$dir"/campaigns/*.sqlite "$dir"/reference/pack.*
    read -rp 'Type "delete" to go on: ' answer
    if [ "$answer" != delete ]; then
        echo "Nothing was deleted."
        exit 1
    fi
    rm -rf "$dir"

test-rs: content
    cargo test --locked --all-features --all-targets
    cargo test --locked --all-features --doc
    cargo test --locked --no-default-features --all-targets
    cargo test --locked --no-default-features --doc
    # Miri cannot execute rusqlite's SQLite FFI, so it covers the pure crates
    # only; add a new pure crate to this -p list when one lands.
    # Dont realy need miri for now
    # cargo +nightly miri test --locked --all-features -p localtt-core -p localtt-engine
    # Loom models the pure concurrency primitives. The server's axum/tokio-net
    # stack does not build under cfg loom, so keep this gate to the pure crates.
    LOOM_MAX_PREEMPTIONS=2 RUSTFLAGS="--cfg loom" cargo test --locked --lib --all-features --release -p localtt-core -p localtt-engine
    RUSTFLAGS="--cfg shuttle" cargo test --locked --lib --all-features

web-build:
    cd web && trunk build --release

# The character builder as one HTML file, and that file in a tarball.
builder-build: content
    cd web && trunk build --release --features builder --dist dist-builder
    cd web && cargo run --locked --example single_file -- dist-builder dist-page/index.html
    cp web/dist-page/index.html web/dist-page/localtt-character-builder.html
    tar --owner=0 --group=0 --numeric-owner -czf web/dist-page/localtt-character-builder.tar.gz -C web/dist-page localtt-character-builder.html
    rm web/dist-page/localtt-character-builder.html

web-test: content
    cd web && cargo test --locked --all-targets
    cd web && cargo test --locked --all-targets --features builder
    cd web && WASM_BINDGEN_USE_BROWSER=1 WASM_BINDGEN_TEST_TIMEOUT=120 cargo test --locked --target wasm32-unknown-unknown --lib
    cd web && WASM_BINDGEN_USE_BROWSER=1 WASM_BINDGEN_TEST_TIMEOUT=120 cargo test --locked --target wasm32-unknown-unknown --features builder --lib --test rules

web-serve: web-build content
    cargo run -p localtt-server --bin localtt -- serve --web-dir web/dist --lan

# Opens a page; with `--cli --method tools/call --tool-name look` it prints instead.
# Try the tools of a server that runs with `--mcp`, as the seat whose token is in LOCALTT_TOKEN.
[positional-arguments]
mcp-inspect *args:
    @npx -y @modelcontextprotocol/inspector@2 "$@" --server-url {{mcp_url}} --transport http \
        --header "Authorization: Bearer ${LOCALTT_TOKEN:?set it to the token of a seat}"

e2e: web-build builder-build
    cargo test --locked -p localtt-integration --test browser_e2e -- --ignored --nocapture --test-threads=4

ui-shot: web-build content
    cargo test --locked -p localtt-integration --test ui_snapshots -- --ignored --nocapture --test-threads=1

# Write the golden party bundle for the current schema version.
campaign-fixture: content
    cargo test --locked -p localtt-integration --test campaign_fixtures -- --ignored

lint-rs: content
    cargo +nightly fmt --all -- --check
    cd web && cargo +nightly fmt --all -- --check
    cargo clippy --all-targets --all-features -- -D warnings
    cd web && cargo clippy --all-targets -- -D warnings
    cd web && cargo clippy --all-targets --features builder -- -D warnings
    cd web && cargo clippy --all-targets --target wasm32-unknown-unknown -- -D warnings
    cd web && cargo clippy --all-targets --target wasm32-unknown-unknown --features builder -- -D warnings

check-rs: content
    cargo doc --workspace --no-deps
    cargo hack --feature-powerset check
    cd web && cargo check --all-targets
    cd web && cargo check --all-targets --features builder
    cd web && cargo check --all-targets --target wasm32-unknown-unknown
    cd web && cargo check --all-targets --target wasm32-unknown-unknown --features builder

fmt:
    cargo +nightly fmt --all
    cd web && cargo +nightly fmt --all

test: test-rs web-test

lint: lint-rs

check: check-rs

bench:
    cargo bench --all-features

