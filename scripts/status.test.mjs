/**
 * `src/utils/status.ts` 电量状态映射与展示文案的回归测试。
 *
 * 重点覆盖容易被误改的状态优先级（充电中未知电量、已连接但不支持的型号、
 * 断连优先于空电量）以及电量百分比截断与提示横幅显示条件。
 */
import assert from 'node:assert/strict'
import test from 'node:test'
import {
  hintText,
  levelFromInfo,
  modelUncertainText,
  percentNumber,
  percentText,
  statusText,
} from '../src/utils/status.ts'

// 构造最小合法的设备采样快照，默认模拟已连接但电量未知的场景。
function sample(overrides = {}) {
  return {
    deviceId: 'qianxingzhe-s9-pro',
    percent: null,
    charging: null,
    connected: true,
    device: 'S9 Pro',
    detail: 'ok',
    unsupported: false,
    modelUncertain: false,
    atMs: 1_700_000_000_000,
    ...overrides,
  }
}

// 充电中但设备只返回哨兵值（percent 为 null）时，必须判定为充电状态，不能退化成未知/空电量。
test('charging with null percent must resolve to charging, never unknown', () => {
  const s = sample({ charging: true, percent: null })
  assert.equal(levelFromInfo(s), 'charging')
  assert.equal(statusText(s, false, null), '充电中')
  assert.match(hintText(s, false, null, true), /正在充电/)
})

// 同 VID 接收器已连接但属于暂不支持的具体型号时，必须直报「不支持」而非提示「设备未连接」。
test('unsupported connected device must not be reported as disconnected', () => {
  const s = sample({ connected: true, unsupported: true, detail: '仅支持 S9 Pro' })
  assert.equal(levelFromInfo(s), 'unsupported')
  assert.equal(statusText(s, false, null), '该型号暂不支持')
  assert.equal(hintText(s, false, null, true), '仅支持 S9 Pro')
})

// 只要设备未连接，无论 percent 是否为 null，均优先显示「设备未连接」。
test('disconnected takes precedence over null percent', () => {
  const s = sample({ connected: false, percent: null })
  assert.equal(levelFromInfo(s), 'empty')
  assert.equal(statusText(s, false, null), '设备未连接')
})

// 验证 low/mid/high 电量档位阈值、超界百分比截断（<=100）及断连时的 `--` 占位。
test('battery percent thresholds and clamping', () => {
  assert.equal(levelFromInfo(sample({ percent: 15 })), 'low')
  assert.equal(levelFromInfo(sample({ percent: 16 })), 'mid')
  assert.equal(levelFromInfo(sample({ percent: 40 })), 'mid')
  assert.equal(levelFromInfo(sample({ percent: 41 })), 'high')
  assert.equal(percentNumber(sample({ percent: 120 })), 100)
  assert.equal(percentText(sample({ percent: 56 })), '56%')
  assert.equal(percentText(sample({ connected: false, percent: 56 })), '--')
})

// 仅在设备已连接且型号存疑时展示降级提示横幅，断连时不显示以免干扰。
test('modelUncertain banner only shows when connected and uncertain', () => {
  assert.equal(modelUncertainText(sample({ modelUncertain: true })), '型号按 S9 系列处理')
  assert.equal(modelUncertainText(sample({ connected: false, modelUncertain: true })), null)
})

// 回归守卫：levelFromInfo / statusText / hintText 对 unsupported 的优先级必须完全一致。
test('unsupported priority is consistent across levelFromInfo, statusText, and hintText', () => {
  const s = sample({ connected: false, unsupported: true, detail: '仅支持已适配型号' })
  assert.equal(levelFromInfo(s), 'unsupported')
  assert.equal(statusText(s, false, null), '该型号暂不支持')
  assert.equal(hintText(s, false, null, true), '仅支持已适配型号')
})

// 回归守卫：充电中即使电量处于低电量区间，也必须优先判定为充电状态而非低电量。
test('charging takes precedence over low battery percentage', () => {
  const s = sample({ connected: true, charging: true, percent: 5 })
  assert.equal(levelFromInfo(s), 'charging')
  assert.equal(statusText(s, false, null), '充电中')
  assert.match(hintText(s, false, null, true), /正在充电/)
})
