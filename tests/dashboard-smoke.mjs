import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { cpSync, mkdtempSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { createFileStore } from "../../../game_server/deploy/easypanel/dashboard/files.mjs";
import { validateEmf } from "../../../game_server/deploy/easypanel/dashboard/emf.mjs";

const [chromePath, stagedContext] = process.argv.slice(2);
assert.ok(chromePath && stagedContext, "Usage: node dashboard-smoke.mjs CHROMIUM STAGED_DOCKER_CONTEXT");
const context = resolve(stagedContext);
const { createHandler } = await import(pathToFileURL(join(context, "dashboard/http.mjs")));
const root = mkdtempSync(join(tmpdir(), "eomap-dashboard-smoke-"));
const data = join(root, "data");
const maps = join(data, "maps");
const config = join(root, "config");
const quests = join(data, "quests");
const backups = join(root, "backups");
for (const dir of [maps, config, quests, backups]) mkdirSync(dir, { recursive: true });
const legacySource = resolve("game_server/data/maps/00034.emf");
const initialLegacy = readFileSync(legacySource);
cpSync(legacySource, join(maps, "00034.emf"));
const remaps = [];
const files = createFileStore({ config, data, maps, quests, backups });
const server = createServer(createHandler({
  files,
  authenticate: async (username, password) => username === "fixture" && password === "local-only" ? ["remap"] : [],
  authorized: async () => ["remap"],
  secureCookie: false,
  ready: () => true,
  apply: async (id) => { remaps.push(id); },
  audit: () => {},
  assets: {
    editor: join(context, "map-editor-web"),
    dashboard: join(context, "dashboard-web"),
    gfx: join(context, "gfx"),
  },
}));
let browser;
try {
  await new Promise((done, fail) => server.listen(0, "127.0.0.1", done).once("error", fail));
  const origin = "http://127.0.0.1:" + server.address().port;
  const editor = origin + "/map-editor/releases/0.0.0/";
  assert.equal((await fetch(editor)).status, 401);
  const login = await fetch(origin + "/api/dashboard/login", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ username: "fixture", password: "local-only" }),
  });
  assert.equal(login.status, 200);
  const [name, ...cookieParts] = login.headers.get("set-cookie").split(";")[0].split("=");
  const value = cookieParts.join("=");
  const headers = { Cookie: name + "=" + value };
  const page = await fetch(editor, { headers });
  assert.equal(page.status, 200);
  assert.match(page.headers.get("content-security-policy"), /script-src 'self' 'wasm-unsafe-eval';/);
  const api = await fetch(origin + "/api/dashboard/session", { headers });
  assert.match(api.headers.get("content-security-policy"), /script-src 'self';/);

  browser = await launchChrome(chromePath, root);
  await browser.send("Network.setCookie", { name, value, url: origin });
  await browser.send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  await browser.send("Page.navigate", { url: editor });
  const ready = await browser.run(async () => {
    const until = async (predicate, label) => {
      for (let time = 0; time < 600; ++time) {
        if (predicate()) return;
        await new Promise(resolve => setTimeout(resolve, 25));
      }
      throw new Error(label);
    };
    const app = () => document.getElementById("application");
    const button = action => document.querySelector(".legends-map-toolbar [data-action="+action+"]");
    const scene = () => app()?.editor?.game?.scene?.scenes.find(current => current.map);
    await until(() => app()?.validGfx() && button("open"), "Editor toolbar and graphics");
    button("open").click();
    await until(() => document.querySelector(".map-results button"), "Map list");
    document.querySelector(".map-results button").click();
    await until(() => scene()?.map && window.getLegendsMapTarget?.(), "Legacy map and lease");
    const palette = app().shadowRoot.querySelector("eomap-palette");
    const title = palette.shadowRoot.querySelector(".palette-title").getBoundingClientRect();
    const sidebar = app().shadowRoot.querySelector("eomap-sidebar");
    const menu = sidebar.shadowRoot.querySelector("eomap-sidebar-menubar");
    const hamburger = menu.shadowRoot.querySelector("#button").getBoundingClientRect();
    const draw = [...sidebar.shadowRoot.querySelectorAll("eomap-sidebar-button")].find(button => button.value === "draw").getBoundingClientRect();
    window.smoke = { until, app, button, scene, palette, menu };
    return { title: [title.x + title.width / 2, title.y + title.height / 2], hamburger: [hamburger.x + 12, hamburger.y + 12], drawX: draw.x };
  });
  assert(ready.hamburger[0] < ready.drawX);
  await browser.pointer("mousePressed", ...ready.hamburger);
  await browser.pointer("mouseReleased", ...ready.hamburger);
  assert.equal(await browser.run(() => window.smoke.menu.open), true);
  await browser.run(() => {
    const title = window.smoke.palette.shadowRoot.querySelector(".palette-title");
    window.smoke.events = [];
    for (const type of ["pointerdown", "pointermove", "pointerup", "gotpointercapture", "lostpointercapture"]) {
      title.addEventListener(type, event => window.smoke.events.push([type, event.clientX, event.clientY]));
    }
  });
  await browser.pointer("mouseMoved", ...ready.title);
  await browser.pointer("mousePressed", ...ready.title);
  await browser.pointer("mouseMoved", ready.title[0] - 130, ready.title[1] + 25);
  await browser.pointer("mouseReleased", ready.title[0] - 130, ready.title[1] + 25);
  const dragged = await browser.run(() => {
    const rect = window.smoke.palette.shadowRoot.querySelector(".palette-title").getBoundingClientRect();
    return [rect.x + rect.width / 2, rect.y + rect.height / 2];
  });
  assert(dragged[0] < ready.title[0] - 90 && dragged[1] > ready.title[1] + 10,
    JSON.stringify({ before: ready.title, after: dragged, events: await browser.run(() => window.smoke.events) }));
  await browser.run(async () => {
    const { until, app, button, scene, palette } = window.smoke;
    if (palette.shadowRoot.querySelector('button[aria-label="Animated Objects"]')) {
      throw new Error("Unexpected Animated Objects palette");
    }
    palette.shadowRoot.querySelector('button[aria-label="Objects"]').click();
    await until(() => scene().selectedLayer === 1, "Objects palette selection");
    palette.shadowRoot.querySelector('button[aria-label="Ground"]').click();
    await until(() => scene().selectedLayer === 0, "Ground palette selection");
    const map = scene().map;
    const prior = map.getDrawID(0, 0, 0);
    const next = prior === 1021 ? 723 : 1021;
    scene().currentPos = { x: 0, y: 0, valid: true };
    scene().doDrawCommand(next);
    scene().finalizeDraw();
    if (map.getDrawID(0, 0, 0) !== next) throw new Error("Draw command");
    app().undo();
    if (map.getDrawID(0, 0, 0) !== prior) throw new Error("Undo command");
    app().redo();
    if (map.getDrawID(0, 0, 0) !== next) throw new Error("Redo command");
    await until(() => !button("save").disabled, "Save enabled");
    button("save").click();
    await until(() => document.querySelector(".legends-map-toolbar [role=status]").textContent === "Saved to disk", "Save confirmation");
  });
  const edited = readFileSync(join(maps, "00034.emf"));
  assert.notDeepEqual(edited, initialLegacy);
  assert.deepEqual(validateEmf(edited, true).legacySigns, validateEmf(initialLegacy, true).legacySigns);
  assert.deepEqual(remaps, []);
  await browser.run(async () => {
    const { until, app, button } = window.smoke;
    button("history").click();
    await until(() => document.querySelector("dialog[open]"), "History opens");
    document.querySelector("dialog[open]").close();
    button("create").click();
    const form = document.querySelector(".new-map-dialog form");
    form.elements.id.value = 701;
    form.elements.name.value = "Rust editor smoke fixture";
    form.elements.width.value = 20;
    form.elements.height.value = 12;
    form.requestSubmit();
    await until(() => app().mapState.emf?.width === 20 && window.getLegendsMapTarget()?.id === "map/00701.emf", "Create map");
  });
  assert.deepEqual(remaps, ["map/00701.emf"]);
  assert.equal(readFileSync(join(maps, "00701.emf")).length, 61);
  assert.deepEqual(readFileSync(legacySource), initialLegacy);
  console.log("Dashboard smoke passed. Versioned editor, palette drag, layer selection, draw/undo/redo, save with preserved legacy signs, history and blank create/remap.");
} finally {
  browser?.close();
  await new Promise((done) => server.close(done));
  rmSync(root, { recursive: true, force: true });
}

async function launchChrome(executable, profile) {
  const child = spawn(executable, [
    "--headless", "--no-sandbox", "--disable-dev-shm-usage", "--disable-background-networking",
    "--enable-unsafe-swiftshader", "--use-angle=swiftshader", "--remote-debugging-pipe",
    "--user-data-dir=" + join(profile, "chrome"), "about:blank",
  ], { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] });
  const commands = new Map();
  let sequence = 0, attached, buffer = "";
  child.stdio[4].on("error", () => {});
  child.stdio[4].on("data", chunk => {
    buffer += chunk;
    let end;
    while ((end = buffer.indexOf("\0")) >= 0) {
      const response = JSON.parse(buffer.slice(0, end));
      buffer = buffer.slice(end + 1);
      const entry = commands.get(response.id);
      if (!entry) continue;
      commands.delete(response.id);
      if (response.error) entry.reject(new Error(entry.method + " · " + response.error.message));
      else entry.resolve(response.result);
    }
  });
  const failed = message => {
    for (const entry of commands.values()) entry.reject(new Error(message));
    commands.clear();
  };
  child.on("error", err => failed(err.message));
  child.on("exit", code => failed("Chromium exited with status " + code));
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++sequence;
    commands.set(id, { method, resolve, reject });
    child.stdio[3].write(JSON.stringify({ id, method, params, sessionId: attached }) + "\0");
  });
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  attached = (await send("Target.attachToTarget", { targetId, flatten: true })).sessionId;
  await send("Runtime.enable");
  await send("Page.enable");
  return {
    send,
    pointer(type, x, y) {
      return send("Input.dispatchMouseEvent", {
        type, x, y, button: type === "mouseMoved" ? "none" : "left",
        buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1,
      });
    },
    async run(fn) {
      const result = await send("Runtime.evaluate", {
        expression: "(" + fn.toString() + ")()", returnByValue: true, awaitPromise: true,
      });
      if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
      return result.result.value;
    },
    close() { child.kill(); },
  };
}
