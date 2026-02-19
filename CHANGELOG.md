# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.6.0] - 2026-02-19

### Added

- **`apex-compress`** — New crate: UCL NRV2B-99 compression for OBD data transfer.
  MG1/MD1 (TC298/AURIX) ECUs use NRV2B to reduce flash transfer size. Provides
  `compress()` and `decompress()` with level-5 default matching MHD's `libNRVcomp.so`.

- **`apex-xdf`** — New crate: TunerPro XDF file parser. Parses XML-based XDF ROM
  definitions used for calibration table lookup. Extracts table metadata (address,
  size, category, axis definitions) needed by the patch resolver.

- **`apex-ffi`** — New crate: C ABI exports for the full apex library. Provides
  `extern "C"` functions callable from JNI (Android) or any C-compatible FFI:
  - Session lifecycle: `apex_create_session`, `apex_free_session`
  - XDF loading: `apex_load_xdf`
  - ECU identification: `apex_get_ecu_info`, `apex_set_engine_family`
  - Flash options: `apex_get_flash_options`, `apex_apply_flash_options`
  - Adapter connection: `apex_connect_adapter`, `apex_disconnect_adapter`,
    `apex_is_connected`
  - ROM database: `apex_lookup_rom`, `apex_rom_count`
  - NRV2B compression: `apex_compress_nrv2b`, `apex_free_compressed`
  - Error/version: `apex_get_last_error`, `apex_version`, `apex_health_check`
  - JNI bridge (`jni_bridge.rs`): Android JNI entry points for all of the above,
    matching the Kotlin `ApexCoreBridge` class in the mobile app.

- **`apex-common::rom_db`** — Populated with 96 real ROM entries from XDF file
  analysis and MHD v5.18.0 reverse engineering (207-ROM flash address table).
  Cross-verified: every SW version string matches an XDF file/directory 1:1.
  Covers B58 Gen1 (9 ROMs, MG1CS003), B58 Gen2 (45 ROMs, MG1CS024), N55/S55/N13
  (13 ROMs, MEVD17.2), S63 old (2 ROMs, MEVD17.2.8), S63 new (12 ROMs,
  MG1CS201), S58 (11 ROMs, MD1), N54 (4 ROMs, MSD80/MSD81). Added
  `MG1CS024_MEMORY_MAP` constant (28.25 MB flash extent) and `rom!` macro for
  concise entry definitions. `MATCH_ANY` wildcard for HW part number matching.

- **`apex-common::ecu_type`** — Added `supports_compressed_transfer()` method
  to `EcuType`. Returns `true` for MG1 and MD1 (TC298/AURIX ECUs that use
  NRV2B compression during flash transfer).

- **`apex-flash`** — NRV2B compression integration in `flash_ecu`. When the
  ECU type supports compressed transfer, the tune data is compressed before
  `RequestDownload` and `TransferData`. The compression flag (0x01) is passed
  in the DataFormatIdentifier. Reduces transfer time by ~60-80% for MG1/MD1.

- **`apex-flash::checksum_fix`** — New module for Bosch checksum correction
  after option patching. Integrated into the flash pipeline before transfer.

- **`apex-flash::patch`** — Implemented all remaining stubbed flash options
  (12 variants). Every `FlashOption` enum variant now has a real XDF-backed
  resolver:
  - `OscillationFix` — XDF toggle for AFR oscillation cure
  - `NxmOilPressure` — NXM sensor toggle + low-rev limit option
  - `SingleBankFueling` — Off/Config1/Config2 mode selection
  - `TcuLimiterDelete` — TCU torque limiter delete + launch control disable
  - `ShiftBogFix` — WOT shift torque limiter removal
  - `PedalMapping` — Pedal map index selection
  - `ExhaustSetup` — OEM vs aftermarket downpipe configuration
  - `WheelControl` — 4 independent steering wheel button permission toggles
  - `RadioOffDuringMapswitch` — iDrive radio shutoff prevention
  - `MacSolenoid` — 3-port MAC solenoid external boost control
  - `Lpg` — LPG/autogas mode support

- **`apex-tune-format`** — Real RSA PKCS#1 v1.5 + SHA-256 signature
  verification, replacing the previous stub. Uses the `rsa` (0.9) and
  `sha2` (0.10) crates. Verifies OTS (off-the-shelf) tune map signatures
  against vendor public keys. Custom/tuner maps continue to skip verification.
  4 new tests: no-signature, empty-key, valid-signature (generates RSA-2048
  keypair), tampered-data detection.

- **`apex-flash::options`** — Added `ExhaustSetup` enum (Oem/Aftermarket)
  and `PedalMapping` variant to complete the flash option catalogue.

- **Workspace dependencies** — Added `rsa = "0.9"`, `sha2 = "0.10"` (with
  `oid` feature), `apex-compress`, `apex-xdf`, `apex-ffi` to workspace.

### Changed

- **`apex-test-utils`** — Updated `script_successful_flash_for_write`,
  `script_successful_flash_resume_for_write`, and `expected_flash_trace` to
  account for NRV2B compression. Mock responses now calculate `total_blocks`
  from the compressed data size for MG1/MD1 ECUs.

- **`apex-common::rom_db::lookup_by_strings`** — Now supports `MATCH_ANY`
  wildcard for hardware part number. If a ROM entry's `hw_part_number` is
  `MATCH_ANY`, it matches any provided HW string.

### Fixed

- **Flash test failures after compression integration** — 5 tests in
  `apex-flash` failed because mock scripts calculated block counts from
  uncompressed data size. Fixed by computing compressed size in test utilities
  and using that for mock response generation.

## [0.5.0] - 2026-02-18

### Added

- **`apex-common::checksum`** — Complete Bosch ERCOSEK checksum module with:
  - `verify_bosch10_le/be` and `fix_bosch10_le/be` for Bosch10 masked sums
  - `sum32_le/be`, `sum16_le`, `crc32_ieee` algorithms
  - `parse_ercosek()` for MEVD17.2 FADECAFE-delimited checksum extraction
  - `parse_tc298_checksums()` for TC298/AURIX fixed-offset table parsing
  - `extract_cal_start_from_deadbeef()` for cal_start determination
  - `fix_offset_for_external_flash()` for QSPI address correction
  - `ChecksumRecord`, `Tc298ChecksumRecord`, `ErcosekAnalysis`, `Tc298Analysis`
  - Full test coverage (18 unit tests)
- **`docs/BOSCH_CHECKSUMS.md`** — Complete documentation of the Bosch ERCOSEK
  checksum system covering both MEVD17.2 (delimiter-based) and TC298/AURIX
  (fixed-offset) formats, algorithm details, sentinel patterns, and BM3
  implementation architecture.
- **`docs/RESEARCH_STATUS.md`** — Master research status document with 12
  verified items, remaining gaps, verification priorities, and RE artifact index.

### Changed

- **`apex-common::ecu_type`** — Updated MPC5777M documentation: confirmed both
  MPC5777M and TC298 use the same 0x80000000 virtual UDS address model. The
  bootloader maps virtual to physical internally. Added PFlash size difference
  (7.5 MB vs 8 MB).

## [0.4.0] - 2026-02-13

### Added

- **`apex-common::sgbm`** — BMW SGBM (Software Gruppe Block Manager) header
  parser. Scans firmware binaries for Bosch `#DME` and Siemens `REGE` headers
  to detect ECU sub-variant (MG1CS003, MG1CS024, MG1CS201, MEVD17.2.8, etc.).
  Handles all supported engine families (B58, S58, S63, N55/S55, N54).
- **`apex-common::EcuSubVariant`** — Enum for ECU hardware sub-variants with
  processor identification. Maps SGBM header IDs to typed variants and provides
  `from_firmware()` for automatic detection.
- **`apex-common::ecu_type::dids::MEMORY_SEGMENTATION_TABLE`** — DID 0x2501
  constant for runtime memory layout verification.
- **`apex-uds::UdsClient::query_memory_segmentation()`** — Reads the ECU's
  memory segmentation table (DID 0x2501) for runtime map verification.
- **`apex-flash::FlashConfig::stock_backup_firmware`** — Optional field for
  stock backup firmware data. When provided, the flash pipeline performs SGBM
  sub-variant validation before flashing.
- **`apex-flash`** — Pre-flash SGBM sub-variant safety check. Verifies that
  the ECU sub-variant detected in stock firmware matches the resolved ECU type,
  preventing cross-architecture writes (e.g. MG1CS003/MPC5777M vs
  MG1CS024/TC298).
- **`apex-common::rom_db`** — Two old S63 ROM entries (000010CA3B8C01,
  000010CA598C01) mapped to `EcuType::Mevd172` instead of `Mg1`, fixing the
  incorrect default S63→MG1 mapping for pre-F90 M5/M6 vehicles.

### Changed

- **`apex-common::ecu_type`** — All memory map constants now carry
  **UNVERIFIED** warnings. Module-level safety documentation explains the
  verification gap and references external research documents.
- **`apex-common::ecu_type`** — Fixed processor comments: MSD80/81 corrected
  from `MPC5xx` to `TriCore TC1796`, MG1 from `TriCore TC277` to `MPC5777M or
  AURIX TC298 (varies)`, MEVD17.2 corrected from `TriCore` to `TriCore TC1797`,
  MD1 from `TriCore TC277` to `AURIX TC298 (probable)`.

## [0.3.1] - 2026-02-13

### Added

- **`apex-transport`** — `Transport::receive()` method with default
  implementation. Enables standalone response reads (without re-sending
  the request), used by the UDS layer for NRC 0x78 handling. Existing
  transport implementations are unaffected (default returns an error;
  adapters that handle 0x78 internally don't need to override).
- **`apex-uds`** — NRC 0x78 (ResponsePending) handling in
  `UdsClient::send_request`. If a transport does not consume 0x78
  internally, the UDS client polls `transport.receive()` with ISO 14229
  P2\* timeouts (5 s × 100 retries max). Falls back to the original
  behavior (surface as NRC error) if the transport doesn't support
  `receive()`.
- **`apex-flash`** — Flash resume on interrupted writes. When a recovery
  point shows the previous flash reached the Writing phase (erase
  completed) and the tune checksum matches, the erase step is skipped
  and all blocks are re-transferred. Avoids unnecessary erase cycles
  and reduces the window for double-erase brick scenarios.
- **`apex-flash::recovery`** — `can_resume(point, checksum)` helper that
  checks whether a recovery point is eligible for skip-erase resume.
- **`apex-test-utils`** — `MockTransport::receive()` implementation,
  `script_successful_flash_resume()` and
  `script_successful_flash_resume_for_write()` helpers.
- 8 new tests: 3 NRC 0x78 UDS tests, 2 flash resume integration tests,
  5 `can_resume` unit tests (recovery module).

### Fixed

- **Block sequence counter wrap bug** — The TransferData block counter
  used `(i % 255) + 1` which wraps 0xFF → 0x01. ISO 14229 specifies
  the counter wraps 0xFF → 0x00. Fixed to `(i + 1) % 256` in all 6
  locations (flash write, flash verify readback, backup read, bootloader
  read, bootloader write, and 2 test fixtures). Would have caused
  NRC 0x73 (Wrong block sequence counter) on any transfer exceeding
  255 blocks.

### Changed

- `TracedTransport` now forwards `receive()` calls with RX logging.
- Flash option application and checksum computation moved earlier in
  `flash_ecu` (before recovery check) so the checksum is available
  for resume comparison.

## [0.3.0] - 2026-02-12

### Added

- **`apex-common`** — 4 new modules:
  - `ecu_status` — 18 ECU status codes (0x00–0x10, 0x80, Unknown) with
    `is_flashable()` / `is_error()` helpers.
  - `unlock` — Unlock type detection (`None`, `Basic`, `Bench`, `Plus`,
    `Corrupted`, `ThirdPartyCorrupted`, `NotRequired`), `UnlockRequirement`,
    and `unlock_requirement()` per ECU type.
  - `preflash` — 12 pre-flash condition checks (PPC_01–PPC_12) with
    `validate_preflash()`, `failure_summary()`, battery voltage constants.
  - `adaptation` — 12 ECU adaptation types (Idle, Intake, KnockRegulation,
    LambdaRegulation, LambdaSensors, LoadControl, Throttle, BatteryChange,
    LTFT, Octane, RailPressure, VANOS), `AdaptationResetConfig/Result`.

- **`apex-uds`** — 1 new module + 8 new `UdsClient` methods:
  - `coding` module — `CodingData`, `CodingStatus`, coding DIDs.
  - `ecu_reset()` — ECU reset (0x11) with timeout-tolerant handling.
  - `tester_present()` / `tester_present_silent()` — session keepalive.
  - `switch_active_map()` — runtime map switch via RoutineControl.
  - `stop_routine()` / `request_routine_results()` — full routine lifecycle.
  - `read_coding()` / `write_coding()` — ECU coding read/write.

- **`apex-flash`** — 3 new modules + major `flash_ecu` overhaul:
  - `bootloader` — `read_bootloader()`, `validate_bootloader()`,
    `BootloaderPhase`, `PatchResult` (bootloader *writes* are feature-gated).
  - `dangerous` — feature-gated unlock/re-lock/bootloader-adjacent ops surface
    (`dangerous-unlock-ops`) with explicit runtime acknowledgement gate.
  - `recovery` — `save_recovery_point()`, `load_recovery_point()`,
    `clear_recovery_point()`, `has_recovery_point()`, `is_interrupted()`.
  - `stock` — `generate_stock_bin()`, `generate_stock_apex()` for creating
    clean stock BIN files from ECU backups.
  - `flash_ecu()` now includes: erase step before write, block-level retry
    with configurable `max_retries`, optional ECU reset after flash, write
    mode selection (`WriteType`), and force SW version override.

- **`apex-metrics`** — 1 new module + 2 rewrites:
  - `channel_import` — `import_preset()`, `validate_preset_rom()`,
    `import_user_channels()`, `ChannelPreset` for loading custom channels
    and tuner logging presets.
  - `logging` rewritten — `LoggingSession<T>` with start/pause/resume/stop
    state machine, `poll_once()` polling loop, `export_csv()`,
    `decode_raw_integer()`.
  - `dtc_service::reset_adaptations()` now takes `AdaptationResetConfig`
    and writes per-adaptation DIDs with real mock-tested logic.

- **`apex-tune-format`** — RSA signature verification stubs:
  - `RsaSignature`, `SignatureVerifyResult`, `verify_rsa_signature()`.
  - `recalculate_crc()` for post-patch CRC correction.

- **`apex-transport`** — 2 new `ConnectionType` variants:
  - `Enet` for Ethernet-to-OBD (F/G-series direct TCP).
  - `LegacyWifi` for deprecated orange WiFi adapters.

- 84 new tests (240 total, up from 156).

### Changed

- `FlashConfig` extended with `write_type`, `reset_after_flash`,
  `max_retries`, and `force_sw_version` fields.
- `restore_stock()` now uses `WriteType::StockMap`, enables ECU reset,
  and retries up to 3 times.
- Flash erase step is now executed automatically when `erase_required`
  is set in the ECU memory map (previously skipped).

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

- UDS `RequestDownload` (0x34) / `RequestUpload` (0x35) now include the required
  DataFormatIdentifier byte, matching ISO 14229 framing.
- K+DCAN/FTDI adapter ISO-TP receive now sends FlowControl for multi-frame ECU
  responses, and loops past UDS "response pending" (NRC 0x78) where applicable.
- Flash erase routine now temporarily uses an extended timeout to reduce spurious
  timeouts during long erase operations.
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
