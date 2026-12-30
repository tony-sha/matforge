//! Pure-Rust zero-dependency PNG encoder (8-bit RGB, 8-bit RGBA, 16-bit Grayscale)
//! with adaptive Sub/Up/Paeth row filtering, RFC 1950/1951 LZ77 + fixed-Huffman zlib deflate,
//! IEEE CRC32, and a matching pure-Rust PNG decoder for self-checks and roundtrip tests.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorType {
    /// 8-bit RGB (3 bytes/pixel)
    Rgb8,
    /// 8-bit RGBA (4 bytes/pixel)
    Rgba8,
    /// 16-bit Grayscale big-endian (2 bytes/pixel)
    Gray16,
}

#[derive(Debug, Clone)]
pub struct DecodedPng {
    pub width: u32,
    pub height: u32,
    pub color_type: ColorType,
    /// Raw pixel bytes (RGB8: W*H*3, RGBA8: W*H*4, Gray16: W*H*2 big-endian).
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PngError(pub String);

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PNG error: {}", self.0)
    }
}

impl std::error::Error for PngError {}

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

// --- IEEE CRC32 ---
const fn make_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            if c & 1 != 0 {
                c = 0xEDB8_8320 ^ (c >> 1);
            } else {
                c >>= 1;
            }
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

const CRC_TABLE: [u32; 256] = make_crc_table();

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = CRC_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFFu32
}

pub fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for chunk in data.chunks(5552) {
        for &b in chunk {
            s1 += b as u32;
            s2 += s1;
        }
        s1 %= 65521;
        s2 %= 65521;
    }
    (s2 << 16) | s1
}

fn write_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

#[inline]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let ai = a as i32;
    let bi = b as i32;
    let ci = c as i32;
    let p = ai + bi - ci;
    let pa = (p - ai).abs();
    let pb = (p - bi).abs();
    let pc = (p - ci).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Filters scanlines using adaptive Sub(1) / Up(2) / Paeth(4) selection (parallelized across cores).
fn filter_scanlines(raw: &[u8], width: usize, height: usize, bpp: usize) -> Vec<u8> {
    let stride = width * bpp;
    let out_stride = stride + 1;
    let mut filtered = vec![0u8; out_stride * height];
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(height.max(1));
    let chunk_rows = (height + threads - 1) / threads;

    std::thread::scope(|scope| {
        let chunks: Vec<&mut [u8]> = filtered.chunks_mut(chunk_rows * out_stride).collect();
        for (ti, chunk) in chunks.into_iter().enumerate() {
            let y_start = ti * chunk_rows;
            scope.spawn(move || {
                let rows = chunk.len() / out_stride;
                let mut cand = vec![0u8; stride];
                for ry in 0..rows {
                    let y = y_start + ry;
                    let row = &raw[y * stride..(y + 1) * stride];
                    let prev = if y == 0 {
                        None
                    } else {
                        Some(&raw[(y - 1) * stride..y * stride])
                    };
                    let dst = &mut chunk[ry * out_stride..(ry + 1) * out_stride];

                    // Filter 1: Sub (fast & very effective for PBR textures)
                    let mut sad1 = 0u64;
                    for i in 0..stride {
                        let a = if i >= bpp { row[i - bpp] } else { 0 };
                        let v = row[i].wrapping_sub(a);
                        cand[i] = v;
                        sad1 += (v as i8 as i32).unsigned_abs() as u64;
                    }
                    let mut best_type = 1u8;
                    let mut best_sad = sad1;
                    dst[1..].copy_from_slice(&cand);

                    // Filter 2: Up
                    if let Some(p) = prev {
                        let mut sad2 = 0u64;
                        for i in 0..stride {
                            let v = row[i].wrapping_sub(p[i]);
                            cand[i] = v;
                            sad2 += (v as i8 as i32).unsigned_abs() as u64;
                        }
                        if sad2 < best_sad {
                            best_sad = sad2;
                            best_type = 2;
                            dst[1..].copy_from_slice(&cand);
                        }

                        // Filter 4: Paeth
                        let mut sad4 = 0u64;
                        for i in 0..stride {
                            let a = if i >= bpp { row[i - bpp] } else { 0 };
                            let b = p[i];
                            let c = if i >= bpp { p[i - bpp] } else { 0 };
                            let v = row[i].wrapping_sub(paeth(a, b, c));
                            cand[i] = v;
                            sad4 += (v as i8 as i32).unsigned_abs() as u64;
                        }
                        if sad4 < best_sad {
                            best_type = 4;
                            dst[1..].copy_from_slice(&cand);
                        }
                    }

                    dst[0] = best_type;
                }
            });
        }
    });

    filtered
}

// --- RFC 1951 fixed-Huffman + LZ77 Deflate encoder ---
struct BitWriter {
    out: Vec<u8>,
    buf: u32,
    nbits: u8,
}

impl BitWriter {
    fn new(cap: usize) -> Self {
        Self {
            out: Vec::with_capacity(cap),
            buf: 0,
            nbits: 0,
        }
    }

    #[inline]
    fn write_bits(&mut self, val: u32, count: u8) {
        self.buf |= val << self.nbits;
        self.nbits += count;
        while self.nbits >= 8 {
            self.out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.nbits -= 8;
        }
    }

    #[inline]
    fn write_huff_msb(&mut self, code: u32, bits: u8) {
        let mut rev = 0u32;
        for i in 0..bits {
            if (code >> i) & 1 != 0 {
                rev |= 1 << (bits - 1 - i);
            }
        }
        self.write_bits(rev, bits);
    }

    fn flush(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push((self.buf & 0xFF) as u8);
        }
        self.out
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

#[inline]
fn write_fixed_lit(bw: &mut BitWriter, sym: u16) {
    if sym <= 143 {
        bw.write_huff_msb(0x30 + sym as u32, 8);
    } else if sym <= 255 {
        bw.write_huff_msb(0x190 + (sym - 144) as u32, 9);
    } else if sym <= 279 {
        bw.write_huff_msb((sym - 256) as u32, 7);
    } else {
        bw.write_huff_msb(0xC0 + (sym - 280) as u32, 8);
    }
}

fn write_match(bw: &mut BitWriter, length: usize, dist: usize) {
    let mut l_idx = 0usize;
    for i in (0..29).rev() {
        if length >= LEN_BASE[i] as usize {
            l_idx = i;
            break;
        }
    }
    write_fixed_lit(bw, 257 + l_idx as u16);
    let le = LEN_EXTRA[l_idx];
    if le > 0 {
        bw.write_bits((length - LEN_BASE[l_idx] as usize) as u32, le);
    }

    let mut d_idx = 0usize;
    for i in (0..30).rev() {
        if dist >= DIST_BASE[i] as usize {
            d_idx = i;
            break;
        }
    }
    bw.write_huff_msb(d_idx as u32, 5);
    let de = DIST_EXTRA[d_idx];
    if de > 0 {
        bw.write_bits((dist - DIST_BASE[d_idx] as usize) as u32, de);
    }
}

#[inline]
fn hash3(data: &[u8], i: usize) -> usize {
    let a = data[i] as u32;
    let b = data[i + 1] as u32;
    let c = data[i + 2] as u32;
    let h = ((a << 10) ^ (b << 5) ^ c).wrapping_mul(0x9E37_79B1);
    (h >> 18) as usize & 0x3FFF
}

/// Pure-Rust RFC 1950 zlib stream containing a single RFC 1951 fixed-Huffman LZ77 block.
pub fn zlib_compress_fixed(data: &[u8]) -> Vec<u8> {
    const WIN: usize = 32768;
    const HASH_SIZE: usize = 16384;
    let n = data.len();
    let mut head = vec![u32::MAX; HASH_SIZE];
    let mut prev = vec![u32::MAX; WIN];

    let mut bw2 = BitWriter::new(n / 2 + 64);
    // Zlib header: CMF=0x78 (deflate, 32K window), FLG=0x9C (FCHECK valid: 0x789C % 31 == 0)
    bw2.out.push(0x78);
    bw2.out.push(0x9C);
    // Deflate block header: BFINAL=1, BTYPE=01 (fixed Huffman)
    bw2.write_bits(1, 1);
    bw2.write_bits(1, 2);

    let mut pos = 0usize;
    while pos < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if pos + 3 <= n {
            let h = hash3(data, pos);
            let mut cand = head[h];
            prev[pos & (WIN - 1)] = cand;
            head[h] = pos as u32;

            let min_pos = pos.saturating_sub(WIN);
            let mut tries = 0usize;
            while cand != u32::MAX && (cand as usize) >= min_pos && tries < 16 {
                let c = cand as usize;
                let dist = pos - c;
                if dist > 0 && dist <= WIN {
                    let max_l = (n - pos).min(258);
                    let mut l = 0usize;
                    while l < max_l && data[c + l] == data[pos + l] {
                        l += 1;
                    }
                    if l >= 3 && l > best_len {
                        best_len = l;
                        best_dist = dist;
                        if l == 258 || l >= 64 {
                            break;
                        }
                    }
                }
                let next_c = prev[c & (WIN - 1)];
                if next_c == cand || (next_c != u32::MAX && next_c as usize >= c) {
                    break;
                }
                cand = next_c;
                tries += 1;
            }
        }

        if best_len >= 3 {
            write_match(&mut bw2, best_len, best_dist);
            // Insert intermediate positions into hash chain for better compression
            let step_end = (pos + best_len).min(n);
            for k in (pos + 1)..step_end {
                if k + 3 <= n {
                    let hk = hash3(data, k);
                    prev[k & (WIN - 1)] = head[hk];
                    head[hk] = k as u32;
                }
            }
            pos = step_end;
        } else {
            write_fixed_lit(&mut bw2, data[pos] as u16);
            pos += 1;
        }
    }

    // End of block (256)
    write_fixed_lit(&mut bw2, 256);
    let mut out = bw2.flush();
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

pub fn encode_rgb8(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, PngError> {
    let expected = width as usize * height as usize * 3;
    if rgb.len() != expected {
        return Err(PngError(format!(
            "RGB8 length mismatch: got {}, expected {}",
            rgb.len(),
            expected
        )));
    }
    Ok(encode_internal(width, height, 8, 2, 3, rgb))
}

pub fn encode_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, PngError> {
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(PngError(format!(
            "RGBA8 length mismatch: got {}, expected {}",
            rgba.len(),
            expected
        )));
    }
    Ok(encode_internal(width, height, 8, 6, 4, rgba))
}

pub fn encode_gray16(width: u32, height: u32, gray: &[u16]) -> Result<Vec<u8>, PngError> {
    let expected = width as usize * height as usize;
    if gray.len() != expected {
        return Err(PngError(format!(
            "Gray16 length mismatch: got {}, expected {}",
            gray.len(),
            expected
        )));
    }
    let mut raw = Vec::with_capacity(expected * 2);
    for &v in gray {
        raw.extend_from_slice(&v.to_be_bytes());
    }
    Ok(encode_internal(width, height, 16, 0, 2, &raw))
}

fn encode_internal(
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
    bpp: usize,
    raw: &[u8],
) -> Vec<u8> {
    let filtered = filter_scanlines(raw, width as usize, height as usize, bpp);
    let compressed = zlib_compress_fixed(&filtered);

    let mut out = Vec::with_capacity(compressed.len() + 64);
    out.extend_from_slice(&PNG_SIG);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(bit_depth);
    ihdr.push(color_type);
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &compressed);
    write_chunk(&mut out, b"IEND", &[]);
    out
}

// --- Pure-Rust PNG decoder (supports 8-bit RGB/RGBA & 16-bit Grayscale, stored/fixed/dynamic deflate) ---

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    fn ensure(&mut self, count: u8) {
        while self.bit_cnt < count && self.byte_pos < self.data.len() {
            self.bit_buf |= (self.data[self.byte_pos] as u64) << self.bit_cnt;
            self.byte_pos += 1;
            self.bit_cnt += 8;
        }
    }

    fn read_bits(&mut self, count: u8) -> Result<u32, PngError> {
        if count == 0 {
            return Ok(0);
        }
        self.ensure(count);
        if self.bit_cnt < count {
            return Err(PngError("unexpected EOF in deflate stream".into()));
        }
        let mask = (1u64 << count) - 1;
        let v = (self.bit_buf & mask) as u32;
        self.bit_buf >>= count;
        self.bit_cnt -= count;
        Ok(v)
    }

    fn align_byte(&mut self) {
        let drop = self.bit_cnt & 7;
        self.bit_buf >>= drop;
        self.bit_cnt -= drop;
    }

    fn read_byte_aligned(&mut self) -> Result<u8, PngError> {
        self.align_byte();
        Ok(self.read_bits(8)? as u8)
    }
}

struct HuffTable {
    max_len: u8,
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Result<Self, PngError> {
        let mut counts = [0u16; 16];
        let mut max_len = 0u8;
        for &l in lengths {
            if l > 15 {
                return Err(PngError("Huffman code length > 15".into()));
            }
            if l > 0 {
                counts[l as usize] += 1;
                if l > max_len {
                    max_len = l;
                }
            }
        }
        let mut offsets = [0usize; 16];
        let mut sum = 0usize;
        for len in 1..=15 {
            offsets[len] = sum;
            sum += counts[len] as usize;
        }
        let mut symbols = vec![0u16; sum];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                symbols[offsets[l as usize]] = sym as u16;
                offsets[l as usize] += 1;
            }
        }
        Ok(Self {
            max_len,
            counts,
            symbols,
        })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, PngError> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for len in 1..=self.max_len {
            code |= br.read_bits(1)? as i32;
            let count = self.counts[len as usize] as i32;
            if code - count < first {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(PngError("invalid Huffman code".into()))
    }
}

fn fixed_tables() -> Result<(HuffTable, HuffTable), PngError> {
    let mut ll = [0u8; 288];
    for l in &mut ll[0..144] {
        *l = 8;
    }
    for l in &mut ll[144..256] {
        *l = 9;
    }
    for l in &mut ll[256..280] {
        *l = 7;
    }
    for l in &mut ll[280..288] {
        *l = 8;
    }
    let dl = [5u8; 32];
    Ok((HuffTable::from_lengths(&ll)?, HuffTable::from_lengths(&dl)?))
}

fn dynamic_tables(br: &mut BitReader<'_>) -> Result<(HuffTable, HuffTable), PngError> {
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[ORDER[i]] = br.read_bits(3)? as u8;
    }
    let cl_tab = HuffTable::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lens = Vec::with_capacity(total);
    while lens.len() < total {
        let sym = cl_tab.decode(br)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens.last().ok_or_else(|| PngError("bad repeat code".into()))?;
                let rep = br.read_bits(2)? as usize + 3;
                for _ in 0..rep {
                    lens.push(prev);
                }
            }
            17 => {
                let rep = br.read_bits(3)? as usize + 3;
                lens.resize(lens.len() + rep, 0);
            }
            18 => {
                let rep = br.read_bits(7)? as usize + 11;
                lens.resize(lens.len() + rep, 0);
            }
            _ => return Err(PngError("invalid code length symbol".into())),
        }
    }
    if lens.len() < total {
        return Err(PngError("truncated Huffman tables".into()));
    }
    Ok((
        HuffTable::from_lengths(&lens[..hlit])?,
        HuffTable::from_lengths(&lens[hlit..total])?,
    ))
}

fn zlib_decompress(zdata: &[u8]) -> Result<Vec<u8>, PngError> {
    if zdata.len() < 6 {
        return Err(PngError("zlib stream too short".into()));
    }
    let cmf = zdata[0];
    let flg = zdata[1];
    if (cmf & 0x0F) != 8 || (((cmf as u16) << 8 | flg as u16) % 31) != 0 {
        return Err(PngError("invalid zlib header".into()));
    }
    if flg & 0x20 != 0 {
        return Err(PngError("preset dictionary not supported".into()));
    }
    let mut br = BitReader::new(&zdata[2..zdata.len() - 4]);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let l0 = br.read_byte_aligned()? as u16;
                let l1 = br.read_byte_aligned()? as u16;
                let len = (l1 << 8) | l0;
                let n0 = br.read_byte_aligned()? as u16;
                let n1 = br.read_byte_aligned()? as u16;
                let nlen = (n1 << 8) | n0;
                if len != !nlen {
                    return Err(PngError("stored block length mismatch".into()));
                }
                for _ in 0..len {
                    out.push(br.read_byte_aligned()?);
                }
            }
            1 | 2 => {
                let (ll_tab, d_tab) = if btype == 1 {
                    fixed_tables()?
                } else {
                    dynamic_tables(&mut br)?
                };
                loop {
                    let sym = ll_tab.decode(&mut br)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let li = (sym - 257) as usize;
                        if li >= 29 {
                            return Err(PngError("invalid length symbol".into()));
                        }
                        let length = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li])? as usize;
                        let di = d_tab.decode(&mut br)? as usize;
                        if di >= 30 {
                            return Err(PngError("invalid distance symbol".into()));
                        }
                        let dist = DIST_BASE[di] as usize + br.read_bits(DIST_EXTRA[di])? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err(PngError("invalid back-reference distance".into()));
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err(PngError("reserved deflate block type".into())),
        }
        if bfinal == 1 {
            break;
        }
    }
    let stored_adler = u32::from_be_bytes([
        zdata[zdata.len() - 4],
        zdata[zdata.len() - 3],
        zdata[zdata.len() - 2],
        zdata[zdata.len() - 1],
    ]);
    let calc = adler32(&out);
    if stored_adler != calc {
        return Err(PngError("zlib adler32 checksum mismatch".into()));
    }
    Ok(out)
}

pub fn decode(bytes: &[u8]) -> Result<DecodedPng, PngError> {
    if bytes.len() < 8 || bytes[..8] != PNG_SIG {
        return Err(PngError("invalid PNG signature".into()));
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type_byte = 0u8;
    let mut idat = Vec::new();
    let mut saw_ihdr = false;
    let mut saw_iend = false;

    while pos < bytes.len() {
        if pos + 8 > bytes.len() {
            return Err(PngError("truncated PNG chunk header".into()));
        }
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .ok_or_else(|| PngError("chunk length overflow".into()))?;
        if data_end + 4 > bytes.len() {
            return Err(PngError("truncated PNG chunk".into()));
        }
        let chunk_data = &bytes[data_start..data_end];
        let expected_crc = u32::from_be_bytes([
            bytes[data_end],
            bytes[data_end + 1],
            bytes[data_end + 2],
            bytes[data_end + 3],
        ]);
        let actual_crc = crc32(&bytes[pos + 4..data_end]);
        if actual_crc != expected_crc {
            return Err(PngError("PNG chunk CRC mismatch".into()));
        }

        match ctype {
            b"IHDR" => {
                if len != 13 {
                    return Err(PngError("invalid IHDR length".into()));
                }
                width = u32::from_be_bytes([chunk_data[0], chunk_data[1], chunk_data[2], chunk_data[3]]);
                height = u32::from_be_bytes([chunk_data[4], chunk_data[5], chunk_data[6], chunk_data[7]]);
                bit_depth = chunk_data[8];
                color_type_byte = chunk_data[9];
                if chunk_data[10] != 0 || chunk_data[11] != 0 || chunk_data[12] != 0 {
                    return Err(PngError("unsupported PNG compression/filter/interlace".into()));
                }
                saw_ihdr = true;
            }
            b"IDAT" => idat.extend_from_slice(chunk_data),
            b"IEND" => {
                if len != 0 || expected_crc != 0xAE42_6082 {
                    return Err(PngError("invalid IEND chunk".into()));
                }
                if data_end + 4 != bytes.len() {
                    return Err(PngError("trailing bytes after IEND chunk".into()));
                }
                saw_iend = true;
                pos = data_end + 4;
                break;
            }
            _ => {}
        }
        pos = data_end + 4;
    }

    if !saw_iend {
        return Err(PngError("missing required IEND chunk".into()));
    }
    if pos != bytes.len() {
        return Err(PngError("trailing bytes after PNG stream".into()));
    }

    if !saw_ihdr || width == 0 || height == 0 {
        return Err(PngError("missing valid IHDR chunk".into()));
    }
    if width > 8192 || height > 8192 {
        return Err(PngError("PNG dimensions exceed 8192 limit".into()));
    }

    let (color_type, bpp) = match (bit_depth, color_type_byte) {
        (8, 2) => (ColorType::Rgb8, 3usize),
        (8, 6) => (ColorType::Rgba8, 4usize),
        (16, 0) => (ColorType::Gray16, 2usize),
        _ => {
            return Err(PngError(format!(
                "unsupported PNG format: bit_depth={} color_type={}",
                bit_depth, color_type_byte
            )))
        }
    };

    let filtered = zlib_decompress(&idat)?;
    let stride = width as usize * bpp;
    let expected_len = (stride + 1) * height as usize;
    if filtered.len() != expected_len {
        return Err(PngError(format!(
            "decompressed length mismatch: got {}, expected {}",
            filtered.len(),
            expected_len
        )));
    }

    let mut data = vec![0u8; stride * height as usize];
    for y in 0..height as usize {
        let ftype = filtered[y * (stride + 1)];
        let src = &filtered[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let row_start = y * stride;
        for i in 0..stride {
            let a = if i >= bpp { data[row_start + i - bpp] } else { 0 };
            let b = if y > 0 { data[row_start - stride + i] } else { 0 };
            let c = if y > 0 && i >= bpp {
                data[row_start - stride + i - bpp]
            } else {
                0
            };
            data[row_start + i] = match ftype {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add(((a as u16 + b as u16) >> 1) as u8),
                4 => src[i].wrapping_add(paeth(a, b, c)),
                _ => return Err(PngError(format!("invalid PNG filter type {}", ftype))),
            };
        }
    }

    Ok(DecodedPng {
        width,
        height,
        color_type,
        data,
    })
}
