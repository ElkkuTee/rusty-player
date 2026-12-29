use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Rusty Player";
const OLD_VALUE: &str = "Rusty Spotify";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn reg(args: &[&str]) -> bool {
    Command::new("reg")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

fn run_value(exe: &std::path::Path) -> String {
    format!("\"{}\"", exe.display())
}

pub fn data_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

pub fn set(on: bool) -> bool {
    if !on {
        return reg(&["delete", RUN_KEY, "/v", VALUE, "/f"]) || !reg(&["query", RUN_KEY, "/v", VALUE]);
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    reg(&["add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &run_value(&exe), "/f"])
}

pub fn adopt_old_start() {
    if reg(&["delete", RUN_KEY, "/v", OLD_VALUE, "/f"]) {
        set(true);
    }
}

/// Whether the computer runs on its battery.
pub fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut now = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut now) != 0 && now.ACLineStatus == 0 }
}

fn covers(window: [i32; 4], screen: [i32; 4], has_title: bool) -> bool {
    !has_title && window[0] <= screen[0] && window[1] <= screen[1] && window[2] >= screen[2] && window[3] >= screen[3]
}

pub fn screen_is_taken() -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    use windows_sys::Win32::UI::Shell::{QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, WS_CAPTION};
    let mut state = 0;
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut outer = RECT::default();
    let mut class = [0u16; 32];
    let (known, style, long) = unsafe {
        SHQueryUserNotificationState(&mut state);
        let front = GetForegroundWindow();
        let known = !front.is_null() && GetWindowRect(front, &mut outer) != 0 && GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST), &mut screen) != 0;
        (known, GetWindowLongPtrW(front, GWL_STYLE) as u32, GetClassNameW(front, class.as_mut_ptr(), class.len() as i32))
    };
    let class = String::from_utf16_lossy(&class[..long.max(0) as usize]);
    let sides = |r: RECT| [r.left, r.top, r.right, r.bottom];
    let full = known && !["Progman", "WorkerW"].contains(&class.as_str()) && covers(sides(outer), sides(screen.rcMonitor), style & WS_CAPTION == WS_CAPTION);
    full || [QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN].contains(&state)
}

pub fn listening_ports(pid: u32) -> Vec<u16> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    let read = |buf: *mut std::ffi::c_void, size: &mut u32| unsafe {
        GetExtendedTcpTable(buf, size, 0, AF_INET as u32, TCP_TABLE_OWNER_PID_LISTENER, 0)
    };
    let mut size = 0;
    read(std::ptr::null_mut(), &mut size);
    size += 4096;
    let mut table = vec![0u32; size as usize / 4];
    if read(table.as_mut_ptr().cast(), &mut size) != 0 {
        return Vec::new();
    }
    let rows: &[MIB_TCPROW_OWNER_PID] = unsafe {
        let head = table.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
        std::slice::from_raw_parts((&raw const (*head).table).cast(), (*head).dwNumEntries as usize)
    };
    rows.iter().filter(|r| r.dwOwningPid == pid).map(|r| u16::from_be(r.dwLocalPort as u16)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_value_quotes_paths_with_spaces() {
        assert_eq!(run_value(std::path::Path::new(r"C:\Program Files\Rusty Player\rusty-player.exe")), r#""C:\Program Files\Rusty Player\rusty-player.exe""#);
    }

    #[test]
    fn only_a_window_without_a_title_bar_takes_the_screen() {
        let screen = [0, 0, 1920, 1080];
        assert!(covers(screen, screen, false));
        assert!(!covers([-8, -8, 1928, 1088], screen, true), "maximised with a hidden taskbar");
        assert!(!covers([0, 0, 1920, 1040], screen, false));
    }

    #[test]
    fn asking_about_the_screen_answers() {
        screen_is_taken();
    }
}
