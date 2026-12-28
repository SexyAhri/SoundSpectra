import { test, expect, type Page } from '@playwright/test'

test('application preferences persist and the browser honestly disables native updates', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: '应用设置与更新', exact: true }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('tab', { name: '常规', exact: true })).toHaveAttribute('aria-selected', 'true')
  await expect(dialog.getByRole('switch', { name: '关闭时收起到托盘' })).toBeVisible()
  await dialog.getByRole('tab', { name: '更新', exact: true }).click()
  await expect(dialog.getByText('浏览器中可预览界面，更新需要在桌面客户端进行。')).toBeVisible()
  await expect(dialog.getByRole('button', { name: '检查更新', exact: true })).toBeDisabled()
  await dialog.getByRole('tab', { name: '关于', exact: true }).click()
  await expect(dialog.getByRole('region', { name: '软件版权' })).toContainText('© 2026 SexyAhri')
  await page.screenshot({ path: 'artifacts/application-about-desktop.png' })
  await dialog.getByRole('tab', { name: '更新', exact: true }).click()
  await dialog.getByRole('switch', { name: '顶栏显示更新按钮' }).click()
  await expect(dialog.getByRole('switch', { name: '顶栏显示更新按钮' })).toHaveAttribute('aria-checked', 'false')
  await dialog.getByRole('button', { name: '收起应用设置', exact: true }).click()
  await expect(page.getByRole('button', { name: '检查更新', exact: true })).toHaveCount(0)
  await page.reload()
  await expect(page.getByRole('button', { name: '检查更新', exact: true })).toHaveCount(0)
  await page.getByRole('button', { name: '应用设置与更新', exact: true }).click()
  await dialog.getByRole('tab', { name: '更新', exact: true }).click()
  await expect(dialog.getByRole('switch', { name: '顶栏显示更新按钮' })).toHaveAttribute('aria-checked', 'false')
  await page.screenshot({ path: 'artifacts/application-updates-desktop.png' })
  await dialog.getByRole('tab', { name: '常规', exact: true }).click()
  await page.screenshot({ path: 'artifacts/application-desktop.png' })
})

test('application dialog remains reachable on a small screen', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/')
  await page.getByRole('button', { name: '应用设置与更新', exact: true }).click()
  await page.getByRole('button', { name: '导出诊断', exact: true }).scrollIntoViewIfNeeded()
  await expect(page.getByRole('button', { name: '收起应用设置', exact: true })).toBeVisible()
  const dialog = page.getByRole('dialog')
  const headerTop = (await dialog.locator('header').boundingBox())!.y
  for (const tab of ['常规', '更新', '关于']) {
    await dialog.getByRole('tab', { name: tab, exact: true }).click()
    await expect(dialog.getByRole('tabpanel', { name: tab, exact: true })).toBeVisible()
    expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
    await expect(dialog.getByRole('button', { name: '收起应用设置', exact: true })).toBeInViewport()
  }
  await page.setViewportSize({ width: 390, height: 520 })
  await dialog.getByRole('tab', { name: '更新', exact: true }).click()
  const panel = dialog.getByRole('tabpanel', { name: '更新', exact: true })
  const shortHeaderTop = (await dialog.locator('header').boundingBox())!.y
  await panel.hover()
  await page.mouse.wheel(0, 400)
  await expect.poll(() => panel.evaluate(el => el.scrollTop)).toBeGreaterThan(0)
  expect((await dialog.locator('header').boundingBox())!.y).toBe(shortHeaderTop)
  await expect(dialog.getByRole('button', { name: '收起应用设置', exact: true })).toBeInViewport()
  expect((await dialog.locator('header').boundingBox())!.y).toBeLessThan(headerTop)
  await page.setViewportSize({ width: 390, height: 844 })
  await dialog.getByRole('tab', { name: '常规', exact: true }).click()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.screenshot({ path: 'artifacts/application-mobile.png' })
})

// Only test IPC is mocked. Production hooks, SDK resources and visible controls run unchanged.
async function nativeFixture(page: Page, failure: 'check' | 'download' | 'backup' | 'none', automatic = false, holdDownload = false, automaticInstall = automatic, openUpdates = true) {
  await page.addInitScript(({ failure, automatic, holdDownload, automaticInstall }) => {
    const app = window as unknown as Record<string, any>
    app.isTauri = true
    app.__commands = []
    app.__checks = 0
    app.__closedResources = []
    let checkCount = 0, downloadCount = 0, backupCount = 0
    let settings = { version: 1, enabled: false, color: '#d4c3ff', opacity: 85, sensitivity: 100, decay: 65, reflection: 32, glow: 35, bounds: { x: .12, y: .7, width: .76, height: .22 } }
    let preferences = { closeToTray: true, autoCheckUpdates: automatic, autoInstallUpdates: automaticInstall, showUpdateButton: true }
    app.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
    app.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'settings' }, currentWebview: { label: 'settings' } },
      transformCallback: () => 1,
      unregisterCallback() {},
      invoke: async (command: string, args: any = {}) => {
        app.__commands.push(command)
        switch (command) {
          case 'application_info': return { version: '0.1.0', repository: 'SexyAhri/SoundSpectra', updaterConfigured: true, development: false }
          case 'get_preferences': return preferences
          case 'save_preferences': preferences = args.preferences; return preferences
          case 'get_settings': return settings
          case 'get_desktop_background': return { screen: { x: 0, y: 0, width: 1920, height: 1080 }, virtualScreen: { x: 0, y: 0, width: 1920, height: 1080 }, position: 'fill', color: '#25232c', image: null, revision: 'solid', issue: null }
          case 'update_settings': settings = args.settings; return settings
          case 'get_status': return { state: 'silent', message: '测试音频', processId: 1, editing: false, desktopAttached: false }
          case 'get_audio_sources': return { selection: { mode: 'auto' }, error: null, catalog: [], discovery: { targets: [], warning: null } }
          case 'plugin:autostart|is_enabled': case 'plugin:window|is_maximized': return false
          case 'plugin:event|listen': return 1
          case 'plugin:event|unlisten': case 'plugin:event|emit': return
          case 'plugin:resources|close': app.__closedResources.push(args.rid); return
          case 'plugin:updater|check':
            app.__checks++
            if (app.__checkFailure) throw new Error('重新检查网络不可用')
            if (failure === 'check' && checkCount++ === 0) throw new Error('测试网络不可用')
            if (app.__updateResponse === null) return null
            return { rid: 100 + app.__checks, currentVersion: '0.1.0', version: app.__updateResponse ?? '0.2.0', body: '修复桌面恢复并保留配置。', rawJson: {} }
          case 'plugin:updater|download':
            args.onEvent.onmessage({ event: 'Started', data: { contentLength: 100 } })
            args.onEvent.onmessage({ event: 'Progress', data: { chunkLength: 40 } })
            if (holdDownload) await new Promise<void>(resolve => { app.__releaseDownload = resolve })
            else await new Promise(resolve => setTimeout(resolve, 250))
            if (failure === 'download' && downloadCount++ === 0) throw new Error('测试签名校验失败')
            args.onEvent.onmessage({ event: 'Progress', data: { chunkLength: 60 } })
            args.onEvent.onmessage({ event: 'Finished' })
            return 8
          case 'backup_configuration':
            if (failure === 'backup' && backupCount++ === 0) throw new Error('测试备份磁盘写入失败')
            return 'test-backup'
          case 'plugin:updater|install':
            if (failure === 'none') return
            throw new Error('测试安装启动失败')
          case 'restart_after_update': return
          case 'plugin:opener|open_url': app.__openedUrl = args.url; return
          default: throw new Error(`未声明的测试 IPC: ${command}`)
        }
      },
    }
  }, { failure, automatic, holdDownload, automaticInstall })
  await page.goto('/')
  if (!openUpdates) return
  await page.getByRole('button', { name: '应用设置与更新', exact: true }).click()
  await page.getByRole('dialog').getByRole('tab', { name: '更新', exact: true }).click()
  if (!automatic) await page.getByRole('dialog').getByRole('button', { name: '检查更新', exact: true }).click()
}

test('GitHub toolbar mark opens the source repository directly in browser mode', async ({ page }) => {
  await page.addInitScript(() => { window.open = ((url: string, target: string, features: string) => { (window as any).__github = { url, target, features }; return null }) as typeof window.open })
  await page.goto('/')
  await page.getByRole('button', { name: 'GitHub 代码仓库', exact: true }).click()
  expect(await page.evaluate(() => (window as any).__github)).toEqual({ url: 'https://github.com/SexyAhri/SoundSpectra', target: '_blank', features: 'noopener,noreferrer' })
})

test('automatic updates download, back up, install and restart in order without extra clicks', async ({ page }) => {
  await nativeFixture(page, 'none', true)
  await expect.poll(() => page.evaluate(() => (window as any).__commands.includes('restart_after_update')), { timeout: 15000 }).toBe(true)
  const commands = await page.evaluate(() => (window as any).__commands as string[])
  for (const [first, second] of [['plugin:updater|check', 'plugin:updater|download'], ['plugin:updater|download', 'backup_configuration'], ['backup_configuration', 'plugin:updater|install'], ['plugin:updater|install', 'restart_after_update']]) {
    expect(commands.indexOf(first)).toBeGreaterThanOrEqual(0)
    expect(commands.indexOf(first)).toBeLessThan(commands.indexOf(second))
  }
})

test('automatic installation stops when configuration backup fails', async ({ page }) => {
  await nativeFixture(page, 'backup', true)
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('测试备份磁盘写入失败', { timeout: 15000 })
  const commands = await page.evaluate(() => (window as any).__commands as string[])
  expect(commands).toContain('plugin:updater|download')
  expect(commands).toContain('backup_configuration')
  expect(commands).not.toContain('plugin:updater|install')
  expect(commands).not.toContain('restart_after_update')
})

test('failed update checks can retry without installing anything', async ({ page }) => {
  await nativeFixture(page, 'check')
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('测试网络不可用')
  await page.getByRole('dialog').getByRole('button', { name: '检查更新', exact: true }).click()
  await expect(page.getByRole('button', { name: '下载更新', exact: true })).toBeVisible()
  const commands = await page.evaluate(() => (window as any).__commands as string[])
  expect(commands.filter(c => c === 'plugin:updater|check')).toHaveLength(2)
  expect(commands).not.toContain('plugin:updater|install')
})

test('download errors cannot proceed to installation, retry preserves the update', async ({ page }) => {
  await nativeFixture(page, 'download', false, true)
  await page.getByRole('button', { name: '下载更新', exact: true }).click()
  await expect(page.getByRole('progressbar', { name: '更新下载进度' })).toBeVisible()
  await page.screenshot({ path: 'artifacts/application-update-progress.png' })
  await page.getByRole('dialog').getByRole('tab', { name: '常规', exact: true }).click()
  await page.getByRole('dialog').getByRole('button', { name: '正在下载更新', exact: false }).click()
  await expect(page.getByRole('progressbar', { name: '更新下载进度' })).toBeVisible()
  await page.evaluate(() => (window as any).__releaseDownload())
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('测试签名校验失败')
  await expect(page.getByRole('button', { name: '安装并重启' })).toHaveCount(0)
  await page.getByRole('button', { name: '重试下载' }).click()
  await expect(page.getByRole('progressbar', { name: '更新下载进度' })).toBeVisible()
  await page.evaluate(() => (window as any).__releaseDownload())
  await expect(page.getByRole('button', { name: '安装并重启' })).toBeVisible()
  expect(await page.evaluate(() => (window as any).__commands)).not.toContain('plugin:updater|install')
})

test('configuration backup failure blocks installation and install errors remain retryable', async ({ page }) => {
  await nativeFixture(page, 'backup')
  const alert = page.getByRole('dialog').getByRole('alert')
  await page.getByRole('button', { name: '下载更新', exact: true }).click()
  await page.getByRole('button', { name: '安装并重启' }).click()
  await expect(alert).toContainText('测试备份磁盘写入失败')
  expect(await page.evaluate(() => (window as any).__commands)).not.toContain('plugin:updater|install')
  await page.getByRole('button', { name: '安装并重启' }).click()
  await expect(alert).toContainText('测试安装启动失败')
  const commands = await page.evaluate(() => (window as any).__commands as string[])
  expect(commands.lastIndexOf('backup_configuration')).toBeLessThan(commands.lastIndexOf('plugin:updater|install'))
  expect(commands.lastIndexOf('update_settings')).toBeLessThan(commands.lastIndexOf('backup_configuration'))
})

test('startup checks once, a red dot opens cached results and the check button always requests fresh results', async ({ page }) => {
  await nativeFixture(page, 'none', true, false, false, false)
  const arrow = page.locator('.application-actions').getByRole('button', { name: '检查更新', exact: true })
  await expect(arrow.locator('.update-dot')).toBeVisible()
  await expect.poll(() => page.evaluate(() => (window as any).__checks)).toBe(1)
  expect(await page.evaluate(() => (window as any).__commands)).not.toContain('plugin:updater|download')
  await expect(page.locator('.update-notification')).toHaveCount(0)
  await page.screenshot({ path: 'artifacts/application-update-red-dot.png' })
  await arrow.click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('heading', { name: '新版本 0.2.0', exact: true })).toBeVisible()
  expect(await page.evaluate(() => (window as any).__checks)).toBe(1)
  await dialog.getByRole('button', { name: '收起应用设置' }).click()
  await arrow.click()
  expect(await page.evaluate(() => (window as any).__checks)).toBe(1)
  await page.evaluate(() => { (window as any).__updateResponse = '0.3.0' })
  await dialog.getByRole('button', { name: '检查更新', exact: true }).click()
  await expect(dialog.getByRole('heading', { name: '新版本 0.3.0', exact: true })).toBeVisible()
  expect(await page.evaluate(() => (window as any).__checks)).toBe(2)
  expect(await page.evaluate(() => (window as any).__closedResources)).toContain(101)
  for (const theme of ['light', 'dark']) {
    await page.evaluate(t => { document.documentElement.dataset.theme = t }, theme)
    await page.screenshot({ path: `artifacts/application-update-actions-${theme}.png` })
  }
  await page.setViewportSize({ width: 390, height: 620 })
  await expect(dialog.getByRole('button', { name: '检查更新', exact: true })).toBeInViewport()
  await expect(dialog.getByRole('button', { name: '下载更新', exact: true })).toBeInViewport()
  expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
  await page.screenshot({ path: 'artifacts/application-update-actions-mobile.png' })
})

test('failed fresh checks preserve the known update and a successful current response clears the dot', async ({ page }) => {
  await nativeFixture(page, 'none')
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('button', { name: '下载更新', exact: true })).toBeVisible()
  await page.evaluate(() => { (window as any).__checkFailure = true })
  await dialog.getByRole('button', { name: '检查更新', exact: true }).click()
  await expect(dialog.getByRole('alert')).toContainText('重新检查网络不可用')
  await expect(dialog.getByRole('button', { name: '下载更新', exact: true })).toBeVisible()
  await expect(page.locator('.update-dot')).toHaveCount(1)
  expect(await page.evaluate(() => (window as any).__checks)).toBe(2)
  await page.evaluate(() => { (window as any).__checkFailure = false; (window as any).__updateResponse = null })
  await dialog.getByRole('button', { name: '检查更新', exact: true }).click()
  await expect(dialog.getByRole('heading', { name: '已是最新版本', exact: true })).toBeVisible()
  await expect(page.locator('.update-dot')).toHaveCount(0)
  expect(await page.evaluate(() => (window as any).__checks)).toBe(3)
})

test('checking again after download retains the verified package for installation', async ({ page }) => {
  await nativeFixture(page, 'none')
  const dialog = page.getByRole('dialog')
  await dialog.getByRole('button', { name: '下载更新', exact: true }).click()
  await expect(dialog.getByRole('button', { name: '安装并重启', exact: true })).toBeVisible()
  await dialog.getByRole('button', { name: '检查更新', exact: true }).click()
  await expect(dialog.getByRole('button', { name: '安装并重启', exact: true })).toBeVisible()
  expect(await page.evaluate(() => (window as any).__checks)).toBe(2)
  const closed = await page.evaluate(() => (window as any).__closedResources as number[])
  expect(closed).toContain(102)
  expect(closed).not.toContain(101)
  expect(closed).not.toContain(8)
  await dialog.getByRole('button', { name: '安装并重启', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as any).__commands.includes('restart_after_update'))).toBe(true)
  const commands = await page.evaluate(() => (window as any).__commands as string[])
  expect(commands.filter(c => c === 'plugin:updater|download')).toHaveLength(1)
})
