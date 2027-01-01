use cxx_qt_build::{CxxQtBuilder, QmlModule};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=cpp/kde_integration.h");
    println!("cargo:rerun-if-changed=cpp/kde_integration.cpp");
    println!("cargo:rerun-if-changed=cpp/rich_text_handler.h");
    println!("cargo:rerun-if-changed=cpp/rich_text_handler.cpp");
    println!("cargo:rerun-if-changed=cpp/tray_manager.h");
    println!("cargo:rerun-if-changed=cpp/tray_manager.cpp");
    println!("cargo:rerun-if-changed=icons/icons.qrc");
    println!("cargo:rerun-if-changed=icons/tenebraemail.svg");
    println!("cargo:rerun-if-changed=icons/tenebraemail-tray.svg");
    println!("cargo:rerun-if-changed=icons/tenebraemail-tray-unread.svg");
    println!("cargo:rerun-if-changed=../../data/tenebraemail.ico");
    println!("cargo:rerun-if-env-changed=KF6_PREFIX");
    println!("cargo:rerun-if-env-changed=CMAKE_PREFIX_PATH");
    println!("cargo:rerun-if-env-changed=TENEBRAE_NO_KDE");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));

    // 1. Run Qt 6 moc on custom Q_OBJECT headers.
    let moc_bin = find_qt6_moc().expect("Unable to locate Qt 6 `moc` executable");
    let moc_rich_out = out_dir.join("moc_rich_text_handler.cpp");
    let status = Command::new(&moc_bin)
        .arg("cpp/rich_text_handler.h")
        .arg("-o")
        .arg(&moc_rich_out)
        .status()
        .expect("Failed to execute Qt 6 moc");
    assert!(
        status.success(),
        "Qt 6 moc failed on cpp/rich_text_handler.h"
    );

    let moc_tray_out = out_dir.join("moc_tray_manager.cpp");
    let status_tray = Command::new(&moc_bin)
        .arg("cpp/tray_manager.h")
        .arg("-o")
        .arg(&moc_tray_out)
        .status()
        .expect("Failed to execute Qt 6 moc on tray_manager.h");
    assert!(
        status_tray.success(),
        "Qt 6 moc failed on cpp/tray_manager.h"
    );

    // 2. Discover KDE Frameworks 6 (KF6) headers & libraries on Linux and Windows (KDE Craft).
    let kf6 = discover_kf6();
    let qt_headers = find_qt6_headers_dir();
    let qt_qml_integration_inc = qt_headers.as_ref().map(|d| d.join("QtQmlIntegration"));
    let has_qt_webengine = qt_headers
        .as_ref()
        .map(|d| d.join("QtWebEngineQuick").join("QtWebEngineQuick").exists())
        .unwrap_or(false);

    let mut qml_files = vec![
        "qml/Main.qml",
        "qml/MessageListPane.qml",
        "qml/MessageViewerPane.qml",
        "qml/ComposerDialog.qml",
        "qml/AccountDialog.qml",
        "qml/SettingsDialog.qml",
        "qml/AboutDialog.qml",
        "qml/VaultUnlockDialog.qml",
    ];
    if has_qt_webengine {
        qml_files.push("qml/HtmlWebView.qml");
    }

    let mut builder = CxxQtBuilder::new_qml_module(
        QmlModule::new("org.tenebraemail.app").qml_files(qml_files),
    )
    .qrc("icons/icons.qrc")
    .qt_module("Quick")
    .qt_module("QuickControls2")
    .qt_module("Gui")
    .qt_module("Widgets")
    .file("src/bridge.rs")
    .cpp_file("cpp/kde_integration.cpp")
    .cpp_file("cpp/rich_text_handler.cpp")
    .cpp_file("cpp/tray_manager.cpp")
    .cpp_file(moc_rich_out.to_str().expect("Non-UTF8 moc output path"))
    .cpp_file(moc_tray_out.to_str().expect("Non-UTF8 moc output path"));

    if has_qt_webengine {
        builder = builder.qt_module("WebEngineQuick");
    }

    builder = unsafe {
        builder.cc_builder(|cc| {
            cc.include("cpp");
            if let Some(ref inc) = qt_qml_integration_inc {
                if inc.exists() {
                    cc.include(inc);
                }
            }
            if has_qt_webengine {
                cc.define("TENEBRAE_HAS_QT_WEBENGINE", None);
            }
            for inc in &kf6.include_dirs {
                cc.include(inc);
            }
            for def in &kf6.defines {
                cc.define(def, None);
            }
        })
    };

    builder.build();

    for lib_dir in &kf6.lib_dirs {
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
    }
    for lib in &kf6.libs {
        println!("cargo:rustc-link-lib={lib}");
    }

    // 3. Embed the application .ico as the primary Win32 EXE icon resource so
    // Windows 11 taskbar, Alt+Tab, Start Menu, and Explorer display the icon.
    if cfg!(windows) {
        embed_windows_icon(&out_dir);
    }
}

fn embed_windows_icon(out_dir: &Path) {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let ico_path = manifest_dir.join("..").join("..").join("data").join("tenebraemail.ico");
    if !ico_path.exists() {
        println!("cargo:warning=Windows icon not found at {}", ico_path.display());
        return;
    }

    let rc_exe = find_windows_rc();
    let Some(rc_bin) = rc_exe else {
        println!("cargo:warning=Windows SDK rc.exe not found; skipping EXE icon embedding");
        return;
    };

    let ico_escaped = ico_path
        .canonicalize()
        .unwrap_or(ico_path)
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");

    let rc_path = out_dir.join("tenebraemail_icon.rc");
    let res_path = out_dir.join("tenebraemail_icon.res");
    let rc_contents = format!("1 ICON \"{ico_escaped}\"\r\n");
    std::fs::write(&rc_path, rc_contents).expect("Failed to write tenebraemail_icon.rc");

    let status = Command::new(&rc_bin)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .expect("Failed to execute Windows rc.exe");
    assert!(status.success(), "Windows rc.exe failed compiling icon resource");
    println!("cargo:rustc-link-arg={}", res_path.display());
}

fn find_windows_rc() -> Option<PathBuf> {
    if let Ok(out) = Command::new("where").arg("rc.exe").output() {
        if out.status.success() {
            if let Some(first) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = PathBuf::from(first.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_qt6_headers_dir() -> Option<PathBuf> {
    let mut qmake_candidates: Vec<String> = Vec::new();
    if let Ok(qm) = env::var("QMAKE") {
        if !qm.trim().is_empty() {
            qmake_candidates.push(qm);
        }
    }
    if cfg!(windows) {
        qmake_candidates.push("qmake6.exe".to_string());
        qmake_candidates.push("qmake.exe".to_string());
    } else {
        qmake_candidates.push("qmake6".to_string());
        qmake_candidates.push("qmake".to_string());
    }
    for qmake in &qmake_candidates {
        if let Ok(output) = Command::new(qmake)
            .args(["-query", "QT_INSTALL_HEADERS"])
            .output()
        {
            if output.status.success() {
                let dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
                if dir.exists() {
                    return Some(dir);
                }
            }
        }
    }
    None
}

fn find_qt6_moc() -> Option<PathBuf> {
    let mut qmake_candidates: Vec<String> = Vec::new();
    if let Ok(qm) = env::var("QMAKE") {
        if !qm.trim().is_empty() {
            qmake_candidates.push(qm);
        }
    }
    if cfg!(windows) {
        qmake_candidates.push("qmake6.exe".to_string());
        qmake_candidates.push("qmake.exe".to_string());
    } else {
        qmake_candidates.push("qmake6".to_string());
        qmake_candidates.push("qmake".to_string());
    }

    for qmake in &qmake_candidates {
        if let Ok(output) = Command::new(qmake)
            .args(["-query", "QT_HOST_LIBEXECS"])
            .output()
        {
            if output.status.success() {
                let dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
                let exe = if cfg!(windows) { "moc.exe" } else { "moc" };
                let candidate = dir.join(exe);
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
        if let Ok(output) = Command::new(qmake)
            .args(["-query", "QT_HOST_BINS"])
            .output()
        {
            if output.status.success() {
                let dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
                let exe = if cfg!(windows) { "moc.exe" } else { "moc" };
                let candidate = dir.join(exe);
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

struct Kf6Discovery {
    include_dirs: Vec<PathBuf>,
    lib_dirs: Vec<PathBuf>,
    libs: Vec<String>,
    defines: Vec<String>,
}

fn discover_kf6() -> Kf6Discovery {
    let mut out = Kf6Discovery {
        include_dirs: Vec::new(),
        lib_dirs: Vec::new(),
        libs: Vec::new(),
        defines: Vec::new(),
    };

    if env::var("TENEBRAE_NO_KDE").as_deref() == Ok("1") {
        return out;
    }

    let mut prefixes: Vec<PathBuf> = Vec::new();
    if let Ok(p) = env::var("KF6_PREFIX") {
        prefixes.push(PathBuf::from(p));
    }
    if let Ok(p) = env::var("CMAKE_PREFIX_PATH") {
        let sep = if cfg!(windows) { ';' } else { ':' };
        for item in p.split(sep) {
            if !item.trim().is_empty() {
                prefixes.push(PathBuf::from(item.trim()));
            }
        }
    }
    if cfg!(windows) {
        // Common KDE Craft root locations on Windows
        prefixes.push(PathBuf::from(r"C:\CraftRoot"));
        prefixes.push(PathBuf::from(r"C:\KDE"));
    } else {
        prefixes.push(PathBuf::from("/usr"));
        prefixes.push(PathBuf::from("/usr/local"));
    }

    let modules = [
        ("BreezeIcons", "KF6BreezeIcons", "TENEBRAE_HAS_KF6_BREEZEICONS"),
        ("KColorScheme", "KF6ColorScheme", "TENEBRAE_HAS_KF6_COLORSCHEME"),
        ("KConfigCore", "KF6ConfigCore", "TENEBRAE_HAS_KF6_CONFIGCORE"),
        ("KCoreAddons", "KF6CoreAddons", "TENEBRAE_HAS_KF6_COREADDONS"),
        ("KI18n", "KF6I18n", "TENEBRAE_HAS_KF6_I18N"),
        ("KI18nQml", "KF6I18nQml", "TENEBRAE_HAS_KF6_I18NQML"),
        ("KIconThemes", "KF6IconThemes", "TENEBRAE_HAS_KF6_ICONTHEMES"),
        (
            "KNotifications",
            "KF6Notifications",
            "TENEBRAE_HAS_KF6_NOTIFICATIONS",
        ),
        (
            "KStatusNotifierItem",
            "KF6StatusNotifierItem",
            "TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM",
        ),
    ];

    for prefix in &prefixes {
        let kf6_inc = prefix.join("include").join("KF6");
        if !kf6_inc.exists() {
            continue;
        }
        let lib_dirs = find_lib_dirs(prefix);
        let mut found_any = false;

        for (header_dir, lib_name, define_name) in modules {
            let mod_inc = kf6_inc.join(header_dir);
            if mod_inc.exists() {
                if let Some(matched_dir) = lib_dirs.iter().find(|d| has_library(d, lib_name)) {
                    if !out.defines.iter().any(|d| d == define_name) {
                        out.include_dirs.push(mod_inc);
                        // KConfigCore headers include <kconfig_version.h> from KF6/KConfig.
                        if header_dir == "KConfigCore" {
                            let kconfig_dir = kf6_inc.join("KConfig");
                            if kconfig_dir.exists() && !out.include_dirs.contains(&kconfig_dir) {
                                out.include_dirs.push(kconfig_dir);
                            }
                        }
                        out.libs.push(lib_name.to_string());
                        out.defines.push(define_name.to_string());
                        if !out.lib_dirs.contains(matched_dir) {
                            out.lib_dirs.push(matched_dir.clone());
                        }
                        found_any = true;
                    }
                }
            }
        }

        if found_any {
            out.include_dirs.push(kf6_inc);
        }
    }

    out
}

fn find_lib_dirs(prefix: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for sub in [
        "lib/x86_64-linux-gnu",
        "lib/aarch64-linux-gnu",
        "lib64",
        "lib",
    ] {
        let p = prefix.join(sub);
        if p.exists() && !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    if dirs.is_empty() {
        dirs.push(prefix.join("lib"));
    }
    dirs
}

fn has_library(lib_dir: &Path, lib_name: &str) -> bool {
    if cfg!(windows) {
        lib_dir.join(format!("{lib_name}.lib")).exists()
            || lib_dir.join(format!("lib{lib_name}.a")).exists()
            || lib_dir.join(format!("lib{lib_name}.dll.a")).exists()
    } else {
        lib_dir.join(format!("lib{lib_name}.so")).exists()
            || lib_dir.join(format!("lib{lib_name}.dylib")).exists()
    }
}
