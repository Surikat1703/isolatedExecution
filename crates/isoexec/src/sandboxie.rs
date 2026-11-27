use crate::config::{FolderMode, OwnFolderMode, Profile};
use std::collections::HashSet;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SANDBOXIE_DIR: &str = r"D:\Programs\Sandboxie-Plus";
pub const START_EXE: &str = r"D:\Programs\Sandboxie-Plus\Start.exe";
pub const SBIE_INI: &str = r"D:\Programs\Sandboxie-Plus\SbieIni.exe";
pub const SANDBOX_ROOT: &str = r"F:\Other\Sandbox";

const CREATE_NO_WINDOW: u32 = 0x08000000;

fn run_sbie_ini(args: &[&str]) -> Result<(), String> {
    let status = Command::new(SBIE_INI)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Не удалось запустить SbieIni.exe: {e}"))?;
    if !status.success() {
        return Err(format!("SbieIni.exe вернул код {:?}", status.code()));
    }
    Ok(())
}

fn canonical_no_unc(p: &Path) -> PathBuf {
    let s = p.to_string_lossy().to_string();
    let trimmed = s.strip_prefix(r"\\?\").unwrap_or(&s);
    PathBuf::from(trimmed)
}

fn normalize_lower(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

/// Computes `ClosedFilePath` rules so that the sandboxed process cannot read or list
/// any user folders or other drives outside the target folder, extra allowed folders,
/// and required system/Sandboxie runtime directories.
pub fn compute_closed_paths(allowed_dirs: &[PathBuf]) -> Vec<String> {
    let mut must_keep: Vec<PathBuf> = vec![
        PathBuf::from(SANDBOXIE_DIR),
        PathBuf::from(SANDBOX_ROOT),
        PathBuf::from(r"D:\Programs\isoexec"),
        PathBuf::from(r"C:\Windows"),
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
        PathBuf::from(r"C:\ProgramData"),
    ];
    for d in allowed_dirs {
        must_keep.push(canonical_no_unc(d));
    }

    let keep_norms: Vec<String> = must_keep.iter().map(|p| normalize_lower(p)).collect();
    let mut closed = Vec::new();
    let mut seen = HashSet::new();

    let mut push_closed = |pattern: String| {
        let key = pattern.to_lowercase();
        if seen.insert(key) {
            closed.push(pattern);
        }
    };

    // 1. Block non-C drives or walk down to allowed dirs on each drive
    for letter in b'A'..=b'Z' {
        let drive_root = format!("{}:\\", letter as char);
        let drive_path = Path::new(&drive_root);
        if !drive_path.exists() {
            continue;
        }
        let drive_lower = format!("{}:", (letter as char).to_ascii_lowercase());

        // Check if any kept path is on this drive
        let dirs_on_drive: Vec<&PathBuf> = must_keep
            .iter()
            .filter(|p| normalize_lower(p).starts_with(&drive_lower))
            .collect();

        if dirs_on_drive.is_empty() {
            push_closed(format!(r"{}*", drive_root));
            continue;
        }

        // For C:\, also explicitly protect sensitive user profile folders unless allowed
        if letter == b'C' {
            let sensitive_user_subdirs = [
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Videos",
                "Music",
                "OneDrive",
                "Contacts",
                "Favorites",
                "Links",
                "Saved Games",
                ".ssh",
                ".aws",
                ".kube",
                ".gnupg",
                ".cargo",
                ".rustup",
                r"AppData\Local\Google",
                r"AppData\Local\Microsoft\Edge",
                r"AppData\Local\BraveSoftware",
                r"AppData\Local\Yandex",
                r"AppData\Roaming\Mozilla",
                r"AppData\Roaming\Telegram Desktop",
                r"AppData\Roaming\Discord",
            ];
            for sub in sensitive_user_subdirs {
                let sub_lower = sub.to_lowercase();
                let explicitly_allowed = keep_norms.iter().any(|k| {
                    k.starts_with(r"c:\users\") && k.contains(&format!(r"\{}", sub_lower))
                });
                if !explicitly_allowed {
                    push_closed(format!(r"C:\Users\*\{}\*", sub));
                }
            }
        }

        // Walk ancestors of each allowed dir on this drive and block sibling directories
        for target_dir in dirs_on_drive {
            let mut cur_opt = Some(target_dir.as_path());
            while let Some(cur) = cur_opt {
                let Some(parent) = cur.parent() else {
                    break;
                };
                if let Ok(entries) = fs::read_dir(parent) {
                    for entry in entries.flatten() {
                        let Ok(ft) = entry.file_type() else {
                            continue;
                        };
                        // Skip files and NTFS junctions/symlinks (e.g. "C:\Documents and Settings" -> "C:\Users")
                        if !ft.is_dir() || ft.is_symlink() {
                            continue;
                        }
                        let ep = entry.path();
                        let ep_norm = normalize_lower(&ep);
                        // Skip if ep is one of must_keep or an ancestor of any must_keep
                        let is_needed = keep_norms.iter().any(|k| {
                            k == &ep_norm
                                || k.starts_with(&format!(r"{}\", ep_norm))
                                || ep_norm.starts_with(&format!(r"{}\", k))
                        });
                        if !is_needed {
                            // Never block C:\Users or its legacy junction (needed for sandbox %TEMP% / AppData)
                            if ep_norm == r"c:\users" || ep_norm == r"c:\documents and settings" {
                                continue;
                            }
                            push_closed(format!(r"{}\*", ep.to_string_lossy()));
                        }
                    }
                }
                cur_opt = Some(parent);
            }
        }
    }

    closed
}

pub fn sync_box(profile: &Profile) -> Result<(), String> {
    let box_id = &profile.id;

    // Clear existing keys in this box section
    for key in [
        "Enabled",
        "ConfigLevel",
        "AutoRecover",
        "AutoDelete",
        "NeverDelete",
        "BlockNetworkFiles",
        "NotifyInternetAccessDenied",
        "HideMessage",
        "Template",
        "OpenWinClass",
        "OpenIpcPath",
        "BorderColor",
        "ClosedFilePath",
        "OpenFilePath",
        "ReadFilePath",
        "WriteFilePath",
    ] {
        let _ = run_sbie_ini(&["set", box_id, key, ""]);
    }

    run_sbie_ini(&["set", box_id, "Enabled", "y"])?;
    run_sbie_ini(&["set", box_id, "ConfigLevel", "9"])?;
    run_sbie_ini(&["set", box_id, "AutoRecover", "n"])?;
    run_sbie_ini(&["set", box_id, "BlockNetworkFiles", "y"])?;
    run_sbie_ini(&["set", box_id, "NotifyInternetAccessDenied", "n"])?;
    run_sbie_ini(&["append", box_id, "HideMessage", "1307"])?;
    run_sbie_ini(&["append", box_id, "HideMessage", "2221"])?;
    run_sbie_ini(&["set", box_id, "OpenWinClass", "*"])?;
    run_sbie_ini(&["set", box_id, "OpenIpcPath", r"*\BaseNamedObjects*\*"])?;
    run_sbie_ini(&["set", box_id, "BorderColor", "#00AAFF,ttl"])?;

    if profile.auto_delete {
        run_sbie_ini(&["set", box_id, "AutoDelete", "y"])?;
    } else {
        run_sbie_ini(&["set", box_id, "AutoDelete", "n"])?;
        run_sbie_ini(&["set", box_id, "NeverDelete", "y"])?;
    }

    // Network blocking
    if !profile.internet_allowed {
        for dev in [
            r"\Device\afd*",
            r"\Device\ip",
            r"\Device\ip6",
            r"\Device\udp",
            r"\Device\udp6",
            r"\Device\tcp",
            r"\Device\tcp6",
            r"\Device\http\*",
            r"\Device\rawip",
            r"\Device\rawip6",
            r"\Device\nsi",
        ] {
            run_sbie_ini(&["append", box_id, "ClosedFilePath", dev])?;
        }
    }

    let mut allowed_dirs = Vec::new();
    if let Some(dir) = profile.target_dir() {
        allowed_dirs.push(dir.clone());
        if profile.own_folder_mode == OwnFolderMode::DirectWrite {
            let pattern = format!(r"{}\*", dir.to_string_lossy().trim_end_matches('\\'));
            run_sbie_ini(&["append", box_id, "OpenFilePath", &pattern])?;
        }
    }

    for extra in &profile.extra_folders {
        let p = PathBuf::from(&extra.path);
        allowed_dirs.push(p);
        let pattern = format!(r"{}\*", extra.path.trim_end_matches('\\'));
        match extra.mode {
            FolderMode::ReadOnly => {
                run_sbie_ini(&["append", box_id, "ReadFilePath", &pattern])?;
            }
            FolderMode::ReadWrite => {
                run_sbie_ini(&["append", box_id, "OpenFilePath", &pattern])?;
            }
        }
    }

    for closed in compute_closed_paths(&allowed_dirs) {
        run_sbie_ini(&["append", box_id, "ClosedFilePath", &closed])?;
    }

    // Reload Sandboxie config
    let _ = Command::new(START_EXE)
        .arg("/reload")
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    Ok(())
}

pub fn launch_profile(profile: &Profile, extra_args: Option<&str>) -> Result<(), String> {
    sync_box(profile)?;

    let target = Path::new(&profile.target_path);
    if !target.exists() {
        return Err(format!("Файл не найден: {}", profile.target_path));
    }

    let combined_args = match extra_args {
        Some(a) if !a.trim().is_empty() => {
            if profile.args.trim().is_empty() {
                a.trim().to_string()
            } else {
                format!("{} {}", profile.args.trim(), a.trim())
            }
        }
        _ => profile.args.trim().to_string(),
    };

    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut cmd = Command::new(START_EXE);
    cmd.arg(format!("/box:{}", profile.id));

    if let Some(dir) = target.parent() {
        cmd.current_dir(dir);
    }

    match ext.as_str() {
        "bat" | "cmd" => {
            cmd.arg("cmd.exe").arg("/c");
            if combined_args.is_empty() {
                cmd.arg(&profile.target_path);
            } else {
                cmd.arg(format!("\"{}\" {}", profile.target_path, combined_args));
            }
        }
        "ps1" => {
            cmd.arg("powershell.exe")
                .arg("-ExecutionPolicy")
                .arg("Bypass")
                .arg("-File")
                .arg(&profile.target_path);
            if !combined_args.is_empty() {
                for part in combined_args.split_whitespace() {
                    cmd.arg(part);
                }
            }
        }
        "msi" => {
            cmd.arg("msiexec.exe").arg("/i").arg(&profile.target_path);
            if !combined_args.is_empty() {
                for part in combined_args.split_whitespace() {
                    cmd.arg(part);
                }
            }
        }
        "vbs" | "js" => {
            cmd.arg("wscript.exe").arg(&profile.target_path);
            if !combined_args.is_empty() {
                for part in combined_args.split_whitespace() {
                    cmd.arg(part);
                }
            }
        }
        _ => {
            cmd.arg(&profile.target_path);
            if !combined_args.is_empty() {
                for part in combined_args.split_whitespace() {
                    cmd.arg(part);
                }
            }
        }
    }

    cmd.spawn()
        .map_err(|e| format!("Не удалось запустить через Start.exe: {e}"))?;

    show_launch_toast(profile);
    Ok(())
}

fn show_launch_toast(profile: &Profile) {
    let net_text = if profile.internet_allowed {
        "Сеть разрешена"
    } else {
        "Сеть заблокирована"
    };
    let folder_text = match profile.own_folder_mode {
        OwnFolderMode::Sandbox => "запись в песочницу",
        OwnFolderMode::DirectWrite => "запись в свою папку",
    };
    let safe_name = profile.name.replace(['\'', '"', '<', '>', '&'], "");
    let script = format!(
        "$xml = '<toast><visual><binding template=\"ToastGeneric\"><text>Isolated Execution: {safe_name}</text><text>{net_text} • {folder_text}</text></binding></visual></toast>';\
        [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null;\
        [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null;\
        $doc = New-Object Windows.Data.Xml.Dom.XmlDocument; $doc.LoadXml($xml);\
        $t = [Windows.UI.Notifications.ToastNotification]::new($doc);\
        [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('IsoExec.ShellExtension_x59vd3sddfm34!IsoExec').Show($t)"
    );
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn open_sandbox_folder(profile: &Profile) {
    let box_dir = PathBuf::from(SANDBOX_ROOT).join(&profile.id);
    let target = if box_dir.exists() {
        box_dir
    } else {
        PathBuf::from(SANDBOX_ROOT)
    };
    let _ = Command::new("explorer.exe").arg(target).spawn();
}

pub fn clear_sandbox(profile: &Profile) -> Result<(), String> {
    let status = Command::new(START_EXE)
        .arg(format!("/box:{}", profile.id))
        .arg("delete_sandbox_silent")
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Ошибка очистки песочницы: {e}"))?;
    if !status.success() {
        return Err(format!("delete_sandbox_silent вернул код {:?}", status.code()));
    }
    Ok(())
}
