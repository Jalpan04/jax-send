use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
pub fn pick_files_native() -> Vec<PathBuf> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST,
        SIGDN_FILESYSPATH,
    };

    let mut results = Vec::new();
    unsafe {
        let init_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: Result<IFileOpenDialog, _> =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL);
        if let Ok(dlg) = dialog {
            if let Ok(opts) = dlg.GetOptions() {
                let _ = dlg.SetOptions(opts | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST);
            }
            if dlg.Show(None).is_ok() {
                if let Ok(arr) = dlg.GetResults() {
                    if let Ok(count) = arr.GetCount() {
                        for i in 0..count {
                            if let Ok(item) = arr.GetItemAt(i) {
                                if let Ok(pwstr) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                                    if !pwstr.is_null() {
                                        if let Ok(s) = pwstr.to_string() {
                                            results.push(PathBuf::from(s));
                                        }
                                        CoTaskMemFree(Some(pwstr.0 as *const _));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if init_hr.is_ok() {
            CoUninitialize();
        }
    }
    results
}

#[cfg(not(target_os = "windows"))]
pub fn pick_files_native() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(target_os = "windows")]
pub fn pick_folder_native() -> Option<PathBuf> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    let mut result = None;
    unsafe {
        let init_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: Result<IFileOpenDialog, _> =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL);
        if let Ok(dlg) = dialog {
            if let Ok(opts) = dlg.GetOptions() {
                let _ = dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_PATHMUSTEXIST);
            }
            if dlg.Show(None).is_ok() {
                if let Ok(item) = dlg.GetResult() {
                    if let Ok(pwstr) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                        if !pwstr.is_null() {
                            if let Ok(s) = pwstr.to_string() {
                                result = Some(PathBuf::from(s));
                            }
                            CoTaskMemFree(Some(pwstr.0 as *const _));
                        }
                    }
                }
            }
        }
        if init_hr.is_ok() {
            CoUninitialize();
        }
    }
    result
}

#[cfg(not(target_os = "windows"))]
pub fn pick_folder_native() -> Option<PathBuf> {
    None
}

/// Recursively collect all regular files inside `dir`, returning `(display_name, full_path, size)`.
pub fn collect_files_in_dir(root: &Path) -> Vec<(String, PathBuf, u64)> {
    let mut out = Vec::new();
    let base_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("folder");
    walk_dir(root, root, base_name, &mut out);
    out
}

fn walk_dir(base: &Path, current: &Path, root_label: &str, out: &mut Vec<(String, PathBuf, u64)>) {
    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_dir(base, &path, root_label, out);
        } else if path.is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let rel = path
                .strip_prefix(base)
                .ok()
                .and_then(|p| p.to_str())
                .map(|s| format!("{}/{}", root_label, s.replace('\\', "/")))
                .unwrap_or_else(|| {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file")
                        .to_string()
                });
            out.push((rel, path, size));
        }
    }
}
