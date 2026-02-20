# Testing

This workspace is safety-critical: tests focus on deterministic request framing, flow ordering, and error handling, using scripted transports instead of real vehicles.

## Why There Are Mock Tests

Flashing is safety-critical and hardware-dependent. Automated tests must be:
- deterministic (no timing flakiness, no dependency on a specific vehicle being present)
- safe (no risk of erasing/writing a real ECU during CI)
- runnable in CI (no hardware required)

For that reason, most tests use `apex-test-utils::MockTransport` to simulate the ECU/adapter boundary and assert exact request bytes and sequence ordering.

If you want tests that talk to real hardware, use the HIL tests below.

## Run

```bash
# Default (safe) test suite: unit + integration tests for the whole workspace.
cargo test

# Compile and run feature-gated code paths too.
# This still uses mocks only, but it ensures gated modules stay buildable and tested.
cargo test --all-features

# Targeted runs
cargo test -p apex-flash
cargo test -p apex-backup
cargo test -p apex-uds
cargo test -p apex-metrics
```

## Feature-Gated Tests

Some modules are intentionally not part of the default (safe) flashing surface. Their tests are compiled/run only when the matching Cargo features are enabled.

```bash
# Bootloader write tests (high-risk surface; mock-only tests)
cargo test -p apex-flash --features dangerous-bootloader-write

# Unlock/re-lock style operations (high-risk surface; includes bootloader write)
cargo test -p apex-flash --features dangerous-unlock-ops

# Serial/K+DCAN transport implementation (may require serial deps on your host)
cargo test -p apex-adapter --features serial
```

## Hardware-In-The-Loop (HIL) Tests (No Mocks)

This repo also includes **hardware smoke tests** that talk to a real ECU via a real adapter.

Important constraints:
- These tests are `#[ignore]` and do not run unless you explicitly request ignored tests.
- They are designed to be **read-only** (diagnostics + upload/reads) and should not perform flash/erase/write.
- You must provide the serial port path via environment variable(s).

Run:

```bash
# Requires the adapter + vehicle/bench setup to be connected and responding.
# Example serial port: /dev/ttyUSB0 (Linux) or COM3 (Windows)
APEX_HIL_PORT=/dev/ttyUSB0 \
APEX_HIL_ENGINE_FAMILY=B58 \
cargo test -p apex-adapter --features serial -- --ignored

# Optional: assert VIN exactly
APEX_HIL_PORT=/dev/ttyUSB0 \
APEX_HIL_ENGINE_FAMILY=B58 \
APEX_HIL_EXPECT_VIN=WBAxxxxxxxxxxxxxx \
cargo test -p apex-adapter --features serial -- --ignored
```

### ENET / HSFZ (TCP)

Ignored smoke tests also exist for ENET/HSFZ (read-only):

```bash
APEX_HIL_ENET_ADDR=169.254.1.1 \
APEX_HIL_ENET_DST=0x10 \
APEX_HIL_ENGINE_FAMILY=B58 \
cargo test -p apex-adapter -- --ignored
```

Optional overrides:

- `APEX_HIL_ENET_PORT` (default: `6801`)
- `APEX_HIL_ENET_SRC` (default: `0xF4`)

## Test Types

- Unit tests: live next to the code (`#[cfg(test)] mod tests`) and validate small building blocks.
- Integration tests: live under `crates/*/tests/` and validate multi-step flows and cross-crate behavior.
- Mocked protocol tests: use `apex-test-utils::MockTransport` to script responses and assert the exact request bytes sent.

## Test Map (Where Each Feature Is Exercised)

### Protocol / Transport

- ISO-TP frame encode/decode: `crates/apex-adapter/src/isotp.rs`
- FTDI transport stub contract (no `serial` feature): `crates/apex-adapter/tests/ftdi_stub.rs`
- WiFi transport stub contract: `crates/apex-adapter/tests/wifi_stub.rs`

### UDS (ISO 14229)

- Request framing and parsing (session control, security access, download/upload, DIDs, DTC, routines, reset, tester present):
  - `crates/apex-uds/src/lib.rs`

### Flashing

- Normal flashing flows (map/full) with strict request-order parity tests (mock transport):
  - `crates/apex-flash/tests/flash_integration.rs`
- Bootloader read/validate (safe inspection) and feature-gated bootloader writes:
  - `crates/apex-flash/tests/bootloader_integration.rs`
- Feature-gated unlock/re-lock style operations (separate surface, runtime acknowledgement gate):
  - `crates/apex-flash/tests/restricted_ops_integration.rs`

### Backup / Restore

- Backup and restore-to-stock flows:
  - `crates/apex-backup/tests/backup_integration.rs`

### Monitoring / Logging / DTC

- DTC read/clear and adaptations reset: `crates/apex-metrics/src/dtc_service.rs`
- Logging session state machine + polling + decoding + CSV export:
  - `crates/apex-metrics/tests/logging_integration.rs`

### Tune Format

- Raw BIN parsing, APEX container format, CRC-32, VIN extraction/validation, signature stubs:
  - `crates/apex-tune-format/src/lib.rs`

## Test Coverage Summary (v0.9.4)

556 tests passing, 0 failures, 0 warnings. Breakdown by crate:

| Crate | Tests | Focus |
|-------|-------|-------|
| apex-uds | ~120 | UDS service framing, SID/DID/block counter validation, NRC handling |
| apex-flash | ~100 | Flash pipeline, write plans, bootloader ops, option conflicts |
| apex-adapter | ~80 | ISO-TP encode/decode, HSFZ framing, DLC validation, STmin |
| apex-common | ~80 | ECU types, memory maps, checksums, SGBM, unlock tiers |
| apex-metrics | ~60 | Logging, DTC, channel decoding, CSV export, code history |
| apex-tune-format | ~40 | BIN/APEX parsing, RSA signatures, CRC, VIN extraction |
| apex-backup | ~25 | Backup/restore flows, empty data guard |
| apex-compress | ~20 | NRV2B roundtrip, edge cases, overflow guards |
| apex-ffi | ~15 | FFI lifecycle, JNI return codes |
| apex-xdf | ~10 | XDF parsing, overflow protection |
| apex-test-utils | ~6 | Mock transport contract |

## Adding New Tests

1. Prefer `apex-test-utils::MockTransport` for anything that would normally talk to an ECU.
2. Script ECU responses with `mock.push_ok(...)` / `mock.push_nrc(...)` / `mock.push_error(...)`.
3. Assert request bytes with `mock.requests()` for packet-level correctness.
4. Keep tests deterministic: no sleeps, no wall-clock assertions, no hardware dependencies.
