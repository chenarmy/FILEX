import { expect, test, type Page } from '@playwright/test';

interface OcclusionViolation {
  kind: 'ancestor-clip' | 'viewport-clip' | 'hit-occluded' | 'self-clip' | 'sibling-overlap' | 'bar-vertical-overflow';
  surface: string;
  target: string;
  blocker?: string;
  detail: string;
}

interface VuePiniaApp extends HTMLElement {
  __vue_app__?: {
    config: {
      globalProperties: {
        $pinia?: {
          _s: Map<string, Record<string, unknown>>;
        };
      };
    };
  };
}

/**
 * Geometric + hit-test occlusion auditor.
 * Inspects every visible interactive control within `scopeSelector` for:
 *  1. Non-scrollable ancestor clipping (overflow: hidden | clip)
 *  2. Viewport clipping (controls extending offscreen)
 *  3. Hit-test occlusion (document.elementsFromPoint blocked by another layer/sibling)
 *  4. Inner child vertical clipping (text/icon protruding outside its button/tab)
 *  5. Sibling control overlap within toolbars, tablists, and dialog footers
 */
async function auditSurface(
  page: Page,
  surface: string,
  scopeSelector = '#app',
): Promise<OcclusionViolation[]> {
  return page.evaluate(({ surfaceName, scope }) => {
    const violations: OcclusionViolation[] = [];
    const root = document.querySelector<HTMLElement>(scope);
    if (!root) {
      return [{
        kind: 'viewport-clip' as const,
        surface: surfaceName,
        target: scope,
        detail: `Scope element ${scope} not found in DOM`,
      }];
    }

    const describeEl = (el: Element): string => {
      const tag = el.tagName.toLowerCase();
      const cls = typeof (el as HTMLElement).className === 'string'
        ? (el as HTMLElement).className.trim().split(/\s+/).filter(Boolean).slice(0, 3).join('.')
        : '';
      const label = (
        el.getAttribute('aria-label')
        || el.getAttribute('title')
        || (el.textContent ?? '').replace(/\s+/g, ' ').trim().slice(0, 28)
      );
      return `${tag}${cls ? `.${cls}` : ''}${label ? `("${label}")` : ''}`;
    };

    const isHidden = (el: HTMLElement): boolean => {
      if (el.classList.contains('sr-only') || el.getAttribute('aria-hidden') === 'true') return true;
      const style = getComputedStyle(el);
      if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) return true;
      const rect = el.getBoundingClientRect();
      if (rect.width < 1 || rect.height < 1) return true;
      return false;
    };

    const interactiveSelector = [
      'button:not(.pane-resizer):not(.task-resizer):not(.file-col-resizer)',
      'input:not([type="hidden"])',
      'select',
      'textarea',
      'a[href]',
      '[role="tab"]',
      '[role="menuitem"]',
      '[role="menuitemradio"]',
      '[role="option"]',
      '[role="switch"]',
    ].join(', ');

    const controls = Array.from(root.querySelectorAll<HTMLElement>(interactiveSelector))
      .filter((el) => !isHidden(el));

    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const TOL = 1.5;

    for (const el of controls) {
      const rect = el.getBoundingClientRect();

      // Determine whether this control is currently scrolled out of a scrollable ancestor.
      // Respect CSS containing-block rules: once a `position: fixed` ancestor is crossed,
      // higher DOM ancestors only clip it if they establish a containing block via
      // transform / filter / backdrop-filter / perspective / contain.
      let scrolledOutOfView = false;
      let crossedFixed = getComputedStyle(el).position === 'fixed';
      let ancestor = el.parentElement;
      const clippingAncestors: Array<{ el: HTMLElement; rect: DOMRect; ox: string; oy: string }> = [];

      while (ancestor && ancestor !== document.documentElement) {
        const st = getComputedStyle(ancestor);
        const createsFixedContainingBlock = (
          st.transform !== 'none'
          || st.filter !== 'none'
          || (st.backdropFilter && st.backdropFilter !== 'none')
          || st.perspective !== 'none'
          || st.contain.includes('layout')
          || st.contain.includes('paint')
        );

        if (crossedFixed && !createsFixedContainingBlock) {
          ancestor = ancestor.parentElement;
          continue;
        }

        const aRect = ancestor.getBoundingClientRect();
        const ox = st.overflowX;
        const oy = st.overflowY;

        const isScrollX = (ox === 'auto' || ox === 'scroll') && ancestor.scrollWidth > ancestor.clientWidth + 2;
        const isScrollY = (oy === 'auto' || oy === 'scroll') && ancestor.scrollHeight > ancestor.clientHeight + 2;

        if (isScrollY && (rect.bottom <= aRect.top + 1 || rect.top >= aRect.bottom - 1)) {
          scrolledOutOfView = true;
        }
        if (isScrollX && (rect.right <= aRect.left + 1 || rect.left >= aRect.right - 1)) {
          scrolledOutOfView = true;
        }

        if (ox === 'hidden' || ox === 'clip' || oy === 'hidden' || oy === 'clip') {
          clippingAncestors.push({ el: ancestor, rect: aRect, ox, oy });
        }

        if (st.position === 'fixed') {
          crossedFixed = true;
        }
        ancestor = ancestor.parentElement;
      }

      if (scrolledOutOfView) continue;

      // 1. Check non-scrollable clipping ancestors (overflow: hidden | clip)
      for (const clip of clippingAncestors) {
        const { rect: cRect, ox, oy } = clip;
        if (oy === 'hidden' || oy === 'clip') {
          const topCut = cRect.top - rect.top;
          const bottomCut = rect.bottom - cRect.bottom;
          if (topCut > TOL || bottomCut > TOL) {
            violations.push({
              kind: 'ancestor-clip',
              surface: surfaceName,
              target: describeEl(el),
              blocker: describeEl(clip.el),
              detail: `Vertically clipped by ${describeEl(clip.el)} (topCut=${topCut.toFixed(1)}px, bottomCut=${bottomCut.toFixed(1)}px, elH=${rect.height.toFixed(1)}, parentH=${cRect.height.toFixed(1)})`,
            });
            break;
          }
        }
        if (ox === 'hidden' || ox === 'clip') {
          const leftCut = cRect.left - rect.left;
          const rightCut = rect.right - cRect.right;
          if (leftCut > TOL || rightCut > TOL) {
            violations.push({
              kind: 'ancestor-clip',
              surface: surfaceName,
              target: describeEl(el),
              blocker: describeEl(clip.el),
              detail: `Horizontally clipped by ${describeEl(clip.el)} (leftCut=${leftCut.toFixed(1)}px, rightCut=${rightCut.toFixed(1)}px)`,
            });
            break;
          }
        }
      }

      // 2. Check viewport bounds (for controls not clipped by scrollable parent)
      if (rect.top < -TOL || rect.left < -TOL || rect.right > vw + TOL || rect.bottom > vh + TOL) {
        // Ignore if partially inside a vertical scroll container that just needs scrolling
        let insideVerticalScroll = false;
        let p = el.parentElement;
        while (p && p !== document.documentElement) {
          const st = getComputedStyle(p);
          if ((st.overflowY === 'auto' || st.overflowY === 'scroll') && p.scrollHeight > p.clientHeight + 2) {
            insideVerticalScroll = true;
            break;
          }
          p = p.parentElement;
        }
        if (!insideVerticalScroll) {
          violations.push({
            kind: 'viewport-clip',
            surface: surfaceName,
            target: describeEl(el),
            detail: `Outside viewport ${vw}x${vh}: [${rect.left.toFixed(1)}, ${rect.top.toFixed(1)}, ${rect.right.toFixed(1)}, ${rect.bottom.toFixed(1)}]`,
          });
        }
      }

      // 3. Check inner child vertical clipping inside buttons / tabs
      if (el.tagName === 'BUTTON' || el.getAttribute('role') === 'tab') {
        const children = Array.from(el.children) as HTMLElement[];
        for (const child of children) {
          if (isHidden(child)) continue;
          const cRect = child.getBoundingClientRect();
          // Skip badge positioned intentionally at corner
          if (child.classList.contains('activity-badge')) continue;
          const topOver = rect.top - cRect.top;
          const botOver = cRect.bottom - rect.bottom;
          if (topOver > 2 || botOver > 2) {
            violations.push({
              kind: 'self-clip',
              surface: surfaceName,
              target: describeEl(el),
              detail: `Child ${describeEl(child)} protrudes vertically outside control (topOver=${topOver.toFixed(1)}px, botOver=${botOver.toFixed(1)}px)`,
            });
            break;
          }
        }
      }

      // 4. Hit-test occlusion check (only for enabled, pointer-events != none controls inside viewport)
      const elStyle = getComputedStyle(el);
      const isDisabled = (el as HTMLButtonElement).disabled || el.getAttribute('aria-disabled') === 'true';
      if (
        !isDisabled
        && elStyle.pointerEvents !== 'none'
        && rect.left >= 0 && rect.top >= 0 && rect.right <= vw && rect.bottom <= vh
      ) {
        // Make sure center is also inside any scrollable ancestor's visible rect
        let centerVisibleInScroll = true;
        const cx = rect.left + rect.width / 2;
        const cy = rect.top + rect.height / 2;
        let sp = el.parentElement;
        while (sp && sp !== document.documentElement) {
          const st = getComputedStyle(sp);
          if (st.overflowY === 'auto' || st.overflowY === 'scroll' || st.overflowX === 'auto' || st.overflowX === 'scroll') {
            const sr = sp.getBoundingClientRect();
            if (cx < sr.left + 1 || cx > sr.right - 1 || cy < sr.top + 1 || cy > sr.bottom - 1) {
              centerVisibleInScroll = false;
              break;
            }
          }
          sp = sp.parentElement;
        }

        if (centerVisibleInScroll) {
          const hit = document.elementFromPoint(cx, cy);
          if (hit && hit !== el && !el.contains(hit)) {
            // Allow label wrapping input or file-row-check-hit wrapping checkbox
            const hitIsRelatedLabel = hit.tagName === 'LABEL' && hit.contains(el);
            const hitIsCheckWrapper = el.classList.contains('file-row-checkbox') && hit.contains(el);
            if (!hitIsRelatedLabel && !hitIsCheckWrapper) {
              violations.push({
                kind: 'hit-occluded',
                surface: surfaceName,
                target: describeEl(el),
                blocker: describeEl(hit),
                detail: `Center (${cx.toFixed(0)}, ${cy.toFixed(0)}) is covered by ${describeEl(hit)}`,
              });
            }
          }
        }
      }
    }

    // 5. Sibling overlap check inside bars / tablists / footers
    const barSelectors = [
      '.context-bar',
      '.nav-mode',
      '.terminal-tabs',
      '.terminal-quick-ops',
      '.file-browser-panel-header',
      '.file-browser-subtabs',
      '.inspector-tabs',
      '.task-tabs',
      '.dialog-footer',
    ];
    for (const barSel of barSelectors) {
      const bars = Array.from(root.querySelectorAll<HTMLElement>(barSel));
      for (const bar of bars) {
        if (isHidden(bar)) continue;
        const barButtons = Array.from(bar.querySelectorAll<HTMLElement>('button:not(.terminal-tab-close), [role="tab"]'))
          .filter((b) => !isHidden(b));
        for (let i = 0; i < barButtons.length; i += 1) {
          const a = barButtons[i];
          const ra = a.getBoundingClientRect();
          for (let j = i + 1; j < barButtons.length; j += 1) {
            const b = barButtons[j];
            if (a.contains(b) || b.contains(a)) continue;
            const rb = b.getBoundingClientRect();
            const ox = Math.min(ra.right, rb.right) - Math.max(ra.left, rb.left);
            const oy = Math.min(ra.bottom, rb.bottom) - Math.max(ra.top, rb.top);
            if (ox > 2 && oy > 2) {
              violations.push({
                kind: 'sibling-overlap',
                surface: surfaceName,
                target: describeEl(a),
                blocker: describeEl(b),
                detail: `Overlaps sibling ${describeEl(b)} by ${ox.toFixed(1)}x${oy.toFixed(1)}px inside ${barSel}`,
              });
            }
          }
        }
      }
    }

    // 6. Check unintended vertical overflow on single-row bars & tablists (catches TaskDrawer/Inspector tab bottom clipping!)
    const singleRowBars = [
      '.context-bar',
      '.nav-mode',
      '.task-header',
      '.task-tabs',
      '.inspector-tabs',
      '.terminal-tabs',
      '.file-browser-subtabs',
    ];
    for (const sel of singleRowBars) {
      const bars = Array.from(root.querySelectorAll<HTMLElement>(sel));
      for (const bar of bars) {
        if (isHidden(bar)) continue;
        if (bar.scrollHeight > bar.clientHeight + 2) {
          violations.push({
            kind: 'bar-vertical-overflow',
            surface: surfaceName,
            target: describeEl(bar),
            detail: `Single-row bar overflows vertically (scrollHeight=${bar.scrollHeight}px > clientHeight=${bar.clientHeight}px)`,
          });
        }
        // Also ensure bar itself fits inside its parent row vertically
        const parent = bar.parentElement;
        if (parent) {
          const br = bar.getBoundingClientRect();
          const pr = parent.getBoundingClientRect();
          const topOver = pr.top - br.top;
          const botOver = br.bottom - pr.bottom;
          if (topOver > 1.5 || botOver > 1.5) {
            violations.push({
              kind: 'bar-vertical-overflow',
              surface: surfaceName,
              target: describeEl(bar),
              blocker: describeEl(parent),
              detail: `Bar extends outside parent ${describeEl(parent)} vertically (topOver=${topOver.toFixed(1)}px, botOver=${botOver.toFixed(1)}px)`,
            });
          }
        }
      }
    }

    return violations;
  }, { surfaceName: surface, scope: scopeSelector });
}

/**
 * Seeds rich realistic in-memory state across FILEX Pinia stores so every
 * panel, tab, drawer, file table, monitor, assistant, and dialog can be
 * audited with real populated content.
 */
async function seedWorkbenchState(page: Page, theme: 'dark' | 'light'): Promise<void> {
  await page.evaluate((targetTheme) => {
    const root = document.querySelector<VuePiniaApp>('#app');
    const stores = root?.__vue_app__?.config.globalProperties.$pinia?._s;
    if (!stores) throw new Error('Pinia stores unavailable');

    const settings = stores.get('settings') as { value: Record<string, unknown> } | undefined;
    const connections = stores.get('connections');
    const sessions = stores.get('sessions');
    const sftp = stores.get('sftp');
    const transfers = stores.get('transfers');
    const tunnels = stores.get('tunnels');
    const events = stores.get('events');
    const monitor = stores.get('monitor');

    if (settings?.value) {
      settings.value.theme = targetTheme;
      settings.value.locale = 'zh-CN';
      settings.value.uiFontSize = 14;
      settings.value.fileBrowserOpen = true;
      settings.value.fileBrowserPosition = 'bottom';
      settings.value.detailsPaneOpen = false;
      settings.value.taskDrawerOpen = false;
      settings.value.compactComposerOpen = true;
      document.documentElement.classList.remove('dark', 'light');
      document.documentElement.classList.add(targetTheme);
    }

    const nowIso = new Date().toISOString();
    const profile1 = {
      id: 'audit-prod-01',
      name: 'prod-api-01',
      group: '生产环境',
      host: '10.24.8.12',
      port: 22,
      username: 'ubuntu',
      authenticationMethod: 'agent',
      credentialRef: null,
      privateKeyPath: null,
      passphraseRef: null,
      keyId: null,
      proxyProfileId: null,
      environment: 'production',
      favorite: true,
      tags: ['prod', 'api'],
      notes: 'Primary production gateway',
      proxyJumpProfileIds: [],
      terminalEncoding: 'utf-8',
      keepaliveIntervalSeconds: 30,
      x11Forwarding: null,
      lastUsedAt: nowIso,
      createdAt: nowIso,
      updatedAt: nowIso,
    };
    const profile2 = {
      ...profile1,
      id: 'audit-stg-02',
      name: 'staging-db-02',
      group: '测试环境',
      host: '10.24.16.44',
      username: 'ops',
      environment: 'staging',
      favorite: false,
    };

    if (connections) {
      connections.profiles = [profile1, profile2];
      connections.selectedProfileId = profile1.id;
    }

    if (sessions) {
      sessions.summaries = [
        {
          id: 'sess-prod-01',
          generation: 1,
          profileId: profile1.id,
          profileName: profile1.name,
          host: profile1.host,
          port: profile1.port,
          username: profile1.username,
          environment: 'production',
          state: 'connected',
          sessionKind: 'ssh',
          trustState: 'trusted',
          capabilities: ['terminal', 'sftp', 'host_monitoring', 'tunneling', 'remote_jobs', 'docker', 'ops'],
          startedAt: nowIso,
          error: null,
        },
        {
          id: 'sess-stg-02',
          generation: 1,
          profileId: profile2.id,
          profileName: profile2.name,
          host: profile2.host,
          port: profile2.port,
          username: profile2.username,
          environment: 'staging',
          state: 'connected',
          sessionKind: 'ssh',
          trustState: 'trusted',
          capabilities: ['terminal', 'sftp', 'host_monitoring', 'tunneling', 'remote_jobs'],
          startedAt: nowIso,
          error: null,
        },
      ];
      sessions.activeSessionId = 'sess-prod-01';
    }

    if (sftp) {
      sftp.sessionId = 'sess-prod-01';
      sftp.path = '/srv/filex-api/current';
      sftp.entries = [
        {
          name: 'releases',
          path: '/srv/filex-api/current/releases',
          isDirectory: true,
          isSymlink: false,
          size: 4096,
          modifiedAt: nowIso,
          permissionsMode: 0o755,
          uid: 1000,
          gid: 1000,
        },
        {
          name: 'config.production.yaml',
          path: '/srv/filex-api/current/config.production.yaml',
          isDirectory: false,
          isSymlink: false,
          size: 2048,
          modifiedAt: nowIso,
          permissionsMode: 0o644,
          uid: 1000,
          gid: 1000,
        },
        {
          name: 'tls-edge.pem',
          path: '/srv/filex-api/current/tls-edge.pem',
          isDirectory: false,
          isSymlink: false,
          size: 3200,
          modifiedAt: nowIso,
          permissionsMode: 0o600,
          uid: 0,
          gid: 0,
        },
      ];
    }

    if (transfers) {
      transfers.tasks = [
        {
          id: 'tx-1',
          sessionId: 'sess-prod-01',
          profileId: profile1.id,
          direction: 'upload',
          localPath: 'D:\\releases\\release-v2.4.tar.gz',
          remotePath: '/srv/filex-api/releases/release-v2.4.tar.gz',
          state: 'running',
          bytesTransferred: 64_000_000,
          totalBytes: 128_000_000,
          bytesPerSecond: 18_500_000,
          overwritePolicy: 'overwrite',
          resumeState: 'resumable',
          createdAtMs: Date.now() - 10_000,
          updatedAtMs: Date.now(),
          error: null,
        },
      ];
    }

    if (tunnels) {
      tunnels.tunnels = [
        {
          id: 'tun-1',
          ruleId: 'rule-1',
          sessionId: 'sess-prod-01',
          profileId: profile1.id,
          name: 'Postgres Local',
          kind: 'local',
          bindHost: '127.0.0.1',
          bindPort: 15432,
          targetHost: '127.0.0.1',
          targetPort: 5432,
          state: 'listening',
          activeConnections: 2,
          error: null,
        },
      ];
    }

    if (events && Array.isArray(events.entries)) {
      events.entries.push({
        id: 'ev-1',
        timestamp: nowIso,
        severity: 'info',
        message: 'Verified Ed25519 host fingerprint for prod-api-01',
      });
    }

    if (monitor) {
      monitor.snapshot = {
        state: 'live',
        hostname: 'prod-api-01',
        osName: 'Ubuntu 24.04.1 LTS',
        kernel: '6.8.0-49-generic',
        uptimeSeconds: 3_670_000,
        loadOne: 0.84,
        loadFive: 0.92,
        loadFifteen: 0.78,
        cpuPercent: 24.6,
        memoryTotalKib: 16 * 1024 * 1024,
        memoryAvailableKib: 9.6 * 1024 * 1024,
        swapTotalKib: 4 * 1024 * 1024,
        swapUsedKib: 300 * 1024,
        networkRxBytesPerSec: 18_400_000,
        networkTxBytesPerSec: 6_200_000,
        mounts: [
          { mountPoint: '/', totalBytes: 200e9, usedBytes: 96e9, availableBytes: 104e9, usePercent: 48 },
        ],
      };
    }
  }, theme);
  await page.waitForTimeout(200);
}

test.describe('Comprehensive UI Occlusion & Clipping Audit (All Pages, Panels & Dialogs)', () => {
  for (const vp of [
    { name: '1440x900', width: 1440, height: 900 },
    { name: '960x640', width: 960, height: 640 },
  ]) {
    test(`audits full workbench shell, drawers, menus, and all dialogs at ${vp.name}`, async ({ page }) => {
      test.setTimeout(120_000);
      await page.setViewportSize({ width: vp.width, height: vp.height });
      await page.goto('/', { waitUntil: 'networkidle' });
      await page.evaluate(() => localStorage.clear());
      await page.reload({ waitUntil: 'networkidle' });

      const allViolations: OcclusionViolation[] = [];
      const record = async (label: string, scope = '#app') => {
        await page.waitForTimeout(120);
        const found = await auditSurface(page, `${vp.name} :: ${label}`, scope);
        allViolations.push(...found);
      };

      // 1. Seed populated workbench in Light mode & Dark mode
      await seedWorkbenchState(page, 'light');
      await record('Workbench Main (Light)');

      await seedWorkbenchState(page, 'dark');
      await record('Workbench Main (Dark)');

      // 2. Left Sidebar: all 4 nav modes (connections / recent / tunnels / snippets)
      const navButtons = page.locator('.connections-pane .nav-mode button');
      const navCount = await navButtons.count();
      for (let i = 0; i < navCount; i += 1) {
        await navButtons.nth(i).click();
        await record(`Sidebar Nav Mode #${i}`, '.connections-pane');
      }
      await navButtons.first().click();

      // 3. Bottom File Browser: sub-tabs (files / commands / editor) & right-docked mode
      const fileSubTabs = page.locator('.file-browser-subtabs button');
      const fTabCount = await fileSubTabs.count();
      for (let i = 0; i < fTabCount; i += 1) {
        await fileSubTabs.nth(i).click();
        await record(`FileBrowser SubTab #${i}`, '.file-browser-panel');
      }
      await fileSubTabs.first().click();

      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const settings = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('settings') as { value: Record<string, unknown> };
        settings.value.fileBrowserPosition = 'right';
      });
      await record('FileBrowser Docked Right', '.file-browser-panel');
      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const settings = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('settings') as { value: Record<string, unknown> };
        settings.value.fileBrowserPosition = 'bottom';
      });

      // 4. Right Inspector Pane (all tabs)
      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const settings = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('settings') as { value: Record<string, unknown> };
        settings.value.detailsPaneOpen = true;
      });
      await record('Inspector Pane (Default Tab)', '.inspector-pane');
      const inspTabs = page.locator('.inspector-tabs button');
      const inspCount = await inspTabs.count();
      for (let i = 0; i < inspCount; i += 1) {
        await inspTabs.nth(i).click();
        await record(`Inspector Pane Tab #${i}`, '.inspector-pane');
      }
      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const settings = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('settings') as { value: Record<string, unknown> };
        settings.value.detailsPaneOpen = false;
      });

      // 5. AI Assistant Panel
      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const ui = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui') as Record<string, unknown>;
        ui.assistantOpen = true;
      });
      await record('AI Assistant Panel', '.assistant-panel');
      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const ui = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui') as Record<string, unknown>;
        ui.assistantOpen = false;
      });

      // 6. Task Drawer — ALL tabs (default & expanded) — includes user-reported tab bar!
      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const settings = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('settings') as { value: Record<string, unknown> };
        settings.value.taskDrawerOpen = true;
      });
      const taskTabs = page.locator('.task-drawer .task-tabs button');
      const tCount = await taskTabs.count();
      for (let i = 0; i < tCount; i += 1) {
        await taskTabs.nth(i).click();
        await record(`TaskDrawer Tab #${i}`, '.task-drawer');
      }
      await page.evaluate(() => {
        const root = document.querySelector<VuePiniaApp>('#app');
        const settings = root?.__vue_app__?.config.globalProperties.$pinia?._s.get('settings') as { value: Record<string, unknown> };
        settings.value.taskDrawerOpen = false;
      });

      // 7. Context Menus (Connection row right-click & Remote file row right-click)
      const connRow = page.locator('.connection-row').first();
      if (await connRow.isVisible()) {
        await connRow.click({ button: 'right' });
        await record('Connection Context Menu', '.file-context-menu');
        await page.keyboard.press('Escape');
      }
      const remoteFileRow = page.locator('.file-browser-panel .file-table-row').first();
      if (await remoteFileRow.isVisible()) {
        await remoteFileRow.click({ button: 'right' });
        await record('File Context Menu', '.file-context-menu');
        await page.keyboard.press('Escape');
      }

      // 7.2 GroupNameDialog (new folder/group in sidebar)
      const addGroupBtn = page.locator('.connections-pane .pane-title-row button[title*="分组"], .connections-pane .pane-title-row button[aria-label*="分组"]').first();
      if (await addGroupBtn.isVisible()) {
        await addGroupBtn.click();
        await page.waitForTimeout(150);
        await record('GroupNameDialog', '.dialog-layer .dialog');
        await page.keyboard.press('Escape');
        await page.waitForTimeout(80);
      }

      // 8. ALL 21 Modal Dialogs
      const openAndAuditDialog = async (
        label: string,
        openFn: () => void,
        closeFn: () => void,
        dialogSelector = '.dialog-layer .dialog, .dialog-layer .command-palette',
      ) => {
        await page.evaluate(openFn);
        await page.waitForTimeout(150);
        await record(label, dialogSelector);
        await page.evaluate(closeFn);
        await page.waitForTimeout(80);
      };

      // 8.1 OverviewDialog
      await openAndAuditDialog(
        'OverviewDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openOverview: () => void };
          ui.openOverview();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeOverview: () => void };
          ui.closeOverview();
        },
      );

      // 8.2 QuickConnectDialog
      await openAndAuditDialog(
        'QuickConnectDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openQuickConnect: () => void };
          ui.openQuickConnect();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeQuickConnect: () => void };
          ui.closeQuickConnect();
        },
      );

      // 8.3 LocalTerminalDialog
      await openAndAuditDialog(
        'LocalTerminalDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openLocalTerminalDialog: () => void };
          ui.openLocalTerminalDialog();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeLocalTerminalDialog: () => void };
          ui.closeLocalTerminalDialog();
        },
      );

      // 8.4 AddProfileDialog — ALL 7 protocol tabs!
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openAddProfile: () => void };
        ui.openAddProfile();
      });
      await page.waitForTimeout(150);
      const protoTabs = page.locator('.dialog-layer .protocol-picker-bar button, .dialog-layer [role="tablist"] button');
      const pCount = await protoTabs.count();
      if (pCount > 0) {
        for (let i = 0; i < Math.min(pCount, 7); i += 1) {
          await protoTabs.nth(i).click();
          await record(`AddProfileDialog Protocol #${i}`, '.dialog-layer .dialog');
        }
      } else {
        await record('AddProfileDialog', '.dialog-layer .dialog');
      }
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeAddProfile: () => void };
        ui.closeAddProfile();
      });

      // 8.5 SshImportDialog
      await openAndAuditDialog(
        'SshImportDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openSshImport: () => void };
          ui.openSshImport();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeSshImport: () => void };
          ui.closeSshImport();
        },
      );

      // 8.6 KeyAndProxyLibraryDialog (Keys + Proxies tabs)
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openKeyProxyLibrary: (tab?: string) => void };
        ui.openKeyProxyLibrary('keys');
      });
      await record('KeyAndProxyLibraryDialog (Keys)', '.dialog-layer .dialog');
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openKeyProxyLibrary: (tab?: string) => void };
        ui.openKeyProxyLibrary('proxies');
      });
      await record('KeyAndProxyLibraryDialog (Proxies)', '.dialog-layer .dialog');
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeKeyProxyLibrary: () => void };
        ui.closeKeyProxyLibrary();
      });

      // 8.7 TunnelDialog
      await openAndAuditDialog(
        'TunnelDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openTunnel: () => void };
          ui.openTunnel();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeTunnel: () => void };
          ui.closeTunnel();
        },
      );

      // 8.8 TransferDialog
      await openAndAuditDialog(
        'TransferDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openTransfer: (d: string, r: string) => void };
          ui.openTransfer('upload', '/srv/filex-api/current');
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeTransfer: () => void };
          ui.closeTransfer();
        },
      );

      // 8.9 ElevatedAccessDialog
      await openAndAuditDialog(
        'ElevatedAccessDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as Record<string, unknown>;
          ui.elevatedAccessSessionId = 'sess-prod-01';
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as Record<string, unknown>;
          ui.elevatedAccessSessionId = null;
        },
      );

      // 8.9b ProtocolConnectDialog (VNC TLS / password)
      await openAndAuditDialog(
        'ProtocolConnectDialog',
        () => {
          const stores = document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s;
          const rd = stores?.get('remoteDesktop');
          const ui = stores?.get('ui') as { openProtocolConnect: (k: string, id: string) => void } | undefined;
          if (rd) {
            rd.profiles = [{
              id: 'vnc-audit-1',
              name: 'gpu-render-vnc',
              protocol: 'vnc',
              host: '10.24.9.101',
              port: 5901,
              username: null,
              group: '测试环境',
              securityMode: 'vencrypt_tls',
              sshRelayProfileId: null,
              favorite: false,
            }];
          }
          ui?.openProtocolConnect('vnc', 'vnc-audit-1');
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeProtocolConnect: () => void };
          ui.closeProtocolConnect();
        },
      );

      // 8.10 HostKeyDialog (unknown & changed)
      await openAndAuditDialog(
        'HostKeyDialog (Changed)',
        () => {
          const sessions = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sessions')) as Record<string, unknown>;
          sessions.challenge = {
            session: { id: 'sess-prod-01' },
            profileId: 'audit-prod-01',
            profileName: 'prod-api-01',
            host: '10.24.8.12',
            port: 22,
            hopIndex: 0,
            hopCount: 1,
            algorithm: 'ssh-ed25519',
            fingerprintSha256: 'SHA256:k9X4mV7n2Rt8YpQ3sL1wE6cB5hJ0aF4dU9vG2zK82L',
            trust: 'changed',
          };
        },
        () => {
          const sessions = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sessions')) as Record<string, unknown>;
          sessions.challenge = null;
        },
      );

      // 8.11 PasswordDialog
      await openAndAuditDialog(
        'PasswordDialog',
        () => {
          const sessions = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sessions')) as Record<string, unknown>;
          sessions.passwordProfileId = 'audit-prod-01';
        },
        () => {
          const sessions = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sessions')) as Record<string, unknown>;
          sessions.passwordProfileId = null;
        },
      );

      // 8.12 PrivateKeyPassphraseDialog
      await openAndAuditDialog(
        'PrivateKeyPassphraseDialog',
        () => {
          const sessions = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sessions')) as Record<string, unknown>;
          sessions.privateKeyPassphraseProfileId = 'audit-prod-01';
        },
        () => {
          const sessions = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sessions')) as Record<string, unknown>;
          sessions.privateKeyPassphraseProfileId = null;
        },
      );

      // 8.13 RemoteTextPreviewDialog
      await openAndAuditDialog(
        'RemoteTextPreviewDialog',
        () => {
          const sftp = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sftp')) as Record<string, unknown>;
          sftp.preview = {
            sessionId: 'sess-prod-01',
            path: '/srv/filex-api/current/config.production.yaml',
            content: 'server:\n  port: 8443\n  tls: true\n',
            encoding: 'utf-8',
            truncated: false,
            sizeBytes: 34,
            revision: 'rev-1',
          };
        },
        () => {
          const sftp = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('sftp')) as Record<string, unknown>;
          sftp.preview = null;
        },
      );

      // 8.14 CommandPalette
      await openAndAuditDialog(
        'CommandPalette',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openCommandPalette: () => void };
          ui.openCommandPalette();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeCommandPalette: () => void };
          ui.closeCommandPalette();
        },
        '.command-palette',
      );

      // 8.15 CommandHistoryDialog
      await openAndAuditDialog(
        'CommandHistoryDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openCommandHistory: () => void };
          ui.openCommandHistory();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeCommandHistory: () => void };
          ui.closeCommandHistory();
        },
      );

      // 8.16 MonitorDetailsDialog (overview / processes / network / routes)
      for (const view of ['overview', 'processes', 'network', 'routes'] as const) {
        await page.evaluate((v) => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openMonitorDetails: (x: string) => void };
          ui.openMonitorDetails(v);
        }, view);
        await record(`MonitorDetailsDialog (${view})`, '.dialog-layer .dialog');
      }
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeMonitorDetails: () => void };
        ui.closeMonitorDetails();
      });

      // 8.17 DockerDialog
      await openAndAuditDialog(
        'DockerDialog',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openDockerDialog: () => void };
          ui.openDockerDialog();
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeDockerDialog: () => void };
          ui.closeDockerDialog();
        },
      );

      // 8.18 OpsDetailsDialog (ports / services / disk / logs)
      for (const cat of ['ports', 'services', 'disk', 'logs'] as const) {
        await page.evaluate((c) => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openOpsDialog: (x: string) => void };
          ui.openOpsDialog(c);
        }, cat);
        await record(`OpsDetailsDialog (${cat})`, '.dialog-layer .dialog');
      }
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeOpsDialog: () => void };
        ui.closeOpsDialog();
      });

      // 8.19 SettingsDialog — ALL 9 sections!
      const sections = ['appearance', 'assistant', 'terminal', 'connections', 'mcp', 'security', 'storage', 'updates', 'shortcuts'] as const;
      for (const sec of sections) {
        await page.evaluate((s) => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { openSettings: (x: string) => void };
          ui.openSettings(s);
        }, sec);
        await record(`SettingsDialog (${sec})`, '.dialog-layer .dialog');
      }
      await page.evaluate(() => {
        const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as { closeSettings: () => void };
        ui.closeSettings();
      });

      // 8.20 ConfirmDialog (destructive)
      await openAndAuditDialog(
        'ConfirmDialog (Destructive)',
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as Record<string, unknown>;
          ui.confirmation = {
            title: '删除远程目录',
            message: '确认删除 prod-api-01 上的 /srv/filex-api/tmp？此操作不可撤销。',
            confirmLabel: '确认删除',
            danger: true,
          };
        },
        () => {
          const ui = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('ui')) as Record<string, unknown>;
          ui.confirmation = null;
        },
      );

      // 8.21 UpdateAvailableDialog
      await openAndAuditDialog(
        'UpdateAvailableDialog',
        () => {
          const updates = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('updates')) as Record<string, unknown>;
          updates.availableVersion = '0.1.36';
          updates.releaseNotes = '### Highlights\n- Apple HIG polish\n- Bug fixes';
          updates.dialogOpen = true;
        },
        () => {
          const updates = (document.querySelector<VuePiniaApp>('#app')?.__vue_app__?.config.globalProperties.$pinia?._s.get('updates')) as Record<string, unknown>;
          updates.dialogOpen = false;
        },
      );

      if (allViolations.length > 0) {
        const summary = allViolations
          .map((v, idx) => `${idx + 1}. [${v.kind}] ${v.surface} | ${v.target} — ${v.detail}`)
          .join('\n');
        console.log(`\n=== OCCLUSION AUDIT VIOLATIONS (${vp.name}: ${allViolations.length}) ===\n${summary}\n`);
      }

      expect(allViolations, `UI occlusion/clipping violations found at ${vp.name}`).toEqual([]);
    });
  }
});
