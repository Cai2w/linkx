//! Isolated component checks for the LinkX desktop identity. Uses the actual GPUI layout
//! with in-memory events. No application startup, real screens, host or installer.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use uulan_core::config::{Appearance, Clarity, Config};
    use uulan_core::proto::{OS_MAC, OS_WINDOWS};
    use uulan_core::second_screen::{Peer, Side};
    use uulan_ui::{AppState, HostBackend, MainView, Page};

    use std::io::Write;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use uulan_ui::{InstallStage, Msg, PreviewUpdates, TrayCmd};

    // 模拟版本始终比当前版本高一个补丁号，避免升级后把更新用例变成同版检查。
    fn preview_version() -> String {
        let patch = env!("CARGO_PKG_VERSION_PATCH").parse::<u32>().unwrap() + 1;
        format!("{}.{}.{patch}", env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"))
    }

    #[derive(Default)]
    struct FakeFeed {
        checks: AtomicUsize,
        downloads: AtomicUsize,
        launches: AtomicUsize,
        deny: AtomicBool,
        held: AtomicBool,
        offline: AtomicBool,
        missing: AtomicBool,
    }
    impl PreviewUpdates for FakeFeed {
        fn releases(&self, endpoint: &str) -> Result<String, String> {
            assert_eq!(endpoint, "https://api.github.com/repos/Cai2w/linkx/releases?per_page=40");
            self.checks.fetch_add(1, SeqCst);
            if self.offline.load(SeqCst) {
                return Err("网络不可用，请稍后重试。".into());
            }
            let version = preview_version();
            let assets = if self.missing.load(SeqCst) {
                String::new()
            } else {
                format!(r#"{{"name":"linkx-macos-arm64.pkg","browser_download_url":"https://github.com/Cai2w/linkx/releases/download/v{version}/linkx-macos-arm64.pkg"}},
                   {{"name":"SHA256SUMS","browser_download_url":"https://github.com/Cai2w/linkx/releases/download/v{version}/SHA256SUMS"}}"#)
            };
            Ok(format!(
                r#"[{{"tag_name":"v{version}","html_url":"https://github.com/Cai2w/linkx/releases/tag/v{version}",
                "body":"- 改善小窗口的文字显示效果。\n- 修复部分设备重新连接时的显示问题。","assets":[{assets}]}}]"#
            ))
        }
        fn checksums(&self, url: &str) -> Result<String, String> {
            assert_eq!(url, format!("https://github.com/Cai2w/linkx/releases/download/v{}/SHA256SUMS", preview_version()));
            Ok("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  linkx-macos-arm64.pkg\n".into())
        }
        fn download(&self, url: &str, mut output: std::fs::File) -> Result<(), String> {
            assert_eq!(
                url,
                format!("https://github.com/Cai2w/linkx/releases/download/v{}/linkx-macos-arm64.pkg", preview_version())
            );
            self.downloads.fetch_add(1, SeqCst);
            let until = std::time::Instant::now() + Duration::from_secs(8);
            while self.held.load(SeqCst) {
                assert!(std::time::Instant::now() < until);
                std::thread::sleep(Duration::from_millis(5));
            }
            output.write_all(b"abc").unwrap();
            Ok(())
        }
        fn launch(&self, file: &std::path::Path) -> Result<String, String> {
            assert_eq!(std::fs::read(file).unwrap(), b"abc");
            self.launches.fetch_add(1, SeqCst);
            if self.deny.load(SeqCst) {
                return Err("已取消管理员授权，未开始安装".into());
            }
            std::fs::remove_file(file).unwrap();
            std::fs::remove_dir(file.parent().unwrap()).unwrap();
            Ok("测试已拦截安装请求。".into())
        }
    }
    #[derive(Default)]
    struct Mock(Mutex<Vec<bool>>);
    impl HostBackend for Mock {
        fn start(&self, _: u16, _: &str, _: Box<dyn Fn(Option<Peer>) + Send + Sync>) -> anyhow::Result<()> {
            panic!("no host")
        }
        fn move_second_screen(&self, _: Side) {
            panic!("no display")
        }
        fn stop(&self) {
            panic!("no host")
        }
        fn disconnect(&self) {
            panic!("no connections")
        }
        fn set_password(&self, _: &str) {
            panic!("no credentials")
        }
        fn set_keep_source_resolution(&self, on: bool) {
            self.0.lock().unwrap().push(on);
        }
        fn has_web(&self) -> bool {
            true
        }
    }

    // Use a new, empty working directory. All preferences belong to this mock.
    let dir = std::path::PathBuf::from("synthetic-data");
    std::fs::create_dir(&dir).expect("run in a new test directory");
    uulan_core::config::set_config_dir(dir);
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(uulan_ui::AppAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        uulan_ui::theme_init(cx);
        uulan_ui::theme_apply(Appearance::Light, cx);
    });
    let mock = Arc::new(Mock::default());
    let platform = uulan_ui::Platform {
        device_name: "LinkX Test Mac".into(),
        os: uulan_core::proto::OS_MAC,
        hevc_available: Arc::new(|| false),
        run_session: Arc::new(|_, _| panic!("no viewer")),
        host: Some(mock.clone()),
        session_command: None,
        diagnostics: Arc::new(uulan_ui::Diagnostics::default),
    };
    let state = cx.update(|cx| cx.new(|cx| AppState::new_offline(platform, Config::default(), vec![], cx)));
    let open = |cx: &mut HeadlessAppContext, width: f32, height: f32| {
        cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| MainView::new(state.clone(), window, cx)),
            )
        })
        .expect("headless window")
        .0
    };
    let handle = open(&mut cx, 980., 700.);
    let render = |cx: &mut HeadlessAppContext| {
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| w.render_frame(cx)).unwrap();
    };
    let click = |cx: &mut HeadlessAppContext, id: &'static str| {
        cx.update_window(handle, |_, w, cx| w.click(id, cx)).unwrap();
        render(cx);
    };
    let capture = |cx: &mut HeadlessAppContext, name: &str| {
        cx.capture_screenshot(handle)
            .expect("offscreen")
            .save(format!("{name}.png"))
            .unwrap();
    };
    let page = |cx: &mut HeadlessAppContext, page| {
        cx.update(|cx| {
            state.update(cx, |s, cx| {
                s.page = page;
                cx.notify();
            })
        });
        render(cx);
    };
    let has = |cx: &mut HeadlessAppContext, id: &'static str| {
        cx.update_window(handle, |_, w, _| w.try_find(id).is_some()).unwrap()
    };
    page(&mut cx, Page::Devices);
    capture(&mut cx, "devices");
    page(&mut cx, Page::Screen);
    capture(&mut cx, "screen");
    page(&mut cx, Page::Settings);
    capture(&mut cx, "settings");
    println!("PASS pages.devices-screen-settings");
    // 切换模拟的控制端平台。主窗口与会话菜单应读写同一个配置字段。
    assert!(cx.update_window(handle, |_, w, _| w.try_find(("clarity-choice", 0usize)).is_none()).unwrap());
    let platform_os = |cx: &mut HeadlessAppContext, os| {
        cx.update(|cx| state.update(cx, |s, cx| {
            s.platform.os = os;
            cx.notify();
        }));
        render(cx);
    };
    platform_os(&mut cx, OS_WINDOWS);
    assert_eq!(cx.update(|cx| state.read(cx).cfg.settings.clarity), Clarity::Light);
    for (ix, expected) in [(0usize, Clarity::Off), (2, Clarity::Adaptive), (1, Clarity::Light)] {
        cx.update_window(handle, |_, w, cx| w.click(("clarity-choice", ix), cx)).unwrap();
        render(&mut cx);
        assert_eq!(Config::load().settings.clarity, expected);
    }
    let before = Config::load().settings;
    let mut after = before.clone();
    after.clarity = Clarity::Adaptive;
    let tx = cx.update(|cx| state.read(cx).sender());
    tx.unbounded_send(Msg::SettingsSaved(0, before, after)).unwrap();
    render(&mut cx);
    assert_eq!(cx.update(|cx| state.read(cx).cfg.settings.clarity), Clarity::Adaptive);
    assert_eq!(Config::load().settings.clarity, Clarity::Adaptive);
    capture(&mut cx, "settings-windows-clarity");
    platform_os(&mut cx, OS_MAC);
    println!("PASS settings.windows-clarity");
    page(&mut cx, Page::About);
    assert!(has(&mut cx, "copy-license"));
    assert!(has(&mut cx, "check-updates"));
    for id in ["update-open", "update-install", "about-update-install"] {
        assert!(!has(&mut cx, id));
    }
    let about = open(&mut cx, 980., 975.);
    cx.run_until_parked();
    cx.update_window(about, |_, w, cx| w.render_frame(cx)).unwrap();
    cx.capture_screenshot(about).unwrap().save("about.png").unwrap();
    println!("PASS about.license-and-update-check");
    page(&mut cx, Page::Host);
    let toggle = "host-keep-source-resolution";
    assert!(has(&mut cx, toggle));
    assert!(!Config::load().host.keep_source_resolution);
    click(&mut cx, toggle);
    assert!(Config::load().host.keep_source_resolution);
    cx.advance_clock(Duration::from_millis(350));
    render(&mut cx);
    capture(&mut cx, "host");
    println!("PASS host.keep-source-saved");
    click(&mut cx, toggle);
    assert!(!Config::load().host.keep_source_resolution);
    assert_eq!(*mock.0.lock().unwrap(), vec![true, false]);
    assert!(cx.update(|cx| state.read(cx).local_addresses().is_empty()));
    println!("PASS host.switch-and-isolation");
    let feed = Arc::new(FakeFeed::default());
    let settle = |cx: &mut HeadlessAppContext| {
        for _ in 0..500 {
            render(cx);
            if cx.update(|cx| {
                let u = &state.read(cx).update;
                !u.checking && !u.install.is_busy()
            }) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timeout waiting for mock");
    };
    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.host_peer = Some(Peer {
                text: "模拟会话".into(),
                second_screen: None,
            });
            s.preview_updates(feed.clone(), cx);
        })
    });
    render(&mut cx);
    cx.advance_clock(Duration::from_secs(29));
    render(&mut cx);
    assert_eq!(feed.checks.load(SeqCst), 0);
    cx.advance_clock(Duration::from_secs(1));
    settle(&mut cx);
    assert_eq!(feed.checks.load(SeqCst), 1);
    cx.advance_clock(Duration::from_secs(6 * 3600));
    settle(&mut cx);
    assert_eq!(feed.checks.load(SeqCst), 2);
    assert_eq!(feed.downloads.load(SeqCst), 0);
    println!("PASS updates.30-seconds-six-hours-no-auto-download");

    page(&mut cx, Page::About);
    assert!(has(&mut cx, "about-update-install") && has(&mut cx, "about-update-open"));
    assert!(!has(&mut cx, "update-install"));
    capture(&mut cx, "available");
    feed.offline.store(true, SeqCst);
    click(&mut cx, "check-updates");
    settle(&mut cx);
    assert!(cx.update(|cx| state.read(cx).update.error.is_some()));
    feed.offline.store(false, SeqCst);
    feed.missing.store(true, SeqCst);
    click(&mut cx, "check-updates");
    settle(&mut cx);
    assert!(cx.update(|cx| state.read(cx).update.error.is_none()));
    assert!(!has(&mut cx, "about-update-open"));
    click(&mut cx, "about-update-install");
    assert_eq!(feed.downloads.load(SeqCst), 0);
    println!("PASS updates.manual-retry-and-page-only");
    feed.missing.store(false, SeqCst);
    click(&mut cx, "check-updates");
    settle(&mut cx);
    page(&mut cx, Page::Devices);
    capture(&mut cx, "banner");
    feed.held.store(true, SeqCst);
    click(&mut cx, "update-install");
    let tx = cx.update(|cx| state.read(cx).sender());
    tx.unbounded_send(Msg::Tray(TrayCmd::OpenUpdate)).unwrap();
    render(&mut cx);
    assert!(cx.update(|cx| state.read(cx).update.install.is_busy()));
    feed.held.store(false, SeqCst);
    settle(&mut cx);
    assert_eq!(feed.launches.load(SeqCst), 1);
    assert_eq!(feed.downloads.load(SeqCst), 1);
    println!("PASS updates.banner-one-click-and-busy-tray");
    page(&mut cx, Page::About);
    feed.deny.store(true, SeqCst);
    click(&mut cx, "about-update-install");
    settle(&mut cx);
    assert_eq!(feed.launches.load(SeqCst), 2);
    assert!(cx.update(|cx| matches!(&state.read(cx).update.install,InstallStage::Error(e) if e.contains("取消"))));
    println!("PASS updates.about-one-click-and-system-denial");
    feed.deny.store(false, SeqCst);
    page(&mut cx, Page::Devices);
    click(&mut cx, "update-later");
    assert!(!has(&mut cx, "update-install"));
    assert!(cx.update(|cx| state.read(cx).update_offer().is_some()));
    tx.unbounded_send(Msg::Tray(TrayCmd::OpenUpdate)).unwrap();
    render(&mut cx);
    settle(&mut cx);
    assert!(cx.update(|cx| state.read(cx).page == Page::About));
    assert_eq!(feed.launches.load(SeqCst), 3);
    assert_eq!(feed.downloads.load(SeqCst), 3);
    println!("PASS updates.tray-one-click-with-session");
    click(&mut cx, "about-update-skip");
    assert_eq!(Config::load().ui.skipped_update, preview_version());
    tx.unbounded_send(Msg::Tray(TrayCmd::OpenUpdate)).unwrap();
    render(&mut cx);
    assert!(cx.update(|cx| state.read(cx).update_offer().is_none()));
    assert_eq!(feed.downloads.load(SeqCst), 3);
    println!("PASS updates.skip-blocks-stale-tray");
    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.cfg.ui.skipped_update.clear();
            s.update.install = InstallStage::Idle;
            cx.notify();
        })
    });

    cx.update(|cx| {
        state.update(cx, |s, cx| {
            s.cfg.ui.appearance = Appearance::Dark;
            s.page = Page::About;
            cx.notify();
        });
        uulan_ui::theme_apply(Appearance::Dark, cx);
    });
    cx.advance_clock(Duration::from_secs(60));
    let small = open(&mut cx, 820., 560.);
    cx.run_until_parked();
    cx.update_window(small, |_, w, cx| w.render_frame(cx)).unwrap();
    let image = cx.capture_screenshot(small).unwrap();
    assert_eq!(image.width() * 560, image.height() * 820);
    assert!(image.get_pixel(50, image.height() / 2)[0] < 140);
    image.save("minimum-dark.png").unwrap();
    println!("PASS about.dark-minimum");
}
