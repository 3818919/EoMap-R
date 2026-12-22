import { engine } from "../rust-engine";
import { TileSpec } from "../data/emf";
import { GridType } from "../gfx/texture-cache";

const LAYER_COUNT = 16;

const layerFiles = [3, 4, 5, 6, 6, 7, 3, 22, 5];

class TileGraphic {
  constructor(cacheEntry, x, y, layer, depth, alpha) {
    this.cacheEntry = cacheEntry;
    this.x = x;
    this.y = y;
    this.layer = layer;
    this.depth = depth;
    this.alpha = alpha;
  }

  get width() {
    return this.cacheEntry.asset.width;
  }

  get height() {
    return this.cacheEntry.asset.height;
  }
}

class EntityMap {
  constructor(width, height) {
    this.width = width;
    this.height = height;
    this.sparseArray = {};
  }

  get(x, y) {
    let index = this.getIndex(x, y);
    let entities = this.sparseArray[index];
    if (entities === undefined) {
      entities = [];
    }
    return entities;
  }

  set(x, y, entities) {
    let index = this.getIndex(x, y);
    this.sparseArray[index] = entities;
    if (entities.length === 0) {
      delete this.sparseArray[index];
    }
  }

  add(entity) {
    let index = this.getIndex(entity.x, entity.y);
    if (this.sparseArray[index] === undefined) {
      this.sparseArray[index] = [];
    }
    this.sparseArray[index].push(entity);
  }

  getIndex(x, y) {
    return y * this.width + x;
  }
}

class CachedFrame {
  constructor(renderTexture) {
    this.renderTexture = renderTexture;
    this.dirty = true;
  }

  destroy() {
    this.renderTexture.destroy();
    this.renderTexture = null;
  }
}

export class EOMap extends Phaser.GameObjects.GameObject {
  constructor(scene, textureCache, emf, layerVisibility) {
    super(scene, "EOMap");

    this.textureCache = textureCache;
    this.emf = emf;
    this.layerVisibility = layerVisibility;

    this.x = 0;
    this.y = 0;
    this.drawScale = 1.0;

    this.camera = new Phaser.Cameras.Scene2D.Camera().setScene(scene);
    this.selectedLayer = 0;
    this.sceneIndex = null;
    this.pendingGraphics = new Map();
    this.items = null;
    this.npcs = null;
    this.tileGraphics = null;
    this.renderList = null;
    this.cachedFrame = null;
    this.animationFrame = 0;

    this.dirtyRenderList = false;

    this._tempMatrix1 = new Phaser.GameObjects.Components.TransformMatrix();
    this._tempMatrix2 = new Phaser.GameObjects.Components.TransformMatrix();

    this.init();
    this.initPipeline();
  }

  init() {
    this.releaseGraphics();
    this.sceneIndex = engine.eomap_scene_new();
    this.items = new EntityMap(this.emf.width, this.emf.height);
    this.npcs = new EntityMap(this.emf.width, this.emf.height);
    this.tileGraphics = {};
    this.renderList = [];
    this.gridBuilt = false;
    this.initEntityMaps();
    this.initTileGraphics();
    if (this.layerVisibility.isLayerVisible(15)) this.initGrid();
    this.dirtyRenderList = true;
    this.invalidateCachedFrame();
  }

  releaseGraphics() {
    for (const { entry } of this.pendingGraphics.values()) entry.decRef();
    this.pendingGraphics.clear();
    for (const graphic of Object.values(this.tileGraphics ?? {})) graphic.cacheEntry.decRef();
    if (this.sceneIndex !== null) {
      engine.eomap_scene_free(this.sceneIndex);
      this.sceneIndex = null;
    }
  }

  initEntityMaps() {
    for (let item of this.emf.items) {
      this.items.add(item);
    }

    for (let npc of this.emf.npcs) {
      this.npcs.add(npc);
    }
  }

  initTileGraphics() {
    for (let y = 0; y < this.emf.height; ++y) {
      for (let x = 0; x < this.emf.width; ++x) {
        const tile = this.emf.getTile(x, y);
        for (let layer = 0; layer < 9; ++layer) {
          if (tile.gfx[layer]) this.setGraphic(x, y, tile.gfx[layer], layer);
        }
        if (tile.spec !== null) this.setSpec(x, y, tile.spec);
        if (tile.warp) this.setWarp(x, y, tile.warp);
        if (tile.sign) this.setSign(x, y, tile.sign);
        if (this.items.get(x, y).length) this.updateItemGraphic(x, y);
        if (this.npcs.get(x, y).length) {
          this.setTileGraphic(x, y, 14, this.textureCache.getEntity("npc"));
        }
      }
    }
  }

  initGrid() {
    for (let y = 0; y < this.emf.height; ++y) {
      for (let x = 0; x < this.emf.width; ++x) this.setGrid(x, y);
    }
    this.gridBuilt = true;
  }

  rebuildRenderList() {
    const width = this.camera.displayWidth;
    const height = this.camera.displayHeight;
    const left = this.scrollX + (this.width - width) / 2;
    const top = this.scrollY + (this.height - height) / 2;
    let mask = 0;
    for (let layer = 0; layer < LAYER_COUNT; ++layer) {
      if (this.layerVisibility.isLayerVisible(layer)) mask |= 1 << layer;
    }
    engine.eomap_scene_visible(
      this.sceneIndex,
      Math.floor(left) - 2,
      Math.floor(top) - 2,
      Math.ceil(left + width) + 2,
      Math.ceil(top + height) + 2,
      mask
    );
    const data = new DataView(
      engine.memory.buffer,
      engine.eomap_output_pointer(),
      engine.eomap_output_length()
    );
    const visible = [];
    for (let offset = 0; offset < data.byteLength; offset += 4) {
      const tileGraphic = this.tileGraphics[data.getUint32(offset, true)];
      tileGraphic.alpha = engine.eomap_alpha(tileGraphic.layer, this.selectedLayer);
      visible.push(tileGraphic);
    }
    this.renderList = visible;
    this.dirtyRenderList = false;
  }

  draw(x, y, drawID, layer) {
    if (layer >= 0 && layer <= 8) {
      this.setGraphic(x, y, drawID, layer);
      return;
    }

    if (layer === 9) {
      this.setSpec(x, y, drawID);
      return;
    }

    throw new Error(`Invalid draw layer: ${layer}`);
  }

  getDrawID(x, y, layer) {
    if (layer >= 0 && layer <= 8) {
      return this.emf.getTile(x, y).gfx[layer];
    }

    if (layer === 9) {
      return this.emf.getTile(x, y).spec;
    }

    throw new Error(`Invalid draw layer: ${layer}`);
  }

  setGraphic(x, y, gfx, layer) {
    if (gfx === 0 && layer !== 0) {
      return;
    }

    this.emf.getTile(x, y).gfx[layer] = gfx;

    let cacheEntry = null;
    if (gfx) {
      let fileID = layerFiles[layer];
      let resourceID = gfx + 100;

      cacheEntry = this.textureCache.getResource(fileID, resourceID);
    }

    this.setTileGraphic(x, y, layer, cacheEntry);
  }

  setSpec(x, y, tileSpec) {
    let tile = this.emf.getTile(x, y);
    let oldTileSpec = tile.spec;

    tile.spec = tileSpec;

    if (oldTileSpec === TileSpec.Chest || tile.spec === TileSpec.Chest) {
      this.updateItemGraphic(x, y);
    }

    let cacheEntry = null;

    if (tileSpec !== null) {
      cacheEntry = this.textureCache.getSpec(tileSpec);
      if (!cacheEntry) {
        console.warn("Could not load tileSpec %d.", tileSpec);
        return;
      }
    }

    this.setTileGraphic(x, y, 9, cacheEntry);
    this.setTileGraphic(x, y, 10, cacheEntry);
  }

  getWarp(x, y) {
    return this.emf.getTile(x, y).warp;
  }

  setWarp(x, y, warp) {
    let tile = this.emf.getTile(x, y);
    tile.warp = warp;

    let cacheEntry = null;

    if (warp) {
      let entityType;
      switch (warp.door) {
        case 0:
          entityType = "warp";
          break;
        case 1:
          entityType = "door";
          break;
        default:
          entityType = "lockeddoor";
      }
      cacheEntry = this.textureCache.getEntity(entityType);
    }

    this.setTileGraphic(x, y, 11, cacheEntry);
  }

  getSign(x, y) {
    return this.emf.getTile(x, y).sign;
  }

  setSign(x, y, sign) {
    let tile = this.emf.getTile(x, y);
    tile.sign = sign;

    let cacheEntry = null;

    if (sign) {
      cacheEntry = this.textureCache.getEntity("sign");
    }

    this.setTileGraphic(x, y, 12, cacheEntry);
  }

  getItems(x, y) {
    return [...this.items.get(x, y)];
  }

  updateItemGraphic(x, y) {
    let items = this.items.get(x, y);
    let cacheEntry = null;

    if (items.length > 0) {
      let entityKey = "items";
      if (this.emf.getTile(x, y).spec === TileSpec.Chest) {
        entityKey = "chest";
      }
      cacheEntry = this.textureCache.getEntity(entityKey);
    }

    this.setTileGraphic(x, y, 13, cacheEntry);
  }

  setItems(x, y, items) {
    let oldItems = this.items.get(x, y);
    this.items.set(x, y, items);
    this.emf.items = this.emf.items.filter((item) => !oldItems.includes(item));
    this.emf.items = this.emf.items.concat(items);
    this.updateItemGraphic(x, y);
  }

  getNPCs(x, y) {
    return [...this.npcs.get(x, y)];
  }

  setNPCs(x, y, npcs) {
    let oldNPCs = this.npcs.get(x, y);
    this.npcs.set(x, y, npcs);
    this.emf.npcs = this.emf.npcs.filter((npc) => !oldNPCs.includes(npc));
    this.emf.npcs = this.emf.npcs.concat(npcs);

    let cacheEntry = null;

    if (npcs.length > 0) {
      cacheEntry = this.textureCache.getEntity("npc");
    }

    this.setTileGraphic(x, y, 14, cacheEntry);
  }

  setGrid(x, y) {
    let isMaxX = x === this.emf.width - 1;
    let isMaxY = y === this.emf.height - 1;

    let gridType = GridType.Normal;
    if (isMaxX && isMaxY) {
      gridType = GridType.All;
    } else if (isMaxX) {
      gridType = GridType.Right;
    } else if (isMaxY) {
      gridType = GridType.Down;
    }

    this.setTileGraphic(x, y, 15, this.textureCache.getGridTile(gridType));
  }

  getTileGraphicIndex(x, y, layer) {
    return (y * this.emf.width + x) * LAYER_COUNT + layer;
  }

  setTileGraphic(x, y, layer, cacheEntry) {
    const id = this.getTileGraphicIndex(x, y, layer);
    const pending = this.pendingGraphics.get(id);
    const current = this.tileGraphics[id];
    if (pending) {
      pending.entry.decRef();
      this.pendingGraphics.delete(id);
    }
    if (!cacheEntry) {
      if (current) {
        current.cacheEntry.decRef();
        delete this.tileGraphics[id];
        engine.eomap_scene_remove(this.sceneIndex, id);
        this.checkEntityOffsets(x, y, layer);
        this.dirtyRenderList = true;
        this.invalidateCachedFrame();
      }
      return;
    }
    if (current?.cacheEntry === cacheEntry) return;
    cacheEntry.incRef();
    const ticket = { entry: cacheEntry };
    this.pendingGraphics.set(id, ticket);
    const install = () => {
      if (this.pendingGraphics.get(id) !== ticket) return;
      this.pendingGraphics.delete(id);
      current?.cacheEntry.decRef();
      const graphic = new TileGraphic(cacheEntry, 0, 0, layer, engine.eomap_depth(x, y, layer), 0.0);
      this.updateTileGraphicPosition(x, y, layer, graphic);
      this.tileGraphics[id] = graphic;
      this.indexGraphic(id, graphic);
      this.checkEntityOffsets(x, y, layer);
      this.dirtyRenderList = true;
      this.invalidateCachedFrame();
    };
    if (cacheEntry.loadingComplete) cacheEntry.loadingComplete.then(install);
    else install();
  }

  indexGraphic(id, graphic) {
    engine.eomap_scene_set(
      this.sceneIndex, id, graphic.layer, graphic.depth,
      graphic.x, graphic.y, graphic.width, graphic.height
    );
  }

  updateTileGraphicPosition(x, y, layer, tileGraphic) {
    const { width, height } = tileGraphic.cacheEntry.asset;
    const point = engine.eomap_place(x, y, layer, width, height);
    tileGraphic.x = Number(point >> 32n);
    tileGraphic.y = Number(BigInt.asIntN(32, point));
  }

  checkEntityOffsets(x, y, layer) {
    switch (layer) {
      case 1:
      case 11:
      case 12:
      case 13:
      case 14:
        this.updateEntityOffsets(x, y);
    }
  }

  updateEntityOffsets(x, y) {
    let offset = -10;

    let object = this.tileGraphics[this.getTileGraphicIndex(x, y, 1)];
    if (object) {
      offset = Math.min(offset, 10 - object.height);
    }

    for (let layer = 11; layer <= 14; ++layer) {
      let graphicIndex = this.getTileGraphicIndex(x, y, layer);
      let entityGraphic = this.tileGraphics[graphicIndex];
      if (entityGraphic) {
        entityGraphic.y = x * 16 + y * 16 + offset;
        offset -= 28;
        this.indexGraphic(graphicIndex, entityGraphic);
      }
    }
  }

  updateDrawScale() {
    this.drawScale = 0.5;
    while (this.drawScale < this.zoom) {
      this.drawScale *= 2;
    }
  }

  setLayerVisibility(layerVisibility) {
    this.layerVisibility = layerVisibility;
    if (!this.gridBuilt && layerVisibility.isLayerVisible(15)) this.initGrid();
    this.dirtyRenderList = true;
  }

  setSelectedLayer(selectedLayer) {
    this.selectedLayer = selectedLayer;
    this.dirtyRenderList = true;
  }

  getFrame() {
    if (!this.cachedFrame) {
      let renderTexture = new Phaser.GameObjects.RenderTexture(this.scene);
      renderTexture.camera.roundPixels = true;
      this.cachedFrame = new CachedFrame(renderTexture);
    }

    if (this.cachedFrame.dirty) {
      this.drawFrame();
    }

    this.cachedFrame.renderTexture
      .setPosition(this.x, this.y)
      .setDisplaySize(this.width, this.height);

    return this.cachedFrame;
  }

  drawFrame() {
    this.cachedFrame.dirty = false;

    let drawSizeRatio = this.drawScale / this.zoom;
    let drawWidth = this.width * drawSizeRatio;
    let drawHeight = this.height * drawSizeRatio;

    let renderTexture = this.cachedFrame.renderTexture
      .setSize(drawWidth, drawHeight)
      .clear();

    renderTexture.texture.setFilter(Phaser.Textures.LINEAR);

    let cameraDirty = this.camera.dirty;
    this.camera.preRender();
    this.camera.dirty = cameraDirty;

    renderTexture.camera.zoom = this.drawScale;
    renderTexture.camera.scrollX = this.scrollX;
    renderTexture.camera.scrollY = this.scrollY;
    renderTexture.beginDraw();

    let worldPoint = this.camera.getWorldPoint(0, 0);
    let drawWorldPoint = renderTexture.camera.getWorldPoint(0, 0);
    let drawOffsetX = worldPoint.x - drawWorldPoint.x;
    let drawOffsetY = worldPoint.y - drawWorldPoint.y;

    for (let tileGraphic of this.renderList) {
      let asset = tileGraphic.cacheEntry.asset;
      let frame = asset.getFrame(this.animationFrame);

      this.batchDrawFrame(
        renderTexture,
        frame,
        tileGraphic.x - drawOffsetX,
        tileGraphic.y - drawOffsetY,
        tileGraphic.alpha,
      );
    }

    renderTexture.endDraw();
  }

  batchDrawFrame(renderTexture, textureFrame, x, y, alpha) {
    x += renderTexture.frame.cutX;
    y += renderTexture.frame.cutY;

    let matrix = this._tempMatrix1;
    matrix.copyFrom(renderTexture.camera.matrix);

    let spriteMatrix = this._tempMatrix2;
    spriteMatrix.applyITRS(x, y, 0, 1, 1);
    spriteMatrix.e -= renderTexture.camera.scrollX;
    spriteMatrix.f -= renderTexture.camera.scrollY;

    matrix.multiply(spriteMatrix);

    if (renderTexture.camera.roundPixels) {
      matrix.e = Math.round(matrix.e);
      matrix.f = Math.round(matrix.f);
    }

    if (renderTexture.renderTarget) {
      let tint =
        (renderTexture.globalTint >> 16) +
        (renderTexture.globalTint & 0xff00) +
        ((renderTexture.globalTint & 0xff) << 16);
      renderTexture.pipeline.batchTextureFrame(
        textureFrame,
        0,
        0,
        tint,
        alpha,
        matrix,
        null,
      );
    } else {
      this.batchTextureFrameCanvas(renderTexture, textureFrame, matrix, alpha);
    }
  }

  batchTextureFrameCanvas(renderTexture, frame, matrix, alpha) {
    let renderer = renderTexture.renderer;
    let ctx = renderer.currentContext;

    let cd = frame.canvasData;
    let frameX = cd.x;
    let frameY = cd.y;
    let frameWidth = frame.cutWidth;
    let frameHeight = frame.cutHeight;

    if (frameWidth > 0 && frameHeight > 0) {
      ctx.save();

      matrix.setToContext(ctx);
      ctx.globalCompositeOperation = "source-over";
      ctx.globalAlpha = alpha;
      ctx.imageSmoothingEnabled = !(
        !renderer.antialias || frame.source.scaleMode
      );

      ctx.drawImage(
        frame.source.image,
        frameX,
        frameY,
        frameWidth,
        frameHeight,
        0,
        0,
        frameWidth,
        frameHeight,
      );

      ctx.restore();
    }
  }

  renderWebGL(renderer, _src, camera) {
    if (this.width > 0 && this.height > 0) {
      let renderTexture = this.getFrame().renderTexture;
      renderTexture.renderWebGL(renderer, renderTexture, camera);
    }
  }

  renderCanvas(renderer, _src, camera) {
    if (this.width > 0 && this.height > 0) {
      let renderTexture = this.getFrame().renderTexture;

      // See: https://github.com/photonstorm/phaser/pull/6141
      let antialias = renderer.antialias;
      renderer.antialias = true;

      renderTexture.renderCanvas(renderer, renderTexture, camera);

      renderer.antialias = antialias;
    }
  }

  update(_time, _delta) {
    if (this.camera.dirty) {
      this.dirtyRenderList = true;
      this.updateDrawScale();
      this.invalidateCachedFrame();
    }

    if (this.dirtyRenderList) {
      this.rebuildRenderList();
      this.invalidateCachedFrame();
    }

    this.camera.dirty = false;

    this.updateAnimationFrame();
  }

  updateAnimationFrame() {
    let oldAnimationFrame = this.animationFrame;
    this.animationFrame = Math.trunc(performance.now() / 600);
    if (oldAnimationFrame !== this.animationFrame) {
      this.invalidateCachedFrame();
    }
  }

  invalidateCachedFrame() {
    if (this.cachedFrame) {
      this.cachedFrame.dirty = true;
    }
  }

  destroy(fromScene) {
    this.releaseGraphics();
    this.tileGraphics = null;
    this.camera.destroy();

    if (this.cachedFrame) {
      this.cachedFrame.destroy();
    }

    super.destroy(fromScene);
  }

  setSize(width, height) {
    let offsetRatio = 1.0 + Math.pow(this.zoom - 1, -1);
    this.scrollX += (this.camera.width - width) / 2 / offsetRatio;
    this.scrollY += (this.camera.height - height) / 2 / offsetRatio;
    this.camera.width = width;
    this.camera.height = height;
  }

  get width() {
    return this.camera.width;
  }

  set width(value) {
    this.setSize(value, this.height);
  }

  get height() {
    return this.camera.height;
  }

  set height(value) {
    this.setSize(this.width, value);
  }

  get scrollX() {
    return this.camera.scrollX;
  }

  set scrollX(value) {
    this.camera.scrollX = value;
  }

  get scrollY() {
    return this.camera.scrollY;
  }

  set scrollY(value) {
    this.camera.scrollY = value;
  }

  get zoom() {
    return this.camera.zoom;
  }

  set zoom(value) {
    this.camera.zoom = value;
  }

  get shouldRender() {
    return !this.cachedFrame || this.cachedFrame.dirty;
  }
}

Phaser.Class.mixin(EOMap, [
  Phaser.GameObjects.Components.BlendMode,
  Phaser.GameObjects.Components.Depth,
  Phaser.GameObjects.Components.Pipeline,
]);

Phaser.GameObjects.GameObjectFactory.register(
  "eomap",
  function (scene, textureCache, emf, layerVisibility) {
    const map = new EOMap(scene, textureCache, emf, layerVisibility);
    this.displayList.add(map);
    return map;
  },
);
