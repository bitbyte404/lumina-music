use std::sync::mpsc::{self, Receiver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    TogglePlay,
    Prev,
    Next,
    Quit,
}

#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc::Sender;
    use std::sync::OnceLock;

    use super::TrayAction;

    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;

    const WM_USER: u32 = 0x0400;
    const WM_TRAYICON: u32 = WM_USER + 1;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_COMMAND: u32 = 0x0111;
    const WM_DESTROY: u32 = 0x0002;

    const NIM_ADD: u32 = 0x0000_0000;
    const NIM_DELETE: u32 = 0x0000_0002;
    const NIF_MESSAGE: u32 = 0x0000_0001;
    const NIF_ICON: u32 = 0x0000_0002;
    const NIF_TIP: u32 = 0x0000_0004;

    const MF_STRING: u32 = 0x0000_0000;
    const MF_SEPARATOR: u32 = 0x0000_0800;
    const TPM_RIGHTALIGN: u32 = 0x0008;
    const TPM_BOTTOMALIGN: u32 = 0x0020;

    const ID_SHOW: usize = 1001;
    const ID_TOGGLE: usize = 1002;
    const ID_PREV: usize = 1003;
    const ID_NEXT: usize = 1004;
    const ID_QUIT: usize = 1005;

    static TRAY_TX: OnceLock<Sender<TrayAction>> = OnceLock::new();

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: *mut c_void,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: *mut c_void,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        hwnd: *mut c_void,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: *mut c_void,
        sz_tip: [u16; 128],
    }

    unsafe extern "system" {
        fn ShowWindow(hwnd: *mut c_void, cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            hwnd_parent: *mut c_void,
            h_menu: *mut c_void,
            h_instance: *mut c_void,
            lp_param: *mut c_void,
        ) -> *mut c_void;
        fn DefWindowProcW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> isize;
        fn PostQuitMessage(exit_code: i32);
        fn CreatePopupMenu() -> *mut c_void;
        fn AppendMenuW(
            h_menu: *mut c_void,
            u_flags: u32,
            u_id_new_item: usize,
            lp_new_item: *const u16,
        ) -> i32;
        fn TrackPopupMenu(
            h_menu: *mut c_void,
            u_flags: u32,
            x: i32,
            y: i32,
            n_reserved: i32,
            hwnd: *mut c_void,
            prc_rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(h_menu: *mut c_void) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn Shell_NotifyIconW(dw_message: u32, lp_data: *const NotifyIconDataW) -> i32;
        fn ExtractIconExW(
            lpsz_file: *const u16,
            n_icon_index: i32,
            phicon_large: *mut *mut c_void,
            phicon_small: *mut *mut c_void,
            n_icons: u32,
        ) -> u32;
    }

    fn extract_exe_icons() -> (*mut c_void, *mut c_void) {
        let Ok(exe) = std::env::current_exe() else {
            return (null_mut(), null_mut());
        };
        let path_w = wide(&exe.to_string_lossy());
        let mut h_large: *mut c_void = null_mut();
        let mut h_small: *mut c_void = null_mut();
        unsafe {
            ExtractIconExW(path_w.as_ptr(), 0, &mut h_large, &mut h_small, 1);
        }
        (h_large, h_small)
    }

    pub fn apply_window_icon(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        let (h_large, h_small) = extract_exe_icons();
        unsafe {
            let h = hwnd as *mut c_void;
            if !h_large.is_null() {
                SendMessageW(h, WM_SETICON, ICON_BIG, h_large as isize);
            }
            if !h_small.is_null() {
                SendMessageW(h, WM_SETICON, ICON_SMALL, h_small as isize);
            } else if !h_large.is_null() {
                SendMessageW(h, WM_SETICON, ICON_SMALL, h_large as isize);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: *mut c_void,
        msg: u32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        match msg {
            WM_TRAYICON => {
                let mouse_msg = (l_param as u32) & 0xFFFF;
                if mouse_msg == WM_LBUTTONUP {
                    if let Some(tx) = TRAY_TX.get() {
                        let _ = tx.send(TrayAction::Show);
                    }
                } else if mouse_msg == WM_RBUTTONUP {
                    unsafe {
                        let menu = CreatePopupMenu();
                        if !menu.is_null() {
                            let s_show = wide("显示主窗口");
                            let s_toggle = wide("播放 / 暂停");
                            let s_prev = wide("上一首");
                            let s_next = wide("下一首");
                            let s_quit = wide("退出");
                            AppendMenuW(menu, MF_STRING, ID_SHOW, s_show.as_ptr());
                            AppendMenuW(menu, MF_SEPARATOR, 0, null());
                            AppendMenuW(menu, MF_STRING, ID_TOGGLE, s_toggle.as_ptr());
                            AppendMenuW(menu, MF_STRING, ID_PREV, s_prev.as_ptr());
                            AppendMenuW(menu, MF_STRING, ID_NEXT, s_next.as_ptr());
                            AppendMenuW(menu, MF_SEPARATOR, 0, null());
                            AppendMenuW(menu, MF_STRING, ID_QUIT, s_quit.as_ptr());

                            let mut pt = Point { x: 0, y: 0 };
                            GetCursorPos(&mut pt);
                            SetForegroundWindow(hwnd);
                            TrackPopupMenu(
                                menu,
                                TPM_RIGHTALIGN | TPM_BOTTOMALIGN,
                                pt.x,
                                pt.y,
                                0,
                                hwnd,
                                null(),
                            );
                            DestroyMenu(menu);
                        }
                    }
                }
                0
            }
            WM_COMMAND => {
                if let Some(tx) = TRAY_TX.get() {
                    let action = match w_param & 0xFFFF {
                        ID_SHOW => Some(TrayAction::Show),
                        ID_TOGGLE => Some(TrayAction::TogglePlay),
                        ID_PREV => Some(TrayAction::Prev),
                        ID_NEXT => Some(TrayAction::Next),
                        ID_QUIT => Some(TrayAction::Quit),
                        _ => None,
                    };
                    if let Some(a) = action {
                        let _ = tx.send(a);
                    }
                }
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) },
        }
    }

    pub fn hide_window(hwnd: isize) {
        if hwnd != 0 {
            unsafe {
                ShowWindow(hwnd as *mut c_void, SW_HIDE);
            }
        }
    }

    pub fn show_window(hwnd: isize) {
        if hwnd != 0 {
            unsafe {
                let h = hwnd as *mut c_void;
                ShowWindow(h, SW_SHOW);
                if IsIconic(h) != 0 {
                    ShowWindow(h, SW_RESTORE);
                }
                SetForegroundWindow(h);
            }
        }
    }

    pub fn spawn_tray_thread(tx: Sender<TrayAction>) {
        let _ = TRAY_TX.set(tx);
        let _ = std::thread::Builder::new()
            .name("lumina-win32-tray".to_string())
            .spawn(|| unsafe {
                let h_instance = GetModuleHandleW(null());
                let class_name = wide("LuminaGpuiTrayClass");
                let wc = WndClassW {
                    style: 0,
                    lpfn_wnd_proc: tray_wnd_proc,
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance,
                    h_icon: null_mut(),
                    h_cursor: null_mut(),
                    hbr_background: null_mut(),
                    lpsz_menu_name: null(),
                    lpsz_class_name: class_name.as_ptr(),
                };
                RegisterClassW(&wc);

                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    class_name.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    h_instance,
                    null_mut(),
                );
                if hwnd.is_null() {
                    return;
                }

                // Extract the first embedded icon directly from the running executable
                let (h_large, h_small) = extract_exe_icons();
                let h_icon = if !h_small.is_null() { h_small } else { h_large };

                let mut tip = [0u16; 128];
                for (i, ch) in "Lumina Music".encode_utf16().take(127).enumerate() {
                    tip[i] = ch;
                }

                let nid = NotifyIconDataW {
                    cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
                    hwnd,
                    u_id: 1,
                    u_flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                    u_callback_message: WM_TRAYICON,
                    h_icon,
                    sz_tip: tip,
                };
                Shell_NotifyIconW(NIM_ADD, &nid);

                let mut msg: Msg = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                Shell_NotifyIconW(NIM_DELETE, &nid);
            });
    }
}

pub fn hide_window(hwnd: isize) {
    #[cfg(target_os = "windows")]
    win32::hide_window(hwnd);
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd;
}

pub fn show_window(hwnd: isize) {
    #[cfg(target_os = "windows")]
    win32::show_window(hwnd);
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd;
}

pub fn apply_window_icon(hwnd: isize) {
    #[cfg(target_os = "windows")]
    win32::apply_window_icon(hwnd);
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd;
}

pub struct SystemTray {
    rx: Receiver<TrayAction>,
}

impl SystemTray {
    pub fn init() -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        #[cfg(target_os = "windows")]
        win32::spawn_tray_thread(tx);
        #[cfg(not(target_os = "windows"))]
        let _ = tx;
        Ok(Self { rx })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(a) = self.rx.try_recv() {
            actions.push(a);
        }
        actions
    }
}
