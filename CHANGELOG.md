# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-02-11

### Added

- `apex-test-utils` crate with `MockTransport`, test fixtures, and progress helpers.
- Comprehensive test suites across all 8 crates (120+ new unit and integration tests).
- Full flash options catalogue: 46 calibration options including burble/pop,
  vmax removal, flex-fuel, cold-start, launch control, multi-map switching,
  steering-wheel controls, and OTS map stages.
- Multi-map support: per-family slot counts, map-switching via UDS RoutineControl,
  steering wheel button integration, and serde-roundtrip coverage.
- Tune format enhancements: raw BIN validation with CRC-32 checksums, VIN
  extraction, APEX container format, and write-type definitions (Full, Long, Map,
  StockMap, StockEraseUnlock, StockKeepUnlock).
- ECU type registry with full memory maps, sector layouts, CAN IDs, routine IDs,
  DID tables, and diagnostic protocol metadata for all supported families.
- Key derivation for security access across all engine families.
- Backup checksum upgraded to IEEE 802.3 CRC-32 (was naive additive sum).
- ISO-TP framing: multi-frame encode/decode roundtrip, flow control, and
  error-path tests for the K+DCAN adapter layer.
- DTC service: read-all, clear-all, and reset-adaptations stubs with mock tests.
- Data-logging export formats: CSV and `.canarylog` legacy format.
- CI enhancements: MSRV enforcement (Rust 1.75), `rustsec/audit-check` for
  security advisories, and `cargo-deny` for license/ban/source policy.
- `deny.toml` configuration for dependency governance.

### Changed

- Removed all third-party product references from source code and comments.
- Replaced legacy log file extension with `.canarylog`.
- Clippy: removed identity bit-mask operations in key derivation.
- Clippy: replaced `&[opt.clone()]` with `std::slice::from_ref(opt)` in patch pipeline.
- Rustdoc: escaped square-bracket literals in DTC doc comments to prevent
  broken intra-doc link warnings.

### Fixed

- Backup checksum now uses CRC-32 instead of a wrapping byte-sum, matching
  the tune-format validation expectations.
- UDS test module now uses `crate::` paths instead of absolute crate names.

## [0.1.0] - 2026-02-11

### Added

- Initial workspace structure with 8 crates.
- `apex-common`: ECU identifiers, engine families, error enums, progress reporting.
- `apex-transport`: Async `Transport` trait for adapter abstraction.
- `apex-uds`: UDS protocol layer with session, security access, data, transfer, and DTC modules.
- `apex-adapter`: Scaffold implementations for WiFi and FTDI/KDCAN adapters.
- `apex-flash`: Flash orchestration with safety checks, options, and session state.
- `apex-backup`: ECU backup and restore-to-stock operations.
- `apex-metrics`: Monitoring channels, logging, DTC service, CSV and legacy log export.
- `apex-tune-format`: Tune file parser and validator with basic size validation.
- Project documentation: README, ARCHITECTURE, CONTRIBUTING, CHANGELOG.
- Apache-2.0 license.
- GitHub Actions CI: fmt, clippy, test, doc.
- Cursor rules for Rust standards and project conventions.
