//! 已安装的设备插件。
//!
//! 新增设备：加上模块，并在 [`PLUGINS`] 追加一行。
//! 托盘和 `get_battery` 都读这张表，不要再维护第二份设备列表。

mod mchose_a5_v3_ultra;
mod qianxingzhe_s9_pro;
mod razer_viper_ultimate;
mod vgn_s99;
mod vt9_air;

use crate::plugin_sdk::{BatteryInfo, DeviceMeta, DevicePlugin};

/// 构建期设备表。顺序即默认设备和托盘菜单的顺序。托盘列出表里的每一只。
/// 按分类分组排列（鼠标 → 键盘 → 耳机），与托盘菜单分组顺序、前端 `deviceRegistry` 保持一致。
static PLUGINS: &[&DevicePlugin] = &[
    &vt9_air::PLUGIN,
    &razer_viper_ultimate::PLUGIN,
    &mchose_a5_v3_ultra::PLUGIN,
    &qianxingzhe_s9_pro::PLUGIN,
    &vgn_s99::PLUGIN,
];

pub fn find(device_id: &str) -> Option<&'static DevicePlugin> {
    PLUGINS
        .iter()
        .copied()
        .find(|plugin| plugin.meta().id == device_id)
}

pub fn default_device_id() -> String {
    PLUGINS
        .first()
        .map(|plugin| plugin.meta().id)
        .unwrap_or_default()
}

pub fn list_meta() -> Vec<DeviceMeta> {
    PLUGINS.iter().map(|plugin| plugin.meta()).collect()
}

pub fn device_name(device_id: &str) -> String {
    find(device_id)
        .map(|plugin| plugin.meta().name)
        .unwrap_or_else(|| device_id.to_string())
}

pub fn read_battery(device_id: &str) -> BatteryInfo {
    let Some(plugin) = find(device_id) else {
        return BatteryInfo::disconnected(device_id, format!("未知设备: {device_id}"));
    };
    let meta = plugin.meta();
    match (plugin.read_battery)() {
        Ok(info) => info,
        Err(detail) => BatteryInfo::disconnected(meta.name, detail),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_sdk::{parse_manifest, DeviceCategory, HidChannel};
    use std::collections::HashSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// 将设备分类映射为排序权重，保证 PLUGINS 按「鼠标 → 键盘 → 耳机」顺序排列。
    fn category_rank(category: DeviceCategory) -> u8 {
        match category {
            DeviceCategory::Mouse => 0,
            DeviceCategory::Keyboard => 1,
            DeviceCategory::Headset => 2,
        }
    }

    /// 剥离 `#[cfg(test)]`、注释和字符串字面量，避免静态扫描测试被文档或测试代码误报。
    fn strip_comments_strings_and_tests(src: &str) -> String {
        let prod = match src.find("\n#[cfg(test)]") {
            Some(pos) => &src[..pos],
            None => src,
        };
        let bytes = prod.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            // Line comment
            if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                out.push(b' ');
                continue;
            }
            // Block comment
            if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                i += 2;
                let mut depth = 1usize;
                while i < bytes.len() && depth > 0 {
                    if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                out.push(b' ');
                continue;
            }
            // String literal
            if bytes[i] == b'"' {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                out.push(b' ');
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// 递归收集目录下所有 `.rs` 源文件，供全局静态守卫测试扫描。
    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    /// 读取 `src/devices/` 下的全部设备模块源码。
    fn device_module_files(devices_dir: &Path) -> Vec<(PathBuf, String)> {
        fs::read_dir(devices_dir)
            .unwrap()
            .filter_map(|entry| {
                let path = entry.unwrap().path();
                (path.extension().and_then(|s| s.to_str()) == Some("rs")).then(|| {
                    let src = fs::read_to_string(&path).unwrap();
                    (path, src)
                })
            })
            .collect()
    }

    /// 校验已注册插件的 ID 唯一性、默认设备顺序、分类分组单调性及基础元数据匹配。
    ///
    /// 防止重复 ID、分类穿插导致前端分组错乱，或新增设备破坏默认设备回退。
    #[test]
    fn plugin_ids_are_unique_and_match_shared_manifest() {
        let metas = list_meta();
        assert!(!metas.is_empty(), "至少注册一只设备");

        let mut ids: Vec<_> = metas.iter().map(|meta| meta.id.clone()).collect();
        let len = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), len, "插件 id 重复");

        assert_eq!(default_device_id(), metas[0].id);

        // 分类保持单调分组（鼠标 → 键盘 → 耳机）
        for pair in metas.windows(2) {
            assert!(
                category_rank(pair[0].category) <= category_rank(pair[1].category),
                "PLUGINS 必须按 鼠标→键盘→耳机 分组排列：{}({:?}) 在 {}({:?}) 之前",
                pair[0].id,
                pair[0].category,
                pair[1].id,
                pair[1].category
            );
        }

        let vt9 = find("vt9-air").expect("vt9-air registered").meta();
        assert_eq!(vt9.name, "VT9 AIR");
        assert_eq!(vt9.category, DeviceCategory::Mouse);
        assert_eq!(
            find("razer-viper-ultimate").expect("razer registered").meta().category,
            DeviceCategory::Mouse
        );
        assert_eq!(
            find("mchose-a5-v3-ultra-plus").expect("mchose registered").meta().category,
            DeviceCategory::Mouse
        );
        assert_eq!(
            find("qianxingzhe-s9-pro").expect("s9pro registered").meta().category,
            DeviceCategory::Mouse
        );
        assert_eq!(
            find("vgn-s99").expect("vgn-s99 registered").meta().category,
            DeviceCategory::Keyboard
        );
        assert!(find("missing-mouse").is_none());
    }

    /// 校验 `native/manifests/*.json`、`PLUGINS` 注册表与 `devices/*.rs` 模块三者严格一一对应。
    ///
    /// 确保不会出现孤立的设备模块或未注册的 manifest，并强制 manifest 文件名与小写短横线 `id` 一致。
    #[test]
    fn manifests_and_device_modules_are_registered_one_to_one() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifests_dir = root.join("manifests");
        let devices_dir = root.join("src").join("devices");

        let registered_ids: HashSet<String> =
            list_meta().into_iter().map(|meta| meta.id).collect();
        let mut manifest_ids = HashSet::new();

        for entry in fs::read_dir(&manifests_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
            let raw = fs::read_to_string(&path).unwrap();
            let meta = parse_manifest(&raw);
            assert_eq!(
                meta.id, stem,
                "manifest 文件名与内部 id 必须一致: {}",
                path.display()
            );
            assert!(
                !meta.id.is_empty()
                    && meta
                        .id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "manifest id 必须是小写短横线格式: {}",
                meta.id
            );
            assert!(
                !meta.name.trim().is_empty() && !meta.description.trim().is_empty(),
                "manifest 的 name 与 description 不能为空: {}",
                path.display()
            );
            assert!(
                registered_ids.contains(&meta.id),
                "存在未在 PLUGINS 注册的 manifest: {}",
                path.display()
            );
            manifest_ids.insert(meta.id);
        }

        assert_eq!(
            manifest_ids.len(),
            registered_ids.len(),
            "manifest 数量与 PLUGINS 数量不一致"
        );

        for (path, src) in device_module_files(&devices_dir) {
            let matched = registered_ids.iter().any(|id| {
                let needle = format!("manifests/{id}.json");
                src.contains(&needle)
            });
            assert!(
                matched,
                "devices 模块未引用任何已注册的 manifest（可能是孤立模块或未加入 PLUGINS）: {}",
                path.display()
            );
            assert!(
                src.contains("#[cfg(test)]") && src.contains("#[test]"),
                "设备插件模块必须包含解析器单元测试（#[cfg(test)] 与 #[test]）: {}",
                path.display()
            );
        }
    }

    /// 校验 HID 通信通道契约与全局禁用项，防止误发不安全指令导致鼠标卡死。
    ///
    /// - 全局生产代码禁止调用 `get_input_report`；
    /// - `InterruptOnly` 插件禁止任何 Feature 或 Output `.write(` 调用；
    /// - `OptInFeature` / `OptInVendorMailbox` 必须在模块顶部注释显式声明 `opt-in`，
    ///   且 `OptInFeature` 不允许混用 `.write(`。
    #[test]
    fn hid_channel_contracts_and_global_bans_hold() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let src_dir = root.join("src");
        let devices_dir = src_dir.join("devices");

        let mut all_rs = Vec::new();
        collect_rs_files(&src_dir, &mut all_rs);
        for path in &all_rs {
            let src = fs::read_to_string(path).unwrap();
            let code = strip_comments_strings_and_tests(&src);
            assert!(
                !code.contains("get_input_report"),
                "全局禁用 get_input_report，发现违规调用: {}",
                path.display()
            );
        }

        let modules = device_module_files(&devices_dir);
        for plugin in PLUGINS {
            let meta = plugin.meta();
            let needle = format!("manifests/{}.json", meta.id);
            let (path, src) = modules
                .iter()
                .find(|(_, src)| src.contains(&needle))
                .unwrap_or_else(|| {
                    panic!("找不到插件 {} 对应的 devices 模块", meta.id)
                });
            let code = strip_comments_strings_and_tests(src);
            let header: String = src
                .lines()
                .take(20)
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();

            match plugin.channel {
                HidChannel::InterruptOnly => {
                    assert!(
                        !code.contains("send_feature_report")
                            && !code.contains("get_feature_report")
                            && !code.contains(".write("),
                        "{} 声明为 InterruptOnly，禁止 Feature 或 Output 写入: {}",
                        meta.id,
                        path.display()
                    );
                }
                HidChannel::OptInFeature => {
                    assert!(
                        header.contains("opt-in"),
                        "{} 使用 OptInFeature，模块顶部注释必须显式写明 opt-in: {}",
                        meta.id,
                        path.display()
                    );
                    assert!(
                        !code.contains(".write("),
                        "{} 声明为 OptInFeature，如需 Output 写入请改用 OptInVendorMailbox: {}",
                        meta.id,
                        path.display()
                    );
                }
                HidChannel::OptInVendorMailbox => {
                    assert!(
                        header.contains("opt-in"),
                        "{} 使用 OptInVendorMailbox，模块顶部注释必须显式写明 opt-in: {}",
                        meta.id,
                        path.display()
                    );
                    assert!(
                        !code.contains("if let Err(") || !code.contains(".write(")
                            || !code.lines().any(|line| {
                                line.contains("if let Err(") && line.contains(".write(")
                            }),
                        "{} 调用 HID .write() 禁止使用 `if let Err(...) = ...write(...)` 忽略短写字节数: {}",
                        meta.id,
                        path.display()
                    );
                }
            }
        }
    }

    /// 校验项目禁止引入或调用运行时动态库加载（`libloading`、`dlopen`、`LoadLibrary`）以及运行时目录扫描。
    ///
    /// 所有设备插件必须通过 `PLUGINS` 在编译期静态注册，不走运行时动态加载或扫描用户目录。
    #[test]
    fn no_runtime_plugin_loading() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let cargo_toml = fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert!(
            !cargo_toml.contains("libloading") && !cargo_toml.contains("dlopen"),
            "禁止运行时动态加载插件库"
        );
        let src_dir = root.join("src");
        let devices_dir = src_dir.join("devices");
        let mut all_rs = Vec::new();
        collect_rs_files(&src_dir, &mut all_rs);
        for path in &all_rs {
            let src = fs::read_to_string(path).unwrap();
            let code = strip_comments_strings_and_tests(&src);
            assert!(
                !code.contains("libloading") && !code.contains("LoadLibrary"),
                "禁止运行时动态加载插件: {}",
                path.display()
            );
            let is_device_code = path == &src_dir.join("devices.rs") || path.starts_with(&devices_dir);
            if is_device_code {
                assert!(
                    !code.contains("read_dir"),
                    "设备插件注册与实现代码禁止运行时扫描目录: {}",
                    path.display()
                );
            }
        }
    }

    /// 校验 `hidapi` 只能出现在 `native/src/devices/*.rs` 中，壳层模块禁止直接打开 HID 设备。
    #[test]
    fn hidapi_is_confined_to_device_plugins() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let src_dir = root.join("src");
        let devices_dir = src_dir.join("devices");
        let mut all_rs = Vec::new();
        collect_rs_files(&src_dir, &mut all_rs);
        for path in &all_rs {
            if path.starts_with(&devices_dir) {
                continue;
            }
            let src = fs::read_to_string(path).unwrap();
            let code = strip_comments_strings_and_tests(&src);
            assert!(
                !code.contains("hidapi"),
                "hidapi 只能在 native/src/devices/*.rs 中使用，壳层禁止直接读写 HID: {}",
                path.display()
            );
        }
    }

    /// 校验生产代码中只有 `hub.rs` 能调用 `devices::read_battery`，确保托盘与首页共用同一套缓存与并发合并。
    #[test]
    fn read_battery_only_called_through_hub() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let src_dir = root.join("src");
        let hub_rs = src_dir.join("hub.rs");
        let devices_rs = src_dir.join("devices.rs");
        let devices_dir = src_dir.join("devices");
        let mut all_rs = Vec::new();
        collect_rs_files(&src_dir, &mut all_rs);
        for path in &all_rs {
            if path == &hub_rs || path == &devices_rs || path.starts_with(&devices_dir) {
                continue;
            }
            let src = fs::read_to_string(path).unwrap();
            let code = strip_comments_strings_and_tests(&src);
            assert!(
                !code.contains("devices::read_battery") && !code.contains("read_battery("),
                "除 hub.rs 外禁止直接调用 devices::read_battery，避免绕过 hub 缓存与并发合并: {}",
                path.display()
            );
        }
    }

    /// 查询未注册的设备 ID 时必须安全返回未连接状态，不能 panic 或误报为型号不支持。
    #[test]
    fn unknown_device_does_not_panic() {
        let info = read_battery("missing-mouse");
        assert!(!info.connected);
        assert_eq!(info.device, "missing-mouse");
        assert!(info.detail.contains("未知设备"));
        assert!(info.percent.is_none());
        // 未知设备不是「型号不支持」——那是「设备在、但不属于本插件」的专门状态。
        assert!(!info.unsupported);
    }

    /// `unsupported` 与 `disconnected` 必须是两个不同状态。
    ///
    /// 前端靠它决定文案：`unsupported` 要直说「该型号暂不支持」并显示具体型号；
    /// `disconnected` 才提示去检查接收器/开机。混用会让用户对着不支持的型号
    /// 反复拔插设备，问题永远解决不了。
    #[test]
    fn unsupported_is_not_disconnected() {
        let info = BatteryInfo::unsupported("前行者 S9 Ultra（未支持）", "本版只适配 S9 Pro");
        assert!(info.unsupported, "unsupported() 必须置 unsupported=true");
        assert!(
            info.connected,
            "设备其实插着，不能报未连接，否则界面会引导用户去查线"
        );
        assert!(info.percent.is_none());
        assert!(info.detail.contains("S9 Pro"));

        let gone = BatteryInfo::disconnected("前行者 S9 Pro", "未找到接收器");
        assert!(!gone.unsupported);
        assert!(!gone.connected);
    }

    /// 实机验证：需要前行者 S9 Pro 接收器插在本机。
    ///
    /// 默认不跑（`#[ignore]`），因为它依赖硬件。手动执行：
    ///
    /// ```bash
    /// cargo test --lib s9_pro_reads_real_hardware -- --ignored --nocapture
    /// ```
    ///
    /// 断言的是「插件自己的代码路径能读到电量」，不是探针的结果。
    /// 连续读 3 次，同时验证稳定性——单次成功可能是设备恰好回了一次，
    /// 3 次都在合理区间才说明不是偶然。
    #[test]
    #[ignore = "需要插着前行者 S9 Pro 接收器"]
    fn s9_pro_reads_real_hardware() {
        const ROUNDS: usize = 3;
        let mut levels = Vec::new();

        for round in 1..=ROUNDS {
            let info = read_battery("qianxingzhe-s9-pro");
            println!(
                "第 {round}/{ROUNDS} 次: connected={} percent={:?} charging={:?} device={} detail={}",
                info.connected, info.percent, info.charging, info.device, info.detail
            );

            assert!(
                info.connected,
                "第 {round} 次：接收器插着时应报已连接: {}",
                info.detail
            );
            match info.percent {
                // 正常电量：必须是合法百分比
                Some(percent) => {
                    assert!(percent <= 100, "第 {round} 次：电量 {percent} 超过 100");
                    levels.push(percent);
                }
                // 充电中：厂商哨兵值，拿不到百分比是正常的
                None => assert_eq!(
                    info.charging,
                    Some(true),
                    "第 {round} 次：没电量的唯一合法原因是充电中，否则就是读取失败: {}",
                    info.detail
                ),
            }
        }

        // 未充电时必须每次都能读到电量，不能时有时无。
        if !levels.is_empty() {
            assert_eq!(
                levels.len(),
                ROUNDS,
                "只读到 {}/{ROUNDS} 次电量，读取不稳定: {levels:?}",
                levels.len()
            );
            // 一分钟内电量最多掉 1~2 个百分点；波动过大说明解析位置或协议读错了。
            let max = *levels.iter().max().unwrap();
            let min = *levels.iter().min().unwrap();
            assert!(
                max - min <= 5,
                "连续读数波动过大（{min}..{max}），电量解析不可信: {levels:?}"
            );
            println!("连续 {ROUNDS} 次读数: {levels:?}（波动 {} 点）", max - min);
        }
    }
}
