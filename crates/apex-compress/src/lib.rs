//! NRV2B compression/decompression for BMW ECU firmware transfer.
//!
//! The ECU bootloader expects calibration data compressed with NRV2B
//! (UCL v1.01, level 5) during OBD transfer. The `.bin` files on disk
//! are uncompressed; compression happens just before sending over the
//! diagnostic bus to reduce transfer time.
//!
//! This is a pure Rust port of the UCL `nrv2b_99_compress` algorithm.
//! The bitstream format uses 8-bit big-endian bit buffers (MSB first).

mod nrv2b;

pub use nrv2b::{nrv2b_compress, nrv2b_decompress, Nrv2bError};

/// Compress data at the default level used by commercial flashers (level 5).
pub fn compress(data: &[u8]) -> Result<Vec<u8>, Nrv2bError> {
    nrv2b_compress(data, 5)
}

/// Decompress NRV2B-compressed data.
pub fn decompress(data: &[u8], max_output: usize) -> Result<Vec<u8>, Nrv2bError> {
    nrv2b_decompress(data, max_output)
}
