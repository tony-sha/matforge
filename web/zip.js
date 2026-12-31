// Pure-JS zero-dependency ZIP writer (STORE method 0 + IEEE 802.3 CRC32).
// Ideal for already-compressed PNG / GLB / JSON material packs.

const CRC_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let j = 0; j < 8; j++) {
    c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[i] = c >>> 0;
}

export function crc32(bytes) {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.byteLength; i++) {
    c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

const UTF8 = new TextEncoder();

function dosDateTime(date = new Date()) {
  const year = Math.max(1980, date.getFullYear());
  const month = date.getMonth() + 1;
  const day = date.getDate();
  const hours = date.getHours();
  const minutes = date.getMinutes();
  const seconds = Math.floor(date.getSeconds() / 2);
  const dosTime = (hours << 11) | (minutes << 5) | seconds;
  const dosDate = ((year - 1980) << 9) | (month << 5) | day;
  return { dosTime, dosDate };
}

/**
 * Encodes an array of `{ name: string, data: Uint8Array }` into a valid ZIP byte buffer.
 */
export function buildZipBytes(entries) {
  const { dosTime, dosDate } = dosDateTime();
  const prepared = [];
  let localTotal = 0;
  let centralTotal = 0;

  for (const entry of entries) {
    const nameBytes = UTF8.encode(entry.name);
    const data = entry.data instanceof Uint8Array ? entry.data : new Uint8Array(entry.data);
    const crc = crc32(data);
    const offset = localTotal;
    localTotal += 30 + nameBytes.byteLength + data.byteLength;
    centralTotal += 46 + nameBytes.byteLength;
    prepared.push({ nameBytes, data, crc, offset });
  }

  const out = new Uint8Array(localTotal + centralTotal + 22);
  const dv = new DataView(out.buffer);
  let pos = 0;

  for (const f of prepared) {
    dv.setUint32(pos, 0x04034b50, true); // local file header sig
    dv.setUint16(pos + 4, 20, true); // version needed
    dv.setUint16(pos + 6, 0x0800, true); // UTF-8 filename flag
    dv.setUint16(pos + 8, 0, true); // compression: STORE
    dv.setUint16(pos + 10, dosTime, true);
    dv.setUint16(pos + 12, dosDate, true);
    dv.setUint32(pos + 14, f.crc, true);
    dv.setUint32(pos + 18, f.data.byteLength, true);
    dv.setUint32(pos + 22, f.data.byteLength, true);
    dv.setUint16(pos + 26, f.nameBytes.byteLength, true);
    dv.setUint16(pos + 28, 0, true); // extra len
    pos += 30;
    out.set(f.nameBytes, pos);
    pos += f.nameBytes.byteLength;
    out.set(f.data, pos);
    pos += f.data.byteLength;
  }

  const cdOffset = pos;
  for (const f of prepared) {
    dv.setUint32(pos, 0x02014b50, true); // central dir header sig
    dv.setUint16(pos + 4, 20, true); // version made by
    dv.setUint16(pos + 6, 20, true); // version needed
    dv.setUint16(pos + 8, 0x0800, true); // UTF-8 filename flag
    dv.setUint16(pos + 10, 0, true); // STORE
    dv.setUint16(pos + 12, dosTime, true);
    dv.setUint16(pos + 14, dosDate, true);
    dv.setUint32(pos + 16, f.crc, true);
    dv.setUint32(pos + 20, f.data.byteLength, true);
    dv.setUint32(pos + 24, f.data.byteLength, true);
    dv.setUint16(pos + 28, f.nameBytes.byteLength, true);
    dv.setUint16(pos + 30, 0, true); // extra len
    dv.setUint16(pos + 32, 0, true); // comment len
    dv.setUint16(pos + 34, 0, true); // disk start
    dv.setUint16(pos + 36, 0, true); // internal attrs
    dv.setUint32(pos + 38, 0, true); // external attrs
    dv.setUint32(pos + 42, f.offset, true);
    pos += 46;
    out.set(f.nameBytes, pos);
    pos += f.nameBytes.byteLength;
  }

  dv.setUint32(pos, 0x06054b50, true); // EOCD sig
  dv.setUint16(pos + 4, 0, true);
  dv.setUint16(pos + 6, 0, true);
  dv.setUint16(pos + 8, prepared.length, true);
  dv.setUint16(pos + 10, prepared.length, true);
  dv.setUint32(pos + 12, centralTotal, true);
  dv.setUint32(pos + 16, cdOffset, true);
  dv.setUint16(pos + 20, 0, true);

  return out;
}

export function createZipBlob(entries) {
  return new Blob([buildZipBytes(entries)], { type: "application/zip" });
}
