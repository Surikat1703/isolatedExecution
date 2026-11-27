#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod gui;
mod sandboxie;
mod shortcut;

use config::ProfileStore;
use std::env;
use std::path::Path;

fn print_usage() {
    eprintln!(
        "Usage:
  isoexec run <file> [-- <args...>]
  isoexec run --profile <id> [-- <args...>]
  isoexec config <file>
  isoexec shortcut <file>
  isoexec install
  isoexec uninstall"
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return;
    }

    let store = ProfileStore::load();

    match args[1].as_str() {
        "run" => {
            if args.len() < 3 {
                print_usage();
                return;
            }
            if args[2] == "--profile" {
                let Some(id) = args.get(3) else {
                    print_usage();
                    return;
                };
                let extra = args.get(4..).map(|s| s.join(" "));
                if let Some(profile) = store.get_by_id(id) {
                    if let Err(e) = sandboxie::launch_profile(&profile, extra.as_deref()) {
                        eprintln!("Error: {e}");
                    }
                } else {
                    eprintln!("Profile not found: {id}");
                }
            } else {
                let target = &args[2];
                let extra = args.get(3..).map(|s| s.join(" "));
                let profile = store.get_or_default_for_target(target);
                if let Err(e) = sandboxie::launch_profile(&profile, extra.as_deref()) {
                    eprintln!("Error: {e}");
                }
            }
        }
        "config" => {
            if let Some(target) = args.get(2) {
                let profile = store.get_or_default_for_target(target);
                if let Err(e) = gui::run_gui(profile, store, false) {
                    eprintln!("Error: {e}");
                }
            }
        }
        "shortcut" => {
            if let Some(target) = args.get(2) {
                let profile = store.get_or_default_for_target(target);
                if let Err(e) = gui::run_gui(profile, store, true) {
                    eprintln!("Error: {e}");
                }
            }
        }
        "install" => {
            if let Err(e) = register_classic_context_menu() {
                eprintln!("Install error: {e}");
            } else {
                println!("Classic context menu registered.");
            }
        }
        "uninstall" => {
            if let Err(e) = unregister_classic_context_menu() {
                eprintln!("Uninstall error: {e}");
            } else {
                println!("Classic context menu removed.");
            }
        }
        other => {
            // If invoked directly with a file path, open config GUI
            if Path::new(other).exists() {
                let profile = store.get_or_default_for_target(other);
                if let Err(e) = gui::run_gui(profile, store, false) {
                    eprintln!("Error: {e}");
                }
            } else {
                print_usage();
            }
        }
    }
}

fn register_classic_context_menu() -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE,
        REG_SZ,
    };

    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe.to_string_lossy().to_string();

    let entries = [
        (
            r"Software\Classes\*\shell\IsoExecRun",
            "Запустить изолированно",
            format!("\"{exe_str}\" run \"%1\""),
        ),
        (
            r"Software\Classes\*\shell\IsoExecConfig",
            "Запустить изолированно (настроить)...",
            format!("\"{exe_str}\" config \"%1\""),
        ),
        (
            r"Software\Classes\*\shell\IsoExecShortcut",
            "Создать изолированный ярлык...",
            format!("\"{exe_str}\" shortcut \"%1\""),
        ),
    ];

    let applies_to =
        r#"System.FileExtension:=".exe" OR System.FileExtension:=".bat" OR System.FileExtension:=".cmd" OR System.FileExtension:=".msi" OR System.FileExtension:=".ps1" OR System.FileExtension:=".vbs" OR System.FileExtension:=".lnk""#;

    unsafe {
        for (subkey, title, cmd) in entries {
            let mut hkey = Default::default();
            let res = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(subkey),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            );
            if res.is_err() {
                return Err(format!("RegCreateKeyExW {subkey}: {res:?}"));
            }
            let title_w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
            let _ = RegSetValueExW(
                hkey,
                None,
                None,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    title_w.as_ptr() as *const u8,
                    title_w.len() * 2,
                )),
            );
            let applies_w: Vec<u16> = applies_to.encode_utf16().chain(Some(0)).collect();
            let _ = RegSetValueExW(
                hkey,
                &HSTRING::from("AppliesTo"),
                None,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    applies_w.as_ptr() as *const u8,
                    applies_w.len() * 2,
                )),
            );
            let icon_w: Vec<u16> = format!("{exe_str},0").encode_utf16().chain(Some(0)).collect();
            let _ = RegSetValueExW(
                hkey,
                &HSTRING::from("Icon"),
                None,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    icon_w.as_ptr() as *const u8,
                    icon_w.len() * 2,
                )),
            );

            let cmd_key = format!(r"{subkey}\command");
            let mut hcmd = Default::default();
            let res2 = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(&cmd_key),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hcmd,
                None,
            );
            if res2.is_err() {
                return Err(format!("RegCreateKeyExW {cmd_key}: {res2:?}"));
            }
            let cmd_w: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
            let _ = RegSetValueExW(
                hcmd,
                None,
                None,
                REG_SZ,
                Some(std::slice::from_raw_parts(
                    cmd_w.as_ptr() as *const u8,
                    cmd_w.len() * 2,
                )),
            );
        }
    }
    Ok(())
}

fn unregister_classic_context_menu() -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};

    unsafe {
        for subkey in [
            r"Software\Classes\*\shell\IsoExecRun",
            r"Software\Classes\*\shell\IsoExecConfig",
            r"Software\Classes\*\shell\IsoExecShortcut",
        ] {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(subkey));
        }
    }
    Ok(())
}
