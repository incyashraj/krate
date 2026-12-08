// The page's half of an app's files in a tab (IC-1010): the file worker
// (fs-worker.js) that keeps the app's own folder in the browser's storage,
// the folder dialog, and the line that says how much the app keeps here.
//
// The folder dialog asks in a sheet, because a browser opens a picker only
// inside the person's own tap: "Choose the folder" opens the browser's
// folder picker (showDirectoryPicker where the browser has it, else an
// <input webkitdirectory>), and "Use a .zip of it" takes one .zip of the
// folder, which every phone can hand over. Either way the app reads it in
// place, never writes it, and it lasts for this run, as the WIT says for
// everywhere but a computer.

import { makeBridgeMemory } from './bridge.js';

/// One window of reads (8 MiB, the most one read moves) fits one answer.
const FS_CHUNK = 8 * 1024 * 1024 + 4096;

/// A storage key as one folder's name.
const folderOf = (storeKey) => String(storeKey).replace(/[^A-Za-z0-9._~@-]/g, '_').slice(0, 200) || 'app';

/// Bytes, as a person reads them.
export function sizeWords(bytes) {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(bytes >= 1e10 ? 0 : 1)} GB`;
  if (bytes >= 1e6) return `${Math.round(bytes / 1e6)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${bytes} bytes`;
}

/// Start the file worker for one app. Answers { memory, port } for the
/// app's worker, and the page's own calls: mount, usage, forget.
export async function startFiles(storeKey) {
  const worker = new Worker('/player/fs-worker.js', { type: 'module' });
  const channel = new MessageChannel();
  const memory = makeBridgeMemory(FS_CHUNK);
  const waiting = [];
  const wait = (t, match = () => true) => new Promise((resolve) => waiting.push({ t, match, resolve }));
  worker.onmessage = ({ data }) => {
    const i = waiting.findIndex((w) => w.t === data.t && w.match(data));
    if (i >= 0) waiting.splice(i, 1)[0].resolve(data);
  };
  const folder = folderOf(storeKey);
  const started = wait('started');
  worker.postMessage({ t: 'start', folder, bridge: memory, port: channel.port1 }, [channel.port1]);
  const how = await started;
  return {
    ok: how.ok,
    why: how.why,
    memory,
    port: channel.port2,
    // A picked folder, by token, for the app's `picked/<token>/` paths.
    mount(token, source) {
      const done = wait('mounted', (d) => d.token === token);
      worker.postMessage({ t: 'mount', token, ...source });
      return done;
    },
    usage() {
      const done = wait('usage');
      worker.postMessage({ t: 'usage' });
      return done;
    },
    // Every file of its own the app has opened to read, with its size.
    opened() {
      const done = wait('opened');
      worker.postMessage({ t: 'opened' });
      return done;
    },
    forget() {
      const done = wait('forgotten');
      worker.postMessage({ t: 'forget', folder });
      return done;
    },
  };
}

/// The folder dialog's page half. `sheet(title, body, yes, no, alt)`
/// answers true, false or 'alt'.
export function folderPicker({ name, files, sheet, report, phone }) {
  let issued = 0;
  const canPickFolder = typeof window.showDirectoryPicker === 'function';
  const hasDirInput = (() => { const i = document.createElement('input'); return 'webkitdirectory' in i; })();
  // A phone's browser hands over files, not folders (iPhone Safari has no
  // folder picker at all): there the .zip is the first choice.
  const folderFirst = !phone && (canPickFolder || hasDirInput);

  const input = (setup) => new Promise((resolve) => {
    const el = document.createElement('input');
    el.type = 'file';
    el.className = 'pick';
    el.tabIndex = -1;
    setup(el);
    document.body.appendChild(el);
    let settled = false;
    const finish = (list) => {
      if (settled) return;
      settled = true;
      el.remove();
      resolve(list && list.length ? list : null);
    };
    el.addEventListener('change', () => finish(el.files));
    el.addEventListener('cancel', () => finish(null));
    el.click();
  });
  const chooseFolder = async () => {
    if (canPickFolder) {
      try {
        const handle = await window.showDirectoryPicker({ id: 'krate-folder', mode: 'read' });
        return { name: handle.name, source: { kind: 'handle', handle } };
      } catch (e) {
        if (e && e.name === 'AbortError') return null;
        // A browser that has the picker but refuses it here: the input.
        if (!hasDirInput) throw e;
      }
    }
    const list = await input((el) => { el.webkitdirectory = true; el.multiple = true; });
    if (!list) return null;
    const first = list[0].webkitRelativePath || list[0].name;
    // Each file's place in the folder goes beside it: WebKit drops
    // webkitRelativePath when a File is posted to a worker.
    const files = Array.from(list, (file) => ({ file, path: file.webkitRelativePath || file.name }));
    return { name: first.split('/')[0] || 'Folder', source: { kind: 'files', files } };
  };
  const chooseZip = async () => {
    const list = await input((el) => { el.accept = '.zip,application/zip'; });
    if (!list) return null;
    const file = list[0];
    return { name: file.name.replace(/\.zip$/i, '') || 'Folder', source: { kind: 'zip', file } };
  };

  return {
    canPickFolder,
    hasDirInput,
    async handler({ title }) {
      if (!files) return { json: { err: { tag: 'platform', val: 'this browser keeps no files for this tab' } } };
      const body = folderFirst
        ? `${name} reads only the folder you choose, on this device, and never changes it. Nothing is uploaded. A .zip of the folder works too.`
        : `${name} reads only what you choose, on this device, and never changes it. Nothing is uploaded. On a phone, choose a .zip of the folder.`;
      const answer = await sheet(title || `${name} wants a folder`, body,
        folderFirst ? 'Choose the folder' : 'Choose the .zip', 'Cancel',
        folderFirst ? 'Use a .zip of it' : ((canPickFolder || hasDirInput) ? 'Choose a folder' : ''));
      if (answer !== true && answer !== 'alt') { report.dialogs.push({ kind: 'folder', how: 'cancelled' }); return { json: { ok: null } }; }
      const wantFolder = (answer === true) === folderFirst;
      let chosen;
      try {
        chosen = wantFolder ? await chooseFolder() : await chooseZip();
      } catch (e) {
        return { json: { err: { tag: 'platform', val: `the browser did not open its picker (${(e && e.message) || e})` } } };
      }
      if (!chosen) { report.dialogs.push({ kind: 'folder', how: 'cancelled' }); return { json: { ok: null } }; }
      issued += 1;
      const token = `folder-${issued}`;
      const started = performance.now();
      const done = await files.mount(token, chosen.source);
      report.dialogs.push({ kind: 'folder', how: chosen.source.kind, ms: Math.round(performance.now() - started) });
      if (done.why) return { json: { err: { tag: 'platform', val: done.why } } };
      return { json: { ok: { name: chosen.name, token } } };
    },
  };
}
