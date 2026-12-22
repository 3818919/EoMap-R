import { decodeDib, indexEgf } from "../../rust-engine";
import { LoadType } from "./load-type";

self.egfs = new Map();

self.loadDIB = function (data) {
  try {
    const egf = self.egfs.get(data.fileID);
    if (egf) {
      const info = egf.resourceInfo.get(data.resourceID);
      if (info) {
        const dib = egf.buffer.slice(info.start, info.start + info.size);
        const pixels = decodeDib(dib);
        postMessage(
          {
            loadType: LoadType.DIB,
            fileID: data.fileID,
            resourceID: data.resourceID,
            pixels: pixels.buffer,
          },
          [pixels.buffer],
        );
      }
    }
  } catch (e) {
    postMessage({
      loadType: LoadType.DIB,
      fileID: data.fileID,
      resourceID: data.resourceID,
      error: e,
    });
  }
};

self.loadEGF = function (data) {
  try {
    if (self.egfs.has(data.fileID)) {
      throw new Error(`EGF ${data.fileID} was already loaded.`);
    }

    const resourceInfo = indexEgf(data.buffer);
    self.egfs.set(data.fileID, { buffer: data.buffer, resourceInfo });

    postMessage({
      loadType: LoadType.EGF,
      fileID: data.fileID,
      resourceInfo,
    });
  } catch (e) {
    postMessage({
      loadType: LoadType.EGF,
      fileID: data.fileID,
      error: e,
    });
  }
};

onmessage = function (event) {
  let data = event.data;

  switch (data.loadType) {
    case LoadType.DIB:
      self.loadDIB(data);
      break;
    case LoadType.EGF:
      self.loadEGF(data);
      break;
    default:
      throw new Error(`Unhandled LoadType: ${data.loadType}`);
  }
};
