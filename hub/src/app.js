// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
// Keeps the page in step with the hub, see live.rs. The hub renders every page; this only puts the new one in place of
// the old one, leaving alone what the user is typing or has opened. Without it, everything works with page loads.
'use strict';
const $ = (s, r = document) => r.querySelector(s);
const parse = html => new DOMParser().parseFromString(html, 'text/html');
const style = d => $('link[rel=stylesheet]', d)?.getAttribute('href') + $('script[src]', d)?.getAttribute('src');

// ---- putting a new page in place of the old one

// Fallbacks for browsers without scripts. A parsed page would bring their content to life.
const strip = d => { for (const n of d.querySelectorAll('noscript')) n.remove(); return d; };
// What belongs to the user or to this script.
const mine = (e, name) => (name === 'open' && e.nodeName === 'DETAILS') || (name === 'src' && e.id === 'screen');

function morph(a, b) {
  if (a.nodeType !== Node.ELEMENT_NODE) { if (a.data !== b.data) a.data = b.data; return; }
  if (a.hasAttribute('data-still')) return;
  for (const { name } of [...a.attributes]) if (!b.hasAttribute(name) && !mine(a, name)) a.removeAttribute(name);
  // Only the defaults of fields: the browser itself keeps what somebody has entered.
  for (const { name, value } of b.attributes) if (a.getAttribute(name) !== value && !mine(a, name)) a.setAttribute(name, value);
  const ids = new Set([...b.children].map(c => c.id));
  for (const c of [...a.children]) if (c.id && !ids.has(c.id)) c.remove();
  let at = a.firstChild;
  for (const y of [...b.childNodes]) {
    const x = y.id ? [...a.children].find(c => c.id === y.id) : at && !at.id && at.nodeName === y.nodeName ? at : null;
    if (!x) { a.insertBefore(document.importNode(y, true), at); continue; }
    if (x === at) at = at.nextSibling;
    else a.insertBefore(x, at);
    morph(x, y);
  }
  while (at) { const next = at.nextSibling; at.remove(); at = next; }
}

function apply(d) {
  // The hub was updated, or the login ended.
  if (style(d) !== style(document) || !$('.shell', d)) return location.reload();
  morph($('.shell'), $('.shell', strip(d)));
  document.title = d.title;
}

// ---- messages

function dismiss(t) { if (!t.classList.contains('err')) setTimeout(() => t.remove(), 6000); }
function say(text, bad) {
  const t = document.createElement('p');
  t.className = bad ? 'toast err' : 'toast';
  t.setAttribute('role', bad ? 'alert' : 'status');
  t.textContent = text;
  t.title = 'Click to close';
  $('#toasts').append(t);
  dismiss(t);
}

// ---- the connection

let socket, tries = 0, timer;
const view = () => location.pathname + location.search;
const tell = o => socket?.readyState === WebSocket.OPEN && (socket.send(JSON.stringify(o)), true);
const show = () => tell({ view: view(), visible: !document.hidden });
function status(text, on) {
  $('#link .dot').classList.toggle('on', on);
  if ($('#link .name').textContent !== text) $('#link .name').textContent = text;
}

function connect() {
  clearTimeout(timer);
  const s = socket = new WebSocket(location.origin.replace(/^http/, 'ws') + '/live');
  s.onopen = () => { tries = 0; status('Live', true); show(); };
  s.onmessage = e => typeof e.data === 'string' ? apply(parse(e.data)) : picture(e.data);
  s.onclose = async e => {
    if (e.code === 4401) return location.reload();
    status('Reconnecting', false);
    // A refused WebSocket does not say why. If the login has ended, the page leads there.
    if (tries++) {
      const r = await fetch(view(), { redirect: 'manual' }).catch(() => null);
      if (r?.type === 'opaqueredirect') return location.reload();
    }
    timer = setTimeout(connect, Math.min(500 * 2 ** tries, 10000));
  };
}
addEventListener('visibilitychange', () => {
  // A phone cuts the connection of a page in the background.
  if (!document.hidden && socket.readyState === WebSocket.CLOSED) connect();
  else show();
});

// ---- the screen of a display

function picture(blob) {
  const img = $('#screen');
  if (!img) return;
  const old = img.src;
  img.src = URL.createObjectURL(new Blob([blob], { type: 'image/bmp' }));
  if (old.startsWith('blob:')) URL.revokeObjectURL(old);
}

function tap(img, e) {
  const b = img.getBoundingClientRect(), x = e.clientX - b.left, y = e.clientY - b.top;
  const on = (at, size, pixels) => Math.min(pixels - 1, Math.max(0, Math.floor(at * pixels / size)));
  if (!tell({ tap: [on(x, b.width, img.getAttribute('width')), on(y, b.height, img.getAttribute('height'))] })) return say('Not connected to the hub', true);
  const dot = document.createElement('i');
  dot.className = 'tap';
  dot.style.left = img.offsetLeft + x + 'px';
  dot.style.top = img.offsetTop + y + 'px';
  img.after(dot);
  setTimeout(() => dot.remove(), 500);
}

addEventListener('click', e => {
  if (e.target.id === 'screen') tap(e.target, e);
  if (e.target.closest?.('.toast')) e.target.closest('.toast').remove();
});

// ---- forms, sent without leaving the page

// Fields may be called "action" or "reset", which hides the form's own properties of that name.
const action = f => (f.getAttribute('action') || location.pathname).split('#')[0];

function find(form) {
  const q = new URLSearchParams([...new FormData(form)].filter(([, v]) => v.trim()));
  history.replaceState(null, '', action(form) + (q.size ? '?' + q : ''));
  show();
}
let typing;
addEventListener('input', e => {
  const form = e.target.closest('form.search');
  if (form) { clearTimeout(typing); typing = setTimeout(find, 200, form); }
});

function post(url, body, progress) {
  return new Promise((ok, no) => {
    const x = new XMLHttpRequest(); // fetch() does not tell how far an upload is
    x.open('POST', url);
    x.upload.onprogress = e => e.lengthComputable && progress(Math.floor(e.loaded * 100 / e.total));
    x.onload = () => ok(x);
    x.onerror = () => no(new Error('The hub did not answer'));
    x.send(body);
  });
}

async function submit(form, button) {
  const files = form.getAttribute('enctype') === 'multipart/form-data';
  const data = new FormData(form, button);
  const inside = [...button.childNodes];
  button.disabled = true;
  for (const t of document.querySelectorAll('.toast.err')) t.remove();
  button.dataset.still = '';
  try {
    const x = await post(action(form), files ? data : new URLSearchParams(data), n => { if (files) button.textContent = n < 100 ? `Uploading ${n} %` : 'Checking'; });
    const d = parse(x.responseText), at = new URL(x.responseURL);
    if (!$('body', d).children.length || x.status >= 400) throw new Error(x.responseText || 'Error ' + x.status);
    if (at.pathname !== location.pathname) return location.assign(at);
    const result = $('.toast', d), failed = result?.classList.contains('err');
    if (!failed) {
      HTMLFormElement.prototype.reset.call(form); // what was entered is now what the hub has
      form.closest('details:not(.add)')?.removeAttribute('open');
    }
    if (result) say(result.textContent, failed);
    if (location.search) show(); // the answer does not know what is searched for
    else apply(d);
  } catch (e) {
    say(e.message, true);
  } finally {
    button.disabled = false;
    delete button.dataset.still;
    button.replaceChildren(...inside);
  }
}

addEventListener('submit', e => {
  const form = e.target;
  if (form.classList.contains('search')) { e.preventDefault(); clearTimeout(typing); find(form); }
  else if (form.getAttribute('method') === 'post' && action(form) !== '/logout') { e.preventDefault(); submit(form, e.submitter || $('button', form)); }
});

// ---- files dropped anywhere on the page go into the form that takes them

const carries = e => e.dataTransfer?.types.includes('Files') && $('form[data-drop]');
addEventListener('dragover', e => { if (carries(e)) { e.preventDefault(); document.body.classList.add('drag'); } });
addEventListener('dragleave', e => { if (!e.relatedTarget) document.body.classList.remove('drag'); });
addEventListener('drop', e => {
  document.body.classList.remove('drag');
  if (!carries(e)) return;
  e.preventDefault();
  for (const form of document.querySelectorAll('form[data-drop]')) {
    const input = $('input[type=file]', form), all = new DataTransfer();
    for (const f of e.dataTransfer.files) if (f.name.toLowerCase().endsWith(form.dataset.drop) && (input.multiple || !all.items.length)) all.items.add(f);
    if (!all.items.length) continue;
    input.files = all.files;
    form.closest('details')?.setAttribute('open', '');
    form.scrollIntoView({ block: 'center' });
    // Firmware waits for the button.
    if (form.dataset.drop === '.lua') form.requestSubmit();
    return;
  }
  say('Drop a ' + [...document.querySelectorAll('form[data-drop]')].map(f => f.dataset.drop).join(' or ') + ' file here', true);
});

// ---- start

strip(document);
const url = new URL(location);
if (url.searchParams.has('ok') || url.searchParams.has('err')) {
  // Loading the page again must not repeat the message.
  url.searchParams.delete('ok');
  url.searchParams.delete('err');
  history.replaceState(null, '', url);
}
document.querySelectorAll('.toast').forEach(dismiss);
connect();
