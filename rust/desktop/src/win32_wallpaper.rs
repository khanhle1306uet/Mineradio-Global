use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use serde_json::{Value, json};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, HRGN, RGN_DIFF, RGN_OR, SetWindowRgn,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GWL_STYLE, GetParent, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextW, IsWindow, PostMessageW, SMTO_NORMAL, SW_HIDE, SW_SHOW,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageTimeoutW, SetForegroundWindow,
    SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_MOUSEMOVE, WS_CHILD, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

pub fn query_steam_registry_roots() -> Vec<PathBuf> {
    let queries = [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamExe"),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
    ];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (hive, subkey, value_name) in queries {
        if let Some(raw) = read_reg_sz(hive, subkey, value_name) {
            let trimmed = raw.trim().trim_matches('"').replace('/', "\\");
            if trimmed.is_empty() {
                continue;
            }
            let mut p = PathBuf::from(&trimmed);
            if trimmed.to_ascii_lowercase().ends_with("steam.exe")
                && let Some(parent) = p.parent()
            {
                p = parent.to_path_buf();
            }
            if p.is_dir() && seen.insert(p.to_string_lossy().to_ascii_lowercase()) {
                out.push(p);
            }
        }
    }
    out
}

fn read_reg_sz(hive: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let subkey_h = HSTRING::from(subkey);
    let val_h = HSTRING::from(value_name);
    let mut key = HKEY::default();
    // SAFETY: RegOpenKeyExW and RegQueryValueExW read a bounded UTF-16 buffer into a Vec<u16>.
    unsafe {
        if RegOpenKeyExW(hive, &subkey_h, 0, KEY_READ, &mut key).is_err() {
            return None;
        }
        let mut reg_type = 0u32;
        let mut buf_bytes = 0u32;
        let status = RegQueryValueExW(
            key,
            &val_h,
            None,
            Some((&mut reg_type as *mut u32).cast()),
            None,
            Some(&mut buf_bytes),
        );
        if status.is_err() || buf_bytes == 0 || buf_bytes > 32768 {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u16; (buf_bytes as usize).div_ceil(2)];
        let status2 = RegQueryValueExW(
            key,
            &val_h,
            None,
            Some((&mut reg_type as *mut u32).cast()),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut buf_bytes),
        );
        let _ = RegCloseKey(key);
        if status2.is_err() || reg_type != REG_SZ.0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

pub fn probe_wallpaper_engine_executable(steam_roots: &[PathBuf]) -> Option<PathBuf> {
    for root in steam_roots {
        let base = root
            .join("steamapps")
            .join("common")
            .join("wallpaper_engine");
        for exe in ["wallpaper64.exe", "wallpaper32.exe"] {
            let candidate = base.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn launch_wallpaper_engine_scene(
    exe: &Path,
    project_file: &Path,
    width: u32,
    height: u32,
    x: i32,
    y: i32,
) -> Result<Child, String> {
    let mut cmd = Command::new(exe);
    cmd.arg("-control")
        .arg("openWallpaper")
        .arg("-file")
        .arg(project_file)
        .arg("-playInWindow")
        .arg(format!("MineradioWE_{}", std::process::id()))
        .arg("-width")
        .arg(width.to_string())
        .arg("-height")
        .arg(height.to_string())
        .arg("-x")
        .arg(x.to_string())
        .arg("-y")
        .arg(y.to_string());
    cmd.spawn()
        .map_err(|e| format!("WALLPAPER_ENGINE_LAUNCH_FAILED: {e}"))
}

pub fn find_worker_w_hwnd() -> Option<isize> {
    // SAFETY: Standard Win32 WorkerW discovery via Progman + 0x052C + EnumWindows.
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1000,
            Some(&mut result),
        );

        let mut workerw: isize = 0;
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let defview = FindWindowExW(
                    hwnd,
                    HWND::default(),
                    w!("SHELLDLL_DefView"),
                    PCWSTR::null(),
                );
                if defview.is_ok_and(|h| !h.0.is_null())
                    && let Ok(sibling) =
                        FindWindowExW(HWND::default(), hwnd, w!("WorkerW"), PCWSTR::null())
                    && !sibling.0.is_null()
                {
                    let out = &mut *(lparam.0 as *mut isize);
                    *out = sibling.0 as isize;
                    return BOOL(0);
                }
                BOOL(1)
            }
        }
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM((&mut workerw as *mut isize) as isize),
        );
        if workerw != 0 {
            Some(workerw)
        } else {
            Some(progman.0 as isize)
        }
    }
}

pub fn find_desktop_listview_hwnd() -> Option<isize> {
    // SAFETY: Finds Explorer's SHELLDLL_DefView -> SysListView32 HWND.
    unsafe {
        let mut listview: isize = 0;
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                if let Ok(defview) = FindWindowExW(
                    hwnd,
                    HWND::default(),
                    w!("SHELLDLL_DefView"),
                    PCWSTR::null(),
                ) && !defview.0.is_null()
                    && let Ok(lv) = FindWindowExW(
                        defview,
                        HWND::default(),
                        w!("SysListView32"),
                        PCWSTR::null(),
                    )
                    && !lv.0.is_null()
                {
                    let out = &mut *(lparam.0 as *mut isize);
                    *out = lv.0 as isize;
                    return BOOL(0);
                }
                BOOL(1)
            }
        }
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM((&mut listview as *mut isize) as isize),
        );
        if listview != 0 { Some(listview) } else { None }
    }
}

pub fn attach_hwnd_to_worker_w(
    hwnd_raw: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Value, String> {
    let target = HWND(hwnd_raw as *mut _);
    let worker_raw =
        find_worker_w_hwnd().ok_or_else(|| "FULL_DESKTOP_WORKERW_NOT_FOUND".to_string())?;
    let worker = HWND(worker_raw as *mut _);

    // SAFETY: Validated HWND from Tauri window handle and WorkerW from EnumWindows.
    unsafe {
        if !IsWindow(target).as_bool() {
            return Err("FULL_DESKTOP_TARGET_NOT_FOUND".to_string());
        }
        let style = GetWindowLongPtrW(target, GWL_STYLE);
        let next_style = (style & !(WS_POPUP.0 as isize)) | (WS_CHILD.0 as isize);
        SetWindowLongPtrW(target, GWL_STYLE, next_style);
        let _ = SetParent(target, worker);
        let _ = SetWindowPos(
            target,
            HWND::default(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let parent = GetParent(target).unwrap_or_default();
        Ok(json!({
            "ok": true,
            "targetWindowId": hwnd_raw.to_string(),
            "parentWindowId": (parent.0 as isize).to_string(),
            "child": true,
        }))
    }
}

pub fn detach_hwnd_from_worker_w(
    hwnd_raw: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Result<Value, String> {
    let target = HWND(hwnd_raw as *mut _);
    // SAFETY: Restores WS_POPUP top-level window parenting and clears any window HRGN.
    unsafe {
        if !IsWindow(target).as_bool() {
            return Err("FULL_DESKTOP_TARGET_NOT_FOUND".to_string());
        }
        let _ = SetWindowRgn(target, HRGN::default(), true);
        let _ = SetParent(target, HWND::default());
        let style = GetWindowLongPtrW(target, GWL_STYLE);
        let next_style = (style & !(WS_CHILD.0 as isize)) | (WS_POPUP.0 as isize);
        SetWindowLongPtrW(target, GWL_STYLE, next_style);
        let _ = SetWindowPos(
            target,
            HWND::default(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_FRAMECHANGED,
        );
        Ok(json!({
            "ok": true,
            "targetWindowId": hwnd_raw.to_string(),
            "parentWindowId": "0",
            "child": false,
        }))
    }
}

pub fn set_desktop_icons_visible_win32(visible: bool) -> bool {
    let Some(lv_raw) = find_desktop_listview_hwnd() else {
        return false;
    };
    let lv = HWND(lv_raw as *mut _);
    // SAFETY: Toggles visibility of Explorer's desktop SysListView32.
    unsafe {
        let _ = ShowWindow(lv, if visible { SW_SHOW } else { SW_HIDE });
        true
    }
}

pub fn apply_icon_shield_region(hwnd_raw: isize, rects: &[(i32, i32, i32, i32)]) -> bool {
    let target = HWND(hwnd_raw as *mut _);
    // SAFETY: Builds composite HRGN subtracting icon shield rects from window rect.
    unsafe {
        if !IsWindow(target).as_bool() {
            return false;
        }
        if rects.is_empty() {
            return SetWindowRgn(target, HRGN::default(), true) != 0;
        }
        let mut wr = RECT::default();
        if GetWindowRect(target, &mut wr).is_err() {
            return false;
        }
        let full = CreateRectRgn(
            0,
            0,
            (wr.right - wr.left).max(1),
            (wr.bottom - wr.top).max(1),
        );
        if full.0.is_null() {
            return false;
        }
        let cut = CreateRectRgn(0, 0, 0, 0);
        if cut.0.is_null() {
            let _ = DeleteObject(full);
            return false;
        }
        for &(x, y, w, h) in rects {
            let r = CreateRectRgn(x, y, x + w.max(1), y + h.max(1));
            if !r.0.is_null() {
                let _ = CombineRgn(cut, cut, r, RGN_OR);
                let _ = DeleteObject(r);
            }
        }
        let result_rgn = CreateRectRgn(0, 0, 0, 0);
        let _ = CombineRgn(result_rgn, full, cut, RGN_DIFF);
        let _ = DeleteObject(full);
        let _ = DeleteObject(cut);
        let ok = SetWindowRgn(target, result_rgn, true) != 0;
        if !ok {
            let _ = DeleteObject(result_rgn);
        }
        ok
    }
}

pub fn focus_hwnd_win32(hwnd_raw: isize) -> bool {
    let target = HWND(hwnd_raw as *mut _);
    // SAFETY: Standard Win32 SetForegroundWindow call on valid window HWND.
    unsafe { IsWindow(target).as_bool() && SetForegroundWindow(target).as_bool() }
}

pub fn register_dwm_thumbnail(dest_hwnd_raw: isize, src_hwnd_raw: isize) -> Result<isize, String> {
    let dest = HWND(dest_hwnd_raw as *mut _);
    let src = HWND(src_hwnd_raw as *mut _);
    // SAFETY: DwmRegisterThumbnail registers a thumbnail handle between two valid HWNDs.
    unsafe {
        DwmRegisterThumbnail(dest, src).map_err(|e| format!("DWM_REGISTER_THUMBNAIL_FAILED: {e}"))
    }
}

pub fn update_dwm_thumbnail(
    thumb_id: isize,
    dest_rect: (i32, i32, i32, i32),
    opacity: u8,
    visible: bool,
) -> bool {
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_OPACITY
            | DWM_TNP_VISIBLE
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: RECT {
            left: dest_rect.0,
            top: dest_rect.1,
            right: dest_rect.2,
            bottom: dest_rect.3,
        },
        rcSource: RECT::default(),
        opacity,
        fVisible: BOOL(i32::from(visible)),
        fSourceClientAreaOnly: BOOL(1),
    };
    // SAFETY: DwmUpdateThumbnailProperties updates an active registered DWM thumbnail.
    unsafe { DwmUpdateThumbnailProperties(thumb_id, &props).is_ok() }
}

pub fn unregister_dwm_thumbnail(thumb_id: isize) {
    // SAFETY: DwmUnregisterThumbnail releases a previously registered thumbnail handle.
    unsafe {
        let _ = DwmUnregisterThumbnail(thumb_id);
    }
}

pub fn forward_pointer_to_hwnd(hwnd_raw: isize, x_unit: u32, y_unit: u32) {
    let target = HWND(hwnd_raw as *mut _);
    // SAFETY: Reads target client rect and posts WM_MOUSEMOVE with scaled coordinates.
    unsafe {
        if !IsWindow(target).as_bool() {
            return;
        }
        let mut wr = RECT::default();
        if GetWindowRect(target, &mut wr).is_err() {
            return;
        }
        let w = (wr.right - wr.left).max(1);
        let h = (wr.bottom - wr.top).max(1);
        let px = ((x_unit as i64 * w as i64) / 65535) as i32;
        let py = ((y_unit as i64 * h as i64) / 65535) as i32;
        let lparam = ((py & 0xffff) << 16) | (px & 0xffff);
        let _ = PostMessageW(target, WM_MOUSEMOVE, WPARAM(0), LPARAM(lparam as isize));
    }
}

pub fn find_window_by_title_prefix(prefix: &str) -> Option<isize> {
    let target_prefix = prefix.to_string();
    struct Ctx {
        prefix: String,
        found: isize,
    }
    let mut ctx = Ctx {
        prefix: target_prefix,
        found: 0,
    };
    // SAFETY: EnumWindows scans top-level windows to locate spawned WE window by title prefix.
    unsafe {
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let ctx = &mut *(lparam.0 as *mut Ctx);
                let mut buf = [0u16; 256];
                let len = GetWindowTextW(hwnd, &mut buf);
                if len > 0 {
                    let title = String::from_utf16_lossy(&buf[..len as usize]);
                    if title.starts_with(&ctx.prefix) {
                        ctx.found = hwnd.0 as isize;
                        return BOOL(0);
                    }
                }
                BOOL(1)
            }
        }
        let _ = EnumWindows(Some(enum_proc), LPARAM((&mut ctx as *mut Ctx) as isize));
    }
    if ctx.found != 0 {
        Some(ctx.found)
    } else {
        None
    }
}
