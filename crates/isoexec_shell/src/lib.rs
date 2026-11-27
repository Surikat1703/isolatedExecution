use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{
    implement, GUID, HRESULT, Interface, PWSTR, Ref,
};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, E_FAIL, E_NOINTERFACE, E_NOTIMPL, E_POINTER, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{
    CoTaskMemAlloc, IBindCtx, IClassFactory, IClassFactory_Impl,
};
use windows::Win32::UI::Shell::{
    IExplorerCommand, IExplorerCommand_Impl, IEnumExplorerCommand, IEnumExplorerCommand_Impl,
    IShellItemArray, ECF_HASSUBCOMMANDS, ECS_ENABLED, ECS_HIDDEN, SIGDN_FILESYSPATH,
};

// {7F9E4A21-3C1B-4D88-9A12-5E4B2D1F8C01}
const CLSID_ISOEXEC_CMD: GUID = GUID::from_u128(0x7f9e4a21_3c1b_4d88_9a12_5e4b2d1f8c01);

const ISOEXEC_EXE: &str = r"D:\Programs\isoexec\isoexec.exe";
const CREATE_NO_WINDOW: u32 = 0x08000000;

static DLL_REFS: AtomicU32 = AtomicU32::new(0);

fn alloc_pwstr(s: &str) -> windows::core::Result<PWSTR> {
    let wide: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * 2;
    unsafe {
        let ptr = CoTaskMemAlloc(bytes) as *mut u16;
        if ptr.is_null() {
            return Err(E_POINTER.into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        Ok(PWSTR(ptr))
    }
}

fn first_selected_path(psi_item_array: Ref<'_, IShellItemArray>) -> Option<String> {
    let arr = psi_item_array.as_ref()?;
    unsafe {
        let count = arr.GetCount().ok()?;
        if count != 1 {
            return None;
        }
        let item = arr.GetItemAt(0).ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pwstr.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0 as *const c_void));
        s
    }
}

fn is_supported_file(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe" | "bat" | "cmd" | "msi" | "ps1" | "vbs" | "lnk"
    )
}

#[derive(Clone, Copy)]
enum SubAction {
    Run,
    Config,
    Shortcut,
}

#[implement(IExplorerCommand)]
struct SubCommand {
    action: SubAction,
}

impl IExplorerCommand_Impl for SubCommand_Impl {
    fn GetTitle(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> windows::core::Result<PWSTR> {
        let title = match self.action {
            SubAction::Run => "Запустить изолированно",
            SubAction::Config => "Настроить и запустить...",
            SubAction::Shortcut => "Создать изолированный ярлык...",
        };
        alloc_pwstr(title)
    }

    fn GetIcon(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> windows::core::Result<PWSTR> {
        let icon = match self.action {
            SubAction::Run => r"D:\Programs\Sandboxie-Plus\SandMan.exe,0",
            SubAction::Config => r"C:\Windows\System32\shell32.dll,-317",
            SubAction::Shortcut => r"C:\Windows\System32\imageres.dll,-185",
        };
        alloc_pwstr(icon)
    }

    fn GetToolTip(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> windows::core::Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> windows::core::Result<GUID> {
        Ok(GUID::zeroed())
    }

    fn GetState(
        &self,
        _psiitemarray: Ref<'_, IShellItemArray>,
        _foktobeslow: windows::core::BOOL,
    ) -> windows::core::Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }

    fn Invoke(
        &self,
        psiitemarray: Ref<'_, IShellItemArray>,
        _pbc: Ref<'_, IBindCtx>,
    ) -> windows::core::Result<()> {
        let Some(path) = first_selected_path(psiitemarray) else {
            return Err(E_FAIL.into());
        };
        let subcmd = match self.action {
            SubAction::Run => "run",
            SubAction::Config => "config",
            SubAction::Shortcut => "shortcut",
        };
        let _ = Command::new(ISOEXEC_EXE)
            .arg(subcmd)
            .arg(&path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        Ok(())
    }

    fn GetFlags(&self) -> windows::core::Result<u32> {
        Ok(0)
    }

    fn EnumSubCommands(&self) -> windows::core::Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IEnumExplorerCommand)]
struct SubCommandEnum {
    index: AtomicU32,
}

impl IEnumExplorerCommand_Impl for SubCommandEnum_Impl {
    fn Next(
        &self,
        celt: u32,
        puco: *mut Option<IExplorerCommand>,
        pceltfetched: *mut u32,
    ) -> HRESULT {
        if puco.is_null() {
            return E_POINTER;
        }
        let actions = [SubAction::Run, SubAction::Config, SubAction::Shortcut];
        let mut fetched = 0u32;
        unsafe {
            while fetched < celt {
                let idx = self.index.load(Ordering::Relaxed) as usize;
                if idx >= actions.len() {
                    break;
                }
                self.index.store((idx + 1) as u32, Ordering::Relaxed);
                let cmd: IExplorerCommand = SubCommand { action: actions[idx] }.into();
                *puco.add(fetched as usize) = Some(cmd);
                fetched += 1;
            }
            if !pceltfetched.is_null() {
                *pceltfetched = fetched;
            }
        }
        if fetched == celt {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> windows::core::Result<()> {
        self.index.fetch_add(celt, Ordering::Relaxed);
        Ok(())
    }

    fn Reset(&self) -> windows::core::Result<()> {
        self.index.store(0, Ordering::Relaxed);
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IEnumExplorerCommand> {
        Ok(SubCommandEnum {
            index: AtomicU32::new(self.index.load(Ordering::Relaxed)),
        }
        .into())
    }
}

#[implement(IExplorerCommand)]
struct RootCommand;

impl IExplorerCommand_Impl for RootCommand_Impl {
    fn GetTitle(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> windows::core::Result<PWSTR> {
        alloc_pwstr("Isolated Execution")
    }

    fn GetIcon(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> windows::core::Result<PWSTR> {
        alloc_pwstr(r"D:\Programs\Sandboxie-Plus\SandMan.exe,0")
    }

    fn GetToolTip(&self, _psiitemarray: Ref<'_, IShellItemArray>) -> windows::core::Result<PWSTR> {
        alloc_pwstr("Запуск в изолированной среде")
    }

    fn GetCanonicalName(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_ISOEXEC_CMD)
    }

    fn GetState(
        &self,
        psiitemarray: Ref<'_, IShellItemArray>,
        _foktobeslow: windows::core::BOOL,
    ) -> windows::core::Result<u32> {
        if let Some(path) = first_selected_path(psiitemarray) {
            if is_supported_file(&path) {
                return Ok(ECS_ENABLED.0 as u32);
            }
        }
        Ok(ECS_HIDDEN.0 as u32)
    }

    fn Invoke(
        &self,
        _psiitemarray: Ref<'_, IShellItemArray>,
        _pbc: Ref<'_, IBindCtx>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn GetFlags(&self) -> windows::core::Result<u32> {
        Ok(ECF_HASSUBCOMMANDS.0 as u32)
    }

    fn EnumSubCommands(&self) -> windows::core::Result<IEnumExplorerCommand> {
        Ok(SubCommandEnum {
            index: AtomicU32::new(0),
        }
        .into())
    }
}

#[implement(IClassFactory)]
struct ClassFactory;

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<'_, windows::core::IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if punkouter.is_some() {
            return Err(E_NOINTERFACE.into());
        }
        if ppvobject.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        let cmd: IExplorerCommand = RootCommand.into();
        unsafe { cmd.query(riid, ppvobject).ok() }
    }

    fn LockServer(&self, flock: windows::core::BOOL) -> windows::core::Result<()> {
        if flock.as_bool() {
            DLL_REFS.fetch_add(1, Ordering::Relaxed);
        } else {
            DLL_REFS.fetch_sub(1, Ordering::Relaxed);
        }
        Ok(())
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    *ppv = std::ptr::null_mut();
    if *rclsid != CLSID_ISOEXEC_CMD {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = ClassFactory.into();
    factory.query(riid, ppv)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if DLL_REFS.load(Ordering::Relaxed) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
