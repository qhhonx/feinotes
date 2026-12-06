// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import {decodeObjectId} from '../w/object-link.js';

const match = /^\?id=([A-Za-z0-9_-]{44})$/.exec(location.search);
if (match && !location.hash && decodeObjectId(match[1])) {
  location.replace('../w/#object=' + match[1]);
} else {
  const english = !navigator.language.toLowerCase().startsWith('zh');
  if (english) {
    document.documentElement.lang = 'en';
    document.title = 'Open a document or folder · Fei Notes';
    document.querySelector('.invite-brand').textContent = 'Fei Notes';
    document.querySelector('h1').textContent = 'Open a document or folder';
    document.getElementById('open-web').textContent = 'Open Fei Notes on the web';
  }
  document.getElementById('invite-status').textContent = english
    ? 'This link is invalid. Check that you copied the full address.'
    : '链接无效，请检查复制的完整地址。';
}
