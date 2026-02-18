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
- `ROM_AND_XDF.md`: XDF → ROM DB → flash pipeline data flow
- `BACKUP.md`: backup + restore-to-stock flow
- `TUNE_FORMAT.md`: raw BIN vs APEX container, CRC/VIN/signature stubs
- `METRICS.md`: channels, logging, DTC, adaptations, and export formats
- `ERRORS.md`: error taxonomy (`CanaryError`) and recommended handling

## Configuration / Build

- `FEATURE_FLAGS.md`: Cargo features and what they enable
- `LIMITATIONS.md`: known gaps and work not yet implemented
