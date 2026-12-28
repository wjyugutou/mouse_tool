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

test('charging with null percent must resolve to charging, never unknown', () => {
  const s = sample({ charging: true, percent: null })
  assert.equal(levelFromInfo(s), 'charging')
  assert.equal(statusText(s, false, null), '充电中')
  assert.match(hintText(s, false, null, true), /正在充电/)
})

test('unsupported connected device must not be reported as disconnected', () => {
  const s = sample({ connected: true, unsupported: true, detail: '仅支持 S9 Pro' })
  assert.equal(levelFromInfo(s), 'unsupported')
  assert.equal(statusText(s, false, null), '该型号暂不支持')
  assert.equal(hintText(s, false, null, true), '仅支持 S9 Pro')
})

test('disconnected takes precedence over null percent', () => {
  const s = sample({ connected: false, percent: null })
  assert.equal(levelFromInfo(s), 'empty')
  assert.equal(statusText(s, false, null), '设备未连接')
})

test('battery percent thresholds and clamping', () => {
  assert.equal(levelFromInfo(sample({ percent: 15 })), 'low')
  assert.equal(levelFromInfo(sample({ percent: 16 })), 'mid')
  assert.equal(levelFromInfo(sample({ percent: 40 })), 'mid')
  assert.equal(levelFromInfo(sample({ percent: 41 })), 'high')
  assert.equal(percentNumber(sample({ percent: 120 })), 100)
  assert.equal(percentText(sample({ percent: 56 })), '56%')
  assert.equal(percentText(sample({ connected: false, percent: 56 })), '--')
})

test('modelUncertain banner only shows when connected and uncertain', () => {
  assert.equal(modelUncertainText(sample({ modelUncertain: true })), '型号按 S9 系列处理')
  assert.equal(modelUncertainText(sample({ connected: false, modelUncertain: true })), null)
})
