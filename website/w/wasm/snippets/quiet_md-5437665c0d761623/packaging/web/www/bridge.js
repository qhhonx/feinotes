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
