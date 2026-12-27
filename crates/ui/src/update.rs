//! Desktop only. Keep the mobile parser and transport untouched.
//! A check only returns an offer. A single click downloads, verifies and starts
//! the native installer. There is no in-app confirmation or automatic install.
use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use uulan_core::update::{self, Channel, Update};

pub const DESKTOP_FEED: &str = "https://api.github.com/repos/Cai2w/linkx/releases?per_page=40";
const RELEASES: &str = "https://github.com/Cai2w/linkx/releases";
pub const FIRST_DELAY: Duration = Duration::from_secs(30);
pub const INTERVAL: Duration = Duration::from_secs(6 * 3600);
const SUMS: &str = "SHA256SUMS";
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum InstallStage {
    #[default]
    Idle,
    Downloading,
    Verifying,
    Launching,
    Launched(String),
    Error(String),
}

impl InstallStage {
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Downloading | Self::Verifying | Self::Launching)
    }
}

fn package_name(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("linkx-macos-arm64.pkg"),
        ("windows", "x86_64") => Some("linkx-windows-x64-setup.exe"),
        _ => None,
    }
}

fn platform_package() -> Option<&'static str> {
    package_name(std::env::consts::OS, std::env::consts::ARCH)
}

// Never pass through a caller-supplied page, filename, or download URL.
pub fn release_page(u: &Update) -> Option<String> {
    let numbers: Vec<_> = u.version.split('.').collect();
    if u.nightly || numbers.len() != 3 || !numbers.iter().all(|v| v.parse::<u32>().is_ok_and(|n| n.to_string() == *v)) {
        return None;
    }
    let page = format!("{RELEASES}/tag/v{}", u.version);
    (u.url == page).then_some(page)
}

fn parse_feed(json: &str) -> Result<Option<Update>, String> {
    let result = update::check(json, Channel::Desktop, env!("CARGO_PKG_VERSION"))
        .map_err(|_| "无法读取 LinkX 发布列表，请稍后重试。".to_owned())?;
    if result.as_ref().is_some_and(|u| release_page(u).is_none()) {
        return Err("版本或发布地址与 LinkX 不匹配。".into());
    }
    Ok(result)
}

fn asset_url(u: &Update, name: &str) -> Option<String> {
    release_page(u)?;
    let expected = format!("{RELEASES}/download/v{}/{name}", u.version);
    let mut matches = u.assets.iter().filter(|a| a.name == name);
    (matches.next()?.url == expected && matches.next().is_none()).then_some(expected)
}

pub fn can_auto_install(u: &Update) -> bool {
    platform_package().is_some_and(|name| asset_url(u, name).is_some() && asset_url(u, SUMS).is_some())
}

pub fn tray_label(u: &Update) -> String {
    if can_auto_install(u) {
        format!("更新到 LinkX {}…", u.version)
    } else {
        format!("查看 LinkX {} 发布页…", u.version)
    }
}

/// The actual system interface is replaced entirely for offscreen checks.
pub trait Backend: Send + Sync {
    fn releases(&self, endpoint: &str) -> Result<String, String>;
    fn checksums(&self, url: &str) -> Result<String, String>;
    fn download(&self, url: &str, output: File) -> Result<(), String>;
    fn launch(&self, file: &Path) -> Result<String, String>;
}

pub(crate) struct System;

fn curl(timeout: u32, max_bytes: u64, follow_assets: bool) -> Command {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut c = Command::new(Path::new(&root).join(r"System32\curl.exe"));
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args([
        "--disable",
        "--proto",
        "=https",
        "--fail",
        "--silent",
        "--show-error",
        "--user-agent",
        "LinkX-updater",
        "--connect-timeout",
        "15",
        "--max-time",
    ])
    .arg(timeout.to_string())
    .arg("--max-filesize")
    .arg(max_bytes.to_string())
    .stdin(Stdio::null());
    if follow_assets {
        // GitHub redirects release assets to temporary HTTPS storage URLs.
        cmd.args(["--location", "--proto-redir", "=https", "--max-redirs", "5"]);
    }
    cmd
}

fn read_text(mut cmd: Command, url: &str, limit: usize) -> Result<String, String> {
    let output = cmd.arg(url).output().map_err(|_| "无法启动系统下载工具。")?;
    if !output.status.success() || output.stdout.len() > limit {
        return Err("无法获取 LinkX 发布信息，请检查网络或稍后重试。".into());
    }
    String::from_utf8(output.stdout).map_err(|_| "发布文件格式无效。".into())
}

impl Backend for System {
    fn releases(&self, endpoint: &str) -> Result<String, String> {
        let mut cmd = curl(20, 8 << 20, false);
        cmd.args(["--header", "Accept: application/vnd.github+json"]);
        read_text(cmd, endpoint, 8 << 20)
    }

    fn checksums(&self, url: &str) -> Result<String, String> {
        read_text(curl(30, 1 << 20, true), url, 1 << 20)
    }

    fn download(&self, url: &str, output: File) -> Result<(), String> {
        let status = curl(600, MAX_PACKAGE, true)
            .arg(url)
            .stdout(output)
            .stderr(Stdio::null())
            .status()
            .map_err(|_| "无法启动系统下载工具。")?;
        if !status.success() {
            return Err("下载未完成，请检查网络和磁盘空间后重试。".into());
        }
        Ok(())
    }

    fn launch(&self, path: &Path) -> Result<String, String> {
        launch_installer(path)
    }
}

pub fn check_now(io: &dyn Backend) -> Result<Option<Update>, String> {
    parse_feed(&io.releases(DESKTOP_FEED)?)
}

// The release workflow uses plain basenames, with one entry per asset.
// Reject ambiguous duplicates and paths instead of matching only a suffix.
fn expected_hash(sums: &str, name: &str) -> Result<String, String> {
    let mut entries = sums.lines().filter(|line| {
        let mut fields = line.split_ascii_whitespace();
        let _ = fields.next();
        fields.next().is_some_and(|n| n.strip_prefix('*').unwrap_or(n) == name) && fields.next().is_none()
    });
    let hash = entries.next().and_then(|line| update::parse_sha256(line, name));
    hash.filter(|_| entries.next().is_none())
        .ok_or_else(|| "校验清单缺少唯一有效的安装包记录。".into())
}

fn verify_file(path: &Path, hash: &str) -> Result<(), String> {
    let info = fs::symlink_metadata(path).map_err(|_| "找不到下载的安装包，请重试。")?;
    if !info.is_file() || !(1..=MAX_PACKAGE).contains(&info.len()) {
        return Err("安装包类型或大小不正确。".into());
    }
    let file = File::open(path).map_err(|_| "无法读取安装包。")?;
    let actual = update::sha256_hex(file).map_err(|_| "无法校验安装包。")?;
    if actual != hash {
        return Err("安装包 SHA-256 校验不一致，已停止更新。".into());
    }
    Ok(())
}

pub fn download_and_launch(u: &Update, io: &dyn Backend, on_stage: impl FnMut(InstallStage)) -> Result<String, String> {
    let name = platform_package().ok_or("当前系统没有匹配的安装包。")?;
    install_for(u, name, io, on_stage)
}

fn install_for(
    u: &Update,
    name: &'static str,
    io: &dyn Backend,
    mut on_stage: impl FnMut(InstallStage),
) -> Result<String, String> {
    let url = asset_url(u, name).ok_or("发布页没有匹配的 LinkX 安装包。")?;
    let sums = asset_url(u, SUMS).ok_or("未找到 LinkX 校验清单。")?;
    let dir = tempfile::Builder::new()
        .prefix("linkx-update-")
        .tempdir()
        .map_err(|_| "无法创建更新临时目录。")?;
    let file = dir.path().join(name);
    let part = dir.path().join(format!("{name}.part"));
    let output = File::create_new(&part).map_err(|_| "无法创建临时安装包。")?;
    on_stage(InstallStage::Downloading);
    io.download(&url, output)?;
    on_stage(InstallStage::Verifying);
    let hash = expected_hash(&io.checksums(&sums)?, name)?;
    verify_file(&part, &hash)?;
    fs::rename(&part, &file).map_err(|_| "无法保存安装包。")?;
    on_stage(InstallStage::Launching);
    let message = io.launch(&file)?;
    // Both native launches are asynchronous. The installer still needs this file.
    // Every failure (including denied elevation) drops the private temporary directory.
    let _ = dir.keep();
    Ok(message)
}

#[cfg(target_os = "macos")]
fn launch_installer(path: &Path) -> Result<String, String> {
    let status = Command::new("/usr/bin/open")
        .arg(path)
        .status()
        .map_err(|e| format!("无法打开安装器：{e}"))?;
    if !status.success() {
        return Err("打开系统安装器失败，可点击「发布页」手动下载".into());
    }
    Ok("已打开 macOS 安装器，请按提示完成安装。".into())
}

#[cfg(windows)]
fn launch_installer(path: &Path) -> Result<String, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }
    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }
    let verb = wide(OsStr::new("runas"));
    let file = wide(path.as_os_str());
    let params = wide(OsStr::new("/S"));
    // SW_HIDE = 0：静默升级，linkx-windows-x64-setup.exe 会停掉旧进程、更新驱动和服务，并以普通权限重启 LinkX。
    let rc = unsafe { ShellExecuteW(0, verb.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), 0) };
    if rc > 32 {
        Ok("已启动 Windows 安装程序，完成后将重新打开 LinkX。".into())
    } else if rc == 5 {
        Err("已取消管理员授权，未开始安装".into())
    } else {
        Err(format!("启动安装程序失败（错误码 {rc}），可点击「发布页」手动下载"))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn launch_installer(_path: &Path) -> Result<String, String> {
    Err("当前系统不支持自动安装，请前往发布页手动下载".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::Mutex;
    use uulan_core::update::Asset;

    const MAC: &str = "linkx-macos-arm64.pkg";
    const WIN: &str = "linkx-windows-x64-setup.exe";
    const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn release(version: &str) -> String {
        format!(r#"{{"tag_name":"v{version}","html_url":"{RELEASES}/tag/v{version}"}}"#)
    }

    fn offer() -> Update {
        let mut u = parse_feed(&format!("[{}]", release("1.2.3"))).unwrap().unwrap();
        u.assets = [MAC, WIN, SUMS]
            .map(|n| Asset {
                name: n.into(),
                url: format!("{RELEASES}/download/v1.2.3/{n}"),
            })
            .to_vec();
        u
    }

    #[derive(Default)]
    struct Fake {
        sums: Option<String>,
        fail_download: bool,
        deny: bool,
        calls: Mutex<Vec<String>>,
    }

    impl Fake {
        fn record(&self, call: &str) {
            self.calls.lock().unwrap().push(call.into());
        }
    }

    impl Backend for Fake {
        fn releases(&self, endpoint: &str) -> Result<String, String> {
            assert_eq!(endpoint, "https://api.github.com/repos/Cai2w/linkx/releases?per_page=40");
            self.record("feed");
            Ok(format!("[{}]", release("1.2.3")))
        }
        fn download(&self, url: &str, mut output: File) -> Result<(), String> {
            self.record(url);
            output.write_all(b"abc").unwrap();
            if self.fail_download {
                Err("interrupted".into())
            } else {
                Ok(())
            }
        }
        fn checksums(&self, url: &str) -> Result<String, String> {
            assert_eq!(url, format!("{RELEASES}/download/v1.2.3/SHA256SUMS"));
            self.record("sums");
            Ok(self
                .sums
                .clone()
                .unwrap_or_else(|| format!("{DIGEST}  {MAC}\n{DIGEST} *{WIN}\r\n")))
        }
        fn launch(&self, file: &Path) -> Result<String, String> {
            self.record("launch");
            assert_eq!(fs::read(file).unwrap(), b"abc");
            if self.deny {
                return Err("已取消管理员授权，未开始安装".into());
            }
            let name = file.file_name().unwrap().to_str().unwrap().to_owned();
            // No native launch in these tests. Delete only the synthetic test package.
            fs::remove_file(file).unwrap();
            fs::remove_dir(file.parent().unwrap()).unwrap();
            Ok(name)
        }
    }

    #[test]
    fn single_channel_ignores_same_older_nightly_and_prereleases() {
        let list = format!(
            r#"[{},{},{},{{"tag_name":"nightly","html_url":"ignored"}},
            {{"tag_name":"v99.0.0","draft":true,"html_url":"ignored"}},
            {{"tag_name":"v88.0.0","prerelease":true,"html_url":"ignored"}}]"#,
            release(env!("CARGO_PKG_VERSION")),
            release("0.0.1"),
            release("95.0.0-beta.1")
        );
        assert_eq!(parse_feed(&list).unwrap(), None);
    }

    #[test]
    fn stable_versions_are_compared_numerically() {
        let json = format!("[{},{}]", release("9.2.10"), release("9.2.9"));
        assert_eq!(parse_feed(&json).unwrap().unwrap().version, "9.2.10");
    }

    #[test]
    fn check_only_fetches_linkx_metadata() {
        let io = Fake::default();
        assert_eq!(check_now(&io).unwrap().unwrap().url, format!("{RELEASES}/tag/v1.2.3"));
        assert_eq!(*io.calls.lock().unwrap(), ["feed"]);
    }

    #[test]
    fn bad_metadata_and_foreign_pages_are_rejected() {
        for data in [
            "not json",
            "{}",
            r#"[{"tag_name":"v9.0.0","html_url":"https://github.com/jizizr/uulan/releases/tag/v9.0.0"}]"#,
        ] {
            assert!(parse_feed(data).is_err());
        }
        let mut u = offer();
        u.url += "?target=wrong";
        assert!(release_page(&u).is_none() && !can_auto_install(&u));
    }

    #[test]
    fn platforms_are_not_interchangeable() {
        assert_eq!(package_name("macos", "aarch64"), Some(MAC));
        assert_eq!(package_name("windows", "x86_64"), Some(WIN));
        assert!(package_name("macos", "x86_64").is_none());
        assert!(package_name("windows", "aarch64").is_none());
        let mut u = offer();
        u.assets.retain(|a| a.name != MAC);
        assert!(asset_url(&u, MAC).is_none());
        assert!(asset_url(&u, WIN).is_some());
    }

    #[test]
    fn missing_or_ambiguous_assets_only_allow_the_release_page() {
        let io = Fake::default();
        for index in [0, 1, 2] {
            for duplicate in [false, true] {
                let mut u = offer();
                if duplicate {
                    u.assets.push(u.assets[index].clone());
                } else {
                    u.assets.remove(index);
                }
                let name = if index == 1 { WIN } else { MAC };
                assert!(install_for(&u, name, &io, |_| panic!()).is_err());
                assert!(release_page(&u).is_some());
            }
        }
        assert!(io.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn reject_wrong_product_tag_filename_host_or_scheme() {
        let io = Fake::default();
        for (from, to) in [
            ("https:", "http:"),
            ("Cai2w/linkx", "jizizr/uulan"),
            ("v1.2.3", "v1.2.4"),
            ("github.com/", "example.invalid/"),
            ("linkx-", "uulan-"),
            ("SHA256SUMS", "other"),
        ] {
            let mut u = offer();
            for a in &mut u.assets {
                a.url = a.url.replace(from, to);
            }
            assert!(install_for(&u, MAC, &io, |_| panic!()).is_err());
            assert!(!can_auto_install(&u));
        }
        assert!(io.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn corrupt_or_missing_checksums_never_launch() {
        for data in [
            String::new(),
            format!("{DIGEST}  {WIN}"),
            format!("{DIGEST}  dir/{MAC}"),
            format!("{}  {MAC}", "0".repeat(64)),
            format!("{DIGEST}  {MAC}\n{DIGEST}  {MAC}"),
        ] {
            let io = Fake {
                sums: Some(data),
                ..Default::default()
            };
            let mut steps = vec![];
            assert!(install_for(&offer(), MAC, &io, |s| steps.push(s)).is_err());
            assert_eq!(steps, [InstallStage::Downloading, InstallStage::Verifying]);
            assert!(!io.calls.lock().unwrap().iter().any(|s| s == "launch"));
        }
    }

    #[test]
    fn tray_label_matches_the_available_action() {
        let mut u = offer();
        if platform_package().is_some() {
            assert_eq!(tray_label(&u), "更新到 LinkX 1.2.3…");
        }
        u.assets.clear();
        assert_eq!(tray_label(&u), "查看 LinkX 1.2.3 发布页…");
    }

    #[test]
    fn interrupted_download_never_verifies_or_launches() {
        let io = Fake {
            fail_download: true,
            ..Default::default()
        };
        assert!(install_for(&offer(), WIN, &io, |_| {}).is_err());
        assert_eq!(io.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn one_click_hands_off_once_after_verification_on_both_platforms() {
        for name in [MAC, WIN] {
            let io = Fake::default();
            let mut stages = vec![];
            assert_eq!(install_for(&offer(), name, &io, |s| stages.push(s)).unwrap(), name);
            assert_eq!(
                stages,
                [InstallStage::Downloading, InstallStage::Verifying, InstallStage::Launching]
            );
            assert_eq!(
                *io.calls.lock().unwrap(),
                [format!("{RELEASES}/download/v1.2.3/{name}"), "sums".into(), "launch".into()]
            );
        }
    }

    #[test]
    fn denied_windows_elevation_is_reported_without_retrying() {
        let io = Fake {
            deny: true,
            ..Default::default()
        };
        let error = install_for(&offer(), WIN, &io, |_| {}).unwrap_err();
        assert!(error.contains("取消管理员授权"));
        assert_eq!(io.calls.lock().unwrap().iter().filter(|s| *s == "launch").count(), 1);
    }
}
