// The page's input to a Krate app blocked in a Web Worker (IC-956).
//
// A ring of fixed slots in a SharedArrayBuffer: the page writes a record
// and bumps `head`, then Atomics.notify; the worker, blocked in
// events.wait, wakes on `head` changing, reads, and bumps `tail`. A record
// is one JSON object (a press, a key, text, a resize). The ring holds
// SLOTS records; when it is full the page keeps the rest in order and
// writes them as the worker drains, so nothing typed is lost.

export const SLOTS = 256;
export const SLOT = 1024;
const HEAD = 64;

/* Whether the browser keeps its own meaning for a key the app was sent.
 * Every key goes to the app. Plain keys and the shortcuts an app draws
 * its own answer for (Save, Open, Print, Find, Select All, Undo) are the
 * app's, so the browser's dialog does not open over it (K-1196). Copy,
 * cut, paste and the tab's own keys (new tab, close, reload, address
 * bar, zoom) stay the browser's: a copy or paste event needs the
 * browser's default, and a tab you cannot close is worse. */
const APP_CHORDS = /^[sopfgdbjekazy]$/i;
export function browserKeepsKey(e) {
  if (!e.ctrlKey && !e.metaKey) return false;
  if (e.altKey) return true;
  return !APP_CHORDS.test(e.key);
}

/* The hidden field a keyboard types into, turned into what the app hears.
 *
 * One placeholder character stays at the front so Backspace always has
 * something to delete (an empty field sends no event for it). The field
 * keeps what was typed, as a real one does, and after each change the app is
 * sent the difference: Backspaces for what went, then the text that came. So
 * the keyboard sees the word it is working on: a predictive suggestion, an
 * autocorrection, dictation, an emoji, a paste, a word composed in Japanese
 * or on Android's keyboard each reach the app as exactly the change they
 * made. Emptying the field after every key hid the word from the keyboard,
 * and a suggestion tapped after "Hel" typed "HelHello" (K-1485).
 *
 * A word being composed goes as it changes too, so the app's field shows it
 * while it is typed, and `under` says how many characters of it to
 * underline. An app that draws the word itself (krate:ui/composition,
 * IC-1020) is sent the word aside with `word` instead, and the text once it
 * is chosen. */
export function hiddenField(field, send) {
  const HOLD = ' ';
  // The characters the app has been sent since the field was last emptied.
  let sent = [];
  let composing = false;
  // The word goes aside: the app draws it and has none of it in its text.
  let aside = false;
  let appDraws = false;
  // How much of what was sent came before the word being composed.
  let before = 0;
  const reset = () => {
    field.value = HOLD;
    sent = [];
    before = 0;
    try { field.setSelectionRange(1, 1); } catch { /* not in the page */ }
  };
  const sync = (e) => {
    const v = field.value;
    const held = v.startsWith(HOLD);
    if (composing && aside && held) {
      const from = HOLD.length + sent.join('').length;
      const at = (n) => Math.max(0, Math.min((n ?? v.length) - from, v.length - from));
      send.word(v.slice(from), at(field.selectionStart), at(field.selectionEnd), e);
      return;
    }
    const all = Array.from(held ? v.slice(HOLD.length) : v);
    let now = all;
    let back = 0;
    if (held) {
      let same = 0;
      while (same < sent.length && same < now.length && sent[same] === now[same]) same += 1;
      back = sent.length - same;
      now = now.slice(same);
    } else {
      // The placeholder itself went (Backspace at the front): one of the
      // app's own characters goes too.
      back = sent.length + 1;
    }
    for (let i = 0; i < back; i += 1) send.press('Backspace', e);
    // A line break from the keyboard is the Return key; from a paste it is
    // part of the text.
    const lineKey = e && /^insert(LineBreak|Paragraph)$/.test(e.inputType || '');
    const added = now.join('');
    if (lineKey && added.includes('\n')) {
      added.split('\n').forEach((piece, i) => { if (i > 0) send.press('Enter', e); send.typed(piece, e); });
      reset();
      return;
    }
    send.typed(added, e);
    sent = all;
    if (composing) send.under(Math.max(0, sent.length - before), e);
    // Put the placeholder back (and keep a long field short).
    if (!held || (sent.length > 400 && !composing)) reset();
  };
  reset();
  return {
    sync,
    reset,
    composing: () => composing,
    /* The app draws the word itself, or no longer does. */
    draws(on) { appDraws = on; },
    start(e) {
      // A keyboard can take back a word already typed to work on it again;
      // the app has that one in its text, so it is changed there.
      const again = Array.from((e && e.data) || '').length;
      composing = true;
      aside = appDraws && again === 0;
      before = Math.max(0, sent.length - again);
    },
    end(e) {
      const was = composing;
      composing = false;
      if (was && aside) send.word('', 0, 0, e);
      else if (was) send.under(0, e);
      aside = false;
      sync(e);
    },
    /* The app took or dropped the word: nothing of it is sent. */
    forget() {
      composing = false;
      aside = false;
      reset();
    },
  };
}

export function makeRing() {
  return new SharedArrayBuffer(HEAD + SLOTS * SLOT);
}

const enc = new TextEncoder();
const dec = new TextDecoder();

export function pageRing(buffer) {
  const ctrl = new Int32Array(buffer, 0, 2);
  const bytes = new Uint8Array(buffer);
  const dv = new DataView(buffer);
  const backlog = [];
  const flush = () => {
    while (backlog.length) {
      const head = Atomics.load(ctrl, 0);
      const tail = Atomics.load(ctrl, 1);
      if (head - tail >= SLOTS) return false;
      const b = enc.encode(JSON.stringify(backlog[0]));
      backlog.shift();
      const off = HEAD + (head % SLOTS) * SLOT;
      dv.setUint32(off, b.length, true);
      bytes.set(b, off + 4);
      Atomics.store(ctrl, 0, head + 1);
      Atomics.notify(ctrl, 0);
    }
    return true;
  };
  return {
    push(record) {
      // A record must fit a slot: long text is split into pieces.
      if (record.type === 'text' && enc.encode(record.text).length > SLOT - 128) {
        for (const piece of record.text.match(/[\s\S]{1,200}/gu) || []) {
          backlog.push({ ...record, text: piece });
        }
      } else {
        backlog.push(record);
      }
      if (!flush()) setTimeout(function retry() { if (!flush()) setTimeout(retry, 4); }, 4);
    },
  };
}

export function workerRing(buffer) {
  const ctrl = new Int32Array(buffer, 0, 2);
  const bytes = new Uint8Array(buffer);
  const dv = new DataView(buffer);
  return {
    // One record, waiting up to `timeout` ms (undefined: forever, 0: not at
    // all). Returns undefined when nothing came.
    take(timeout) {
      let head = Atomics.load(ctrl, 0);
      const tail = Atomics.load(ctrl, 1);
      if (head === tail) {
        if (timeout === 0) return undefined;
        Atomics.wait(ctrl, 0, head, timeout === undefined ? Infinity : timeout);
        head = Atomics.load(ctrl, 0);
        if (head === tail) return undefined;
      }
      const off = HEAD + (tail % SLOTS) * SLOT;
      const len = dv.getUint32(off, true);
      // TextDecoder refuses a view of shared memory, so copy the slot out.
      const record = JSON.parse(dec.decode(bytes.slice(off + 4, off + 4 + len)));
      Atomics.store(ctrl, 1, tail + 1);
      return record;
    },
  };
}
