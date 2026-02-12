//! UDS data transfer services for flash read/write operations.
//!
//! - **RequestDownload (0x34)** — initiate a write (ECU receives data).
//! - **RequestUpload (0x35)** — initiate a read (ECU sends data).
//! - **TransferData (0x36)** — transfer a block of data.
//! - **RequestTransferExit (0x37)** — finalize the transfer.

/// UDS service ID: RequestDownload — prepare ECU to receive data.
pub const REQUEST_DOWNLOAD: u8 = 0x34;

/// UDS service ID: RequestUpload — prepare ECU to send data.
pub const REQUEST_UPLOAD: u8 = 0x35;

/// UDS service ID: TransferData — send or receive a data block.
pub const TRANSFER_DATA: u8 = 0x36;

/// UDS service ID: RequestTransferExit — finalize the transfer.
pub const REQUEST_TRANSFER_EXIT: u8 = 0x37;

/// Parameters for a download (write to ECU) request.
#[derive(Debug, Clone)]
pub struct DownloadRequest {
    /// Memory address on the ECU to write to.
    pub address: u32,
    /// Total size of the data to transfer in bytes.
    pub size: u32,
    /// Data format identifier (compression/encryption). 0x00 = uncompressed, unencrypted.
    pub data_format: u8,
}

/// Parameters for an upload (read from ECU) request.
#[derive(Debug, Clone)]
pub struct UploadRequest {
    /// Memory address on the ECU to read from.
    pub address: u32,
    /// Total size of the data to read in bytes.
    pub size: u32,
    /// Data format identifier. 0x00 = uncompressed, unencrypted.
    pub data_format: u8,
}

/// The maximum number of data bytes per TransferData block.
///
/// This is negotiated during RequestDownload/RequestUpload. The actual
/// value depends on the ECU and adapter capabilities. This constant
/// is a safe default; the real value comes from the ECU's response.
pub const DEFAULT_BLOCK_SIZE: usize = 0x0F02;
