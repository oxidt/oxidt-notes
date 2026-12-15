# Format, lint and test the core crate, the component sources, the gallery and the demo.
# The demo's tests need the shared Postgres (DATABASE_URL in examples/demo/.env).
check:
    cargo fmt --all --check
    topcoat fmt --check --rustfmt src gallery/src examples/demo/src
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy -p oxidt-notes --all-targets --features webmcp -- -D warnings
    cargo test --workspace
    cargo clippy -p oxidt-notes-core --all-targets --features schemars -- -D warnings
    cargo test -p oxidt-notes-core --features schemars --lib agent
    cd gallery && cargo fmt --check && cargo clippy -- -D warnings
    cd examples/demo && cargo fmt --check && cargo clippy --all-targets -- -D warnings
    # The demo's tests run against the shared Postgres: each gets a fresh database.
    cd examples/demo && (test -f .env || cp .env.example .env) && set -a && . ./.env && set +a && cargo test

# Run the demo in a fresh SQLx database with Bun and agent-browser.
browser:
    cd examples/demo && topcoat asset bundle --out target/browser-assets
    cd examples/demo && set -a && . ./.env && set +a && cargo test browser_controls -- --ignored --nocapture

# Serve the component gallery at https://oxidt-notes.localhost.
gallery:
    cd gallery && portless oxidt-notes topcoat dev

# Serve the demo app at https://oxidt-notes-demo.localhost. Needs the shared Postgres and,
# once: docker exec dev-services-postgres-1 psql -U postgres \
#   -c "create role oxidt_notes login createdb password 'oxidt_notes'" \
#   -c "create database oxidt_notes owner oxidt_notes"
demo:
    cd examples/demo && test -f .env || cp .env.example .env
    cd examples/demo && set -a && . ./.env && set +a && portless oxidt-notes-demo topcoat dev
