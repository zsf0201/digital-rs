/* Digital-RS mockups — editor, waveform, FSM screens */
(function () {
  const { icon, kbd, titlebar, tabbar, toolbar, statusbar, sbItem, libraryPanel, schematicSVG } = window.DR;
  const B = (window.DR.build = window.DR.build || {});

  const sec = (zh, en) => `<div class="sec">${zh}${en ? `<span class="en">${en}</span>` : ''}</div>`;
  const field = (label, input) => `<div class="field"><label>${label}</label>${input}</div>`;
  const kv = (k, v, mono = true) => `<div class="kv"><span class="k">${k}</span><span class="v ${mono ? 'mono' : ''}">${v}</span></div>`;
  const bit = (v) => `<span class="bit ${v ? 'hi' : 'lo'}">${v}</span>`;
  const switchEl = (on) => `<span class="switch ${on ? '' : 'off'}"></span>`;

  function inspectorComponent() {
    return `<aside class="panel right">
      <div class="p-head"><span class="p-title">检查器</span><span class="p-meta">U1</span></div>
      <div class="ins-body">
        <div class="obj">
          <span class="obj-glyph">${icon('chip', 18)}</span>
          <div><div class="obj-name">U1 · 74HC161</div><div class="obj-sub">74xx 系列 · 计数器</div></div>
        </div>
        ${field('名称', `<div class="input">U1</div>`)}
        ${field('位置', `<div class="pair"><div class="input mono"><span class="pre">X</span>232</div><div class="input mono"><span class="pre">Y</span>150</div></div>`)}
        ${field('旋转', `<div class="seg"><span class="on">0°</span><span>90°</span><span>180°</span><span>270°</span></div>`)}
        ${sec('参数', 'Params')}
        ${kv('位宽', '4 bit')}
        ${kv('计数模式', '同步 · 向上')}
        ${kv('触发沿', '上升沿 ↑')}
        ${kv('传播延迟', '15 ns')}
        ${kv('电源电压', '5.0 V')}
        ${sec('引脚状态', 'Pins')}
        <div class="pin-row"><span class="pn">QA</span>${bit(1)}<span class="note">bit 0</span></div>
        <div class="pin-row"><span class="pn">QB</span>${bit(0)}<span class="note">bit 1</span></div>
        <div class="pin-row"><span class="pn">QC</span>${bit(1)}<span class="note">bit 2</span></div>
        <div class="pin-row"><span class="pn">QD</span>${bit(0)}<span class="note">bit 3</span></div>
        <div class="pin-row"><span class="pn">RCO</span>${bit(0)}<span class="note">进位输出</span></div>
        <div class="hint">当前仿真时刻 <span class="mono">t = 0 ns</span>，计数器处于复位状态；按 <span class="mono">空格</span> 开始运行。</div>
      </div>
    </aside>`;
  }

  B.editor = function (theme, behind) {
    const docTitle = ['count4.dig', '四路计数器'];
    const html = `
      ${titlebar(theme, docTitle)}
      ${tabbar([
        { name: 'count4.dig', active: true },
        { name: 'traffic_fsm.dig' },
        { name: 'count4_tb.dig' },
      ])}
      ${toolbar('editor')}
      <div class="workspace">
        ${libraryPanel()}
        <main class="canvas">
          ${schematicSVG(true)}
          <div class="sheet-label"><b>count4.dig</b><span>12 元件 · 9 网络 · 4 位计数器</span></div>
          <div class="zoom-pill"><span class="z">${icon('zoomOut', 14)}</span><span class="z val">100%</span><span class="z">${icon('zoomIn', 14)}</span><span class="z">${icon('fit', 14)}</span></div>
        </main>
        ${inspectorComponent()}
      </div>
      ${statusbar(
        `${sbItem('<span class="dot"></span>就绪 · 已保存')}${sbItem('仿真已暂停')}`,
        `${sbItem('X <b class="mono">412</b>　Y <b class="mono">268</b>')}${sbItem('栅格 <b class="mono">10</b>')}${sbItem('<b class="mono">12</b> 元件 · <b class="mono">9</b> 网络')}${sbItem('缩放 <b class="mono">100%</b>')}`
      )}`;
    return { html, extra: behind ? '' : '' };
  };

  /* ───────────── Waveform data ───────────── */
  function buildSignals() {
    const T = 100;
    const clk = [{ t: 0, v: 0 }];
    for (let t = 2.5; t < T; t += 2.5) clk.push({ t, v: (Math.round((t - 2.5) / 2.5) % 2 === 0) ? 1 : 0 });
    // rising edges at 2.5, 7.5, 12.5 ...
    const rst = [{ t: 0, v: 1 }, { t: 6, v: 0 }];
    const enp = [{ t: 0, v: 1 }];
    const count = [{ t: 0, v: 0 }];
    for (let k = 1; k <= 19; k++) {
      const t = 7.5 + (k - 1) * 5;
      if (t < T) count.push({ t, v: k % 16 });
    }
    const valueAt = (trans, t) => {
      let v = trans[0].v;
      for (const e of trans) { if (e.t <= t) v = e.v; else break; }
      return v;
    };
    const bitTrans = (bitIdx) => {
      const out = [{ t: 0, v: 0 }];
      for (const e of count) {
        if (e.t === 0) continue;
        const b = (e.v >> bitIdx) & 1;
        if (b !== out[out.length - 1].v) out.push({ t: e.t, v: b });
      }
      return out;
    };
    const rco = [{ t: 0, v: 0 }, { t: 77.5, v: 1 }, { t: 82.5, v: 0 }];
    return { T, clk, rst, enp, qa: bitTrans(0), qb: bitTrans(1), qc: bitTrans(2), qd: bitTrans(3), rco, count, valueAt };
  }

  function tracePath(trans, xOf, yHi, yLo) {
    const y = (v) => (v ? yHi : yLo);
    let d = `M${xOf(trans[0].t).toFixed(2)} ${y(trans[0].v)}`;
    let prev = trans[0].v;
    for (let i = 1; i < trans.length; i++) {
      const e = trans[i];
      const x = xOf(e.t).toFixed(2);
      d += `H${x}V${y(e.v)}`;
      prev = e.v;
    }
    d += `H${xOf(100).toFixed(2)}`;
    return d;
  }

  function waveformScreen(theme) {
    const W = 684, H = 486, RULER = 30, T = 100, CURSOR = 31.5;
    const sig = buildSignals();
    const xOf = (t) => (t / T) * W;
    const rows = [
      { key: 'clk', name: 'CLK', color: 'var(--ink)' },
      { key: 'rst', name: '/CLR', color: 'var(--wire-hi)' },
      { key: 'enp', name: 'ENP', color: 'var(--wire-hi)' },
      { key: 'qa', name: 'QA', color: 'var(--wire-hi)' },
      { key: 'qb', name: 'QB', color: 'var(--wire-lo)' },
      { key: 'qc', name: 'QC', color: 'var(--wire-hi)' },
      { key: 'qd', name: 'QD', color: 'var(--wire-lo)' },
      { key: 'rco', name: 'RCO', color: 'var(--wire-z)' },
      { key: 'count', name: 'count[3:0]', color: 'var(--bus)', bus: true },
    ];
    const rowH = (H - RULER) / rows.length;

    let s = '';
    /* grid */
    for (let t = 0; t <= T; t += 10) {
      const x = xOf(t).toFixed(2);
      s += `<line x1="${x}" y1="${RULER}" x2="${x}" y2="${H}" stroke="var(--line)" stroke-width="1" opacity="0.75"/>`;
    }
    for (let t = 5; t < T; t += 10) {
      const x = xOf(t).toFixed(2);
      s += `<line x1="${x}" y1="${RULER}" x2="${x}" y2="${H}" stroke="var(--line)" stroke-width="1" opacity="0.32"/>`;
    }
    s += `<line x1="0" y1="${RULER}" x2="${W}" y2="${RULER}" stroke="var(--line)" stroke-width="1"/>`;
    rows.forEach((r, i) => {
      const yb = RULER + rowH * (i + 1);
      if (i < rows.length - 1) s += `<line x1="0" y1="${yb.toFixed(2)}" x2="${W}" y2="${yb.toFixed(2)}" stroke="var(--line)" stroke-width="1" opacity="0.55"/>`;
    });

    /* ruler ticks & labels (skip label near cursor tag) */
    const xc = xOf(CURSOR);
    for (let t = 0; t <= T; t += 5) {
      const x = xOf(t);
      const major = t % 10 === 0;
      s += `<line x1="${x.toFixed(2)}" y1="${RULER - (major ? 9 : 5)}" x2="${x.toFixed(2)}" y2="${RULER}" stroke="var(--line-strong)" stroke-width="1"/>`;
      if (major) {
        if (Math.abs(x - xc) < 34) continue;
        const anchor = t === 0 ? 'start' : t === T ? 'end' : 'middle';
        const dx = t === 0 ? 3 : t === T ? -3 : 0;
        s += `<text x="${(x + dx).toFixed(2)}" y="18" text-anchor="${anchor}" font-family="var(--font-mono)" font-size="12" fill="var(--ink3)">${t}</text>`;
      }
    }
    s += `<text x="${W - 3}" y="18" text-anchor="end" font-family="var(--font-mono)" font-size="12" fill="var(--ink3)"></text>`;

    /* traces */
    rows.forEach((r, i) => {
      const y0 = RULER + i * rowH;
      if (r.bus) {
        const yLine = y0 + rowH * 0.68;
        const yText = y0 + rowH * 0.38;
        const segs = sig.count;
        for (let k = 0; k < segs.length; k++) {
          const t0 = segs[k].t;
          const t1 = k + 1 < segs.length ? segs[k + 1].t : T;
          const x0 = xOf(t0), x1 = xOf(t1);
          const pad = t0 === 0 ? 0 : 4;
          s += `<line x1="${(x0 + pad).toFixed(2)}" y1="${yLine.toFixed(2)}" x2="${(x1 - (t1 === T ? 0 : 4)).toFixed(2)}" y2="${yLine.toFixed(2)}" stroke="var(--bus)" stroke-width="3.4"/>`;
          if (t0 > 0) {
            s += `<line x1="${(x0 - 5).toFixed(2)}" y1="${(yLine + 4.5).toFixed(2)}" x2="${(x0 + 5).toFixed(2)}" y2="${(yLine - 4.5).toFixed(2)}" stroke="var(--bus)" stroke-width="1.7"/>`;
          }
          s += `<text x="${((x0 + x1) / 2).toFixed(2)}" y="${yText.toFixed(2)}" text-anchor="middle" font-family="var(--font-mono)" font-size="12" font-weight="500" fill="var(--ink)">${segs[k].v.toString(16).toUpperCase()}</text>`;
        }
      } else {
        const tr = sig[r.key];
        const yHi = y0 + rowH * 0.3, yLo = y0 + rowH * 0.7;
        s += `<path d="${tracePath(tr, xOf, yHi, yLo)}" fill="none" stroke="${r.color}" stroke-width="1.8" stroke-linejoin="miter" stroke-linecap="butt"/>`;
      }
    });

    /* cursor */
    s += `<line x1="${xc.toFixed(2)}" y1="${RULER}" x2="${xc.toFixed(2)}" y2="${H}" stroke="var(--accent)" stroke-width="1.3"/>`;
    s += `<rect x="${(xc - 29).toFixed(2)}" y="4" width="58" height="19" rx="2.5" fill="var(--accent)"/>`;
    s += `<text x="${xc.toFixed(2)}" y="13.5" dy=".35em" text-anchor="middle" font-family="var(--font-mono)" font-size="12" font-weight="600" fill="var(--accent-ink)">31.5 ns</text>`;
    s += `<path d="M${(xc - 4).toFixed(2)} 23h8l-4 5z" fill="var(--accent)"/>`;

    const valBadge = (v) => (v > 9 ? v.toString(16).toUpperCase() : String(v));
    const labels = rows
      .map((r) => {
        const v = r.bus ? sig.valueAt(sig.count, CURSOR) : sig.valueAt(sig[r.key], CURSOR);
        return `<div class="wf-label ${r.key === 'qa' ? 'cur' : ''}"><span class="chip" style="background:${r.color}"></span><span class="nm mono">${r.name}</span><span class="vv mono">${valBadge(v)}</span></div>`;
      })
      .join('');

    /* overview */
    const OW = 684, OH = 76;
    const ox = (t) => (t / T) * OW;
    let ov = `<line x1="0" y1="${OH - 16}" x2="${OW}" y2="${OH - 16}" stroke="var(--line)" stroke-width="1" opacity="0.6"/>`;
    ov += `<path d="${tracePath(sig.clk, ox, 12, 24)}" fill="none" stroke="var(--ink2)" stroke-width="1.2"/>`;
    ov += `<path d="${tracePath(sig.qa, ox, 30, 40)}" fill="none" stroke="var(--wire-hi)" stroke-width="1.2"/>`;
    ov += `<line x1="0" y1="56" x2="${OW}" y2="56" stroke="var(--bus)" stroke-width="3" opacity="0.85"/>`;
    sig.count.forEach((e, k) => {
      if (e.t > 0 && k % 2 === 1) ov += `<line x1="${(ox(e.t) - 3).toFixed(1)}" y1="60" x2="${(ox(e.t) + 3).toFixed(1)}" y2="52" stroke="var(--bus)" stroke-width="1.4"/>`;
    });
    ov += `<line x1="${ox(CURSOR).toFixed(2)}" y1="4" x2="${ox(CURSOR).toFixed(2)}" y2="${OH - 4}" stroke="var(--accent)" stroke-width="1.4"/>`;
    ov += `<rect x="1" y="1" width="${OW - 2}" height="${OH - 2}" fill="none" stroke="var(--line-control)" stroke-width="1.2" opacity="0.6"/>`;
    ov += `<text x="6" y="${OH - 4}" font-family="var(--font-mono)" font-size="12" fill="var(--ink3)">0</text>`;
    ov += `<text x="${OW - 6}" y="${OH - 4}" text-anchor="end" font-family="var(--font-mono)" font-size="12" fill="var(--ink3)">100 ns</text>`;

    const events = [
      ['27.5 ns', 'count[3:0]', '变化', '4 → 5 (0x5)', true],
      ['27.5 ns', 'QA', '上升沿', '0 → 1', false],
      ['30.0 ns', 'CLK', '下降沿', '1 → 0', false],
      ['32.5 ns', 'CLK', '上升沿', '0 → 1', false],
      ['32.5 ns', 'count[3:0]', '变化', '5 → 6 (0x6)', false],
    ];

    const right = `<aside class="panel right">
      <div class="p-head"><span class="p-title">信号</span><span class="p-meta">QA</span></div>
      <div class="ins-body">
        <div class="obj">
          <span class="obj-glyph">${icon('wave', 18)}</span>
          <div><div class="obj-name">QA · 计数位 0</div><div class="obj-sub">数字信号 · 输出引脚</div></div>
        </div>
        ${sec('时序参数', 'Timing')}
        ${kv('周期', '10 ns')}
        ${kv('频率', '100 MHz')}
        ${kv('占空比', '50.0 %')}
        ${kv('上升沿', '3 次 · 至光标')}
        ${sec('光标位置', 'Cursor')}
        ${kv('时间', '31.5 ns')}
        ${kv('计数', '5 · 0101₂')}
        ${kv('CLK', '低电平 · 下降沿后 1.5 ns')}
        ${sec('触发', 'Trigger')}
        ${field('条件', `<div class="seg"><span class="on">↑ 上升沿</span><span>↓ 下降沿</span><span>任意</span></div>`)}
        ${field('信号', `<div class="input mono">QA</div>`)}
        <div class="hint">点击波形放置光标；按住 <span class="mono">Shift</span> 拖动可测量两个边沿之间的 Δt。</div>
      </div>
    </aside>`;

    const html = `
      ${titlebar(theme, ['count4.dig', '波形'])}
      ${tabbar([
        { name: 'count4.dig' },
        { name: 'count4.dig · 波形', active: true },
        { name: 'traffic_fsm.dig' },
      ])}
      ${toolbar('waveform')}
      <div class="workspace">
        ${libraryPanel()}
        <main class="view wf">
          <div class="wf-head">
            <div class="wf-title"><span class="p-title">波形</span><span class="wf-file mono">count4.dig · 9 条信号 · 0–100 ns</span></div>
            <div class="vf-ctrl">
              <span class="icon24">${icon('reset', 15)}</span>
              <span class="icon24">${icon('step', 15)}</span>
              <span class="icon24 on">${icon('pause', 15)}</span>
              <span class="tb-btn mono" style="font-size:12px">1× <span class="caret">${icon('chevDown', 11)}</span></span>
              <span class="wf-now">t = 31.5 ns</span>
            </div>
            <button class="btn sm quiet" style="margin-left:8px">${icon('fit', 13)} 适配</button>
          </div>
          <div class="wf-body">
            <div class="wf-labels">
              <div class="wf-corner"><span>信号</span><span class="mono">9</span></div>
              <div class="wf-list">${labels}</div>
            </div>
            <div class="wf-plot"><svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none">${s}</svg></div>
          </div>
          <div class="wf-overview">
            <div class="wf-ov-left"><span>总览</span><span class="mono">0 – 100 ns</span></div>
            <div class="wf-ov-plot"><svg viewBox="0 0 ${OW} ${OH}">${ov}</svg></div>
          </div>
          <div class="wf-events">
            <div class="ev-head"><span>光标附近事件</span><span>时间最近者优先</span><span class="mono">t = 31.5 ns</span></div>
            ${events
              .map(
                (e) =>
                  `<div class="ev-row ${e[4] ? 'hot' : ''}"><span class="t mono">${e[0]}</span><span class="s mono">${e[1]}</span><span class="e">${e[2]}</span><span class="v mono">${e[3]}</span></div>`
              )
              .join('')}
          </div>
        </main>
        ${right}
      </div>
      ${statusbar(
        `${sbItem('<span class="dot accent"></span>仿真运行中')}${sbItem('t = <b class="mono">31.5 ns</b> · 速度 <b class="mono">1×</b>')}`,
        `${sbItem('游标时间 0–100 ns')}${sbItem('<b class="mono">12</b> 元件 · <b class="mono">9</b> 网络')}${sbItem('主题：<b>' + window.DR.THEMES[theme].zh + '</b>')}`
      )}`;
    return { html };
  }
  B.waveform = waveformScreen;
  window.DR.helpers = { sec, field, kv, bit, switchEl };
})();
