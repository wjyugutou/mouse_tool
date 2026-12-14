# Agent notes

When implementing features or adding devices, read and follow `.agents/skills/develop/SKILL.md`.

Human-facing handbook: `docs/plugin-development.md`.

# 电量 / 设置：单一数据源

Rust（`yugutou/native` 的 `Mouse`）是电量、设备和设置的唯一所有者。TSX 只存快照，禁止维护会漂移的第二份权威拷贝。

## 设置（Settings）

- **权威源**：`native/src/settings.rs`，落盘 `%APPDATA%\com.wwwj.mousetool\nsh\settings.json`。禁止另起 JSON / 注册表 / localStorage 存同一套设置。
- TSX 只通过 `Mouse.settings()` 读、`Mouse.updateSettings()` / `Mouse.selectDevice()` 写，写完由 `store.ts` 的 `pull()` 取回快照。
- 新增设置字段：Rust `Settings`、默认值、`SettingsPatch` 与 TSX 用到的地方对齐，默认值只在 Rust 定义。

## 电量（Battery）

- **权威源**：`native/src/hub.rs`。同一设备的 HID 读取只走 hub；合并并发、缓存、设备世代都在 hub 内完成。
- 有效采样写进 hub 快照并递增 `Mouse.version()`；TSX `pull()` 看到版本变了才重取 `Mouse.samples()`，托盘图标 / 提示也从同一快照生成（`Mouse.trayIcon()` / `Mouse.trayTooltip()`）。
- 手动刷新：`Mouse.read(id, true)`，仍回写 hub。

**禁止**：

- TSX 自己算 / 缓存「真值」却不与 hub 同步。
- 托盘与主窗口对同一设备各读一遍 HID。
- 再引入第二个电量 store / 全局变量与 hub 并行权威。

## 检查清单

- [ ] 设置字段是否只在 Rust `settings.rs` 持久化？
- [ ] 电量展示是否只来自 `Mouse.samples()` 快照？
- [ ] 是否避免了第二份会独立变旧的持久化或轮询？
