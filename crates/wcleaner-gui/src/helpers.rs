// Standalone helpers: file pickers, explorer, admin, misc.

use super::*;

#[cfg(windows)]
pub(crate) fn drive_free_total(root: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = root
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut avail = 0u64;
    let mut total = 0u64;
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
    if ok != 0 && total > 0 {
        Some((avail, total))
    } else {
        None
    }
}

#[cfg(not(windows))]
pub(crate) fn drive_free_total(_root: &std::path::Path) -> Option<(u64, u64)> {
    None
}

pub(crate) fn handle_frameless_resize(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    let edge = 5.0;
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let left = pos.x <= screen.left() + edge;
    let right = pos.x >= screen.right() - edge;
    let top = pos.y <= screen.top() + edge;
    let bottom = pos.y >= screen.bottom() - edge;

    let dir = match (left, right, top, bottom) {
        (true, _, true, _) => Some((
            egui::ResizeDirection::NorthWest,
            egui::CursorIcon::ResizeNwSe,
        )),
        (_, true, true, _) => Some((
            egui::ResizeDirection::NorthEast,
            egui::CursorIcon::ResizeNeSw,
        )),
        (true, _, _, true) => Some((
            egui::ResizeDirection::SouthWest,
            egui::CursorIcon::ResizeNeSw,
        )),
        (_, true, _, true) => Some((
            egui::ResizeDirection::SouthEast,
            egui::CursorIcon::ResizeNwSe,
        )),
        (true, _, _, _) => Some((
            egui::ResizeDirection::West,
            egui::CursorIcon::ResizeHorizontal,
        )),
        (_, true, _, _) => Some((
            egui::ResizeDirection::East,
            egui::CursorIcon::ResizeHorizontal,
        )),
        (_, _, true, _) => Some((
            egui::ResizeDirection::North,
            egui::CursorIcon::ResizeVertical,
        )),
        (_, _, _, true) => Some((
            egui::ResizeDirection::South,
            egui::CursorIcon::ResizeVertical,
        )),
        _ => None,
    };

    if let Some((resize_dir, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_flat_row(
    ui: &mut egui::Ui,
    pal: Palette,
    selected: bool,
    show_checkbox: bool,
    tag_code: &str,
    tag_color: Color32,
    title: &str,
    subtle_pill: &str,
    right_metric: &str,
    metric_color: Color32,
) -> egui::Response {
    let row_height = 42.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, row_height), Sense::click());

    let bg = if selected {
        pal.bg_row_selected
    } else if resp.hovered() {
        pal.bg_row_hover
    } else {
        pal.bg_page
    };
    ui.painter()
        .rect_filled(rect.shrink2(Vec2::new(2.0, 1.0)), Rounding::same(6.0), bg);

    if selected {
        let bar = Rect::from_min_size(rect.left_top(), Vec2::new(3.0, rect.height()));
        ui.painter().rect_filled(bar, Rounding::ZERO, pal.accent);
    }

    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, pal.border_light),
    );

    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 14.0, rect.top()),
        Pos2::new((rect.right() - 20.0).max(rect.left() + 60.0), rect.bottom()),
    );

    let right_reserve = 175.0_f32.min(inner.width() * 0.42);
    let left_rect = Rect::from_min_max(
        inner.left_top(),
        Pos2::new(
            (inner.right() - right_reserve - 6.0).max(inner.left() + 60.0),
            inner.bottom(),
        ),
    );
    let right_rect = Rect::from_min_max(
        Pos2::new(inner.right() - right_reserve, inner.top()),
        inner.right_bottom(),
    );

    let mut left_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    left_ui.spacing_mut().item_spacing.x = 9.0;
    if show_checkbox {
        draw_vector_checkbox(&mut left_ui, pal, selected);
    }
    draw_square_tag(&mut left_ui, tag_code, tag_color);
    left_ui.add(
        egui::Label::new(
            egui::RichText::new(title)
                .size(13.2)
                .strong()
                .color(pal.text_primary),
        )
        .truncate(),
    );

    let mut right_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right_ui.label(
        egui::RichText::new(right_metric)
            .size(12.8)
            .strong()
            .color(metric_color),
    );
    right_ui.add_space(6.0);
    draw_subtle_tag(&mut right_ui, pal, subtle_pill);

    resp
}

pub(crate) fn draw_hairline(ui: &mut egui::Ui, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, pal.border_light),
    );
}

/// Centered empty-state hint cleanly floating inside the parent card (no nested box).
pub(crate) fn render_empty_state(ui: &mut egui::Ui, pal: Palette, text: &str) {
    let min_h = ui.available_height().max(120.0);
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(w, min_h),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.add_space((min_h * 0.42 - 10.0).max(20.0));
            ui.add(
                egui::Label::new(egui::RichText::new(text).color(pal.text_muted).size(13.0))
                    .wrap(),
            );
        },
    );
}

/// Opens a native Windows folder picker in an isolated STA PowerShell host so it is 100%
/// immune to COM concurrency mode (`RPC_E_CHANGED_MODE`) conflicts with `eframe`/`winit`.
#[cfg(windows)]
pub(crate) fn pick_folder_windows_sta(title: &str) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let safe_title = title.replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         Add-Type -AssemblyName System.Windows.Forms; \
         $f = New-Object System.Windows.Forms.Form; \
         $f.TopMost = $true; \
         $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
         $d.Description = '{}'; \
         $d.ShowNewFolderButton = $false; \
         if ($d.ShowDialog($f) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.SelectedPath }}; \
         $f.Dispose()",
        safe_title
    );

    if let Ok(output) = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-STA",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                let p = PathBuf::from(text);
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub(crate) fn pick_folder_windows_sta(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

#[cfg(windows)]
pub(crate) fn pick_ini_file_windows_sta(title: &str) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let safe_title = title.replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         Add-Type -AssemblyName System.Windows.Forms; \
         $f = New-Object System.Windows.Forms.Form; \
         $f.TopMost = $true; \
         $d = New-Object System.Windows.Forms.OpenFileDialog; \
         $d.Title = '{}'; \
         $d.Filter = 'INI Files (*.ini)|*.ini|All Files (*.*)|*.*'; \
         if ($d.ShowDialog($f) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.FileName }}; \
         $f.Dispose()",
        safe_title
    );

    if let Ok(output) = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-STA",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                let p = PathBuf::from(text);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub(crate) fn pick_ini_file_windows_sta(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("INI", &["ini"])
        .pick_file()
}

pub(crate) fn open_file_in_explorer(path: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path))
            .spawn();
    }
}

pub(crate) fn open_folder_in_explorer(dir: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
    }
}

/// Runs Windows native Disk Cleanup (`cleanmgr.exe /d C:`) and monitors its process
/// until it completes, is closed by the user, or cancelled from WCleaner.
pub(crate) fn run_and_monitor_windows_disk_cleanup(cancel: &AtomicBool) -> bool {
    #[cfg(windows)]
    {
        if let Ok(mut child) = std::process::Command::new("cleanmgr.exe")
            .args(["/d", "C:"])
            .spawn()
        {
            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                match child.try_wait() {
                    Ok(Some(_status)) => return true,
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(180)),
                    Err(_) => return false,
                }
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = cancel;
        false
    }
}

pub(crate) fn is_running_as_admin() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("fltmc.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub(crate) fn save_pending_elevated(task: &PendingElevatedTask) {
    let path = wcleaner_core::app_data_dir().join("pending_elevated.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(task) {
        let _ = std::fs::write(&path, json);
    }
}

pub(crate) fn take_pending_elevated() -> Option<PendingElevatedTask> {
    let path = wcleaner_core::app_data_dir().join("pending_elevated.json");
    let raw = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    serde_json::from_str(&raw).ok()
}

pub(crate) fn relaunch_as_admin() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(exe) = std::env::current_exe() {
            let exe_str = exe.to_string_lossy().replace('\'', "''");
            // Pass --admin-relaunch so the new elevated instance skips the
            // single-instance guard: the outgoing instance closes its window
            // right after spawning this, so the mutex may still be held.
            let script = format!(
                "Start-Process -FilePath '{}' -Verb RunAs -ArgumentList '--admin-relaunch'",
                exe_str
            );
            return std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .is_ok();
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Ensures only one GUI instance runs per user session.
///
/// Returns `false` when another instance already holds the single-instance
/// mutex; in that case the existing window is restored and brought to the
/// foreground so the user gets feedback instead of a silent no-op.
pub(crate) fn ensure_single_instance() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        const ERROR_ALREADY_EXISTS: u32 = 183;
        const SW_RESTORE: i32 = 9;

        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(
                lpMutexAttributes: *const std::ffi::c_void,
                bInitialOwner: i32,
                lpName: *const u16,
            ) -> *mut std::ffi::c_void;
            fn GetLastError() -> u32;
            fn FindWindowW(
                lpClassName: *const u16,
                lpWindowName: *const u16,
            ) -> *mut std::ffi::c_void;
            fn ShowWindow(hWnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
            fn SetForegroundWindow(hWnd: *mut std::ffi::c_void) -> i32;
        }

        fn wide(s: &str) -> Vec<u16> {
            std::ffi::OsStr::new(s)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        }

        let name = wide("Local\\WCleaner.SingleInstance");
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            // Never block startup because the guard itself failed.
            return true;
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // Another instance is running: try to focus its window.
            let title = wide("WCleaner");
            let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            if !hwnd.is_null() {
                unsafe {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
            }
            return false;
        }
        // The mutex handle is intentionally never closed: it stays open for
        // the lifetime of the process (released by the OS on exit), which is
        // exactly what keeps the single-instance guard in place.
        let _keep_alive = handle;
        true
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Scans one app's residuals, appending deduplicated items to `out`.
pub(crate) fn collect_residuals(
    app: &InstalledApp,
    out: &mut Vec<ResidualCleanupItem>,
    seen: &mut HashSet<String>,
) {
    for item in scan_residuals(app) {
        let key = match &item.kind {
            ResidualKind::Directory(p) => {
                format!("dir:{}", wcleaner_core::uninstall::normalize_dir_key(p))
            }
            ResidualKind::File(p) => {
                format!("file:{}", wcleaner_core::uninstall::normalize_dir_key(p))
            }
            ResidualKind::RegistryKey(k) => format!("reg:{}", k.to_ascii_lowercase()),
            ResidualKind::RegistryValue {
                key_path,
                value_name,
            } => format!(
                "regval:{}|{}",
                key_path.to_ascii_lowercase(),
                value_name.to_ascii_lowercase()
            ),
        };
        if seen.insert(key) {
            out.push(item);
        }
    }
}

pub(crate) fn truncate_middle(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 10 {
        return s.to_string();
    }
    let head = max_chars / 3;
    let tail = max_chars - head - 1;
    let left: String = chars[..head].iter().collect();
    let right: String = chars[chars.len() - tail..].iter().collect();
    format!("{}…{}", left, right)
}

/// Draws single-line left-aligned text strictly clipped to `max_right_x`,
/// middle-truncating by real measured glyph width so CJK/ASCII/long paths
/// can never overlap adjacent right-aligned sizes or buttons.
pub(crate) fn paint_clipped_middle(
    painter: &egui::Painter,
    left_center: Pos2,
    max_right_x: f32,
    text: &str,
    font: egui::FontId,
    color: Color32,
) {
    let max_w = (max_right_x - left_center.x).max(0.0);
    if max_w < 8.0 || text.is_empty() {
        return;
    }
    let full = painter.layout_no_wrap(text.to_string(), font.clone(), color);
    let galley = if full.size().x <= max_w {
        full
    } else {
        let len = text.chars().count();
        let mut lo = 10usize.min(len);
        let mut hi = len;
        let mut best = String::from("…");
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let cand = truncate_middle(text, mid);
            let w = painter
                .layout_no_wrap(cand.clone(), font.clone(), color)
                .size()
                .x;
            if w <= max_w {
                best = cand;
                lo = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                hi = mid - 1;
            }
        }
        painter.layout_no_wrap(best, font, color)
    };
    let h = galley.size().y;
    let clip = Rect::from_min_max(
        Pos2::new(left_center.x, left_center.y - h),
        Pos2::new(max_right_x, left_center.y + h),
    );
    painter.with_clip_rect(clip).galley(
        Pos2::new(left_center.x, left_center.y - h * 0.5),
        galley,
        color,
    );
}

pub(crate) fn list_custom_files() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let dir = custom_rules_dir();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for item in rd.flatten() {
            let p = item.path();
            if p.extension().and_then(|s| s.to_str()) == Some("ini") {
                let name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("custom")
                    .to_string();
                out.push((name, p));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub(crate) fn install_chinese_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cn_font".into(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cn_font".into());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cn_font".into());
            break;
        }
    }
    ctx.set_fonts(fonts);
}
