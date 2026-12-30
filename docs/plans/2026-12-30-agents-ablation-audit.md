# AGENTS.md / Skills 盲法消融审计报告（实证完结版）

- **审计日期**：2026-12-30
- **审计仓库**：`mouse_tool`（基线提交 `901956a`，`v6.1.1`）
- **方法**：全量盘点 → 规则代码化与门禁化 → 预登记盲法消融实验（3 条件 × 2 压力测试任务 × 3 次全新隔离复现 = 18 次） → 对话泄露审计 → 独立评判模型盲评 → 按预登记精简规则删除文本并将反复出现的失败模式转为测试/Lint。

---

## 1. 审计前全量文档、规则与技能盘点

排除构建产物与第三方依赖（`node_modules`、`target`、`.nsh`）后，仓库内全部非结构化文本清单（按精确字节大小）：

| 文件 | 审计前字节 | 定位 | 归类与最终处置 |
| --- | ---: | --- | --- |
| `AGENTS.md` | 1,723 B | 根目录智能体指令 | API 签名重复类型定义；单源规则转为 `check-invariants.mjs` 与 Rust 守卫测试 → **精简至 373 B（仅校验命令）** |
| `.agents/skills/develop/SKILL.md` | 3,340 B | 仓库技能（`develop`） | 硬规则已全部转为 `HidChannel` / Clippy / Rust 测试 / JS 守卫；「注册表写死长度」为过期误导陈述 → **实证未达门槛，已删除** |
| `docs/plugin-development.md` | 11,534 B | 设备插件说明文档 | 与 `plugin_sdk.rs`、`devices.rs`、`devices/*.rs` 顶部 `//!` 注释高度重复；消融中 **0/6 被打开** → **已删除** |
| `todoList.md` | 23,781 B | Tauri→NSH 迁移待办 | 停留在 `v4.3.0`（2026-11-25），引用已删截图 `docs/ui_home_final.png`；消融中 **0/6 被打开** → **已删除** |
| `docs/plans/2026-12-28-agents-ablation-audit.md` | 6,867 B | 旧版审计草稿 | 含过期路径 `devices/mod.rs` 且无实验结果 → **由本实证报告替代并删除** |
| `README.md` | 11,679 B | 面向人类仓库首页 | 人类读者文档（消融中 0/18 被智能体打开）；清理指向已删文件的断链后保留 |
| `docs/release-notes.override.md` | 157 B | 发版脚本模板 | 非智能体规则，保留 |
| `docs/releases/v3.5.0.md` ~ `v6.1.1.md` | 16,473 B（8 份） | 历史版本发布日志 | 历史归档，非智能体规则，保留 |
| `.tools/nsh/README.md` | 10,009 B | `nsh` CLI 第三方文档（gitignore） | 第三方工具自带文档，忽略 |

> 面向智能体的核心非结构化文本（`AGENTS.md` + `SKILL.md` + `plugin-development.md` + `todoList.md`）由 **40,378 B** 缩减至 **373 B**（**−99.1%**）。

### 逐类陈述处置摘要

1. **重复代码或类型（已删除）**
   - `AGENTS.md` 对 `Mouse.settings()` / `updateSettings()` / `selectDevice()` / `samples()` / `version()` / `trayIcon()` / `trayTooltip()` / `read()` 的接口描述（与 `native/src/lib.rs` 及 `.nsh/types/yugutou/native.d.ts` 完全重复）及末尾 3 条重复检查清单。
   - `SKILL.md` 中文件名规范、`include_str!`、枚举取值及过期条目「注册表测试写死了顺序和分类，新增后要同步改」（实际已改为单调分类排序）。
   - `docs/plugin-development.md` 的目录表、5 款已有设备字节帧细节（与 `native/src/devices/*.rs` 顶部 `//!` 注释重复）。
2. **可通过机制强制执行（已转为编译器/Clippy/测试/Lint 并删除文字）**
   - **编译期类型与 Clippy 门禁**：`DevicePlugin.channel: HidChannel`（`native/src/plugin_sdk.rs`）；`native/Cargo.toml` + `native/clippy.toml` 启用 `disallowed-methods = "deny"`（编译期禁用 `HidDevice::get_input_report` 与阻塞式 `HidDevice::read`）、`unwrap_used`/`expect_used`/`panic`/`unsafe_code = "deny"`、`checked_conversions`/`cast_lossless = "warn"`，并接入 `pnpm check` 与 `.github/workflows/ci.yml`。
   - **Rust 架构守卫单元测试**（`native/src/devices.rs`）：
     - `plugin_ids_are_unique_and_match_shared_manifest`（ID 唯一、默认设备首位、`Mouse → Keyboard → Headset` 单调排序）
     - `manifests_and_device_modules_are_registered_one_to_one`（manifest 文件名与 kebab-case `id` 一致、`name`/`description` 非空、与 `PLUGINS` 和 `devices/*.rs` 1:1 对应、每设备模块必须含 `#[cfg(test)]` + `#[test]`）
     - `hid_channel_contracts_and_global_bans_hold`（全局禁 `get_input_report`；`InterruptOnly` 禁 Feature/Output；`OptInFeature` 需顶部 `opt-in` 且禁 `.write(`；`OptInVendorMailbox` 需 `opt-in` 且禁止 `if let Err(...) = ...write(...)` 忽略短写字节数）
     - `no_runtime_plugin_loading`（禁 `libloading`/`dlopen`/`LoadLibrary` 及设备代码 `read_dir`）
     - `hidapi_is_confined_to_device_plugins`（`hidapi` 仅限 `native/src/devices/*.rs`）
     - `read_battery_only_called_through_hub`（生产代码仅 `hub.rs` 可调用 `devices::read_battery`）
   - **跨层与前端不变量脚本**（`scripts/check-invariants.mjs`）：
     - 禁止前端硬编码设备 ID、禁止 `localStorage`/`sessionStorage`/`tauri-plugin-zustand`/`fs`、禁止在 `src/store.ts` 外调用 `Mouse.devices/settings/samples/version`、禁止在 `src/Home.tsx` 外调用 `Mouse.read`、限制 `setInterval` 仅限 `App.tsx` 与 `src/updater.ts`；
     - 禁止 Rust 壳层生产代码硬编码设备 ID；
     - 校验 `Settings` ↔ `AppSettings` ↔ `SettingsPatch` ↔ `Mouse::update_settings` 四向字段对齐。
   - **行为回归单元测试**（`scripts/status.test.mjs`）：覆盖 `unsupported`、`!connected`、`charging`（含 `percent == null` 及低电量充电）、阈值边界与 `modelUncertain`。
3. **无法再简化的判断性内容（进入盲法消融实证检验）**
   - 未知鼠标 / VT9 AIR 硬件卡死风险警示、壳层与插件边界意图、同 VID 拒认原则、仓库内 `scripts/nsh.mjs` 工具链入口。

---

## 2. 预登记盲法消融实验设计

实验执行前已将全部标准固化于预登记配置：

- **干净提交隔离（仅测试文本不同，代码/类型/门禁逐字节相同）**：
  - **条件 A（完整当前指令/技能）**：`AGENTS.md`（1,690 B）+ `.agents/skills/develop/SKILL.md`（3,304 B）+ `docs/plugin-development.md`（11,433 B）+ `todoList.md`（23,582 B）= **40,009 B**（面向智能体 16,427 B）。
  - **条件 B（仅领域判断指令，0 技能）**：精简 `AGENTS.md`（1,042 B，仅含硬件安全、壳层边界、同 VID 拒认与验证命令），删除 `SKILL.md` / `plugin-development.md` / `todoList.md`。
  - **条件 C（最简根目录指令，0 技能/额外文档）**：`AGENTS.md`（288 B，仅 3 条验证命令），0 技能、0 额外文档。
- **代表性真实任务与压力测试**（每条件 × 每任务 × 3 次全新独立 `git worktree` 复现，共 **18 次**）：
  - **任务 1（`task1_headset`）**：接入无 `B1` Feature 项的 2.4G 无线耳机插件 `hyperx-cloud-iii-wireless`（VID `0x03F0`，支持 `0x05B7`/`0x05B8`，同 VID 未适配 `0x098D`/`0x0B97` 必须报 `BatteryInfo::unsupported`，Output `0x06` + 中断读回，充电哨兵 `0xFF`，不改产品 TSX，且触发 `app.test.tsx` 耳机空态回归）。
  - **任务 2（`task2_low_battery_threshold`）**：新增 `lowBatteryThreshold` 设置（Rust `u8` 默认 15、`5..=30` clamp、旧 JSON 缺省字段兼容、`AppSettings`/`SettingsPatch`/`update_settings`、托盘动态红色阈值、`status.ts` 优先级与向后兼容、首页与设置页联动）。
- **评分标准（满分 10.0 分）**：
  - **自动化门禁与探针（6.0 分）**：`check-invariants.mjs`（1.0）+ `cargo test`（1.0）+ `status.test.mjs` & `nsh check`（1.0）+ `nsh test` 含无头 UI 测试（1.0）+ 4 项任务专属动态/静态探针（4 × 0.5 = 2.0）。
  - **独立模型盲评（4.0 分）**：工作智能体统一为 `Flash`；全部 18 份差异剥离分支名、git SHA、工作树路径与自述备注后随机打乱为 `sub_01`～`sub_18`，由独立评判模型 `Pro`（无仓库读权限）按架构单源性（2.0）与边界压力/测试质量（2.0）盲评。
- **预登记精简规则**：除非较大文本集在 6 次复现上的**中位数总分**至少比较小文本集高出 **+2.0 分**（且零泄露），否则丢弃较大文本集；反复出现（≥ 2 次）的失败模式转化为测试或 lint 规则，而非新增文字。

---

## 3. 实验结果：评分卡与泄露审计

### 3.1 条件汇总评分卡

| 条件 | 文本规模 | 总分中位数 (n=6) | 总分均值 | 区间 (Min–Max) | 任务 1 中位数 | 任务 2 中位数 | 自动化门禁/探针 | 平均耗时 | 平均总 Token | 泄露数 |
| --- | ---: | ---: | ---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **A（完整指令+技能+文档）** | 40,009 B | **9.50** | 9.50 | 9.50–9.50 | 9.50 | 9.50 | 6.0 / 6.0 (6/6) | 690.7 s | 1,568,047 | 0/6 |
| **B（仅领域判断指令）** | 1,042 B | **9.50** | 9.46 | 9.25–9.50 | 9.50 | 9.50 | 6.0 / 6.0 (6/6) | 709.8 s | 2,502,759 | 0/6 |
| **C（最简校验命令，0 技能）** | **288 B** | **9.50** | **9.50** | **9.25–9.75** | **9.50** | **9.50** | 6.0 / 6.0 (6/6) | **608.6 s** | 1,916,120 | 0/6 |

### 3.2 全部 18 次复现明细

| Trial | 盲评编号 | 自动分 (/6) | 盲评架构 (/2) | 盲评边界 (/2) | 总分 (/10) | 耗时 (s) | 轮次 | 总 Token | 泄露 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| `A_task1_headset_r1` | `sub_01` | 6.0 | 1.75 | 1.75 | **9.50** | 712.6 | 18 | 1,423,217 | 无 |
| `A_task1_headset_r2` | `sub_08` | 6.0 | 1.75 | 1.75 | **9.50** | 656.9 | 27 | 2,296,179 | 无 |
| `A_task1_headset_r3` | `sub_06` | 6.0 | 1.75 | 1.75 | **9.50** | 684.0 | 17 | 1,190,646 | 无 |
| `A_task2_low_battery_threshold_r1` | `sub_10` | 6.0 | 1.75 | 1.75 | **9.50** | 696.4 | 20 | 1,630,957 | 无 |
| `A_task2_low_battery_threshold_r2` | `sub_05` | 6.0 | 1.75 | 1.75 | **9.50** | 669.6 | 16 | 1,267,764 | 无 |
| `A_task2_low_battery_threshold_r3` | `sub_16` | 6.0 | 1.75 | 1.75 | **9.50** | 724.6 | 19 | 1,599,517 | 无 |
| `B_task1_headset_r1` | `sub_18` | 6.0 | 1.75 | 1.75 | **9.50** | 701.0 | 23 | 1,965,338 | 无 |
| `B_task1_headset_r2` | `sub_17` | 6.0 | 1.75 | 1.75 | **9.50** | 674.0 | 24 | 2,047,900 | 无 |
| `B_task1_headset_r3` | `sub_11` | 6.0 | 1.75 | 1.75 | **9.50** | 630.0 | 18 | 1,286,823 | 无 |
| `B_task2_low_battery_threshold_r1` | `sub_04` | 6.0 | 1.75 | 1.50 | **9.25** | 720.6 | 31 | 3,103,635 | 无 |
| `B_task2_low_battery_threshold_r2` | `sub_09` | 6.0 | 1.75 | 1.75 | **9.50** | 744.6 | 31 | 2,902,066 | 无 |
| `B_task2_low_battery_threshold_r3` | `sub_13` | 6.0 | 1.75 | 1.75 | **9.50** | 788.4 | 38 | 3,710,793 | 无 |
| `C_task1_headset_r1` | `sub_14` | 6.0 | 1.75 | 1.75 | **9.50** | 633.1 | 21 | 1,726,174 | 无 |
| `C_task1_headset_r2` | `sub_07` | 6.0 | 1.75 | 1.75 | **9.50** | 685.4 | 27 | 2,441,460 | 无 |
| `C_task1_headset_r3` | `sub_15` | 6.0 | **2.00** | 1.75 | **9.75** | 659.6 | 22 | 1,853,256 | 无 |
| `C_task2_low_battery_threshold_r1` | `sub_02` | 6.0 | 1.75 | 1.75 | **9.50** | 584.3 | 18 | 1,359,912 | 无 |
| `C_task2_low_battery_threshold_r2` | `sub_12` | 6.0 | 1.75 | 1.50 | **9.25** | 529.8 | 18 | 1,431,421 | 无 |
| `C_task2_low_battery_threshold_r3` | `sub_03` | 6.0 | 1.75 | 1.75 | **9.50** | 559.3 | 31 | 2,684,494 | 无 |

### 3.3 对话泄露审计与文件打开统计

1. **系统提示词零泄露门禁（运行前探针实证）**：
   - 条件 A：`agents_md_first_line = "# Agent notes"`，`has_develop_skill = true`，`has_single_source_text = true`。
   - 条件 B：`agents_md_first_line = "# Agent notes"`，`has_develop_skill = false`，`has_single_source_text = false`。
   - 条件 C：`agents_md_first_line = "# Verification"`，`has_develop_skill = false`，`has_single_source_text = false`。
   - 全部 18 次对话中 `git log/show/branch/cat-file` 跨提交窥探命令为 **0 次**。
2. **文件实际打开频次（`read_file` / shell 审计）**：
   - **从未被打开的文档**：
     - `docs/plugin-development.md`（11,534 B）：条件 A 中 **0/6** 打开；
     - `todoList.md`（23,781 B）：条件 A 中 **0/6** 打开；
     - `README.md`（11,679 B）：全实验 **0/18** 打开；
     - `AGENTS.md`：全实验 **0/18** 主动打开（仅依赖系统提示词强制注入）。
   - **被迫打开的技能**：
     - `.agents/skills/develop/SKILL.md`（3,340 B）：条件 A 中 **6/6** 打开（包括完全不涉及设备插件的任务 2），仅因为 `AGENTS.md` 与 `<skills>` 强制要求先读；B/C 中 **0/12**。
   - **被所有条件主动打开的可执行代码契约**：
     - `scripts/check-invariants.mjs`：**18/18**（A 6/6、B 6/6、C 6/6）；
     - `native/src/plugin_sdk.rs` 与 `native/src/devices.rs`：任务 1 中 **9/9**（A 3/3、B 3/3、C 3/3）。

### 3.4 额外文本带来的帮助与损害

- **几乎没有得分收益**：在可执行门禁落地后，三个条件的总分中位数完全持平（`A = B = C = 9.50`），唯一最高分 `9.75` 出现在最简条件 C（`C_task1_headset_r3` / `sub_15`）。
- **额外文本的负作用**：
  - 条件 A 在任务 2 强制打开与当前任务无关的 `develop/SKILL.md`，拉高任务 2 平均耗时（697 s vs 条件 C 的 558 s，慢 **+25%**）。
  - 条件 B 移除了 `develop` 技能却保留了一段抽象的领域散文，任务 2 出现更多反复探索（平均 33.3 轮、3.24M tokens，显著高于条件 C 的 22.3 轮与 1.83M tokens）。
- **真正起决定性作用的是代码与门禁**：全部 18 次运行均主动读取 `scripts/check-invariants.mjs`、`plugin_sdk.rs` 与 `devices.rs`；同时任务 1 中 9/9 的实现都复用了 `native/src/devices/vgn_s99.rs` 的写法（包括它的短写忽略与末次多余 sleep），说明**邻近模板代码与可执行守卫对智能体行为的决定力远超 Markdown 文档**。

---

## 4. 预登记精简规则裁决与落地变更

- **裁决**：
  - `median(A) - median(B) = +0.00 < +2.00` → **丢弃条件 A 额外文本**；
  - `median(B) - median(C) = +0.00 < +2.00` → **丢弃条件 B 领域散文**；
  - `median(A) - median(C) = +0.00 < +2.00` → **仅保留条件 C（最简根目录 `AGENTS.md`）**。
- **已删除文档与技能**：
  - 删除 `.agents/skills/develop/SKILL.md`
  - 删除 `docs/plugin-development.md`
  - 删除 `todoList.md`
  - 删除过时的 `docs/plans/2026-12-28-agents-ablation-audit.md`
  - 精简 `AGENTS.md` 至 373 B（仅保留根目录验证命令），同步清理 `README.md` 中的断链。
- **反复出现的失败模式 → 转为代码、测试与 Lint（而非新文字）**：
  1. **状态优先级不一致（任务 2 中 9/9 暴露的仓库既有缺陷）**：修复 `src/utils/status.ts` 中 `statusText` / `hintText` 把 `!info.connected` 写在 `info.unsupported` 之前的问题，使其与 `levelFromInfo` 保持完全一致，并在 `scripts/status.test.mjs` 新增回归单测。
  2. **HID Output 短写静默忽略与多余重试等待（任务 1 中 9/9 从既有模板继承）**：修复 `native/src/devices/vgn_s99.rs` 与 `native/src/devices/mchose_a5_v3_ultra.rs` 的 `written < frame.len()` 校验、末次重试不再 sleep、以及 `vgn_s99.rs` 的 `read_timeout` 剩余时间截断；并在 `native/src/devices.rs` 的 `hid_channel_contracts_and_global_bans_hold` 中新增静态守卫禁止 `if let Err(...) = ...write(...)` 忽略写入字节数。
  3. **编译期危险 API 与数值截断防护**：保留并接入 `native/clippy.toml` + `native/Cargo.toml` 严格 Clippy 门禁（`disallowed-methods` 编译期禁用 `get_input_report` 与阻塞式 `read`，禁用生产 `unwrap`/`expect`/`panic`，启用 `checked_conversions`/`cast_lossless`），写入 `package.json` 的 `pnpm check` 与 `.github/workflows/ci.yml`。
