import { expect, test, type Page } from '@playwright/test'
import { desktopLayout, scenePatch } from '../src/features/preview/desktop-scenes'
import { layout, parseLayout } from '../src/features/preview/scene-library'
import { sceneStatus } from '../src/features/preview/scene-presentation'
import { duplicateRegion, moveLayer, removeRegion, sceneLayers } from '../src/features/preview/scene-layers'
import { SettingsHistory } from '../src/features/settings/settings-history'
import { defaults, normalizeDesktopCard } from '../src/features/spectrum/model'
import { displayBounds } from '../src/features/spectrum/regions'
import { emptyNowPlaying } from '../src/features/desktop-card/use-now-playing'

const card = { enabled: true, variant: 'floating' as const, accentColor: '#83abca', bounds: { x: .06, y: .71, width: .26, height: .14 } }
const initial = { ...structuredClone(defaults), enabled: false, regionVisible: false, desktopCard: card,
  layerOrder: ['effect:primary', 'card', 'lyrics'] }
const island = { ...initial, desktopCard: { ...card, displayMode: 'island' as const } }

test('only island needs a new setting and desktop scenes preserve the mode', () => {
  for (const displayMode of [undefined, null, 'desktop', 'unknown', 5]) {
    expect(normalizeDesktopCard({ ...card, displayMode })).toEqual(card)
  }
  expect(normalizeDesktopCard(island.desktopCard)).toEqual(island.desktopCard)
  expect(sceneStatus(island, false, true)).toBe('灵动岛模式')
  const scene = parseLayout(desktopLayout(island))
  expect(scenePatch(initial, scene).desktopCard).toEqual(island.desktopCard)
  expect(scenePatch(island, desktopLayout(initial)).desktopCard).toEqual(card)
  expect(scenePatch(island, layout(initial))).not.toHaveProperty('desktopCard')
  const history = new SettingsHistory()
  history.record(defaults, initial, false, 1)
  history.record(initial, island, false, 2)
  expect(history.undo(island)?.desktopCard).toEqual(card)
  expect(history.redo(initial)?.desktopCard).toEqual(island.desktopCard)
})

test('the island has no editable scene bounds and preserves the card slot during layer edits', () => {
  expect(displayBounds(initial)).toMatchObject({ x: card.bounds.x, y: card.bounds.y })
  expect(displayBounds(island)).toEqual(initial.bounds)
  expect(sceneLayers(island)).toEqual(['effect:primary', 'lyrics'])
  expect(moveLayer(island, 'card', 'up')).toEqual({})
  const moved = { ...island, ...moveLayer(island, 'lyrics', 'back') }
  expect(moved.layerOrder).toEqual(['lyrics', 'card', 'effect:primary'])
  const copied = { ...moved, ...duplicateRegion(moved, 'primary', 'second') }
  expect(copied.layerOrder).toEqual(['lyrics', 'card', 'effect:primary', 'effect:second'])
  const restored = { ...copied, ...removeRegion(copied, 'second'), desktopCard: card }
  expect(sceneLayers(restored)).toEqual(moved.layerOrder)
})

const saved = (page: Page) => page.evaluate(() => JSON.parse(localStorage.getItem('soundspectra.settings.v1')!).desktopCard)
const mode = (page: Page, name: string) => page.getByRole('group', { name: '显示模式' }).getByRole('button', { name })

test('mode switch survives undo, reload and disabling without losing desktop card choices', async ({ page }) => {
  await page.addInitScript(settings => {
    if (!localStorage.getItem('soundspectra.settings.v1')) localStorage.setItem('soundspectra.settings.v1', JSON.stringify(settings))
  }, initial)
  await page.goto('/#card')
  await expect(page.getByText('已保存到此浏览器')).toBeVisible()
  await expect(page.locator('.studio-shell')).not.toHaveAttribute('inert', '')
  const oldCard = page.getByTestId('music-card-layer')
  await expect(oldCard.locator('.music-card-floating')).toBeVisible()
  await expect(mode(page, '桌面卡片')).toHaveAttribute('aria-pressed', 'true')
  await mode(page, '灵动岛').focus()
  await expect(mode(page, '灵动岛')).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(mode(page, '灵动岛')).toHaveAttribute('aria-pressed', 'true')
  await expect.poll(() => saved(page)).toEqual(island.desktopCard)
  await expect(oldCard).toHaveCount(0)
  await expect(page.locator('.island-layer')).toHaveCount(0)
  await expect(page.locator('.island-inspector')).toContainText('等待曲目')
  await expect(page.locator('.card-controls')).not.toContainText(/卡片样式|配色|位置/)
  await page.getByRole('button', { name: '撤销编辑' }).click()
  await expect(oldCard.locator('.music-card-floating')).toBeVisible()
  await page.getByRole('button', { name: '重做编辑' }).click()
  await expect(mode(page, '灵动岛')).toHaveAttribute('aria-pressed', 'true')
  await expect.poll(() => saved(page)).toEqual(island.desktopCard)
  await page.reload()
  await expect(mode(page, '灵动岛')).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: '布置', exact: true }).click()
  await page.locator('.preview-object-list summary').click()
  await expect(page.getByRole('group', { name: '桌面对象列表' })).not.toContainText('音乐卡片')
  await page.locator('.preview-object-list summary').click()
  await page.getByRole('button', { name: '完成布置', exact: true }).click()
  const toggle = page.getByRole('switch', { name: '显示桌面音乐卡片' })
  await toggle.click()
  await expect(page.locator('.island-inspector')).toContainText('已关闭')
  await expect.poll(() => saved(page)).toEqual({ ...island.desktopCard, enabled: false })
  await toggle.click()
  await mode(page, '桌面卡片').click()
  await expect(oldCard.locator('.music-card-floating')).toBeVisible()
  await expect.poll(() => saved(page)).toEqual(card)
})

// Exercise the real settings host and polling hook with an in-page IPC stub.
async function workspace(page: Page, mac = false) {
  await page.addInitScript(({ settings, info, mac }) => {
    const app = window as any
    Object.defineProperty(navigator, 'userAgent', { value: mac ? 'Macintosh' : 'Windows NT 10.0' })
    app.isTauri = true
    app.track = info
    app.mediaCommands = []
    app.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
    app.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'settings' }, currentWebview: { label: 'settings' } },
      transformCallback: () => 1, unregisterCallback() {},
      invoke: async (command: string, args: any) => {
        switch (command) {
          case 'get_settings': return settings
          case 'update_settings': return args.settings
          case 'get_now_playing': return { ...app.track, updated: app.fixedTime ?? Date.now() }
          case 'control_card_media': app.mediaCommands.push(args); return
          case 'get_status': return { state: 'listening', sourceName: info.source, processId: info.processId, editing: false, desktopAttached: true }
          case 'get_audio_sources': return { selection: { mode: 'auto' }, error: null, catalog: [], discovery: { targets: [], warning: null } }
          case 'get_desktop_background': return { screen: { x: 0, y: 0, width: 1920, height: 1080 }, virtualScreen: { x: 0, y: 0, width: 1920, height: 1080 }, position: 'fill', color: '#25232c', image: null, revision: 'solid', issue: null }
          case 'application_info': return { version: '0.1.0', repository: '', updaterConfigured: false, development: true }
          case 'get_preferences': return { closeToTray: true, autoCheckUpdates: false, showUpdateButton: true }
          case 'plugin:event|listen': return 1
          case 'plugin:autostart|is_enabled': case 'plugin:window|is_maximized': return false
          case 'plugin:event|unlisten': case 'plugin:event|emit': case 'sync_scene_shortcuts': return
          default: throw new Error(`Unexpected fixture IPC: ${command}`)
        }
      },
    }
  }, { mac, settings: { ...island, enabled: true }, info: { ...emptyNowPlaying, title: '沿着海岸慢慢走，直到这一首歌唱完',
    artist: '示例歌手 · 一段用于检查宽度的副标题', playing: true, source: '示例播放器', processId: 13,
    sessionId: 'source:sample', trackId: '1:track-a', playbackAvailable: true,
    controls: { previous: false, play: true, pause: true, next: true } } })
  await page.goto('/#card')
  await expect(page.locator('.studio-shell')).not.toHaveAttribute('inert', '')
  await expect(page.getByText(/Unexpected fixture IPC|托盘收藏更新失败/)).toHaveCount(0)
}

test('the macOS host keeps rendering the desktop card when opening portable settings', async ({ page }) => {
  await workspace(page, true)
  await expect(page.getByTestId('music-card-layer').locator('.music-card-floating')).toBeVisible()
  await expect(page.locator('.island-layer, .card-display-mode')).toHaveCount(0)
})

test('only settled islands wait for hover and both directions reverse from the visible frame', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await workspace(page)
  const layer = page.locator('.island-layer')
  const box = (await layer.boundingBox())!
  const enter = () => page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
  const leave = () => page.mouse.move(0, 0)
  const now = Date.now()
  await page.clock.install({ time: now })
  await page.clock.pauseAt(now + 500)
  // The JS clock controls dwell timers. Pause the actual CSS transitions
  // separately so a slow software renderer cannot skip the reversal frame.
  await layer.evaluate(node => {
    new MutationObserver(() => {
      for (const animation of node.getAnimations()) {
        animation.pause()
        animation.currentTime = 0
      }
    }).observe(node, { attributes: true, attributeFilter: ['data-expanded'] })
  })
  const sample = (fraction: number) => layer.evaluate((node, fraction) => {
    const [animation] = node.getAnimations()
    const duration = Number(animation.effect!.getTiming().duration)
    animation.currentTime = duration * fraction
    const width = (element: Element) => parseFloat(getComputedStyle(element).width)
    return { duration, width: width(node), art: width(node.querySelector('.island-cover')!) }
  }, fraction)
  const finish = () => layer.evaluate(node => node.getAnimations().forEach(animation => animation.finish()))
  const idle = () => expect.poll(() => layer.evaluate(node => node.getAnimations().length)).toBe(0)

  await enter()
  await page.clock.fastForward(99)
  await expect(layer).toHaveAttribute('data-expanded', 'false')
  await leave()
  await page.clock.fastForward(100)
  await idle()
  await enter()
  await page.clock.fastForward(100)
  await expect(layer).toHaveAttribute('data-expanded', 'true')
  const opening = await sample(.5)
  expect(opening.duration).toBeCloseTo(210)
  expect(opening.width).toBeCloseTo(290, 0)
  expect(opening.art).toBeCloseTo(52, 0)
  await leave()
  await expect(layer).toHaveAttribute('data-expanded', 'false')
  expect((await sample(0)).width).toBeCloseTo(opening.width, 0)
  const closing = await sample(.5)
  expect(closing.duration).toBeLessThan(180)
  expect(closing.width).toBeLessThan(opening.width)
  expect(closing.width).toBeGreaterThan(220)
  await enter()
  await expect(layer).toHaveAttribute('data-expanded', 'true')
  expect((await sample(0)).width).toBeCloseTo(closing.width, 0)
  await finish()
  await idle()
  await expect(layer).toHaveCSS('width', '360px')
  await leave()
  await page.clock.fastForward(119)
  await expect(layer).toHaveAttribute('data-expanded', 'true')
  await enter()
  await page.clock.fastForward(150)
  await idle()
  await leave()
  await page.clock.fastForward(120)
  await expect(layer).toHaveAttribute('data-expanded', 'false')
  expect((await sample(.5)).duration).toBeCloseTo(180)
  await finish()
  await idle()
  await expect(layer).toHaveCSS('width', '220px')
})

test('reduced motion and keyboard focus prevent stray hover transitions', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await workspace(page)
  const layer = page.locator('.island-layer')
  const summary = layer.locator('.island-summary')
  await summary.press('Enter')
  await expect(layer).toHaveCSS('width', '360px')
  expect(await layer.evaluate(node => node.getAnimations().length)).toBe(0)
  await page.keyboard.press('Tab')
  const pause = layer.getByRole('button', { name: '暂停' })
  await expect(pause).toBeFocused()
  await page.clock.install()
  await summary.hover()
  await page.mouse.move(0, 0)
  await page.clock.runFor(300)
  await expect(pause).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(summary).toBeFocused()
  await expect(layer).toHaveCSS('width', '220px')
  await expect(layer.getByRole('button', { name: '暂停' })).toHaveCount(0)
})

test('the island follows the selected session and dismisses missing or expired observations', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 940 })
  await workspace(page)
  const layer = page.locator('.island-layer')
  const inspector = page.locator('.island-inspector')
  const summary = layer.locator('.island-summary')
  await expect(layer).toHaveAttribute('data-expanded', 'false')
  await expect(layer).toHaveCSS('width', '220px')
  await expect(layer).toHaveCSS('height', '36px')
  await expect(page.getByTestId('music-card-layer')).toHaveCount(0)
  const screen = (await page.locator('.desktop-preview').boundingBox())!
  const box = (await layer.boundingBox())!
  expect(Math.abs((box.x + box.width / 2) - (screen.x + screen.width / 2))).toBeLessThan(1)
  expect(Math.abs(box.y - screen.y - 8 * box.width / 220)).toBeLessThan(2)
  await page.screenshot({ path: 'artifacts/island-ui/compact.png' })
  await summary.hover()
  await expect(layer).toHaveCSS('width', '360px')
  await expect(layer).toHaveCSS('height', '112px')
  await expect(layer.getByRole('button', { name: '上一首' })).toBeDisabled()
  await page.screenshot({ path: 'artifacts/island-ui/expanded.png' })
  await page.mouse.move(0, 0)
  await expect(layer).toHaveAttribute('data-expanded', 'false')
  await summary.press('Enter')
  await layer.getByRole('button', { name: '暂停' }).press('Escape')
  await expect(summary).toBeFocused()
  await expect(layer).toHaveAttribute('data-expanded', 'false')
  await inspector.getByRole('button', { name: '暂停' }).click()
  expect(await page.evaluate(() => (window as any).mediaCommands)).toEqual([
    { action: 'pause', sessionId: 'source:sample', trackId: '1:track-a' },
  ])
  await page.getByRole('switch', { name: '模拟预览' }).click()
  await expect(inspector.locator('.mc-control:enabled')).toHaveCount(0)
  await page.getByRole('switch', { name: '模拟预览' }).click()
  await expect(inspector.getByRole('button', { name: '暂停' })).toBeEnabled()
  await page.evaluate(() => Object.assign((window as any).track, { playing: false, sessionId: '' }))
  await expect(inspector.getByRole('button', { name: '播放', exact: true })).toBeDisabled()
  await expect(layer).toBeVisible()
  await page.evaluate(() => { (window as any).track.issue = '音源不可用' })
  await expect(layer).toHaveCount(0)
  await expect(inspector).toContainText('音源不可用')
  await page.evaluate(() => Object.assign((window as any).track, { issue: null, title: '新曲目' }))
  await expect(layer).toContainText('新曲目')
  await page.evaluate(() => { (window as any).fixedTime = Date.now() - 2500 })
  await expect(layer).toHaveCount(0)
  await expect(inspector).toContainText('等待曲目')
  expect(await page.evaluate(() => (window as any).mediaCommands)).toHaveLength(1)
})

for (const viewport of [{ width: 1000, height: 620 }, { width: 390, height: 844 }]) {
  test(`long song and controls fit the inspector at ${viewport.width}px`, async ({ page }) => {
    await page.setViewportSize(viewport)
    await workspace(page)
    const surface = page.locator('.island-inspector .island-surface')
    await expect(surface).toBeVisible()
    const status = (await page.locator('.save-status').boundingBox())!
    const header = (await page.locator('.topbar').boundingBox())!
    expect(status.height).toBeLessThan(25)
    expect(status.y).toBeGreaterThanOrEqual(header.y)
    expect(status.y + status.height).toBeLessThanOrEqual(header.y + header.height)
    await expect(page.locator('.island-layer')).toBeInViewport({ ratio: .95 })
    await page.screenshot({ path: `artifacts/island-ui/window-${viewport.width}.png` })
    await surface.scrollIntoViewIfNeeded()
    if (viewport.width < 760) await page.screenshot({ path: 'artifacts/island-ui/inspector-390.png' })
    expect(await surface.evaluate(element => {
      const outer = element.getBoundingClientRect()
      const buttons = [...element.querySelectorAll('button')]
      return outer.x >= 0 && outer.right <= window.innerWidth && buttons.length === 3 &&
        buttons.every(button => {
          const rect = button.getBoundingClientRect()
          return rect.left >= outer.left && rect.right <= outer.right && rect.bottom <= outer.bottom
        })
    })).toBe(true)
  })
}
