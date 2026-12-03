import {invitation} from './links.mjs?v=share7';
const english = !navigator.language.toLowerCase().startsWith('zh');
if (english) {
  document.documentElement.lang = 'en';
  document.title = 'Sharing invitation · Fei Notes';
  document.getElementById('get-app').href = '/en/#testflight';
  document.querySelector('.invite-brand').href = '/en/';
  document.querySelectorAll('[data-en]').forEach(el => { el.textContent = el.dataset.en; });
}
const status = document.getElementById('invite-status');
try {
  const link = invitation(location.href);
  document.getElementById('open-app').href = link.app;
  const openWeb = document.getElementById('open-web');
  openWeb.href = link.browser;
  openWeb.hidden = false;
  document.getElementById('invite-open').hidden = false;
  document.getElementById('invite-options').hidden = false;
  status.textContent = english ? 'Choose where to accept the invitation.' : '选择接受邀请的方式。';
  document.getElementById('copy-link').addEventListener('click', async event => {
    event.preventDefault();
    try {
      await navigator.clipboard.writeText(link.web);
      status.textContent = english ? 'Invitation link copied.' : '已复制邀请链接。';
    } catch {
      status.textContent = english ? 'Copy the full address from your browser’s address bar.' : '请从浏览器地址栏复制完整地址。';
    }
  });
} catch {
  status.textContent = english ? 'This invitation link is invalid. Ask the sender for a new link.' : '邀请链接无效，请向邀请者索取新的链接。';
}
