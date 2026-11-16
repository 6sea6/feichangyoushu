//! Lightweight native Win32 layered splash card ("斐常有数") with zero WebView overhead.
//! Can run either in-process on a dedicated UI thread or standalone via `migration/splash.rs`.

#![allow(dead_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_TIMER: u32 = 0x0113;
const WM_APP_REFRESH: u32 = 0x8001;
const SW_SHOWNOACTIVATE: i32 = 4;
const HWND_TOP: isize = 0;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SPI_GETWORKAREA: u32 = 0x0030;
const ULW_ALPHA: u32 = 0x0000_0002;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;
const LOGPIXELSX: i32 = 88;
const TRANSPARENT: i32 = 1;
const DT_CENTER: u32 = 0x0001;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DT_NOPREFIX: u32 = 0x0800;
const DT_END_ELLIPSIS: u32 = 0x8000;
const FW_NORMAL: i32 = 400;
const FW_SEMIBOLD: i32 = 600;
const FW_BOLD: i32 = 700;
const DEFAULT_CHARSET: u32 = 1;
const CLEARTYPE_QUALITY: u32 = 5;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_OBJECT_0: u32 = 0;
const TIMER_ID: usize = 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Size {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BlendFunction {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: isize,
    h_icon: isize,
    h_cursor: isize,
    hbr_background: isize,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: isize,
}

#[repr(C)]
#[derive(Default)]
struct Msg {
    hwnd: isize,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
    fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
    fn CloseHandle(object: isize) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
    fn RegisterClassExW(wcx: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        hwnd_parent: isize,
        menu: isize,
        instance: isize,
        param: *const (),
    ) -> isize;
    fn DestroyWindow(hwnd: isize) -> i32;
    fn DefWindowProcW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
    fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
    fn SetWindowPos(
        hwnd: isize,
        insert_after: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    fn UpdateLayeredWindow(
        hwnd: isize,
        hdc_dst: isize,
        ppt_dst: *const Point,
        psize: *const Size,
        hdc_src: isize,
        ppt_src: *const Point,
        cr_key: u32,
        pblend: *const BlendFunction,
        flags: u32,
    ) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, pv_param: *mut Rect, win_ini: u32) -> i32;
    fn SetTimer(hwnd: isize, id_event: usize, elapse: u32, timer_func: usize) -> usize;
    fn KillTimer(hwnd: isize, id_event: usize) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(exit_code: i32);
    fn PostMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
    fn LoadCursorW(instance: isize, cursor_name: *const u16) -> isize;
    fn DrawTextW(hdc: isize, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetDeviceCaps(hdc: isize, index: i32) -> i32;
    fn CreateCompatibleDC(hdc: isize) -> isize;
    fn DeleteDC(hdc: isize) -> i32;
    fn CreateDIBSection(
        hdc: isize,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut u32,
        section: isize,
        offset: u32,
    ) -> isize;
    fn SelectObject(hdc: isize, obj: isize) -> isize;
    fn DeleteObject(obj: isize) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        char_set: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face_name: *const u16,
    ) -> isize;
    fn SetBkMode(hdc: isize, mode: i32) -> i32;
    fn SetTextColor(hdc: isize, color: u32) -> u32;
    fn GdiFlush() -> i32;
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[inline]
fn colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[inline]
fn pack_premul(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let af = a as u32;
    let pr = (r as u32 * af + 127) / 255;
    let pg = (g as u32 * af + 127) / 255;
    let pb = (b as u32 * af + 127) / 255;
    (af << 24) | (pr << 16) | (pg << 8) | pb
}

#[inline]
fn blend_over(dst: u32, r: u8, g: u8, b: u8, alpha: f32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    if a == 0 {
        return dst;
    }
    if a >= 255 {
        return (255u32 << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    }
    let sr = (r as u32 * a + 127) / 255;
    let sg = (g as u32 * a + 127) / 255;
    let sb = (b as u32 * a + 127) / 255;
    let da = (dst >> 24) & 0xff;
    let dr = (dst >> 16) & 0xff;
    let dg = (dst >> 8) & 0xff;
    let db = dst & 0xff;
    let inv = 255 - a;
    let oa = a + (da * inv + 127) / 255;
    let or = sr + (dr * inv + 127) / 255;
    let og = sg + (dg * inv + 127) / 255;
    let ob = sb + (db * inv + 127) / 255;
    (oa << 24) | (or << 16) | (og << 8) | ob
}

#[inline]
fn rounded_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let qx = (px - cx).abs() - (half_w - radius);
    let qy = (py - cy).abs() - (half_h - radius);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius
}

#[inline]
fn dist_to_segment_sq(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len_sq = vx * vx + vy * vy;
    let t = if len_sq > 1e-6 {
        ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = px - (ax + t * vx);
    let dy = py - (ay + t * vy);
    dx * dx + dy * dy
}

/// Exact SDF of the `crates/desktop/icons/icon.svg` (`256x256` coordinate space) `π` mark.
fn icon_pi_distance(ux: f32, uy: f32) -> f32 {
    // M56 68h144 | M83 72l-8 115 | M167 72v102 q0 20 22 12
    let mut best_sq = dist_to_segment_sq(ux, uy, 56.0, 68.0, 200.0, 68.0);
    best_sq = best_sq.min(dist_to_segment_sq(ux, uy, 83.0, 72.0, 75.0, 187.0));
    best_sq = best_sq.min(dist_to_segment_sq(ux, uy, 167.0, 72.0, 167.0, 174.0));
    // Sample quadratic Bezier from (167, 174) control (167, 194) to (189, 186) in 8 segments
    let (mut prev_x, mut prev_y) = (167.0f32, 174.0f32);
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        let omt = 1.0 - t;
        let nx = omt * omt * 167.0 + 2.0 * omt * t * 167.0 + t * t * 189.0;
        let ny = omt * omt * 174.0 + 2.0 * omt * t * 194.0 + t * t * 186.0;
        best_sq = best_sq.min(dist_to_segment_sq(ux, uy, prev_x, prev_y, nx, ny));
        prev_x = nx;
        prev_y = ny;
    }
    best_sq.sqrt() - 8.5
}

struct SplashCanvas {
    width: i32,
    height: i32,
    mem_dc: isize,
    dib: isize,
    old_bmp: isize,
    bits: *mut u32,
    title_font: isize,
    subtitle_font: isize,
}

impl SplashCanvas {
    unsafe fn create(scale: f32) -> Option<Self> {
        let width = (420.0 * scale).round() as i32;
        let height = (208.0 * scale).round() as i32;
        let screen_dc = unsafe { GetDC(0) };
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        unsafe { ReleaseDC(0, screen_dc) };
        if mem_dc == 0 {
            return None;
        }
        let bmi = BitmapInfo {
            bmi_header: BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: width,
                bi_height: -height, // top-down DIB
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0,
                bi_size_image: (width * height * 4) as u32,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };
        let mut bits: *mut u32 = ptr::null_mut();
        let dib = unsafe { CreateDIBSection(mem_dc, &bmi, 0, &mut bits, 0, 0) };
        if dib == 0 || bits.is_null() {
            unsafe { DeleteDC(mem_dc) };
            return None;
        }
        let old_bmp = unsafe { SelectObject(mem_dc, dib) };
        let face = wide_null("Microsoft YaHei UI");
        let title_font = unsafe {
            CreateFontW(
                -(24.0 * scale).round() as i32,
                0,
                0,
                0,
                FW_BOLD,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                0,
                0,
                CLEARTYPE_QUALITY,
                0,
                face.as_ptr(),
            )
        };
        let subtitle_font = unsafe {
            CreateFontW(
                -(12.0 * scale).round() as i32,
                0,
                0,
                0,
                FW_SEMIBOLD,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                0,
                0,
                CLEARTYPE_QUALITY,
                0,
                face.as_ptr(),
            )
        };

        let pad = 16.0 * scale;
        let card_cx = width as f32 * 0.5;
        let card_cy = height as f32 * 0.5;
        let card_hw = width as f32 * 0.5 - pad;
        let card_hh = height as f32 * 0.5 - pad;
        let card_r = 18.0 * scale;

        let icon_size = 64.0 * scale;
        let icon_cx = card_cx;
        let icon_cy = pad + 56.0 * scale;
        let icon_half = icon_size * 0.5;
        let icon_r = icon_size * (48.0 / 256.0);

        let len = (width * height) as usize;
        let slice = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        for y in 0..height {
            let py = y as f32 + 0.5;
            for x in 0..width {
                let px = x as f32 + 0.5;
                let mut pixel = 0u32;

                // Soft ambient shadow around the rounded card
                let shadow_d = rounded_rect_sdf(
                    px,
                    py - 3.5 * scale,
                    card_cx,
                    card_cy,
                    card_hw,
                    card_hh,
                    card_r,
                );
                if shadow_d < 14.0 * scale {
                    let t = (1.0 - (shadow_d.max(0.0) / (14.0 * scale))).clamp(0.0, 1.0);
                    let shadow_alpha = 0.16 * t * t;
                    pixel = pack_premul(22, 46, 38, (shadow_alpha * 255.0) as u8);
                }

                // Warm cream card fill (#F8FAF7) + 1px sage border (#D6E1DA)
                let card_d = rounded_rect_sdf(px, py, card_cx, card_cy, card_hw, card_hh, card_r);
                if card_d < 0.75 {
                    let cov = (0.5 - card_d).clamp(0.0, 1.0);
                    // Subtle warm gradient from top (#FAFBF9) to bottom (#F3F6F1)
                    let vt = ((py - pad) / (card_hh * 2.0)).clamp(0.0, 1.0);
                    let cr = (250.0 - 6.0 * vt) as u8;
                    let cg = (251.0 - 5.0 * vt) as u8;
                    let cb = (249.0 - 7.0 * vt) as u8;
                    pixel = blend_over(pixel, cr, cg, cb, cov);

                    // 1px border ring
                    let border_cov = (1.15 * scale - card_d.abs()).clamp(0.0, 1.0) * cov;
                    if border_cov > 0.01 && card_d > -1.2 * scale {
                        pixel = blend_over(pixel, 211, 223, 215, border_cov * 0.9);
                    }
                }

                // Soft icon drop shadow
                let icon_sh = rounded_rect_sdf(
                    px,
                    py - 2.0 * scale,
                    icon_cx,
                    icon_cy,
                    icon_half,
                    icon_half,
                    icon_r,
                );
                if icon_sh < 7.0 * scale && card_d < -1.0 {
                    let st = (1.0 - icon_sh.max(0.0) / (7.0 * scale)).clamp(0.0, 1.0);
                    pixel = blend_over(pixel, 25, 82, 62, 0.18 * st * st);
                }

                // Official emerald app icon (#26765A) + white `π` glyph
                let icon_d = rounded_rect_sdf(px, py, icon_cx, icon_cy, icon_half, icon_half, icon_r);
                if icon_d < 0.75 {
                    let icov = (0.5 - icon_d).clamp(0.0, 1.0);
                    pixel = blend_over(pixel, 38, 118, 90, icov);

                    let ux = (px - (icon_cx - icon_half)) / icon_size * 256.0;
                    let uy = (py - (icon_cy - icon_half)) / icon_size * 256.0;
                    let pi_d_px = icon_pi_distance(ux, uy) * (icon_size / 256.0);
                    if pi_d_px < 0.85 {
                        let pcov = (0.55 - pi_d_px).clamp(0.0, 1.0) * icov;
                        pixel = blend_over(pixel, 255, 255, 255, pcov);
                    }
                }

                slice[(y * width + x) as usize] = pixel;
            }
        }

        let inset = (pad + card_r * 0.45).ceil() as i32;
        let opaque_interior = Rect {
            left: inset,
            top: (108.0 * scale).round() as i32,
            right: width - inset,
            bottom: (172.0 * scale).round() as i32,
        };

        // Draw crisp GDI brand typography inside the opaque card interior
        unsafe {
            SetBkMode(mem_dc, TRANSPARENT);

            let old_font = SelectObject(mem_dc, title_font);
            SetTextColor(mem_dc, colorref(33, 87, 69));
            let title = wide_null("斐常有数");
            let mut title_rc = Rect {
                left: opaque_interior.left,
                top: (112.0 * scale).round() as i32,
                right: opaque_interior.right,
                bottom: (146.0 * scale).round() as i32,
            };
            DrawTextW(
                mem_dc,
                title.as_ptr(),
                (title.len() - 1) as i32,
                &mut title_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(mem_dc, subtitle_font);
            SetTextColor(mem_dc, colorref(122, 139, 130));
            let subtitle = wide_null("数 学 教 学 工 作 台");
            let mut sub_rc = Rect {
                left: opaque_interior.left,
                top: (146.0 * scale).round() as i32,
                right: opaque_interior.right,
                bottom: (168.0 * scale).round() as i32,
            };
            DrawTextW(
                mem_dc,
                subtitle.as_ptr(),
                (subtitle.len() - 1) as i32,
                &mut sub_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(mem_dc, old_font);
            GdiFlush();
        }

        // Restore opaque alpha=255 inside the opaque interior rect where GDI DrawTextW wrote RGB
        let slice = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        let y0 = opaque_interior.top.clamp(0, height);
        let y1 = opaque_interior.bottom.clamp(0, height);
        let x0 = opaque_interior.left.clamp(0, width);
        let x1 = opaque_interior.right.clamp(0, width);
        for y in y0..y1 {
            let row = (y * width) as usize;
            for x in x0..x1 {
                slice[row + x as usize] |= 0xff00_0000;
            }
        }

        Some(Self {
            width,
            height,
            mem_dc,
            dib,
            old_bmp,
            bits,
            title_font,
            subtitle_font,
        })
    }

    unsafe fn present(&self, hwnd: isize, pos: Point) {
        let size = Size {
            cx: self.width,
            cy: self.height,
        };
        let src_pt = Point { x: 0, y: 0 };
        let blend = BlendFunction {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: 255,
            alpha_format: AC_SRC_ALPHA,
        };
        let screen_dc = unsafe { GetDC(0) };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                screen_dc,
                &pos,
                &size,
                self.mem_dc,
                &src_pt,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(0, screen_dc);
        }
    }
}

impl Drop for SplashCanvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.old_bmp);
            if self.title_font != 0 {
                DeleteObject(self.title_font);
            }
            if self.subtitle_font != 0 {
                DeleteObject(self.subtitle_font);
            }
            if self.dib != 0 {
                DeleteObject(self.dib);
            }
            if self.mem_dc != 0 {
                DeleteDC(self.mem_dc);
            }
        }
    }
}

unsafe extern "system" fn splash_wnd_proc(
    hwnd: isize,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match msg {
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) },
    }
}

fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return true;
    }
    let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if handle == 0 {
        return false;
    }
    let wait = unsafe { WaitForSingleObject(handle, 0) };
    unsafe { CloseHandle(handle) };
    wait != WAIT_OBJECT_0
}

fn read_state_file(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    let trimmed = content.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.lines().next().unwrap_or(trimmed).trim().to_owned())
    }
}

pub struct SplashLoopOptions {
    pub initial_stage: String,
    pub shared_stage: Option<Arc<Mutex<String>>>,
    pub state_file: Option<PathBuf>,
    pub owner_pid: Option<u32>,
    pub max_lifetime: Duration,
    pub hwnd_slot: Option<Arc<AtomicIsize>>,
    pub closed_flag: Option<Arc<AtomicBool>>,
}

pub fn run_splash_loop(options: SplashLoopOptions) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(-4isize);
    }
    let screen_dc = unsafe { GetDC(0) };
    let dpi = if screen_dc != 0 {
        let d = unsafe { GetDeviceCaps(screen_dc, LOGPIXELSX) };
        unsafe { ReleaseDC(0, screen_dc) };
        if d > 0 { d } else { 96 }
    } else {
        96
    };
    let scale = (dpi as f32 / 96.0).clamp(1.0, 3.0);
    let Some(canvas) = (unsafe { SplashCanvas::create(scale) }) else {
        return;
    };

    let mut work_area = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work_area, 0);
    }
    let pos = Point {
        x: work_area.left + ((work_area.right - work_area.left) - canvas.width) / 2,
        y: work_area.top + ((work_area.bottom - work_area.top) - canvas.height) / 2,
    };

    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let class_name = wide_null("FeichangMathNativeSplashClass");
    let window_title = wide_null("斐常有数");
    let wcx = WndClassExW {
        cb_size: std::mem::size_of::<WndClassExW>() as u32,
        style: 0,
        lpfn_wnd_proc: splash_wnd_proc,
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: instance,
        h_icon: 0,
        h_cursor: unsafe { LoadCursorW(0, 32512usize as *const u16) },
        hbr_background: 0,
        lpsz_menu_name: ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: 0,
    };
    unsafe {
        let _ = RegisterClassExW(&wcx);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_POPUP,
            pos.x,
            pos.y,
            canvas.width,
            canvas.height,
            0,
            0,
            instance,
            ptr::null(),
        )
    };
    if hwnd == 0 {
        return;
    }
    if let Some(slot) = &options.hwnd_slot {
        slot.store(hwnd, Ordering::SeqCst);
        if options
            .closed_flag
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst))
        {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            slot.store(0, Ordering::SeqCst);
            return;
        }
    }

    if let Some(file) = &options.state_file {
        if read_state_file(file).is_some_and(|text| text.eq_ignore_ascii_case("CLOSE")) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return;
        }
    }

    let started = Instant::now();
    unsafe {
        canvas.present(hwnd, pos);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOP,
            pos.x,
            pos.y,
            canvas.width,
            canvas.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(hwnd, TIMER_ID, 60, 0);
    }

    let mut tick: u32 = 0;
    let mut msg = Msg::default();
    while unsafe { GetMessageW(&mut msg, 0, 0, 0) } > 0 {
        if msg.message == WM_TIMER {
            tick = tick.wrapping_add(1);
            let elapsed = started.elapsed();
            if elapsed >= options.max_lifetime
                || options
                    .closed_flag
                    .as_ref()
                    .is_some_and(|c| c.load(Ordering::SeqCst))
            {
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_ID);
                    let _ = DestroyWindow(hwnd);
                }
                continue;
            }
            if tick % 2 == 0 {
                if let Some(pid) = options.owner_pid {
                    if !process_alive(pid) {
                        unsafe {
                            let _ = KillTimer(hwnd, TIMER_ID);
                            let _ = DestroyWindow(hwnd);
                        }
                        continue;
                    }
                }
                if let Some(file) = &options.state_file {
                    if read_state_file(file).is_some_and(|text| text.eq_ignore_ascii_case("CLOSE")) {
                        unsafe {
                            let _ = KillTimer(hwnd, TIMER_ID);
                            let _ = DestroyWindow(hwnd);
                        }
                        continue;
                    }
                }
            }
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
    }
    if let Some(slot) = &options.hwnd_slot {
        slot.store(0, Ordering::SeqCst);
    }
}

#[cfg(not(feichang_standalone_splash))]
enum BackendMode {
    Disabled,
    ExternalStateFile(PathBuf),
    InProcess {
        hwnd: Arc<AtomicIsize>,
        closed: Arc<AtomicBool>,
        stage: Arc<Mutex<String>>,
    },
}

#[cfg(not(feichang_standalone_splash))]
pub(crate) struct DesktopSplash {
    mode: BackendMode,
    revealed: AtomicBool,
    started_at: Instant,
    trace_path: Option<PathBuf>,
    trace_events: Mutex<Vec<(&'static str, f64)>>,
}

#[cfg(not(feichang_standalone_splash))]
impl DesktopSplash {
    pub fn start_if_interactive(interactive: bool) -> Self {
        let started_at = Instant::now();
        let trace_path = std::env::var_os("MATH_BANK_STARTUP_TRACE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        if !interactive {
            return Self {
                mode: BackendMode::Disabled,
                revealed: AtomicBool::new(true),
                started_at,
                trace_path,
                trace_events: Mutex::new(Vec::new()),
            };
        }
        let mode = if let Some(state_file) = std::env::var_os("MATH_BANK_SPLASH_STATE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            let _ = fs::write(&state_file, "OPEN\n");
            BackendMode::ExternalStateFile(state_file)
        } else {
            let hwnd = Arc::new(AtomicIsize::new(0));
            let closed = Arc::new(AtomicBool::new(false));
            let hwnd_clone = hwnd.clone();
            let closed_clone = closed.clone();
            let _ = std::thread::Builder::new()
                .name("feichang-native-splash".into())
                .spawn(move || {
                    run_splash_loop(SplashLoopOptions {
                        initial_stage: String::new(),
                        shared_stage: None,
                        state_file: None,
                        owner_pid: None,
                        max_lifetime: Duration::from_secs(12),
                        hwnd_slot: Some(hwnd_clone),
                        closed_flag: Some(closed_clone),
                    });
                });
            BackendMode::InProcess {
                hwnd,
                closed,
                stage: Arc::new(Mutex::new(String::new())),
            }
        };
        let this = Self {
            mode,
            revealed: AtomicBool::new(false),
            started_at,
            trace_path,
            trace_events: Mutex::new(Vec::new()),
        };
        this.mark("splash_ready");
        this
    }

    pub fn mark(&self, event: &'static str) {
        if self.trace_path.is_some() {
            if let Ok(mut guard) = self.trace_events.lock() {
                guard.push((event, self.started_at.elapsed().as_secs_f64() * 1000.0));
            }
        }
    }

    pub(crate) fn is_revealed(&self) -> bool {
        self.revealed.load(Ordering::Acquire)
    }

    pub fn set_stage(&self, _text: &str) {}

    pub fn dismiss(&self) {
        match &self.mode {
            BackendMode::Disabled => {}
            BackendMode::ExternalStateFile(path) => {
                let _ = fs::write(path, "CLOSE\n");
            }
            BackendMode::InProcess { hwnd, closed, .. } => {
                closed.store(true, Ordering::SeqCst);
                let handle = hwnd.swap(0, Ordering::SeqCst);
                if handle != 0 {
                    unsafe {
                        let _ = PostMessageW(handle, WM_CLOSE, 0, 0);
                    }
                }
            }
        }
    }

    pub fn reveal_main_window(&self, window: &tauri::WebviewWindow, trigger: &'static str) {
        if self.revealed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.mark(trigger);
        let _ = window.show();
        let _ = window.set_focus();
        self.dismiss();
        self.flush_trace();
    }

    fn flush_trace(&self) {
        let Some(path) = &self.trace_path else {
            return;
        };
        let Ok(guard) = self.trace_events.lock() else {
            return;
        };
        let mut entries = Vec::with_capacity(guard.len());
        for (name, ms) in guard.iter() {
            entries.push(serde_json::json!({ "stage": name, "elapsed_ms": ms }));
        }
        let payload = serde_json::json!({
            "executable_total_to_reveal_ms": self.started_at.elapsed().as_secs_f64() * 1000.0,
            "events": entries,
        });
        if let Ok(bytes) = serde_json::to_vec_pretty(&payload) {
            let _ = fs::write(path, bytes);
        }
    }
}

#[cfg(not(feichang_standalone_splash))]
impl Drop for DesktopSplash {
    fn drop(&mut self) {
        self.dismiss();
    }
}

#[cfg(all(test, not(feichang_standalone_splash)))]
mod tests {
    use super::*;

    #[test]
    fn splash_card_renders_brand_only_without_progress_bar_or_stage_text() {
        let scale = 1.5f32;
        let canvas = unsafe { SplashCanvas::create(scale) }.expect("create splash canvas");
        assert_eq!(canvas.width, 630);
        assert_eq!(canvas.height, 312);

        let len = (canvas.width * canvas.height) as usize;
        let bits = unsafe { std::slice::from_raw_parts(canvas.bits, len) };

        let count_dark_pixels = |y0: i32, y1: i32, x0: i32, x1: i32, max_r: u8| -> usize {
            let mut hits = 0usize;
            for y in y0..y1 {
                let row = (y * canvas.width) as usize;
                for x in x0..x1 {
                    let px = bits[row + x as usize];
                    let r = ((px >> 16) & 0xff) as u8;
                    if r <= max_r {
                        hits += 1;
                    }
                }
            }
            hits
        };

        let title_hits = count_dark_pixels(
            (116.0 * scale) as i32,
            (142.0 * scale) as i32,
            (120.0 * scale) as i32,
            (300.0 * scale) as i32,
            180,
        );
        assert!(title_hits > 100, "expected brand title pixels, got {title_hits}");

        let subtitle_hits = count_dark_pixels(
            (148.0 * scale) as i32,
            (166.0 * scale) as i32,
            (120.0 * scale) as i32,
            (300.0 * scale) as i32,
            210,
        );
        assert!(subtitle_hits > 50, "expected brand subtitle pixels, got {subtitle_hits}");

        for y in (170.0 * scale) as i32..(187.0 * scale) as i32 {
            let row = (y * canvas.width) as usize;
            for x in (60.0 * scale) as i32..(360.0 * scale) as i32 {
                let px = bits[row + x as usize];
                let a = ((px >> 24) & 0xff) as u8;
                let r = ((px >> 16) & 0xff) as u8;
                let g = ((px >> 8) & 0xff) as u8;
                let b = (px & 0xff) as u8;
                assert!(
                    a == 255 && r >= 240 && g >= 242 && b >= 240,
                    "unexpected lower-band non-background pixel at ({x}, {y}): a={a} r={r} g={g} b={b}"
                );
            }
        }

        if let Some(snapshot_path) = std::env::var_os("MATH_BANK_SPLASH_SNAPSHOT") {
            let mut rgba = Vec::with_capacity(len * 4);
            for &px in bits {
                let a = ((px >> 24) & 0xff) as u8;
                let r = ((px >> 16) & 0xff) as u8;
                let g = ((px >> 8) & 0xff) as u8;
                let b = (px & 0xff) as u8;
                let (ur, ug, ub) = if a == 0 {
                    (0, 0, 0)
                } else if a == 255 {
                    (r, g, b)
                } else {
                    let af = a as f32 / 255.0;
                    (
                        ((r as f32 / af).round() as u32).min(255) as u8,
                        ((g as f32 / af).round() as u32).min(255) as u8,
                        ((b as f32 / af).round() as u32).min(255) as u8,
                    )
                };
                rgba.extend_from_slice(&[ur, ug, ub, a]);
            }
            let img = image::RgbaImage::from_raw(canvas.width as u32, canvas.height as u32, rgba)
                .expect("rgba image");
            img.save(snapshot_path).expect("save splash snapshot");
        }
    }
}
