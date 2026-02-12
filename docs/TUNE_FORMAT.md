# Tune Format (`apex-tune-format`)

This crate defines how tune/map files are parsed and validated before flashing.

## Supported Formats

1. Raw calibration BIN
2. APEX container (this workspace's own wrapper format)

## Raw Calibration BIN

Raw BIN files are headerless calibration region bytes.

Validation includes:

- size must match the calibration sector size for the target `EngineFamily`
- CRC-32 (IEEE) can be computed and compared when provided

Parsing entry point:

- `parse_tune_raw(data, engine_family)`

## APEX Container

The APEX container is a lightweight wrapper around raw calibration bytes:

- magic header (`APEX`)
- version
- engine-family tag
- payload size
- CRC-32
- payload bytes

Entry points:

- `build_apex_tune(raw, engine_family)` -> bytes
- `parse_tune(bytes)` -> `TuneFile`

## CRC-32

CRC is used as an integrity check:

- `crc32(data)` computes CRC-32 (IEEE 802.3 polynomial)

## VIN Extraction / Validation

Helpers exist for VIN checks:

- `extract_vin(cal, offset)` -> `Option<String>`
- `validate_vin(cal, offset, expected_vin)` -> `Result<(), ValidationError>`

Offsets are ROM-specific. This repo does not include a ROM database to supply offsets automatically.

## Signatures

There is a stubbed signature verification interface (`SignatureVerifyResult`). It is currently `Unsupported` and does not provide real RSA validation.

