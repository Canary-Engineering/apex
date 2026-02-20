# Documentation Index

Primary documentation for this workspace lives in this `docs/` directory.

Reverse engineering notes and external reference material live in the outer `dev/` folder (sibling to `apex/`). The `apex/` repo avoids vendor/tool naming in code and in-repo docs; use the `dev/` notes when you need that context.

## Read This First

- `../README.md`: project overview, quick start, and current capabilities
- `../ARCHITECTURE.md`: crate graph and data-flow overview
- `SAFETY.md`: safety contract and brick-risk guardrails
- `TESTING.md`: unit/integration tests, feature-gated tests, and HIL smoke tests

## Core Protocol Docs

- `TRANSPORT.md`: `Transport` boundary, adapters, and ISO-TP notes
- `UDS.md`: UDS service coverage and exact request/response framing choices

## Feature Docs

- `FLASHING.md`: safe flash flow (`flash_ecu`) and its invariants
- `BACKUP.md`: backup + restore-to-stock flow
- `TUNE_FORMAT.md`: raw BIN vs APEX container, CRC/VIN/signature stubs
- `METRICS.md`: channels, logging, DTC, adaptations, and export formats
- `ERRORS.md`: error taxonomy (`CanaryError`) and recommended handling

## Configuration / Build

- `FEATURE_FLAGS.md`: Cargo features and what they enable
- `LIMITATIONS.md`: known gaps and work not yet implemented

## Reference

- `ADDRESS_MODEL.md`: definitive ECU address model (PFLASH_BASE, UDS logical, XDF offsets)
- `ECU_MEMORY_MAPS.md`: verified memory map reference with evidence
- `BOSCH_CHECKSUMS.md`: Bosch ERCOSEK checksum system documentation
- `RESEARCH_STATUS.md`: master RE status with 12 verified items and remaining gaps
- `ROADMAP.md`: honest assessment of where the project stands

## Version History

- See `../CHANGELOG.md` for full release notes
- v0.9.4: 5-round security audit with ~85 fixes (556 tests, 0 warnings)
