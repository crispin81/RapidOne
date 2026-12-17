/**
 * Astro's home tunnel picture (Chris, 11 Dec): the last picture astro's Edit showed, kept on this
 * computer for the next start. Astro's own, apart from photography's (whose tunnel shows the last
 * photo from its folder's cache, App.tsx startImage); Stack and Stretch never change it.
 *
 * Kept in the window's IndexedDB rather than localStorage: the picture (Edit's settled engine
 * render, a JPEG data URL up to 2400 px) is too big for localStorage's few MB. A layered TIFF's
 * picture isn't in the folder's cache (renderLayers keeps none on disk), so that cache can't serve.
 */

const DB_NAME = "rapidone";
const STORE = "astroTunnel";
const KEY = "lastEdit";

export interface AstroTunnelImage {
  /** The photo it is a picture of. */
  path: string;
  /** Its JPEG, as a data URL. */
  src: string;
}

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, 1);
    req.onupgradeneeded = () => {
      if (!req.result.objectStoreNames.contains(STORE)) req.result.createObjectStore(STORE);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

/** The kept picture, or null (none yet, or no storage). */
export async function loadAstroTunnelImage(): Promise<AstroTunnelImage | null> {
  try {
    const db = await open();
    return await new Promise((resolve) => {
      const req = db.transaction(STORE, "readonly").objectStore(STORE).get(KEY);
      req.onsuccess = () => {
        const v = req.result as AstroTunnelImage | undefined;
        resolve(v && typeof v.path === "string" && typeof v.src === "string" ? v : null);
        db.close();
      };
      req.onerror = () => {
        resolve(null);
        db.close();
      };
    });
  } catch {
    return null;
  }
}

/** Keeps `image` for the next start (quietly does nothing without storage). */
export async function saveAstroTunnelImage(image: AstroTunnelImage): Promise<void> {
  try {
    const db = await open();
    await new Promise<void>((resolve) => {
      const tx = db.transaction(STORE, "readwrite");
      tx.objectStore(STORE).put({ path: image.path, src: image.src }, KEY);
      tx.oncomplete = tx.onerror = tx.onabort = () => {
        db.close();
        resolve();
      };
    });
  } catch {
    // Not fatal: the next start shows the default picture.
  }
}
