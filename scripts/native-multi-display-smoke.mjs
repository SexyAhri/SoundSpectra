// Run against a custom-protocol debug build with identifier com.soundspectra.multi-display-regression.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { chromium, expect } from '@playwright/test'

assert.equal(process.platform, 'win32')
assert.ok(process.argv[2], 'Pass the isolated Windows debug executable')
const config = join(process.env.APPDATA, 'com.soundspectra.multi-display-regression')
const port = Number(process.env.MULTI_DISPLAY_TEST_PORT ?? 9256)
const endpoint = `http://127.0.0.1:${port}`
const reachable = () => fetch(`${endpoint}/json/version`).then(result => result.ok, () => false)
assert.equal(await reachable(), false, 'The test debug port is already in use')
mkdirSync(config, { recursive: true })
writeFileSync(join(config, 'audio-source.json'), JSON.stringify({ mode: 'player', id: 'qqmusic' }))

const child = spawn(resolve(process.argv[2]), ['--autostart'], {
  windowsHide: true,
  env: {
    ...process.env,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    WEBVIEW2_USER_DATA_FOLDER: resolve('artifacts/multi-display-regression/webview'),
  },
  stdio: 'ignore',
})
const timeout = 25000
const liveLyrics = process.env.MULTI_DISPLAY_LIVE_LYRICS === '1'
let browser, settingsPage
const invoke = (page, command, args = {}) => page.evaluate(({ command, args }) =>
  window.__TAURI_INTERNALS__.invoke(command, args), { command, args })
const pages = () => browser.contexts().flatMap(context => context.pages())
  .filter(page => page.url().startsWith('http://tauri.localhost'))
const query = page => new URL(page.url()).searchParams
const pagesFor = type => pages().filter(page => query(page).get('window') === type)
const labelOf = page => page.evaluate(() => window.__TAURI_INTERNALS__.metadata.currentWindow.label)

function coverScreen([left, top, right, bottom]) {
  const script = `
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Windows.Forms;
public class OcclusionCover : Form {
    [DllImport("user32.dll")]
    public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams {
        get { var value = base.CreateParams; value.ExStyle |= 0x08000000; return value; }
    }
}
'@
    [void][OcclusionCover]::SetThreadDpiAwarenessContext([IntPtr](-4))
    $window = [OcclusionCover]::new()
    $window.FormBorderStyle = 'None'
    $window.StartPosition = 'Manual'
    $window.Bounds = [System.Drawing.Rectangle]::new(${left}, ${top}, ${right - left}, ${bottom - top})
    $window.TopMost = $true
    $window.ShowInTaskbar = $false
    [System.Windows.Forms.Application]::Run($window)
  `
  return spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand',
    Buffer.from(script, 'utf16le').toString('base64')], {
    windowsHide: true, stdio: ['ignore', 'ignore', 'inherit'],
  })
}

try {
  await expect.poll(reachable, { timeout }).toBe(true)
  browser = await chromium.connectOverCDP(endpoint)
  await expect.poll(() => pages().some(page => !query(page).has('window')), { timeout }).toBe(true)
  settingsPage = pages().find(page => !query(page).has('window'))
  const call = (command, args) => invoke(settingsPage, command, args)
  const backup = await call('backup_configuration')
  assert.ok(resolve(backup).startsWith(`${resolve(config)}\\`), 'Refusing to change non-isolated settings')
  const screens = await settingsPage.evaluate(async () => {
    const monitors = await window.__TAURI_INTERNALS__.invoke('plugin:window|available_monitors')
    return monitors.map(({ position, size }) => [position.x, position.y, position.x + size.width, position.y + size.height])
  })
  assert.ok(screens.length >= 2, 'Connect multiple extended displays before running this check')

  const rail = await call('rail_get')
  const group = rail.settings.groups[0]
  const note = '多屏挂件回归'
  if (!group.items.some(item => item.text === note)) {
    await call('rail_change', { change: { type: 'addNote', groupId: group.id, text: note } })
  }
  await call('rail_change', { change: { type: 'enable', enabled: true } })
  await expect.poll(() => pagesFor('rail').filter(page => query(page).get('group') === group.id).length, { timeout }).toBe(screens.length)
  const rails = pagesFor('rail').filter(page => query(page).get('group') === group.id)
  for (const page of rails) await expect(page.getByText(note, { exact: true })).toBeVisible({ timeout })
  const mirror = (await Promise.all(rails.map(async page => [await labelOf(page), page])))
    .find(([label]) => label.includes(':'))
  const railDiagnostics = await call('debug_rail_drop_state')
  const target = railDiagnostics.find(({ label }) => label === mirror[0])
  assert.equal(target.layoutHealthy, true)
  await invoke(mirror[1], 'rail_popup', {
    open: true,
    request: { token: 'display-smoke', mode: 'more', itemId: null, left: 40, top: 80, width: 320 },
  })
  const popupLabel = mirror[0].replace('rail-', 'rail-popup-')
  await expect.poll(async () => (await call('debug_rail_drop_state'))
    .find(({ label }) => label === popupLabel)?.windows[0].visible, { timeout }).toBe(true)
  const diagnostics = await call('debug_rail_drop_state')
  const popup = diagnostics.find(({ label }) => label === popupLabel)
  const [x, y] = target.windows[0].rect
  const screen = screens.find(([left, top, right, bottom]) => x >= left && x < right && y >= top && y < bottom)
  const [left, top, right, bottom] = popup.windows[0].rect
  assert.ok(left >= screen[0] && top >= screen[1] && right <= screen[2] && bottom <= screen[3])
  const openPopups = await Promise.all(pagesFor('rail-popup').map(async page => [await labelOf(page), page]))
  const popupPage = openPopups.find(([label]) => label === popupLabel)[1]
  const sharedGroup = (await call('rail_get')).settings.groups.find(({ id }) => id === group.id)
  await invoke(popupPage, 'rail_popup_select', { itemId: sharedGroup.items.find(item => item.text === note).id })

  const original = await call('get_settings')
  const settings = await call('update_settings', { settings: {
    ...original, enabled: true, regionVisible: true, regions: [],
    bounds: { x: 0, y: 0, width: 1, height: 1 }, quality: 'eco',
    desktopCard: { ...original.desktopCard, enabled: true },
    lyrics: { ...original.lyrics, enabled: true },
  } })
  await expect.poll(() => pagesFor('overlay').length, { timeout }).toBe(screens.length)
  await expect.poll(() => pagesFor('card-controls').length, { timeout }).toBe(screens.length)
  const overlays = pagesFor('overlay')
  const labels = await Promise.all(overlays.map(labelOf))
  const desktopStates = () => Promise.all(labels.map(windowLabel => call('debug_desktop_state', { windowLabel })))
  for (const overlay of overlays) {
    await expect(overlay.locator('.desktop-region canvas')).toHaveCount(1, { timeout })
    await expect(overlay.getByTestId('music-card-layer')).toBeVisible({ timeout })
    assert.equal(typeof (await invoke(overlay, 'get_now_playing')).title, 'string')
    assert.ok(Array.isArray((await invoke(overlay, 'get_current_lyrics', { refresh: false })).lines))
  }
  for (const controls of pagesFor('card-controls')) {
    assert.equal(typeof (await invoke(controls, 'get_now_playing')).title, 'string')
  }
  if (liveLyrics) {
    await expect.poll(async () => {
      const media = await Promise.all(overlays.map(overlay => invoke(overlay, 'get_now_playing')))
      return media.every(track => track.title && track.trackId && track.timelineAvailable && track.trackId === media[0].trackId)
    }, { timeout, message: 'Both screens should observe the same live QQ Music track and timeline' }).toBe(true)
    await Promise.all(overlays.map(overlay => expect(overlay.getByTestId('lyric-layer'))
      .toBeVisible({ timeout })))
  }
  const desktop = await desktopStates()
  assert.ok(desktop.every(window => window.attached && window.visible && window.transparent))
  assert.deepEqual(desktop.map(window => window.rect.join(',')).sort(), screens.map(rect => rect.join(',')).sort())
  const audio = (first, rms) => settingsPage.evaluate(async ({ first, rms }) => {
    for (let sequence = first; sequence < first + 100; sequence++) {
      await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'music-analysis', payload: {
        sourceRevision: 1000, streamId: 1, sequence, samplePosition: sequence * 1024, sampleRate: 48000,
        rms, bands: Array(6).fill(0.25), spectrum: Array(48).fill(0.25), skin: Array(256).fill(48),
      } })
      await new Promise(resolve => setTimeout(resolve, 21))
    }
  }, { first, rms })
  const canvases = overlays.map(overlay => overlay.locator('.desktop-region canvas'))
  await Promise.all([audio(1, 0.12), ...canvases.map(canvas =>
    expect(canvas).toHaveAttribute('data-rms', '0.1200', { timeout }))])

  const coveredIndex = labels.findIndex(label => label.includes(':'))
  const uncoveredCanvases = canvases.filter((_, index) => index !== coveredIndex)
  const readOcclusion = () => Promise.all(overlays.map(async overlay =>
    (await invoke(overlay, 'get_desktop_occlusion')).occluded))
  const cover = coverScreen(desktop[coveredIndex].rect)
  try {
    await once(cover, 'spawn')
    await expect.poll(readOcclusion, { timeout }).toEqual(labels.map((_, index) => index === coveredIndex))
    await expect(canvases[coveredIndex]).toHaveAttribute('data-occluded', 'true', { timeout })
    const coveredFrames = await canvases[coveredIndex].getAttribute('data-frames')
    const uncoveredFrames = await Promise.all(uncoveredCanvases.map(canvas => canvas.getAttribute('data-frames').then(Number)))
    await Promise.all([audio(101, 0.18), ...uncoveredCanvases.map(async (canvas, index) => {
      await expect(canvas).toHaveAttribute('data-occluded', 'false', { timeout })
      await expect(canvas).toHaveAttribute('data-rms', '0.1800', { timeout })
      await expect.poll(() => canvas.getAttribute('data-frames').then(Number), { timeout }).toBeGreaterThan(uncoveredFrames[index])
    })])
    assert.equal(await canvases[coveredIndex].getAttribute('data-frames'), coveredFrames)
  } finally {
    if (cover.pid && cover.exitCode === null && cover.signalCode === null) {
      const exited = once(cover, 'exit')
      cover.kill()
      await exited
    }
  }
  await expect.poll(readOcclusion, { timeout }).toEqual(labels.map(() => false))
  await Promise.all([audio(201, 0.24), ...canvases.map(async canvas => {
    await expect(canvas).toHaveAttribute('data-occluded', 'false', { timeout })
    await expect(canvas).toHaveAttribute('data-rms', '0.2400', { timeout })
  })])
  await call('update_settings', { settings: { ...settings, enabled: false } })
  assert.ok((await desktopStates()).every(window => !window.visible))
  await call('update_settings', { settings })
  await expect.poll(async () => (await desktopStates()).every(window => window.attached && window.visible), { timeout }).toBe(true)
  await call('rail_change', { change: { type: 'enable', enabled: false } })
  await expect.poll(async () => (await call('debug_rail_drop_state')).filter(result => result.label.startsWith('rail-'))
    .every(result => !result.windows[0].visible), { timeout }).toBe(true)
  console.log(JSON.stringify({
    screens, overlays: labels, railPopup: popupLabel,
    mediaReadableOnBoth: true, liveLyrics, syntheticAudioReachedBoth: true,
    occlusionScopedTo: labels[coveredIndex], desktopToggleRecovered: true,
  }, null, 2))
} finally {
  if (child.exitCode === null && child.signalCode === null) {
    const exited = new Promise(resolve => child.once('exit', resolve))
    const timer = setTimeout(() => child.kill(), 5000)
    if (settingsPage) void invoke(settingsPage, 'quit_application').catch(() => {})
    await exited
    clearTimeout(timer)
  }
  if (browser) await browser.close()
}
