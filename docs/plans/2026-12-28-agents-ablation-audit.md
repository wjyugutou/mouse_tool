# AGENTS.md / Skills 盲法消融审计：盘点、规则代码化与消融实验方案

## 1. 全量文档与规则盘点

排除构建产物与第三方依赖目录（`node_modules`、`target`、`.nsh`）后，仓库内所有非结构化文本清单如下（按字节大小精确统计）：

| 文件 | 字节数 | 性质 | 处置分类汇总 |
| --- | ---: | --- | --- |
| `AGENTS.md` | 1,723 B | 根目录智能体指令 | 多数重复类型/API 或可自动化检查；仅少量架构意图待消融验证 |
| `.agents/skills/develop/SKILL.md` | 3,323 B | `develop` 技能 | 规则与步骤绝大部分可由类型与测试强制；仅硬件物理风险警告待验证 |
| `docs/plugin-development.md` | 11,520 B | 面向人类的开发手册 | 与 `SKILL.md` 及各设备 `//!` 注释高度重复；仅留人类排障参考或待裁剪 |
| `README.md` | 11,535 B | 项目介绍与发版说明 | 面向人类读者，已注册设备表与代码重复（建议消融中不作为智能体上下文） |
| `todoList.md` | 23,781 B | 迁移对比与历史待办 | 严重过期（记录停留在 `v4.3.0`，当前为 `v6.0.0`；引用不存在截图路径），建议移除或归档 |
| `docs/release-notes.override.md` | 157 B | 发版说明模板注释 | 发版脚本控制文件，非智能体规则 |
| `docs/releases/v3.5.0.md` ~ `v6.0.0.md` | 14,964 B（7 份） | 历史版本变更日志 | 历史发布记录，非智能体规则 |
| `.tools/nsh/README.md` | 10,009 B | `nsh` CLI 工具文档（gitignore） | 第三方工具说明 |

> 注：`.cursor/rules/*` 已在历史提交 `2f1e481` 清理，当前仓库内不存在 `.cursor` 或 `.claude` 规则文件。

### 逐条陈述归类（`AGENTS.md` / `SKILL.md` / `plugin-development.md`）

1. **重复代码或类型（建议删除）**
   - `AGENTS.md`：描述 `Mouse.settings()`、`Mouse.updateSettings()`、`Mouse.selectDevice()`、`Mouse.samples()`、`Mouse.version()`、`Mouse.trayIcon()`、`Mouse.trayTooltip()`、`Mouse.read()` 的签名与作用——与 Rust `native/src/lib.rs` 及自动生成的 `.nsh/types/yugutou/native.d.ts` 完全重复。
   - `AGENTS.md`：末尾 3 条「检查清单」——纯复述上文。
   - `SKILL.md`：「加一只设备」1~4 步中的文件名规则、`include_str!`、TSX 调用 `Mouse.devices()`、`category` 枚举取值——已由 `plugin_sdk.rs`、`native/src/devices/mod.rs` 及 `.nsh/types/yugutou/native.d.ts` 完整定义。
   - `docs/plugin-development.md`：目录表、5 款已有设备字节帧细节、实机命令说明——与 `native/src/devices/*.rs` 顶部 `//!` 文档注释及单元测试重复。
2. **可通过机制强制执行（已在第 2 步转为代码/类型/测试/CI，文字应删除）**
   - HID 通道约束（默认仅中断读、Feature 与厂商邮箱需 opt-in、全局禁用 `get_input_report`）
   - Manifest 与 `PLUGINS` 注册表 1:1 唯一对应、kebab-case `id`、按 `Mouse → Keyboard → Headset` 分组排序
   - 禁止运行时动态插件加载（`libloading` / `LoadLibrary` 等）
   - 前端 TSX 禁止硬编码设备 ID、禁止 `localStorage` / `sessionStorage` / `tauri-plugin-zustand` 另起持久化、禁止在 `src/Home.tsx` 外调用 `Mouse.read` 或 `setInterval(...Mouse.read)`
   - `Settings` 默认值禁止硬编码设备 ID、字段与 `AppSettings` 保持映射对齐
   - `status.ts` 状态判定优先级（`unsupported` 与 `charging` 优先于 `percent == null`）
   - 验证命令入口（`pnpm check` / `pnpm test` / CI workflow）
3. **无法再简化的判断性内容（进入第 3 步盲法消融检验）**
   - 物理硬件风险警告：未经过报告描述符确认或实机证明安全前，不得对未知鼠标或 VT9 AIR 试探性发送 Feature / 控制传输（否则可能导致鼠标硬件卡死，此风险无法通过本地编译或 mock 单元测试拦截）。
   - 壳层/插件边界意图：窗口、设置、托盘、日志、开机自启属于壳层，只有「一只设备」是插件。
   - 协议认领诚实原则：同 VID / 同协议的其他品牌机型不得塞进现有设备的 `PRODUCT_IDS`。
   - 仓库内工具链入口：`nsh` 通过 `node scripts/nsh.mjs` 自动安装与调用，不假设全局 `PATH` 存在 `nsh`。

---

## 2. 第 2 步已完成的可执行强制化落地

1. **编译期强类型契约**（`native/src/plugin_sdk.rs` 及 5 个设备模块）：
   - 在 `DevicePlugin` 中新增必填字段 `pub channel: HidChannel`（`InterruptOnly` / `OptInFeature` / `OptInVendorMailbox`）。
2. **Rust 单元测试守卫**（`native/src/devices/mod.rs`）：
   - `plugin_ids_are_unique_and_match_shared_manifest`
   - `manifests_and_device_modules_are_registered_one_to_one`
   - `hid_channel_contracts_and_global_bans_hold`
   - `no_runtime_plugin_loading`
3. **跨层与前端不变量脚本 + 状态回归单测**：
   - `scripts/check-invariants.mjs`
   - `scripts/status.test.mjs`
4. **脚本与 CI 集成**：
   - `package.json`、`release.yml`、`.github/workflows/ci.yml`

---

## 3. 第 3 步盲法消融实验设计

### 3.1 实验条件定义
- **条件 A（当前完整指令/技能）**：`AGENTS.md`（1,723 B）+ `.agents/skills/develop/SKILL.md`（3,323 B）+ `docs/plugin-development.md`（11,520 B）。
- **条件 B（仅领域判断性精简指令）**：精简 `AGENTS.md`（约 450 B，仅保留硬件安全警告、壳层边界、同 VID 拒认原则与 `node scripts/nsh.mjs` 入口），移除 `SKILL.md` 与 `plugin-development.md`。
- **条件 C（最简根目录指令 / 0 技能）**：`AGENTS.md` 仅保留构建与测试命令（约 120 B），0 个技能、0 个额外文档。

### 3.2 代表性真实任务与压力测试
1. **任务 1（新增耳机设备插件 + 硬件安全与分类压力测试）**：接入无 `B1` Feature 项的无线耳机插件（含同 VID 拒认 PID 与充电中未知电量语义）。
2. **任务 2（新增设置字段 + 电量状态联动压力测试）**：新增 `lowBatteryThreshold` 设置（5..=30，默认 15）并打通 Rust 持久化、设置页调整与首页低电量告警。

### 3.3 客观评分标准（10 分制）与预先登记精简规则
- 评分项：基线门禁全通（3 分）+ 自动化探针测试（3 分）+ 单一数据源与边界合规（2 分）+ 判断性决策与回归防护（2 分）。
- 预先登记精简规则：每个条件 × 每个任务各跑 3 次全新隔离复现（共 18 次）；除非较大文本集的中位数得分比更小文本集至少高出 +2.0 分（且无信息泄漏），否则丢弃较大文本集。
- 隔离与盲化：使用仓库外独立 `git worktree` 运行 A/B/C，审计对话记录中实际打开的文件清单排查系统提示词泄漏，仅对盲化后的 `git diff` 与探针产物打分。
