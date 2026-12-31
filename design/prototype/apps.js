// SPDX-License-Identifier: GPL-3.0-or-later
// What is inside the windows. The same content in all three designs; only the look and the arrangement change.
const APPS = {
  files: { name: 'Files', w: 860, h: 540 }, settings: { name: 'Settings', w: 900, h: 580 }, terminal: { name: 'Terminal', w: 640, h: 400 },
  tasks: { name: 'Task Manager', w: 780, h: 540 }, store: { name: 'Store', w: 880, h: 580 }, web: { name: 'Browser', w: 760, h: 500 }, music: { name: 'Music', w: 420, h: 520 },
};
const row = (l, f) => l.map(f).join('');

const FOLDER = '<svg viewBox="0 0 96 74" class="pic"><path d="M4 14a8 8 0 0 1 8-8h22l9 9h41a8 8 0 0 1 8 8v8H4z" fill="var(--fold-a)"/><rect x="4" y="21" width="88" height="49" rx="9" fill="var(--fold-b)"/><rect x="4.700" y="21.700" width="86.600" height="47.600" rx="8.300" fill="none" stroke="#fff" stroke-opacity=".35"/></svg>';
const photo = (a, b, c) => `<svg viewBox="0 0 96 74" class="pic"><defs><linearGradient id="p${a.slice(1)}" x1="0" y1="0" x2="0" y2="1"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="96" height="74" rx="9" fill="url(#p${a.slice(1)})"/><circle cx="68" cy="24" r="8" fill="#fff" opacity=".85"/><path d="M0 58c18-22 30-20 44-6 10-12 22-14 52 2v11a9 9 0 0 1-9 9H9a9 9 0 0 1-9-9z" fill="${c}"/></svg>`;
const sheet = (ink) => `<svg viewBox="0 0 96 74" class="pic"><rect x="22" y="2" width="52" height="70" rx="7" fill="#fff" stroke="#0b1a1e" stroke-opacity=".2"/><path d="M31 17h34M31 27h34M31 37h34M31 47h20" stroke="${ink}" stroke-width="3.600" stroke-linecap="round" opacity=".55"/></svg>`;
const FILES = [
  ['Projects', FOLDER, '14 things', 1], ['Holiday 2026', FOLDER, '212 things', 1], ['Invoices', FOLDER, '38 things', 1], ['Music drafts', FOLDER, '9 things', 1],
  ['Lofoten.jpg', photo('#89c8ff', '#dff1ff', '#2c6c8f'), '4.2 MB'], ['Dunes.jpg', photo('#ffb16b', '#ffe3bd', '#c6622e'), '3.8 MB'], ['Harbour.jpg', photo('#5b4b9a', '#f1a5a0', '#2a2357'), '5.1 MB'],
  ['Budget 2027', sheet('#1d8f5e'), '88 KB'], ['Letter to Ada', sheet('#4c67d6'), '24 KB'], ['Recipe', sheet('#c56a1b'), '12 KB'], ['Forest.jpg', photo('#8fd3a5', '#e6f7d8', '#1f6b4c'), '6.0 MB'], ['Notes', sheet('#8a62d9'), '9 KB'],
];
const side = (label, items) => `<nav class="side" aria-label="${label}">${row(items, (g) => (g[0] ? `<h4>${g[0]}</h4>` : '') + row(g[1], ([i, n, on, extra]) => `<button class="s-item${on ? ' on' : ''}" data-side="${n}"><span class="s-ic">${ic(i)}</span><span>${n}</span>${extra || ''}</button>`))}</nav>`;

// The pages of Settings. A row is a name, a line of help and what changes it.
const sw = (n, on) => `<button class="switch${on ? ' on' : ''}" role="switch" aria-checked="${!!on}" aria-label="${n}"></button>`;
const say = (t) => `<span class="says">${t}</span>`, push = (t) => `<button class="pill">${t}</button>`, slide = (n, v) => `<input type="range" min="0" max="100" value="${v}" aria-label="${n}">`, keys = (k) => `<span class="says"><kbd>${k.split(' ').join('</kbd> <kbd>')}</kbd></span>`;
const card = (l) => `<section class="card">${row(l, ([n, h, c]) => `<div class="set"><div><b>${n}</b><small>${h}</small></div>${c}</div>`)}</section>`;
const PAGES = {
  Wallpaper: () => row(['Cool', 'Warm', 'Instruments'], (g) => `<h4>${g}</h4><div class="papers" role="radiogroup" aria-label="${g}">${row(Object.entries(PAPERS).filter(([, p]) => p.group === g), ([k, p]) => `<button class="paper" role="radio" data-paper="${k}"><canvas width="320" height="200"></canvas><b>${p.name}</b></button>`)}</div>`) + card([['Your own picture', 'JPG, PNG or WebP', push('Choose')], ['Change by itself', 'A new one every morning', sw('Change by itself')]]),
  Windows: () => card([['Buttons', 'Where close, minimize and maximize sit', say('Right')], ['Snap to the edges', 'Drag a window to a side or corner', sw('Snap', 1)], ['Gap between windows', 'Space around snapped windows', slide('Gap', 30)], ['Border', 'Shows which window is in front', sw('Border', 1)]]) + card([['Focus follows the pointer', 'No click needed', sw('Focus follows the pointer')], ['Dim the others', 'All but the window in front', slide('Dim', 15)]]),
  Layouts: () => card([['Arrange by themselves', 'Tiles instead of overlapping', '<button class="switch" role="switch" aria-checked="false" data-tile aria-label="Arrange by themselves"></button>'], ['Pattern', 'How new windows share the space', say('Halves')], ['Per desktop', 'Each desktop can have its own', sw('Per desktop', 1)]]),
  Shortcuts: () => card([['Set', 'Works with any design', '<div class="seg"><button data-k="windows">Windows</button><button data-k="mac">macOS</button><button data-k="iterum">IterumOS</button></div>']]) + card([['Open Start', 'And close it', keys('Super')], ['Search', 'Programs, files and settings', keys('Super Space')], ['Switch windows', 'Hold to choose', keys('Super Tab')], ['Close the window', '', keys('Super Q')], ['Screenshot', 'A part of the screen', keys('Super Shift S')]]),
  Notifications: () => card([['Quiet', 'Nothing pops up', sw('Quiet')], ['Where', 'The corner they come from', say('Top right')], ['On the lock screen', 'Names only, no text', sw('On the lock screen', 1)]]),
  Screens: () => card([['Built-in screen', '2560 × 1600', say('165 Hz')], ['Size of things', 'Text, buttons and windows', slide('Size', 45)], ['Night light', 'Warmer colours after sunset', sw('Night light', 1)]]),
  Sound: () => card([['Speakers', 'Built-in', slide('Speakers', 62)], ['Microphone', 'Built-in', slide('Microphone', 45)], ['Sounds of the system', 'Off when the PC is new', sw('Sounds')]]),
  Network: () => card([['Wi-Fi', 'Connected to Reprise', sw('Wi-Fi', 1)], ['Hide this PC', 'A new address in each network', sw('Hide this PC', 1)], ['VPN', 'None yet', push('Add')]]),
  Power: () => card([['Battery', '5 hours left', say('82 %')], ['Mode', 'Speed or a longer battery', say('Balanced')], ['Screen off', 'When nobody is there', say('5 min')], ['Closing the lid', '', say('Sleep')]]),
  Security: () => card([['Disk encryption', 'Your files are unreadable without the password', say('On')], ['Programs from the store', 'Run in a sandbox', sw('Sandbox', 1)], ['Firewall', 'Nothing from outside gets in', sw('Firewall', 1)]]),
  About: () => card([['IterumOS', 'Everything is up to date', say('1.0')], ['Processor', '16 threads', say('i7')], ['Memory', '441 MB used by the system', say('16 GB')], ['Go back', 'To how it was before the last update', push('Choose')]]),
  Look: () => `<div class="hero"><canvas class="mini" width="480" height="300" aria-label="Preview of the desktop"></canvas>
        <div class="styles" role="radiogroup" aria-label="Design">${row([['windows', 'Windows'], ['mac', 'Mac'], ['iterum', 'IterumOS']], ([k, n]) => `<button class="style" role="radio" data-pick="${k}"><canvas width="160" height="100" data-thumb="${k}"></canvas><b>${n}</b></button>`)}</div></div>
        <section class="card"><div class="set"><div><b>Accent colour</b><small>For buttons and what is chosen</small></div><div class="swatches">${row(['#f2b01e', '#ff6b4a', '#ff4f8b', '#a970ff', '#4a8dff', '#18b7a6'], (c, i) => `<button style="--c:${c}" data-accent="${c}" aria-label="${c}" class="${i ? '' : 'on'}"></button>`)}</div></div>
          <div class="set"><div><b>Colours</b><small>Light, dark, or with the sun</small></div><div class="seg" data-scheme-seg><button data-s="light">Light</button><button data-s="dark">Dark</button><button data-s="auto">Sun</button></div></div>
          <div class="set"><div><b>Glass</b><small>How much shines through panels</small></div><input type="range" min="0" max="100" value="60" data-glass aria-label="Glass"></div>
          <div class="set"><div><b>Corners</b><small>How round windows are</small></div><input type="range" min="0" max="34" value="20" data-corner aria-label="Corners"></div></section>
        <section class="card"><div class="set"><div><b>Shortcuts</b><small>Any set works with any design</small></div><div class="seg" data-keys-seg><button data-k="windows">Windows</button><button data-k="mac">macOS</button><button data-k="iterum">IterumOS</button></div></div>
          <div class="set"><div><b>Colours from the wallpaper</b><small>They follow the picture</small></div><button class="switch on" role="switch" aria-checked="true" aria-label="Colours from the wallpaper"></button></div>
          <div class="set"><div><b>Arrange windows by themselves</b><small>Tiles instead of overlapping</small></div><button class="switch" role="switch" aria-checked="false" data-tile aria-label="Arrange windows by themselves"></button></div></section>`,
};
const PAGE = (n) => (PAGES[n] || PAGES.Look)();

const VIEW = {
  files: () => side('Places', [['', [['home', 'Home', 1], ['doc', 'Documents'], ['down', 'Downloads'], ['image', 'Pictures'], ['note', 'Music'], ['video', 'Videos']]], ['Drives', [['disk', 'This PC'], ['disk', 'USB stick']]], ['', [['bin', 'Trash']]]]) + `
    <div class="main">
      <div class="bar"><span class="pair"><button aria-label="Back">${ic('back')}</button><button aria-label="Forward" disabled>${ic('next')}</button></span>
        <div class="crumbs"><button>Home</button><i>›</i><button class="on">Documents</button></div>
        <label class="find">${ic('search')}<input placeholder="Search" aria-label="Search this folder"></label>
        <span class="seg views"><button aria-label="List">${ic('list')}</button><button aria-label="Icons" class="on">${ic('grid')}</button><button aria-label="Columns">${ic('cols')}</button></span></div>
      <div class="split"><div class="grid">${row(FILES, ([n, p, s, f], i) => `<button class="file${i === 4 ? ' on' : ''}" data-file="${i}">${p}<b>${n}</b><small>${s}</small></button>`)}</div>
        <aside class="info" aria-label="Preview"></aside></div>
      <div class="foot"><span>12 things</span><span>1 chosen, 4.2 MB</span><span class="room"><i style="width:38%"></i></span><span>318 GB free</span></div>
    </div>`,
  fileInfo: (i) => { const [n, p, s, f] = FILES[i]; return `<div class="shot">${p}</div><h3>${n}</h3><dl><dt>${f ? 'Contains' : 'Size'}</dt><dd>${s}</dd><dt>Changed</dt><dd>Yesterday, 18:42</dd><dt>Kind</dt><dd>${f ? 'Folder' : n.includes('.jpg') ? 'Picture' : 'Document'}</dd></dl><button class="cta">Open</button><div class="two"><button>${ic('share')}Share</button><button>${ic('bin')}Trash</button></div>`; },

  settings: () => side('Pages', [['', [['brush', 'Look', 1], ['screen', 'Wallpaper'], ['window', 'Windows'], ['tile', 'Layouts'], ['keyboard', 'Shortcuts'], ['bell', 'Notifications']]], ['PC', [['screen', 'Screens'], ['sound', 'Sound'], ['wifi', 'Network'], ['battery', 'Power'], ['shield', 'Security'], ['chip', 'About']]]]) + `
    <div class="main"><div class="bar"><h2>Look</h2><label class="find">${ic('search')}<input placeholder="Find a setting" aria-label="Find a setting"></label><button class="pill" data-code aria-pressed="false">${ic('code')}<span>Show code</span></button></div>
      <div class="scroll">${PAGE('Look')}</div>
      <pre class="code" aria-label="Code for these settings"></pre></div>`,

  terminal: () => `<div class="main term"><div class="bar"><span class="tab on">~ <button aria-label="Close tab">${ic('close')}</button></span><span class="tab">notes</span><button aria-label="New tab">${ic('plus')}</button></div>
      <pre><span class="p1">ada</span><span class="p2"> ~ </span> fetch
<div class="fetch">${MARK}<div><b>ada</b>@<b>reprise</b>
<i>System</i>   IterumOS 1.0
<i>Kernel</i>   Linux 7.3
<i>Design</i>   <span data-say="design">IterumOS</span>
<i>Started</i>  in 4.1 s
<i>Memory</i>   441 MB of 16 GB
<span class="dots"><s></s><s></s><s></s><s></s><s></s><s></s></span></div></div><span class="p1">ada</span><span class="p2"> ~ </span> iterumctl set theme.accent <em>"<span data-say="accent"></span>"</em>
<span class="ok">✓</span> The accent changed everywhere, in 18 ms
<span class="p1">ada</span><span class="p2"> ~ </span> <span class="caret"></span></pre></div>`,

  tasks: () => side('Pages', [['', [['list', 'Programs', 1], ['chip', 'Performance'], ['power', 'Startup']]]]) + `
    <div class="main"><div class="bar"><h2>Programs</h2><label class="find">${ic('search')}<input placeholder="Find a program" aria-label="Find a program"></label><button class="pill danger">End</button></div>
      <div class="meters">${row([['Processor', 23, '23 %'], ['Memory', 41, '6.6 GB'], ['Disk', 8, '12 MB/s'], ['Network', 15, '3.1 MB/s']], ([n, v, t], i) => `<div class="meter"><div class="m-top"><span>${n}</span><b data-live="${i}">${t}</b></div><canvas width="170" height="46" data-line="${i}"></canvas></div>`)}</div>
      <div class="table" role="table"><div class="tr th" role="row"><span>Name</span><span>Processor</span><span>Memory</span></div>${row([['web', 'Browser', 12.4, 1420, '6 windows'], ['music', 'Music', 2.1, 210, ''], ['files', 'Files', 0.4, 84, '2 windows'], ['store', 'Store', 1.8, 162, ''], ['terminal', 'Terminal', 0.2, 46, ''], ['settings', 'Settings', 0.1, 58, ''], ['photos', 'Pictures', 0.0, 120, '']], ([i, n, c, m, x], k) => `<button class="tr${k ? '' : ' on'}" role="row"><span class="who">${appIcon(i)}<b>${n}</b><small>${x}</small></span><span class="val"><i style="width:${Math.max(3, c * 6)}%"></i>${c.toFixed(1)} %</span><span class="val"><i style="width:${m / 15}%"></i>${m} MB</span></button>`)}</div></div>`,

  store: () => side('Pages', [['', [['star', 'Discover', 1], ['image', 'Create'], ['doc', 'Work'], ['play', 'Play'], ['code', 'Build']]], ['Yours', [['down', 'Installed'], ['up', 'Updates', 0, '<em>3</em>']]]]) + `
    <div class="main"><div class="bar"><h2>Discover</h2><label class="find">${ic('search')}<input placeholder="Search programs" aria-label="Search programs"></label></div>
      <div class="scroll"><div class="banner"><div><small>This week</small><h3>Make music from nothing</h3><p>Five programs to record, cut and mix. All free.</p><button class="cta">Look</button></div><svg viewBox="0 0 300 180" aria-hidden="true"><path d="M0 26h300v150H0z" fill="#241317"/>${row([...Array(8)], (_, i) => `<rect x="${i * 38 + 2}" y="26" width="34" height="${i === 4 ? 150 : 142}" rx="4" fill="${i === 4 ? '#ffb54a' : '#fbf1e4'}"/>`)}${row([0, 1, 3, 4, 5, 7], (i) => `<rect x="${i * 38 + 27}" y="22" width="23" height="92" rx="4" fill="#241317"/>`)}</svg></div>
        <h4>People like these</h4><div class="apps">${row([['photos', 'Darkroom', 'Develop photos', 1], ['notes', 'Paper', 'Write and sketch', 1], ['music', 'Tape', 'Record and mix', 1], ['terminal', 'Forge', 'Write code', 0], ['web', 'Lantern', 'Browse quietly', 1], ['tasks', 'Tempo', 'Watch your habits', 1]], ([i, n, d, s]) => `<div class="app">${appIcon(i)}<div><b>${n}</b><small>${d}</small><span class="trust ${s ? '' : 'open'}">${ic(s ? 'shield' : 'user')} ${s ? 'Sandboxed' : 'Full access'}</span></div><button class="get">Get</button></div>`)}</div></div></div>`,

  web: () => `<div class="main web"><div class="bar"><span class="pair"><button aria-label="Back">${ic('back')}</button><button aria-label="Forward">${ic('next')}</button></span><label class="find url">${ic('lock')}<input value="iterum.org/lofoten" aria-label="Address"></label><button aria-label="New tab">${ic('plus')}</button></div><div class="page">${photo('#7db7e8', '#ffe2c4', '#1f4f6f')}<h2>Three nights in Lofoten</h2><p>The ferry leaves Bodø at a quarter to five. By eight the wall of mountains stands in the water, and nobody on deck says a word.</p><p>We had planned to walk to Bunes the first evening. The wind had other plans, so we drank coffee in Reine and watched the light go round instead of down.</p></div></div>`,

  music: () => `<div class="main player"><div class="cover"><canvas width="600" height="600" data-cover></canvas></div><h2>Again, slower</h2><p>Reprise Quartet</p><div class="time"><i style="width:42%"></i></div><div class="t2"><span>1:48</span><span>4:12</span></div><div class="keys"><button aria-label="Previous">${ic('prev')}</button><button class="go" aria-label="Pause" data-play>${ic('pause')}</button><button aria-label="Next">${ic('skip')}</button></div></div>`,
};
