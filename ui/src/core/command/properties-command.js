import { resizeMap } from "../rust-engine";
import { MapCommand } from "./map-command";

export class PropertiesCommand extends MapCommand {
  constructor(mapState, oldProperties, newProperties) {
    super(mapState);
    this.oldProperties = oldProperties;
    this.newProperties = newProperties;
    this.shouldResize =
      oldProperties.width !== newProperties.width ||
      oldProperties.height !== newProperties.height;
    if (this.shouldResize) {
      this.oldNpcs = [...this.map.emf.npcs];
      this.oldItems = [...this.map.emf.items];
      this.oldDoorKeys = [...this.map.emf.legacyDoorKeys];
      this.oldTiles = [...this.map.emf.tiles];
    }
  }

  setProperties(properties) {
    let emf = this.map.emf;
    emf.name = properties.name;
    emf.type = properties.type;
    emf.effect = properties.effect;
    emf.mapAvailable = properties.minimap;
    emf.canScroll = properties.scrolls;
    emf.musicID = properties.music;
    emf.ambientSoundID = properties.ambientSound;
    emf.musicControl = properties.musicControl;
    emf.relogX = properties.respawnX;
    emf.relogY = properties.respawnY;
  }

  executeResize() {
    if (!this.shouldResize) {
      return;
    }

    let emf = this.map.emf;
    let width = this.newProperties.width;
    let height = this.newProperties.height;

    const resized = resizeMap(emf, width, height);
    emf.npcs = resized.npcs;
    emf.items = resized.items;
    emf.legacyDoorKeys = resized.legacyDoorKeys;
    emf.tiles = resized.tiles;
    emf.width = resized.width;
    emf.height = resized.height;

    this.map.init();
  }

  undoResize() {
    if (!this.shouldResize) {
      return;
    }

    let emf = this.map.emf;

    emf.npcs = this.oldNpcs;
    emf.items = this.oldItems;
    emf.legacyDoorKeys = this.oldDoorKeys;
    emf.tiles = this.oldTiles;
    emf.width = this.oldProperties.width;
    emf.height = this.oldProperties.height;

    this.map.init();
  }

  execute() {
    this.setProperties(this.newProperties);
    this.executeResize();
  }

  undo() {
    this.setProperties(this.oldProperties);
    this.undoResize();
  }
}
