# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### MapSwitchBase generator

- **apex-flash**: `mapswitch_gen` — `MapSwitchRecipe::learn` records which
  units of the MHD+ region are copies of stock tables and which are literal
  defaults (from one stock + template pair, XDF boundaries via `xdf_spans`);
  `generate` rebuilds the region from any stock image of the same ROM, so map
  slots start from the car's own (possibly tuned) Map 1. Recipes serialize to
  JSON.
- **tests**: `apex-flash/tests/real_mapswitch_gen.rs` — reproduces the 440i
  `_mapswitch.bin` exactly; cross-variant generation from the EU reference
  pair differs only in burble slot tables (older MHD template).

### MG1CS003 (MPC5777M) real-dump layout and SGBM CRC-32

From a real 440i MHD full backup (ROM `00003076501D02`) and the
`BMW-XDFs/B58gen1` reference bins.

- **apex-common**: `MG1CS003_MPC5777M_MEMORY_MAP` — 7.5 MB, DST calibration at
  `0x680000..0x780000`. `EcuSubVariant::Mg1cs003.memory_map()` and the six
  Gen1 ROMs with reference bins (`00003076501103`, `00003076501D02`,
  `000030765A3C06`, `00003081501102`, `00003081501D04`, `00007972000705`) now
  use it instead of the MHD-table `MG1_MEMORY_MAP` (`0x910000`, cal `0x130000`).
- **apex-common**: SGBM block CRC-32 — `sgbm_block_crc`,
  `verify_sgbm_block_crcs`, `fix_sgbm_block_crc`.
- **apex-flash**: `flash_ecu` recomputes the DST SGBM CRC for MG1CS003 and
  rejects the flash if the calibration has no SGBM header. Previously no
  checksum was corrected on these ECUs (warning only).
- **docs**: MHD+ limp codeword is `0x7105F4` on B58 Gen1 (was `0x7E85F4`);
  MapSwitchBase fills the whole `0x710000..0x719FFF` region.
- **tests**: dump-based tests in `apex-common/tests/real_mg1cs003_dump.rs` and
  `apex-flash/tests/real_mg1cs003_flash.rs` (skip when dumps are absent;
  `APEX_MHD_BACKUP_DIR`, `APEX_B58GEN1_DIR`).

## [0.9.4] - 2026-02-20

### Mobile FFI Integration — Full apex-mobile support

Added 20+ FFI exports and JNI bindings to complete the apex-mobile integration.
Previously, many operations (DTC, backup, flash, options, adaptations) were
exposed in the TypeScript API but had no native implementation.

#### New FFI exports (`apex-ffi`)

- **DME / DTC**: `apex_read_dme_info`, `apex_read_dtcs`, `apex_clear_dtcs`
- **Adaptations**: `apex_reset_adaptation`, `apex_reset_all_adaptations`
- **Backup / Flash**: `apex_create_backup`, `apex_flash_to_stock`, `apex_start_flash`
- **Option descriptors**: `apex_get_option_descriptors`, `apex_get_options_by_category`
- **Validation**: `apex_validate_flash_options`, `apex_check_pre_flash_conditions`, `apex_get_pre_flash_warnings`
- **Vehicles**: `apex_get_supported_vehicles`
- **Logging** (stub): `apex_get_available_channels`, `apex_start_logging`, `apex_stop_logging`, `apex_export_log`
- **Write type**: `apex_detect_write_type_by_size` — tune-size-only variant for mobile

#### Session state

- `SessionInner` now stores `last_backup_path` for `flash_to_stock` (restore uses last backup from session).

#### ROM lookup

- `apex_lookup_rom` JSON response now includes `cal_start` from the memory map.

#### JNI

- All new functions have matching `Java_expo_modules_apexcore_ApexCoreBridge_native*` bindings.

### Security Audit — 5-round comprehensive hardening (~85 fixes)

A systematic multi-round security and correctness audit identified and resolved
issues across all 12 crates. Each round consisted of parallel automated audits
(3-4 specialist agents per round), followed by fixes, compilation verification,
and full test suite validation. Final state: 556 tests, 0 failures, 0 warnings.

#### Critical fixes

- **ISO-TP sequence number wrapping** (`apex-adapter/ftdi.rs`): Replaced incorrect
  `(seq % 15) + 1` with `(seq + 1) & 0x0F` in both send and receive paths. The old
  formula never produced 0x00, violating ISO 15765-2 which specifies 0x0F → 0x00 wrap.
  Would have caused NRC 0x73 on transfers exceeding 15 consecutive frames.
- **ISO-TP first frame length guard** (`apex-adapter/isotp.rs`): Added guard rejecting
  payloads > 4095 bytes to prevent silent overflow of the 12-bit PCI length field.
- **ISO-TP unbounded reassembly** (`apex-adapter/ftdi.rs`): `read_isotp_pdu` now
  validates `total_len <= 4095` and enforces a 30-second aggregate deadline on the
  reassembly loop, preventing indefinite blocking by a malicious/malfunctioning ECU.
- **HSFZ stream desynchronization** (`apex-adapter/enet.rs`, `wifi.rs`): Four error
  paths in `read_frame` that consumed the length header but failed on the body now
  mark the connection as broken before returning. Previously, subsequent reads would
  interpret mid-frame bytes as new frame headers — potentially causing the flash layer
  to misinterpret garbage as a successful transfer acknowledgment.
- **JNI panic return codes** (`apex-ffi/jni_bridge.rs`): Six JNI functions that use
  0=success/-1=error convention were returning 0 (success) on panic via `jni_catch!`.
  Changed to `-1` so Kotlin callers correctly detect the failure. Most dangerous case:
  `nativeApplyFlashOptions` would have told the app that calibration patches were
  successfully applied when they weren't — leading to an ECU flash with unpatched data.
- **Empty backup guard** (`apex-backup/lib.rs`): `restore_stock` now rejects empty
  backup data before entering the flash pipeline.
- **Compression roundtrip verification** (`apex-flash/lib.rs`): After NRV2B
  compression, the data is decompressed and compared against the original. Mismatch
  or decompression failure aborts the flash with a clear error.

#### High fixes

- **UDS response SID validation**: Added response service ID checks to 12 UDS
  methods: `transfer_data_write` (0x76), `enter_session` (0x50 + sub-function echo),
  `write_data_by_identifier` (0x6E), `read_dtc_information` (0x59),
  `start_routine`/`stop_routine`/`request_routine_results` (0x71),
  `request_transfer_exit` (0x77), `clear_diagnostic_information` (0x54),
  `tester_present` (0x7E), `io_return_control` (0x6F).
- **TransferData block counter validation**: Both `transfer_data_write` and
  `transfer_data_read` now verify the response echoes the sent block counter.
  Prevents silently accepting data from the wrong block during flash/backup.
- **SecurityAccess validation**: Added sub-function echo checks for both seed
  (resp[1] == seed_sub) and key (resp[1] == key_sub) responses. Added key response
  SID 0x67 validation. Added zero-seed detection (ECU already unlocked — skip key
  derivation).
- **DID echo validation**: `read_data_by_identifier` now verifies the echoed DID
  matches the requested DID. `write_memory` validates the echoed address.
- **`ecu_reset` session tracking**: Now only resets `current_session` to Default on
  success or timeout, not on NRC errors (which mean the ECU did NOT reset).
- **NRC 0x21 (BusyRepeatRequest) retry**: `send_request` retries up to 3 times with
  100ms delays. If the final retry returns NRC 0x78 (ResponsePending), it correctly
  delegates to `poll_pending_response`.
- **NRC 0x78 pending retry limit**: Added `MAX_PENDING_RETRIES = 200` to the
  ResponsePending loop to prevent infinite waiting.
- **Flash overflow protection**: All address arithmetic in the flash pipeline
  (`flash_ecu`, `write_plan_for`, `detect_write_type`, `bootloader`, `backup`)
  now uses `checked_add`/`checked_sub` instead of plain `+`/`-`. Prevents silent
  u32 wrap in PFLASH address computation.
- **Checksum endianness parameter**: `fix_checksums` now accepts `big_endian: bool`
  instead of deriving it from `EcuType`, allowing correct checksum handling for
  ECU sub-variants with different processor architectures.
- **TC298 checksum algorithm detection**: Replaced catch-all `else { Bosch10 }` with
  explicit match on known type bytes (`TC298_TYPE_CRC32`, `TC298_TYPE_BOSCH10`).
  Unknown types now emit `tracing::warn!` instead of silently defaulting.
- **Bosch10 correction pointer boundary**: Changed validation from
  `correction_ptr >= to` to `correction_ptr + 4 > to`, ensuring the full 4-byte
  correction word is within the summed range. Previous check allowed straddling,
  producing an incorrect checksum that the ECU would reject.
- **`determine_cal_start` returns Result**: Replaced `.expect()` with
  `.ok_or_else()` — no more panics if a memory map lacks a Calibration sector.
- **`with_cal_start` runtime bounds checks**: Replaced `debug_assert!` with runtime
  checks returning `Option::None`. Uses `checked_add` for flash extent and validates
  against ALL non-Calibration sectors (not just bootloader).
- **HSFZ payload size validation**: `build_frame` now returns `Result` and rejects
  payloads exceeding `MAX_HSFZ_LEN`, preventing silent length truncation.
- **Atomic recovery file writes**: Recovery points now write to a `.tmp` file first,
  then atomically rename. Corrupt recovery JSON is treated as "no recovery point"
  with a warning, rather than blocking future flashes.
- **Seed/key `.unwrap()` elimination**: All three `seed.try_into().unwrap()` calls
  in key derivation replaced with `map_err` returning descriptive errors.
- **DTC 24-bit range check**: `clear_diagnostic_information` now rejects
  `group_of_dtc > 0xFF_FFFF`.
- **`parse_transfer_max_block_len` guard**: Rejects `len_bytes` exceeding
  `size_of::<usize>()`.

#### Medium fixes

- **FFI panic safety**: `jni_catch!` macro wraps all 30 JNI `extern "system"`
  functions, catching panics before they cross the JNI boundary (UB).
- **FFI adapter RAII**: `AdapterGuard` struct with `Drop` implementation
  automatically restores the UDS adapter into the session, preventing permanent
  adapter loss if a panic occurs between take and restore.
- **Per-thread error storage**: `LAST_ERROR` changed from `Mutex<Option<String>>`
  to `thread_local!` with `RefCell`, eliminating cross-thread error clobbering in
  multi-threaded JNI environments.
- **`to_cstring` NUL handling**: Interior NUL bytes now return `null_mut()` with
  a diagnostic error instead of `unwrap_or_default()`.
- **Connected flag atomics**: All three adapters (`enet`, `wifi`, `ftdi`) changed
  `connected: bool` to `AtomicBool` for interior mutability in `send_receive(&self)`.
  All `Ordering::Relaxed` upgraded to `Acquire`/`Release` for cross-thread visibility.
  I/O errors now clear the connected flag. `send_receive`/`send` check
  `is_connected()` at entry for fast-fail.
- **TCP connect timeout**: WiFi and ENET adapters now use a 5-second connect timeout
  instead of the OS default (~75s).
- **FlowControl Wait limit**: ISO-TP sender rejects after 1000 FC Wait frames.
- **HSFZ NRC 0x78 deadline**: Per-frame timeout in the reassembly loop is now
  capped by `deadline.checked_duration_since(now)`, preventing timeout amplification.
- **Retry backoff**: 200ms delay between TransferData write retries.
- **Option conflict validation**: `check_option_conflicts` rejects
  BoostPerGear+TorquePerGear (shared table) and Burble(Hard)+StartupRoar (shared
  Codeword Sound table).
- **`enter_session` 2-byte minimum**: Rejects 1-byte responses that lack the
  sub-function echo.
- **`read_memory` size=0 rejection**: Prevents sending invalid 0-byte read requests.
- **`write_active_map_slot`/`switch_active_map` slot=0 rejection**: Prevents
  sending invalid 0 slot to the ECU.
- **`read_memory` length validation**: Response data length must match requested size.
- **`write_memory` minimum response**: Rejects responses < 2 bytes.
- **MapSwitchBase range guard**: `apply_mapswitch_base_force` rejects
  `region_start > region_end` instead of panicking.
- **DLC validation**: `read_can_frame` and `unpack_kdcan_frame` reject DLC=0 and
  DLC>8. Invalid DLC returns `ConnectionLost` to mark the serial stream as broken.
- **STmin reserved range**: ISO-TP `stmin_to_duration` treats reserved values
  (0x80–0xF0, 0xFA–0xFF) as 127ms (ISO 15765-2 §6.5.5.5), not 0ms.
- **Canarylog length guard**: `serialize_canarylog` validates channel_id <= 255
  bytes and sample count <= u32::MAX before casting.
- **DTC count cap**: `dtc_entries.len()` uses `u16::try_from().unwrap_or(u16::MAX)`
  instead of truncating cast.
- **APEX container overflow**: `build_apex_tune` asserts calibration data fits u32.
  `parse_tune_apex`/`validate_tune` use u64 arithmetic for bounds checks.
- **XDF overflow protection**: `data_size_bytes` uses `checked_mul` and ceiling
  division `(bits + 7) / 8` for element sizes.
- **NRV2B overflow guards**: Match-length loop uses `saturating_mul`/`saturating_add`.
  Output-length check uses subtraction form to prevent usize wrap on 32-bit.
- **CSV export escaping**: Channel IDs and units are escaped per RFC 4180.
- **Trace write warnings**: Trace log write failures emit `tracing::warn!` instead
  of being silently discarded.
- **`BootloaderVersion::as_int()` returns Option**: Prevents u32 overflow for
  large version components.
- **`rpm_for_selection` saturating_mul**: Prevents u16 overflow.
- **MD1/MD1CP002 SGBM patterns**: Added to `extract_known_ecu_pattern`.
- **`uds_address` wrapping_add**: Made overflow behavior explicit; added
  `checked_uds_address()` alternative.
- **Unbounded logging cap**: `LoggingSession.samples` capped at 500K entries with
  oldest-entry eviction.
- **`fill_table` default arm**: Now writes exactly `bytes_per` bytes for
  non-standard XDF element sizes.
- **`occurrence_count` saturating_add**: Prevents u32 wrap in DTC history.
- **`decode_raw_integer` 8-byte cap**: Prevents silent data loss for channels
  with length > 8.
- **Live adjust slot range**: `wrapping_add(1)` replaced with bounded check
  defaulting to 1 for out-of-range ECU values.
- **CommonDid DID corrections**: `SoftwareVersion` fixed 0xF195→0xF189,
  `CalibrationId` fixed 0xF197→0xF194.
- **`with_cal_start` full sector validation**: Now checks ALL non-Calibration
  sectors for overlap, not just bootloader.
- **`find_block_boundary` saturating_mul**: Prevents theoretical usize overflow.
- **`battery_charger_recommended`**: Now returns true for StockEraseUnlock and
  StockKeepUnlock write types.
- **`determine_cal_start` PFLASH wrapping_add**: Made overflow behavior explicit.
- **Disconnect error logging**: `apex_destroy_session` logs disconnect failures
  instead of silently ignoring them.
- **Empty string guards in JNI**: `nativeLoadXdf` and `nativeApplyFlashOptions`
  reject empty path/options arguments with descriptive errors.

#### Other

- Removed unused `ProgressCallback` type alias from FFI.
- `ParseDtcError` now implements `Display` and `Error`.
- Placeholder RAM addresses changed from 0x00000000 to 0xFFFFFFFF.
- Updated `docs/ADDRESS_MODEL.md` with checksum endianness documentation.
- Added `tracing` dependency to `apex-transport` for trace write warnings.
- Added `tracing` dependency to `apex-common` for TC298 checksum warnings.
- Mock transport scripts updated with correct incrementing block counters
  for both write and read operations (aligned with new UDS validation).
- 4 new unit tests: `with_cal_start_rejects_out_of_range`,
  `with_cal_start_rejects_bootloader_overlap`, and 2 DTC display tests.

## [0.9.3] - 2026-02-20

### Fixed

- **Corrected bootloader marker scan offsets** based on MG Flasher v478 APK reverse engineering (11 stock bootloader binaries analyzed):
  - Removed `0x200`, `0x3F0`, `0x400` from `MARKER_SCAN_OFFSETS` — these contain active segment descriptor table data in stock bootloaders and are NOT valid marker locations.
  - Added `0x1E0`, `0x020`, `0x2F0` as verified-safe offsets (zeroed across all 11 stock binaries).
  - Primary scan list is now: `0x1F0`, `0x1E0`, `0x100`, `0x020`, `0x2F0`.
- **FFI safety (CRITICAL)**: All 32 `extern "C"` functions wrapped in `catch_unwind` to prevent panics from unwinding across the C ABI boundary (undefined behavior).
- **FFI session aliasing (CRITICAL)**: `ApexSession` internals moved behind `Mutex<SessionInner>` to prevent undefined behavior from concurrent `&mut` access through raw pointers.
- **JNI calibration data loss (CRITICAL)**: `nativeApplyFlashOptions` now writes modified calibration bytes back to the Java byte array via `set_byte_array_region`. Previously, patched data was silently dropped.
- **RSA false positive risk**: RSA patch detection now requires the full 10-byte context pattern (`da 0e e9 ff` preamble + instruction) instead of the generic 6-byte pattern that could match padding/data.
- **Marker scan false positives**: Full-sector fallback scan capped at `MG1_BOOTLOADER_BINARY_SIZE` (229 KB) to prevent scanning program code beyond the actual bootloader binary.
- **LAST_ERROR mutex poisoning**: Both `set_error()` and `apex_get_last_error()` now recover from poisoned mutexes instead of silently dropping errors.
- **`BootloaderVersion` ordering**: Replaced `as_int()` packing (overflow for large components) with direct tuple comparison.
- **`calibration_sector()` fragility**: Now matches by name (`"Calibration"`) instead of first unprotected sector.
- **Duplicate `PFLASH_BASE`**: Consolidated to single definition in `ecu_type`; `checksum` now imports it.

### Added

- RSA verification routine patch detection in `detect_unlock()`:
  - Uses full 10-byte `RSA_STOCK_CONTEXT` / `RSA_PATCHED_CONTEXT` patterns (with `da 0e e9 ff` preamble).
  - Reports `UnlockTool::ThirdParty` if RSA is patched but no tool marker is present.
  - Annotated as Gen 2 Aurix/TriCore specific (different instruction encoding on Gen 1 MPC5777M).
- `MG1_BOOTLOADER_BINARY_SIZE` constant (`0x37EE0` = 229,088 bytes), verified from MG Flasher stock binaries.
- `MG1CS024_MEMORY_MAP` (28.25 MB flash extent) for B58 Gen2 sub-variant.
- `EcuSubVariant::memory_map()` — sub-variant-aware memory map dispatch (more precise than `EcuType::memory_map()`).
- `EcuSubVariant::Md1` for S58 ECU sub-variant identification.
- `BootloaderInfo::classification_uncertain` flag for unknown BTLD versions.
- KWP2000 protocol guard in `read_bootloader` / `write_bootloader` (UDS-only operations).
- JNI wrappers for `apex_identify_bootloader` and `apex_detect_unlock`.
- `docs/ECU_MEMORY_MAPS.md` — comprehensive memory map reference with full verification evidence.

### Removed

- Dead `BootloaderOp` enum (defined but never used).

## [0.9.2] - 2026-02-20

### Added

- Bootloader identification and security wave classification (`apex-common::btld`):
  - `BootloaderVersion`, `BootloaderInfo`, `SecurityWave` (Wave1/2/3), `Mg1Generation` (Gen1Spc/Gen2Aurix), `BtldSecurityLevel` (Low/High).
  - `parse_btld_version()` / `parse_boot_ctrl_version()` parsers for DID 0xF180 response strings.
  - `identify_bootloader()` entry point that classifies BTLD against a database of 22 known bootloader versions.
  - `unlock_requirement_for_wave()` maps security wave to unlock requirement.
  - Boot control version threshold detection for Wave 3 (Gen 1: >= v03.00.81, Gen 2: >= v04.00.03).
- Multi-tool bootloader unlock signature detection (`apex-flash::bootloader`):
  - `UnlockTool` enum: `MhdBasic`, `MhdPlus { version }`, `Bm3`, `Bench`, `Unlock1769`, `ThirdParty`.
  - `UnlockDetection` struct with status, tool identification, and description.
  - `detect_unlock()` scans verified marker zone offsets plus full-sector fallback.
  - Detects MHD+ (with version extraction), MHD basic, BM3, 1769, erased flash, and virgin ECU states.
- `EcuIdStrings::bootloader_info()` convenience method for direct BTLD classification from UDS identify results.
- FFI: `apex_identify_bootloader()` and `apex_detect_unlock()` C ABI functions.

### Changed

- `check_unlock_status()` now uses the enhanced multi-offset, multi-tool detection (backwards compatible).

## [0.9.1] - 2026-02-20

### Added

- Firmware-version-aware MG1 unlock tiers (`Mg1UnlockTier`: Early / Mid / Late) based on production date and i-step software version.
- `unlock_requirement_for_firmware()` for precise MG1CS003 unlock detection (early Gen 1 B58 ECUs need no unlock at all).
- `mg1_tier_from_istep()` and `mg1_tier_from_production_date()` helper functions for tier determination.
- `UnlockType::can_flash_with_requirement()` and `UnlockType::needs_unlock_for_requirement()` for requirement-aware unlock checks.

### Changed

- `unlock_requirement(EcuType)` now documents itself as the conservative worst-case default for MG1.
- `EcuType::Mg1` doc comment updated to reflect the three-tier unlock reality.
- `EcuType::requires_bench_unlock()` doc updated to note it is conservative; points to `unlock_requirement_for_firmware` for precise results.

## [0.9.0] - 2026-02-19

### Added

- JNI bridge for 12 new FFI functions: `switchMap`, `detectWriteType`, `readLiveState`, `executeMenuAction`, `applyFlashOptions`, `menuEnter`, `menuNextPage`, `menuSelectUp`, `menuSelectDown`, `menuConfirm`, `menuCelPattern`, `menuRpmForSelection`.
- Flash option metadata system (`apex-flash::option_meta`): `FlashOptionDescriptor` with `ControlType` enum (Toggle, Slider, RadioGroup, IntegerInput, PerGearArray, Compound), category grouping, transmission/engine filters, and `available_options()` / `options_by_category()` query functions.
- Flash option validation (`validate_option()`, `validate_all_options()`) with `TuneContext` and `FlashOptionConflict` types.
- MHD+/BM3 OBD unlock signature detection in `check_unlock_status()` (`bootloader.rs`).
- `SingleBankMode::Config2N54` variant for N54 single-turbo conversions.
- Injector resolver implementation in `PatchResolver` (toggle + default scalar write).
- KWP2000 protocol types and session definitions (`apex-uds::kwp2000`).
- Memory access UDS services: ReadMemoryByAddress (0x23), WriteMemoryByAddress (0x3D) (`apex-uds::memory`).
- InputOutputControlByIdentifier (0x2F) for actuator overrides (`apex-uds::io_control`).
- Vehicle database with supported BMW models/chassis/engines (`apex-common::vehicle_db`).
- Antilag activation sequences per platform (`apex-common::antilag`).
- MHD+ steering wheel menu state machine (`apex-common::menu`).
- DTC history tracking with persistent storage (`apex-metrics::code_history`).

## [0.8.0] - 2026-02-19

### Added

- Post-flash orchestration: coding save/restore, DTC clear, session management (`apex-flash::post_flash`).
- Connection verification before flash (`verify_connection()`).
- Battery voltage read via DID 0xDD5C (`UdsClient::read_battery_voltage()`).
- Flash counter read via DID 0x2504 (`UdsClient::read_flash_counter()`).
- OBD readiness monitor query via DID 0xF40B (`UdsClient::read_obd_readiness()`).
- Factory SW version read (DID 0xF188) in `EcuIdStrings`.
- `DmeInfo` aggregate struct for all diagnostic reads (`apex-metrics::dtc_service`).
- Live adjustments executor (`apex-uds::live_adjust` module).
- `LiveAdjustAddressMap` for configurable ECU RAM addresses.
- App-triggered map switching via FFI (`apex_switch_map`).
- `ChannelReadMethod` — support for RAM address channels alongside DID channels.
- Gauge alert thresholds with min/max evaluation (`AlertThresholds`).
- Auto-logging trigger on pedal threshold (`MonitorConfig::auto_start_pedal_threshold`).
- Unit conversion system: PSI/BAR/kPa, °C/°F, km/h/mph (`apex-metrics::units`).
- Peak hold tracking: min/max per channel per session (`MonitorConfig::peak_hold_ms`).
- `.canarylog` binary export format.
- Per-slot burble overrides (`SlotBurbleOverride`).
- Per-slot power reduction (`PowerReductionPerSlot`).
- HPFP type selection (XDI, Dorch, Nostrum).
- Throttle sensitivity custom slider (`ThrottleLagMode::Custom`).
- Completed burble resolver (duration, speed, RPM fields).
- Completed FlexFuel resolver (max ethanol, blend maps).
- Completed LaunchRpm resolver (all fields).
- KnockCEL configuration table patching (4 threshold tables).
- MultiMap composition (`compose_multimap()`) in `apex-flash::multimap_compose`.
- Vehicle compatibility database with 14+ BMW vehicles (`apex-common::vehicle_db`).
- Antilag activation reference per platform (`apex-common::antilag`).
- DTC code history with persistent storage (`apex-metrics::code_history`).
- Write type auto-detection (`detect_write_type()`) in `apex-flash`.
- Pre-flash warnings with battery charger recommendation (`pre_flash_warnings()`).
- KWP2000 protocol stub for N54 (`apex-uds::kwp2000`).
- `OBDUnlockStatus` and `BootloaderOp` types in `apex-flash::bootloader`.
- `check_unlock_status()` placeholder for bootloader unlock detection.

### Fixed

- `ApexSession` now stores the connected adapter (was being dropped immediately).
- FFI functions can now execute real UDS operations via stored adapter.

## [0.7.1] - 2026-02-19

### Added

- RAM address placeholder guard: `read_memory` and `write_memory` now reject address `0x00000000` to prevent accidental writes to the ECU interrupt vector table.
- Response SID validation on `read_memory` (0x63) and `write_memory` (0x7D).
- Data length validation on `build_write_memory_request` (rejects empty or >255 byte payloads).
- `apply_mapswitch_base_force()` for updating an existing MapSwitchBase template.
- `switch_map()` unified dispatch method on `UdsClient` — routes to RoutineControl or WriteMemoryByAddress based on the engine family's `MapSwitchMethod`.
- `category` field on `ChannelDefinition` for gauge layout grouping.
- 4 new menu FSM edge-case tests (confirm while inactive, single slot bounds, 2-slot bounds).

### Fixed

- **SAFETY**: FFI null-pointer guards added to all `apex_*` functions that dereference raw pointers.
- **SAFETY**: Mutex poison recovery in `set_error` and `apex_get_last_error` — no longer panics.
- Removed broken `ExhaustFlapSport` option (wrote boolean to temperature table).
- Unified `ExhaustFlapMode` — removed duplicate enum from `apex-flash::options`, now uses `apex-common::menu::ExhaustFlapMode` everywhere (`Stock` renamed to `Oem`).
- `MapSlot` documented as 1-based (matching actual usage across the codebase).
- Off-by-one fix in `write_active_map_slot` — now converts 1-based slot to 0-based before writing.
- `apex_menu_enter` reads `map_slot_count` from session's engine family instead of hardcoding 4.
- `"TCU Declared Torque Limiter Delete"` renamed to `"TCU TQ Limit Override"` (real B58 Gen1 XDF name). Removed non-existent `"Disable TCU Launch Control"` lookup.
- `resolve_knock_desensitize` `bytes_per` guard added (`.max(1)` prevents zero-size writes).
- Documented 8 XDF table lookups not present in B58 Gen1 (may exist on other platforms).
- Documented `AftermarketInjectors` as a known stub (no-op resolver).
- Documented KnockCEL configuration tables as not yet implemented.
- Documented `BoostPerGear`/`TorquePerGear` conflict on shared table.
- Documented unused fields in `LaunchRpm`, `BurbleConfig`, `FlexFuelConfig`.
- Documented `apex_connect_adapter` adapter-drop limitation.

## [0.7.0] - 2026-02-19

### Added

- **`apex-common::menu`** module: MHD+ 3-page steering wheel menu system types and pure state machine (`MenuPage`, `MenuState`, `MenuEvent`, `CelBlinkPattern`, `ExhaustFlapMode`).
- **`apex-uds::memory`** module: ReadMemoryByAddress (0x23) and WriteMemoryByAddress (0x3D) for runtime ECU RAM access.
- **`apex-uds::io_control`** module: InputOutputControlByIdentifier (0x2F) for actuator overrides.
- **`apex-flash::mapswitch_base`** module: MapSwitchBase template overlay system for the MHD+ calibration extension region.
- MHD+ monitoring channels: `current_map`, `exhaust_flap_mode`, `ethanol_content`.
- 7 FFI exports for menu system orchestration (`apex_menu_enter`, `apex_menu_next_page`, `apex_menu_select_up`, `apex_menu_select_down`, `apex_menu_confirm`, `apex_menu_cel_pattern`, `apex_menu_rpm_for_selection`).

### Fixed

- **`WheelControlConfig`** table name mismatches: renamed lookups to match real B58 Gen1 XDF tables ("Inhibit Mapswitch Controls", "Inhibit Steering Wheel Cruise Controls", "Inhibit BC Button Controls").
- Fixed inverted boolean semantics in `resolve_wheel_control()` — "allow" fields now correctly write 0x00 (allow) instead of 0x01 (inhibit).
- Removed non-existent `allow_wheel` field from `WheelControlConfig`.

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
