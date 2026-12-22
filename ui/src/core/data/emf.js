import { readMap, writeMap } from "../rust-engine";
import * as windows1252 from "windows-1252";

import { decodeString } from "./eo-decode";
import { encodeString } from "./eo-encode";

export const MapType = {
  Normal: 0,
  PK: 3,
};

export const MapEffect = {
  None: 0,
  HPDrain: 1,
  TPDrain: 2,
  Quake1: 3,
  Quake2: 4,
  Quake3: 5,
  Quake4: 6,
};

export const MusicControl = {
  InterruptIfDifferentPlayOnce: 0,
  InterruptPlayOnce: 1,
  FinishPlayOnce: 2,
  InterruptIfDifferentPlayRepeat: 3,
  InterruptPlayRepeat: 4,
  FinishPlayRepeat: 5,
  InterruptPlayNothing: 6,
};

export const TileSpec = {
  Wall: 0,
  ChairDown: 1,
  ChairLeft: 2,
  ChairRight: 3,
  ChairUp: 4,
  ChairDownRight: 5,
  ChairUpLeft: 6,
  ChairAll: 7,
  Chest: 9,
  GuildStorage: 10,
  GuildCollection: 11,
  AmbientSource2: 14,
  PlayerLeaderboard: 15,
  BankVault: 16,
  NPCBoundary: 17,
  MapEdge: 18,
  FakeWall: 19,
  Board1: 20,
  Board2: 21,
  Board3: 22,
  Board4: 23,
  Board5: 24,
  Board6: 25,
  Board7: 26,
  Board8: 27,
  Jukebox: 28,
  Jump: 29,
  Water: 30,
  Arena: 32,
  AmbientSource: 33,
  Spikes1: 34,
  Spikes2: 35,
  Spikes3: 36,
};

function bytesToString(bytes) {
  decodeString(bytes);

  let length;
  for (length = 0; length < bytes.length; ++length) {
    if (bytes[length] === 0x00 || bytes[length] === 0xff) {
      break;
    }
  }

  let characters = bytes.subarray(0, length);

  return windows1252.decode(characters);
}

function stringToBytes(string, length) {
  if (length === undefined) {
    length = string.length;
  }

  let characters = windows1252.encode(string);

  let array = [];
  for (let i = 0; i < length; ++i) {
    if (i < characters.length) {
      array.push(characters[i]);
    } else {
      array.push(0xff);
    }
  }

  return encodeString(Uint8Array.from(array));
}

export class MapItem {
  constructor(x, y, key, chestSlot, id, spawnTime, amount) {
    this.x = x;
    this.y = y;
    this.key = key;
    this.chestSlot = chestSlot;
    this.id = id;
    this.spawnTime = spawnTime;
    this.amount = amount;
  }

  static read(reader) {
    let x = reader.getChar();
    let y = reader.getChar();
    let key = reader.getShort();
    let chestSlot = reader.getChar();
    let id = reader.getShort();
    let spawnTime = reader.getShort();
    let amount = reader.getThree();

    return new MapItem(x, y, key, chestSlot, id, spawnTime, amount);
  }

  write(builder) {
    builder.addChar(this.x);
    builder.addChar(this.y);
    builder.addShort(this.key);
    builder.addChar(this.chestSlot);
    builder.addShort(this.id);
    builder.addShort(this.spawnTime);
    builder.addThree(this.amount);
  }
}

export class MapNPC {
  constructor(x, y, id, spawnType, spawnTime, amount) {
    this.x = x;
    this.y = y;
    this.id = id;
    this.spawnType = spawnType;
    this.spawnTime = spawnTime;
    this.amount = amount;
  }

  static read(reader) {
    let x = reader.getChar();
    let y = reader.getChar();
    let id = reader.getShort();
    let spawnType = reader.getChar();
    let spawnTime = reader.getShort();
    let amount = reader.getChar();

    return new MapNPC(x, y, id, spawnType, spawnTime, amount);
  }

  write(builder) {
    builder.addChar(this.x);
    builder.addChar(this.y);
    builder.addShort(this.id);
    builder.addChar(this.spawnType);
    builder.addShort(this.spawnTime);
    builder.addChar(this.amount);
  }
}

export class MapLegacyDoorKey {
  constructor(x, y, key) {
    this.x = x;
    this.y = y;
    this.key = key;
  }

  static read(reader) {
    let x = reader.getChar();
    let y = reader.getChar();
    let key = reader.getShort();

    return new MapLegacyDoorKey(x, y, key);
  }

  write(builder) {
    builder.addChar(this.x);
    builder.addChar(this.y);
    builder.addShort(this.key);
  }
}

export class MapWarp {
  constructor(map, x, y, level, door) {
    this.map = map;
    this.x = x;
    this.y = y;
    this.level = level;
    this.door = door;
  }

  static read(reader) {
    let map = reader.getShort();
    let x = reader.getChar();
    let y = reader.getChar();
    let level = reader.getChar();
    let door = reader.getShort();

    return new MapWarp(map, x, y, level, door);
  }

  write(builder) {
    builder.addShort(this.map);
    builder.addChar(this.x);
    builder.addChar(this.y);
    builder.addChar(this.level);
    builder.addShort(this.door);
  }
}

export class MapSign {
  constructor(title, message) {
    this.title = title;
    this.message = message;
  }

  static read(reader) {
    let length = reader.getShort() - 1;
    let data = bytesToString(reader.getFixedString(length));
    let titleLength = reader.getChar();
    let title = data.substr(0, titleLength);
    let message = data.substr(titleLength);

    return new MapSign(title, message);
  }

  write(builder) {
    let data = stringToBytes(this.title + this.message);
    builder.addShort(data.byteLength + 1);
    builder.addString(data);
    builder.addChar(windows1252.encode(this.title).length);
  }
}

export class MapTile {
  constructor() {
    this.gfx = new Array(9).fill(null);
    this.spec = null;
    this.warp = null;
    this.sign = null;
  }
}

export class EMF {
  constructor() {
    this.name = "";
    this.type = MapType.Normal;
    this.effect = MapEffect.None;
    this.musicID = 0;
    this.musicControl = MusicControl.InterruptIfDifferentPlayOnce;
    this.ambientSoundID = 0;
    this.ambientSound2ID = 0;
    this.width = 0;
    this.height = 0;
    this.fillTile = 0;
    this.mapAvailable = true;
    this.canScroll = true;
    this.relogX = 0;
    this.relogY = 0;

    this.npcs = [];
    this.legacyDoorKeys = [];
    this.items = [];

    this.tiles = [];
  }

  static new(width, height, name) {
    let emf = new EMF();

    emf.width = width;
    emf.height = height;
    emf.name = name;

    let tileCount = width * height;
    emf.tiles = new Array(tileCount);
    for (let i = 0; i < tileCount; ++i) {
      emf.tiles[i] = new MapTile();
    }

    return emf;
  }

  static read(reader) {
    if (EMF.looksLike04xFormat(reader)) {
      throw new Error("0.4.x EMFs are unsupported");
    }

    const map = new EMF();
    Object.assign(map, readMap(reader.getFixedString(reader.remaining)));
    map.npcs = map.npcs.map((npc) => Object.assign(Object.create(MapNPC.prototype), npc));
    map.items = map.items.map((item) => Object.assign(Object.create(MapItem.prototype), item));
    map.legacyDoorKeys = map.legacyDoorKeys.map((key) =>
      Object.assign(Object.create(MapLegacyDoorKey.prototype), key)
    );

    for (const tile of map.tiles) {
      if (tile.warp) Object.setPrototypeOf(tile.warp, MapWarp.prototype);
      if (tile.sign) Object.setPrototypeOf(tile.sign, MapSign.prototype);
    }
    if (map.legacySignBytes) {
      Object.defineProperty(map, "originalSignSignature", { value: map.signSignature() });
    }
    return map;
  }

  legacySignsChanged() {
    return this.legacySignBytes && this.signSignature() !== this.originalSignSignature;
  }

  signSignature() {
    return JSON.stringify(this.tiles.flatMap(({ sign }, index) =>
      sign ? [[index % this.width, Math.floor(index / this.width), sign.title, sign.message]] : []
    ));
  }

  write(builder, legacySignBytes) {
    const retained = arguments.length === 1 ? this.legacySignBytes : legacySignBytes;
    const input = { ...this, legacySignBytes: retained ? Array.from(retained) : undefined };
    builder.addString(writeMap(input));
  }

  static looksLike04xFormat(reader) {
    let score = 0.0;

    let originalPosition = reader.position;
    try {
      // In the classic format, 0x1f is the `type` char field.
      // An out-of-bounds value indicates this is a byte in a 0.4.x map name.
      //
      // Many classic EMFs in the wild have been observed to have out-of-bounds values,
      // presumably due to broken serializers in early EO community developer tools.
      reader.seek(0x1f);
      const type = reader.getByte() - 1;
      if (type > MapType.PK) {
        score += 0.2;
      }

      // In the classic format, 0x20 is the `effect` char field.
      // An out-of-bounds value indicates this is a byte in a 0.4.x map name.
      const effect = reader.getByte() - 1;
      if (effect > MapEffect.Quake4) {
        score += 0.4;
      }

      // In the classic format, 0x22 is the `musicControl` char field.
      // An out-of-bounds value indicates this is a byte in a 0.4.x map name.
      reader.seek(0x22);
      const musicControlField = reader.getByte() - 1;
      if (musicControlField > MusicControl.InterruptPlayNothing) {
        score += 0.4;
      }

      // In the classic format, 0x24 is the second byte of the `ambientSoundId` char field.
      // It's extremely rare for this value to exceed the size of a short, so the second byte is
      // practically always 0xFE.
      // A non-0xFE value indicates this is a byte in a 0.4.x map name.
      //
      // Some classic EMFs in the wild have been observed to have a value of 0x01,
      // presumably due to broken serializers in early EO community developer tools.
      reader.seek(0x24);
      const secondByteOfAmbientSoundID = reader.getByte();
      if (secondByteOfAmbientSoundID != 0xfe) {
        score += secondByteOfAmbientSoundID == 0x01 ? 0.5 : 0.9;
      }

      // In the classic format, 0x26 is the `height` char field.
      // A value > 252 indicates this is a padding byte in a 0.4.x map name.
      reader.seek(0x26);
      const heightField = reader.getByte();
      if (heightField > 252) {
        score += 1.0;
      }

      // In the classic format, 0x2d is a char field which is always zero.
      //
      // Some classic EMFs in the wild have been observed to have non-standard (char) values,
      // presumably due to broken serializers in early EO community developer tools.
      reader.seek(0x2d);
      const zeroField = reader.getByte();
      if (zeroField != 1) {
        score += zeroField > 252 ? 1.0 : 0.5;
      }
    } finally {
      reader.seek(originalPosition);
    }

    return score >= 1.0;
  }

  getTile(x, y) {
    return this.tiles[y * this.width + x];
  }
}

