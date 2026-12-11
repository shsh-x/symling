use std::ffi::c_void;
use std::ptr::null_mut;

const COINIT_APARTMENTTHREADED: u32 = 0x2;
const CLSCTX_INPROC_SERVER: u32 = 0x1;
const S_OK: i32 = 0;
const S_FALSE: i32 = 1;
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

const FOS_OVERWRITEPROMPT: u32 = 0x0000_0002;
const FOS_PICKFOLDERS: u32 = 0x0000_0020;
const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
const FOS_PATHMUSTEXIST: u32 = 0x0000_0800;
const FOS_FILEMUSTEXIST: u32 = 0x0000_1000;

const SIGDN_FILESYSPATH: i32 = 0x8005_8000_u32 as i32;

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct ComDlgFilterSpec {
    psz_name: *const u16,
    psz_spec: *const u16,
}

// {C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}
const CLSID_FILE_SAVE_DIALOG: Guid = Guid {
    data1: 0xC0B4_E2F3,
    data2: 0xBA21,
    data3: 0x4773,
    data4: [0x8D, 0xBA, 0x33, 0x5E, 0xC9, 0x46, 0xEB, 0x8B],
};

// {84BCCD23-5FDE-4CDB-AEA4-AF64B83D78AB}
const IID_IFILE_SAVE_DIALOG: Guid = Guid {
    data1: 0x84BC_CD23,
    data2: 0x5FDE,
    data3: 0x4CDB,
    data4: [0xAE, 0xA4, 0xAF, 0x64, 0xB8, 0x3D, 0x78, 0xAB],
};

// {DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}
const CLSID_FILE_OPEN_DIALOG: Guid = Guid {
    data1: 0xDC1C_5A9C,
    data2: 0xE88A,
    data3: 0x4DDE,
    data4: [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
};

// {D57C7288-D4AD-4768-BE02-9D969532D960}
const IID_IFILE_OPEN_DIALOG: Guid = Guid {
    data1: 0xD57C_7288,
    data2: 0xD4AD,
    data3: 0x4768,
    data4: [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60],
};

#[repr(C)]
struct IUnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IShellItemVtbl {
    base: IUnknownVtbl,
    bind_to_handler: *const c_void,
    get_parent: *const c_void,
    get_display_name: unsafe extern "system" fn(*mut c_void, i32, *mut *mut u16) -> i32,
}

#[repr(C)]
struct IFileOpenDialogVtbl {
    base: IUnknownVtbl,
    show: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
    set_file_types: unsafe extern "system" fn(*mut c_void, u32, *const ComDlgFilterSpec) -> i32,
    set_file_type_index: *const c_void,
    get_file_type_index: *const c_void,
    advise: *const c_void,
    unadvise: *const c_void,
    set_options: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    get_options: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32,
    set_default_folder: *const c_void,
    set_folder: *const c_void,
    get_folder: *const c_void,
    get_current_selection: *const c_void,
    set_file_name: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    get_file_name: *const c_void,
    set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    set_ok_button_label: *const c_void,
    set_file_name_label: *const c_void,
    get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        rclsid: *const Guid,
        p_unk_outer: *mut c_void,
        dw_cls_context: u32,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
    fn CoTaskMemFree(pv: *mut c_void);
}

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn pwstr_to_string(ptr: *mut u16) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    Some(String::from_utf16_lossy(slice))
}

unsafe fn open_file_dialog(
    title: &str,
    options_mask: u32,
    filter: Option<(&str, &str)>,
) -> Option<String> {
    let hr_init = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED);
    let _guard = if hr_init == S_OK || hr_init == S_FALSE {
        ComGuard(true)
    } else if hr_init == RPC_E_CHANGED_MODE {
        ComGuard(false)
    } else {
        return None;
    };

    let mut dialog: *mut c_void = null_mut();
    let hr = CoCreateInstance(
        &CLSID_FILE_OPEN_DIALOG,
        null_mut(),
        CLSCTX_INPROC_SERVER,
        &IID_IFILE_OPEN_DIALOG,
        &mut dialog,
    );
    if hr != S_OK || dialog.is_null() {
        return None;
    }

    let vtbl = &*(*(dialog as *const *const IFileOpenDialogVtbl));

    let mut existing_opts: u32 = 0;
    if (vtbl.get_options)(dialog, &mut existing_opts) == S_OK {
        let new_opts = (existing_opts & !FOS_OVERWRITEPROMPT) | options_mask;
        let _ = (vtbl.set_options)(dialog, new_opts);
    }

    let title_w = to_wide_null(title);
    let _ = (vtbl.set_title)(dialog, title_w.as_ptr());

    let _filter_buffers: Option<(Vec<u16>, Vec<u16>)> = if let Some((name, spec)) = filter {
        let name_w = to_wide_null(name);
        let spec_w = to_wide_null(spec);
        let spec_item = ComDlgFilterSpec {
            psz_name: name_w.as_ptr(),
            psz_spec: spec_w.as_ptr(),
        };
        let _ = (vtbl.set_file_types)(dialog, 1, &spec_item);
        Some((name_w, spec_w))
    } else {
        None
    };

    let hwnd = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
    let show_hr = (vtbl.show)(dialog, hwnd);
    let mut result_path = None;
    if show_hr == S_OK {
        let mut item: *mut c_void = null_mut();
        if (vtbl.get_result)(dialog, &mut item) == S_OK && !item.is_null() {
            let item_vtbl = &*(*(item as *const *const IShellItemVtbl));
            let mut path_ptr: *mut u16 = null_mut();
            if (item_vtbl.get_display_name)(item, SIGDN_FILESYSPATH, &mut path_ptr) == S_OK {
                result_path = pwstr_to_string(path_ptr);
                CoTaskMemFree(path_ptr as *mut c_void);
            }
            (item_vtbl.base.release)(item);
        }
    }

    (vtbl.base.release)(dialog);
    result_path
}

/// Opens a native Windows folder picker via `IFileOpenDialog` (`FOS_PICKFOLDERS`).
pub(crate) fn pick_folder_native(title: &str) -> Option<String> {
    unsafe {
        open_file_dialog(
            title,
            FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
            None,
        )
    }
}

/// Opens a native Windows file picker filtered to `.exe` and `.msi` installers.
pub(crate) fn pick_installer_file_native() -> Option<String> {
    unsafe {
        open_file_dialog(
            "Select Installer (.exe or .msi)",
            FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST,
            Some(("Installers (*.exe;*.msi)", "*.exe;*.msi")),
        )
    }
}

/// Opens a native Windows file open dialog filtered to `.json` backup files.
pub(crate) fn pick_backup_open_native() -> Option<String> {
    unsafe {
        open_file_dialog(
            "Import Symling Backup",
            FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST,
            Some(("Symling Backup (*.json)", "*.json")),
        )
    }
}

/// Opens a native Windows file save dialog for `.json` backup files.
pub(crate) fn pick_backup_save_native(default_name: &str) -> Option<String> {
    unsafe {
        let hr_init = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED);
        let _guard = if hr_init == S_OK || hr_init == S_FALSE {
            ComGuard(true)
        } else if hr_init == RPC_E_CHANGED_MODE {
            ComGuard(false)
        } else {
            return None;
        };

        let mut dialog: *mut c_void = null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_SAVE_DIALOG,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IFILE_SAVE_DIALOG,
            &mut dialog,
        );
        if hr != S_OK || dialog.is_null() {
            return None;
        }

        let vtbl = &*(*(dialog as *const *const IFileOpenDialogVtbl));

        let mut existing_opts: u32 = 0;
        if (vtbl.get_options)(dialog, &mut existing_opts) == S_OK {
            let new_opts = existing_opts | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
            let _ = (vtbl.set_options)(dialog, new_opts);
        }

        let title_w = to_wide_null("Export Symling Backup");
        let _ = (vtbl.set_title)(dialog, title_w.as_ptr());

        let fname_w = to_wide_null(default_name);
        let _ = (vtbl.set_file_name)(dialog, fname_w.as_ptr());

        let name_w = to_wide_null("Symling Backup (*.json)");
        let spec_w = to_wide_null("*.json");
        let spec_item = ComDlgFilterSpec {
            psz_name: name_w.as_ptr(),
            psz_spec: spec_w.as_ptr(),
        };
        let _ = (vtbl.set_file_types)(dialog, 1, &spec_item);

        let hwnd = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
        let show_hr = (vtbl.show)(dialog, hwnd);
        let mut result_path = None;
        if show_hr == S_OK {
            let mut item: *mut c_void = null_mut();
            if (vtbl.get_result)(dialog, &mut item) == S_OK && !item.is_null() {
                let item_vtbl = &*(*(item as *const *const IShellItemVtbl));
                let mut path_ptr: *mut u16 = null_mut();
                if (item_vtbl.get_display_name)(item, SIGDN_FILESYSPATH, &mut path_ptr) == S_OK {
                    result_path = pwstr_to_string(path_ptr);
                    CoTaskMemFree(path_ptr as *mut c_void);
                }
                (item_vtbl.base.release)(item);
            }
        }

        (vtbl.base.release)(dialog);
        result_path.map(|p| {
            if p.to_ascii_lowercase().ends_with(".json") {
                p
            } else {
                format!("{p}.json")
            }
        })
    }
}
