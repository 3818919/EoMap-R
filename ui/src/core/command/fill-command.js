import { floodRegion } from "../rust-engine";
import { MapCommand } from "./map-command";

class Tile {
  constructor(x, y) {
    this.x = x;
    this.y = y;
  }
}

export class FillCommand extends MapCommand {
  constructor(mapState, x, y, layer, oldDrawID, newDrawID) {
    super(mapState);
    this.originX = x;
    this.originY = y;
    this.layer = layer;
    this.oldDrawID = oldDrawID;
    this.newDrawID = newDrawID;
    this.fillTiles = null;
  }

  doFloodFill() {
    const map = this.map.emf;
    const changes = floodRegion(map, this.layer, this.originX, this.originY);
    this.fillTiles = changes.map((index) => new Tile(index % map.width, Math.floor(index / map.width)));
    for (const tile of this.fillTiles) this.map.draw(tile.x, tile.y, this.newDrawID, this.layer);
  }

  execute() {
    if (this.fillTiles == null) {
      this.doFloodFill();
    } else {
      for (let tile of this.fillTiles) {
        this.map.draw(tile.x, tile.y, this.newDrawID, this.layer);
      }
    }
  }

  undo() {
    for (let tile of this.fillTiles) {
      this.map.draw(tile.x, tile.y, this.oldDrawID, this.layer);
    }
  }
}
