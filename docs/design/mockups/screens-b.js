/* Digital-RS mockups — FSM and test-runner screens */
(function () {
  const { icon, titlebar, tabbar, toolbar, statusbar, sbItem, libraryPanel } = window.DR;
  const { sec, field, kv, switchEl } = window.DR.helpers;
  const B = window.DR.build;

  /* ───────────── FSM ───────────── */
  function fsmScreen(theme) {
    const W = 184, H = 88;
    const states = [
      { id: 'S0', name: '红灯', outs: '100', cx: 444, cy: 128, lights: [1, 0, 0], cls: 'init' },
      { id: 'S1', name: '红黄', outs: '110', cx: 668, cy: 340, lights: [1, 1, 0] },
      { id: 'S2', name: '绿灯', outs: '001', cx: 444, cy: 592, lights: [0, 0, 1], cls: 'cur' },
      { id: 'S3', name: '黄灯', outs: '010', cx: 220, cy: 340, lights: [0, 1, 0] },
    ];
    function outText(cx, cy, outs) {
      const bits = outs.split('');
      const parts = ['R=', ' Y=', ' G='];
      return `<text class="st-out" x="${cx - 78}" y="${cy + 29}">${bits
        .map((b, i) => `${parts[i]}<tspan class="${b === '1' ? 'one' : ''}">${b}</tspan>`)
        .join('')}</text>`;
    }
    function node(st) {
      const x = st.cx - W / 2, y = st.cy - H / 2;
      const lightCols = ['var(--wire-x)', 'var(--wire-z)', 'var(--wire-hi)'];
      const lights = [0, 1, 2]
        .map((i) => `<circle cx="${st.cx + 68}" cy="${st.cy - 15 + i * 15}" r="4.6" fill="${st.lights[i] ? lightCols[i] : 'var(--line)'}" ${st.lights[i] ? '' : 'opacity="0.75"'}/>`)
        .join('');
      return `<g>
        <rect class="st-body ${st.cls || ''}" x="${x}" y="${y}" width="${W}" height="${H}" rx="6"/>
        <text class="st-id" x="${x + 14}" y="${y + 22}">${st.id}</text>
        ${st.cls === 'cur' ? `<text x="${x + 38}" y="${y + 22}" font-family="var(--font-ui)" font-size="12" font-weight="500" fill="var(--accent)">当前</text>` : ''}
        <text class="st-name" x="${x + 14}" y="${y + 45}">${st.name}</text>
        ${outText(st.cx, st.cy, st.outs)}
        ${lights}
      </g>`;
    }
    function edge(x0, y0, cx, cy, x1, y1) {
      const dx = x1 - cx, dy = y1 - cy, len = Math.hypot(dx, dy), ux = dx / len, uy = dy / len;
      const ex = x1 - ux * 9, ey = y1 - uy * 9;
      const bx = x1 - ux * 11, by = y1 - uy * 11, px = -uy, py = ux;
      const tip = `${x1},${y1}`, p1 = `${(bx + px * 5.2).toFixed(2)},${(by + py * 5.2).toFixed(2)}`, p2 = `${(bx - px * 5.2).toFixed(2)},${(by - py * 5.2).toFixed(2)}`;
      return `<path class="edge" d="M${x0} ${y0}Q${cx} ${cy} ${ex.toFixed(2)} ${ey.toFixed(2)}"/><polygon class="head" points="${tip} ${p1} ${p2}"/>`;
    }
    function label(cx, cy, text, w) {
      return `<rect class="edge-label-bg" x="${cx - w / 2}" y="${cy - 11}" width="${w}" height="22" rx="3" stroke="var(--line)" stroke-width="1"/><text class="edge-label" x="${cx}" y="${cy}" dy=".35em" text-anchor="middle">${text}</text>`;
    }

    let s = '';
    /* edges */
    s += edge(536, 140, 650, 158, 668, 296);
    s += edge(668, 384, 650, 548, 536, 580);
    s += edge(352, 580, 238, 548, 220, 384);
    s += edge(220, 296, 238, 158, 352, 140);
    /* initial pseudo state */
    s += `<circle class="init-dot" cx="444" cy="56" r="5.2"/><path class="edge" d="M444 62V74"/><polygon class="head" points="444,84 438.8,73.5 449.2,73.5"/>`;
    s += `<text x="458" y="60" font-family="var(--font-ui)" font-size="12" fill="var(--ink3)">初始</text>`;
    /* labels */
    s += label(626, 188, 't_red', 58);
    s += label(626, 515, 'always', 64);
    s += label(262, 515, 't_green', 70);
    s += label(262, 188, 't_yellow', 80);
    /* nodes */
    states.forEach((st) => { s += node(st); });

    const left = `<aside class="panel left">
      <div class="p-head"><span class="p-title">状态机</span><span class="p-meta">traffic_fsm</span></div>
      <div class="fsm-tools"><button class="btn quiet">${icon('plus', 12)} 状态</button><button class="btn quiet">${icon('wire', 12)} 转移</button></div>
      <div class="p-body">
        <div class="p-sect">状态 · 4</div>
        ${states
          .map(
            (st) =>
              `<div class="row ${st.cls === 'cur' ? 'cur' : ''}"><span class="lead-dot"></span><span>${st.id} ${st.name}</span><span class="rt">${st.outs}</span></div>`
          )
          .join('')}
        <div class="p-sect">转移 · 4</div>
        ${[
          ['S0 → S1', '红灯超时', 't_red'],
          ['S1 → S2', '无条件', 'always'],
          ['S2 → S3', '绿灯超时', 't_green'],
          ['S3 → S0', '黄灯超时', 't_yellow'],
        ]
          .map((t) => `<div class="row"><span class="arrow">${t[0]}</span><span>${t[1]}</span><span class="rt">${t[2]}</span></div>`)
          .join('')}
        <div class="p-sect">输入 · 5</div>
        ${[
          ['CLK', '10 MHz'],
          ['/RST', '低有效'],
          ['t_red', '10 s'],
          ['t_green', '12 s'],
          ['t_yellow', '3 s'],
        ]
          .map((t) => `<div class="row"><span class="mono" style="font-size:12px">${t[0]}</span><span class="rt">${t[1]}</span></div>`)
          .join('')}
      </div>
      <div class="p-foot"><span>双击状态编辑 · 拖拽调整位置</span></div>
    </aside>`;

    const right = `<aside class="panel right">
      <div class="p-head"><span class="p-title">状态机属性</span><span class="p-meta">FSM</span></div>
      <div class="ins-body">
        <div class="obj">
          <span class="obj-glyph">${icon('fsm', 18)}</span>
          <div><div class="obj-name">traffic_fsm</div><div class="obj-sub">Moore 型 · 4 状态 · 2 bit</div></div>
        </div>
        ${field('名称', `<div class="input mono">traffic_fsm</div>`)}
        ${field('编码', `<div class="seg"><span class="on">二进制</span><span>格雷码</span><span>独热码</span></div>`)}
        ${field('初始状态', `<div class="input mono">S0</div>`)}
        ${field('状态位宽', `<div class="input mono">2<span class="unit">bit</span></div>`)}
        ${field('输出位宽', `<div class="input mono">3<span class="unit">bit</span></div>`)}
        ${sec('输出表', 'Outputs')}
        <table class="tbl">
          <thead><tr><th>状态</th><th>名称</th><th>R</th><th>Y</th><th>G</th></tr></thead>
          <tbody>
            ${states
              .map(
                (st) =>
                  `<tr><td>${st.id}</td><td style="font-family:var(--font-ui)">${st.name}</td>${st.outs
                    .split('')
                    .map((b) => `<td class="${b === '1' ? 'one' : 'zero'}">${b}</td>`)
                    .join('')}</tr>`
              )
              .join('')}
          </tbody>
        </table>
        ${sec('未用状态', 'Unused')}
        <div class="kv"><span class="k">自恢复</span><span class="v">回到初始状态</span>${switchEl(true)}</div>
        ${sec('HDL 导出', 'Export')}
        <div class="pair"><button class="btn sm quiet" style="flex:1">VHDL…</button><button class="btn sm quiet" style="flex:1">Verilog…</button></div>
        <div class="hint">修改编码或输出表后，按 <span class="mono">Ctrl+Enter</span> 重新生成状态转换逻辑。</div>
      </div>
    </aside>`;

    const html = `
      ${titlebar(theme, ['traffic_fsm.dig', '状态机'])}
      ${tabbar([
        { name: 'count4.dig' },
        { name: 'traffic_fsm.dig · 状态机', active: true },
        { name: 'count4_tb.dig' },
      ])}
      ${toolbar('fsm')}
      <div class="workspace">
        ${left}
        <main class="canvas">
          <svg class="fsm-svg" viewBox="0 0 888 764">${s}</svg>
          <div class="fsm-pill"><span class="live"></span>当前状态 <b>S2 绿灯</b><span class="mono">t = 4.20 s</span></div>
          <div class="sheet-label"><b>traffic_fsm.dig</b><span>Moore 状态机 · 4 状态 · 4 转移</span></div>
        </main>
        ${right}
      </div>
      ${statusbar(
        `${sbItem('<span class="dot accent"></span>仿真运行中')}${sbItem('t = <b class="mono">4.20 s</b> · 当前状态 <b>S2 绿灯</b>')}`,
        `${sbItem('<b class="mono">4</b> 状态 · <b class="mono">4</b> 转移')}${sbItem('编码 <b class="mono">2 bit</b>')}${sbItem('主题：<b>' + window.DR.THEMES[theme].zh + '</b>')}`
      )}`;
    return { html };
  }
  B.fsm = fsmScreen;

  /* ───────────── Tests ───────────── */
  function testScreen(theme) {
    const cases = [
      ['tc_001', '复位清零', 'ok', '0.04 s'],
      ['tc_002', '计数 0→1', 'ok', '0.03 s'],
      ['tc_003', '进位输出 RCO', 'err', '0.06 s'],
      ['tc_004', '七段显示 0–9', 'ok', '0.11 s'],
      ['tc_005', '使能保持 EN=0', 'ok', '0.03 s'],
      ['tc_006', '异步复位优先', 'ok', '0.04 s'],
      ['tc_007', '模 16 回绕', 'ok', '0.05 s'],
      ['tc_008', '译码锁存 LE', 'ok', '0.03 s'],
      ['tc_009', '消隐输入 /BI', 'ok', '0.03 s'],
      ['tc_010', '段码 a–g 全亮', 'ok', '0.08 s'],
      ['tc_011', '传播延迟上限', 'ok', '0.92 s'],
      ['tc_012', '时钟占空比容差', 'ok', '0.42 s'],
    ];

    /* mini waveform svg */
    const W = 560, H = 212, x0 = 60, x1 = 536, T0 = 70, T1 = 90;
    const xOf = (t) => x0 + ((t - T0) / (T1 - T0)) * (x1 - x0);
    const trace = (trans, endT, yHi, yLo) => {
      const y = (v) => (v ? yHi : yLo);
      let d = `M${xOf(trans[0].t).toFixed(2)} ${y(trans[0].v)}`;
      for (let i = 1; i < trans.length; i++) d += `H${xOf(trans[i].t).toFixed(2)}V${y(trans[i].v)}`;
      return d + `H${xOf(endT).toFixed(2)}`;
    };
    const clkTr = [{ t: 70, v: 0 }, { t: 72.5, v: 1 }, { t: 75, v: 0 }, { t: 77.5, v: 1 }, { t: 80, v: 0 }, { t: 82.5, v: 1 }, { t: 85, v: 0 }, { t: 87.5, v: 1 }];
    const rcoExp = [{ t: 70, v: 0 }, { t: 77.5, v: 1 }, { t: 82.5, v: 0 }];
    const rcoAct = [{ t: 70, v: 0 }];
    let g = '';
    for (let t = 70; t <= 90; t += 2.5) {
      const x = xOf(t).toFixed(2);
      g += `<line x1="${x}" y1="22" x2="${x}" y2="182" stroke="var(--line)" stroke-width="1" opacity="${t % 5 === 0 ? 0.7 : 0.35}"/>`;
    }
    g += `<line x1="8" y1="92" x2="552" y2="92" stroke="var(--line)" stroke-width="1"/>`;
    const xa = xOf(77.5), xb = xOf(82.5);
    g += `<rect x="${xa.toFixed(2)}" y="20" width="${(xb - xa).toFixed(2)}" height="164" fill="var(--err)" opacity="0.11"/>`;
    g += `<line x1="${xa.toFixed(2)}" y1="20" x2="${xa.toFixed(2)}" y2="184" stroke="var(--err)" stroke-width="1.2" stroke-dasharray="3 3"/>`;
    g += `<line x1="${xb.toFixed(2)}" y1="20" x2="${xb.toFixed(2)}" y2="184" stroke="var(--err)" stroke-width="1.2" stroke-dasharray="3 3"/>`;
    g += `<text x="8" y="15" font-family="var(--font-ui)" font-size="12" font-weight="600" fill="var(--ink2)">期望 Expected</text>`;
    g += `<text x="8" y="110" font-family="var(--font-ui)" font-size="12" font-weight="600" fill="var(--ink2)">实际 Actual</text>`;
    g += `<text x="${((xa + xb) / 2).toFixed(2)}" y="15" text-anchor="middle" font-family="var(--font-ui)" font-size="12" font-weight="600" fill="var(--err)">期望 1 · 实际 0</text>`;
    /* labels */
    const rl = (label, y) => `<text x="8" y="${y}" dy=".35em" font-family="var(--font-mono)" font-size="12" fill="var(--ink2)">${label}</text>`;
    g += rl('CLK', 39) + rl('RCO', 69) + rl('CLK', 135) + rl('RCO', 165);
    /* traces group A */
    g += `<path d="${trace(clkTr, 90, 31, 47)}" fill="none" stroke="var(--ink)" stroke-width="1.7"/>`;
    g += `<path d="${trace(rcoExp, 90, 61, 77)}" fill="none" stroke="var(--wire-hi)" stroke-width="1.9"/>`;
    /* traces group B */
    g += `<path d="${trace(clkTr, 90, 127, 143)}" fill="none" stroke="var(--ink)" stroke-width="1.7"/>`;
    g += `<path d="${trace(rcoAct, 90, 157, 173)}" fill="none" stroke="var(--wire-x)" stroke-width="1.9"/>`;
    /* axis */
    g += `<line x1="${x0}" y1="190" x2="${x1}" y2="190" stroke="var(--line-strong)" stroke-width="1"/>`;
    for (let t = 70; t <= 90; t += 5) {
      const x = xOf(t);
      g += `<line x1="${x.toFixed(2)}" y1="190" x2="${x.toFixed(2)}" y2="195" stroke="var(--line-strong)" stroke-width="1"/>`;
      g += `<text x="${x.toFixed(2)}" y="208" text-anchor="middle" font-family="var(--font-mono)" font-size="12" fill="var(--ink3)">${t}</text>`;
    }

    const left = libraryPanel();

    const right = `<aside class="panel right">
      <div class="p-head"><span class="p-title">测试套件</span><span class="p-meta">count4_tb</span></div>
      <div class="ins-body">
        <div class="obj">
          <span class="obj-glyph">${icon('bug', 18)}</span>
          <div><div class="obj-name">count4_tb</div><div class="obj-sub">测试电路 · 12 个用例</div></div>
        </div>
        ${field('名称', `<div class="input mono">count4_tb</div>`)}
        ${field('超时', `<div class="input mono">50<span class="unit">ms / 用例</span></div>`)}
        ${field('仿真步长', `<div class="input mono">1<span class="unit">ns</span></div>`)}
        ${sec('本次运行', 'Run')}
        ${kv('通过', '11')}
        ${kv('失败', '1')}
        ${kv('跳过', '0')}
        ${kv('总用时', '1.84 s')}
        ${sec('选项', 'Options')}
        <div class="kv"><span class="k">失败即停</span><span class="v">关闭</span>${switchEl(false)}</div>
        <div class="kv"><span class="k">修改后重跑</span><span class="v">开启</span>${switchEl(true)}</div>
        <div class="hint">双击用例可打开对应的测试电路。失败断言会同时在波形中标注期望值与实际值。</div>
      </div>
    </aside>`;

    const html = `
      ${titlebar(theme, ['count4_tb.dig', '测试'])}
      ${tabbar([
        { name: 'count4.dig' },
        { name: 'count4_tb.dig · 测试', active: true },
        { name: 'traffic_fsm.dig' },
      ])}
      ${toolbar('tests')}
      <div class="workspace">
        ${left}
        <main class="view tv">
          <div class="tv-head">
            <div class="tv-title"><span class="p-title">测试运行器</span><span class="tv-file mono">count4_tb.dig</span></div>
            <button class="btn primary sm" style="height:28px">${icon('play', 13)} 运行全部</button>
            <button class="btn quiet sm" style="height:28px">仅重新运行失败项</button>
            <div class="tv-sum">
              <span class="s ok"><span class="dot"></span>11 通过</span>
              <span class="s err"><span class="dot"></span>1 失败</span>
              <span class="mono">1.84 s</span>
            </div>
          </div>
          <div class="tv-body">
            <div class="tv-list">
              <div class="tv-list-head"><span>用例</span><span class="mono">12 项 · 按定义顺序</span></div>
              ${cases
                .map(
                  (c) =>
                    `<div class="tv-case ${c[0] === 'tc_003' ? 'sel' : ''}"><span class="id">${c[0]}</span><span class="nm">${c[1]}</span><span class="dur">${c[3]}</span><span class="st ${c[2]}">${icon(c[2] === 'ok' ? 'check' : 'x', 13, 1.8)}</span></div>`
                )
                .join('')}
              <div class="tv-list-foot"><span>11 通过 · 1 失败</span><span class="mono">Σ 1.84 s</span></div>
            </div>
            <div class="tv-detail">
              <div class="tv-d-head">
                <div><div class="tv-d-title">tc_003 · 进位输出 RCO</div><div class="tv-d-desc">断言：计数达到 15 时，RCO 应在下一个时钟沿到来前保持高电平。</div></div>
                <span class="tag err"><span class="dot"></span>失败</span>
              </div>
              <div class="tv-wave">
                <div class="tv-wave-cap"><span class="sw" style="background:var(--ink)"></span>CLK<span class="sw" style="background:var(--wire-hi);margin-left:10px"></span>RCO 期望<span class="sw" style="background:var(--wire-x);margin-left:10px"></span>RCO 实际<span class="mono">窗口 70–90 ns</span></div>
                <svg viewBox="0 0 ${W} ${H}">${g}</svg>
              </div>
              <div class="tv-assert">${icon('warn', 15)}<span>断言失败 <span class="mono">@ 82.5 ns</span> — 期望 <span class="mono">RCO=1</span>，实际 <span class="mono">RCO=0</span></span></div>
              <div class="tv-note">期望脉冲宽度 <span class="mono">5.0 ns</span>（计数 0xF 期间），实际输出始终为低。常见原因：进位输出被误接到 ENT 使能，或比较器位宽不足。</div>
              <div class="tv-actions">
                <button class="btn sm">${icon('wave', 13)} 在波形中查看</button>
                <button class="btn sm quiet">${icon('reset', 13)} 重新运行此用例</button>
                <span class="tv-t mono">耗时 0.06 s · 断言 @ 82.5 ns</span>
              </div>
            </div>
          </div>
        </main>
        ${right}
      </div>
      ${statusbar(
        `${sbItem('<span class="dot err"></span>测试完成 · <b>11 通过</b> · <b>1 失败</b>')}${sbItem('失败用例 <b class="mono">tc_003</b>')}`,
        `${sbItem('总用时 <b class="mono">1.84 s</b>')}${sbItem('主题：<b>' + window.DR.THEMES[theme].zh + '</b>')}`
      )}`;
    return { html };
  }
  B.tests = testScreen;
})();
