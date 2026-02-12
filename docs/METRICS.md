# Metrics / Monitoring (`apex-metrics`)

`apex-metrics` provides ECU live monitoring, logging, DTC read/clear, and adaptation reset operations on top of `apex-uds`.

## Channels (`channel`)

`ChannelDefinition` describes how to read and decode a value:

- `did`: UDS Data Identifier (0x22)
- `offset` / `length`: where the payload bytes live in the DID response payload
- `scale` / `offset_value`: decoded = raw_integer * scale + offset_value

Channel definitions are ROM-specific in real systems. This repo provides the types and import mechanisms; it does not ship a ROM channel database.

## Logging (`logging`)

`LoggingSession<T: Transport>` is an in-memory logging session with a simple state machine:

- `Ready` -> `Recording` via `start()`
- `Recording` -> `Paused` via `pause()`
- `Paused` -> `Recording` via `resume()`
- any state -> `Stopped` via `stop()`

### Polling (`poll_once`)

`poll_once()`:

1. Requires `state == Recording`
2. For each channel configured in `MonitorConfig.channels`:
   - reads DID via `UdsClient::read_data_by_identifier(did)`
   - slices `[offset..offset+length]` from the response payload
   - decodes big-endian integer and applies scale/offset
3. If a channel read fails, it is skipped for that poll tick.

Samples are stored in `samples()` and can be exported.

### CSV Export (`export_csv`)

`export_csv()` exports all collected samples as:

```
timestamp_ms,channel_id,decoded_value,unit
...
```

## DTC (`dtc_service`)

- `read_all_dtcs()` wraps UDS ReadDTCInformation (0x19) and parses the response.
- `clear_all_dtcs()` wraps UDS ClearDiagnosticInformation (0x14) using group `0xFFFFFF`.

## Adaptation Reset (`dtc_service::reset_adaptations`)

Resets selected adaptations by writing per-category DIDs via WriteDataByIdentifier (0x2E).

Important:

- Current DID mapping is placeholder-only. A real implementation requires a ROM database.
- The current reset payload is `00 00 00 00` for all categories, which may not be correct for all ECUs.

## Channel Import (`channel_import`)

Supports JSON imports:

- Preset file with ROM metadata (`ChannelPreset`)
- User channel list (flat list of `ChannelDefinition`)

`validate_preset_rom(...)` enforces ROM match when using a preset file.

