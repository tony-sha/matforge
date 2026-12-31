// Pure-Node JSON-RPC 2.0 stdio MCP server powered by matforge.wasm.
// Enforces 8 MiB raw-byte line limit, strict --root containment, symlink rejection,
// and lossless u64 seed strings.

import {
  ensureSafeDir,
  readCheckPackFromDir,
  readTextFileSafe,
  resolveUnderRoot,
  safeWriteFile,
  scrubHostPaths,
  validateNoSymlinkOrTraversal,
} from "./path-guard.mjs";
import { MAX_SCRIPT_BYTES, validateSeedString } from "./wasm-runtime.mjs";

export const MAX_JSON_BYTES = 8 * 1024 * 1024;
const PROTOCOL_VERSION = "2024-11-05";
const utf8Fatal = new TextDecoder("utf-8", { fatal: true });

/**
 * Rewrites bare unsigned integer values for the JSON property `"seed"` into
 * decimal strings BEFORE `JSON.parse` so values > 2^53 - 1 (up to u64::MAX)
 * never lose precision through IEEE-754 float64.
 */
function quoteBareSeedIntegers(raw) {
  let out = "";
  let i = 0;
  const n = raw.length;
  let inString = false;
  let lastStringStart = -1;
  let lastStringValue = "";
  let pendingSeedValue = false;

  while (i < n) {
    const ch = raw[i];
    if (inString) {
      if (ch === "\\") {
        out += raw.slice(i, Math.min(i + 2, n));
        i += 2;
        continue;
      }
      if (ch === '"') {
        lastStringValue = raw.slice(lastStringStart + 1, i);
        inString = false;
        out += ch;
        i++;
        continue;
      }
      out += ch;
      i++;
      continue;
    }

    if (ch === '"') {
      inString = true;
      lastStringStart = i;
      pendingSeedValue = false;
      out += ch;
      i++;
      continue;
    }

    if (ch === ":" && lastStringValue === "seed") {
      pendingSeedValue = true;
      lastStringValue = "";
      out += ch;
      i++;
      continue;
    }

    if (pendingSeedValue) {
      if (ch === " " || ch === "\t" || ch === "\r" || ch === "\n") {
        out += ch;
        i++;
        continue;
      }
      if (ch >= "0" && ch <= "9") {
        let j = i;
        while (j < n && raw[j] >= "0" && raw[j] <= "9") {
          j++;
        }
        const next = raw[j];
        // Only quote pure unsigned integer tokens (leave floats, exponents, etc. untouched).
        if (next !== "." && next !== "e" && next !== "E") {
          out += `"${raw.slice(i, j)}"`;
          i = j;
          pendingSeedValue = false;
          continue;
        }
      }
      pendingSeedValue = false;
    }

    if (ch !== " " && ch !== "\t" && ch !== "\r" && ch !== "\n") {
      lastStringValue = "";
    }
    out += ch;
    i++;
  }
  return out;
}

function jsonrpcResult(id, result) {
  return { jsonrpc: "2.0", id, result };
}

function jsonrpcError(id, code, message) {
  return { jsonrpc: "2.0", id, error: { code, message: scrubHostPaths(message) } };
}

function textResult(text, isError) {
  return {
    content: [{ type: "text", text: scrubHostPaths(text) }],
    isError: Boolean(isError),
  };
}

function toolsList() {
  return {
    tools: [
      {
        name: "matforge_spec",
        description: "Returns the compact matforge .mf DSL specification (<= 1,400 tokens).",
        inputSchema: {
          type: "object",
          properties: {},
          required: [],
        },
      },
      {
        name: "matforge_presets",
        description: "Lists all 12 built-in studio-quality procedural PBR presets.",
        inputSchema: {
          type: "object",
          properties: {},
          required: [],
        },
      },
      {
        name: "matforge_build",
        description:
          "Builds a seamless procedural PBR material set, runs all 4 PBR gates, and writes outputs under --root.",
        inputSchema: {
          type: "object",
          properties: {
            preset: { type: "string", description: "Built-in preset name" },
            file: { type: "string", description: "Path to .mf script relative to --root" },
            script: { type: "string", description: "Inline .mf DSL script text" },
            out: { type: "string", description: "Output directory relative to --root" },
            size: { type: "integer", description: "Power-of-2 resolution: 64..4096" },
            seed: {
              oneOf: [{ type: "string" }, { type: "integer" }],
              description: "Lossless deterministic u64 seed (decimal string or safe integer)",
            },
            target: {
              type: "string",
              description: "Target engine: ue5 (default), unity, godot, or gltf",
            },
            normal: { type: "string", description: "Normal map convention: dx or gl" },
            render: {
              type: "boolean",
              description: "Render studio preview PNGs (default true)",
            },
          },
          required: ["out"],
        },
      },
      {
        name: "matforge_check",
        description:
          "Re-validates an existing built material directory under --root against all 4 PBR gates.",
        inputSchema: {
          type: "object",
          properties: {
            dir: { type: "string", description: "Built material directory relative to --root" },
          },
          required: ["dir"],
        },
      },
    ],
  };
}

function handleToolCall(params, rootCanon, wasm) {
  if (!params || typeof params !== "object" || typeof params.name !== "string") {
    return { error: [-32602, "tools/call missing tool name"] };
  }
  const name = params.name;
  const args =
    params.arguments && typeof params.arguments === "object" && !Array.isArray(params.arguments)
      ? params.arguments
      : {};

  switch (name) {
    case "matforge_spec":
      return { value: textResult(wasm.spec(), false) };

    case "matforge_presets": {
      const compact = wasm.presets().map((p) => ({
        name: p.name,
        surface: p.surface,
        description: p.description,
      }));
      return { value: textResult(JSON.stringify(compact, null, 2) + "\n", false) };
    }

    case "matforge_build": {
      if (typeof args.out !== "string" || args.out.length === 0) {
        return { value: textResult("missing required argument 'out'", true) };
      }

      let outDir;
      try {
        outDir = resolveUnderRoot(rootCanon, args.out);
      } catch (err) {
        return { value: textResult(err.message, true) };
      }

      const hasPreset = typeof args.preset === "string";
      const hasScript = typeof args.script === "string";
      const hasFile = typeof args.file === "string";
      const sourceCount = (hasPreset ? 1 : 0) + (hasScript ? 1 : 0) + (hasFile ? 1 : 0);
      if (sourceCount === 0) {
        return {
          value: textResult("provide one of 'preset', 'file', or 'script'", true),
        };
      }
      if (sourceCount > 1) {
        return {
          value: textResult("pass only one of 'preset', 'file', or 'script'", true),
        };
      }

      const req = {
        render: typeof args.render === "boolean" ? args.render : true,
      };
      if (args.render !== undefined && typeof args.render !== "boolean") {
        return { value: textResult("'render' must be a boolean", true) };
      }
      if (hasPreset) {
        req.preset = args.preset;
      } else if (hasScript) {
        if (Buffer.byteLength(args.script, "utf8") > MAX_SCRIPT_BYTES) {
          return {
            value: textResult(`script exceeds ${MAX_SCRIPT_BYTES} byte limit`, true),
          };
        }
        req.script = args.script;
      } else {
        try {
          const filePath = resolveUnderRoot(rootCanon, args.file);
          req.script = readTextFileSafe(filePath, MAX_SCRIPT_BYTES);
        } catch (err) {
          return { value: textResult(err.message, true) };
        }
      }

      if (args.size !== undefined && args.size !== null) {
        if (typeof args.size !== "number" || !Number.isInteger(args.size)) {
          return {
            value: textResult(
              "size must be a power-of-2 integer (64, 128, 256, 512, 1024, 2048, or 4096)",
              true
            ),
          };
        }
        req.size = args.size;
      }

      if (args.seed !== undefined && args.seed !== null) {
        try {
          req.seed = validateSeedString(args.seed);
        } catch (err) {
          return { value: textResult(err.message, true) };
        }
      }

      if (args.target !== undefined && args.target !== null) {
        if (typeof args.target !== "string") {
          return {
            value: textResult(
              "INVALID_TARGET: target must be 'ue5', 'unity', 'godot', or 'gltf'",
              true
            ),
          };
        }
        req.target = args.target;
      }

      if (args.normal !== undefined && args.normal !== null) {
        if (typeof args.normal !== "string") {
          return { value: textResult("normal must be 'dx' or 'gl'", true) };
        }
        req.normal = args.normal;
      }

      const built = wasm.buildPack(req);
      if (built.code === 2) {
        return { value: textResult(built.error, true) };
      }

      try {
        ensureSafeDir(outDir);
        for (const f of built.files) {
          safeWriteFile(outDir, f.name, f.data);
        }
      } catch (err) {
        return { value: textResult(err.message, true) };
      }

      return { value: textResult(built.specText, built.code !== 0) };
    }

    case "matforge_check": {
      if (typeof args.dir !== "string" || args.dir.length === 0) {
        return { value: textResult("missing required argument 'dir'", true) };
      }
      try {
        const dirPath = resolveUnderRoot(rootCanon, args.dir);
        const pack = readCheckPackFromDir(dirPath, rootCanon);
        const checked = wasm.checkPack(pack.specBytes, pack.files);
        if (checked.code === 2) {
          return { value: textResult(checked.error, true) };
        }
        return { value: textResult(checked.reportText, checked.code !== 0) };
      } catch (err) {
        return { value: textResult(err.message, true) };
      }
    }

    default:
      return { error: [-32601, `Unknown tool: ${name}`] };
  }
}

export function handleMessage(rawInput, rootCanon, wasm) {
  let rawText;
  if (rawInput instanceof Uint8Array) {
    if (rawInput.byteLength > MAX_JSON_BYTES) {
      return jsonrpcError(null, -32700, "Parse error: request exceeds 8 MiB limit");
    }
    try {
      rawText = utf8Fatal.decode(rawInput);
    } catch {
      return jsonrpcError(null, -32700, "Parse error: invalid UTF-8 byte sequence");
    }
  } else {
    rawText = String(rawInput);
    if (Buffer.byteLength(rawText, "utf8") > MAX_JSON_BYTES) {
      return jsonrpcError(null, -32700, "Parse error: request exceeds 8 MiB limit");
    }
  }

  const trimmed = rawText.trim();
  if (trimmed.length === 0) {
    return null;
  }

  let msg;
  try {
    msg = JSON.parse(quoteBareSeedIntegers(trimmed));
  } catch (err) {
    return jsonrpcError(
      null,
      -32700,
      `Parse error: ${err instanceof Error ? err.message : String(err)}`
    );
  }

  if (!msg || typeof msg !== "object" || Array.isArray(msg)) {
    return jsonrpcError(null, -32600, "Invalid Request: expected JSON object");
  }

  const hasId = Object.prototype.hasOwnProperty.call(msg, "id");
  const id = hasId ? msg.id : null;
  if (msg.jsonrpc !== "2.0") {
    return jsonrpcError(id, -32600, "Invalid Request: 'jsonrpc' must equal '2.0'");
  }
  if (typeof msg.method !== "string" || msg.method.length === 0) {
    return jsonrpcError(id, -32600, "Invalid Request: missing or invalid 'method'");
  }

  // JSON-RPC notifications (no id) get no response.
  if (!hasId) {
    return null;
  }

  switch (msg.method) {
    case "initialize":
      return jsonrpcResult(id, {
        protocolVersion: PROTOCOL_VERSION,
        capabilities: { tools: {} },
        serverInfo: {
          name: "matforge",
          version: wasm.version(),
        },
      });
    case "ping":
      return jsonrpcResult(id, {});
    case "tools/list":
      return jsonrpcResult(id, toolsList());
    case "tools/call": {
      const outcome = handleToolCall(msg.params ?? {}, rootCanon, wasm);
      if (outcome.error) {
        return jsonrpcError(id, outcome.error[0], outcome.error[1]);
      }
      return jsonrpcResult(id, outcome.value);
    }
    default:
      return jsonrpcError(id, -32601, `Method not found: ${msg.method}`);
  }
}

export async function serveStdio(rootDir, wasm, input = process.stdin, output = process.stdout) {
  validateNoSymlinkOrTraversal(rootDir);
  ensureSafeDir(rootDir);
  const rootCanon = resolveUnderRoot(rootDir, ".");

  const writeResponse = (resp) => {
    if (resp !== null) {
      output.write(JSON.stringify(resp) + "\n");
    }
  };

  let chunks = [];
  let lineBytes = 0;
  let exceeded = false;

  const flushLine = () => {
    if (exceeded) {
      chunks = [];
      lineBytes = 0;
      exceeded = false;
      writeResponse(jsonrpcError(null, -32700, "Parse error: request exceeds 8 MiB limit"));
      return;
    }
    if (lineBytes === 0) {
      return;
    }
    const lineBuf = Buffer.concat(chunks, lineBytes);
    chunks = [];
    lineBytes = 0;
    const raw = new Uint8Array(lineBuf.buffer, lineBuf.byteOffset, lineBuf.byteLength);
    writeResponse(handleMessage(raw, rootCanon, wasm));
  };

  await new Promise((resolveDone, rejectDone) => {
    input.on("data", (data) => {
      const buf = Buffer.isBuffer(data) ? data : Buffer.from(data);
      let start = 0;
      while (start < buf.length) {
        const nl = buf.indexOf(0x0a, start);
        if (nl === -1) {
          const piece = buf.subarray(start);
          lineBytes += piece.length;
          if (lineBytes > MAX_JSON_BYTES) {
            exceeded = true;
            chunks = [];
          } else if (!exceeded) {
            chunks.push(piece);
          }
          break;
        }
        const piece = buf.subarray(start, nl);
        lineBytes += piece.length;
        if (lineBytes > MAX_JSON_BYTES) {
          exceeded = true;
          chunks = [];
        } else if (!exceeded) {
          chunks.push(piece);
        }
        flushLine();
        start = nl + 1;
      }
    });
    input.on("end", () => {
      if (lineBytes > 0 || exceeded) {
        flushLine();
      }
      resolveDone();
    });
    input.on("error", rejectDone);
  });
}
