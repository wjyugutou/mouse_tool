#!/usr/bin/env node
/**
 * 架构与单一数据源守卫脚本：将 AGENTS.md / SKILL.md 中的可检查约束转为自动化检查。
 */
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const errors = []

function walk(dir, exts, out = []) {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name)
    const st = statSync(full)
    if (st.isDirectory()) walk(full, exts, out)
    else if (exts.some((ext) => name.endsWith(ext))) out.push(full)
  }
  return out
}

function stripTsComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, ' ')
    .replace(/(^|[^:\\])\/\/.*$/gm, '$1 ')
}

function rel(p) {
  return relative(root, p).replace(/\\/g, '/')
}

// 1. 读取全部设备 manifest id
const manifestsDir = join(root, 'native', 'manifests')
const deviceIds = readdirSync(manifestsDir)
  .filter((f) => f.endsWith('.json'))
  .map((f) => JSON.parse(readFileSync(join(manifestsDir, f), 'utf8')).id)

if (deviceIds.length === 0) errors.push('native/manifests/ 下没有任何设备清单')

// 2. 前端 TSX/TS 不可硬编码设备 id、不可另起设置存储、不可绕过 store/hub 维护第二份真值
const uiFiles = [join(root, 'App.tsx'), ...walk(join(root, 'src'), ['.ts', '.tsx'])]
for (const file of uiFiles) {
  const r = rel(file)
  const raw = readFileSync(file, 'utf8')
  const code = stripTsComments(raw)

  for (const id of deviceIds) {
    if (code.includes(`"${id}"`) || code.includes(`'${id}'`) || code.includes(`\`${id}\``)) {
      errors.push(`${r}: 禁止在前端硬编码设备 id "${id}"，必须从 Mouse.devices() 获取`)
    }
  }

  for (const banned of ['localStorage', 'sessionStorage', 'tauri-plugin-zustand']) {
    if (code.includes(banned)) {
      errors.push(`${r}: 禁止使用 ${banned} 维护第二份设置或状态缓存`)
    }
  }

  if (/\b(?:from|require\s*\()\s*["'](?:node:)?fs(?:\/promises)?["']/.test(code)) {
    errors.push(`${r}: 禁止在前端引入 fs 另起 JSON 持久化设置或状态，必须统一走 Rust settings.rs`)
  }

  if (r !== 'src/store.ts') {
    for (const method of ['devices', 'settings', 'samples', 'version']) {
      if (new RegExp(`\\bMouse\\.${method}\\s*\\(`).test(code)) {
        errors.push(`${r}: Mouse.${method}() 只能由 src/store.ts 统一拉取快照，禁止在组件内各自缓存状态`)
      }
    }
  }

  if (/\bMouse\.read\s*\(/.test(code) && r !== 'src/Home.tsx') {
    errors.push(`${r}: Mouse.read 只能从 src/Home.tsx 调用，禁止在多处各自发起 HID 读取`)
  }

  if (/\bsetInterval\s*\(/.test(code) && r !== 'App.tsx' && r !== 'src/updater.ts') {
    errors.push(`${r}: 禁止在前端另开 setInterval 轮询（仅 App.tsx 的 pull 与 src/updater.ts 允许使用）`)
  }
}

// 3. Rust 壳层与 settings.rs / lib.rs 的单源约束
function stripRustComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, ' ')
    .replace(/\/\/.*$/gm, ' ')
}

const rustShellFiles = ['lib.rs', 'hub.rs', 'settings.rs', 'tray_icon.rs']
for (const name of rustShellFiles) {
  const full = join(root, 'native', 'src', name)
  const prod = stripRustComments(readFileSync(full, 'utf8').split('\n#[cfg(test)]')[0])
  for (const id of deviceIds) {
    if (prod.includes(`"${id}"`)) {
      errors.push(`native/src/${name}: 壳层生产代码禁止硬编码设备 id "${id}"，必须从 devices 注册表获取`)
    }
  }
}

const settingsRs = readFileSync(join(root, 'native', 'src', 'settings.rs'), 'utf8')
const settingsProd = settingsRs.split('\n#[cfg(test)]')[0]
const settingsStructMatch = settingsProd.match(/pub\(crate\) struct Settings\s*\{([\s\S]*?)\n\}/)
const libRs = readFileSync(join(root, 'native', 'src', 'lib.rs'), 'utf8')
const appSettingsMatch = libRs.match(/pub struct AppSettings\s*\{([\s\S]*?)\n\}/)
const settingsPatchMatch = libRs.match(/pub struct SettingsPatch\s*\{([\s\S]*?)\n\}/)
const updateSettingsMatch = libRs.match(/pub fn update_settings\s*\([\s\S]*?\n    \}/)

if (!settingsStructMatch || !appSettingsMatch || !settingsPatchMatch || !updateSettingsMatch) {
  errors.push('未能解析 Settings / AppSettings / SettingsPatch / update_settings 定义')
} else {
  const rustFields = [...settingsStructMatch[1].matchAll(/pub\s+([a-z_]+)\s*:/g)].map((m) => m[1])
  const jsFields = new Set([...appSettingsMatch[1].matchAll(/pub\s+([a-z_]+)\s*:/g)].map((m) => m[1]))
  const patchFields = new Set([...settingsPatchMatch[1].matchAll(/pub\s+([a-z_]+)\s*:/g)].map((m) => m[1]))
  const updateBody = updateSettingsMatch[0]
  const expectedMapped = {
    selected_by_category: ['selected_mouse', 'selected_keyboard', 'selected_headset'],
    launch_at_login: [], // 由 Mouse.autostartEnabled / Mouse.setAutostart 单独暴露
  }
  const nonPatchFields = new Set(['selected_by_category', 'tray_device_id', 'launch_at_login'])
  for (const field of rustFields) {
    const targets = expectedMapped[field] ?? [field]
    for (const t of targets) {
      if (!jsFields.has(t)) {
        errors.push(`Settings.${field} 未在 native/src/lib.rs 的 AppSettings 中暴露为 ${t}`)
      }
    }
    if (!nonPatchFields.has(field)) {
      if (!patchFields.has(field)) {
        errors.push(`Settings.${field} 未在 native/src/lib.rs 的 SettingsPatch 中暴露`)
      } else if (!new RegExp(`\\b${field}\\b`).test(updateBody)) {
        errors.push(`SettingsPatch.${field} 未在 Mouse::update_settings 中处理`)
      }
    }
  }
}

if (errors.length > 0) {
  console.error('架构不变量检查失败：')
  for (const e of errors) console.error(`  - ${e}`)
  process.exit(1)
}
console.log(`架构不变量检查通过（已校验 ${deviceIds.length} 个设备清单与 ${uiFiles.length} 个前端文件）`)
