# Coding standards (Rust)

Goal: every function has a CRAP score below 6. `CRAP = CC^2 x (1 - coverage)^3 + CC`.

## How to meet the CRAP gate

- At 100% coverage, CRAP equals CC. So CC 5 passes and CC 6 fails.
- A function with no test passes only when CC is 1 (score 2). CC 2 with no test scores 6.0 and fails.
- Aim for CC 4 or less. Test every branch of every function.
- Each `if`, `else if`, `match` arm after the first, `&&`, `||`, `?`, loop and closure with a branch adds to CC. Count them.
- Split a long function into small pure functions. Put the branch logic in a pure function and test it with a table of cases.
- Replace a chain of `if` with a lookup table (a `const` array or a `match` that returns data) when the cases only map input to output.
- Use iterator adaptors (`map`, `filter`, `sum`) for loops that have no special cases.
- Do not hide complexity in macros.

## Structure

- Separate concerns. Parsing, geometry, state, drawing and I/O live in different modules.
- Domain types are `struct` and `enum`. Make illegal states impossible (for example an enum for `MaskFormat`, a newtype for `Millis`).
- Pass dependencies as parameters (traits or closures). No global state, except the one process-global Cactus runtime inside `lens-cactus`.
- Side effects stay at the edges: sockets, threads, files, the engine, the window. Edge functions have CC 1.
- Errors: one `enum` per crate with `thiserror` 2.0.21. No `unwrap`, `expect`, `panic!`. Use `?` and typed errors.
- No `unsafe` in the core crates.

## Dependencies

- Add a dependency only when the issue names it, with its exact version. Prefer `std`.
- Pinned crates: `serde` 1.0.230, `serde_json` 1.0.157, `toml` 1.2.3, `thiserror` 2.0.21, `crossbeam-channel` 0.5.17 (only if `std::sync` is not enough), `image` 0.25.10 (only for tests and `bench`).
- Use `[workspace.dependencies]` in the root `Cargo.toml`. Commit `Cargo.lock`. CI uses `--locked`.

## Tests

- Unit tests sit in the same file under `#[cfg(test)] mod tests`. Integration tests sit in `crates/<name>/tests/`.
- Test names say the behaviour: `parses_bitmap_mask_as_rle`.
- Use table-driven tests for pure functions.
- Fakes sit in a module `fakes` of the crate that owns the trait. They are public so other crates can use them in tests (`#[doc(hidden)]` is fine).
- No sleeps. Inject a clock. Join threads. Use channel timeouts of 5 s.
- Fixtures: `crates/lens-core/tests/data/mirage_raw_outputs.json`. Never add photos or real camera data.

## Style

- `cargo fmt` (`rustfmt.toml`: edition 2024, width 100). Clippy `pedantic` is on and CI runs with `-D warnings`.
- Doc comment on each public item, one short sentence.
- ASD-STE100 in comments and docs.
