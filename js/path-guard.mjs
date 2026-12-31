// Strict pure-Node filesystem safety guard mirroring src/path_guard.rs.
// Rejects symlinks (ancestor & leaf via lstatSync), '..' traversal, NUL bytes,
// and --root escapes; provides atomic safe writes and host-path scrubbing.

import { randomBytes } from "node:crypto";
import {
  closeSync,
  constants as fsConstants,
  lstatSync,
  mkdirSync,
  openSync,
  readSync,
  realpathSync,
  renameSync,
  unlinkSync,
  writeSync,
} from "node:fs";
import path from "node:path";

const MACOS_TOP_ALIASES = new Set(["/tmp", "/var", "/etc"]);
const MAX_SPEC_BYTES = 4 * 1024 * 1024;
const MAX_PNG_BYTES = 128 * 1024 * 1024;
const O_NOFOLLOW = fsConstants.O_NOFOLLOW ?? 0;

export class PathGuardError extends Error {
  constructor(code, message) {
    super(`${code}: ${scrubHostPaths(message)}`);
    this.name = "PathGuardError";
    this.code = code;
  }
}

export function scrubHostPaths(text) {
  if (typeof text !== "string" || text.length === 0) {
    return "";
  }
  return text
    .replace(/\/(?:private\/)?(?:Users|home)\/[^\s'"`)\]}:,;]+/g, "<redacted-path>")
    .replace(/[A-Za-z]:\\Users\\[^\s'"`)\]}:,;]+/g, "<redacted-path>");
}

function isInside(child, parent) {
  if (child === parent) {
    return true;
  }
  const prefix = parent.endsWith(path.sep) ? parent : parent + path.sep;
  return child.startsWith(prefix);
}

function splitAbsoluteComponents(inputPath) {
  const parsed = path.parse(inputPath);
  const root = parsed.root;
  const rest = inputPath.slice(root.length);
  const parts = rest.split(/[\\/]+/).filter((seg) => seg.length > 0);
  return { root, parts };
}

function hasParentDirSegment(inputPath) {
  const parts = inputPath.split(/[\\/]+/);
  return parts.some((seg) => seg === "..");
}

function tryLstat(p) {
  try {
    return lstatSync(p);
  } catch (err) {
    if (err && err.code === "ENOENT") {
      return null;
    }
    throw err;
  }
}

function safeRealpath(p, errCode = "IO_ERROR") {
  try {
    return realpathSync(p);
  } catch (err) {
    throw new PathGuardError(
      errCode,
      `cannot resolve path: ${err instanceof Error ? err.message : String(err)}`
    );
  }
}

export function validateSafeFilename(filename) {
  if (
    typeof filename !== "string" ||
    filename.length === 0 ||
    filename === "." ||
    filename === ".." ||
    filename.includes("/") ||
    filename.includes("\\") ||
    filename.includes("..") ||
    filename.includes("\0") ||
    /[\x00-\x1f\x7f]/.test(filename)
  ) {
    throw new PathGuardError(
      "SYMLINK_ESCAPE",
      `unsafe filename '${scrubHostPaths(String(filename))}'`
    );
  }
}

export function validateNoSymlinkOrTraversal(inputPath) {
  if (typeof inputPath !== "string" || inputPath.length === 0) {
    throw new PathGuardError("INVALID_PATH", "path is empty");
  }
  if (inputPath.includes("\0")) {
    throw new PathGuardError("INVALID_PATH", "NUL byte in path is forbidden");
  }
  if (hasParentDirSegment(inputPath)) {
    throw new PathGuardError("SYMLINK_ESCAPE", "path traversal '..' is forbidden");
  }

  // Normalize redundant '.' and repeated separators without collapsing '..' (already rejected)
  // while keeping the distinction between whether the final target is a macOS OS alias.
  const isAbs = path.isAbsolute(inputPath);
  const fullTarget = isAbs ? path.normalize(inputPath) : path.join(process.cwd(), inputPath);
  const { root, parts } = splitAbsoluteComponents(fullTarget);

  let cur = root;
  // Walk root-relative components, checking relative prefix when inputPath is relative
  // (plus absolute ancestors so a symlinked ancestor directory cannot hide escapes).
  for (let i = 0; i < parts.length; i++) {
    const seg = parts[i];
    if (seg === ".") {
      continue;
    }
    cur = path.join(cur, seg);
    const isFinal = i === parts.length - 1;
    // Mirror src/path_guard.rs: allow macOS top-level OS aliases (/tmp, /var, /etc)
    // only when they are not the final target path itself.
    if (process.platform === "darwin" && !isFinal && MACOS_TOP_ALIASES.has(cur)) {
      continue;
    }
    const st = tryLstat(cur);
    if (!st) {
      break;
    }
    if (st.isSymbolicLink()) {
      throw new PathGuardError(
        "SYMLINK_ESCAPE",
        `symlink component is forbidden: ${scrubHostPaths(cur)}`
      );
    }
  }
}

export function resolveUnderRoot(rootDir, candidate) {
  if (typeof candidate !== "string" || candidate.length === 0) {
    throw new PathGuardError("INVALID_PATH", "path is empty");
  }
  if (candidate.includes("\0")) {
    throw new PathGuardError("INVALID_PATH", "NUL byte in path is forbidden");
  }
  if (hasParentDirSegment(candidate)) {
    throw new PathGuardError("SYMLINK_ESCAPE", "path traversal '..' is forbidden");
  }

  validateNoSymlinkOrTraversal(rootDir);
  const rootCanon = safeRealpath(rootDir, "INVALID_ROOT");
  const joined = path.isAbsolute(candidate)
    ? path.normalize(candidate)
    : path.join(rootCanon, candidate);

  if (!isInside(joined, rootCanon)) {
    throw new PathGuardError("SYMLINK_ESCAPE", "path escapes configured root");
  }

  const rel = path.relative(rootCanon, joined);
  if (rel.length > 0) {
    const segments = rel.split(path.sep).filter((s) => s.length > 0 && s !== ".");
    let cur = rootCanon;
    for (const seg of segments) {
      if (seg === "..") {
        throw new PathGuardError("SYMLINK_ESCAPE", "path traversal '..' is forbidden");
      }
      cur = path.join(cur, seg);
      const st = tryLstat(cur);
      if (!st) {
        break;
      }
      if (st.isSymbolicLink()) {
        throw new PathGuardError("SYMLINK_ESCAPE", "symlink is forbidden inside root");
      }
    }
  }

  const existing = tryLstat(joined);
  if (existing) {
    const joinedCanon = safeRealpath(joined, "SYMLINK_ESCAPE");
    if (!isInside(joinedCanon, rootCanon)) {
      throw new PathGuardError("SYMLINK_ESCAPE", "resolved path escapes configured root");
    }
    return joinedCanon;
  }

  return joined;
}

export function ensureSafeDir(dirPath) {
  validateNoSymlinkOrTraversal(dirPath);
  const existing = tryLstat(dirPath);
  if (existing) {
    if (existing.isSymbolicLink()) {
      throw new PathGuardError("SYMLINK_ESCAPE", "output directory is a symlink");
    }
    if (!existing.isDirectory()) {
      throw new PathGuardError("INVALID_PATH", "output path is not a directory");
    }
    return;
  }
  try {
    mkdirSync(dirPath, { recursive: true });
  } catch (err) {
    throw new PathGuardError(
      "IO_ERROR",
      `cannot create directory: ${err instanceof Error ? err.message : String(err)}`
    );
  }
  const created = tryLstat(dirPath);
  if (!created || created.isSymbolicLink() || !created.isDirectory()) {
    throw new PathGuardError("SYMLINK_ESCAPE", "created output directory failed safety check");
  }
}

export function validateReadFileInDir(dirPath, filename, rootDir = null) {
  validateSafeFilename(filename);
  validateNoSymlinkOrTraversal(dirPath);

  const dirCanon = safeRealpath(dirPath, "IO_ERROR");
  let rootCanon = null;
  if (rootDir !== null) {
    validateNoSymlinkOrTraversal(rootDir);
    rootCanon = safeRealpath(rootDir, "INVALID_ROOT");
    if (!isInside(dirCanon, rootCanon)) {
      throw new PathGuardError("SYMLINK_ESCAPE", "directory escapes configured root");
    }
  }

  const full = path.join(dirCanon, filename);
  const st = tryLstat(full);
  if (!st) {
    throw new PathGuardError("IO_ERROR", `missing required file '${filename}'`);
  }
  if (st.isSymbolicLink()) {
    throw new PathGuardError("SYMLINK_ESCAPE", `symlink file is forbidden: '${filename}'`);
  }
  if (!st.isFile()) {
    throw new PathGuardError("INVALID_PATH", `path is not a regular file: '${filename}'`);
  }

  const fileCanon = safeRealpath(full, "SYMLINK_ESCAPE");
  if (!isInside(fileCanon, dirCanon)) {
    throw new PathGuardError("SYMLINK_ESCAPE", `file escapes directory: '${filename}'`);
  }
  if (rootCanon !== null && !isInside(fileCanon, rootCanon)) {
    throw new PathGuardError("SYMLINK_ESCAPE", `file escapes configured root: '${filename}'`);
  }
  return fileCanon;
}

export function readFileBytesSafe(filePath, maxBytes = MAX_PNG_BYTES) {
  validateNoSymlinkOrTraversal(filePath);
  const st = tryLstat(filePath);
  if (!st) {
    throw new PathGuardError("IO_ERROR", "file does not exist");
  }
  if (st.isSymbolicLink()) {
    throw new PathGuardError("SYMLINK_ESCAPE", "symlink file is forbidden");
  }
  if (!st.isFile()) {
    throw new PathGuardError("INVALID_PATH", "path is not a regular file");
  }
  if (st.size > maxBytes) {
    throw new PathGuardError("INVALID_PATH", `file exceeds ${maxBytes} byte limit`);
  }

  let fd = -1;
  try {
    fd = openSync(filePath, fsConstants.O_RDONLY | O_NOFOLLOW);
    const chunks = [];
    let total = 0;
    const chunkSize = 65536;
    while (true) {
      const buf = Buffer.allocUnsafe(chunkSize);
      const n = readSync(fd, buf, 0, chunkSize, null);
      if (n === 0) {
        break;
      }
      total += n;
      if (total > maxBytes) {
        throw new PathGuardError("INVALID_PATH", `file exceeds ${maxBytes} byte limit`);
      }
      chunks.push(buf.subarray(0, n));
    }
    const merged = Buffer.concat(chunks, total);
    return new Uint8Array(merged.buffer, merged.byteOffset, merged.byteLength);
  } catch (err) {
    if (err instanceof PathGuardError) {
      throw err;
    }
    if (err && err.code === "ELOOP") {
      throw new PathGuardError("SYMLINK_ESCAPE", "symlink file is forbidden");
    }
    throw new PathGuardError(
      "IO_ERROR",
      `cannot read file: ${err instanceof Error ? err.message : String(err)}`
    );
  } finally {
    if (fd >= 0) {
      closeSync(fd);
    }
  }
}

export function readTextFileSafe(filePath, maxBytes) {
  const bytes = readFileBytesSafe(filePath, maxBytes);
  return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
}

export function safeWriteFile(dirPath, filename, data) {
  validateSafeFilename(filename);
  validateNoSymlinkOrTraversal(dirPath);

  const bytes =
    data instanceof Uint8Array
      ? data
      : typeof data === "string"
        ? Buffer.from(data, "utf8")
        : (() => {
            throw new PathGuardError("INVALID_PATH", "invalid output data buffer");
          })();

  const full = path.join(dirPath, filename);
  const existing = tryLstat(full);
  if (existing) {
    if (existing.isSymbolicLink()) {
      throw new PathGuardError(
        "SYMLINK_ESCAPE",
        `refusing to overwrite symlink: '${filename}'`
      );
    }
    if (existing.isDirectory()) {
      throw new PathGuardError(
        "INVALID_PATH",
        `refusing to overwrite directory: '${filename}'`
      );
    }
  }

  const tmpName = `.matforge-tmp-${process.pid}-${randomBytes(6).toString("hex")}.tmp`;
  const tmpPath = path.join(dirPath, tmpName);
  let fd = -1;
  try {
    fd = openSync(
      tmpPath,
      fsConstants.O_WRONLY | fsConstants.O_CREAT | fsConstants.O_EXCL | O_NOFOLLOW,
      0o644
    );
    let offset = 0;
    while (offset < bytes.byteLength) {
      offset += writeSync(fd, bytes, offset, bytes.byteLength - offset);
    }
    closeSync(fd);
    fd = -1;

    // Re-check destination right before atomic rename.
    const beforeRename = tryLstat(full);
    if (beforeRename && beforeRename.isSymbolicLink()) {
      throw new PathGuardError(
        "SYMLINK_ESCAPE",
        `refusing to overwrite symlink: '${filename}'`
      );
    }
    renameSync(tmpPath, full);
    return full;
  } catch (err) {
    if (fd >= 0) {
      try {
        closeSync(fd);
      } catch {
        // ignore close failure during cleanup
      }
    }
    try {
      unlinkSync(tmpPath);
    } catch {
      // ignore missing temp file during cleanup
    }
    if (err instanceof PathGuardError) {
      throw err;
    }
    throw new PathGuardError(
      "IO_ERROR",
      `cannot write '${filename}': ${err instanceof Error ? err.message : String(err)}`
    );
  }
}

export function readCheckPackFromDir(dirPath, rootDir = null) {
  const specPath = validateReadFileInDir(dirPath, "material-spec.json", rootDir);
  const specBytes = readFileBytesSafe(specPath, MAX_SPEC_BYTES);
  let specText;
  try {
    specText = new TextDecoder("utf-8", { fatal: true }).decode(specBytes);
  } catch {
    throw new PathGuardError("INVALID_PATH", "material-spec.json is not valid UTF-8");
  }

  let spec;
  try {
    spec = JSON.parse(specText);
  } catch (err) {
    throw new PathGuardError(
      "INVALID_PATH",
      `invalid material-spec.json: ${err instanceof Error ? err.message : String(err)}`
    );
  }
  if (!spec || typeof spec !== "object" || typeof spec.name !== "string") {
    throw new PathGuardError("INVALID_PATH", "material-spec.json missing 'name'");
  }
  if (!spec.outputs || typeof spec.outputs !== "object" || Array.isArray(spec.outputs)) {
    throw new PathGuardError("INVALID_PATH", "material-spec.json missing 'outputs'");
  }

  const name = spec.name;
  const target =
    typeof spec.target === "string" ? spec.target.toLowerCase() : "ue5";
  const outputs = spec.outputs;

  const pickString = (key, fallback) =>
    typeof outputs[key] === "string" ? outputs[key] : fallback;

  const albedoRel = pickString("albedo", `${name}_albedo.png`);
  const normalRel = pickString("normal", `${name}_normal.png`);
  const heightRel = pickString("height", `${name}_height.png`);
  let packedRel;
  if (typeof outputs.maskMap === "string") {
    packedRel = outputs.maskMap;
  } else if (typeof outputs.metallicRoughness === "string") {
    packedRel = outputs.metallicRoughness;
  } else if (typeof outputs.orm === "string") {
    packedRel = outputs.orm;
  } else if (target === "unity") {
    packedRel = `${name}_maskmap.png`;
  } else if (target === "gltf") {
    packedRel = `${name}_metallic_roughness.png`;
  } else {
    packedRel = `${name}_orm.png`;
  }

  const requiredFiles = [albedoRel, normalRel, packedRel, heightRel];
  const files = [];
  for (const rel of requiredFiles) {
    const filePath = validateReadFileInDir(dirPath, rel, rootDir);
    files.push([rel, readFileBytesSafe(filePath, MAX_PNG_BYTES)]);
  }

  // Validate optional preview/auxiliary output files against symlinks/escapes too.
  for (const optKey of [
    "previewSphere",
    "previewTiled2x2",
    "previewQuad",
    "godotMaterial",
    "glb",
  ]) {
    if (typeof outputs[optKey] === "string") {
      validateReadFileInDir(dirPath, outputs[optKey], rootDir);
    }
  }

  return { specBytes, files };
}
