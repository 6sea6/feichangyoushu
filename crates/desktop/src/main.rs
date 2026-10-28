#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref()==Some("course"){
        unsafe{let _=windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS);}
    }
    if let Err(error) = math_bank_desktop::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
