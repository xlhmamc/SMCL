//! SMCL — Schale Minecraft Launcher（Rust + egui 重写版）
//!
//! 单一可执行文件、跨平台（Linux / Windows / macOS），前端按 Blue Archive 风格自绘。

mod app;
mod fx;
mod pages;
mod paint;
mod services;
mod theme;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    // rustls 需要显式安装加密后端（避免引入 aws-lc-rs）
    let _ = rustls::crypto::ring::default_provider().install_default();

    // 诊断：`smcl --probe-quilt <mc>` 列出 Quilt Loader 版本
    if std::env::args().nth(1).as_deref() == Some("--probe-quilt") {
        let mc = std::env::args().nth(2).unwrap_or_else(|| "1.20.1".to_owned());
        match services::download::fetch_quilt_loader_versions(&mc) {
            Ok(list) => {
                println!("OK {} 个版本，最新 {} 个：", list.len(), list.len().min(5));
                for v in list.iter().take(5) {
                    println!("  {v}");
                }
            }
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --install-quilt <mc> <ver> [root]` 安装 Quilt Loader 实例
    if std::env::args().nth(1).as_deref() == Some("--install-quilt") {
        let mc = std::env::args().nth(2).unwrap_or_else(|| "1.20.1".to_owned());
        let ver = std::env::args().nth(3).unwrap_or_default();
        let cfg = services::config::load();
        let root = std::env::args()
            .nth(4)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(&cfg.minecraft_root));
        let instance = format!("quilt-loader-{ver}-{mc}");
        println!("root={} mc={} ver={} instance={instance}", root.display(), mc, ver);
        let progress: services::download::ProgressFn =
            std::sync::Arc::new(|done, total, text| {
                if done % 2 == 0 || done == total {
                    println!("[{done}/{total}] {text}");
                }
            });
        let log: services::download::LogFn =
            std::sync::Arc::new(|message, _| println!("[log] {message}"));
        let dl = services::download::Downloader::new(
            cfg.download_source_index,
            cfg.threads(),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            progress,
            log,
        );
        match services::loader::install_quilt(&root, &mc, &ver, &instance, &dl) {
            Ok(()) => println!("QUILT OK {instance}"),
            Err(e) => println!("QUILT ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-neoforge <mc>` 列出 NeoForge 版本
    if std::env::args().nth(1).as_deref() == Some("--probe-neoforge") {
        let mc = std::env::args().nth(2).unwrap_or_else(|| "1.21.1".to_owned());
        match services::download::fetch_neoforge_loader_versions(&mc) {
            Ok(list) => {
                println!("OK {} 个版本，最新 {} 个：", list.len(), list.len().min(5));
                for v in list.iter().take(5) {
                    println!(
                        "  {} installer={}",
                        v.version,
                        v.installer.clone().unwrap_or_else(|| "<derive>".into())
                    );
                }
            }
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --install-neoforge <mc> <ver> [source]` 安装 NeoForge 实例
    if std::env::args().nth(1).as_deref() == Some("--install-neoforge") {
        let mc = std::env::args().nth(2).unwrap_or_else(|| "1.20.1".to_owned());
        let ver = std::env::args().nth(3).unwrap_or_default();
        let source = std::env::args()
            .nth(4)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        let cfg = services::config::load();
        let root = std::path::PathBuf::from(&cfg.minecraft_root);
        let java = cfg
            .selected_java_path
            .clone()
            .unwrap_or_else(|| "java".to_owned());
        println!("root={} mc={} ver={} java={}", root.display(), mc, ver, java);
        let progress: services::download::ProgressFn =
            std::sync::Arc::new(|done, total, text| {
                if done % 20 == 0 || done == total {
                    println!("[{done}/{total}] {text}");
                }
            });
        let log: services::download::LogFn =
            std::sync::Arc::new(|message, _| println!("[log] {message}"));
        let dl = services::download::Downloader::new(
            source,
            cfg.threads(),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            progress,
            log,
        );
        match services::loader::install_neoforge_with_hint(
            &root, &mc, &ver, source, &java, None, None, &dl,
        ) {
            Ok(res) => println!(
                "NEOFORGE OK {} verified={} {}",
                res.version_name, res.verified, res.summary
            ),
            Err(e) => println!("NEOFORGE ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-java <feature>` 查询 Adoptium 构建信息
    if std::env::args().nth(1).as_deref() == Some("--probe-java") {
        let feature = std::env::args()
            .nth(2)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(21);
        match services::java_dl::query_latest(feature) {
            Ok(release) => println!(
                "OK feature={} version={} file={} size={} url={}",
                release.feature, release.version, release.file_name, release.size, release.url
            ),
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --install-java <feature>` 实际下载并安装 Temurin
    if std::env::args().nth(1).as_deref() == Some("--install-java") {
        let feature = std::env::args()
            .nth(2)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(21);
        let progress: services::java_dl::ProgressFn = std::sync::Arc::new(|done, total, text| {
            println!("[{done}/{total}] {text}");
        });
        let log: services::java_dl::LogFn = std::sync::Arc::new(|message, _| println!("[log] {message}"));
        match services::java_dl::query_latest(feature)
            .and_then(|release| {
                services::java_dl::install(
                    &release,
                    std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    progress,
                    log,
                )
            }) {
            Ok(exe) => println!("JAVA OK {}", exe.display()),
            Err(e) => println!("JAVA ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-manifest [source]` 直接拉取版本清单
    if std::env::args().nth(1).as_deref() == Some("--probe-manifest") {
        let source = std::env::args()
            .nth(2)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        match services::download::fetch_manifest(source) {
            Ok(list) => {
                let releases = list.iter().filter(|v| v.kind == "release").count();
                println!("OK total={} release={} first={:?}", list.len(), releases, list.first().map(|v| &v.id));
            }
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --install <version> [source]` 命令行安装原版（验证下载管线）
    if std::env::args().nth(1).as_deref() == Some("--install") {
        let version = std::env::args().nth(2).unwrap_or_else(|| "1.20.1".to_owned());
        let source = std::env::args()
            .nth(3)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        let cfg = services::config::load();
        let root = std::path::PathBuf::from(&cfg.minecraft_root);
        println!("root = {}", root.display());
        let manifest = match services::download::fetch_manifest(source) {
            Ok(m) => m,
            Err(e) => {
                println!("ERR manifest: {e}");
                return Ok(());
            }
        };
        let Some(entry) = manifest.iter().find(|v| v.id == version) else {
            println!("ERR 版本不存在: {version}");
            return Ok(());
        };
        let progress: services::download::ProgressFn = std::sync::Arc::new(|done, total, text| {
            if done % 40 == 0 || done == total {
                println!("[{done}/{total}] {text}");
            }
        });
        let log: services::download::LogFn = std::sync::Arc::new(|message, _level| {
            println!("[log] {message}");
        });
        let dl = services::download::Downloader::new(
            source,
            cfg.threads(),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            progress,
            log,
        );
        match services::download::install_version(&root, &version, &entry.url, &dl) {
            Ok(()) => println!("INSTALL OK {version}"),
            Err(e) => println!("INSTALL ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-launch <instance>` 只构建并打印启动参数，不启动游戏
    if std::env::args().nth(1).as_deref() == Some("--probe-launch") {
        let instance = std::env::args().nth(2).unwrap_or_else(|| "1.20.1".to_owned());
        let cfg = services::config::load();
        let account = cfg
            .selected_account()
            .cloned()
            .unwrap_or_else(|| services::config::AccountModel::offline("Probe"));
        let req = services::launch::LaunchRequest {
            instance_cfg: services::config::load_instance_config(&cfg.minecraft_root, &instance),
            cfg: cfg.clone(),
            account,
            instance,
            java: cfg
                .selected_java_path
                .clone()
                .unwrap_or_else(|| "java".to_owned()),
        };
        let mut lines = Vec::new();
        match services::launch::build(req, &mut lines) {
            Ok(plan) => {
                for l in lines {
                    println!("[log] {}", l.formatted());
                }
                println!("[java] {}", plan.java);
                println!("[cwd] {}", plan.cwd.display());
                println!("[main] {}", plan.main_class);
                println!("[cp] {} entries", plan.classpath_entries);
                for (i, a) in plan.args.iter().enumerate() {
                    println!("[{i}] {a}");
                }
            }
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-msa [timeout_secs]` 走正版登录（打印授权链接，等待浏览器回调后完成认证链）
    if std::env::args().nth(1).as_deref() == Some("--probe-msa") {
        let secs: u64 = std::env::args()
            .nth(2)
            .and_then(|s| s.parse().ok())
            .unwrap_or(300);
        let listener = match std::net::TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(e) => {
                println!("ERR 无法监听本地端口：{e}");
                return Ok(());
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let (verifier, challenge) = services::msa::pkce_pair();
        let state = services::msa::random_state();
        let url = services::msa::authorize_url(port, &challenge, &state);
        println!("在浏览器打开这个链接完成登录（{secs} 秒内）：\n{url}");
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let result = (|| -> Result<(), String> {
            let code = services::msa::wait_for_callback(
                &listener,
                &state,
                &cancel,
                std::time::Duration::from_secs(secs),
            )?;
            println!("已收到授权码（{} 字符）", code.len());
            let ms = services::msa::exchange_code(&code, &verifier, port)?;
            println!("Microsoft 令牌：access {} 字符，refresh {} 字符",
                ms.access_token.len(), ms.refresh_token.len());
            let outcome = services::msa::complete_login(&ms.access_token)?;
            println!(
                "OK 档案 {} ({})，MC 令牌 {} 字符，皮肤 {}",
                outcome.profile.name,
                outcome.profile.uuid,
                outcome.mc_access_token.len(),
                outcome.profile.skin_url.as_deref().unwrap_or("无")
            );
            Ok(())
        })();
        if let Err(e) = result {
            println!("ERR {e}");
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-skin <uuid> [server]` 拉取外置账户皮肤并写出 PNG
    if std::env::args().nth(1).as_deref() == Some("--probe-skin") {
        let uuid = std::env::args().nth(2).unwrap_or_default();
        let server = std::env::args()
            .nth(3)
            .unwrap_or_else(|| services::auth::LITTLESKIN_API.to_owned());
        match services::auth::fetch_skin(&server, &uuid) {
            Ok(bytes) => {
                let path = std::env::temp_dir().join(format!("smcl-skin-{uuid}.png"));
                let _ = std::fs::write(&path, &bytes);
                match services::skin::validate(&bytes) {
                    Ok((w, h)) => println!("OK {} bytes {w}x{h} -> {}", bytes.len(), path.display()),
                    Err(e) => println!("ERR 皮肤无效：{e}"),
                }
            }
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-modrinth <query> [source] [prefix]` 搜索模组并打印结果
    if std::env::args().nth(1).as_deref() == Some("--probe-modrinth") {
        let query = std::env::args().nth(2).unwrap_or_else(|| "sodium".to_owned());
        let source = std::env::args()
            .nth(3)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        let prefix = std::env::args().nth(4).unwrap_or_default();
        services::modrinth::configure(source, &prefix);
        let start = std::time::Instant::now();
        match services::modrinth::search_typed(&query, "1.20.1", "fabric", 0, 5, 0, "mod") {
            Ok(page) => {
                println!(
                    "OK total={} hits={} elapsed={} ms",
                    page.total,
                    page.hits.len(),
                    start.elapsed().as_millis()
                );
                for h in page.hits.iter().take(5) {
                    println!("  {} | {} | {}", h.project_id, h.title, h.downloads);
                }
            }
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe-modrinth-download <project> [mc] [loader] [source] [prefix]` 下载首个兼容版本
    if std::env::args().nth(1).as_deref() == Some("--probe-modrinth-download") {
        let project = std::env::args().nth(2).unwrap_or_else(|| "sodium".to_owned());
        let mc = std::env::args().nth(3).unwrap_or_else(|| "1.20.1".to_owned());
        let loader = std::env::args().nth(4).unwrap_or_else(|| "fabric".to_owned());
        let source = std::env::args()
            .nth(5)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        let prefix = std::env::args().nth(6).unwrap_or_default();
        services::modrinth::configure(source, &prefix);
        services::http::set_range_chunks(12);
        let start = std::time::Instant::now();
        match services::modrinth::compatible_versions(&project, &mc, &loader) {
            Ok(list) => {
                println!(
                    "versions={} elapsed={} ms",
                    list.len(),
                    start.elapsed().as_millis()
                );
                if let Some(v) = list.first() {
                    println!(
                        "first={} {} size={} candidates={:?}",
                        v.version_number,
                        v.file_name,
                        v.size,
                        services::modrinth::version_candidates(v)
                    );
                    let t = std::time::Instant::now();
                    match services::mods::download_version_file(v) {
                        Ok(data) => {
                            let secs = t.elapsed().as_secs_f64().max(0.001);
                            println!(
                                "DOWNLOAD OK {} bytes in {:.2}s ({:.1} KB/s) sha1={}",
                                data.len(),
                                secs,
                                data.len() as f64 / 1024.0 / secs,
                                services::http::sha1_hex(&data)
                            );
                        }
                        Err(e) => println!("DOWNLOAD ERR {e}"),
                    }
                }
            }
            Err(e) => println!("ERR {e}"),
        }
        return Ok(());
    }

    // 诊断：`smcl --probe <url>` 直接请求并打印结果（排查镜像源/网络问题）
    if let Some(url) = std::env::args().nth(2) {
        if std::env::args().nth(1).as_deref() == Some("--probe") {
            match services::http::get_string(&url) {
                Ok(text) => println!("OK {} bytes\n{}", text.len(), &text[..text.len().min(400)]),
                Err(e) => println!("ERR {e}"),
            }
            return Ok(());
        }
    }

    // 初始窗口尺寸：优先 config.json 记住的尺寸，其次环境变量（窄窗口验收用）
    let cfg = services::config::load();
    let mut size = [
        cfg.window_width.clamp(940.0, 3840.0),
        cfg.window_height.clamp(600.0, 2160.0),
    ];
    if let Ok(spec) = std::env::var("SMCL_WINDOW_SIZE") {
        if let Some((w, h)) = spec.split_once('x') {
            if let (Ok(w), Ok(h)) = (w.trim().parse::<f32>(), h.trim().parse::<f32>()) {
                size = [w, h];
            }
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(size)
            .with_min_inner_size([940.0, 620.0])
            .with_title("SMCL — Schale Minecraft Launcher")
            .with_app_id("smcl"),
        ..Default::default()
    };

    eframe::run_native(
        "SMCL",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
