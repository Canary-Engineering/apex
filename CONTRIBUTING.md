# Contributing to Canary Apex

## Getting started

```bash
# Clone the repo and enter the workspace root
git clone <repository-url>
cd <repo-directory>

# Build
cargo build

# Test
cargo test

# Generate docs
cargo doc --open
```

## Code style

- **rustfmt**: All code must be formatted with `cargo fmt`. CI enforces this.
- **clippy**: Zero warnings allowed. Run `cargo clippy -- -D warnings` before submitting.
- **Naming**: Follow [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/).
  - `snake_case` for modules, functions, variables.
  - `PascalCase` for types, traits, enums.
  - `SCREAMING_SNAKE_CASE` for constants.
- **Domain terms**: Use consistent names — ECU, ROM, DTC, OTS, tune, map, flash, backup, channel, gauge.

## Documentation requirements

Every **public** item must have a doc comment (`///`):

- **Types/structs**: Explain purpose and when to use.
- **Functions**: Document parameters, return value, errors, and panics.
- **Modules**: One-line summary at the top (`//!`).
- **Unsafe code**: Document safety invariants.

Run `cargo doc --no-deps` and verify no broken links before submitting.

## Testing

- **Unit tests**: Required for parsing, validation, and protocol logic.
- **Integration tests**: Encouraged for multi-crate interactions (e.g., UDS + adapter mock).
- No mandatory coverage percentage, but critical paths must be tested.
- Use `tokio::test` for async tests.

## Submitting changes

1. Fork the repository.
2. Create a feature branch (`git checkout -b feat/my-feature`).
3. Make your changes following the style and documentation guidelines above.
4. Run `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `cargo doc --no-deps`.
5. Commit with a descriptive message.
6. Open a pull request against `main`.

## What belongs here

This repo is **Canary Apex**, the open-source vehicle ECU toolkit:

- Adapter communication protocols
- UDS diagnostic services
- Flash / backup / restore operations
- Monitoring and logging
- Tune format parsing and validation
- Shared types and error definitions

## What does NOT belong here

- Licensing, activation, or entitlement logic
- UI code or mobile app code
- OTS tune catalogs or tune content
- Backend server code
- Secrets, API keys, or credentials

## Versioning

This project follows [semver](https://semver.org/). Breaking changes to the
public API require a major version bump. Document changes in CHANGELOG.md.
