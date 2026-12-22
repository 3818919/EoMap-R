import { EOBuilder } from "../core/data/eo-builder";
import { EOReader } from "../core/data/eo-reader";
import { EMF } from "../core/data/emf";
import { CHAR_MAX } from "../core/data/eo-numeric-limits";
import { MapState } from "../core/state/map-state";
import "./legends-map-editor.css";

function fromBase64(content) {
  return Uint8Array.from(atob(content), (character) => character.charCodeAt(0));
}

function toBase64(bytes) {
  let text = "";
  for (let offset = 0; offset < bytes.length; offset += 8192) {
    text += String.fromCharCode(...bytes.subarray(offset, offset + 8192));
  }
  return btoa(text);
}

function signState(map) {
  return JSON.stringify(map.tiles.flatMap(({ sign }, index) =>
    sign ? [[index % map.width, Math.floor(index / map.width), sign.title, sign.message]] : [],
  ));
}

export async function installLegendsMapEditor(application) {
  const { dashboardRequest, EditSession, describeLock, openHistory, chooseDraftAction } =
    await import(/* webpackIgnore: true */ "/legends-edit-session.js");
  const bar = document.createElement("div");
  bar.className = "legends-map-toolbar";
  bar.innerHTML = `
    <div class="map-file-actions">
      <button type="button" data-action="open">Open Map</button>
      <button type="button" class="primary" data-action="create">New Map</button>
    </div>
    <strong data-selected-map></strong>
    <span role="status" aria-live="polite"></span>
    <div class="map-actions">
      <button data-action="retry" hidden>Retry lock</button>
      <button data-action="properties">Map properties</button>
      <button data-action="history">History</button>
      <button data-action="close" hidden>Close map</button>
      <button class="primary" data-action="save">Save</button>
    </div>
  `;
  application.before(bar);
  document.body.classList.add("legends-map-page");
  const status = bar.querySelector('[role="status"]');
  const selected = bar.querySelector("[data-selected-map]");
  const controls = Object.fromEntries(
    [...bar.querySelectorAll("[data-action]")].map((button) => [button.dataset.action, button]),
  );
  const picker = document.createElement("dialog");
  picker.className = "map-picker";
  picker.setAttribute("aria-label", "Choose a server map");
  picker.innerHTML = `
    <div class="map-picker-heading"><h2>Choose a map</h2>
      <form method="dialog"><button>Close</button></form>
    </div>
    <input type="search" placeholder="Search by map name or ID" aria-label="Search maps" autofocus>
    <div class="map-results"></div>
  `;
  const createDialog = document.createElement("dialog");
  createDialog.className = "map-picker new-map-dialog";
  createDialog.setAttribute("aria-labelledby", "new-server-map-heading");
  createDialog.innerHTML = `
    <form>
      <h2 id="new-server-map-heading">New map</h2>
      <label>Unused map ID <input name="id" type="number" min="1" max="32767" required autofocus></label>
      <label>Map name <input name="name" maxlength="24"></label>
      <div class="map-dimensions">
        <label>Width <input name="width" type="number" min="1" max="${CHAR_MAX - 1}" value="16" required></label>
        <label>Height <input name="height" type="number" min="1" max="${CHAR_MAX - 1}" value="16" required></label>
      </div>
      <p role="status"></p>
      <div class="dialog-actions">
        <button type="button">Cancel</button>
        <button type="submit" class="primary">Create map</button>
      </div>
    </form>
  `;
  const createForm = createDialog.querySelector("form");
  const createStatus = createDialog.querySelector('[role="status"]');
  const cancelCreate = createForm.querySelector('[type="button"]');
  const submitCreate = createForm.querySelector('[type="submit"]');
  document.body.append(picker, createDialog);
  const search = picker.querySelector("input");
  const results = picker.querySelector(".map-results");
  let maps = [];
  let editing = null;
  let busy = false;
  let legacySigns;

  function render() {
    const writable = Boolean(editing?.lease);
    const loaded = application.mapState.loaded;
    application.serverReadOnly = busy || !writable;
    controls.retry.hidden = !editing || writable;
    controls.close.hidden = !editing;
    for (const action of ["open", "create", "retry", "close"]) controls[action].disabled = busy;
    cancelCreate.disabled = submitCreate.disabled = busy;
    controls.properties.disabled = busy || !writable || !loaded;
    controls.save.disabled = busy || !writable || !loaded || !application.mapState.dirty;
    controls.history.disabled = busy || !editing;
  }

  async function run(operation, reportInToolbar = true) {
    if (busy) return false;
    busy = true;
    render();
    try {
      return await operation();
    } catch (error) {
      if (!reportInToolbar) throw error;
      status.textContent = describeLock(error);
      return false;
    } finally {
      busy = false;
      render();
    }
  }

  async function saveMap() {
    if (!application.mapState.loaded || !application.mapState.dirty || !editing?.lease) return false;
    const builder = new EOBuilder();
    const map = application.mapState.emf;
    const changedLegacySigns = legacySigns && legacySigns.original !== signState(map);
    if (changedLegacySigns && !confirm("Replace the original legacy sign data with the signs shown in the editor?")) return false;
    map.write(builder, changedLegacySigns ? undefined : legacySigns?.bytes);
    await editing.mutate("save", { content: toBase64(builder.build()) });
    application.mapState.saved();
    application.onMapStateChange();
    if (changedLegacySigns) legacySigns = undefined;
    status.textContent = "Saved to disk";
    return true;
  }

  async function closeMap() {
    if (application.mapState.dirty) {
      const decision = await chooseDraftAction(editing.id.slice(4), Boolean(editing.lease));
      if (decision === "stay") return false;
      if (decision === "save" && !await saveMap()) return false;
    }
    await editing?.release();
    editing = null;
    legacySigns = undefined;
    selected.textContent = "";
    status.textContent = "";
    application.mapState = new MapState();
    return true;
  }

  async function showMap(file, lockError) {
    const bytes = fromBase64(file.content);
    legacySigns = file.legacySigns ? {
      bytes: fromBase64(file.legacySigns),
      original: signState(EMF.read(new EOReader(bytes.buffer))),
    } : undefined;
    const handle = {
      name: editing.id.slice(4),
      getFile: () => new Blob([bytes]),
    };
    status.textContent = lockError ? describeLock(lockError)
      : legacySigns ? "Editing · legacy sign bytes are preserved" : "Editing · you hold the lock";
    await application.openFile(handle);
    if (application.mapState.error) throw application.mapState.error;
  }

  async function openMap(map) {
    if (editing?.id === map.id || !await closeMap()) return;
    const session = new EditSession(map.id, (error) => {
      if (editing !== session) return;
      status.textContent = "Edit lock lost. Your draft is still here. " + describeLock(error);
      render();
    });
    try {
      const { file, lockError } = await session.open();
      editing = session;
      selected.textContent = map.title ? `${map.name} · ${map.title}` : map.name;
      await showMap(file, lockError);
    } catch (error) {
      await session.release();
      editing = null;
      throw error;
    }
  }

  function renderResults() {
    const query = search.value.trim().toLowerCase();
    results.replaceChildren();
    for (const map of maps) {
      if (!`${map.name} ${map.title ?? ""}`.toLowerCase().includes(query) &&
          map.name.slice(0, 5).replace(/^0+/, "") !== query) continue;
      const button = document.createElement("button");
      button.type = "button";
      button.innerText = [map.name, map.title, map.owner && `Editing: ${map.owner}`].filter(Boolean).join(" · ");
      button.onclick = () => {
        picker.close();
        run(() => openMap(map));
      };
      results.append(button);
    }
    if (!results.hasChildNodes()) results.textContent = "No matching maps.";
  }
  search.oninput = renderResults;
  controls.open.onclick = () => run(async () => {
    maps = await dashboardRequest("list", { group: "map" });
    search.value = "";
    renderResults();
    picker.showModal();
  });
  controls.create.onclick = () => {
    if (busy || createDialog.open) return;
    createForm.reset();
    createStatus.textContent = "";
    createDialog.showModal();
  };
  cancelCreate.onclick = () => createDialog.close();
  createDialog.oncancel = (event) => {
    if (busy) event.preventDefault();
  };
  createForm.onsubmit = (event) => {
    event.preventDefault();
    const { id, name, width, height } = Object.fromEntries(new FormData(createForm));
    const mapId = String(Number(id)).padStart(5, "0");
    createStatus.textContent = "";
    createDialog.close();
    run(async () => {
      if (!await closeMap()) return;
      let map;
      try {
        const builder = new EOBuilder();
        EMF.new(Number(width), Number(height), name.trim()).write(builder);
        status.textContent = "Creating map " + mapId + "…";
        map = await dashboardRequest("create-map", {
          id: "map/" + mapId + ".emf",
          input: { content: toBase64(builder.build()) },
        });
      } catch (error) {
        status.textContent = "";
        createStatus.textContent = describeLock(error);
        createDialog.showModal();
        return;
      }
      const result = map.applied ? "Blank map saved and loaded in game"
        : "Blank map saved. Automatic $remap failed. Run $remap for this map to load it.";
      try {
        await openMap(map);
        status.textContent += " · " + result;
      } catch (error) {
        status.textContent = result + " · " + describeLock(error);
      }
    });
  };
  controls.retry.onclick = () => run(async () => {
    if (application.mapState.dirty) {
      await editing.acquire();
      status.textContent = "Editing · you hold the lock";
      return;
    }
    const { file, lockError } = await editing.open();
    try {
      await showMap(file, lockError);
    } catch (error) {
      await editing.release();
      throw error;
    }
  });
  controls.close.onclick = () => run(closeMap);
  controls.properties.onclick = () => application.showMapProperties();
  application.save = () => run(saveMap);
  controls.save.onclick = () => application.save();

  controls.history.onclick = () => run(() => openHistory(editing, (snapshot) => run(async () => {
    await editing.mutate("restore", { snapshot });
    await showMap(await editing.read());
    status.textContent = "Restored to disk";
  }, false)));

  window.getLegendsMapTarget = () => !busy && editing?.lease && application.mapState.loaded && !application.mapState.dirty
    ? { id: editing.id, lease: editing.lease, revision: editing.revision } : undefined;
  window.closeLegendsMapEditor = () => run(closeMap);
  window.addEventListener("beforeunload", (event) => {
    if (application.mapState.dirty) event.preventDefault();
  });
  window.addEventListener("pagehide", () => editing?.release());
  application.addEventListener("map-state-changed", () => {
    if (application.mapState.error && editing?.lease) editing.release().then(render);
    render();
  });
  render();
}
