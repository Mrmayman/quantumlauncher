use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId},
    },
    core::BOOL,
};

pub fn cleanup() {}

pub fn search_for_window(pid: u32) -> bool {
    get_all_windows_with_pids()
        .into_iter()
        .any(|&(_, window_pid)| window_pid == pid)
}

fn get_all_windows_with_pids() -> Vec<(HWND, u32)> {
    let mut windows_info = Vec::new();
    let ptr = &mut windows_info as *mut _;
    let l_param = LPARAM(ptr as isize);

    // Safety: The pointer passed as l_param is valid for the lifetime of the call.
    unsafe {
        EnumWindows(Some(enum_windows_callback), l_param).expect("Failed to enumerate windows");
    }
    windows_info
}

extern "system" fn enum_windows_callback(hwnd: HWND, l_param: LPARAM) -> BOOL {
    let window_pids = unsafe { &mut *(l_param.0 as *mut Vec<(HWND, u32)>) };

    let mut process_id: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut process_id as *mut u32));
    }

    if process_id != 0 {
        window_pids.push((hwnd, process_id));
    }

    BOOL(1) // continue enumeration
}
