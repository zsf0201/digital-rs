/* Digital-RS mockups — shared UI builders, icons, schematic for count4.dig */
(function () {
  const ICONS = {
    open: '<path d="M1.8 4.3a1 1 0 0 1 1-1h3l1.4 1.6h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H2.8a1 1 0 0 1-1-1z"/>',
    save: '<path d="M2.6 2.5h8l2.8 2.8v7.2a1 1 0 0 1-1 1h-9.8a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1z"/><path d="M4.6 2.6v3.5h5.3V2.6M4.5 13.4V9.4h7v4"/>',
    undo: '<path d="M5.4 3.2 2.2 6.4l3.2 3.2"/><path d="M2.6 6.4h6.6a4 4 0 0 1 0 8H6.2"/>',
    redo: '<path d="M10.6 3.2l3.2 3.2-3.2 3.2"/><path d="M13.4 6.4H6.8a4 4 0 0 0 0 8h3"/>',
    cursor: '<path d="M3.3 2.2l9 3.9-4 1.3-1.5 4.3z"/>',
    wire: '<circle cx="2.6" cy="12.6" r="1.3"/><circle cx="13.4" cy="6.9" r="1.3"/><path d="M3.9 12.6h1.8l4.7-5.7h1.7"/>',
    label: '<path d="M3.2 3.6h9.6M8 3.6v8.9M6 12.5h4"/>',
    zoomIn: '<circle cx="6.9" cy="6.9" r="4.5"/><path d="M10.2 10.2l3.3 3.3M4.9 6.9h4M6.9 4.9v4"/>',
    zoomOut: '<circle cx="6.9" cy="6.9" r="4.5"/><path d="M10.2 10.2l3.3 3.3M4.9 6.9h4"/>',
    fit: '<path d="M2.5 6V3.2a.7.7 0 0 1 .7-.7H6M10 2.5h2.8a.7.7 0 0 1 .7.7V6M13.5 10v2.8a.7.7 0 0 1-.7.7H10M6 13.5H3.2a.7.7 0 0 1-.7-.7V10"/><rect x="5.6" y="5.6" width="4.8" height="4.8" rx=".6"/>',
    play: '<path d="M4.8 2.9l8 5.1-8 5.1z" fill="currentColor" stroke="none"/>',
    pause: '<path d="M5.2 3.2v9.6M10.8 3.2v9.6" stroke-width="1.9"/>',
    step: '<path d="M4.3 3.2l7.2 4.8-7.2 4.8z"/><path d="M12.3 3.2v9.6"/>',
    reset: '<path d="M2.9 3.5v3.7h3.7"/><path d="M13.2 9.6a5.3 5.3 0 1 1-1.5-5.2"/>',
    search: '<circle cx="7" cy="7" r="4.3"/><path d="M10.2 10.2l3.2 3.2"/>',
    chevDown: '<path d="M4 6l4 4 4-4"/>',
    chevRight: '<path d="M6 4l4 4-4 4"/>',
    x: '<path d="M4 4l8 8M12 4l-8 8"/>',
    plus: '<path d="M8 3.2v9.6M3.2 8h9.6"/>',
    check: '<path d="M3.2 8.4l3 3 6.6-6.8"/>',
    clock: '<circle cx="8" cy="8" r="5.2"/><path d="M8 5v3.2l2.1 1.3"/>',
    warn: '<path d="M8 2.4l5.9 10.4H2.1z"/><path d="M8 6.3v2.9M8 10.9v.2"/>',
    chip: '<rect x="4" y="4" width="8" height="8" rx="1"/><path d="M6 2v2M10 2v2M6 12v2M10 12v2M2 6h2M2 10h2M12 6h2M12 10h2"/>',
    wave: '<path d="M1.8 10.4h2.1V5.6h3.2v4.8h3.2V5.6h2.1v4.8h1.8"/>',
    file: '<path d="M4 2.2h5l3 3v8.6H4z"/><path d="M9 2.2v3h3"/>',
    copy: '<rect x="5.4" y="5.4" width="8" height="8" rx="1"/><path d="M3.2 10.4V3.6a1 1 0 0 1 1-1h6.4"/>',
    trash: '<path d="M2.8 4.5h10.4M6 4.5V2.9h4v1.6M4.4 4.5l.6 8.6h6l.6-8.6M6.8 7v3.8M9.2 7v3.8"/>',
    eye: '<path d="M1.8 8s2.4-4.2 6.2-4.2S14.2 8 14.2 8s-2.4 4.2-6.2 4.2S1.8 8 1.8 8z"/><circle cx="8" cy="8" r="1.8"/>',
    sliders: '<path d="M2.5 4.8h11M2.5 11.2h11"/><circle cx="6" cy="4.8" r="1.5" fill="var(--surface)"/><circle cx="10.4" cy="11.2" r="1.5" fill="var(--surface)"/>',
    fsm: '<circle cx="4" cy="4.4" r="2"/><circle cx="12" cy="11.6" r="2"/><path d="M5.4 5.8l5.2 4.4M10.2 3.2h3.2v3.2"/><circle cx="4" cy="12" r="1.2" fill="currentColor"/>',
    enter: '<path d="M12.2 3.5v4.6H4.2"/><path d="M6.6 5.7 4.2 8.1l2.4 2.4"/>',
    arrowUp: '<path d="M8 12.6V3.6M4.4 7.2 8 3.6l3.6 3.6"/>',
    arrowDown: '<path d="M8 3.4v9M4.4 8.8 8 12.4l3.6-3.6"/>',
    plugin: '<path d="M6.2 2.4h3.6v2.1a1.25 1.25 0 1 0 0 2.5v2.2H7.7a1.25 1.25 0 1 0-2.5 0H3V7a1.25 1.25 0 1 0 0-2.5V2.4z"/>',
    dotgrid: '<circle cx="4" cy="4" r="1" fill="currentColor" stroke="none"/><circle cx="8" cy="4" r="1" fill="currentColor" stroke="none"/><circle cx="12" cy="4" r="1" fill="currentColor" stroke="none"/><circle cx="4" cy="8" r="1" fill="currentColor" stroke="none"/><circle cx="8" cy="8" r="1" fill="currentColor" stroke="none"/><circle cx="12" cy="8" r="1" fill="currentColor" stroke="none"/><circle cx="4" cy="12" r="1" fill="currentColor" stroke="none"/><circle cx="8" cy="12" r="1" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1" fill="currentColor" stroke="none"/>',
    bug: '<rect x="5" y="5.4" width="6" height="7.6" rx="3"/><path d="M5.8 5.2a2.2 2.2 0 0 1 4.4 0M2.6 8.2h2.4M11 8.2h2.4M2.8 11.6h2.2M11 11.6h2.2M3.2 4.8l1.9 1.4M12.8 4.8l-1.9 1.4"/>',
    layers: '<path d="M8 2.3l5.8 3.1L8 8.5 2.2 5.4z"/><path d="M2.2 8.2 8 11.3l5.8-3.1M2.2 10.8 8 13.9l5.8-3.1"/>',
  };
  const icon = (name, size = 16, sw = 1.4) =>
    `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round">${ICONS[name]}</svg>`;

  const THEMES = {
    inkline: { zh: '墨线', en: 'Inkline', appearance: 'light', pattern: 'dots' },
    graphite: { zh: '石墨', en: 'Graphite', appearance: 'dark', pattern: 'dots' },
    blueprint: { zh: '蓝图', en: 'Blueprint', appearance: 'light', pattern: 'grid' },
    phosphor: { zh: '荧光', en: 'Phosphor', appearance: 'dark', pattern: 'dots' },
  };

  const brandMark = () => `<svg class="brand-mark" viewBox="0 0 18 18" aria-hidden="true">
    <rect x="1" y="1" width="16" height="16" rx="3" fill="var(--accent)"/>
    <path d="M5.6 5h2.7a4 4 0 0 1 0 8H5.6z" fill="none" stroke="var(--accent-ink)" stroke-width="1.5" stroke-linejoin="round"/>
    <path d="M2.9 6.6h2.7M2.9 11.4h2.7M12.4 9h2.7" stroke="var(--accent-ink)" stroke-width="1.5" stroke-linecap="round"/>
  </svg>`;

  const kbd = (t) => `<span class="kbd">${t}</span>`;

  /* ── Title bar ── */
  function titlebar(theme, docTitle) {
    const t = THEMES[theme];
    return `<header class="titlebar">
      <div class="brand">${brandMark()}<span class="wordmark">Digital<span>-RS</span></span></div>
      <nav class="menus">
        ${['文件', '编辑', '视图', '仿真', '工具', '帮助'].map((m) => `<span class="menu-item">${m}</span>`).join('')}
      </nav>
      <div class="doc-title"><b>${docTitle[0]}</b>${docTitle[1] ? ' — ' + docTitle[1] : ''}</div>
      <div class="title-right">
        <span class="theme-chip"><span class="theme-swatch"></span>${t.zh}${icon('chevDown', 12)}</span>
        <div class="win-ctrls">
          <span class="wc"><svg width="12" height="12" viewBox="0 0 12 12"><path d="M2 6h8" stroke="currentColor" stroke-width="1.1"/></svg></span>
          <span class="wc"><svg width="12" height="12" viewBox="0 0 12 12"><rect x="2.2" y="2.2" width="7.6" height="7.6" fill="none" stroke="currentColor" stroke-width="1.1"/></svg></span>
          <span class="wc">${icon('x', 14, 1.2)}</span>
        </div>
      </div>
    </header>`;
  }

  /* ── Tabs ── */
  function tabbar(tabs) {
    return `<div class="tabbar">${tabs
      .map(
        (t) => `<div class="tab ${t.active ? 'active' : ''}">${icon('file', 14)}<span>${t.name}</span>${
          t.dirty ? '<span class="dirty"></span>' : `<span class="x">${icon('x', 11, 1.3)}</span>`
        }</div>`
      )
      .join('')}<div class="tab add">${icon('plus', 13)}</div></div>`;
  }

  /* ── Toolbar ── */
  function tbBtn(ic, label, opts = {}) {
    return `<span class="tb-btn ${opts.on ? 'on' : ''}" ${opts.primary ? 'style="height:28px;padding:0 10px;background:var(--accent);color:var(--accent-ink);font-weight:600;border-radius:var(--r-sm);gap:6px"' : ''}>${
      opts.primary
        ? `<span style="color:var(--accent-ink);display:inline-flex">${icon(ic, 14)}</span>`
        : ic
        ? icon(ic, 15)
        : ''
    }${label ? `<span>${label}</span>` : ''}${opts.caret ? `<span class="caret">${icon('chevDown', 11)}</span>` : ''}</span>`;
  }
  function toolbar(mode) {
    const tools =
      mode === 'fsm'
        ? `<div class="tb-group">${tbBtn('plus', '添加状态')}${tbBtn('wire', '添加转移')}${tbBtn('dotgrid', '设置初始')}</div>`
        : `<div class="tb-group">${tbBtn('cursor', '选择', { on: true })}${tbBtn('wire', '连线')}${tbBtn('label', '标注')}</div>`;
    const run = mode === 'waveform' ? tbBtn('pause', '暂停', { primary: true }) : tbBtn('play', '运行', { primary: true });
    const viewSeg =
      mode === 'fsm'
        ? `<div class="seg" style="width:148px;flex:none"><span class="on">状态机</span><span>HDL 代码</span></div>`
        : `<div class="seg" style="width:168px;flex:none"><span class="${mode !== 'waveform' && mode !== 'tests' ? 'on' : ''}">原理图</span><span class="${mode === 'waveform' ? 'on' : ''}">波形</span><span class="${mode === 'tests' ? 'on' : ''}">测试</span></div>`;
    return `<div class="toolbar">
      <div class="tb-group">${tbBtn('open', '打开')}${tbBtn('save', '保存')}</div>
      <div class="tb-sep"></div>
      <div class="tb-group">${tbBtn('undo')}${tbBtn('redo')}</div>
      <div class="tb-sep"></div>
      ${tools}
      <div class="tb-sep"></div>
      <div class="tb-group">${run}${tbBtn('step', '单步')}${tbBtn('reset', '复位')}<span class="tb-btn mono" style="font-size:12px">1× <span class="caret">${icon('chevDown', 11)}</span></span></div>
      <div class="spacer"></div>
      ${viewSeg}
      <div class="tb-sep"></div>
      <div class="tb-group">${tbBtn('zoomOut')}<span class="tb-num">100%</span>${tbBtn('zoomIn')}${tbBtn('fit')}</div>
    </div>`;
  }

  /* ── Status bar ── */
  function statusbar(left, right) {
    return `<footer class="statusbar"><div class="sb-left" style="display:flex;gap:16px;align-items:center">${left}</div><div class="sb-right">${right}</div></footer>`;
  }
  const sbItem = (html) => `<span class="sb-item">${html}</span>`;

  /* ── Mini library gate glyphs ── */
  const gateGlyph = (k) => {
    const svg = (inner) => `<svg class="glyph" width="22" height="16" viewBox="0 0 22 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">${inner}</svg>`;
    const pinsAnd = 'M0.8 5.4H3M0.8 10.6H3M16.6 8H21.2';
    switch (k) {
      case 'and': return svg(`<path d="M3 2.9h6.6a5.1 5.1 0 0 1 0 10.2H3z"/>${pinsAnd}`);
      case 'or': return svg(`<path d="M2.8 2.9c4.6 0 8.7 1.8 12.4 5.1-3.7 3.3-7.8 5.1-12.4 5.1 1.9-3.1 1.9-7.1 0-10.2z"/>M0.8 5.4h3.2M0.8 10.6h3.2M15.2 8h6"/>`);
      case 'xor': return svg(`<path d="M4.4 2.9c4.2 0 8 1.8 11.3 5.1-3.3 3.3-7.1 5.1-11.3 5.1 1.8-3.1 1.8-7.1 0-10.2z"/><path d="M1.9 2.9c1.8 3.1 1.8 7.1 0 10.2"/>M0.8 5.4h2.4M0.8 10.6h2.4M15.7 8h5.5"/>`);
      case 'nand': return svg(`<path d="M2.4 2.9h6a5.1 5.1 0 0 1 0 10.2h-6z"/><circle cx="15.7" cy="8" r="1.6"/><path d="M0.4 5.4h2M0.4 10.6h2M17.3 8h3.9"/>`);
      case 'nor': return svg(`<path d="M2.2 2.9c4.4 0 8.3 1.8 11.8 5.1-3.5 3.3-7.4 5.1-11.8 5.1 1.8-3.1 1.8-7.1 0-10.2z"/><circle cx="15.6" cy="8" r="1.6"/><path d="M0.4 5.4h3M0.4 10.6h3M17.2 8h4"/>`);
      case 'not': return svg(`<path d="M6.2 2.9 15 8l-8.8 5.1z"/><circle cx="16.7" cy="8" r="1.5"/><path d="M0.8 8h5.4"/>`);
      default: return svg(`<path d="M5.4 2.9 14 8l-8.6 5.1z"/><path d="M0.8 8h4.6M14 8h7.2"/>`);
    }
  };

  function libraryPanel() {
    const cats = [
      { name: '逻辑门', count: 8, open: true },
      { name: '触发器', count: 12 },
      { name: '输入 / 输出', count: 9 },
      { name: '74xx 系列', count: 74 },
      { name: '存储器', count: 14 },
      { name: '处理器', count: 6 },
      { name: '自定义 (WASM)', count: 3, plugin: true },
    ];
    const gates = [
      ['and', '与门', 'AND'],
      ['or', '或门', 'OR'],
      ['xor', '异或门', 'XOR'],
      ['nand', '与非门', 'NAND'],
      ['nor', '或非门', 'NOR'],
      ['not', '非门', 'NOT'],
      ['buf', '缓冲器', 'BUF'],
    ];
    return `<aside class="panel left">
      <div class="p-head"><span class="p-title">元件库</span><span class="p-meta">2,148 项</span></div>
      <div class="search">${icon('search', 14)}<span class="ph">搜索元件或 74xx…</span>${kbd('Ctrl F')}</div>
      <div class="p-body">
        ${cats
          .map((c, i) => {
            let h = `<div class="row cat">${icon(c.open ? 'chevDown' : 'chevRight', 12)}<span>${c.name}</span><span class="count">${c.count}</span></div>`;
            if (c.open) {
              h += gates
                .map((g, gi) => `<div class="row lib-item ${gi === 2 ? 'hover' : ''}">${gateGlyph(g[0])}<span class="cn">${g[1]}</span><span class="en">${g[2]}</span></div>`)
                .join('');
            }
            return h;
          })
          .join('')}
        <div class="p-sect">最近使用</div>
        ${[['chip', '74HC161', '计数器'], ['chip', '74HC4511', '译码器'], ['wave', '时钟源', 'Clock']]
          .map((r) => `<div class="row lib-item" style="padding-left:14px">${icon(r[0], 14)}<span class="cn">${r[1]}</span><span class="en">${r[2]}</span></div>`)
          .join('')}
      </div>
      <div class="p-foot"><span>拖入画布或双击添加</span><span class="mono">${icon('plugin', 13)}</span></div>
    </aside>`;
  }

  /* ── Schematic: count4.dig ── */
  function schematicSVG(selected = true) {
    const P = (x1, y1, x2, y2, cls) => `<path class="wire ${cls}" d="M${x1} ${y1}L${x2} ${y2}"/>`;
    const PL = (pts, cls) => `<path class="wire ${cls}" d="M${pts.map((p) => p.join(' ')).join('L')}"/>`;
    const dot = (x, y, cls = '') => `<circle class="jn ${cls}" cx="${x}" cy="${y}" r="2.7"/>`;
    const pinText = (x, y, t, anchor = 'start') => `<text class="pin" x="${x}" y="${y}" dy=".35em" text-anchor="${anchor}">${t}</text>`;
    const gnd = (x, y) => `<path class="sym" d="M${x - 11} ${y}h22M${x - 7} ${y + 5}h14M${x - 3} ${y + 10}h6"/>`;

    const u1 = { x: 232, y: 150, w: 180, h: 362 };
    const u2 = { x: 548, y: 186, w: 150, h: 302 };
    const disp = { x: 776, y: 196, w: 84, h: 260 };

    /* U1 pins */
    const yClk = 172, yClr = 212, yEnp = 272, yEnt = 312;
    const yData = [372, 404, 436, 468];
    const yQ = [172, 217, 262, 307], yRco = 432;
    /* U2 pins */
    const yIn = [226, 262, 298, 334];
    const yOut = [232, 264, 296, 328, 360, 392, 424];

    let s = '';

    /* wires: clock, clear, enable */
    s += P(86, yClk, 208, yClk, 'lo');
    s += P(86, yClr, 208, yClr, 'hi');
    s += P(86, yEnp, 208, yEnp, 'hi');
    s += dot(152, yEnp, 'hi') + PL([[152, yEnp], [152, yEnt], [208, yEnt]], 'hi');

    /* input connectors */
    const inputBox = (y, glyph, label) => `
      <text class="net" x="50" y="${y}" dy=".35em" text-anchor="end">${label}</text>
      <rect class="in-body" x="58" y="${y - 11}" width="28" height="22" rx="2.5"/>
      ${glyph}`;
    s += inputBox(yClk, `<path class="in-wave" d="M63.5 177h2.5v-10h4v10h4v-10h3.5"/>`, 'CLK');
    s += inputBox(yClr, `<text class="in-glyph hi" x="72" y="${yClr}" dy=".35em">1</text>`, '/CLR');
    s += inputBox(yEnp, `<text class="in-glyph hi" x="72" y="${yEnp}" dy=".35em">1</text>`, 'ENP');

    /* data inputs tied to GND */
    s += P(176, 372, 176, 468, 'lo');
    yData.forEach((y) => { s += P(176, y, 208, y, 'lo'); });
    s += dot(176, 404) + dot(176, 436);
    s += P(176, 468, 176, 492, 'lo') + gnd(176, 492);
    s += `<text class="net" x="176" y="522" text-anchor="middle">GND</text>`;

    /* U1 body */
    s += `<rect class="body" x="${u1.x}" y="${u1.y}" width="${u1.w}" height="${u1.h}"/>`;
    s += `<text class="ref" x="${u1.x + 6}" y="${u1.y - 12}">U1</text>`;
    s += `<text class="chip-name" x="${u1.x + 90}" y="344">74HC161</text>`;
    s += `<text class="chip-sub" x="${u1.x + 90}" y="363">4 位同步二进制计数器</text>`;
    s += pinText(240, yClk, 'CLK') + pinText(240, yClr, '/CLR') + pinText(240, yEnp, 'ENP') + pinText(240, yEnt, 'ENT');
    ['A', 'B', 'C', 'D'].forEach((t, i) => { s += pinText(240, yData[i], t); });
    s += pinText(404, yQ[0], 'QA', 'end') + pinText(404, yQ[1], 'QB', 'end') + pinText(404, yQ[2], 'QC', 'end') + pinText(404, yQ[3], 'QD', 'end');
    s += pinText(404, yRco, 'RCO', 'end');

    /* output wires into bus x=486 */
    const qColors = ['hi', 'lo', 'hi', 'lo'];
    yQ.forEach((y, i) => {
      s += PL([[436, y], [472, y], [486, y + 14]], qColors[i]);
      s += `<text class="net" x="446" y="${y - 8}">Q${i}</text>`;
    });
    s += `<path class="wire bus" d="M486 186V334"/>`;

    /* bus exits into U2 */
    yIn.forEach((y, i) => {
      s += PL([[486, y - 12], [498, y], [524, y]], qColors[i]);
    });

    /* U2 body */
    s += `<rect class="body" x="${u2.x}" y="${u2.y}" width="${u2.w}" height="${u2.h}"/>`;
    s += `<text class="ref" x="${u2.x + 6}" y="${u2.y - 12}">U2</text>`;
    s += `<text class="chip-name" x="${u2.x + 75}" y="352">74HC4511</text>`;
    s += `<text class="chip-sub" x="${u2.x + 75}" y="371">BCD → 七段译码</text>`;
    ['A', 'B', 'C', 'D'].forEach((t, i) => { s += pinText(556, yIn[i], t); });
    s += pinText(556, 384, 'LE') + pinText(556, 416, '/BI');
    ['a', 'b', 'c', 'd', 'e', 'f', 'g'].forEach((t, i) => { s += pinText(690, yOut[i], t, 'end'); });

    /* LE & /BI tied to VCC */
    s += P(508, 356, 508, 416, 'hi');
    s += P(508, 384, 524, 384, 'hi') + P(508, 416, 524, 416, 'hi');
    s += dot(508, 384, 'hi');
    s += `<path class="sym" d="M496 356H520"/>`;
    s += `<text class="net" x="508" y="344" text-anchor="middle">VCC</text>`;

    /* decoder outputs -> display (digit 5: a c d f g lit) */
    const segState = { a: 1, b: 0, c: 1, d: 1, e: 0, f: 1, g: 1 };
    const segNames = ['a', 'b', 'c', 'd', 'e', 'f', 'g'];
    yOut.forEach((y, i) => { s += P(722, y, 776, y, segState[segNames[i]] ? 'hi' : 'lo'); });

    /* display body & 7 segments */
    s += `<rect class="disp-body" x="${disp.x}" y="${disp.y}" width="${disp.w}" height="${disp.h}" rx="4"/>`;
    s += `<text class="ref" x="${disp.x + 2}" y="${disp.y - 12}">DS1</text>`;
    const segs = {
      a: [804, 240, 832, 240], g: [804, 306, 832, 306], d: [804, 372, 832, 372],
      f: [796, 250, 796, 296], b: [840, 250, 840, 296], e: [796, 316, 796, 362], c: [840, 316, 840, 362],
    };
    Object.keys(segs).forEach((k) => {
      const [x1, y1, x2, y2] = segs[k];
      s += `<path class="${segState[k] ? 'seg-lit' : 'seg-off'}" d="M${x1} ${y1}L${x2} ${y2}"/>`;
    });
    s += `<text class="net" x="${disp.x + 42}" y="416" text-anchor="middle" style="font-size:12px">0101</text>`;
    s += `<text class="net" x="${disp.x + 42}" y="436" text-anchor="middle" style="font-size:12px">0x5</text>`;

    /* RCO -> LED D1 -> GND */
    s += PL([[436, yRco], [470, yRco], [470, 560], [512, 560]], 'lo');
    s += `<circle class="sym" cx="526" cy="560" r="13"/>`;
    s += `<path class="sym" d="M520 553.5v13l11-6.5zM531.5 553.5v13"/>`;
    s += `<path class="sym" d="M536 540l5-4M540 544l5-4" stroke-width="1.4"/>`;
    s += `<text class="ref" x="526" y="536" text-anchor="middle">D1</text>`;
    s += `<text class="net" x="456" y="422">RCO</text>`;
    s += PL([[541, 560], [578, 560], [578, 574]], 'lo') + gnd(578, 574);

    /* selection */
    if (selected) {
      s += `<rect class="sel-outline" x="${u1.x - 8}" y="${u1.y - 8}" width="${u1.w + 16}" height="${u1.h + 16}" rx="2"/>`;
      [[u1.x - 8, u1.y - 8], [u1.x + u1.w + 8, u1.y - 8], [u1.x - 8, u1.y + u1.h + 8], [u1.x + u1.w + 8, u1.y + u1.h + 8]].forEach(([hx, hy]) => {
        s += `<rect class="sel-handle" x="${hx - 3.5}" y="${hy - 3.5}" width="7" height="7"/>`;
      });
    }
    return `<svg class="schematic" viewBox="0 0 888 764" preserveAspectRatio="xMidYMid meet"><g transform="translate(0,24)">${s}</g></svg>`;
  }

  window.DR = { ICONS, icon, THEMES, brandMark, kbd, titlebar, tabbar, toolbar, statusbar, sbItem, gateGlyph, libraryPanel, schematicSVG };
})();
