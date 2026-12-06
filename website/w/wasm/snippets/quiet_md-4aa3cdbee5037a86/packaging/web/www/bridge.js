export function notify(type, data) {
  window.dispatchEvent(new CustomEvent('feinotes', {detail:{type,data}}));
}

export function notifyDownload(name, bytes, mime) {
  notify('download-binary', {name, bytes, mime});
}

export async function copyBoardPng(bytes, deniedMessage) {
  try {
    const image = new Blob([bytes], {type:'image/png'});
    await navigator.clipboard.write([new ClipboardItem({'image/png':image})]);
  } catch {
    notify('board-clipboard-feedback', deniedMessage);
    return;
  }
  notify('board-clipboard-feedback', '');
}

const docxXml = 'application/vnd.feinotes.docxxml+xml';
const richClipboardType = 'web ' + docxXml;
const clipboardLimit = 32 * 1024 * 1024;

export async function writeCodeClipboard(text) {
  if (navigator.clipboard?.writeText) return navigator.clipboard.writeText(text);
  // Local HTTP previews can only use the browser's gesture-bound copy event.
  let written = false;
  const copy = event => {
    if (!event.clipboardData) return;
    event.clipboardData.setData('text/plain', text);
    event.preventDefault();
    written = true;
  };
  document.addEventListener('copy', copy, true);
  try {
    if (!document.execCommand('copy') || !written) throw new Error('Clipboard unavailable');
  } finally { document.removeEventListener('copy', copy, true); }
}

export async function writeDocumentClipboard(text, xml, cut) {
  const clipboard = navigator.clipboard;
  const rich = new Blob([xml], {type:docxXml});
  if (rich.size > clipboardLimit || typeof ClipboardItem === 'undefined' || !ClipboardItem.supports?.(richClipboardType)) {
    if (cut) throw new DOMException('The clipboard cannot preserve this selection.', 'NotSupportedError');
    await clipboard.writeText(text);
    return;
  }
  await clipboard.write([new ClipboardItem({
    'text/plain': new Blob([text], {type:'text/plain'}),
    [richClipboardType]: rich,
  })]);
}

// GPUI handles the first finger. Only a board that claimed that contact can
// switch to two-finger navigation. Other canvas surfaces retain their gestures.
export function installBoardNavigation(navigate) {
  let pair;
  const end = () => {
    if (pair) navigate(2, 0, 0, 0, 0, 1);
    pair = undefined;
  };
  const sample = (a, b, rect) => ({
    x: (a.clientX + b.clientX) / 2 - rect.left,
    y: (a.clientY + b.clientY) / 2 - rect.top,
    span: Math.hypot(b.clientX - a.clientX, b.clientY - a.clientY),
  });
  document.addEventListener('touchstart', event => {
    if (event.touches.length !== 2 || pair) return;
    const [a, b] = event.touches;
    if (!(a.target instanceof HTMLCanvasElement) || a.target !== b.target) return;
    if (navigate(0, 0, 0, 0, 0, 1)) {
      pair = {ids: [a.identifier, b.identifier], canvas: a.target, last: sample(a, b, a.target.getBoundingClientRect())};
      if (event.cancelable) event.preventDefault();
    }
  }, {passive: false});
  document.addEventListener('touchmove', event => {
    if (!pair) return;
    const [a, b] = pair.ids.map(id => Array.from(event.touches).find(t => t.identifier === id));
    if (!a || !b) return end();
    const next = sample(a, b, pair.canvas.getBoundingClientRect());
    const last = pair.last;
    navigate(1, last.x, last.y, next.x, next.y, last.span && next.span ? next.span / last.span : 1);
    pair.last = next;
    if (event.cancelable) event.preventDefault();
  }, {passive: false});
  const released = event => {
    if (pair && Array.from(event.changedTouches).some(t => pair.ids.includes(t.identifier))) end();
  };
  document.addEventListener('touchend', released);
  document.addEventListener('touchcancel', released);
  window.addEventListener('blur', end);
}
