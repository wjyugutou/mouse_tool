#!/usr/bin/env node
/**
 * 仓库内的 nsh：`node scripts/nsh.mjs <args>`，等同于执行 `nsh <args>`。
 * nsh 版本只写在 package.json 的 `nshVersion`（CI 也走本脚本）。
 * `.tools/nsh/bin/nsh(.exe)` 不存在，或 `--version` 与 `nshVersion` 不符时，用官方安装脚本装到 `.tools/nsh`。
 * 安装脚本从 GitHub Release 直接取（和 nsh.dev 发的是同一份），跳过 nsh.dev 那一跳；
 * 整个安装限时 `NSH_INSTALL_TIMEOUT_MS`（默认 60s），网络卡住时直接失败，不会无限挂着。
 * 官方脚本没有「不改用户 PATH」的选项：Windows 上装完会把用户 PATH 恢复成安装前的值。
 */
import { spawnSync, spawn } from 'node:child_process'
import { existsSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const isWin = process.platform === 'win32'

const wanted = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')).nshVersion
if (!/^v\d+\.\d+\.\d+$/.test(wanted ?? '')) {
  console.error(`package.json 的 nshVersion 应形如 v0.6.1，现在是 ${wanted}`)
  process.exit(1)
}

/** `nsh 0.6.1 (2f51d86)` → `v0.6.1`；没装或跑不起来返回 null。 */
function installedVersionAt(binPath) {
  if (!existsSync(binPath)) return null
  const r = spawnSync(binPath, ['--version'], { encoding: 'utf8' })
  const m = (r.stdout || '').match(/(\d+\.\d+\.\d+)/)
  return r.status === 0 && m ? `v${m[1]}` : null
}

/** 解析 nsh 安装目录：优先使用仓库内 `.tools/nsh`，在 git worktree 中若主仓库版本匹配则只读复用。 */
function resolveInstallDir() {
  if (process.env.NSH_INSTALL_DIR) return process.env.NSH_INSTALL_DIR
  const localDir = join(root, '.tools', 'nsh')
  const localExe = join(localDir, 'bin', isWin ? 'nsh.exe' : 'nsh')
  if (existsSync(localExe)) return localDir

  const dotGit = join(root, '.git')
  if (existsSync(dotGit) && statSync(dotGit).isFile()) {
    const m = readFileSync(dotGit, 'utf8').match(/^gitdir:\s*(.+)$/m)
    if (m) {
      const gitDir = resolve(root, m[1].trim())
      const commondirFile = join(gitDir, 'commondir')
      const commonGitDir = existsSync(commondirFile)
        ? resolve(gitDir, readFileSync(commondirFile, 'utf8').trim())
        : gitDir
      const mainRoot = dirname(commonGitDir)
      const sharedDir = join(mainRoot, '.tools', 'nsh')
      const sharedExe = join(sharedDir, 'bin', isWin ? 'nsh.exe' : 'nsh')
      if (installedVersionAt(sharedExe) === wanted) return sharedDir
    }
  }
  return localDir
}

const installDir = resolveInstallDir()
const exe = join(installDir, 'bin', isWin ? 'nsh.exe' : 'nsh')

// 官方安装脚本直接取 GitHub Release 上的资产，跳过 nsh.dev 那一跳。
const releaseBase = `https://github.com/longbridge/nsh/releases/download/${wanted}`
// 安装（下载 + 解压）的总时限；网络卡住时到点失败，而不是一直等。
const installTimeoutMs = Number(process.env.NSH_INSTALL_TIMEOUT_MS) || 120_000

function installedVersion() {
  return installedVersionAt(exe)
}

function install() {
  console.error(`[nsh.mjs] 安装 nsh ${wanted} 到 ${installDir}（超时 ${installTimeoutMs / 1000}s）`)
  const env = { ...process.env, NSH_VERSION: wanted, NSH_INSTALL_DIR: installDir }
  // 从 PowerShell 7 里调起时，继承的 PSModulePath 指向 pwsh 的模块，Windows PowerShell 5.1 会找不到 Get-FileHash 等命令。
  if (isWin) delete env.PSModulePath
  const r = isWin
    ? spawnSync(
      'powershell',
      [
        '-NoProfile',
        '-ExecutionPolicy',
        'Bypass',
        '-Command',
        // 官方脚本会把 bin 追加到用户 PATH；这里装完把用户 PATH 恢复原样，只用仓库内的路径。
        "$before = [Environment]::GetEnvironmentVariable('Path', 'User'); " +
        `try { irm ${releaseBase}/install.ps1 | iex } finally { ` +
        "if ([Environment]::GetEnvironmentVariable('Path', 'User') -ne $before) { " +
        "[Environment]::SetEnvironmentVariable('Path', $before, 'User') } }",
      ],
      { stdio: 'inherit', env, timeout: installTimeoutMs, killSignal: 'SIGKILL' },
    )
    : spawnSync('sh', ['-c', `curl -fsSL ${releaseBase}/install.sh | sh`], {
      stdio: 'inherit',
      env,
      timeout: installTimeoutMs,
      killSignal: 'SIGKILL',
    })
  if (r.error?.code === 'ETIMEDOUT') {
    console.error(
      `[nsh.mjs] 安装超时（${installTimeoutMs / 1000}s）：没能从 ${releaseBase} 装好 nsh。\n` +
      '       检查代理是否对 GitHub 生效（HTTP_PROXY / 系统代理），' +
      '或用 NSH_INSTALL_TIMEOUT_MS 放宽后重试。',
    )
    process.exit(1)
  }
  if ((r.status ?? 1) !== 0) {
    console.error('[nsh.mjs] 安装失败')
    process.exit(r.status ?? 1)
  }
  const now = installedVersion()
  if (now !== wanted) {
    console.error(`[nsh.mjs] 安装后版本是 ${now}，应为 ${wanted}`)
    process.exit(1)
  }
}

const have = installedVersion()
if (have !== wanted) {
  if (have) console.error(`[nsh.mjs] .tools/nsh 里是 ${have}，需要 ${wanted}`)
  install()
}

const child = spawn(exe, process.argv.slice(2), { stdio: 'inherit', cwd: process.cwd() })
for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => child.kill(sig))
child.on('error', (e) => {
  console.error(`[nsh.mjs] 无法启动 ${exe}: ${e.message}`)
  process.exit(1)
})
child.on('exit', (code, signal) => process.exit(code ?? (signal ? 1 : 0)))
