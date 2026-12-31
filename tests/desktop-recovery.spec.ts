import { expect, test } from '@playwright/test'

for (const mirror of [false, true]) {
  test(`a recreated ${mirror ? 'portrait mirror' : 'primary overlay'} keeps live settings`, async ({ page }) => {
    await page.setViewportSize(mirror ? { width: 720, height: 1280 } : { width: 1280, height: 720 })
    await page.addInitScript(() => Object.assign(window, { isTauri: true }))
    await page.route('**/src/main.tsx*', route => route.fulfill({ contentType: 'text/javascript', body: `
      import React from '/node_modules/.vite/deps/react.js';
      import ReactDOM from '/node_modules/.vite/deps/react-dom_client.js';
      import { DesktopOverlay } from '/src/features/desktop/desktop-overlay.tsx';
      import { defaults, browserStatus } from '/src/features/spectrum/model.ts';
      import { emptyNowPlaying } from '/src/features/desktop-card/use-now-playing.ts';
      window.commands = []; window.callbacks = new Map(); window.eventListeners = {};
      const initial = { ...defaults, enabled: true, regionVisible: false,
        desktopCard: { ...defaults.desktopCard, enabled: true, variant: 'compact' } };
      const label = new URLSearchParams(location.search).has('mirror') ? 'overlay:1' : 'overlay';
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label }, currentWebview: { label } },
        invoke: async (command, args) => {
        window.commands.push(command);
        if (command === 'plugin:event|listen') { window.eventListeners[args.event] = window.callbacks.get(args.handler); return args.handler; }
        if (command === 'plugin:event|unlisten') return;
        if (command === 'get_settings') return new Promise(resolve => { window.finishSettings = () => resolve(initial); });
        if (command === 'get_status') return browserStatus;
        if (command === 'get_now_playing') return emptyNowPlaying;
        if (command === 'rail_get') return { settings: { version: 1, enabled: false, groups: [] }, missing: [], desktopError: null, supported: true };
        return null;
      }, transformCallback: callback => { const id = window.callbacks.size + 1; window.callbacks.set(id, callback); return id; } };
      window.showNewLayout = (displayMode) => window.eventListeners['settings-changed']({ payload: {
        ...initial, desktopCard: { ...initial.desktopCard, variant: 'afternoon', displayMode }
      } });
      window.setOutput = (enabled) => window.eventListeners['settings-changed']({ payload: {
        ...initial, enabled,
        desktopCard: { ...initial.desktopCard, variant: 'afternoon' }
      } });
      ReactDOM.createRoot(document.getElementById('root')).render(React.createElement(DesktopOverlay));
    ` }))
    await page.goto(mirror ? '/?window=overlay&mirror=1' : '/?window=overlay')
    await expect.poll(() => page.evaluate(() => typeof (window as any).finishSettings)).toBe('function')
    const commands = await page.evaluate(() => (window as any).commands as string[])
    expect(commands.indexOf('plugin:event|listen')).toBeLessThan(commands.indexOf('get_settings'))
    if (mirror) expect(commands).not.toContain('get_status')
    await page.evaluate(() => (window as any).showNewLayout())
    await expect(page.locator('.music-card-afternoon')).toBeVisible()
    await page.evaluate(() => (window as any).finishSettings())
    await expect(page.locator('.music-card-afternoon')).toBeVisible()
    await expect(page.locator('.music-card-compact')).toHaveCount(0)
    await page.evaluate(() => (window as any).setOutput(false))
    await expect(page.locator('.music-card-afternoon')).toHaveCount(0)
    await page.evaluate(() => (window as any).setOutput(true))
    await expect(page.locator('.music-card-afternoon')).toBeVisible()
    await page.evaluate(() => (window as any).showNewLayout('island'))
    await expect(page.locator('.music-card, .island-layer')).toHaveCount(0)
    await page.evaluate(() => (window as any).showNewLayout())
    await expect(page.locator('.music-card-afternoon')).toBeVisible()
  })
}
