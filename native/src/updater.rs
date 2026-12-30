//! 应用自更新（支持实时读取系统代理）：
//! - 复用 `nsh-updater` 0.6.1 解析打包产物里的 `nsh-updater.json`、校验 Ed25519 签名、
//!   比对版本、流式校验 SHA-256 与文件大小，以及原地替换安装目录；
//! - 每次检查更新与下载安装包时实时读取当前系统代理（环境变量优先，其次 Windows
//!   `Internet Settings` 注册表的 `ProxyEnable` / `ProxyServer` / `ProxyOverride`），
//!   解决 NSH 内置 `UreqNetwork` 启动期固死直连、不跟随 Windows 系统代理的问题。

use std::fs::{self, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use nsh_updater::install::Installation;
use nsh_updater::{Available, Config, Download};

use crate::{app_log, settings};

/// 清单、签名与多语言更新说明的响应体上限（与 NSH 原生 updater 一致）。
const MAX_META_BYTES: usize = 1024 * 1024;
/// 流式下载的读取块大小（64 KiB）。
const DOWNLOAD_CHUNK_BYTES: usize = 64 * 1024;
/// 最大 HTTP 重定向次数（GitHub Release 通常会跳转 2 次到对象存储）。
const MAX_REDIRECTS: u32 = 20;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const RECV_RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);

/// 传给前端的更新信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpdateMetadata {
    pub version: String,
    pub notes: Option<String>,
    pub url: String,
    pub can_install: bool,
}

/// 下载进度原子快照，供后台下载线程写、引擎线程定时读。
#[derive(Default)]
pub(crate) struct DownloadProgress {
    received: AtomicU64,
    /// `0` 表示总大小未知。
    total: AtomicU64,
}

impl DownloadProgress {
    pub(crate) fn update(&self, received: u64, total: Option<u64>) {
        self.received.store(received, Ordering::Relaxed);
        self.total.store(total.unwrap_or(0), Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> (u64, Option<u64>) {
        let received = self.received.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        (received, (total > 0).then_some(total))
    }
}

struct PendingUpdate {
    available: Available,
    installation: Installation,
    archive: Option<PathBuf>,
}

#[derive(Default)]
struct UpdaterState {
    pending: Option<PendingUpdate>,
}

static STATE: OnceLock<Mutex<UpdaterState>> = OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
static NEXT_DOWNLOAD_ID: AtomicU64 = AtomicU64::new(0);

fn state() -> &'static Mutex<UpdaterState> {
    STATE.get_or_init(|| Mutex::new(UpdaterState::default()))
}

struct BusyGuard;

impl BusyGuard {
    fn acquire() -> Result<Self, String> {
        if BUSY.swap(true, Ordering::AcqRel) {
            return Err("已有更新操作正在进行".into());
        }
        Ok(Self)
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// 打包产物里 `nsh-updater.json` 的路径。
fn config_asset_path(exe: &Path) -> Option<PathBuf> {
    let parent = exe.parent()?;
    if cfg!(target_os = "macos") {
        Some(
            parent
                .parent()?
                .join("Resources")
                .join("nsh")
                .join("assets")
                .join(nsh_updater::CONFIG_ASSET),
        )
    } else {
        Some(
            parent
                .join("nsh")
                .join("assets")
                .join(nsh_updater::CONFIG_ASSET),
        )
    }
}

/// 读取打包安装应用的更新配置与安装位置；开发运行（`nsh run` / `nsh test`）返回 `None`。
fn packaged_installation() -> Option<(Config, Installation)> {
    let exe = std::env::current_exe().ok()?;
    let path = config_asset_path(&exe)?;
    let bytes = fs::read(path).ok()?;
    let config = Config::parse(&bytes).ok()?;
    let installation = Installation::current(&config.id, &bytes)?;
    Some((config, installation))
}

/// 当前是否为支持更新检查的打包安装环境。
pub(crate) fn can_update() -> bool {
    packaged_installation().is_some()
}

/// 检查更新（在后台阻塞线程调用）。
pub(crate) fn check_blocking(locale: Option<&str>) -> Result<Option<UpdateMetadata>, String> {
    let _busy = BusyGuard::acquire()?;
    let Some((config, installation)) = packaged_installation() else {
        clear_pending();
        return Ok(None);
    };

    // 清理上一次更新在 Windows 上因旧 exe 占用而留下的临时文件。
    installation.remove_leftovers();

    let (agent, proxy_desc) = build_agent();
    app_log::info(&format!(
        "updater: checking {} via {proxy_desc}",
        config.manifest_url()
    ));

    let manifest_url = config.manifest_url();
    let manifest = get_bytes(&agent, &manifest_url, MAX_META_BYTES)?;
    let signature = match config.signature_url() {
        Some(url) => Some(get_bytes(&agent, &url, MAX_META_BYTES)?),
        None => None,
    };

    let available = config
        .check(&manifest, signature.as_deref(), &nsh_updater::platform())
        .map_err(|err| err.to_string())?;

    let Some(mut available) = available else {
        clear_pending();
        return Ok(None);
    };

    if let Some(locale_tag) = locale {
        if let Some(notes) = fetch_localized_notes(&agent, &available, locale_tag) {
            available.notes = Some(notes);
        }
    }

    let can_install = installation.can_install() && available.sha256.is_some();
    let metadata = UpdateMetadata {
        version: available.version.clone(),
        notes: available.notes.clone(),
        url: available.url.clone(),
        can_install,
    };

    {
        let mut guard = state().lock().unwrap_or_else(|err| err.into_inner());
        if can_install {
            let same = guard.pending.as_ref().is_some_and(|pending| {
                pending.available.version == available.version
                    && pending.available.sha256 == available.sha256
            });
            if !same {
                if let Some(old_archive) = guard.pending.take().and_then(|p| p.archive) {
                    let _ = fs::remove_file(old_archive);
                }
                guard.pending = Some(PendingUpdate {
                    available,
                    installation,
                    archive: None,
                });
            }
        } else if let Some(old_archive) = guard.pending.take().and_then(|p| p.archive) {
            let _ = fs::remove_file(old_archive);
        }
    }

    Ok(Some(metadata))
}

/// 下载上次检查发现的新版本并校验 SHA-256 与大小（在后台阻塞线程调用）。
pub(crate) fn download_blocking(progress: &DownloadProgress) -> Result<(), String> {
    let _busy = BusyGuard::acquire()?;
    let (url, sha256, size) = {
        let guard = state().lock().unwrap_or_else(|err| err.into_inner());
        let Some(pending) = guard.pending.as_ref() else {
            return Err("没有可下载的更新，请先检查更新".into());
        };
        let Some(sha256) = pending.available.sha256.clone() else {
            return Err("该更新不支持应用内安装，请手动下载".into());
        };
        (pending.available.url.clone(), sha256, pending.available.size)
    };

    let (agent, proxy_desc) = build_agent();
    app_log::info(&format!("updater: downloading {url} via {proxy_desc}"));

    let dir = settings::data_dir().join("updates");
    fs::create_dir_all(&dir).map_err(|err| format!("创建更新目录失败: {err}"))?;
    let seq = NEXT_DOWNLOAD_ID.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("download-{}-{seq}", std::process::id()));

    let download_result = (|| -> Result<(), String> {
        let response = agent
            .get(&url)
            .call()
            .map_err(|err| format!("{url}: {err}"))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("{url}: HTTP {status}"));
        }
        let content_length = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let total = size.or(content_length);
        progress.update(0, total);

        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|err| format!("创建临时安装包失败: {err}"))?;
        let mut reader = response.into_body().into_reader();
        let mut check = Download::new(&sha256, size);
        let mut buf = vec![0u8; DOWNLOAD_CHUNK_BYTES];

        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|err| format!("{url}: {err}"))?;
            if n == 0 {
                break;
            }
            let chunk = &buf[..n];
            let received = check.update(chunk).map_err(|err| err.to_string())?;
            file.write_all(chunk)
                .map_err(|err| format!("写入安装包失败: {err}"))?;
            progress.update(received, total);
        }
        file.flush()
            .map_err(|err| format!("刷新安装包失败: {err}"))?;
        check.finish().map_err(|err| err.to_string())?;
        Ok(())
    })();

    if let Err(err) = download_result {
        let _ = fs::remove_file(&path);
        return Err(err);
    }

    let mut guard = state().lock().unwrap_or_else(|err| err.into_inner());
    let Some(pending) = guard.pending.as_mut() else {
        let _ = fs::remove_file(&path);
        return Err("更新状态已失效，请重新检查更新".into());
    };
    if let Some(previous) = pending.archive.replace(path) {
        let _ = fs::remove_file(previous);
    }
    Ok(())
}

/// 用已下载的安装包替换当前安装目录（调用后由上层触发 `Application.restart()`）。
pub(crate) fn install_blocking() -> Result<(), String> {
    let _busy = BusyGuard::acquire()?;
    let (installation, archive) = {
        let guard = state().lock().unwrap_or_else(|err| err.into_inner());
        let Some(pending) = guard.pending.as_ref() else {
            return Err("没有待安装的更新".into());
        };
        let Some(archive) = pending.archive.clone() else {
            return Err("尚未下载更新包，请先下载".into());
        };
        (pending.installation.clone(), archive)
    };

    // 在替换安装目录前记住原 exe 路径，供随后的 `Application.restart()` 重启新版本。
    nsh_core::restart::remember_program();
    installation.install(&archive).map_err(|err| err.to_string())?;
    let _ = fs::remove_file(&archive);
    clear_pending();
    app_log::info("updater: installed update archive, restarting");
    Ok(())
}

fn clear_pending() {
    let mut guard = state().lock().unwrap_or_else(|err| err.into_inner());
    if let Some(old_archive) = guard.pending.take().and_then(|p| p.archive) {
        let _ = fs::remove_file(old_archive);
    }
}

fn fetch_localized_notes(agent: &ureq::Agent, available: &Available, locale: &str) -> Option<String> {
    let file = nsh_updater::notes_for(&available.localized_notes, locale)?;
    let bytes = get_bytes(agent, &file.url, MAX_META_BYTES).ok()?;
    nsh_updater::open_notes(file, bytes).ok()
}

fn get_bytes(agent: &ureq::Agent, url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let response = agent
        .get(url)
        .call()
        .map_err(|err| format!("{url}: {err}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("{url}: HTTP {status}"));
    }
    let mut reader = response.into_body().into_reader();
    let mut bytes = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|err| format!("{url}: {err}"))?;
        if n == 0 {
            break;
        }
        if bytes.len().saturating_add(n) > max_bytes {
            return Err(format!("{url}: 响应体积超过限制"));
        }
        bytes.extend_from_slice(&buf[..n]);
    }
    Ok(bytes)
}

/// 每次更新请求现建 `ureq::Agent`，确保实时跟随系统代理开关与端口变化。
fn build_agent() -> (ureq::Agent, String) {
    let proxy = resolve_proxy();
    let desc = match &proxy {
        Some(p) => format!(
            "{}://{}:{}",
            p.protocol(),
            p.host(),
            p.port()
        ),
        None => "direct".to_string(),
    };
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .proxy(proxy)
        .max_redirects(MAX_REDIRECTS)
        .max_redirects_will_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(RECV_RESPONSE_TIMEOUT))
        .user_agent(format!("yugutou_tool/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    (agent, desc)
}

/// 解析当前生效代理：环境变量优先，其次 Windows 系统代理。
fn resolve_proxy() -> Option<ureq::Proxy> {
    if let Some(proxy) = proxy_from_env() {
        return Some(proxy);
    }
    #[cfg(windows)]
    {
        windows_system_proxy()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 从环境变量读取代理（`HTTPS_PROXY` 优先，其次 `ALL_PROXY` / `HTTP_PROXY`），同时应用 `NO_PROXY`。
fn proxy_from_env() -> Option<ureq::Proxy> {
    const VARS: &[&str] = &[
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ];
    let no_proxy = std::env::var("NO_PROXY")
        .or_else(|_| std::env::var("no_proxy"))
        .ok();
    for key in VARS {
        let Ok(raw) = std::env::var(key) else {
            continue;
        };
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        if let Some(proxy) = build_proxy_with_bypass(raw, no_proxy.as_deref()) {
            return Some(proxy);
        }
    }
    None
}

#[cfg(windows)]
const INTERNET_SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

/// 读取 Windows 系统代理（`HKCU\...\Internet Settings` 的 `ProxyEnable` / `ProxyServer` / `ProxyOverride`）。
#[cfg(windows)]
fn windows_system_proxy() -> Option<ureq::Proxy> {
    let key = windows_registry::CURRENT_USER
        .open(INTERNET_SETTINGS_KEY)
        .ok()?;
    let enabled = key.get_u32("ProxyEnable").ok().is_some_and(|v| v == 1);
    if !enabled {
        if let Ok(pac) = key.get_string("AutoConfigURL") {
            if !pac.trim().is_empty() {
                app_log::warn(&format!(
                    "updater: 检测到系统配置了 PAC 自动代理（{}），当前仅支持手动系统代理或环境变量代理，将尝试直连",
                    pac.trim()
                ));
            }
        }
        return None;
    }
    let server = key.get_string("ProxyServer").ok()?;
    let bypass = key.get_string("ProxyOverride").ok();
    parse_windows_proxy(&server, bypass.as_deref())
}

/// 解析 Windows `ProxyServer` 与 `ProxyOverride` 字段，构造 `ureq::Proxy`。
///
/// 支持：
/// - 单一地址：`127.0.0.1:7897`、`http://127.0.0.1:7897`、`socks5://127.0.0.1:7897`
/// - 分协议表：`http=127.0.0.1:7890;https=127.0.0.1:7890;socks=127.0.0.1:7891`
///   （更新请求全为 HTTPS，优先取 `https=`，其次 `http=`，再次 `socks=`）
fn parse_windows_proxy(proxy_server: &str, proxy_override: Option<&str>) -> Option<ureq::Proxy> {
    let url = select_windows_proxy_url(proxy_server)?;
    build_proxy_with_bypass(&url, proxy_override)
}

fn select_windows_proxy_url(proxy_server: &str) -> Option<String> {
    let raw = proxy_server.trim();
    if raw.is_empty() {
        return None;
    }
    if !raw.contains('=') {
        return normalize_proxy_endpoint(raw, false);
    }

    let mut https_ep: Option<&str> = None;
    let mut http_ep: Option<&str> = None;
    let mut socks_ep: Option<&str> = None;

    for entry in raw.split(';') {
        let entry = entry.trim();
        let Some((scheme, endpoint)) = entry.split_once('=') else {
            continue;
        };
        let scheme = scheme.trim();
        let endpoint = endpoint.trim();
        if endpoint.is_empty() {
            continue;
        }
        if scheme.eq_ignore_ascii_case("https") {
            https_ep = Some(endpoint);
        } else if scheme.eq_ignore_ascii_case("http") {
            http_ep = Some(endpoint);
        } else if scheme.eq_ignore_ascii_case("socks") {
            socks_ep = Some(endpoint);
        }
    }

    // Windows 分协议配置里 `https=host:port` 表示“供 HTTPS 流量使用的 HTTP CONNECT 代理”，
    // 连接代理本身走明文 HTTP，而非 HTTPS-to-proxy。
    if let Some(ep) = https_ep.or(http_ep) {
        return normalize_proxy_endpoint(ep, false);
    }
    if let Some(ep) = socks_ep {
        return normalize_proxy_endpoint(ep, true);
    }
    None
}

fn normalize_proxy_endpoint(endpoint: &str, is_socks: bool) -> Option<String> {
    let ep = endpoint.trim();
    if ep.is_empty() {
        return None;
    }
    if let Some((scheme, rest)) = ep.split_once("://") {
        if rest.trim().is_empty() {
            return None;
        }
        if scheme.eq_ignore_ascii_case("socks") {
            // `socks://` 默认转为 `socks5h://`，交由代理侧解析域名，避免本地 DNS 污染。
            return Some(format!("socks5h://{rest}"));
        }
        return Some(ep.to_string());
    }
    if is_socks {
        Some(format!("socks5h://{ep}"))
    } else {
        Some(format!("http://{ep}"))
    }
}

fn build_proxy_with_bypass(proxy_url: &str, bypass_list: Option<&str>) -> Option<ureq::Proxy> {
    let normalized = normalize_proxy_endpoint(proxy_url, false)?;
    let parsed = ureq::Proxy::new(&normalized).ok()?;
    let mut builder = ureq::Proxy::builder(parsed.protocol())
        .host(parsed.host())
        .port(parsed.port())
        .resolve_target(parsed.resolve_target());
    if let Some(username) = parsed.username() {
        builder = builder.username(username);
    }
    if let Some(password) = parsed.password() {
        builder = builder.password(password);
    }
    if let Some(bypass) = bypass_list {
        for item in bypass.split([';', ',']) {
            let item = item.trim();
            if item.is_empty() || item.eq_ignore_ascii_case("<local>") {
                continue;
            }
            builder = builder.no_proxy(item);
        }
    }
    builder.build().ok()
}

#[cfg(test)]
mod tests {
    use super::{parse_windows_proxy, select_windows_proxy_url};
    use ureq::ProxyProtocol;

    #[test]
    fn parses_plain_host_port_proxy_server() {
        let proxy = parse_windows_proxy("127.0.0.1:7897", None).unwrap();
        assert_eq!(proxy.protocol(), ProxyProtocol::Http);
        assert_eq!(proxy.host(), "127.0.0.1");
        assert_eq!(proxy.port(), 7897);
    }

    #[test]
    fn parses_per_scheme_proxy_server_preferring_https() {
        let server = "http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:7892";
        assert_eq!(
            select_windows_proxy_url(server).as_deref(),
            Some("http://127.0.0.1:7891")
        );
        let proxy = parse_windows_proxy(server, None).unwrap();
        assert_eq!(proxy.protocol(), ProxyProtocol::Http);
        assert_eq!(proxy.host(), "127.0.0.1");
        assert_eq!(proxy.port(), 7891);
    }

    #[test]
    fn falls_back_to_http_or_socks_in_per_scheme_proxy_server() {
        let http_only = parse_windows_proxy("http=127.0.0.1:8080", None).unwrap();
        assert_eq!(http_only.protocol(), ProxyProtocol::Http);
        assert_eq!(http_only.port(), 8080);

        let socks_only = parse_windows_proxy("socks=127.0.0.1:1080", None).unwrap();
        assert_eq!(socks_only.protocol(), ProxyProtocol::Socks5h);
        assert_eq!(socks_only.port(), 1080);
        assert!(!socks_only.resolve_target());
    }

    #[test]
    fn preserves_explicit_scheme_and_upgrades_generic_socks() {
        let socks5 = parse_windows_proxy("socks5://127.0.0.1:1080", None).unwrap();
        assert_eq!(socks5.protocol(), ProxyProtocol::Socks5);
        assert_eq!(socks5.port(), 1080);

        let socks = parse_windows_proxy("socks://127.0.0.1:1080", None).unwrap();
        assert_eq!(socks.protocol(), ProxyProtocol::Socks5h);
        assert_eq!(socks.port(), 1080);
    }

    #[test]
    fn applies_windows_proxy_override_bypass_list() {
        let bypass = "localhost;127.*;192.168.*;*.local;<local>";
        let proxy = parse_windows_proxy("127.0.0.1:7897", Some(bypass)).unwrap();
        let github: ureq::http::Uri = "https://github.com/wjyugutou/mouse_tool".parse().unwrap();
        let local: ureq::http::Uri = "https://127.0.0.1/latest.json".parse().unwrap();
        let lan: ureq::http::Uri = "https://box.local/latest.json".parse().unwrap();
        assert!(!proxy.is_no_proxy(&github));
        assert!(proxy.is_no_proxy(&local));
        assert!(proxy.is_no_proxy(&lan));
    }

    #[test]
    fn rejects_empty_or_invalid_proxy_server() {
        assert!(parse_windows_proxy("", None).is_none());
        assert!(parse_windows_proxy("   ", None).is_none());
        assert!(parse_windows_proxy("ftp=127.0.0.1:2121", None).is_none());
    }
}
