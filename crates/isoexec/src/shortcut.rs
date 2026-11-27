use crate::config::Profile;
use std::path::Path;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

pub fn create_shortcut(profile: &Profile, shortcut_path: &Path) -> Result<(), String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Не удалось определить путь к isoexec.exe: {e}"))?;
    let exe_str = exe_path.to_string_lossy().to_string();
    let args_str = format!("run --profile \"{}\"", profile.id);
    let work_dir = Path::new(&profile.target_path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let desc = format!("Изолированный запуск: {}", profile.name);

    let ext = Path::new(&profile.target_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (icon_path, icon_idx): (String, i32) = if ext == "exe" {
        (profile.target_path.clone(), 0)
    } else {
        (r"C:\Windows\System32\imageres.dll".to_string(), 11)
    };

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if hr.is_err() {
            return Err(format!("CoInitializeEx failed: {hr:?}"));
        }

        let res = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance ShellLink: {e}"))?;

            link.SetPath(&HSTRING::from(&exe_str))
                .map_err(|e| format!("SetPath: {e}"))?;
            link.SetArguments(&HSTRING::from(&args_str))
                .map_err(|e| format!("SetArguments: {e}"))?;
            if !work_dir.is_empty() {
                link.SetWorkingDirectory(&HSTRING::from(&work_dir))
                    .map_err(|e| format!("SetWorkingDirectory: {e}"))?;
            }
            link.SetDescription(&HSTRING::from(&desc))
                .map_err(|e| format!("SetDescription: {e}"))?;
            link.SetIconLocation(&HSTRING::from(&icon_path), icon_idx)
                .map_err(|e| format!("SetIconLocation: {e}"))?;

            let persist: IPersistFile = link
                .cast()
                .map_err(|e| format!("cast IPersistFile: {e}"))?;
            let out_h = HSTRING::from(shortcut_path.to_string_lossy().as_ref());
            persist
                .Save(PCWSTR(out_h.as_ptr()), true)
                .map_err(|e| format!("IPersistFile::Save: {e}"))?;

            Ok(())
        })();

        CoUninitialize();
        res
    }
}
