/// An app's icon on the hub (IC-1017).
///
/// The icon rides inside the bundle: the one Krate's AI drew (or the maker
/// chose) at `ext/krate/icon/icon.png`, else the `assets/icon.png` an app
/// ships by hand. The publish door takes it out of the bytes and keeps it
/// beside the app as `icon:<hash>`, so nothing has to upload it separately
/// (`krate publish --icon` still replaces it). An app with no icon shows
/// the Krate document icon on every surface, never a blank or a letter.

import { bytesReader, zipListing, zipEntry } from "./code-changes.js";

export const ICON_ENTRY = "ext/krate/icon/icon.png";
export const ASSET_ICON_ENTRY = "assets/icon.png";
export const ICON_MAX = 512 * 1024;
/// The Krate document icon, served from the hub's own player files.
export const DOC_ICON_PATH = "/player/krate-document-icon.png";

/// Whether `bytes` is an icon: a square PNG under ICON_MAX. The same rule
/// as crates/bundle check_icon_png.
export function isIconPng(bytes) {
  if (!bytes || bytes.length < 24 || bytes.length > ICON_MAX) return false;
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (!sig.every((b, i) => bytes[i] === b)) return false;
  if (String.fromCharCode(bytes[12], bytes[13], bytes[14], bytes[15]) !== "IHDR") return false;
  const dim = (at) => ((bytes[at] << 24) | (bytes[at + 1] << 16) | (bytes[at + 2] << 8) | bytes[at + 3]) >>> 0;
  const w = dim(16);
  return w > 0 && w === dim(20);
}

/// The icon a bundle carries, or null.
export async function iconInBundle(body) {
  try {
    const reader = bytesReader(body);
    const entries = (await zipListing(reader)) || [];
    for (const name of [ICON_ENTRY, ASSET_ICON_ENTRY]) {
      const entry = entries.find((e) => e.name === name);
      if (!entry) continue;
      const bytes = await zipEntry(reader, entry, ICON_MAX);
      if (isIconPng(bytes)) return bytes;
    }
  } catch (_) {
    // A bundle the judge passed reads; anything else is simply no icon.
  }
  return null;
}

/// Keep the icon a just-published bundle carries beside it. One that is
/// already there (an icon uploaded with --icon) is kept: the maker chose it.
export async function storeIconFrom(env, hash, body) {
  try {
    if (await env.BUNDLES.head(`icon:${hash}`)) return false;
    const png = await iconInBundle(body);
    if (!png) return false;
    await env.BUNDLES.put(`icon:${hash}`, png, { httpMetadata: { contentType: "image/png" } });
    return true;
  } catch (_) {
    return false;
  }
}

/// The Krate document icon's address on this hub.
export function docIcon(base) {
  return `${base}${DOC_ICON_PATH}`;
}

/// The icon an app wears, as an address: its own, else the Krate document
/// icon. `own` says which.
export async function iconOf(env, base, hash) {
  const own = Boolean(hash && (await env.BUNDLES.head(`icon:${hash}`)));
  return { icon: own ? `${base}/icon/${hash}` : docIcon(base), icon_own: own };
}
