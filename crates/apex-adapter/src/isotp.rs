//! ISO-TP (ISO 15765-2) framing for CAN diagnostic messages.
//!
//! Encodes/decodes multi-frame UDS PDUs over 8-byte CAN frames.
//! Used by K+DCAN and similar adapters. Frame format: PCI (1 byte) + payload.
//! Items are used when the `serial` feature is enabled.

#![allow(dead_code)]

use apex_common::CanaryError;

/// ISO-TP single frame: PCI byte 0x0N (N = length), then up to 7 data bytes.
const ISO_TP_SINGLE_MAX: usize = 7;

/// First frame: 0x1X YY (X = high nibble of length, YY = low byte), then 6 data bytes.
const ISO_TP_FIRST_DATA: usize = 6;

/// Consecutive frame: 0x2N (N = sequence 1..15), then 7 data bytes.
const ISO_TP_CONSEC_DATA: usize = 7;

/// Flow control: 0x30 BS STmin.
const ISO_TP_FLOW_CONTROL: u8 = 0x30;

/// Build CAN frame payload (8 bytes) for a single-frame ISO-TP message.
pub fn encode_single_frame(data: &[u8]) -> Option<[u8; 8]> {
    if data.is_empty() || data.len() > ISO_TP_SINGLE_MAX {
        return None;
    }
    let mut out = [0u8; 8];
    out[0] = data.len() as u8;
    out[1..1 + data.len()].copy_from_slice(data);
    Some(out)
}

/// Build first frame (multi-frame) and return (frame, remaining slice).
pub fn encode_first_frame(data: &[u8]) -> Option<([u8; 8], &[u8])> {
    if data.len() <= ISO_TP_SINGLE_MAX {
        return None;
    }
    if data.len() > 4095 {
        return None;
    }
    let len = data.len() as u16;
    let mut out = [0u8; 8];
    out[0] = 0x10 | ((len >> 8) & 0x0F) as u8;
    out[1] = (len & 0xFF) as u8;
    out[2..8].copy_from_slice(&data[..ISO_TP_FIRST_DATA]);
    Some((out, &data[ISO_TP_FIRST_DATA..]))
}

/// Build consecutive frame. `seq` is 1..=15.
pub fn encode_consecutive_frame(seq: u8, chunk: &[u8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = 0x20 | (seq & 0x0F);
    let n = chunk.len().min(7);
    out[1..1 + n].copy_from_slice(&chunk[..n]);
    out
}

/// Flow control frame: block size 0 = send all, STmin 0.
pub fn flow_control_frame() -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = ISO_TP_FLOW_CONTROL;
    out[1] = 0; // block size
    out[2] = 0; // STmin
    out
}

/// Parse response: single frame returns data length and slice; first frame returns total length and first chunk.
fn parse_rx_frame(frame: &[u8]) -> Result<(bool, usize, &[u8]), CanaryError> {
    if frame.is_empty() {
        return Err(CanaryError::Internal("empty ISO-TP frame".into()));
    }
    let pci = frame[0];
    let pci_type = pci & 0xF0;

    if pci_type == 0x00 {
        // Single frame
        let len = (pci & 0x0F) as usize;
        if frame.len() < 1 + len {
            return Err(CanaryError::Internal("single frame too short".into()));
        }
        return Ok((true, len, &frame[1..1 + len]));
    }
    if pci_type == 0x10 {
        // First frame
        if frame.len() < 2 {
            return Err(CanaryError::Internal("first frame too short".into()));
        }
        let total = ((pci & 0x0F) as u16) << 8 | frame[1] as u16;
        let total = total as usize;
        let chunk = if frame.len() > 2 { &frame[2..] } else { &[] };
        return Ok((false, total, chunk));
    }
    if pci_type == 0x20 {
        // Consecutive frame
        let chunk = if frame.len() > 1 { &frame[1..] } else { &[] };
        return Ok((false, 0, chunk));
    }
    if pci_type == 0x30 {
        return Err(CanaryError::Internal(
            "unexpected flow control in response".into(),
        ));
    }
    Err(CanaryError::Internal(format!("unknown PCI 0x{pci:02X}")))
}

/// Parse response frame (public for adapter use). Returns (is_single, total_or_len, data_slice).
pub fn parse_response_frame(frame: &[u8]) -> Result<(bool, usize, &[u8]), CanaryError> {
    parse_rx_frame(frame)
}

/// K+DCAN serial frame format: 4 bytes CAN ID (big endian) + 1 byte DLC + up to 8 bytes data.
pub fn pack_kdcan_frame(can_id: u32, data: &[u8; 8]) -> [u8; 13] {
    let mut out = [0u8; 13];
    out[0] = (can_id >> 24) as u8;
    out[1] = (can_id >> 16) as u8;
    out[2] = (can_id >> 8) as u8;
    out[3] = can_id as u8;
    out[4] = 8;
    out[5..13].copy_from_slice(data);
    out
}

/// Parse K+DCAN serial frame: returns (can_id, dlc, data[8]).
pub fn unpack_kdcan_frame(buf: &[u8]) -> Option<(u32, u8, [u8; 8])> {
    if buf.len() < 5 {
        return None;
    }
    let can_id =
        (buf[0] as u32) << 24 | (buf[1] as u32) << 16 | (buf[2] as u32) << 8 | buf[3] as u32;
    let dlc = buf[4];
    if dlc == 0 || dlc > 8 {
        return None;
    }
    if buf.len() < 5 + dlc as usize {
        return None;
    }
    let mut data = [0u8; 8];
    let n = (dlc as usize).min(8);
    data[..n].copy_from_slice(&buf[5..5 + n]);
    Some((can_id, dlc, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_frame_encode() {
        let data = [0x10u8, 0x02];
        let f = encode_single_frame(&data).unwrap();
        assert_eq!(f[0], 2);
        assert_eq!(f[1], 0x10);
        assert_eq!(f[2], 0x02);
    }

    #[test]
    fn single_frame_max_7_bytes() {
        let data = [0u8; 7];
        assert!(encode_single_frame(&data).is_some());
        let data8 = [0u8; 8];
        assert!(encode_single_frame(&data8).is_none());
    }

    #[test]
    fn single_frame_empty_rejected() {
        assert!(encode_single_frame(&[]).is_none());
    }

    #[test]
    fn first_frame_encode() {
        let data: Vec<u8> = (0..20).collect();
        let (first, rest) = encode_first_frame(&data).unwrap();
        assert_eq!(first[0], 0x10);
        assert_eq!(first[1], 20);
        assert_eq!(rest.len(), 20 - 6);
    }

    #[test]
    fn first_frame_rejects_short_data() {
        // Data that fits in a single frame should be rejected
        let data = [0u8; 7];
        assert!(encode_first_frame(&data).is_none());
    }

    #[test]
    fn consecutive_frame_encode() {
        let chunk = [0xAAu8; 7];
        let frame = encode_consecutive_frame(1, &chunk);
        assert_eq!(frame[0], 0x21); // 0x20 | seq=1
        assert_eq!(frame[1], 0xAA);
    }

    #[test]
    fn consecutive_frame_sequence_wraps() {
        let chunk = [0xBB; 3];
        let frame = encode_consecutive_frame(15, &chunk);
        assert_eq!(frame[0], 0x2F); // 0x20 | 0x0F
    }

    #[test]
    fn flow_control_frame_format() {
        let fc = flow_control_frame();
        assert_eq!(fc[0], 0x30);
        assert_eq!(fc[1], 0); // block size
        assert_eq!(fc[2], 0); // STmin
    }

    #[test]
    fn parse_single_frame_response() {
        let frame = [0x02u8, 0x50, 0x02, 0, 0, 0, 0, 0];
        let (is_single, len, data) = parse_response_frame(&frame).unwrap();
        assert!(is_single);
        assert_eq!(len, 2);
        assert_eq!(data, &[0x50, 0x02]);
    }

    #[test]
    fn parse_first_frame_response() {
        let frame = [0x10, 20u8, 0x59, 0x02, 0xFF, 0x01, 0x23, 0x45];
        let (is_single, total, data) = parse_response_frame(&frame).unwrap();
        assert!(!is_single);
        assert_eq!(total, 20);
        assert_eq!(data.len(), 6);
    }

    #[test]
    fn parse_consecutive_frame_response() {
        let frame = [0x21, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x00];
        let (is_single, _, data) = parse_response_frame(&frame).unwrap();
        assert!(!is_single);
        assert_eq!(data[0], 0xAA);
    }

    #[test]
    fn parse_empty_frame_error() {
        let result = parse_response_frame(&[]);
        assert!(result.is_err());
    }

    #[test]
    fn parse_flow_control_error() {
        let frame = [0x30, 0x00, 0x00, 0, 0, 0, 0, 0];
        let result = parse_response_frame(&frame);
        assert!(result.is_err());
    }

    #[test]
    fn kdcan_pack_unpack() {
        let id = 0x6F1u32;
        let payload = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let packed = pack_kdcan_frame(id, &payload);
        let (got_id, dlc, got_data) = unpack_kdcan_frame(&packed).unwrap();
        assert_eq!(got_id, id);
        assert_eq!(dlc, 8);
        assert_eq!(got_data, payload);
    }

    #[test]
    fn unpack_kdcan_too_short() {
        assert!(unpack_kdcan_frame(&[0, 1, 2, 3]).is_none());
    }

    #[test]
    fn unpack_kdcan_truncated_data() {
        // Header says dlc=8 but only 2 bytes of data
        let buf = [0, 0, 0x06, 0xF1, 8, 0xAA, 0xBB];
        assert!(unpack_kdcan_frame(&buf).is_none());
    }

    #[test]
    fn multi_frame_encode_decode_roundtrip() {
        let data: Vec<u8> = (0..20).collect();
        let (first, rest) = encode_first_frame(&data).unwrap();
        let (is_single, total, first_data) = parse_response_frame(&first).unwrap();
        assert!(!is_single);
        assert_eq!(total, 20);
        assert_eq!(first_data, &data[..6]);

        // Consecutive frames
        let cf1 = encode_consecutive_frame(1, &rest[..7]);
        let (_, _, cf1_data) = parse_response_frame(&cf1).unwrap();
        assert_eq!(cf1_data[..7], rest[..7]);
    }
}
