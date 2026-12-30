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
const mine = (e, name) => (name === 'open' && e.nodeName === 'DETAILS') || (name === 'src' && e.dataset.screen);

// Not e.id: in a form that is its field called "id".
const id = e => e.getAttribute?.('id');

function morph(a, b) {
  if (a.nodeType !== Node.ELEMENT_NODE) { if (a.data !== b.data) a.data = b.data; return; }
  if (a.hasAttribute('data-still')) return;
  for (const { name } of [...a.attributes]) if (!b.hasAttribute(name) && !mine(a, name)) a.removeAttribute(name);
  // Only the defaults of fields: the browser itself keeps what somebody has entered.
  for (const { name, value } of b.attributes) if (a.getAttribute(name) !== value && !mine(a, name)) a.setAttribute(name, value);
  const ids = new Set([...b.children].map(id));
  for (const c of [...a.children]) if (id(c) && !ids.has(id(c))) c.remove();
  let at = a.firstChild;
  for (const y of [...b.childNodes]) {
    const x = id(y) ? [...a.children].find(c => id(c) === id(y)) : at && !id(at) && at.nodeName === y.nodeName ? at : null;
    if (!x) { a.insertBefore(document.importNode(y, true), at); continue; }
    if (x === at) at = at.nextSibling;
    else a.insertBefore(x, at);
    morph(x, y);
  }
  while (at) { const next = at.nextSibling; at.remove(); at = next; }
}

function reload() { leaving = true; location.reload(); }
function apply(d) {
  // The hub was updated, or the login ended.
  if (style(d) !== style(document) || !$('.shell', d)) return reload();
  morph($('.shell'), $('.shell', strip(d)));
  document.title = d.title;
  screens();
  arrange();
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
// Nothing for a page in the background: it catches up when it is looked at.
const show = () => { tell({ view: document.hidden ? '' : view(), parts: !!window.DecompressionStream }); screens(true); };
// Which pictures are in view, or nearly. The one that can be tapped is followed closely.
let shown = '';
const near = new Set();
const seen = new IntersectionObserver(all => {
  for (const { target, isIntersecting } of all) isIntersecting ? near.add(target) : near.delete(target);
  screens();
}, { rootMargin: '200px' });
function screens(again) {
  const page = [...document.querySelectorAll('img[data-screen]')];
  for (const i of near) if (!i.isConnected) { near.delete(i); seen.unobserve(i); }
  for (const i of page) seen.observe(i); // does nothing for one that it knows
  const all = document.hidden ? [] : page.filter(i => near.has(i));
  const wanted = JSON.stringify(Object.fromEntries(all.map(i => [i.dataset.screen, i.classList.contains('close')])));
  if ((again || wanted !== shown) && tell({ screens: JSON.parse(wanted) })) shown = wanted;
}
function status(text, on) {
  $('#link .dot').classList.toggle('on', on);
  if ($('#link .name').textContent !== text) $('#link .name').textContent = text;
}

const split = html => html ? html.split(/(?=<)/) : [];
function connect() {
  clearTimeout(timer);
  const s = socket = new WebSocket(location.origin.replace(/^http/, 'ws') + '/live');
  // The page as the hub sent it last, taken apart as in pack.rs. Messages wait for the one before, as unpacking takes a moment.
  let parts = [], before = Promise.resolve();
  const take = async data => {
    if (typeof data !== 'string') {
      // Packed data starts with this byte, a picture with the ID.
      if (new Uint8Array(await data.slice(0, 1).arrayBuffer())[0] !== 0x1f) return picture(data);
      data = await new Response(data.stream().pipeThrough(new DecompressionStream('gzip'))).text();
    }
    if (data[0] === '[') for (const [at, gone, html] of JSON.parse(data)) parts.splice(at, gone, ...split(html));
    else parts = split(data);
    if (s === socket) apply(parse(parts.join('')));
  };
  s.onopen = () => { tries = 0; status('Live', true); show(); };
  s.onmessage = e => { before = before.then(() => take(e.data)).catch(console.error); };
  s.onclose = async e => {
    if (e.code === 4401) return reload();
    status('Reconnecting', false);
    // A refused WebSocket does not say why. If the login has ended, the page leads there.
    if (tries++) {
      const r = await fetch(view(), { redirect: 'manual' }).catch(() => null);
      if (r?.type === 'opaqueredirect') return reload();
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

async function picture(blob) {
  const img = document.getElementById('screen-' + await blob.slice(0, 12).text());
  if (!img) return;
  const old = img.src;
  img.src = URL.createObjectURL(blob.slice(12));
  if (old.startsWith('blob:')) URL.revokeObjectURL(old);
}

function tap(img, e) {
  const b = img.getBoundingClientRect(), x = e.clientX - b.left, y = e.clientY - b.top;
  const on = (at, size, pixels) => Math.min(pixels - 1, Math.max(0, Math.floor(at * pixels / size)));
  if (!tell({ tap: img.dataset.screen, x: on(x, b.width, img.getAttribute('width')), y: on(y, b.height, img.getAttribute('height')) })) return say('Not connected to the hub', true);
  const dot = document.createElement('i');
  dot.className = 'tap';
  dot.style.left = img.offsetLeft + x + 'px';
  dot.style.top = img.offsetTop + y + 'px';
  img.after(dot);
  setTimeout(() => dot.remove(), 500);
}

addEventListener('click', e => {
  if (e.target.matches?.('.screen.close')) tap(e.target, e);
  if (e.target.id === 'all') {
    const all = picks(), on = all.some(b => !b.checked);
    for (const b of all) b.checked = on;
    arrange();
  }
  if (e.target.closest?.('.toast')) e.target.closest('.toast').remove();
  for (const m of document.querySelectorAll('.menu[open]')) if (!m.contains(e.target)) m.open = false;
  // The hub sends the other part of the page, so what is around it stays as it is.
  const to = e.target.closest?.('.tabs a, .seg a, #others a');
  if (to && !e.button && !e.ctrlKey && !e.metaKey && !e.shiftKey && socket?.readyState === WebSocket.OPEN && !unsaved()) {
    e.preventDefault();
    if (to.href !== location.href) { history.pushState(null, '', to.href); show(); }
  }
});
addEventListener('popstate', () => { if (!tell({})) return reload(); show(); });
addEventListener('keydown', e => {
  const m = e.key === 'Escape' && [...document.querySelectorAll('.menu[open]')].at(-1);
  if (m) { m.open = false; $('summary', m).focus(); }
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
  if (e.target.matches('.editor textarea')) paint(e.target);
  arrange();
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
  const data = button.form === form ? new FormData(form, button) : new FormData(form);
  const inside = [...button.childNodes];
  if (button.dataset.busy) button.textContent = button.dataset.busy + '…';
  button.disabled = true;
  for (const t of document.querySelectorAll('.toast.err')) t.remove();
  button.dataset.still = '';
  try {
    const x = await post(action(form), files ? data : new URLSearchParams(data), n => { if (files) button.textContent = n < 100 ? `Uploading ${n} %` : 'Checking'; });
    const d = parse(x.responseText), at = new URL(x.responseURL);
    if (!$('body', d).children.length || x.status >= 400) throw new Error(x.responseText || 'Error ' + x.status);
    const result = $('.toast', d), failed = result?.classList.contains('err');
    if (failed && at.pathname !== location.pathname) throw new Error(result.textContent); // keeps what was entered
    if (at.pathname !== location.pathname) { leaving = true; return location.assign(at); }
    if (!failed) {
      HTMLFormElement.prototype.reset.call(form); // what was entered is now what the hub has
      // The list of plugins to add stays for the next one, but not in front of what was uploaded.
      const over = files ? 'details' : 'details:not(.add)';
      for (let d = form.closest(over); d; d = d.parentElement.closest(over)) d.open = false;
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

// A slider acts when it is let go.
addEventListener('change', e => { const f = e.target.closest('form[data-auto]'); if (f) submit(f, document.createElement('button')); });

// ---- choosing several displays

const picks = () => [...document.querySelectorAll('[form=together]')];
function arrange() {
  const bar = $('#together');
  if (bar) {
    const all = picks(), n = all.filter(b => b.checked).length;
    bar.classList.toggle('idle', !n);
    $('#all').textContent = n && n === all.length ? 'Choose none' : 'Choose all';
    $('.primary', bar).textContent = n > 1 ? `Do it on ${n} displays` : 'Do it now';
  }
  for (const l of document.querySelectorAll('.level')) l.hidden = l.closest('form').elements.action.value !== 'brightness';
  for (const t of document.querySelectorAll('.editor textarea')) paint(t);
}

// ---- the editor: a see-through field in front of its own text in colour

const LUA = /(--\[(=*)\[[^]*?(?:\]\2\]|$)|--[^\n]*)|(\[(=*)\[[^]*?(?:\]\4\]|$)|"(?:\\[^]|[^"\\\n])*"?|'(?:\\[^]|[^'\\\n])*'?)|\b(and|break|do|else|elseif|end|false|for|function|goto|if|in|local|nil|not|or|repeat|return|then|true|until|while)\b|\b(0x[\da-fA-F]+|\d+\.?\d*(?:[eE][+-]?\d+)?)|\b(ui|http|json|timer|tcp|wifi|miner|ping|sha256|log)\b(?=[.(])/g;
const painted = new WeakMap();
function paint(t) {
  if (painted.get(t) === t.value) return;
  painted.set(t, t.value);
  const out = document.createDocumentFragment(), text = t.value;
  let line, at = 0;
  const next = () => { line = document.createElement('span'); out.append(line); };
  const add = (s, kind) => s.split('\n').forEach((part, i) => {
    if (i) { line.append('\n'); next(); }
    if (!part) return;
    if (!kind) return line.append(part);
    const e = document.createElement('i');
    e.className = kind;
    e.textContent = part;
    line.append(e);
  });
  next();
  for (const m of text.matchAll(LUA)) {
    add(text.slice(at, m.index));
    add(m[0], m[1] !== undefined ? 'comment' : m[3] !== undefined ? 'text' : m[5] ? 'word' : m[6] ? 'number' : 'api');
    at = m.index + m[0].length;
  }
  add(text.slice(at));
  const behind = t.previousElementSibling;
  behind.replaceChildren(out);
  behind.scrollTo(t.scrollLeft, t.scrollTop);
}
addEventListener('scroll', e => { if (e.target.matches?.('.editor textarea')) e.target.previousElementSibling.scrollTo(e.target.scrollLeft, e.target.scrollTop); }, true);

// Through execCommand, so that undo knows about it.
const type = s => document.execCommand('insertText', false, s);
let escaped = false;
addEventListener('keydown', e => {
  const t = e.target;
  if (!t.matches('.editor textarea')) return;
  const start = t.value.lastIndexOf('\n', t.selectionStart - 1) + 1, before = t.value.slice(start, t.selectionStart);
  if ((e.ctrlKey || e.metaKey) && e.key === 's') { e.preventDefault(); t.form.requestSubmit(); }
  // Escape and then Tab leaves the field, for those who have no mouse.
  else if (e.key === 'Tab' && !escaped && !e.shiftKey && !e.ctrlKey && !e.altKey) { e.preventDefault(); type('  '); }
  else if (e.key === 'Enter' && !e.isComposing && !e.ctrlKey && !e.metaKey) {
    e.preventDefault();
    type('\n' + before.match(/^\s*/)[0] + (/\b(then|do|else|repeat)\s*$|\bfunction\b[^)]*\)\s*$|[{(]\s*$/.test(before) ? '  ' : ''));
  }
  escaped = e.key === 'Escape';
});
let leaving = false;
const unsaved = () => [...document.querySelectorAll('.editor textarea')].some(t => t.value !== t.defaultValue);
addEventListener('beforeunload', e => { if (!leaving && unsaved()) e.preventDefault(); });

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
arrange();
connect();
