use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_MULTI_SZ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{PCWSTR, PWSTR, w};

pub fn configure_default_backend() {
    if std::env::var_os("WGPU_BACKEND").is_some() || std::env::var_os("ICED_BACKEND").is_some() {
        return;
    }

    let is_win7_or_8 = is_vxkex_active() || !has_native_d3d12();
    let has_amd_gl = has_buggy_amd_hybrid_opengl_icd();

    let backend = match (is_win7_or_8, has_amd_gl) {
        // Windows 7 / 8 / 8.1 (including under VxKex) -> skip DX12, keep Vulkan + OpenGL
        (true, _) => Some("vulkan,gl"),
        // Windows 10/11 + AMD OpenGL ICD -> skip OpenGL to prevent atio6axx.dll segfault
        (false, true) => Some("vulkan,dx12"),
        // Windows 10/11 + non-AMD (Intel/NVIDIA/legacy) -> leave all backends enabled
        (false, false) => None,
    };

    if let Some(b) = backend {
        unsafe {
            std::env::set_var("WGPU_BACKEND", b);
        }
    }
}

fn is_vxkex_active() -> bool {
    unsafe { GetModuleHandleW(w!("KexDll.dll")).is_ok() }
}

fn has_native_d3d12() -> bool {
    let sys_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    std::path::PathBuf::from(sys_root)
        .join(r"System32\d3d12.dll")
        .exists()
}

fn has_buggy_amd_hybrid_opengl_icd() -> bool {
    const DISPLAY_CLASS_KEY: PCWSTR =
        w!(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}");

    let mut class_key = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            DISPLAY_CLASS_KEY,
            Some(0),
            KEY_READ,
            &mut class_key,
        )
    }
    .is_err()
    {
        return false;
    }

    let mut has_atio6axx = false;
    let mut has_other_icd = false;
    let mut subkey_index = 0;
    let mut subkey_buf = [0u16; 64];

    loop {
        let mut subkey_len = subkey_buf.len() as u32;
        if unsafe {
            RegEnumKeyExW(
                class_key,
                subkey_index,
                Some(PWSTR(subkey_buf.as_mut_ptr())),
                &mut subkey_len,
                None,
                None,
                None,
                None,
            )
        }
        .is_err()
        {
            break;
        }
        subkey_index += 1;

        let subkey_name = String::from_utf16_lossy(&subkey_buf[..subkey_len as usize]);
        // WDDM adapter subkeys are 4-digit numbers like "0000", "0001"
        if subkey_name.len() != 4 || !subkey_name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }

        let mut adapter_key = HKEY::default();
        if unsafe {
            RegOpenKeyExW(
                class_key,
                PCWSTR(subkey_buf.as_ptr()),
                Some(0),
                KEY_READ,
                &mut adapter_key,
            )
        }
        .is_err()
        {
            continue;
        }

        let mut val_type = REG_VALUE_TYPE::default();
        let mut data_buf = [0u8; 1024];
        let mut data_len = data_buf.len() as u32;

        let queried = unsafe {
            RegQueryValueExW(
                adapter_key,
                w!("OpenGLDriverName"),
                None,
                Some(&mut val_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };

        unsafe {
            let _ = RegCloseKey(adapter_key);
        }

        if queried.is_err() || (val_type != REG_MULTI_SZ && val_type != REG_SZ) {
            continue;
        }

        // Convert UTF-16LE bytes and inspect the first NUL-terminated string (the 64-bit ICD)
        let u16_slice = unsafe {
            std::slice::from_raw_parts(
                data_buf.as_ptr().cast::<u16>(),
                (data_len as usize) / std::mem::size_of::<u16>(),
            )
        };
        let first_len = u16_slice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(u16_slice.len());
        let icd_path = String::from_utf16_lossy(&u16_slice[..first_len]).to_ascii_lowercase();

        if icd_path.ends_with("atig6pxx.dll") || icd_path.ends_with("atio6axx.dll") {
            has_atio6axx = true;
        } else if !icd_path.is_empty() {
            // Another vendor's OpenGL ICD (e.g., nvoglv64.dll, igxelpicd64.dll, ig9icd64.dll)
            has_other_icd = true;
        }
    }

    unsafe {
        let _ = RegCloseKey(class_key);
    }

    has_atio6axx && has_other_icd
}
