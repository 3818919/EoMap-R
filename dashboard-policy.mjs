// Current EasyPanel hosts can use this to prepare the HTTP module in a staged
// Docker context. The WebAssembly permission is scoped to map editor responses.
import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const original = `"script-src 'self'", "connect-src 'self'"`;
const updated = `mapEditor ? "script-src 'self' 'wasm-unsafe-eval'" : "script-src 'self'", "connect-src 'self'"`;

export function enableEditorWasm(source) {
  if (source.includes(updated)) return source;
  if (source.split(original).length !== 2 || !source.includes("const mapEditor =")) {
    throw new Error("The Dashboard policy changed. Check the map-editor response in dashboard/http.mjs.");
  }
  return source.replace(original, updated);
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  const stagedHandler = process.argv[2];
  if (!stagedHandler) throw new Error("Provide the staged dashboard/http.mjs path.");
  writeFileSync(stagedHandler, enableEditorWasm(readFileSync(stagedHandler, "utf8")));
}
