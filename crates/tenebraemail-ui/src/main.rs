#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod bridge;

use std::ffi::{c_char, c_int, CString};

unsafe extern "C" {
    fn tenebrae_run_qt_app(
        argc: c_int,
        argv: *mut *mut c_char,
        app_name: *const c_char,
        version: *const c_char,
        main_qml_url: *const c_char,
    ) -> c_int;
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    // Register statically compiled CXX-Qt QML module `org.tenebraemail.app`.
    cxx_qt::init_qml_module!("org.tenebraemail.app");

    let args: Vec<CString> = std::env::args()
        .map(|a| CString::new(a).unwrap_or_else(|_| CString::new("").unwrap()))
        .collect();
    let mut raw_ptrs: Vec<*mut c_char> = args
        .iter()
        .map(|s| s.as_ptr() as *mut c_char)
        .collect();

    let app_name = CString::new("tenebraemail").unwrap();
    let app_ver = CString::new(env!("CARGO_PKG_VERSION")).unwrap();
    let main_qml = CString::new("qrc:/qt/qml/org/tenebraemail/app/qml/Main.qml").unwrap();

    let code = unsafe {
        tenebrae_run_qt_app(
            raw_ptrs.len() as c_int,
            raw_ptrs.as_mut_ptr(),
            app_name.as_ptr(),
            app_ver.as_ptr(),
            main_qml.as_ptr(),
        )
    };
    std::process::exit(code);
}
