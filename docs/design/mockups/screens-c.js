/* Digital-RS mockups — command palette, design-token sheet, boot */
(function () {
  const DR = window.DR;
  const { icon, kbd, brandMark, THEMES } = DR;
  const B = DR.build;

  /* ───────────── Command palette (over editor) ───────────── */
  B.palette = function (theme) {
    const base = B.editor(theme).html;
    const overlay = `
      <div class="scrim"></div>
      <div class="palette">
        <div class="pal-input">${icon('search', 16)}<span class="q mono">74hc16</span><span class="caret"></span>${kbd('esc')}</div>
        <div class="pal-group">
          <div class="pal-glabel"><span>元件</span><span class="mono">2</span></div>
          <div class="pal-row on">
            <span class="pal-glyph">${icon('chip', 14)}</span>
            <span class="main mono">74HC161</span>
            <span class="desc">4 位同步二进制计数器</span>
            <span class="meta">74xx 系列 ${kbd(icon('enter', 12))}</span>
          </div>
          <div class="pal-row">
            <span class="pal-glyph">${icon('chip', 14)}</span>
            <span class="main mono">74HC163</span>
            <span class="desc">4 位同步二进制计数器 · 同步清零</span>
            <span class="meta">74xx 系列</span>
          </div>
        </div>
        <div class="pal-group">
          <div class="pal-glabel"><span>命令</span><span class="mono">2</span></div>
          <div class="pal-row">
            <span class="pal-glyph">${icon('plus', 14)}</span>
            <span class="main">把 74HC161 添加到画布</span>
            <span class="desc">插入到视图中央</span>
            <span class="meta">${kbd('C')}</span>
          </div>
          <div class="pal-row">
            <span class="pal-glyph">${icon('search', 14)}</span>
            <span class="main">在元件库中定位 74HC161</span>
            <span class="desc">打开 74xx 系列分类</span>
          </div>
        </div>
        <div class="pal-group">
          <div class="pal-glabel"><span>最近文件</span><span class="mono">1</span></div>
          <div class="pal-row">
            <span class="pal-glyph">${icon('file', 14)}</span>
            <span class="main mono">count4.dig</span>
            <span class="desc">4 位计数器 · 2 分钟前编辑</span>
            <span class="meta">circuits/</span>
          </div>
        </div>
        <div class="pal-foot">
          <span class="h">${kbd(icon('arrowUp', 11))}${kbd(icon('arrowDown', 11))} 选择</span>
          <span class="h">${kbd(icon('enter', 11))} 插入</span>
          <span class="h">${kbd('esc')} 关闭</span>
          <span class="mono">5 条结果</span>
        </div>
      </div>
      <div class="toast"><span class="dot"></span>主题已切换为「${THEMES[theme].zh}」<span class="undo">撤销</span></div>`;
    return { html: base + overlay };
  };

  /* ───────────── Design tokens sheet ───────────── */
  B.tokens = function (theme, winEl) {
    const t = THEMES[theme];
    const cs = getComputedStyle(winEl);
    const cssVar = (name) => '--' + name.replace(/[A-Z0-9]/g, (m) => '-' + m.toLowerCase());
    const v = (name) => cs.getPropertyValue(cssVar(name)).trim();
    const swVal = (name, val) => {
      const m = /^rgba\([^,]+,[^,]+,[^,]+,\s*([\d.]+)\)$/.exec(val);
      return m ? `alpha ${m[1]}` : val;
    };
    const sw = (name) => `<div class="sw"><i style="background:var(${cssVar(name)})"></i><b>${name}</b><span title="${v(name)}">${swVal(name, v(name))}</span></div>`;
    const group = (tokens) => `<div class="sw-grid">${tokens.map(sw).join('')}</div>`;

    const scale = [4, 8, 12, 16, 24, 32, 48, 64];
    const motions = [
      ['80 ms', '即时反馈 · 按下', 80],
      ['120 ms', '悬停 · 菜单淡入', 120],
      ['180 ms', '面板 · 浮层进出', 180],
      ['260 ms', '主题切换 · 颜色过渡', 260],
      ['360 ms', '相机适配 · 大纲收回', 360],
    ];

    const col1 = `
      <div><div class="ts-h">表面与线条 <span class="mono">Surface &amp; lines</span></div>${group(['bg', 'surface', 'raised', 'overlay', 'line', 'lineStrong', 'lineControl', 'hover'])}</div>
      <div><div class="ts-h">文字与强调 <span class="mono">Text &amp; accent</span></div>${group(['ink', 'ink2', 'ink3', 'accent', 'accentInk', 'accentSoft', 'focus', 'active'])}</div>
      <div><div class="ts-h">信号与状态 <span class="mono">Signals &amp; status</span></div>${group(['wireHi', 'wireLo', 'wireZ', 'wireX', 'bus', 'ok', 'warn', 'err', 'info', 'canvasGrid', 'scrim', 'shadow'])}
        <div style="margin-top:10px;display:grid;grid-template-columns:1fr 1fr;gap:0 18px">
          <div class="sig-line" style="color:var(--wire-hi)"><i></i><span>高电平</span><span class="mono">wireHi</span></div>
          <div class="sig-line" style="color:var(--wire-lo)"><i></i><span>低电平</span><span class="mono">wireLo</span></div>
          <div class="sig-line" style="color:var(--wire-z)"><i></i><span>高阻态</span><span class="mono">wireZ</span></div>
          <div class="sig-line" style="color:var(--wire-x)"><i></i><span>冲突 / 未知</span><span class="mono">wireX</span></div>
          <div class="sig-line" style="color:var(--bus)"><i class="bus"></i><span>总线</span><span class="mono">bus</span></div>
        </div>
      </div>`;

    const col2 = `
      <div>
        <div class="ts-h">字体 <span class="mono">Typography</span></div>
        <div class="faces">
          <div><b>界面</b>　Segoe UI Variable / 微软雅黑 UI · <span class="mono">13 / 15 px</span></div>
          <div><b>展示</b>　Bahnschrift（DIN）· 仅用于字标与读数</div>
          <div><b>等宽</b>　<span class="mono">Cascadia Mono / Consolas · 仅用于标识、数值、代码</span></div>
        </div>
        <div style="margin-top:8px">
          <div class="type-row"><span class="size">40</span><span class="sample display" style="font-size:40px;font-weight:600;letter-spacing:-0.02em;line-height:1.15">74HC161 · 计数</span></div>
          <div class="type-row"><span class="size">28</span><span class="sample display" style="font-size:28px;font-weight:600;letter-spacing:-0.02em;line-height:1.2">100.0 MHz <span style="font-family:var(--font-ui);font-weight:500;letter-spacing:0">时序读数</span></span></div>
          <div class="type-row"><span class="size">20</span><span class="sample" style="font-size:20px;font-weight:600;line-height:1.3">四路同步计数器</span></div>
          <div class="type-row"><span class="size">15</span><span class="sample" style="font-size:15px;font-weight:600">面板标题 · 对象名称</span></div>
          <div class="type-row"><span class="size">13</span><span class="sample">正文与控件标签 — 按钮、输入、列表行、菜单</span></div>
          <div class="type-row"><span class="size">12</span><span class="sample" style="color:var(--ink2)">辅助说明 12 px 下限 · 标识 <span class="mono">U1</span> · 数值 <span class="mono">31.5 ns</span></span></div>
        </div>
      </div>
      <div>
        <div class="ts-h">间距 <span class="mono">Space</span></div>
        <div class="scale-bar">
          ${scale.map((s) => `<div class="b"><i style="width:${s}px;height:${8 + Math.min(20, s / 3)}px"></i>${s}</div>`).join('')}
        </div>
      </div>
      <div style="display:flex;gap:24px">
        <div style="flex:1">
          <div class="ts-h">圆角 <span class="mono">Radius</span></div>
          <div class="radii">
            <div class="r" style="border-radius:2px">xs 2</div>
            <div class="r" style="border-radius:3px">sm 3</div>
            <div class="r" style="border-radius:5px">md 5</div>
            <div class="r" style="border-radius:8px">lg 8</div>
          </div>
        </div>
        <div style="width:86px">
          <div class="ts-h">密度 <span class="mono">Size</span></div>
          <div style="font-family:var(--font-mono);font-size:12px;color:var(--ink2);line-height:1.75">行 28<br>控件 28<br>标题栏 36</div>
        </div>
      </div>
      <div>
        <div class="ts-h">动效 <span class="mono">Motion · cubic-bezier(0.2, 0, 0, 1)</span></div>
        ${motions
          .map(
            (m) =>
              `<div class="motion-row"><span class="mono">${m[0]}</span><span class="track"><i style="width:${Math.round((m[2] / 360) * 100)}%"></i></span><span class="use">${m[1]}</span></div>`
          )
          .join('')}
      </div>`;

    const col3 = `
      <div>
        <div class="ts-h">按钮 <span class="mono">Buttons</span></div>
        <div class="comp-row"><span class="lbl">主要</span><span class="set"><button class="btn primary">默认</button><button class="btn primary hover">悬停</button><button class="btn primary pressed">按下</button><button class="btn primary focus">焦点</button></span></div>
        <div class="comp-row"><span class="lbl">次要</span><span class="set"><button class="btn">默认</button><button class="btn hover">悬停</button><button class="btn pressed">按下</button><button class="btn focus">焦点</button><button class="btn disabled">禁用</button></span></div>
        <div class="comp-row"><span class="lbl">幽灵</span><span class="set"><button class="btn ghost">幽灵按钮</button><button class="btn ghost disabled">禁用</button><button class="btn quiet">安静按钮</button></span></div>
      </div>
      <div>
        <div class="ts-h">输入 <span class="mono">Inputs</span></div>
        <div class="comp-row"><span class="lbl">文本框</span><span class="set"><span class="input" style="flex:none;width:80px">U1</span><span class="input focus mono" style="flex:none;width:100px">74HC161</span><span class="input invalid mono" style="flex:none;width:86px">0xZZ</span><span class="input disabled" style="flex:none;width:74px">只读</span></span></div>
      </div>
      <div>
        <div class="ts-h">选择 <span class="mono">Selection</span></div>
        <div class="comp-row"><span class="lbl">分段</span><span class="set"><span class="seg" style="width:196px;flex:none"><span class="on">二进制</span><span>格雷码</span><span>独热码</span></span><span class="seg" style="width:110px;flex:none"><span>0°</span><span class="on">90°</span><span>180°</span></span></span></div>
        <div class="comp-row"><span class="lbl">开关</span><span class="set"><span class="switch-row"><span class="it"><span class="switch"></span>开启</span><span class="it"><span class="switch off"></span>关闭</span></span></span></div>
        <div class="comp-row"><span class="lbl">复选</span><span class="set"><span class="switch-row"><span class="it"><span class="check on">${icon('check', 10, 2.2)}</span>栅格吸附</span><span class="it"><span class="check"></span>自动布线</span><span class="it"><span class="check off"></span>显示引脚编号</span></span></span></div>
      </div>
      <div>
        <div class="ts-h">标签与列表行 <span class="mono">Tags &amp; rows</span></div>
        <div class="comp-row"><span class="lbl">状态</span><span class="set"><span class="tag ok"><span class="dot"></span>通过</span><span class="tag err"><span class="dot"></span>失败</span><span class="tag warn"><span class="dot"></span>警告</span><span class="tag accent"><span class="dot"></span>运行中</span><span class="tag">已跳过</span><span class="tag mono">74xx</span></span></div>
        <div class="list-demo">
          <div class="row"><span style="width:22px;height:16px;color:var(--ink2)">${DR.gateGlyph('and')}</span><span>与门</span><span style="margin-left:auto;font-family:var(--font-mono);font-size:12px;color:var(--ink3)">AND</span></div>
          <div class="row hover"><span style="width:22px;height:16px;color:var(--ink2)">${DR.gateGlyph('or')}</span><span>或门</span><span class="en" style="margin-left:auto;font-family:var(--font-mono);font-size:12px;color:var(--ink3)">OR</span></div>
          <div class="row selected"><span style="width:22px;height:16px;color:var(--ink2)">${DR.gateGlyph('xor')}</span><span>异或门</span><span class="en" style="margin-left:auto;font-family:var(--font-mono);font-size:12px;color:var(--ink2)">XOR</span></div>
          <div class="row" style="color:var(--ink3)"><span style="width:22px;height:16px;color:var(--ink3)">${DR.gateGlyph('nand')}</span><span>与非门（已禁用）</span><span class="en" style="margin-left:auto;font-family:var(--font-mono);font-size:12px;color:var(--ink3)">NAND</span></div>
        </div>
      </div>
      <div>
        <div class="ts-h">浮层 <span class="mono">Elevation</span></div>
        <div class="elev-demo">
          <div class="menu">
            <div class="mi hover"><span>粘贴并匹配位宽</span><span class="mono">Ctrl+Shift+V</span></div>
            <div class="mi"><span>复制</span><span class="mono">Ctrl+C</span></div>
            <div class="mi"><span>删除</span><span class="mono">Del</span></div>
          </div>
          <div class="tip">仅在浮层上使用投影</div>
        </div>
      </div>`;

    return `<div class="sheet">
      <div class="sheet-head">
        <div class="big">${t.zh} <span style="font-weight:400;color:var(--ink2)">${t.en}</span></div>
        <div class="en">design tokens · v0.1</div>
        <div class="meta">${theme === 'inkline' ? '暖纸、浓墨、一方朱砂印' : theme === 'graphite' ? '中性炭黑、旧铜、无彩而温' : theme === 'blueprint' ? '晒图纸的浅青、蓝黑墨线、刻度网格' : '示波器荧光屏的深绿、柔和的磷光、一点琥珀'}<br>${t.appearance === 'light' ? '浅色主题' : '深色主题'} · 画布${t.pattern === 'grid' ? '网格' : '点阵'} · 单一强调色 · 无渐变、无玻璃、无发光</div>
      </div>
      <div class="sheet-grid">
        <div class="sh-col">${col1}</div>
        <div class="sh-col">${col2}</div>
        <div class="sh-col">${col3}</div>
      </div>
      <div class="sheet-foot">
        <span>对比度由 <span class="mono">scripts/gen_tokens.py</span> 校验：正文 ≥ 4.5:1，控件边界 ≥ 3:1</span>
        <span>圆角、投影只用于浮层与选中态</span>
        <span class="mono" style="margin-left:auto">--accent ${v('accent')} · --bg ${v('bg')} · --surface ${v('surface')}</span>
      </div>
    </div>`;
  };

  /* ───────────── Boot ───────────── */
  function boot() {
    const q = new URLSearchParams(location.search);
    const theme = THEMES[q.get('theme')] ? q.get('theme') : 'inkline';
    const screen = q.get('screen') || 'editor';
    const t = THEMES[theme];
    const stage = document.getElementById('stage');
    const win = document.createElement('div');
    win.className = 'win';
    win.dataset.theme = theme;
    win.dataset.appearance = t.appearance;
    win.dataset.pattern = t.pattern;
    stage.appendChild(win);
    if (screen === 'tokens') {
      win.innerHTML = B.tokens(theme, win);
    } else {
      const builder = B[screen] || B.editor;
      win.innerHTML = builder(theme).html;
    }
    document.documentElement.setAttribute('data-ready', '1');
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot);
  else boot();
})();
