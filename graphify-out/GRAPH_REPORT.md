# Graph Report - apex  (2026-11-24)

## Corpus Check
- cluster-only mode — file stats not available

## Summary
- 2672 nodes · 5936 edges · 125 communities (119 shown, 6 thin omitted)
- Extraction: 95% EXTRACTED · 5% INFERRED · 0% AMBIGUOUS · INFERRED: 303 edges (avg confidence: 0.81)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `99028584`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- jni_bridge.rs
- UdsClient
- apex-common/src/lib.rs
- parser.rs
- keys.rs
- btld.rs
- isotp.rs
- FlashOption
- apex-uds/src/lib.rs
- nrv2b.rs
- apex-flash/src/lib.rs
- option_meta.rs
- kwp2000.rs
- mapswitch_gen.rs
- PatchResolver<'a>
- dtc_service.rs
- TcuFeature
- ecu_type.rs
- with
- units.rs
- MockTransport
- sgbm.rs
- recovery.rs
- AdapterInfo
- preflash.rs
- EngineFamily
- flash_integration.rs
- transport
- EcuStatus
- real_mg1cs003_dump.rs
- rom_db.rs
- CanaryError
- ProgressCallback
- AdapterKind
- bootloader.rs
- TracedTransport<T>
- wifi_stub.rs
- EnetAdapter
- apex-backup/src/lib.rs
- AdaptationType
- unlock.rs
- vehicle_db.rs
- apex-tune-format/src/lib.rs
- UdsClient<T>
- options.rs
- flash_ecu
- LoggingSession<T>
- Kwp2000Client<T>
- WifiAdapter
- channel.rs
- hsfz.rs
- super
- MemorySector
- checksum_fix.rs
- build_apex_tune
- memory.rs
- wifi_read_ecu_id.rs
- UnlockType
- transmission.rs
- logging_integration.rs
- multimap.rs
- export.rs
- EcuSubVariant
- crc32
- EcuId
- code_history.rs
- apex-tcu/src/checksum.rs
- features.rs
- data.rs
- flash.rs
- CalStartSource
- real_mg1cs003_flash.rs
- patch.rs
- channel_import.rs
- io_control.rs
- apex-common
- ecu.rs
- EcuType
- logging.rs
- error.rs
- Mg1UnlockTier
- multimap_compose.rs
- ValidationErrorCode
- Kwp2000Session
- hil_enet_smoke.rs
- hil_smoke.rs
- BootloaderPhase
- duration
- antilag.rs
- FullUnlockAssessment
- UnlockTool
- FlashOptionConflict
- LoggingState
- .new
- SecurityLevel
- BurbleLevel
- .security_access
- transfer.rs
- UnlockRequirement
- RevMatchMode
- SignatureVerifyResult
- validate_tune
- request_download_and_transfer
- ResetType
- mg1_tier_from_istep
- ChecksumKind
- Crc32
- CodingStatus
- full_unlock_assessment
- HpfpType
- SingleBankMode
- routine.rs
- unlock_requirement
- check_unlock_status
- PatchResult
- AntilagMode
- CoolantTargetMode
- FlexFuelEcaType
- RattleFixMode
- ThrottleLagMode
- ShiftSpeed
- ExhaustSetup
- FlashCounterAction
- build-android.sh

## God Nodes (most connected - your core abstractions)
1. `CanaryError` - 291 edges
2. `EngineFamily` - 81 edges
3. `FlashOption` - 75 edges
4. `ffi_catch!` - 52 edges
5. `jni_catch!` - 50 edges
6. `flash_ecu()` - 45 edges
7. `MockTransport` - 44 edges
8. `UdsClient<T>` - 44 edges
9. `test_ecu_id()` - 44 edges
10. `TcuFeature` - 43 edges

## Surprising Connections (you probably didn't know these)
- `read_bootloader_happy_path()` --calls--> `test_ecu_id()`  [INFERRED]
  crates/apex-flash/tests/bootloader_integration.rs → crates/apex-test-utils/src/lib.rs
- `validate_bootloader_returns_crc32_of_read_data()` --calls--> `test_ecu_id()`  [INFERRED]
  crates/apex-flash/tests/bootloader_integration.rs → crates/apex-test-utils/src/lib.rs
- `write_bootloader_happy_path_writes_full_blocks()` --calls--> `test_ecu_id()`  [INFERRED]
  crates/apex-flash/tests/bootloader_integration.rs → crates/apex-test-utils/src/lib.rs
- `write_bootloader_rejects_wrong_size()` --calls--> `test_ecu_id()`  [INFERRED]
  crates/apex-flash/tests/bootloader_integration.rs → crates/apex-test-utils/src/lib.rs
- `ecu_backup_metadata_serde()` --calls--> `test_ecu_id()`  [INFERRED]
  crates/apex-backup/src/lib.rs → crates/apex-test-utils/src/lib.rs

## Import Cycles
- None detected.

## Communities (125 total, 6 thin omitted)

### Community 0 - "jni_bridge.rs"
Cohesion: 0.07
Nodes (109): Java_expo_modules_apexcore_ApexCoreBridge_nativeApplyFlashOptions(), Java_expo_modules_apexcore_ApexCoreBridge_nativeCheckPreFlashConditions(), Java_expo_modules_apexcore_ApexCoreBridge_nativeClearDtcs(), Java_expo_modules_apexcore_ApexCoreBridge_nativeCompressNrv2b(), Java_expo_modules_apexcore_ApexCoreBridge_nativeConnectAdapter(), Java_expo_modules_apexcore_ApexCoreBridge_nativeCreateBackup(), Java_expo_modules_apexcore_ApexCoreBridge_nativeCreateSession(), Java_expo_modules_apexcore_ApexCoreBridge_nativeDetectUnlock() (+101 more)

### Community 1 - "UdsClient"
Cohesion: 0.05
Nodes (68): cel_pattern_for_page(), cel_pattern_matches_page_number(), CelBlinkPattern, clamp_selection_down(), clamp_selection_up(), confirm_deactivates_menu(), confirm_while_inactive_is_noop(), default_selection_for_page() (+60 more)

### Community 2 - "apex-common/src/lib.rs"
Cohesion: 0.05
Nodes (64): bosch10_be_fix_applies_correction(), bosch10_be_verify_valid(), ChecksumAlgorithm, Bosch10, Crc32, Sum16, Sum32, Unknown (+56 more)

### Community 3 - "parser.rs"
Cohesion: 0.07
Nodes (45): xdf_spans(), car(), Fixture, fixture(), IMAGE_LEN, learned_from_car_reproduces_mhd_mapswitch_exactly(), learned_from_eu_reference_generates_car_mapswitch(), read() (+37 more)

### Community 4 - "keys.rs"
Cohesion: 0.05
Nodes (40): btld_major_bytes_of(), btld_major_id_of(), crc32_key_derivation_all_families(), crc32_style_deterministic(), crc32_style_key(), Crc32KeyDerivation, CRC_POLY, decode_hex() (+32 more)

### Community 5 - "btld.rs"
Cohesion: 0.06
Nodes (44): BootloaderInfo, BootloaderVersion, BtldSecurityLevel, High, Low, generation_from_hw_id(), identify_bootloader(), identify_gen1_high_security() (+36 more)

### Community 6 - "isotp.rs"
Cohesion: 0.07
Nodes (36): CAN_ID_REQUEST, CAN_ID_RESPONSE, FTDI_PRODUCT_ID_ALT, FTDI_PRODUCT_ID_STANDARD, FTDI_VENDOR_ID, FtdiAdapter, MAX_PENDING_RETRIES, consecutive_frame_encode() (+28 more)

### Community 7 - "FlashOption"
Cohesion: 0.04
Nodes (49): FlashOption, ActiveMapSlot, AdvO2Kit, AftermarketIgnitionCoils, AftermarketInjectors, Aggro, Air2WaterCooling, BoostPerGear (+41 more)

### Community 8 - "apex-uds/src/lib.rs"
Cohesion: 0.08
Nodes (36): assume_unlocked_absent_seed_succeeds(), assume_unlocked_nonzero_seed_errors_as_locked(), assume_unlocked_zero_seed_succeeds_and_sends_no_key(), clear_dtc_information(), DEFAULT_TIMEOUT, describe_nrc(), ecu_reset_timeout_is_treated_as_success(), enter_session_extended() (+28 more)

### Community 9 - "nrv2b.rs"
Cohesion: 0.09
Nodes (34): compress(), decompress(), BitReader, BitReader<'a>, BitWriter, code_eof(), code_match(), code_prefix_ss11() (+26 more)

### Community 10 - "apex-flash/src/lib.rs"
Cohesion: 0.08
Nodes (40): battery_charger_recommended(), charger_not_recommended_for_map_writes(), charger_recommended_for_full_and_long(), charger_recommended_for_stock_unlock_writes(), detect_write_type(), detect_write_type_b58_full(), detect_write_type_b58_map(), detect_write_type_b58_unknown() (+32 more)

### Community 11 - "option_meta.rs"
Cohesion: 0.07
Nodes (42): all_descriptors_have_non_empty_fields(), all_descriptors_have_unique_ids(), all_option_descriptors(), available_options(), categories_are_ordered(), compound_fields_are_non_empty(), ControlType, Compound (+34 more)

### Community 12 - "kwp2000.rs"
Cohesion: 0.04
Nodes (38): BUSY_REPEAT_REQUEST, CAL_SIZE, CAL_START, CLEAR_DTC, CONDITIONS_NOT_CORRECT, DEFAULT_TIMEOUT, ECU_RESET, EXCEEDED_ATTEMPTS (+30 more)

### Community 13 - "mapswitch_gen.rs"
Cohesion: 0.10
Nodes (37): apply_mapswitch_base(), apply_mapswitch_base_force(), apply_to_stock_region(), B58_GEN1_REGION_END, B58_GEN1_REGION_START, detects_non_stock_region(), detects_stock_region(), error_on_small_cal() (+29 more)

### Community 15 - "dtc_service.rs"
Cohesion: 0.07
Nodes (28): adaptation_did(), clear_all_dtcs(), CLEAR_ALL_DTCS_GROUP, clear_all_dtcs_success(), DmeInfo, dtc_entry_from_dtc(), DtcEntry, read_all_dtcs() (+20 more)

### Community 16 - "TcuFeature"
Cohesion: 0.05
Nodes (41): TcuFeature, AdaptationReset, .ALL, AlterShiftmaps, BrakeShifting, CoastingMode, CustomCreep, CustomCruiseControl (+33 more)

### Community 17 - "ecu_type.rs"
Cohesion: 0.05
Nodes (22): BATTERY_VOLTAGE, BOOT_SW_ID, CHECK_PROGRAMMING_DEPENDENCIES, CHECK_PROGRAMMING_INTEGRITY, determine_cal_start_fallback_to_default(), determine_cal_start_from_deadbeef(), DIAG_REQUEST, DIAG_RESPONSE_DME (+14 more)

### Community 18 - "with"
Cohesion: 0.07
Nodes (36): name, runs-on, steps, name, runs-on, steps, name, runs-on (+28 more)

### Community 19 - "units.rs"
Cohesion: 0.08
Nodes (31): convert_pressure(), convert_speed(), convert_temperature(), EPSILON, KMH_PER_MPH, KPA_PER_BAR, pressure_bar_to_kpa(), pressure_bar_to_psi() (+23 more)

### Community 20 - "MockTransport"
Cohesion: 0.13
Nodes (14): e2e_trace_parity_full_flow(), e2e_trace_parity_map_flow(), e2e_trace_parity_stock_keep_unlock_with_reset(), expected_flash_trace(), expected_write_size(), MockState, MockTransport, script_security_access() (+6 more)

### Community 21 - "sgbm.rs"
Cohesion: 0.11
Nodes (30): dedup_blocks(), detect_ecu_subvariant(), detect_subvariant_convenience(), empty_firmware_returns_unknown(), extract_ascii_string(), extract_ecu_id_from_bosch(), extract_ecu_pattern_mevd172(), extract_ecu_pattern_mevd1728() (+22 more)

### Community 22 - "recovery.rs"
Cohesion: 0.11
Nodes (30): can_resume(), can_resume_accepts_verifying_phase(), can_resume_rejects_erasing_phase(), can_resume_rejects_mismatched_checksum(), can_resume_rejects_setup_phase(), can_resume_writing_phase_matching_checksum(), clear_recovery_point(), clear_recovery_point_removes_file() (+22 more)

### Community 23 - "AdapterInfo"
Cohesion: 0.07
Nodes (7): AdapterInfo, ConnectionType, Enet, LegacyWifi, Usb, Wifi, Transport

### Community 24 - "preflash.rs"
Cohesion: 0.09
Nodes (27): ALL_CONDITION_IDS, all_default_conditions_are_unmet(), default_conditions(), default_conditions_count(), MIN_BATTERY_VOLTAGE, PreFlashCheckResult, PreFlashCondition, PreFlashConditionId (+19 more)

### Community 25 - "EngineFamily"
Cohesion: 0.09
Nodes (24): Args, CliProgress, default_platform(), main(), parse_args(), parse_family(), Scope, Cal (+16 more)

### Community 26 - "flash_integration.rs"
Cohesion: 0.08
Nodes (11): backup_checksum_uses_crc32(), e2e_backup_all_families(), run_dangerous_op(), read_bootloader_happy_path(), validate_bootloader_returns_crc32_of_read_data(), write_bootloader_happy_path_writes_full_blocks(), write_bootloader_rejects_wrong_size(), dangerous_op_happy_path_sends_expected_sequence() (+3 more)

### Community 27 - "transport"
Cohesion: 0.10
Nodes (15): DANGEROUS_ACK_PHRASE, DangerousConfig, DangerousOp, InstallBootloader, RelockDme, UnlockDme, DangerousResult, validate_dangerous_config() (+7 more)

### Community 28 - "EcuStatus"
Cohesion: 0.07
Nodes (23): byte_roundtrip_known(), EcuStatus, BootloaderActive, Busy, DefaultSession, DownloadActive, EraseActive, ExtendedSession (+15 more)

### Community 29 - "real_mg1cs003_dump.rs"
Cohesion: 0.14
Nodes (24): build_sgbm_image(), fix_sgbm_block_crc(), sgbm_block_chain_and_fix(), sgbm_block_crc(), sgbm_block_fix_on_calibration_only_buffer(), sgbm_block_rejects_non_sgbm_data(), SgbmBlockCrc, verify_sgbm_block_crcs() (+16 more)

### Community 30 - "rom_db.rs"
Cohesion: 0.13
Nodes (27): EcuMemoryMap, MD1_MEMORY_MAP, MEVD172_MEMORY_MAP, MG1_MEMORY_MAP, MG1CS024_MEMORY_MAP, MSD80_MEMORY_MAP, MSD81_MEMORY_MAP, b58_gen1_found() (+19 more)

### Community 31 - "CanaryError"
Cohesion: 0.09
Nodes (19): CanaryError, AdapterNotFound, BackupReadFailed, ChannelNotAvailable, ChecksumMismatch, ConnectionLost, FlashInterrupted, FlashWriteRejected (+11 more)

### Community 32 - "ProgressCallback"
Cohesion: 0.10
Nodes (16): ProgressCallback, ProgressEvent, ProgressPhase, Complete, Connecting, Erasing, Failed, Reading (+8 more)

### Community 33 - "AdapterKind"
Cohesion: 0.12
Nodes (8): AdapterGuard, AdapterGuard<'a>, AdapterKind, Enet, Ftdi, Wifi, delegate_transport!, SessionInner

### Community 34 - "bootloader.rs"
Cohesion: 0.10
Nodes (21): detect_1769_at_0x100(), detect_bm3_at_0x1e0(), detect_erased_flash(), detect_marker_at_non_standard_offset(), detect_mhd_basic_at_0x1f0(), detect_mhd_plus_at_0x1f0(), detect_rsa_patch_without_marker(), detect_unknown_pattern() (+13 more)

### Community 35 - "TracedTransport<T>"
Cohesion: 0.15
Nodes (3): DummyTransport, traced_transport_records_tx_rx(), TracedTransport<T>

### Community 36 - "wifi_stub.rs"
Cohesion: 0.11
Nodes (8): build_hsfz_frame(), enet_send_receive_handles_uds_response_pending(), enet_send_receive_ignores_echo_and_returns_message(), read_hsfz_frame(), build_hsfz_frame(), read_hsfz_frame(), wifi_send_receive_handles_uds_response_pending(), wifi_send_receive_ignores_echo_and_returns_message()

### Community 37 - "EnetAdapter"
Cohesion: 0.11
Nodes (8): is_plausible_vin(), main(), parse_hex_u8(), try_read_did(), DEFAULT_TARGET_ADDR, DEFAULT_TESTER_ADDR, ENET_DEFAULT_PORT, EnetAdapter

### Community 38 - "apex-backup/src/lib.rs"
Cohesion: 0.13
Nodes (17): BackupScope, Calibration, FullFlash, create_backup(), create_backup_happy_path_b58(), create_backup_happy_path_n55(), create_backup_nrc_error_propagates(), create_full_backup() (+9 more)

### Community 39 - "AdaptationType"
Cohesion: 0.09
Nodes (17): AdaptationResetConfig, AdaptationResetResult, AdaptationType, .ALL, BatteryChange, Idle, Intake, KnockRegulation (+9 more)

### Community 40 - "unlock.rs"
Cohesion: 0.13
Nodes (15): early_mg1_no_unlock_needed_basic_allowed(), ISTEP_CUTOFF_LATE, ISTEP_CUTOFF_MID, late_mg1_bench_required_basic_insufficient(), mevd172_via_firmware_fn_delegates(), mg1cs003_early_no_unlock_needed(), mg1cs003_late_bench_unlock(), mg1cs003_mid_obd_unlock() (+7 more)

### Community 41 - "vehicle_db.rs"
Cohesion: 0.13
Nodes (18): all_vehicles_have_valid_years(), b58_vehicles_present(), ChassisGeneration, ESeries, FSeries, GSeries, is_chassis_supported(), is_chassis_supported_known() (+10 more)

### Community 42 - "apex-tune-format/src/lib.rs"
Cohesion: 0.13
Nodes (19): CRC32_TABLE, extract_vin(), extract_vin_at_end_of_buffer(), extract_vin_invalid_chars(), extract_vin_out_of_bounds(), extract_vin_valid(), FORMAT_VERSION, HEADER_SIZE (+11 more)

### Community 43 - "UdsClient<T>"
Cohesion: 0.14
Nodes (5): CodingData, read_coding_returns_not_present_on_out_of_range_nrc(), start_routine(), transport_access(), UdsClient<T>

### Community 44 - "options.rs"
Cohesion: 0.15
Nodes (17): check_option_conflicts(), Antilag, FlexFuel, tune_context_default_is_clean(), TuneContext, validate_all_options(), validate_all_returns_indexed_conflicts(), validate_bef_compatible_options() (+9 more)

### Community 45 - "flash_ecu"
Cohesion: 0.24
Nodes (22): e2e_backup_then_restore_b58(), flash_ecu(), flash_happy_path_b58(), flash_happy_path_n54(), flash_happy_path_n55(), flash_happy_path_s58(), flash_no_resume_when_checksum_differs(), flash_nrc_during_session_enter() (+14 more)

### Community 46 - "LoggingSession<T>"
Cohesion: 0.13
Nodes (5): DataSample, MonitorConfig, GaugeAlert, LoggingSession, LoggingSession<T>

### Community 47 - "Kwp2000Client<T>"
Cohesion: 0.23
Nodes (5): describe_nrc(), is_nrc(), Kwp2000Client<T>, transfer_data_increments_block_counter(), transfer_data_rejects_counter_mismatch()

### Community 48 - "WifiAdapter"
Cohesion: 0.14
Nodes (4): DEFAULT_TARGET_ADDR, DEFAULT_TESTER_ADDR, WIFI_DEFAULT_PORT, WifiAdapter

### Community 49 - "channel.rs"
Cohesion: 0.12
Nodes (15): AlertThresholds, ChannelCategory, Advanced, Fuel, MhdPlus, Performance, Safety, Temperature (+7 more)

### Community 50 - "hsfz.rs"
Cohesion: 0.20
Nodes (11): build_hsfz_frame(), hsfz_connect(), hsfz_send(), hsfz_send_receive(), HSFZ_TYPE_ECHO, HSFZ_TYPE_ERROR, HSFZ_TYPE_MESSAGE, MAX_HSFZ_LEN (+3 more)

### Community 52 - "MemorySector"
Cohesion: 0.13
Nodes (11): MD1_SECTORS, MemorySector, MEVD172_SECTORS, mg1_memory_map_is_consistent(), MG1_SECTORS, MG1CS003_MPC5777M_SECTORS, MG1CS024_SECTORS, MSD80_SECTORS (+3 more)

### Community 53 - "checksum_fix.rs"
Cohesion: 0.16
Nodes (18): bosch10_fix_applies_correction(), bosch10_fix_noop_when_already_valid(), bosch10_fix_with_mask(), bosch10_verify_invalid(), bosch10_verify_valid(), fix_bosch10_le(), FLAGS_CALIBRATION, pflash_to_offset() (+10 more)

### Community 54 - "build_apex_tune"
Cohesion: 0.14
Nodes (19): apex_roundtrip_all_families(), build_apex_tune(), build_apex_tune_header_layout(), detect_format(), detect_format_apex_returns_some(), detect_format_raw_returns_none(), detect_format_short_returns_none(), parse_apex_format_roundtrip() (+11 more)

### Community 55 - "memory.rs"
Cohesion: 0.15
Nodes (17): ADDR_LEN_FORMAT_1B_4B, ADDR_LEN_FORMAT_2B_4B, address_encoding(), build_read_memory_request(), build_write_memory_request(), encode_address_4b(), PLACEHOLDER_ADDRESS, RAM_ACTIVE_MAP_SLOT (+9 more)

### Community 56 - "wifi_read_ecu_id.rs"
Cohesion: 0.18
Nodes (11): main(), probe_tcp(), usage(), asciiish(), format_bytes(), is_plausible_vin(), main(), parse_u8_hex() (+3 more)

### Community 57 - "UnlockType"
Cohesion: 0.14
Nodes (8): UnlockType, Basic, Bench, Corrupted, None, NotRequired, Plus, ThirdPartyCorrupted

### Community 58 - "transmission.rs"
Cohesion: 0.15
Nodes (13): classify_family(), decode_ascii(), decode_ascii_handles_binary(), DID_HW_NUMBER, DID_SW_NUMBER, DID_VIN, identify_vgs(), identify_vgs_reads_hw_and_sw() (+5 more)

### Community 59 - "logging_integration.rs"
Cohesion: 0.28
Nodes (12): check_alerts_empty_when_in_range(), check_alerts_fires_on_exceed(), check_alerts_fires_on_under_min(), export_csv_includes_samples(), make_channel(), make_channel_with_alert(), make_config(), peak_values_tracked_across_polls() (+4 more)

### Community 60 - "multimap.rs"
Cohesion: 0.20
Nodes (14): all_families_have_multimap(), b58_has_4_slots(), b58_has_multimap(), MapSlot, MapSwitchMethod, CalibrationOffset, UdsRoutine, Unknown (+6 more)

### Community 61 - "export.rs"
Cohesion: 0.14
Nodes (9): canarylog_header(), CANARYLOG_MAGIC, canarylog_roundtrip_single_sample(), CANARYLOG_VERSION, ExportFormat, CanaryLog, Csv, LegacyLog (+1 more)

### Community 62 - "EcuSubVariant"
Cohesion: 0.14
Nodes (10): all_ecu_types_have_memory_maps(), EcuSubVariant, Md1, Mevd172, Mevd1728, Mg1cs003, Mg1cs024, Mg1cs201 (+2 more)

### Community 63 - "crc32"
Cohesion: 0.16
Nodes (15): crc32(), crc32_different_data_different_checksum(), crc32_empty(), crc32_known_value(), parse_tune_raw(), parse_tune_raw_b58(), parse_tune_raw_n54(), parse_tune_raw_n55() (+7 more)

### Community 64 - "EcuId"
Cohesion: 0.27
Nodes (11): EcuId, read_bootloader(), validate_bootloader(), write_bootloader(), apply_options(), generate_stock_apex(), generate_stock_apex_roundtrip(), generate_stock_bin() (+3 more)

### Community 65 - "code_history.rs"
Cohesion: 0.30
Nodes (8): CodeHistory, DtcHistoryEntry, empty_history_json_roundtrip(), json_roundtrip(), recent_first_ordering(), record_new_dtcs(), record_upserts_existing(), search_by_code_substring()

### Community 66 - "apex-tcu/src/checksum.rs"
Cohesion: 0.29
Nodes (11): apply_region_checksums(), apply_rejects_wrong_size(), ChecksumRegion, compute(), compute_is_gated_without_layout(), crc16_xmodem(), crc16_xmodem_known_vector(), region_checksum_roundtrip() (+3 more)

### Community 67 - "features.rs"
Cohesion: 0.23
Nodes (10): BrakeShifting, feature_list_is_complete_and_named(), IgnitionCutShifting, KickdownLaunch, LaunchControl, LaunchRpm, LimitGears, RemapShiftSpeed (+2 more)

### Community 68 - "data.rs"
Cohesion: 0.14
Nodes (12): CommonDid, CalibrationId, HardwarePartNumber, SerialNumber, SoftwareVersion, Vin, DID_APPLICATION_SW_ID, DID_BATTERY_VOLTAGE (+4 more)

### Community 69 - "flash.rs"
Cohesion: 0.28
Nodes (9): apply_tune(), apply_tune_rejects_empty(), apply_tune_reports_unmapped(), config_constructs(), empty_vgs(), flash_tcu(), report(), TcuFlashConfig (+1 more)

### Community 70 - "CalStartSource"
Cohesion: 0.15
Nodes (7): CalStartSource, Ercosek, MemoryMapDefault, RomDatabase, DiagProtocol, Kwp2000, Uds

### Community 71 - "real_mg1cs003_flash.rs"
Cohesion: 0.22
Nodes (10): MG1CS003_MPC5777M_CAL_START, config(), DEFAULT_MHD_BACKUP_DIR, ecu_id_440i(), map_flash_sends_dst_with_valid_sgbm_crc(), map_flash_without_sgbm_header_is_rejected(), MAPSWITCH, read_dump() (+2 more)

### Community 72 - "patch.rs"
Cohesion: 0.33
Nodes (11): PowerReductionPerSlot, apply_empty_options_succeeds(), apply_options_with_xdf(), cold_start_toggle(), flexfuel_toggle(), knock_desensitize_patches_all_cylinders(), knockcel_toggle(), map_switch_enable() (+3 more)

### Community 73 - "channel_import.rs"
Cohesion: 0.35
Nodes (12): ChannelPreset, import_empty_preset_fails(), import_preset(), import_user_channels(), import_user_channels_empty_fails(), import_user_channels_valid(), import_valid_preset(), preset_serde_roundtrip() (+4 more)

### Community 74 - "io_control.rs"
Cohesion: 0.19
Nodes (12): build_io_control_request(), build_return_control_request(), DID_EXHAUST_FLAP, DID_MIL_CONTROL, DID_TACH_OVERRIDE, FREEZE_CURRENT_STATE, IO_CONTROL_BY_ID, io_control_request_format() (+4 more)

### Community 75 - "apex-common"
Cohesion: 0.47
Nodes (13): apex-adapter, apex-backup, apex-common, apex-compress, apex-ffi, apex-flash, apex-metrics, apex-tcu (+5 more)

### Community 76 - "ecu.rs"
Cohesion: 0.18
Nodes (3): engine_family_byte_roundtrip(), engine_family_bytes_are_unique(), RomInfo

### Community 77 - "EcuType"
Cohesion: 0.17
Nodes (7): all_engine_families_map_to_ecu_type(), EcuType, Md1, Mevd172, Mg1, Msd80, Msd81

### Community 78 - "logging.rs"
Cohesion: 0.21
Nodes (6): csv_escape(), decode_raw_integer(), decode_raw_integer_empty(), decode_raw_integer_single_byte(), decode_raw_integer_two_bytes(), MAX_SAMPLES

### Community 79 - "error.rs"
Cohesion: 0.18
Nodes (3): Internal, CanaryResult, error_is_debug()

### Community 80 - "Mg1UnlockTier"
Cohesion: 0.22
Nodes (11): mg1_tier_early_from_production_date(), mg1_tier_from_production_date(), mg1_tier_invalid_month_defaults_late(), mg1_tier_late_from_production_date(), mg1_tier_mid_from_production_date(), Mg1UnlockTier, Early, Late (+3 more)

### Community 81 - "multimap_compose.rs"
Cohesion: 0.45
Nodes (10): compose_multimap(), compose_preserves_unslotted_region(), compose_two_slots(), MultiMapComposeConfig, test_memory_map(), validate_rejects_empty_slots(), validate_rejects_mismatched_slot_sizes(), validate_rejects_overflow() (+2 more)

### Community 82 - "ValidationErrorCode"
Cohesion: 0.18
Nodes (11): ValidationErrorCode, FileTooSmall, InvalidDataSize, InvalidMagic, MalformedStructure, MapCorrupted, SignatureVerificationFailed, UnknownEngineFamily (+3 more)

### Community 83 - "Kwp2000Session"
Cohesion: 0.18
Nodes (6): Kwp2000Client, Kwp2000Session, Development, Extended, Programming, Standard

### Community 84 - "hil_enet_smoke.rs"
Cohesion: 0.40
Nodes (9): connect_uds(), hil_enet_backup_calibration_area_read_only(), hil_enet_enter_extended_session_and_keepalive(), hil_enet_read_vin(), hil_enet_tester_present_roundtrip(), parse_engine_family(), parse_u16_dec(), parse_u8_hex() (+1 more)

### Community 85 - "hil_smoke.rs"
Cohesion: 0.40
Nodes (9): connect_uds(), hil_backup_calibration_area_read_only(), hil_enter_extended_session_and_keepalive(), hil_read_sw_version(), hil_read_vin(), hil_tester_present_roundtrip(), is_plausible_vin(), parse_engine_family() (+1 more)

### Community 86 - "BootloaderPhase"
Cohesion: 0.20
Nodes (7): BootloaderPhase, Complete, Copying, Patching, Reading, Validating, Writing

### Community 88 - "antilag.rs"
Cohesion: 0.42
Nodes (8): antilag_activation(), AntilagActivation, b58_antilag_available(), b58_dct_steps_count(), b58_rolling_steps_count(), deactivation_step_is_release(), n54_antilag_not_available(), n55_antilag_not_available()

### Community 89 - "FullUnlockAssessment"
Cohesion: 0.25
Nodes (7): FullUnlockAssessment, OBDUnlockStatus, NeedsRecovery, Unknown, Unlocked, Virgin, UnlockDetection

### Community 90 - "UnlockTool"
Cohesion: 0.22
Nodes (9): MARKER_DEFS, MarkerDef, UnlockTool, Bench, Bm3, MhdBasic, MhdPlus, ThirdParty (+1 more)

### Community 91 - "FlashOptionConflict"
Cohesion: 0.22
Nodes (7): FlashOptionConflict, BoostPerGearAlreadyInTune, FlexFuelOnlyMultimapOrTuner, FlexFuelOnlyPumpMaps, MultiMapRequired, NotCompatibleWithBef, ReflexAlreadyConfiguredInTune

### Community 92 - "LoggingState"
Cohesion: 0.22
Nodes (6): LoggingState, Error, Paused, Ready, Recording, Stopped

### Community 93 - ".new"
Cohesion: 0.28
Nodes (7): ecu_reset_treats_timeout_as_success(), kwp2000_client_can_be_constructed(), negative_response_surfaces_nrc(), read_memory_encodes_24_bit_address(), read_memory_rejects_address_over_24_bits(), start_session_rejects_sub_function_mismatch(), start_session_tracks_current_and_echoes_sub()

### Community 94 - "SecurityLevel"
Cohesion: 0.25
Nodes (5): security_access_supplier_includes_tester_id_payload(), SecurityLevel, Extended, Programming, Supplier

### Community 95 - "BurbleLevel"
Cohesion: 0.25
Nodes (8): BurbleConfig, BurbleLevel, Hard, Medium, Oem, Soft, Softer, SlotBurbleOverride

### Community 96 - ".security_access"
Cohesion: 0.29
Nodes (3): security_access_sends_derived_key(), security_access_zero_seed_is_already_unlocked(), XorKey

### Community 97 - "transfer.rs"
Cohesion: 0.25
Nodes (7): DEFAULT_BLOCK_SIZE, DownloadRequest, REQUEST_DOWNLOAD, REQUEST_TRANSFER_EXIT, REQUEST_UPLOAD, TRANSFER_DATA, UploadRequest

### Community 98 - "UnlockRequirement"
Cohesion: 0.29
Nodes (7): unlock_requirement_for_mg1_tier(), UnlockMethod, Bench, BenchFull, None, Obd, UnlockRequirement

### Community 99 - "RevMatchMode"
Cohesion: 0.29
Nodes (7): RevMatchMode, Disabled, Dsc, Eco, Sport, SportPlus, Stock

### Community 100 - "SignatureVerifyResult"
Cohesion: 0.29
Nodes (5): SignatureVerifyResult, Invalid, NotPresent, Unsupported, Valid

### Community 101 - "validate_tune"
Cohesion: 0.29
Nodes (7): validate_apex_bad_crc(), validate_apex_format(), validate_raw_warns_no_header(), validate_rejects_empty_file(), validate_tune(), ValidationError, ValidationResult

### Community 102 - "request_download_and_transfer"
Cohesion: 0.33
Nodes (3): parse_transfer_max_block_len(), request_download_and_transfer(), request_upload_and_read()

### Community 103 - "ResetType"
Cohesion: 0.29
Nodes (5): ResetType, HardReset, KeyOffOn, SoftReset, UDS_DIAGNOSTIC_SESSION_CONTROL

### Community 104 - "mg1_tier_from_istep"
Cohesion: 0.33
Nodes (6): mg1_tier_from_istep(), mg1_tier_from_istep_bare_yymm(), mg1_tier_from_istep_full_format(), mg1_tier_from_istep_short_format(), mg1_tier_from_istep_unparseable(), parse_istep_yymm()

### Community 105 - "ChecksumKind"
Cohesion: 0.33
Nodes (4): ChecksumKind, Aisin, Coding, Tcu

### Community 107 - "CodingStatus"
Cohesion: 0.33
Nodes (4): CodingStatus, Failed, NoData, Success

### Community 108 - "full_unlock_assessment"
Cohesion: 0.40
Nodes (5): full_assessment_btld_only(), full_assessment_uncertain_btld(), full_assessment_wave3_with_boot_ctrl(), full_assessment_with_binary_mhd_plus(), full_unlock_assessment()

### Community 109 - "HpfpType"
Cohesion: 0.40
Nodes (5): HpfpType, Dorch, Generic, Nostrum, Xdi

### Community 110 - "SingleBankMode"
Cohesion: 0.40
Nodes (5): SingleBankMode, Config1, Config2, Config2N54, Off

### Community 111 - "routine.rs"
Cohesion: 0.40
Nodes (4): ROUTINE_CONTROL, ROUTINE_ID_SET_ACTIVE_MAP, START_ROUTINE, STOP_ROUTINE

### Community 112 - "unlock_requirement"
Cohesion: 0.50
Nodes (4): mevd172_obd_required(), mg1_bench_required_conservative(), msd80_no_unlock_required(), unlock_requirement()

### Community 113 - "check_unlock_status"
Cohesion: 0.50
Nodes (4): check_unlock_status(), check_unlock_status_backwards_compat(), check_unlock_status_returns_unknown_for_empty(), check_unlock_status_returns_unknown_for_small_data()

### Community 114 - "PatchResult"
Cohesion: 0.50
Nodes (4): PatchResult, AlreadyPatched, Failed, Success

### Community 115 - "AntilagMode"
Cohesion: 0.50
Nodes (4): AntilagMode, BurbleTune, Off, On

### Community 116 - "CoolantTargetMode"
Cohesion: 0.50
Nodes (4): CoolantTargetMode, Sport, Stock, Track

### Community 117 - "FlexFuelEcaType"
Cohesion: 0.50
Nodes (4): FlexFuelConfig, FlexFuelEcaType, CanBus, Standard

### Community 118 - "RattleFixMode"
Cohesion: 0.50
Nodes (4): RattleFixMode, LessLag, LessRattle, Stock

### Community 119 - "ThrottleLagMode"
Cohesion: 0.50
Nodes (4): ThrottleLagMode, Custom, NoLag, Stock

### Community 120 - "ShiftSpeed"
Cohesion: 0.50
Nodes (4): ShiftSpeed, Fast, Medium, Slow

### Community 121 - "ExhaustSetup"
Cohesion: 0.67
Nodes (3): ExhaustSetup, Aftermarket, Oem

### Community 122 - "FlashCounterAction"
Cohesion: 0.67
Nodes (3): FlashCounterAction, Freeze, Reset

## Knowledge Gaps
- **432 isolated node(s):** `ForceClosed`, `ForceOpen`, `Oem`, `Confirm`, `Enter` (+427 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 930 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **6 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `CanaryError` connect `CanaryError` to `jni_bridge.rs`, `UdsClient`, `apex-common/src/lib.rs`, `keys.rs`, `isotp.rs`, `apex-uds/src/lib.rs`, `apex-flash/src/lib.rs`, `kwp2000.rs`, `mapswitch_gen.rs`, `PatchResolver<'a>`, `dtc_service.rs`, `MockTransport`, `recovery.rs`, `AdapterInfo`, `flash_integration.rs`, `transport`, `real_mg1cs003_dump.rs`, `ProgressCallback`, `AdapterKind`, `bootloader.rs`, `TracedTransport<T>`, `EnetAdapter`, `apex-backup/src/lib.rs`, `apex-tune-format/src/lib.rs`, `UdsClient<T>`, `flash_ecu`, `LoggingSession<T>`, `Kwp2000Client<T>`, `WifiAdapter`, `hsfz.rs`, `checksum_fix.rs`, `build_apex_tune`, `transmission.rs`, `export.rs`, `crc32`, `EcuId`, `apex-tcu/src/checksum.rs`, `flash.rs`, `patch.rs`, `channel_import.rs`, `logging.rs`, `error.rs`, `multimap_compose.rs`, `duration`, `.new`, `SecurityLevel`, `.security_access`, `request_download_and_transfer`?**
  _High betweenness centrality (0.301) - this node is a cross-community bridge._
- **What connects `ForceClosed`, `ForceOpen`, `Oem` to the rest of the system?**
  _432 weakly-connected nodes found - possible missing edges._
- **Should `jni_bridge.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.06980645161290322 - nodes in this community are weakly interconnected._
- **Why does `EngineFamily` connect `EngineFamily` to `jni_bridge.rs`, `UdsClient`, `apex-common/src/lib.rs`, `keys.rs`, `apex-flash/src/lib.rs`, `option_meta.rs`, `MockTransport`, `flash_integration.rs`, `real_mg1cs003_dump.rs`, `rom_db.rs`, `apex-backup/src/lib.rs`, `vehicle_db.rs`, `apex-tune-format/src/lib.rs`, `flash_ecu`, `build_apex_tune`, `multimap.rs`, `crc32`, `EcuId`, `real_mg1cs003_flash.rs`, `ecu.rs`, `EcuType`, `hil_enet_smoke.rs`, `hil_smoke.rs`, `antilag.rs`?**
  _High betweenness centrality (0.091) - this node is a cross-community bridge._
- **Should `UdsClient` be split into smaller, more focused modules?**
  _Cohesion score 0.05126050420168067 - nodes in this community are weakly interconnected._
- **Why does `FlashOption` connect `FlashOption` to `EcuId`, `RevMatchMode`, `patch.rs`, `apex-flash/src/lib.rs`, `options.rs`, `HpfpType`, `SingleBankMode`, `PatchResolver<'a>`, `AntilagMode`, `CoolantTargetMode`, `FlexFuelEcaType`, `RattleFixMode`, `ThrottleLagMode`, `ExhaustSetup`, `FlashCounterAction`, `BurbleLevel`?**
  _High betweenness centrality (0.050) - this node is a cross-community bridge._
- **Should `apex-common/src/lib.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.05456095481670929 - nodes in this community are weakly interconnected._