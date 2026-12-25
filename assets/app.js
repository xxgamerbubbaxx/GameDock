'use strict';
// GameDock for Android. Every word from outside is put on the page as text, never as HTML.

// ---------------------------------------------------------------- the phone
const waiting = new Map();
let calls = 0;
function ask(what, input = {}) {
  return new Promise((yes, no) => {
    const id = String(++calls);
    waiting.set(id, [yes, no]);
    Native.ask(id, what, JSON.stringify(input));
  });
}
function answer(id, value, error) {
  const w = waiting.get(id);
  waiting.delete(id);
  if (w) error === null ? w[0](value) : w[1](new Error(error));
}
const askJson = async (what, input) => JSON.parse(await ask(what, input));
const tell = (what, input) => ask(what, input).catch((e) => say(e.message));

// ---------------------------------------------------------------- saved choices
const saved = Object.assign({
  fav: [], hidden: [], added: [], left: [], covers: {}, theme: 'ember', noChristmas: false, photo: 0, dark: 72,
  goal: 0, noIntro: false, order: 'recent', played: {},
}, (() => { try { return JSON.parse(Native.load()); } catch { return {}; } })());
const save = () => Native.save(JSON.stringify(saved));
const flip = (list, id) => { const i = list.indexOf(id); i < 0 ? list.push(id) : list.splice(i, 1); save(); return i < 0; };

// ---------------------------------------------------------------- small helpers
const $ = (id) => document.getElementById(id);
const SVG = 'http://www.w3.org/2000/svg';
const ICONS = {
  play: '!M7 4.5v15l12-7.5z', grid: 'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z',
  gift: 'M4 11h16v9H4zM3 7h18v4H3zM12 7v13M12 7S10.5 3 8 3.5 8 7 12 7s6.5-3 4-3.500S12 7 12 7z',
  news: 'M4 5h13v14H6a2 2 0 0 1-2-2zM17 9h3v8a2 2 0 0 1-2 2M7.5 9h6M7.5 12.500h6M7.5 16h4',
  friends: 'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM2.5 20c0-4 3-6 6.5-6s6.5 2 6.5 6M16 4.500a3.5 3.5 0 0 1 0 6M18 14.500c2.2.8 3.5 2.700 3.5 5.5',
  gear: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 9.200a2.2 2.2 0 1 0 0-4.400 2.2 2.2 0 0 0 0 4.400zM9 19.200a2.2 2.2 0 1 0 0-4.400 2.2 2.2 0 0 0 0 4.400z',
  chart: 'M4 20h16M7 16v-5M12 16V6M17 16v-8', dice: 'M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM8.5 8.500h.01M15.5 8.500h.01M12 12h.01M8.5 15.500h.01M15.5 15.500h.01',
  search: 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4', star: 'M12 3.500l2.600 5.400 5.900.8-4.300 4.100 1 5.900L12 16.900l-5.2 2.800 1-5.900L3.5 9.700l5.900-.8z',
  back: 'M15 5l-7 7 7 7', add: 'M12 5v14M5 12h14', down: 'M6 9l6 6 6-6', more: 'M12 5h.01M12 12h.01M12 19h.01',
  hide: 'M3 3l18 18M10 6.200A9 9 0 0 1 21 12a13 13 0 0 1-2.5 3.300M6.2 7.500A13 13 0 0 0 3 12c2 4 5.300 6 9 6a9 9 0 0 0 3.700-.8',
  show: 'M3 12c2-4 5.300-6 9-6s7 2 9 6c-2 4-5.300 6-9 6s-7-2-9-6zM12 14.500a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z',
  picture: 'M4 5h16v14H4zM4 16l5-5 4 4 2.5-2.500L20 17M15.5 9h.01', copy: 'M9 9h11v11H9zM5 15H4V4h11v1', bin: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13',
  open: 'M14 4h6v6M20 4l-9 9M18 14v6H4V6h6', info: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 8h.01', block: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM6 6l12 12', done: 'M5 12.500l4.5 4.500L19 7.5',
};
function icon(name, solid) {
  const s = document.createElementNS(SVG, 'svg'), p = document.createElementNS(SVG, 'path');
  let d = ICONS[name];
  if (d[0] === '!') { solid = true; d = d.slice(1); }
  s.setAttribute('viewBox', '0 0 24 24');
  s.setAttribute('aria-hidden', 'true');
  if (solid) s.setAttribute('class', 'solid');
  p.setAttribute('d', d);
  s.append(p);
  return s;
}
/** el('div.card', {onclick}, children) */
function el(kind, props, ...kids) {
  const [tag, ...classes] = kind.split('.');
  const e = document.createElement(tag);
  if (classes.length) e.className = classes.join(' ');
  for (const [k, v] of Object.entries(props || {})) {
    if (k === 'style') e.style.cssText = v;
    else if (k in e) e[k] = v;
    else e.setAttribute(k, v);
  }
  e.append(...kids.flat(Infinity).filter((k) => k !== null && k !== undefined && k !== false));
  return e;
}
const btn = (glyph, text, onclick, kind = '') => el('button.btn' + kind, { onclick }, glyph && icon(glyph), text);
const iconBtn = (glyph, label, onclick, lit, solid) => el('button.icon' + (lit ? '.lit' : ''), { onclick, 'aria-label': label }, icon(glyph, solid));
const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;
const normalize = (t) => t.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
const cleanName = (t) => t.replace(/[®™©]/g, '').replace(/\s+/g, ' ').trim();
const hours = (min) => min < 1 ? 'Not played yet' : min < 60 ? `${Math.round(min)} min` : min < 600 ? `${(min / 60).toFixed(1)} hours` : `${Math.round(min / 60)} hours`;
function ago(ms) {
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(ms).setHours(0, 0, 0, 0)) / 864e5);
  return days <= 0 ? 'today' : days === 1 ? 'yesterday' : days < 30 ? `${days} days ago` : days < 365 ? `${plural(Math.round(days / 30.4), 'month')} ago` : 'over a year ago';
}
const size = (b) => b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.max(1, Math.round(b / 1e6))} MB`;
function left(ms) {
  const h = ms / 36e5;
  return h < 1 ? 'less than an hour' : h < 48 ? plural(Math.floor(h), 'hour') : plural(Math.floor(h / 24), 'day');
}
let toastEnd;
function say(text) {
  $('toast').textContent = text;
  $('toast').className = 'up';
  clearTimeout(toastEnd);
  toastEnd = setTimeout(() => { $('toast').className = ''; }, 3600);
}

// ---------------------------------------------------------------- themes, worked out like on the PC
const THEMES = {
  ember: ['Ember', '#1A1F27', '#F4814E'], black: ['Black', '#000000', '#F4814E'], forest: ['Forest', '#13211B', '#3FBF7F'],
  ocean: ['Ocean', '#101C2B', '#3FA2F7'], rose: ['Rose', '#24171D', '#F2709C'], violet: ['Violet', '#1C1729', '#A27BF5'], christmas: ['Christmas', '#14231C', '#E5484D'],
};
const EMBER = { bg: '#1a1f27', side: '#202630', card: '#262d37', raised: '#323a46', line: '#3b4451', accent: '#f4814e', fire: '#d15425', 'fire-lit': '#e46634' };
const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const hex = (c) => '#' + c.map((v) => v.toString(16).padStart(2, '0')).join('');
const mix = (a, b, part) => a.map((v, i) => Math.round(v + (b[i] - v) * part));
const bright = (c) => c.map((v) => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i], 0);
const contrast = (a, b) => { const [x, y] = [bright(a), bright(b)]; return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
function palette(background, accent) {
  const bg = rgb(background), wish = rgb(accent), white = [255, 255, 255], raised = mix(bg, white, 0.13);
  const steps = [...Array(21).keys()].map((i) => i / 20);
  const light = steps.map((p) => mix(wish, white, p)).find((c) => contrast(c, raised) >= 4.5) || white;
  const fire = steps.map((p) => mix(wish, [0, 0, 0], p)).find((c) => contrast(c, white) >= 4.2);
  const all = { bg, side: mix(bg, white, 0.03), card: mix(bg, white, 0.065), raised, line: mix(bg, white, 0.17), accent: light, fire, 'fire-lit': mix(fire, white, 0.12) };
  return Object.fromEntries(Object.entries(all).map(([k, v]) => [k, hex(v)]));
}
function inSeason() { const d = new Date(); return d.getMonth() === 11 && d.getDate() <= 26; }
const festive = () => inSeason() && !saved.noChristmas;
const themeNow = () => festive() ? 'christmas' : THEMES[saved.theme] && saved.theme !== 'christmas' ? saved.theme : 'ember';
function dress() {
  const now = themeNow();
  const colors = now === 'ember' ? EMBER : palette(THEMES[now][1], THEMES[now][2]);
  for (const [k, v] of Object.entries(colors)) document.documentElement.style.setProperty('--' + k, v);
  document.body.classList.toggle('photo', !!saved.photo);
  $('photo').style.backgroundImage = saved.photo ? `url(picture/background?${saved.photo})` : '';
  document.documentElement.style.setProperty('--dark', saved.dark / 100);
  $('festive').replaceChildren(...(festive() ? [...Array(16).keys()].map((i) => {
    const s = 3 + (i * 7) % 4;
    return el('i', { style: `left:${(i * 37) % 100}%;width:${s}px;height:${s}px;animation-duration:${9 + (i * 5) % 9}s;animation-delay:-${(i * 3) % 17}s` });
  }) : []));
  tell('bars', { color: colors.side });
}
const lights = () => festive() && el('div.lights', { 'aria-hidden': 'true' }, [...Array(18).keys()].map((i) =>
  el('b', { style: `background:${['#E5484D', '#F2C14E', '#3FBF7F', '#3FA2F7'][i % 4]};animation-delay:-${(i % 5) * 0.6}s` })));

// ---------------------------------------------------------------- games on this phone
const STORES = {
  'com.android.vending': 'Google Play', 'com.sec.android.app.samsungapps': 'Galaxy Store', 'com.epicgames.portal': 'Epic Games', 'com.epicgames.mobile': 'Epic Games',
  'com.amazon.venezia': 'Amazon', 'org.fdroid.fdroid': 'F-Droid', 'com.huawei.appmarket': 'AppGallery', 'com.xiaomi.mipicks': 'GetApps',
};
// Android doesn't mark these as games, but they are how people play them.
const HELPERS = {
  'com.valvesoftware.steamlink': 1, 'com.nvidia.geforcenow': 1, 'com.gamepass': 1, 'com.limelight': 1, 'com.playstation.remoteplay': 1, 'tv.parsec.client': 1, 'com.microsoft.xcloud': 1,
  'com.retroarch': 1, 'com.retroarch.aarch64': 1, 'org.ppsspp.ppsspp': 1, 'org.dolphinemu.dolphinemu': 1, 'com.mojang.minecraftpe': 1, 'com.roblox.client': 1,
};
let apps = null, usage = null, trouble = '';
let games = [];
async function scan() {
  try {
    const [a, u] = await Promise.all([askJson('apps'), askJson('usage').catch(() => null)]);
    [apps, usage, trouble] = [a, u, ''];
  } catch (e) {
    apps = apps || [];
    trouble = e.message;
  }
  sort();
}
function sort() {
  games = (apps || []).filter((a) => !saved.left.includes(a.id) && (a.game || HELPERS[a.id] || saved.added.includes(a.id))).map((a) => {
    const t = usage && usage.totals[a.id];
    return {
      ...a, name: cleanName(a.name) || a.id, minutes: t ? t[0] / 6e4 : 0, last: Math.max(t ? t[1] : 0, saved.played[a.id] || 0),
      store: STORES[a.from] || (a.system ? 'Came with the phone' : 'Installed by hand'),
    };
  }).sort((a, b) => a.name.localeCompare(b.name));
}
const game = (id) => games.find((g) => g.id === id);
const isHidden = (g) => saved.hidden.includes(g.id);
const isFav = (g) => saved.fav.includes(g.id);
const visible = () => games.filter((g) => !isHidden(g));
const iconOf = (g) => 'icon/' + encodeURIComponent(g.id) + '?' + encodeURIComponent(g.version);
const played = (g) => g.last ? 'Played ' + ago(g.last) : usage ? 'Not played yet' : '';
const facts = (g) => [played(g), g.minutes >= 1 && hours(g.minutes), size(g.size)].filter(Boolean).join('  ·  ');

/** A soft backdrop made from the game's own icon, because phones have no wide artwork. */
const blurs = new Map();
function backdrop(g, box) {
  if (saved.covers[g.id]) {
    box.style.backgroundImage = `url(picture/${encodeURIComponent(g.id)}?${saved.covers[g.id]})`;
    return;
  }
  const key = iconOf(g);
  if (!blurs.has(key)) {
    blurs.set(key, new Promise((done) => {
      const i = new Image();
      i.onload = () => {
        const c = document.createElement('canvas');
        [c.width, c.height] = [48, 28];
        const x = c.getContext('2d');
        x.filter = 'blur(6px) saturate(1.3) brightness(.62)';
        x.fillStyle = '#39414d';
        x.fillRect(-20, -20, 90, 70);
        x.drawImage(i, 28, 28, 136, 80, -8, -8, 64, 44);
        done(c.toDataURL());
      };
      i.onerror = () => done('');
      i.src = key;
    }));
  }
  blurs.get(key).then((url) => { if (url) box.style.backgroundImage = `url(${url})`; });
}
function play(g) {
  saved.played[g.id] = Date.now();
  save();
  ask('play', { id: g.id, name: g.name, share: !!circle && !circle.hidden && !isHidden(g) }).catch((e) => say(e.message));
}

// ---------------------------------------------------------------- moving around
let view = { name: 'library' }, trail = [];
let filter = 'all', words = '';
const PAGES = {};
const TABS = [['library', 'grid', 'Library'], ['free', 'gift', 'Free games'], ['news', 'news', 'News'], ['friends', 'friends', 'Friends'], ['settings', 'gear', 'Settings']];
function show(name, more) {
  if (TABS.some((t) => t[0] === name)) trail = name === 'library' ? [] : [{ name: 'library' }];
  else { view.at = $('page').scrollTop; trail.push(view); }
  view = { name, ...more };
  paint(0);
}
function goBack() {
  if ($('sheet').classList.contains('up')) { shut(); return true; }
  if (!trail.length) return false;
  view = trail.pop();
  paint(view.at || 0);
  return true;
}
function nav() {
  const asks = circle ? circle.requests.length : 0;
  const tab = (name, glyph, label, extra) => el('button' + (view.name === name ? '.on' : '') + (extra ? '.extra' : ''), { onclick: () => show(name), 'aria-current': view.name === name ? 'page' : 'false' },
    icon(glyph), label, name === 'friends' && asks > 0 && el('span.dot', { 'aria-label': plural(asks, 'friend request') }, String(asks)));
  $('nav').replaceChildren(
    el('div.brand', {}, el('span.logo', {}, icon('play')), 'GAMEDOCK'),
    ...TABS.slice(0, 4).map((t) => tab(...t)), tab('time', 'chart', 'Play time', true),
    el('button.extra', { onclick: surprise }, icon('dice'), 'Surprise me'), tab(...TABS[4]));
}
function paint(at) {
  const page = $('page'), keep = at === undefined ? page.scrollTop : at;
  nav();
  page.replaceChildren(...[PAGES[view.name]()].flat(Infinity).filter(Boolean));
  page.scrollTop = keep;
}
/** Paints again only if that page is still open and nobody is typing on it. */
function refresh(...names) {
  const a = document.activeElement;
  if (names.includes(view.name) && !(a && a.tagName === 'INPUT' && a.type !== 'range')) paint(); else nav();
}
const top_ = (title, ...right) => el('div.top', {}, el('button.icon', { onclick: goBack, 'aria-label': 'Back' }, icon('back')), el('h1.grow.clip', {}, title), right);
const heading = (title, ...right) => el('div.top', {}, el('h1.grow', {}, title), right);
const spin = () => el('div.spin', { role: 'status', 'aria-label': 'Loading' });

function sheet(...kids) {
  $('sheet').replaceChildren(el('div', { role: 'dialog' }, kids));
  $('sheet').className = 'up';
  if (document.body.classList.contains('padded')) { const b = $('sheet').querySelector('button,input'); if (b) b.focus(); }
}
function shut() { $('sheet').className = ''; $('sheet').replaceChildren(); }
const line = (glyph, text, act, note, kind = '') => el('button.item' + kind, { onclick: () => { shut(); act(); } }, icon(glyph), el('span.grow', {}, text, note && el('div.dim.small', {}, note)));
function sure(title, text, yes, act) {
  sheet(el('h2', {}, title), el('p.dim', {}, text), el('div.btns', {}, btn(null, 'Cancel', shut), btn(null, yes, () => { shut(); act(); }, '.danger')));
}

// ---------------------------------------------------------------- library
const FILTERS = [['all', 'All games'], ['fav', 'Favorites'], ['unplayed', 'Not played yet'], ['hidden', 'Hidden']];
const ORDERS = { recent: 'Recent', name: 'Name', hours: 'Most played', size: 'Biggest' };
function chosen() {
  const want = normalize(words);
  const list = games.filter((g) => (filter === 'hidden' ? isHidden(g) : !isHidden(g)) && normalize(g.name).includes(want)
    && (filter === 'fav' ? isFav(g) : filter === 'unplayed' ? !g.last : filter.startsWith('store:') ? g.store === filter.slice(6) : true));
  const by = { recent: (a, b) => b.last - a.last, hours: (a, b) => b.minutes - a.minutes, size: (a, b) => b.size - a.size }[saved.order];
  return by ? list.sort(by) : list;
}
function card(g) {
  const shot = el('div.shot', {}, !saved.covers[g.id] && el('img', { src: iconOf(g), alt: '', loading: 'lazy' }), isFav(g) && el('span.star', {}, icon('star', true)));
  backdrop(g, shot);
  return el('div.game', {},
    el('button.open', { onclick: () => show('game', { id: g.id }), 'aria-label': g.name }, shot,
      el('div.about', {}, el('div.name.clip', {}, g.name), el('div.dim.small.clip', {}, g.minutes >= 1 ? hours(g.minutes) : g.last ? played(g) : g.store))),
    el('button.play', { onclick: () => play(g), 'aria-label': 'Play ' + g.name }, el('i', {}, icon('play'))));
}
function hero(g, inLibrary) {
  const art = el('div.art');
  backdrop(g, art);
  return el('div.hero', {}, art, el('img', { src: iconOf(g), alt: '' }), el('h1', {}, g.name), el('div', {}, facts(g)),
    el('div.btns', {}, btn('play', 'Play', () => play(g), '.main'),
      inLibrary ? el('button.btn', { onclick: () => show('game', { id: g.id }) }, icon('news'), el('span.words', {}, 'Details')) : null,
      el('button.btn', { onclick: () => { say(flip(saved.fav, g.id) ? 'Added to favorites.' : 'Removed from favorites.'); paint(); }, 'aria-label': isFav(g) ? 'Remove from favorites' : 'Add to favorites' },
        el('span' + (isFav(g) ? '.tag' : ''), {}, icon('star', isFav(g))))));
}
function results() {
  const list = chosen();
  if (list.length) return el('div.grid', {}, list.map(card));
  const text = words ? 'No games match that search.' : { fav: 'No favorites yet. Open a game and press the star.', unplayed: "You've played everything here.", hidden: 'Nothing is hidden.' }[filter]
    || 'No games found on this phone. If GameDock missed one, add it yourself.';
  return el('div.empty', {}, el('div', {}, text), !words && filter === 'all' && btn('add', 'Add a game', addGame));
}
PAGES.library = () => {
  const head = el('div.top.phone', {}, el('span.logo', {}, icon('play')), el('span.brand.grow', {}, 'GAMEDOCK'),
    iconBtn('chart', 'Play time', () => show('time')), iconBtn('dice', 'Surprise me', surprise));
  if (!apps) return [head, spin()];
  const last = filter === 'all' && !words && visible().filter((g) => g.last).sort((a, b) => b.last - a.last)[0];
  const stores = [...new Set(visible().map((g) => g.store))].sort();
  const all = [...FILTERS.filter((f) => f[0] !== 'hidden' || games.some(isHidden) || filter === 'hidden'), ...(stores.length > 1 ? stores.map((s) => ['store:' + s, s]) : [])];
  const box = el('div', {}, results());
  const name = (all.find((f) => f[0] === filter) || FILTERS[0])[1];
  return [head, lights(), updateCard(), trouble && el('div.card.bad', {}, trouble),
    !usage && games.length > 0 && askUsage(true), last && hero(last, true),
    el('label.search', {}, icon('search'), el('input', { type: 'search', value: words, placeholder: 'Search your games', 'aria-label': 'Search your games', oninput: (e) => { words = e.target.value; box.replaceChildren(results()); } })),
    el('div.chips', {}, all.map(([id, label]) => el('button.chip' + (filter === id ? '.on' : ''), { onclick: () => { filter = id; paint(); } }, label))),
    el('div.bar', {}, el('h2.grow', {}, `${name} (${chosen().length})`),
      el('button.pick', { onclick: pickOrder }, ORDERS[saved.order], icon('down')), iconBtn('add', 'Add a game', addGame)), box];
};
function pickOrder() {
  sheet(el('h2', {}, 'Sort by'), el('div.list', {}, Object.entries(ORDERS).map(([id, label]) =>
    el('button.item', { onclick: () => { saved.order = id; save(); shut(); paint(); } }, el('span.grow', {}, label), saved.order === id && icon('done')))));
}
function askUsage(closable) {
  if (closable && saved.noAsk) return null;
  return el('div.card', {}, el('h2', {}, 'Show your play time'),
    el('p.dim', {}, 'Android counts how long you play. Allow “usage access” for GameDock and it can show that here. It stays on your phone.'),
    el('div.btns', {}, btn('chart', 'Allow', () => tell('allow'), '.main'), closable && btn(null, 'Not now', () => { saved.noAsk = true; save(); paint(); })),
    el('p.dim.small', {}, 'If the switch is greyed out, open GameDock’s ', el('button.tag', { onclick: () => tell('details', {}) }, 'app info'), ', press the three dots and choose “Allow restricted settings”.'));
}
function addGame() {
  const rest = (apps || []).filter((a) => !game(a.id)).sort((a, b) => a.name.localeCompare(b.name));
  const list = el('div.list');
  const fill = (t) => list.replaceChildren(...rest.filter((a) => normalize(a.name).includes(normalize(t))).map((a) =>
    el('button.item', { onclick: () => {
      saved.left = saved.left.filter((i) => i !== a.id);
      if (!saved.added.includes(a.id)) saved.added.push(a.id);
      save(); sort(); shut(); paint(); say(`${a.name} is in your library.`);
    } }, el('img', { src: iconOf(a), alt: '', loading: 'lazy' }), el('span.grow.clip', {}, a.name))));
  fill('');
  sheet(el('h2', {}, 'Add a game'), el('p.dim', {}, 'Pick any app on your phone, such as an emulator.'),
    el('label.search', { style: 'margin-top:12px' }, icon('search'), el('input', { type: 'search', placeholder: 'Search apps', 'aria-label': 'Search apps', oninput: (e) => fill(e.target.value) })), list);
}
let before = '';
/** Prefers games that have been left alone for a while. */
function pickOne(list, not, random = Math.random) {
  const pool = list.length > 1 ? list.filter((g) => g.id !== not) : list;
  const weights = pool.map((g) => g.last ? Math.min(30, 1 + (Date.now() - g.last) / 864e5) : 20);
  let spot = random() * weights.reduce((a, b) => a + b, 0);
  return pool.find((g, i) => (spot -= weights[i]) < 0) || pool[pool.length - 1];
}
function surprise() {
  const g = pickOne(visible(), before);
  if (!g) return say('There are no games to pick from yet.');
  before = g.id;
  sheet(el('div.surprise', {}, el('h2', {}, 'How about this one?'), el('img', { src: iconOf(g), alt: '' }), el('b', {}, g.name), el('div.dim', {}, [g.store, played(g)].filter(Boolean).join('  ·  '))),
    el('div.btns', {}, btn('dice', 'Another', surprise), btn('play', 'Play', () => { shut(); play(g); }, '.main')));
}

// ---------------------------------------------------------------- one game
PAGES.game = () => {
  const g = game(view.id);
  if (!g) return [top_('Not installed'), el('div.empty', {}, 'This game isn’t on your phone any more.')];
  return [top_('', iconBtn('more', 'More', () => gameMenu(g))), hero(g), gameNews(g),
    el('div.head', {}, 'About'), el('div.list', {}, [['From', g.store], ['Version', g.version || 'Unknown'], ['Space used', size(g.size)], ['Installed', new Date(g.installed).toLocaleDateString()]]
      .map(([a, b]) => el('div.item', {}, el('span.dim.grow', {}, a), el('span.clip', {}, b)))),
    el('div.btns', {}, btn('open', 'Store page', () => tell('store', { id: g.id })), btn('info', 'App info', () => tell('details', { id: g.id })))];
};
function gameMenu(g) {
  const cover = saved.covers[g.id];
  sheet(el('h2.clip', {}, g.name), el('div.list', {},
    line('picture', 'Choose a picture', () => choosePicture(g.id, () => { saved.covers[g.id] = Date.now(); })),
    cover && line('bin', 'Remove the picture', () => { delete saved.covers[g.id]; save(); tell('forgetpicture', { for: g.id }); paint(); }),
    line(isHidden(g) ? 'show' : 'hide', isHidden(g) ? 'Show in library' : 'Hide from library', () => { say(flip(saved.hidden, g.id) ? 'Hidden. Friends won’t see you play it either.' : 'Back in your library.'); paint(); }, isHidden(g) ? '' : 'Friends won’t see you play it either'),
    line('bin', 'Not a game', () => {
      saved.added = saved.added.filter((i) => i !== g.id);
      saved.left.push(g.id); save(); sort(); goBack(); say('Taken off the list. It stays installed.');
    }, 'Takes it off the list. It stays installed.')));
}
async function choosePicture(target, use) {
  try {
    if (await ask('pick', { for: target }) !== 'true') return;
    use(); save(); dress(); paint();
  } catch (e) { say(e.message); }
}

// ---------------------------------------------------------------- news
const FEEDS = ['https://insider-gaming.com/feed/', 'https://www.videogameschronicle.com/feed/', 'https://www.eurogamer.net/feed', 'https://www.pcgamer.com/rss/',
  'https://www.gamespot.com/feeds/news/', 'https://www.dexerto.com/feed/', 'https://www.gematsu.com/feed'];
const SITES = { 'insider-gaming.com': 'Insider Gaming', 'videogameschronicle.com': 'VGC', 'eurogamer.net': 'Eurogamer', 'pcgamer.com': 'PC Gamer', 'gamespot.com': 'GameSpot', 'dexerto.com': 'Dexerto', 'gematsu.com': 'Gematsu' };
function siteOf(url) {
  try {
    const u = new URL(url), host = u.hostname;
    if (u.protocol !== 'https:' || u.username) return null;
    const d = Object.keys(SITES).find((s) => host === s || host.endsWith('.' + s));
    return d ? SITES[d] : null;
  } catch { return null; }
}
function plain(text) {
  const read = (t) => new DOMParser().parseFromString(t, 'text/html').body.textContent;
  return read(read(text).replace(/<[^>]*>|\[[^\]]*\]/g, ' ')).replace(/\s+/g, ' ').trim();
}
function rss(text) {
  const doc = new DOMParser().parseFromString(text, 'text/xml');
  const field = (i, n) => { const f = [...i.children].find((c) => c.nodeName === n); return f ? f.textContent.trim() : ''; };
  return [...doc.getElementsByTagName('item')].map((i) => {
    const url = field(i, 'link');
    return { url, site: siteOf(url), title: plain(field(i, 'title')), summary: plain(field(i, 'description')).slice(0, 400), when: Date.parse(field(i, 'pubDate')) || 0 };
  }).filter((i) => i.site && i.title);
}
const wordsOf = (t) => t.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
const SURE = new Set('leak leaks leaked leaker rumor rumors rumour rumours rumored rumoured datamine datamined dataminer dataminers'.split(' '));
const MAYBE = new Set('reportedly insider insiders unannounced'.split(' '));
const isLeak = (i) => wordsOf(i.title.toLowerCase()).some((w) => SURE.has(w) || MAYBE.has(w)) || wordsOf(i.summary.slice(0, 300).toLowerCase()).some((w) => SURE.has(w));
/** The game's own name, plus the name of its series. */
function namesOf(name) {
  let full = cleanName(name);
  for (const tail of [' Enhanced', ' Definitive Edition', ' Remastered', ' Edition', ' Mobile']) if (full.endsWith(tail)) full = full.slice(0, -tail.length);
  const out = [full], cut = full.split(/:| - /);
  if (cut.length > 1) out.push(cut[0].trim(), cut.slice(1).join(' ').trim());
  for (const n of [...out]) { const m = /^(.+) (\d+|[IVX]{1,4})$/.exec(n); if (m) out.push(m[1]); }
  if (full.startsWith('Grand Theft Auto')) out.push('GTA');
  return [...new Set(out)].filter((n) => n && (n.includes(' ') || n === full || n.length >= 9 || n === 'GTA'));
}
/** Whole words only. One-word names must match capitals too, or "Among" would be everywhere. */
function mentions(title, name) {
  const t = wordsOf(title), n = wordsOf(name), same = n.length === 1 ? (a, b) => a === b : (a, b) => a.toLowerCase() === b.toLowerCase();
  return n.length > 0 && t.some((_, at) => at + n.length <= t.length && n.every((w, i) => same(t[at + i], w)));
}
let stories = null, storiesAt = 0, storiesBusy = null, newsKind = 'all';
function loadStories() {
  if (stories && Date.now() - storiesAt < 18e5) return Promise.resolve(stories);
  return storiesBusy = storiesBusy || (async () => {
    const all = await Promise.all(FEEDS.map((url) => ask('get', { url }).then(rss).catch(() => null)));
    storiesBusy = null;
    if (all.every((a) => !a)) throw new Error('Couldn’t reach the news sites. Check your internet connection.');
    const seen = new Set();
    stories = all.filter(Boolean).flat().filter((i) => !seen.has(i.url) && seen.add(i.url)).sort((a, b) => b.when - a.when);
    storiesAt = Date.now();
    return stories;
  })();
}
const story = (i) => el('button.item.story', { onclick: () => tell('open', { url: i.url }) },
  el('span.grow', {}, el('b', {}, i.title), el('span.dim.small', {}, [i.site, i.when && ago(i.when)].filter(Boolean).join('  ·  '), i.leak !== false && isLeak(i) && el('span.tag', {}, '  Unconfirmed'))));
let newsError = '';
function wantStories(...pages) {
  if (stories && Date.now() - storiesAt < 18e5) return;
  loadStories().then(() => { newsError = ''; refresh(...pages); }, (e) => { newsError = e.message; storiesAt = 0; refresh(...pages); });
}
const retry = (text, act) => el('div.empty', {}, el('div', {}, text), btn(null, 'Try again', act));
PAGES.news = () => {
  if (!newsError) wantStories('news');
  const mine = visible().map((g) => namesOf(g.name)).flat();
  const list = (stories || []).filter((i) => newsKind === 'leaks' ? isLeak(i) : newsKind === 'mine' ? mine.some((n) => mentions(i.title, n)) : true).slice(0, 60);
  return [heading('News'), el('div.chips', {}, [['all', 'Everything'], ['mine', 'Your games'], ['leaks', 'Leaks and rumors']].map(([id, label]) =>
    el('button.chip' + (newsKind === id ? '.on' : ''), { onclick: () => { newsKind = id; paint(0); } }, label))),
  newsError && !stories ? retry(newsError, () => { newsError = ''; paint(); }) : !stories ? spin()
    : list.length ? el('div.list', {}, list.map(story)) : el('div.empty', {}, newsKind === 'mine' ? 'Nothing about your games right now.' : 'Nothing here right now.')];
};
const steam = new Map();
/** Many phone games are on Steam too. Updates only show when the name is exactly the same. */
async function steamNews(g) {
  const found = JSON.parse(await ask('get', { url: `https://store.steampowered.com/api/storesearch/?term=${encodeURIComponent(g.name)}&l=english&cc=US` }));
  const same = (found.items || []).find((i) => normalize(i.name) === normalize(g.name));
  if (!same || !Number.isSafeInteger(same.id)) return [];
  const j = JSON.parse(await ask('get', { url: `https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid=${same.id}&count=5&maxlength=200&feeds=steam_community_announcements` }));
  return ((j.appnews || {}).newsitems || []).filter((n) => /^\d+$/.test(n.gid)).map((n) => ({
    title: plain(n.title || ''), summary: '', leak: false, site: 'PC version on Steam', when: n.date * 1000, url: `https://store.steampowered.com/news/app/${same.id}/view/${n.gid}`,
  }));
}
function gameNews(g) {
  if (!newsError) wantStories('game');
  if (!steam.has(g.id)) {
    steam.set(g.id, null);
    steamNews(g).catch(() => []).then((n) => { steam.set(g.id, n); if (view.id === g.id) refresh('game'); });
  }
  const names = namesOf(g.name);
  const list = [...(stories || []).filter((i) => names.some((n) => mentions(i.title, n))).slice(0, 8), ...(steam.get(g.id) || [])].sort((a, b) => b.when - a.when);
  return list.length > 0 && [el('div.head', {}, 'News'), el('div.list', {}, list.map(story))];
}

// ---------------------------------------------------------------- free games
let gifts = null, giftsAt = 0, giftsBusy = false;
function epic(j, now) {
  const out = { now: [], soon: [] };
  for (const e of (((j.data || {}).Catalog || {}).searchStore || {}).elements || []) {
    if (!e.title) continue;
    const offers = (kind) => (((e.promotions || {})[kind]) || []).flatMap((p) => p.promotionalOffers || []).filter((o) => (o.discountSetting || {}).discountPercentage === 0)
      .map((o) => [Date.parse(o.startDate), Date.parse(o.endDate)]).filter((o) => o[0] && o[1]);
    const pic = ['OfferImageWide', 'DieselStoreFrontWide', 'Thumbnail', 'OfferImageTall'].map((t) => (e.keyImages || []).find((k) => k.type === t)).find(Boolean);
    const picture = pic && /^https:\/\/[a-z0-9.-]+\.epicgames\.com\//.test(pic.url) ? pic.url + '?w=640&h=360&resize=1' : null;
    const slug = [((e.offerMappings || [])[0] || {}).pageSlug, (((e.catalogNs || {}).mappings || [])[0] || {}).pageSlug, e.productSlug]
      .filter(Boolean).map((s) => s.replace(/\/home$/, '')).find((s) => /^[A-Za-z0-9-]+$/.test(s));
    const url = 'https://store.epicgames.com/en-US/' + (slug ? 'p/' + slug : 'free-games');
    const one = { title: cleanName(e.title), store: 'Epic Games', picture, url };
    const current = offers('promotionalOffers').find(([a, b]) => a <= now && now < b);
    const next = offers('upcomingPromotionalOffers').filter(([a]) => a > now).sort((a, b) => a[0] - b[0])[0];
    if (current) out.now.push({ ...one, until: current[1] });
    else if (next) out.soon.push({ ...one, from: next[0] });
  }
  out.soon.sort((a, b) => a.from - b.from);
  return out;
}
const steamList = (j) => (j.items || []).map((i) => {
  const app = (/\/apps\/(\d+)/.exec(i.logo || '') || [])[1];
  return app && i.name && { app, title: cleanName(i.name), store: 'Steam', picture: `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/${app}/header.jpg`, url: `https://store.steampowered.com/app/${app}/` };
}).filter(Boolean);
async function loadGifts() {
  if (giftsBusy) return;
  giftsBusy = true;
  const get = (url) => ask('get', { url }).then(JSON.parse);
  const search = 'https://store.steampowered.com/search/results/?query&maxprice=free&category1=998&json=1&cc=US&l=english';
  const [e, s, a] = await Promise.allSettled([
    get('https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=en-US&country=US&allowCountries=US').then((j) => epic(j, Date.now())),
    get(search + '&specials=1').then(steamList), get(search + '&filter=topsellers').then(steamList)]);
  const ok = (r, or) => r.status === 'fulfilled' ? r.value : or;
  const first = ok(e, { now: [], soon: [] }), sale = ok(s, []);
  gifts = { now: [...first.now, ...sale], soon: first.soon, always: ok(a, []).filter((g) => !sale.some((x) => x.app === g.app)).slice(0, 30),
    missing: [e.status === 'rejected' && 'Epic Games', (s.status === 'rejected' || a.status === 'rejected') && 'Steam'].filter(Boolean) };
  [giftsAt, giftsBusy] = [Date.now(), false];
  refresh('free');
}
const gift = (g) => el('div.gift', {}, g.picture && el('img.pic', { src: g.picture, alt: '', loading: 'lazy', onerror: (e) => e.target.remove() }),
  el('div.body', {}, el('div.grow', {}, el('b', {}, g.title), el('span.dim.small', {}, g.store, g.until ? `  ·  ${left(g.until - Date.now())} left` : g.from ? `  ·  in ${left(g.from - Date.now())}` : '')),
    !g.from && btn('open', 'Get', () => tell('open', { url: g.url }), g.until || g.sale ? '.main' : '')));
PAGES.free = () => {
  if (!gifts || Date.now() - giftsAt > 18e5) loadGifts();
  if (!gifts) return [heading('Free games'), spin()];
  const part = (name, list) => list.length > 0 && [el('div.head', {}, name), el('div.free', {}, list.map(gift))];
  const none = !gifts.now.length && !gifts.soon.length && !gifts.always.length;
  return [heading('Free games'), lights(), !none && el('p.dim', {}, 'These are PC games. Claim one from your phone and it’s waiting in your account on your PC.'),
    gifts.missing.length > 0 && (none ? retry('Couldn’t reach the stores. Check your internet connection.', () => { gifts = null; paint(); }) : el('p.bad', { style: 'margin-top:10px' }, `${gifts.missing.join(' and ')} didn’t answer.`)),
    none && !gifts.missing.length && el('div.empty', {}, 'Nothing is being given away right now.'),
    part('Free to keep', gifts.now), part('Coming up', gifts.soon), part('Always free', gifts.always)].flat();
};

// ---------------------------------------------------------------- friends
const SHARED = 'Only friends you’ve accepted see when GameDock is open and which game you’re playing. Your name is also shown to people you send a request to, and to anyone who enters your code. Games you hide are never shown. Nothing is sent while friends is off.';
let me = { on: false, linked: false }, circle = null, friendsError = '', busy = false, looked = false;
const spaced = (c) => c.slice(0, 4) + '-' + c.slice(4);
async function server(path, body = {}) {
  const r = await askJson('friends', { path, body });
  if (r.status === 200) return r.body;
  const e = new Error(r.status === 401 && (me.on || circle) ? 'You’re signed out of friends on this phone.' : r.error || 'The friends server isn’t working right now.');
  e.status = r.status;
  if (r.status === 401) { me = { on: false, linked: false }; circle = null; }
  if (r.status === 409 && r.error === 'Friends is off for this account.') { circle = null; e.off = true; }
  throw e;
}
function meet(c) {
  if (!c || !c.code) return;
  c.friends.sort((a, b) => b.online - a.online || !!b.playing - !!a.playing || a.name.localeCompare(b.name));
  circle = c;
}
let checking = false;
/**
 * Checks in. A phone linked to a PC only looks: checking in would wipe the game the PC is showing.
 * Removing person 0, who doesn't exist, gives the list back and changes nothing.
 */
async function checkIn() {
  if (!me.on || checking || busy) return;
  checking = true;
  try {
    meet(me.linked ? await server('remove', { id: 0 }) : await server('sync', { playing: '' }));
    friendsError = '';
  } catch (e) { friendsError = e.off ? '' : e.message; }
  [checking, looked] = [false, true];
  refresh('friends');
}
async function act(path, body, said) {
  if (busy) return;
  busy = true;
  try {
    const c = await server(path, body);
    if (path === 'join') me.on = true;
    if (path === 'leave') { circle = null; if (!me.linked) me.on = false; }
    else if (path === 'signout') { circle = null; me = { on: false, linked: false }; }
    else meet(c);
    friendsError = '';
    say(said);
  } catch (e) { say(e.message); }
  busy = false;
  if (document.activeElement) document.activeElement.blur();
  if (view.name === 'friends') paint();
}
function field(label, max, button, go, caps) {
  const input = el('input', { type: 'text', placeholder: label, 'aria-label': label, maxLength: max, autocomplete: 'off', autocapitalize: caps ? 'characters' : 'words', spellcheck: false, onkeydown: (e) => { if (e.key === 'Enter') b.click(); } });
  const b = btn(null, button, () => { if (input.value.trim()) go(input.value.trim()); }, '.main');
  return el('div.field', {}, input, b);
}
async function link(code) {
  if (busy) return;
  busy = true;
  let said = 'Your phone and PC are linked.';
  try {
    const r = await server('use', { code });
    me = { on: true, linked: true };
    const on = ((r.data || {}).plugins || []).map((p) => /^theme-(\w+)$/.exec(p)).filter(Boolean).map((m) => m[1]).find((t) => THEMES[t] && t !== 'christmas');
    if (on) { saved.theme = on; save(); dress(); }
    if (!r.friends) { circle = null; said = 'Linked. Friends is off there, so pick a name to turn it on.'; }
  } catch (e) { said = e.message; }
  busy = false;
  if (document.activeElement) document.activeElement.blur();
  say(said);
  paint(0);
  checkIn();
}
const linkCard = () => el('div.card', {}, el('h2', {}, 'Already use GameDock on your PC?'),
  el('p.dim', {}, 'Use the same friends list and theme here. In GameDock on your PC, open Settings, make an account if you don’t have one, and press “Add a PC”. Type the code it shows.'),
  field('Code from your PC', 24, 'Link', link, true));
const person = (p, note, glyphs, more) => el('div.item', {}, el('span.face' + (p.online ? '.here' : ''), {}, (/[\p{L}\p{N}]/u.exec(p.name) || ['?'])[0].toUpperCase()),
  el('div.grow', {}, el('div.clip', {}, p.name), note), glyphs, more && iconBtn('more', 'More about ' + p.name, more));
function personMenu(p) {
  sheet(el('h2.clip', {}, p.name), el('div.list', {},
    line('bin', 'Remove friend', () => sure(`Remove ${p.name}?`, 'You won’t see each other any more. You can add each other again later.', 'Remove', () => act('remove', { id: p.id }, `${p.name} is removed.`))),
    line('block', 'Block', () => sure(`Block ${p.name}?`, 'They can’t see you or send you requests. They aren’t told.', 'Block', () => act('block', { id: p.id }, `${p.name} is blocked.`)))));
}
PAGES.friends = () => {
  if (!me.on || (!circle && me.linked && !friendsError && looked)) {
    return [heading('Friends'), el('div.card', {}, el('h2', {}, 'See what your friends are playing'),
      el('p.dim', {}, 'On PC or phone, whichever store the game comes from. No email or password.'),
      field('A name friends will see', 24, 'Turn on', (name) => act('join', { name }, 'Friends is on.'))),
    !me.linked && linkCard(), el('p.dim.small', {}, SHARED), me.linked && el('div.btns', { style: 'margin-top:14px' }, btn(null, 'Unlink this phone', unlink))];
  }
  if (!circle) return [heading('Friends'), friendsError ? retry(friendsError, () => { friendsError = ''; paint(); checkIn(); }) : spin()];
  const c = circle, group = (name, list) => list.length > 0 && [el('div.head', {}, `${name} (${list.length})`), el('div.list', {}, list)];
  return [heading('Friends', iconBtn('more', 'Friends settings', friendsMenu)), friendsError && el('div.card.bad', {}, friendsError),
    el('div.card', {}, el('div.dim.small', {}, `${c.name}, your code is`), el('div.row', {}, el('div.code.grow', {}, spaced(c.code)), btn('copy', 'Copy', () => { tell('copy', { text: spaced(c.code) }); say('Code copied.'); })),
      c.hidden && el('p.dim', {}, 'You appear offline.'), field('Friend’s code', 12, 'Add', (code) => act('add', { code }, 'Done. They show up once you’ve both said yes.'), true)),
    group('Requests', c.requests.map((p) => person(p, el('div.dim.small', {}, 'Wants to be friends'), [btn(null, 'Accept', () => act('accept', { id: p.id }, `You and ${p.name} are friends.`), '.main')], () => sheet(el('h2.clip', {}, p.name), el('div.list', {},
      line('bin', 'Decline', () => act('remove', { id: p.id }, 'Request declined.')), line('block', 'Block', () => act('block', { id: p.id }, `${p.name} is blocked.`))))))),
    group('Friends', c.friends.map((p) => person(p, el('div.small.clip' + (p.online ? '.good' : '.dim'), {}, p.playing ? 'Playing ' + p.playing : p.online ? 'Online' : 'Offline'), null, () => personMenu(p)))),
    !c.friends.length && !c.requests.length && el('div.empty', {}, 'No friends yet. Send your code to a friend, or type theirs above.'),
    group('Waiting for an answer', c.sent.map((p) => person(p, null, [btn(null, 'Take back', () => act('remove', { id: p.id }, 'Request taken back.'))]))),
    group('Blocked', c.blocked.map((p) => person(p, null, [btn(null, 'Unblock', () => act('unblock', { id: p.id }, `${p.name} is unblocked.`))])))].flat();
};
const unlink = () => sure('Unlink this phone?', 'Your PC keeps your friends list. You can link again with a new code.', 'Unlink', () => act('signout', {}, 'This phone is unlinked.'));
function friendsMenu() {
  sheet(el('h2', {}, 'Friends settings'), el('div.list', {},
    line(circle.hidden ? 'show' : 'hide', circle.hidden ? 'Appear online' : 'Appear offline', () => act('hide', { on: !circle.hidden }, circle.hidden ? 'Friends can see you again.' : 'Friends now see you as offline.')),
    line('friends', 'Change your name', () => sheet(el('h2', {}, 'Change your name'), field('New name', 24, 'Save', (name) => { shut(); act('rename', { name }, 'Your name is changed.'); }))),
    line('copy', 'Get a new code', () => sure('Get a new code?', 'The old one stops working. Your friends stay.', 'New code', () => act('newcode', {}, 'You have a new code.'))),
    me.linked && line('open', 'Unlink this phone', unlink),
    line('bin', 'Turn off friends', () => sure('Turn off friends?', `This deletes your name, code and friends list${me.linked ? ', on your PC too' : ''}. It can’t be undone.`, 'Turn off', () => act('leave', {}, 'Friends is off.')))), !me.linked && el('div', { style: 'margin-top:14px' }, linkCard()));
}

// ---------------------------------------------------------------- play time
/** Minutes of games for each of the last seven days, oldest first, and per game. */
function week(sessions, known, now = Date.now()) {
  const days = [...Array(7).keys()].map((i) => { const d = new Date(now); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - 6 + i); return { from: +d, minutes: 0 }; });
  const each = {};
  for (const [app, from, to] of sessions) {
    if (!known.has(app)) continue;
    days.forEach((d, i) => {
      const end = i < 6 ? days[i + 1].from : Infinity, part = (Math.min(to, end) - Math.max(from, d.from)) / 6e4;
      if (part > 0) { d.minutes += part; each[app] = (each[app] || 0) + part; }
    });
  }
  return { days, each, total: days.reduce((s, d) => s + d.minutes, 0) };
}
PAGES.time = () => {
  if (!apps) return [top_('Play time'), spin()];
  if (!usage) return [top_('Play time'), askUsage(false)];
  const mine = visible(), w = week(usage.sessions, new Set(mine.map((g) => g.id))), most = Math.max(...w.days.map((d) => d.minutes), 1);
  const short = (m) => m < 1 ? '' : m < 60 ? Math.round(m) + 'm' : (m / 60).toFixed(1) + 'h';
  const best = mine.filter((g) => g.minutes >= 1).sort((a, b) => b.minutes - a.minutes).slice(0, 15), goal = saved.goal * 60;
  return [top_('Play time'), el('div.card', {}, el('div.dim', {}, 'Last 7 days'), el('div.big', {}, w.total < 1 ? '0 min' : hours(w.total)),
    el('div.days', {}, w.days.map((d) => el('div.day' + (d.minutes < 1 ? '.none' : ''), {}, short(d.minutes), el('i', { style: `height:${(d.minutes / most * 72).toFixed(1)}%` }), new Date(d.from).toLocaleDateString('en-US', { weekday: 'short' }))))),
  el('div.card', {}, el('div.row', {}, el('h2.grow', {}, 'Weekly goal'), btn(null, saved.goal ? 'Change' : 'Set a goal', pickGoal)),
    saved.goal ? [el('p.dim', {}, w.total <= goal ? `${hours(w.total).replace('Not played yet', '0 min')} of ${plural(saved.goal, 'hour')}` : `${hours(w.total - goal)} over your ${plural(saved.goal, 'hour')}`),
      el('div.meter', {}, el('i', { style: `width:${Math.min(100, w.total / goal * 100)}%` }))] : el('p.dim', {}, 'Pick how many hours you want to play at most.')),
  best.length > 0 && el('div.head', {}, 'Most played on this phone'),
  best.length > 0 && el('div.list', {}, best.map((g) => el('button.item', { onclick: () => show('game', { id: g.id }) }, el('img', { src: iconOf(g), alt: '' }),
    el('span.grow', {}, el('div.clip', {}, g.name), el('div.meter', { style: 'margin-top:6px' }, el('i', { style: `width:${g.minutes / best[0].minutes * 100}%` }))), el('span.dim', {}, hours(g.minutes))))),
  el('p.dim.small', {}, 'Counted by Android, which forgets play time after about two years.')];
};
function pickGoal() {
  sheet(el('h2', {}, 'Hours a week, at most'), el('div.list', {}, [0, 3, 5, 7, 10, 14, 20, 30].map((h) =>
    el('button.item', { onclick: () => { saved.goal = h; save(); shut(); paint(); } }, el('span.grow', {}, h ? plural(h, 'hour') : 'No goal'), saved.goal === h && icon('done')))));
}

// ---------------------------------------------------------------- updates, from the same releases as the PC version
const RELEASES = 'https://api.github.com/repos/xxgamerbubbaxx/GameDock/releases?per_page=30';
const DOWNLOADS = 'https://github.com/xxgamerbubbaxx/GameDock/releases/download/';
let mine = null, found = null, percent = -1, updateAsked = 0;
const numbers = (v) => /^v?\d+\.\d+\.\d+$/.test(v) ? v.replace('v', '').split('.').map(Number) : null;
const compare = (a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
/**
 * The newest release that has an app for Android, when it isn't the one running now. PC and Android
 * share their numbers, but a release may repeat the same app or fix only this one, so the file decides.
 */
function newest(releases, me) {
  const now = numbers(me.version);
  const all = releases.filter((r) => !r.draft && numbers(r.tag_name)).map((r) => ({ r, n: numbers(r.tag_name), file: (r.assets || []).find((a) => a.name === 'GameDock.apk') }))
    .filter((x) => x.file && compare(x.n, now) >= 0).sort((a, b) => compare(b.n, a.n));
  if (!all.length) return null;
  const { r, n, file } = all[0], sha256 = (/^sha256:([0-9a-f]{64})$/.exec(file.digest || '') || [])[1];
  if (!sha256 || sha256 === me.sha256 || !file.browser_download_url.startsWith(DOWNLOADS)) return null;
  return { version: n.join('.'), url: file.browser_download_url, sha256 };
}
async function checkUpdate(byHand) {
  if (percent >= 0 || (!byHand && Date.now() - updateAsked < 6 * 36e5)) return;
  updateAsked = Date.now();
  try {
    mine = mine || await askJson('version');
    found = newest(await askJson('get', { url: RELEASES }), mine);
    if (byHand && !found) say('You have the newest version.');
  } catch { updateAsked = 0; if (byHand) say('Couldn’t check for updates. Try again later.'); }
  refresh('library', 'settings');
}
function startUpdate() {
  if (!found || percent >= 0) return;
  updateAt(0);
  // Android's own question comes next. If it's closed, the button works again.
  ask('update', { url: found.url, sha256: found.sha256 }).then(() => { percent = -1; refresh('library', 'settings'); }, (e) => updateFailed(e.message));
}
function updateAt(p) {
  percent = p;
  const b = document.querySelectorAll('.updating');
  if (b.length) b.forEach((e) => { e.textContent = p + '%'; }); else refresh('library', 'settings');
}
function updateFailed(text) { percent = -1; say(text); refresh('library', 'settings'); }
const updateCard = () => found && el('div.card.row', {}, el('div.grow', {}, el('b', {}, 'A new GameDock is out'), el('div.dim.small', {}, 'Version ' + found.version)),
  percent >= 0 ? el('span.tag.updating', {}, percent + '%') : btn('down', 'Update', startUpdate, '.main'));

// ---------------------------------------------------------------- settings
PAGES.settings = () => {
  const toggle = (title, note, on, set) => el('button.item' + (on ? '.on' : ''), { role: 'switch', 'aria-checked': String(on), onclick: () => { set(!on); save(); dress(); paint(); } },
    el('span.grow', {}, title, note && el('div.dim.small', {}, note)), el('i.switch'));
  return [heading('Settings'), updateCard(),
    el('div.head', {}, 'Look'),
    el('div.card', {}, el('h2', {}, 'Theme'), el('div.themes', {}, Object.entries(THEMES).filter(([id]) => id !== 'christmas').map(([id, [name, bg, accent]]) =>
      el('button.theme' + (themeNow() === id ? '.on' : ''), { style: `background:${bg}`, onclick: () => { saved.theme = id; if (inSeason()) saved.noChristmas = true; save(); dress(); paint(); } }, el('i', { style: `background:${accent}` }), name)))),
    el('div.card', {}, el('h2', {}, 'Your photo as the background'),
      el('div.btns', {}, btn('picture', saved.photo ? 'Change' : 'Choose a photo', () => choosePicture('background', () => { saved.photo = Date.now(); })),
        saved.photo > 0 && btn('bin', 'Remove', () => { saved.photo = 0; save(); dress(); paint(); tell('forgetpicture', { for: 'background' }); })),
      saved.photo > 0 && el('label', {}, el('div.dim.small', { style: 'margin-top:12px' }, 'How dark'), el('input', { type: 'range', min: 55, max: 95, value: saved.dark, oninput: (e) => { saved.dark = +e.target.value; document.documentElement.style.setProperty('--dark', saved.dark / 100); }, onchange: save }))),
    el('div.list', {}, inSeason() && toggle('Christmas theme', 'Lights and a little snow, until December 26', festive(), (on) => { saved.noChristmas = !on; }),
      toggle('Startup animation', '', !saved.noIntro, (on) => { saved.noIntro = !on; })),
    el('div.head', {}, 'Library'),
    el('div.list', {}, el('button.item', { onclick: addGame }, icon('add'), el('span.grow', {}, 'Add a game')),
      saved.left.length > 0 && el('button.item', { onclick: () => { saved.left = []; save(); sort(); say('Everything you took off is back.'); paint(); } }, icon('show'), el('span.grow', {}, `Bring back ${plural(saved.left.length, 'app')} you took off`)),
      el('button.item', { onclick: () => tell('allow') }, icon('chart'), el('span.grow', {}, 'Play time', el('div.dim.small', {}, usage ? 'Allowed' : 'Not allowed yet')))),
    el('div.head', {}, 'About'),
    el('div.card', {}, el('div.row', {}, el('b.grow', {}, 'GameDock for Android ' + (mine ? mine.version : '')), btn(null, 'Check for updates', () => checkUpdate(true))), el('p.dim.small', { style: 'margin-top:6px' }, 'News comes from public feeds of seven gaming sites. Opening a game’s page looks up its name on Steam. Free games come from Epic and Steam. GameDock isn’t connected to any of them.'))];
};

// ---------------------------------------------------------------- controllers
const spots = () => [...($('sheet').classList.contains('up') ? $('sheet') : document).querySelectorAll('button,input')].filter((e) => !e.disabled && e.getClientRects().length);
function pad(key) {
  document.body.classList.add('padded');
  const here = document.activeElement, on = spots().includes(here);
  if (key === 'before' || key === 'after') {
    if ($('sheet').classList.contains('up')) return;
    const at = Math.max(0, TABS.findIndex((t) => t[0] === view.name)), to = TABS[(at + (key === 'after' ? 1 : TABS.length - 1)) % TABS.length][0];
    show(to);
    const first = $('page').querySelector('button,input');
    return first && first.focus();
  }
  if (key === 'play') {
    const box = on && here.closest('.game,.hero');
    const b = box && box.querySelector('.play,.main');
    return b && b.click();
  }
  if (!on) {
    const start = $('sheet').classList.contains('up') ? spots()[0] : $('page').querySelector('.hero .main, .game .open, button') || spots()[0];
    return start && start.focus();
  }
  if (key === 'ok') return here.click();
  if (here.type === 'range' && (key === 'left' || key === 'right')) { key === 'left' ? here.stepDown(4) : here.stepUp(4); return here.dispatchEvent(new Event('input')); }
  const a = here.getBoundingClientRect(), flat = key === 'left' || key === 'right', sign = key === 'right' || key === 'down' ? 1 : -1;
  const [ax, ay] = [a.left + a.width / 2, a.top + a.height / 2];
  let best = null, least = Infinity;
  for (const e of spots()) {
    if (e === here) continue;
    const r = e.getBoundingClientRect(), dx = r.left + r.width / 2 - ax, dy = r.top + r.height / 2 - ay;
    const along = (flat ? dx : dy) * sign;
    if (along < 6) continue;
    // Things in the same row or column come first.
    const gap = flat ? Math.max(0, r.top - a.bottom, a.top - r.bottom) : Math.max(0, r.left - a.right, a.left - r.right);
    if (flat && gap > 0 && gap > along) continue;
    const score = along + gap * 3 + Math.abs(flat ? dy : dx) * 0.2;
    if (score < least) [best, least] = [e, score];
  }
  if (best) { best.focus({ preventScroll: true }); best.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'smooth' }); }
}
addEventListener('pointerdown', () => document.body.classList.remove('padded'));

// ---------------------------------------------------------------- start
$('sheet').onclick = (e) => { if (e.target === $('sheet')) shut(); };
let timer = 0;
async function onReturn() {
  clearInterval(timer);
  timer = setInterval(checkIn, 60000);
  await scan();
  refresh('library', 'game', 'time', 'settings');
  checkIn();
  checkUpdate();
}
function onAway() { clearInterval(timer); }
if (!saved.noIntro) {
  $('intro').append(el('span.logo', {}, icon('play')));
  $('intro').className = 'up';
  setTimeout(() => $('intro').remove(), 1300);
}
dress();
paint(0);
askJson('me').then((m) => { me = m; }).catch(() => {}).then(onReturn);
