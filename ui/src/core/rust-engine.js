import wasmData from "../../../target/wasm32-unknown-unknown/release/eomap_rust.wasm?inline";

const base64 = wasmData.slice(wasmData.indexOf(",") + 1);
const binary = typeof Uint8Array.fromBase64 === "function"
  ? Uint8Array.fromBase64(base64)
  : decodeBase64(base64);

function decodeBase64(data) {
  const decoded = atob(data);
  const result = new Uint8Array(decoded.length);
  for (let i = 0; i < decoded.length; ++i) result[i] = decoded.charCodeAt(i);
  return result;
}
export const engine = new WebAssembly.Instance(new WebAssembly.Module(binary)).exports;
const utf8 = new TextDecoder();
const encoder = new TextEncoder();

function call(operation, input, argument = 0) {
  const view = input instanceof Uint8Array ? input : new Uint8Array(input);
  const address = engine.eomap_input(view.length);
  new Uint8Array(engine.memory.buffer, address, view.length).set(view);
  const code = engine.eomap_call(operation, argument);
  const output = new Uint8Array(
    engine.memory.buffer,
    engine.eomap_output_pointer(),
    engine.eomap_output_length()
  );
  if (code !== 0) throw new Error(utf8.decode(output));
  return output.slice();
}

export function readMap(buffer) {
  return JSON.parse(utf8.decode(call(0, buffer)));
}

export function writeMap(map) {
  return call(1, encoder.encode(JSON.stringify(map)));
}

export function indexEgf(buffer) {
  const entries = Object.entries(JSON.parse(utf8.decode(call(2, buffer))));
  return new Map(entries.map(([id, info]) => [Number(id), info]));
}

export function decodeDib(buffer) {
  return new Uint8ClampedArray(call(3, buffer));
}

export function floodRegion(map, layer, x, y) {
  const bytes = new ArrayBuffer(4 + 4 * map.tiles.length);
  const view = new DataView(bytes);
  view.setUint16(0, map.width, true);
  view.setUint16(2, map.height, true);
  for (let i = 0; i < map.tiles.length; ++i) {
    const tile = map.tiles[i];
    view.setInt32(4 + i * 4, (layer === 9 ? tile.spec : tile.gfx[layer]) ?? -1, true);
  }
  const vertices = call(4, bytes, y * map.width + x);
  const result = new DataView(vertices.buffer);
  return Array.from({ length: result.byteLength / 4 }, (_, i) => result.getUint32(i * 4, true));
}

export function resizeMap(map, width, height) {
  return JSON.parse(utf8.decode(call(5, encoder.encode(JSON.stringify(map)), (width << 16) | height)));
}
