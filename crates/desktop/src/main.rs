#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn report_gui_startup_failure(message: &str) {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let logs = dir.join(if cfg!(feature = "test-install") { "test-data" } else { "data" }).join("logs");
            let _ = std::fs::create_dir_all(&logs);
            let _ = std::fs::write(logs.join("startup-error.log"), message);
        }
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows_core::{HSTRING, w};
        let body = HSTRING::from(format!("程序启动失败：\n\n{message}"));
        MessageBoxW(None, &body, w!("斐常有数 - 启动错误"), MB_OK | MB_ICONERROR);
    }
}

fn main() {
    let interactive_gui = std::env::args_os().len() == 1;
    if matches!(std::env::args().nth(1).as_deref(), Some("course" | "retrieval" | "workspace")){
        unsafe{let _=windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS);}
    } else if interactive_gui {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            default_hook(info);
            if std::thread::current().name() == Some("main") {
                report_gui_startup_failure(&info.to_string());
                std::process::exit(1);
            }
        }));
    }
    if let Err(error) = math_bank_desktop::run() {
        eprintln!("{error}");
        if interactive_gui {
            report_gui_startup_failure(&error.to_string());
        }
        std::process::exit(1);
    }
}
