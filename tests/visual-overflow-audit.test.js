'use strict';

const assert = require('assert');
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawnSync } = require('child_process');

const ROOT_DIR = path.resolve(__dirname, '..');
const LOCALES = ['en', 'vi', 'ja', 'ko', 'zh', 'es'];
const VIEWPORTS = [
  { name: 'standard', width: 1280, height: 760 },
  { name: 'compact', width: 1024, height: 680 },
];

if (!process.versions.electron) {
  const electronExe = path.join(
    ROOT_DIR,
    'node_modules',
    'electron',
    'dist',
    process.platform === 'win32' ? 'electron.exe' : 'electron'
  );
  if (!fs.existsSync(electronExe)) {
    console.error('[FAIL] Electron binary not found at', electronExe);
    process.exit(1);
  }
  const result = spawnSync(electronExe, [__filename], {
    cwd: ROOT_DIR,
    stdio: 'inherit',
    timeout: 180000,
    env: Object.assign({}, process.env, {
      MINERADIO_VISUAL_AUDIT_CHILD: '1',
      ELECTRON_DISABLE_SECURITY_WARNINGS: 'true',
    }),
  });
  if (result.error) {
    console.error('[FAIL] Electron spawn error:', result.error);
    process.exit(1);
  }
  process.exit(result.status == null ? 1 : result.status);
}

const { app, BrowserWindow } = require('electron');

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function rendererCheckBadges() {
  const providers = ['ytmusic', 'soundcloud', 'audius', 'deezer', 'jiosaavn', 'nct', 'radio', 'spotify', 'local'];
  const host = document.createElement('div');
  host.style.cssText = 'position:fixed;left:20px;top:20px;z-index:9999;background:#0b0e14;padding:8px;display:flex;gap:6px;';
  providers.forEach((p) => {
    const s = document.createElement('span');
    s.className = 'tag-source ' + p;
    s.textContent = p.toUpperCase();
    host.appendChild(s);
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'tag-source ' + p + ' control-source-chip';
    b.textContent = p.toUpperCase();
    host.appendChild(b);
  });
  document.body.appendChild(host);
  const issues = [];
  for (const node of host.children) {
    const rgb = getComputedStyle(node).color;
    const m = /rgba?\((\d+),\s*(\d+),\s*(\d+)/.exec(rgb);
    const r = m ? Number(m[1]) : 0;
    const g = m ? Number(m[2]) : 0;
    const b = m ? Number(m[3]) : 0;
    const luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if (luma < 155) {
      issues.push({ tag: node.tagName, cls: node.className, color: rgb, luma: Math.round(luma) });
    }
  }
  host.remove();
  return issues;
}

function rendererAuditViewportLang(lang) {
  const vw = window.innerWidth;
  const issues = [];

  function box(el) {
    if (!el) return null;
    const cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0) return null;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return null;
    return { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height };
  }
  function overlaps(a, b, pad) {
    if (!a || !b) return false;
    const p = pad || 0;
    return !(a.right + p <= b.left || b.right + p <= a.left || a.bottom + p <= b.top || b.bottom + p <= a.top);
  }

  // A. Home Quick Cards: text vs artwork overlap + overflow
  document.querySelectorAll('#empty-home .home-card').forEach((card, idx) => {
    const art = box(card.querySelector('.home-card-art'));
    ['.home-card-label', '.home-card-title', '.home-card-sub'].forEach((sel) => {
      const el = card.querySelector(sel);
      const b = box(el);
      if (b && art && overlaps(b, art, -1)) {
        issues.push('home-card[' + idx + '] ' + sel + ' overlaps .home-card-art (' + JSON.stringify(b) + ' vs ' + JSON.stringify(art) + ')');
      }
      if (el && el.scrollWidth > el.clientWidth + 3) {
        issues.push('home-card[' + idx + '] ' + sel + ' horizontal overflow: ' + el.scrollWidth + ' > ' + el.clientWidth + ' (' + el.textContent.trim().slice(0, 40) + ')');
      }
    });
  });

  // B. Home vs #fx-fab collision
  const fxFab = document.getElementById('fx-fab');
  const emptyHome = document.getElementById('empty-home');
  if (fxFab && emptyHome) {
    const fabBox = box(fxFab);
    const homeBox = box(emptyHome);
    if (fabBox && homeBox && overlaps(fabBox, homeBox, -1)) {
      issues.push('#fx-fab overlaps #empty-home: fab=' + JSON.stringify(fabBox) + ' home=' + JSON.stringify(homeBox));
    }
  }

  // C. Search tabs & buttons horizontal overflow / viewport containment
  document.querySelectorAll('#search-mode-tabs button').forEach((btn) => {
    const b = box(btn);
    if (!b) return;
    if (b.left < -1 || b.right > vw + 1) {
      issues.push('search tab out of viewport: ' + btn.id);
    }
    if (btn.scrollWidth > btn.clientWidth + 2) {
      issues.push('search tab clipped: ' + btn.id + ' (' + btn.scrollWidth + '>' + btn.clientWidth + ')');
    }
  });

  // D. Home Action Buttons & Insight headings
  document.querySelectorAll('#empty-home .daily-review-actions button, #empty-home .home-insight-link').forEach((btn) => {
    if (box(btn) && btn.scrollWidth > btn.clientWidth + 3) {
      issues.push('home button clipped: ' + btn.textContent.trim() + ' (' + btn.scrollWidth + '>' + btn.clientWidth + ')');
    }
  });

  // E. Open FX Console + controls-visible in DIY mode -> hard-assert visibility, FAB clearance, placeholder fit & tab/label bounds
  const hadControls = document.body.classList.contains('controls-visible');
  if (typeof applyDiyMode === 'function') applyDiyMode(true, { save: false, toast: false, animate: false });
  document.body.classList.add('controls-visible');
  const fxPanel = document.getElementById('fx-panel');
  const wasOpen = fxPanel && (fxPanel.classList.contains('show') || fxPanel.classList.contains('peek'));
  if (fxPanel && !wasOpen) {
    fxPanel.style.transition = 'none';
    fxPanel.style.animation = 'none';
    if (typeof toggleFxPanel === 'function') toggleFxPanel();
    fxPanel.classList.add('show');
    void fxPanel.offsetWidth;
  }
  const fabOpenBox = box(fxFab);
  const panelBox = box(fxPanel);
  if (!fabOpenBox) {
    issues.push('#fx-fab not visible in DIY mode when controls-visible');
  }
  if (!panelBox || panelBox.right > vw + 5) {
    issues.push('#fx-panel failed to open visibly inside viewport: ' + JSON.stringify(panelBox));
  }
  if (panelBox && fabOpenBox && overlaps(panelBox, fabOpenBox, -1)) {
    issues.push('#fx-panel overlaps #fx-fab when controls-visible: panel=' + JSON.stringify(panelBox) + ' fab=' + JSON.stringify(fabOpenBox));
  }
  const fxSearch = document.getElementById('fx-console-search');
  if (!fxSearch || !box(fxSearch)) {
    issues.push('#fx-console-search missing or hidden inside open #fx-panel');
  } else {
    const ph = fxSearch.getAttribute('placeholder') || '';
    const c = document.createElement('canvas').getContext('2d');
    const cs = getComputedStyle(fxSearch);
    c.font = cs.fontWeight + ' ' + cs.fontSize + ' ' + cs.fontFamily;
    const tw = c.measureText(ph).width;
    const innerW = fxSearch.clientWidth - parseFloat(cs.paddingLeft || 0) - parseFloat(cs.paddingRight || 0);
    if (tw > innerW + 2) {
      issues.push('fx-console-search placeholder clipped: "' + ph + '" (' + Math.round(tw) + 'px > ' + Math.round(innerW) + 'px)');
    }
  }
  document.querySelectorAll('#fx-panel .fx-tab, #fx-panel .fx-console-tool-btn').forEach((btn) => {
    if (box(btn) && btn.scrollWidth > btn.clientWidth + 3) {
      issues.push('fx control clipped: ' + btn.textContent.trim() + ' (' + btn.scrollWidth + '>' + btn.clientWidth + ')');
    }
  });

  // F. Playlist panel tabs & header check
  const plPanel = document.getElementById('playlist-panel');
  if (plPanel) {
    const plWasOpen = plPanel.classList.contains('show');
    if (!plWasOpen) plPanel.classList.add('show');
    plPanel.querySelectorAll('.pl-tab, button').forEach((btn) => {
      if (box(btn) && btn.scrollWidth > btn.clientWidth + 3) {
        issues.push('playlist control clipped: ' + btn.textContent.trim() + ' (' + btn.scrollWidth + '>' + btn.clientWidth + ')');
      }
    });
    if (!plWasOpen) plPanel.classList.remove('show');
  }

  // G. Desktop Titlebar controls check (temporarily enable desktop-shell)
  const wasDesktop = document.body.classList.contains('desktop-shell');
  document.body.classList.add('desktop-shell');
  const tbItems = Array.from(document.querySelectorAll('#desktop-titlebar .desktop-window-controls > *'))
    .map((el) => ({ id: el.id || el.className, b: box(el), el }))
    .filter((x) => x.b);
  for (let i = 0; i < tbItems.length; i++) {
    const cur = tbItems[i];
    if (cur.b.left < 0 || cur.b.right > vw + 1) {
      issues.push('titlebar item out of viewport: ' + cur.id);
    }
    if (i > 0 && overlaps(tbItems[i - 1].b, cur.b, -1)) {
      issues.push('titlebar overlap: ' + tbItems[i - 1].id + ' vs ' + cur.id);
    }
  }
  if (!wasDesktop) document.body.classList.remove('desktop-shell');

  // H. In English mode, check for leaked Vietnamese diacritic text in visible UI chrome (excluding dynamic song/artist names)
  const viLeaks = [];
  if (lang === 'en') {
    const viRe = /[àáảãạăằắẳẵặâầấẩẫậèéẻẽẹêềếểễệìíỉĩịòóỏõọôồốổỗộơờớởỡợùúủũụưừứửữựỳýỷỹỵđ]/i;
    const chromeSelectors = [
      '#empty-home .home-card-label',
      '#empty-home .home-card-quick .home-card-title',
      '#empty-home .home-card[data-home-tone="library"] .home-card-sub',
      '#empty-home .daily-review-quote',
      '#empty-home .daily-review-actions button',
      '#empty-home .home-listen-card .home-insight-kicker',
      '#empty-home .home-listen-card .home-insight-link',
      '#empty-home .home-listen-card .home-listen-label',
      '#empty-home .home-next-copy .home-insight-kicker',
      '#empty-home .home-discovery-copy',
      '#empty-home .home-discovery-empty',
      '#empty-home .home-ranking-entry-copy',
      '#search-mode-tabs',
      '#fx-panel .fx-console-toolbar',
    ];
    chromeSelectors.forEach((sel) => {
      document.querySelectorAll(sel).forEach((el) => {
        const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
        if (txt && viRe.test(txt)) {
          viLeaks.push(sel + ': ' + txt.slice(0, 80));
        }
      });
    });
  }

  // I. FX Console all tabs clipping check (still open in DIY mode from step E)
  if (fxPanel) {
    document.querySelectorAll('#fx-panel .fx-tab').forEach((tabBtn) => {
      try { tabBtn.click(); } catch {}
      document.querySelectorAll('#fx-panel .fx-console-group-head strong, #fx-panel .fx-row label').forEach((lbl) => {
        const b = box(lbl);
        if (b && lbl.scrollWidth > lbl.clientWidth + 4 && getComputedStyle(lbl).textOverflow !== 'ellipsis') {
          issues.push('fx label overflow [' + tabBtn.textContent.trim() + ']: ' + lbl.textContent.trim() + ' (' + lbl.scrollWidth + '>' + lbl.clientWidth + ')');
        }
      });
    });
    if (!wasOpen) {
      if (typeof toggleFxPanel === 'function') toggleFxPanel(false);
      fxPanel.classList.remove('show', 'peek');
      fxPanel.style.transition = '';
      fxPanel.style.animation = '';
    }
  }
  if (!hadControls) document.body.classList.remove('controls-visible');

  return { issues, viLeaks };
}

async function runAudit() {
  const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'mineradio-visual-audit-'));
  app.setPath('userData', path.join(tempDir, 'userData'));

  process.env.PORT = '0';
  process.env.HOST = '127.0.0.1';
  process.env.MINERADIO_BEAT_CACHE_DIR = path.join(tempDir, 'beatmaps');
  process.env.CUEFIELD_FEEDBACK_FILE = path.join(tempDir, 'cuefield-feedback.jsonl');
  process.env.MINERADIO_LISTEN_SYNC_FILE = path.join(tempDir, 'listen-sync-journal.json');
  process.env.SPOTIFY_TOKEN_FILE = path.join(tempDir, '.spotify-token.json');
  process.env.SPOTIFY_CONFIG_FILE = path.join(tempDir, '.spotify-credentials.json');

  const server = require(path.join(ROOT_DIR, 'server.js'));
  if (!server.listening) {
    await new Promise((resolve) => server.once('listening', resolve));
  }
  const port = server.address().port;
  const baseUrl = `http://127.0.0.1:${port}/`;

  const win = new BrowserWindow({
    width: 1280,
    height: 760,
    useContentSize: true,
    show: false,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
    },
  });

  try {
    await win.loadURL(baseUrl);
    await win.webContents.executeJavaScript(`(async () => {
      for (let i = 0; i < 120; i++) {
        if (window.__mineradioI18n && typeof window.setAppLanguage === 'function' && typeof window.renderHomeDashboardQuickCards === 'function') break;
        await new Promise((r) => setTimeout(r, 100));
      }
      if (typeof dismissSplash === 'function') dismissSplash();
      document.body.classList.remove('splash-active');
      document.body.classList.add('empty-home-active');
      await document.fonts.ready;
      return true;
    })()`);
    await sleep(600);

    // 1. Typography & Font Loading Check
    const fontReport = await win.webContents.executeJavaScript(`(async () => {
      await document.fonts.ready;
      const faces = Array.from(document.fonts).map((f) => ({
        family: f.family,
        weight: f.weight,
        status: f.status,
      }));
      const samples = {};
      for (const sel of ['body', '#empty-home .daily-review-quote', '#empty-home .home-card-title', '#search-input', '.control-title-text']) {
        const el = document.querySelector(sel);
        samples[sel] = el ? getComputedStyle(el).fontFamily : null;
      }
      return {
        fontsStatus: document.fonts.status,
        loadedJakarta: faces.filter((f) => /Plus Jakarta Sans/i.test(f.family) && f.status === 'loaded').length,
        loadedInter: faces.filter((f) => /Inter/i.test(f.family) && f.status === 'loaded').length,
        totalFaces: faces.length,
        samples,
      };
    })()`);

    console.log('[AUDIT] Font report:', JSON.stringify(fontReport));
    for (const [sel, ff] of Object.entries(fontReport.samples)) {
      if (!ff) continue;
      assert(!/Be Vietnam Pro/i.test(ff), `Computed font on ${sel} still contains Be Vietnam Pro: ${ff}`);
      assert(/Plus Jakarta Sans/i.test(ff), `Computed font on ${sel} missing Plus Jakarta Sans: ${ff}`);
    }
    assert(fontReport.loadedJakarta > 0, 'Plus Jakarta Sans font failed to load in Electron renderer');

    // 2. Provider Badge Contrast Check
    const badgeReport = await win.webContents.executeJavaScript(`(${rendererCheckBadges.toString()})()`);
    assert.strictEqual(badgeReport.length, 0, 'Low-contrast provider badges: ' + JSON.stringify(badgeReport));
    console.log('[AUDIT] Provider badges (9x2 = 18): all bright & readable');

    // 3. Full Matrix Across All 6 Languages x 2 Viewports
    const allFailures = [];
    for (const vp of VIEWPORTS) {
      win.setContentSize(vp.width, vp.height);
      await sleep(220);

      for (const lang of LOCALES) {
        await win.webContents.executeJavaScript(`(async () => {
          await window.setAppLanguage(${JSON.stringify(lang)});
          if (typeof renderHomeDashboardQuickCards === 'function') renderHomeDashboardQuickCards();
          if (typeof renderHomeDashboardDiscovery === 'function') renderHomeDashboardDiscovery();
          if (typeof renderHomeDashboardInsightDock === 'function') renderHomeDashboardInsightDock();
          await new Promise((r) => setTimeout(r, 120));
        })()`);
        await sleep(160);

        const auditResult = await win.webContents.executeJavaScript(
          `(${rendererAuditViewportLang.toString()})(${JSON.stringify(lang)})`
        );

        if (auditResult.issues.length || auditResult.viLeaks.length) {
          allFailures.push({
            viewport: vp.name,
            lang,
            issues: auditResult.issues,
            viLeaks: auditResult.viLeaks,
          });
        } else {
          console.log(`[PASS] ${vp.name} (${vp.width}x${vp.height}) / ${lang}`);
        }
      }
    }

    if (allFailures.length) {
      console.error('[FAIL] Visual/overflow audit failures:\n' + JSON.stringify(allFailures, null, 2));
      process.exitCode = 1;
    } else {
      console.log('[PASS] visual-overflow-audit: 0 overlaps, 0 overflows, 0 contrast issues, 0 EN leaks across all 6 languages x 2 viewports');
    }
  } finally {
    try { if (!win.isDestroyed()) win.destroy(); } catch {}
    try { server.close(); } catch {}
    try { fs.rmSync(tempDir, { recursive: true, force: true }); } catch {}
  }
}

app.whenReady().then(async () => {
  await runAudit();
  app.exit(process.exitCode || 0);
}).catch((err) => {
  console.error('[FAIL] visual-overflow-audit error:', err && err.stack ? err.stack : err);
  app.exit(1);
});
