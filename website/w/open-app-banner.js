// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.

const dismissedKey = 'feinotes:open-app-banner-dismissed';
const banner = document.getElementById('open-app-banner');
const action = document.getElementById('open-app-action');
const dismiss = document.getElementById('open-app-dismiss');

export function setOpenAppLanguage(language) {
  const english = !language.toLowerCase().startsWith('zh');
  document.getElementById('open-app-brand').textContent = english ? 'Fei Notes' : '飞记';
  action.textContent = english ? 'Open in App' : '在 App 中打开';
  banner.setAttribute('aria-label', english ? 'Open in the Fei Notes app' : '在飞记 App 中打开');
  dismiss.setAttribute('aria-label', english ? 'Dismiss Open in App prompt' : '关闭打开 App 提示');
}

export function openAppBannerVisible() { return !banner.hidden; }

export function setOpenAppLink(href = 'feinotes://') {
  if (href) {
    action.setAttribute('href', href);
    action.removeAttribute('aria-disabled');
  } else {
    action.removeAttribute('href');
    action.setAttribute('aria-disabled', 'true');
  }
}

export function onOpenAppClick(handler) {
  action.addEventListener('click', handler);
}

function dismissed() {
  try { return localStorage.getItem(dismissedKey) === '1'; }
  catch { return false; }
}

function hide() {
  banner.hidden = true;
  document.body.classList.remove('open-app-banner-visible');
}

const agent = navigator.userAgent;
const apple = /Macintosh|iPhone|iPad|iPod/.test(agent);
const otherBrowser = /(?:Chrome|Chromium|CriOS|FxiOS|Edg(?:A|iOS)?|OPR|OPT|DuckDuckGo|Vivaldi|YaBrowser)\//.test(agent);
const safari = /Version\/.*\bSafari\//.test(agent) && !otherBrowser;

if (location.pathname === '/w/' && apple && !safari && !dismissed()) {
  setOpenAppLanguage(navigator.language);
  banner.hidden = false;
  document.body.classList.add('open-app-banner-visible');
  dismiss.addEventListener('click', () => {
    hide();
    try { localStorage.setItem(dismissedKey, '1'); } catch {}
  });
  window.addEventListener('storage', event => {
    if (event.key === dismissedKey && event.newValue === '1') hide();
  });
}
