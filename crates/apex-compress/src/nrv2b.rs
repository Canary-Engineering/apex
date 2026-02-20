//! NRV2B-99 compression and decompression.
//!
//! Ported from UCL (Universal Code Library) by Markus F.X.J. Oberhumer.
//! This implements the NRV2B variant with the "99" optimal parser.
//!
//! # Bitstream format (8-bit big-endian)
//!
//! - Literal byte: bit `1` followed by 8 raw bits
//! - Match: bit `0` followed by offset encoding and length encoding
//! - EOF: bit `0`, then offset sentinel `0xFFFFFF`, then byte `0xFF`
//!
//! # Offset encoding
//!
//! Uses "ss11" prefix coding (interleaved unary + binary):
//! - If offset == last_offset: bits `01`
//! - Else: encode `1 + ((offset - 1) >> 8)` with ss11, then raw byte `(offset - 1) & 0xFF`
//!
//! # Length encoding (after adjusting for far matches)
//!
//! - `m_len` adjusted: `m_len - 1 - (offset > 0xD00)`
//! - If adjusted `m_len` < 4: encode as 2 bits
//! - If adjusted `m_len` >= 4: bits `00`, then encode `m_len - 4` with ss11

/// M2_MAX_OFFSET: near match threshold. Matches beyond this distance
/// cost 1 extra length bit.
const M2_MAX_OFFSET: usize = 0xD00;

/// Maximum match length.
const MAX_MATCH: usize = 2048;

#[derive(Debug, thiserror::Error)]
pub enum Nrv2bError {
    #[error("input overrun during decompression")]
    InputOverrun,
    #[error("output overrun (max {max} bytes)")]
    OutputOverrun { max: usize },
    #[error("lookbehind overrun (offset {offset} at position {position})")]
    LookbehindOverrun { offset: usize, position: usize },
    #[error("invalid compression level {0} (must be 1-10)")]
    InvalidLevel(u32),
    #[error("input too small to compress")]
    InputTooSmall,
}

// ---------------------------------------------------------------------------
// Bitstream writer (compressor side)
// ---------------------------------------------------------------------------

struct BitWriter {
    buf: Vec<u8>,
    bit_buf: u8,
    bit_count: u8,
}

impl BitWriter {
    fn new(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn put_bit(&mut self, bit: u32) {
        self.bit_buf = (self.bit_buf << 1) | (bit as u8 & 1);
        self.bit_count += 1;
        if self.bit_count == 8 {
            self.buf.push(self.bit_buf);
            self.bit_buf = 0;
            self.bit_count = 0;
        }
    }

    fn put_byte(&mut self, byte: u8) {
        if self.bit_count == 0 {
            self.buf.push(byte);
        } else {
            for i in (0..8).rev() {
                self.put_bit((byte >> i) as u32 & 1);
            }
        }
    }

    fn flush(&mut self) {
        if self.bit_count > 0 {
            self.bit_buf <<= 8 - self.bit_count;
            self.buf.push(self.bit_buf);
            self.bit_buf = 0;
            self.bit_count = 0;
        }
    }

    fn into_vec(mut self) -> Vec<u8> {
        self.flush();
        self.buf
    }
}

// ---------------------------------------------------------------------------
// Bitstream reader (decompressor side)
// ---------------------------------------------------------------------------

struct BitReader<'a> {
    src: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bits_left: u8,
}

impl<'a> BitReader<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self {
            src,
            pos: 0,
            bit_buf: 0,
            bits_left: 0,
        }
    }

    fn get_bit(&mut self) -> Result<u32, Nrv2bError> {
        if self.bits_left == 0 {
            if self.pos >= self.src.len() {
                return Err(Nrv2bError::InputOverrun);
            }
            self.bit_buf = self.src[self.pos] as u32;
            self.pos += 1;
            self.bits_left = 8;
        }
        self.bits_left -= 1;
        let bit = (self.bit_buf >> self.bits_left) & 1;
        Ok(bit)
    }

    fn get_byte(&mut self) -> Result<u8, Nrv2bError> {
        if self.bits_left == 0 {
            if self.pos >= self.src.len() {
                return Err(Nrv2bError::InputOverrun);
            }
            let b = self.src[self.pos];
            self.pos += 1;
            Ok(b)
        } else {
            let mut byte = 0u8;
            for _ in 0..8 {
                byte = (byte << 1) | self.get_bit()? as u8;
            }
            Ok(byte)
        }
    }
}

// ---------------------------------------------------------------------------
// NRV2B Encoder helpers
// ---------------------------------------------------------------------------

/// Encode a value with the ss11 prefix code.
fn code_prefix_ss11(w: &mut BitWriter, mut i: u32) {
    if i >= 2 {
        let mut t: u32 = 4;
        i += 2;
        while i >= t {
            t <<= 1;
        }
        t >>= 1;
        while t > 2 {
            t >>= 1;
            w.put_bit(if i & t != 0 { 1 } else { 0 });
            w.put_bit(0);
        }
    }
    w.put_bit(i & 1);
    w.put_bit(1);
}

fn code_match(w: &mut BitWriter, mut m_len: usize, m_off: usize, last_m_off: &mut usize) {
    w.put_bit(0);

    if m_off == *last_m_off {
        w.put_bit(0);
        w.put_bit(1);
    } else {
        code_prefix_ss11(w, 1 + ((m_off - 1) >> 8) as u32);
        w.put_byte((m_off - 1) as u8);
    }

    m_len = m_len - 1 - if m_off > M2_MAX_OFFSET { 1 } else { 0 };

    if m_len >= 4 {
        w.put_bit(0);
        w.put_bit(0);
        code_prefix_ss11(w, (m_len - 4) as u32);
    } else {
        w.put_bit(if m_len > 1 { 1 } else { 0 });
        w.put_bit((m_len & 1) as u32);
    }

    *last_m_off = m_off;
}

fn code_run(w: &mut BitWriter, data: &[u8], start: usize, len: usize) {
    for i in 0..len {
        w.put_bit(1);
        w.put_byte(data[start + i]);
    }
}

fn code_eof(w: &mut BitWriter) {
    w.put_bit(0);
    code_prefix_ss11(w, 0x100_0000);
    w.put_byte(0xFF);
}

// ---------------------------------------------------------------------------
// Hash-chain match finder
// ---------------------------------------------------------------------------

const HASH_SIZE: usize = 65536;
const NIL: u32 = u32::MAX;

struct MatchFinder {
    head: Vec<u32>,
    prev: Vec<u32>,
    window_size: usize,
}

impl MatchFinder {
    fn new(src_len: usize, window_size: usize) -> Self {
        Self {
            head: vec![NIL; HASH_SIZE],
            prev: vec![NIL; src_len],
            window_size,
        }
    }

    fn hash3(data: &[u8], pos: usize) -> usize {
        if pos + 2 >= data.len() {
            return 0;
        }
        let h = ((data[pos] as usize) << 8) ^ ((data[pos + 1] as usize) << 4) ^ (data[pos + 2] as usize);
        h & (HASH_SIZE - 1)
    }

    fn insert(&mut self, data: &[u8], pos: usize) {
        let h = Self::hash3(data, pos);
        self.prev[pos] = self.head[h];
        self.head[h] = pos as u32;
    }

    fn find_best_match(
        &self,
        data: &[u8],
        pos: usize,
        max_chain: usize,
        nice_length: usize,
        max_offset: usize,
    ) -> (usize, usize) {
        let h = Self::hash3(data, pos);
        let mut best_len = 1usize;
        let mut best_off = 0usize;
        let mut chain_count = 0usize;
        let max_len = MAX_MATCH.min(data.len() - pos);

        let mut idx = self.head[h];
        while idx != NIL && chain_count < max_chain {
            let candidate = idx as usize;
            if candidate >= pos {
                break;
            }
            let off = pos - candidate;
            if off > max_offset || off > self.window_size {
                break;
            }

            let mut len = 0;
            while len < max_len && data[candidate + len] == data[pos + len] {
                len += 1;
            }

            if len > best_len || (len == best_len && off < best_off) {
                best_len = len;
                best_off = off;
                if len >= nice_length {
                    break;
                }
            }

            idx = self.prev[candidate];
            chain_count += 1;
        }

        if best_len < 2 || (best_len == 2 && best_off > M2_MAX_OFFSET) {
            return (0, 0);
        }

        (best_len, best_off)
    }
}

// ---------------------------------------------------------------------------
// Compression level configs (from UCL)
// ---------------------------------------------------------------------------

struct LevelConfig {
    try_lazy: usize,
    #[allow(dead_code)]
    good_length: usize,
    max_lazy: usize,
    nice_length: usize,
    max_chain: usize,
    max_offset: usize,
}

fn get_config(level: u32) -> Result<LevelConfig, Nrv2bError> {
    match level {
        1 => Ok(LevelConfig { try_lazy: 0, good_length: 0, max_lazy: 0, nice_length: 8, max_chain: 4, max_offset: 48 * 1024 }),
        2 => Ok(LevelConfig { try_lazy: 0, good_length: 0, max_lazy: 0, nice_length: 16, max_chain: 8, max_offset: 48 * 1024 }),
        3 => Ok(LevelConfig { try_lazy: 0, good_length: 0, max_lazy: 0, nice_length: 32, max_chain: 16, max_offset: 48 * 1024 }),
        4 => Ok(LevelConfig { try_lazy: 1, good_length: 4, max_lazy: 4, nice_length: 16, max_chain: 16, max_offset: 48 * 1024 }),
        5 => Ok(LevelConfig { try_lazy: 1, good_length: 8, max_lazy: 16, nice_length: 128, max_chain: 128, max_offset: 48 * 1024 }),
        6 => Ok(LevelConfig { try_lazy: 1, good_length: 8, max_lazy: 16, nice_length: 128, max_chain: 128, max_offset: 48 * 1024 }),
        7 => Ok(LevelConfig { try_lazy: 2, good_length: 8, max_lazy: 32, nice_length: 128, max_chain: 256, max_offset: 128 * 1024 }),
        8 => Ok(LevelConfig { try_lazy: 2, good_length: 32, max_lazy: 128, nice_length: MAX_MATCH, max_chain: 2048, max_offset: 128 * 1024 }),
        9 => Ok(LevelConfig { try_lazy: 2, good_length: 32, max_lazy: 128, nice_length: MAX_MATCH, max_chain: 2048, max_offset: 256 * 1024 }),
        10 => Ok(LevelConfig { try_lazy: 2, good_length: MAX_MATCH, max_lazy: MAX_MATCH, nice_length: MAX_MATCH, max_chain: 4096, max_offset: 1024 * 1024 }),
        _ => Err(Nrv2bError::InvalidLevel(level)),
    }
}

// ---------------------------------------------------------------------------
// len_of_coded_match: estimate bit cost of a match (for lazy matching)
// ---------------------------------------------------------------------------

fn len_of_coded_match(m_len: usize, m_off: usize, last_m_off: usize, max_offset: usize) -> i32 {
    if m_len < 2 || (m_len == 2 && m_off > M2_MAX_OFFSET) || m_off > max_offset {
        return -1;
    }

    let adjusted = m_len - 2 - if m_off > M2_MAX_OFFSET { 1 } else { 0 };

    let mut b: i32 = if m_off == last_m_off {
        1 + 2
    } else {
        let mut bits = 1 + 10;
        let mut off = (m_off - 1) >> 8;
        while off > 0 {
            bits += 2;
            off >>= 1;
        }
        bits
    };

    b += 2;
    if adjusted < 3 {
        return b;
    }
    let mut rem = adjusted - 3;
    loop {
        b += 2;
        rem >>= 1;
        if rem == 0 {
            break;
        }
    }

    b
}

// ---------------------------------------------------------------------------
// Public API: Compress
// ---------------------------------------------------------------------------

/// Compress data using NRV2B-99 at the given level (1-10).
///
/// Level 5 matches the commercial flasher default.
pub fn nrv2b_compress(src: &[u8], level: u32) -> Result<Vec<u8>, Nrv2bError> {
    let cfg = get_config(level)?;

    if src.is_empty() {
        let mut w = BitWriter::new(16);
        code_eof(&mut w);
        return Ok(w.into_vec());
    }

    let mut w = BitWriter::new(src.len() + src.len() / 8 + 256);
    let mut mf = MatchFinder::new(src.len(), cfg.max_offset);

    let mut pos = 0usize;
    let mut lit_start = 0usize;
    let mut lit_len = 0usize;
    let mut last_m_off = 1usize;

    while pos < src.len() {
        let (m_len, m_off) = mf.find_best_match(src, pos, cfg.max_chain, cfg.nice_length, cfg.max_offset);

        if pos + 2 < src.len() {
            mf.insert(src, pos);
        }

        if m_len < 2 {
            lit_len += 1;
            pos += 1;
            continue;
        }

        // Lazy match evaluation
        if cfg.try_lazy > 0 && m_len < cfg.max_lazy && m_off != last_m_off {
            let l1 = len_of_coded_match(m_len, m_off, last_m_off, cfg.max_offset);
            if l1 > 0 {
                // Try one position ahead
                let (m_len2, m_off2) = mf.find_best_match(src, pos + 1, cfg.max_chain, cfg.nice_length, cfg.max_offset);

                if m_len2 >= 2 {
                    let l2 = len_of_coded_match(m_len2, m_off2, last_m_off, cfg.max_offset);
                    if l2 >= 0 && l1 + (1 + m_len2 as i32 - m_len as i32) * 5 > l2 + 9 {
                        // Lazy match is better: emit current byte as literal, use lazy match
                        lit_len += 1;
                        pos += 1;
                        continue;
                    }
                }
            }
        }

        // Emit pending literals
        code_run(&mut w, src, lit_start, lit_len);

        // Clamp match length
        let actual_len = m_len.min(MAX_MATCH);

        // Emit match
        code_match(&mut w, actual_len, m_off, &mut last_m_off);

        // Insert hash entries for the match body
        for i in 1..actual_len {
            if pos + i + 2 < src.len() {
                mf.insert(src, pos + i);
            }
        }

        pos += actual_len;
        lit_start = pos;
        lit_len = 0;
    }

    // Emit remaining literals
    code_run(&mut w, src, lit_start, lit_len);

    // EOF marker
    code_eof(&mut w);

    Ok(w.into_vec())
}

// ---------------------------------------------------------------------------
// Public API: Decompress
// ---------------------------------------------------------------------------

/// Decompress NRV2B-compressed data.
///
/// `max_output` is the maximum expected output size (prevents runaway
/// decompression from malformed data).
pub fn nrv2b_decompress(src: &[u8], max_output: usize) -> Result<Vec<u8>, Nrv2bError> {
    let mut r = BitReader::new(src);
    let mut dst = Vec::with_capacity(max_output.min(src.len() * 4));
    let mut last_m_off: usize = 1;

    loop {
        // Literal run: while bit is 1, copy literal bytes
        while r.get_bit()? == 1 {
            if dst.len() >= max_output {
                return Err(Nrv2bError::OutputOverrun { max: max_output });
            }
            let b = r.get_byte()?;
            dst.push(b);
        }

        // Decode match offset
        let mut m_off: usize = 1;
        loop {
            m_off = m_off * 2 + r.get_bit()? as usize;
            if m_off > 0xFF_FFFF + 3 {
                return Err(Nrv2bError::LookbehindOverrun {
                    offset: m_off,
                    position: dst.len(),
                });
            }
            if r.get_bit()? == 1 {
                break;
            }
        }

        if m_off == 2 {
            m_off = last_m_off;
        } else {
            let byte = r.get_byte()? as usize;
            m_off = (m_off - 3) * 256 + byte;
            if m_off == 0xFFFF_FFFF {
                break; // EOF
            }
            m_off += 1;
            last_m_off = m_off;
        }

        // Decode match length
        let mut m_len: usize = r.get_bit()? as usize;
        m_len = m_len * 2 + r.get_bit()? as usize;

        if m_len == 0 {
            m_len = 1;
            loop {
                m_len = m_len.saturating_mul(2).saturating_add(r.get_bit()? as usize);
                if m_len >= max_output {
                    return Err(Nrv2bError::OutputOverrun { max: max_output });
                }
                if r.get_bit()? == 1 {
                    break;
                }
            }
            m_len += 2;
        }

        // Far match adjustment
        m_len += if m_off > M2_MAX_OFFSET { 1 } else { 0 };

        // Copy match
        if m_off > dst.len() {
            return Err(Nrv2bError::LookbehindOverrun {
                offset: m_off,
                position: dst.len(),
            });
        }
        if m_len + 1 > max_output.saturating_sub(dst.len()) {
            return Err(Nrv2bError::OutputOverrun { max: max_output });
        }

        let src_start = dst.len() - m_off;
        for i in 0..=m_len {
            let b = dst[src_start + i];
            dst.push(b);
        }
    }

    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_empty() {
        let compressed = nrv2b_compress(b"", 5).unwrap();
        let decompressed = nrv2b_decompress(&compressed, 1024).unwrap();
        assert!(decompressed.is_empty());
    }

    #[test]
    fn roundtrip_hello() {
        let data = b"Hello, World!";
        let compressed = nrv2b_compress(data, 5).unwrap();
        let decompressed = nrv2b_decompress(&compressed, 1024).unwrap();
        assert_eq!(&decompressed, data);
    }

    #[test]
    fn roundtrip_repeated() {
        let data = b"ABCABCABCABCABCABCABC";
        let compressed = nrv2b_compress(data, 5).unwrap();
        assert!(compressed.len() < data.len(), "should compress repeated data");
        let decompressed = nrv2b_decompress(&compressed, 1024).unwrap();
        assert_eq!(&decompressed, data);
    }

    #[test]
    fn roundtrip_zeros() {
        let data = vec![0u8; 4096];
        let compressed = nrv2b_compress(&data, 5).unwrap();
        assert!(compressed.len() < 100, "4K zeros should compress very well, got {} bytes", compressed.len());
        let decompressed = nrv2b_decompress(&compressed, 8192).unwrap();
        assert_eq!(decompressed, data);
    }

    #[test]
    fn roundtrip_random_ish() {
        let mut data = vec![0u8; 10000];
        let mut rng = 42u64;
        for b in data.iter_mut() {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            *b = (rng >> 33) as u8;
        }
        let compressed = nrv2b_compress(&data, 5).unwrap();
        let decompressed = nrv2b_decompress(&compressed, data.len() * 2).unwrap();
        assert_eq!(decompressed, data);
    }

    #[test]
    fn roundtrip_calibration_like() {
        // Simulated calibration data: mostly 0xFF padding with some structured data
        let mut data = vec![0xFFu8; 192 * 1024];
        // Sprinkle in some "table" data
        for i in (0..data.len()).step_by(256) {
            for j in 0..16 {
                data[i + j] = (i / 256 + j) as u8;
            }
        }
        let compressed = nrv2b_compress(&data, 5).unwrap();
        assert!(compressed.len() < data.len() / 2, "calibration-like data should compress well");
        let decompressed = nrv2b_decompress(&compressed, data.len() * 2).unwrap();
        assert_eq!(decompressed, data);
    }

    #[test]
    fn roundtrip_all_levels() {
        let data = b"The quick brown fox jumps over the lazy dog. ".repeat(100);
        for level in 1..=10 {
            let compressed = nrv2b_compress(&data, level).unwrap();
            let decompressed = nrv2b_decompress(&compressed, data.len() * 2).unwrap();
            assert_eq!(decompressed, data, "roundtrip failed at level {level}");
        }
    }

    #[test]
    fn invalid_level() {
        assert!(nrv2b_compress(b"test", 0).is_err());
        assert!(nrv2b_compress(b"test", 11).is_err());
    }

    #[test]
    fn decompress_output_limit() {
        let data = vec![0u8; 4096];
        let compressed = nrv2b_compress(&data, 5).unwrap();
        let result = nrv2b_decompress(&compressed, 100);
        assert!(result.is_err());
    }
}
