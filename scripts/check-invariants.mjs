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

// 2. 前端 TSX/TS 不可硬编码设备 id、不可另起设置存储、不可绕过 hub 轮询 Mouse.read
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

  if (/\bMouse\.read\s*\(/.test(code) && r !== 'src/Home.tsx') {
    errors.push(`${r}: Mouse.read 只能从 src/Home.tsx 调用，禁止在多处各自发起 HID 读取`)
  }

  if (/setInterval\s*\([^)]*Mouse\.read/.test(code)) {
    errors.push(`${r}: 禁止在前端用 setInterval 轮询 Mouse.read，采样周期由 Rust hub 控制`)
  }
}

// 3. Rust settings.rs 与 lib.rs 的单源约束
const settingsRs = readFileSync(join(root, 'native', 'src', 'settings.rs'), 'utf8')
const settingsProd = settingsRs.split('\n#[cfg(test)]')[0]
for (const id of deviceIds) {
  if (settingsProd.includes(`"${id}"`)) {
    errors.push(`native/src/settings.rs: 默认设备不能硬编码 "${id}"，必须用 devices::default_device_id()`)
  }
}

const settingsStructMatch = settingsProd.match(/pub\(crate\) struct Settings\s*\{([\s\S]*?)\n\}/)
const libRs = readFileSync(join(root, 'native', 'src', 'lib.rs'), 'utf8')
const appSettingsMatch = libRs.match(/pub struct AppSettings\s*\{([\s\S]*?)\n\}/)
if (!settingsStructMatch || !appSettingsMatch) {
  errors.push('未能解析 Settings 或 AppSettings 结构体定义')
} else {
  const rustFields = [...settingsStructMatch[1].matchAll(/pub\s+([a-z_]+)\s*:/g)].map((m) => m[1])
  const jsFields = new Set([...appSettingsMatch[1].matchAll(/pub\s+([a-z_]+)\s*:/g)].map((m) => m[1]))
  const expectedMapped = {
    selected_by_category: ['selected_mouse', 'selected_keyboard', 'selected_headset'],
    launch_at_login: [], // 由 Mouse.autostartEnabled / Mouse.setAutostart 单独暴露
  }
  for (const field of rustFields) {
    const targets = expectedMapped[field] ?? [field]
    for (const t of targets) {
      if (!jsFields.has(t)) {
        errors.push(`Settings.${field} 未在 native/src/lib.rs 的 AppSettings 中暴露为 ${t}`)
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
