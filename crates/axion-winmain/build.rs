fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // CEF's delay-load list for client DLLs (cmake/cef_variables.cmake, kept in sync with
        // Chromium's //build/config/win/BUILD.gn): a sandboxed renderer has win32k system calls
        // disabled and must not load user32/gdi32 and friends, which Axion's browser code
        // imports; in the browser process they load on first use. `delayimp.lib` comes with
        // cef-dll-sys. The linker ignores entries the DLL does not import.
        for dll in DELAYLOAD {
            println!("cargo::rustc-link-arg-cdylib=/DELAYLOAD:{dll}");
        }
        embed_icon_and_version("axion.dll", "Axion Browser");
    }
    println!("cargo::rerun-if-changed=build.rs");
}

const DELAYLOAD: &[&str] = &[
    "libcef.dll",
    // "delayloads"
    "api-ms-win-core-synch-l1-2-0.dll",
    "api-ms-win-core-winrt-error-l1-1-0.dll",
    "api-ms-win-core-winrt-l1-1-0.dll",
    "api-ms-win-core-winrt-string-l1-1-0.dll",
    "advapi32.dll",
    "bcryptprimitives.dll",
    "comctl32.dll",
    "comdlg32.dll",
    "credui.dll",
    "cryptui.dll",
    "d3d11.dll",
    "d3d12.dll",
    "d3d9.dll",
    "dbghelp.dll",
    "dcomp.dll",
    "dwmapi.dll",
    "dxgi.dll",
    "dxva2.dll",
    "esent.dll",
    "fontsub.dll",
    "gdi32.dll",
    "hid.dll",
    "imagehlp.dll",
    "imm32.dll",
    "mmdevapi.dll",
    "msi.dll",
    "netapi32.dll",
    "ncrypt.dll",
    "ole32.dll",
    "oleacc.dll",
    "oleaut32.dll",
    "pdh.dll",
    "propsys.dll",
    "psapi.dll",
    "rpcrt4.dll",
    "rstrtmgr.dll",
    "setupapi.dll",
    "shell32.dll",
    "shlwapi.dll",
    "uiautomationcore.dll",
    "urlmon.dll",
    "user32.dll",
    "usp10.dll",
    "uxtheme.dll",
    "wer.dll",
    "wevtapi.dll",
    "wininet.dll",
    "winusb.dll",
    "wsock32.dll",
    "wtsapi32.dll",
    // "delayloads_not_for_child_dll"
    "crypt32.dll",
    "dhcpcsvc.dll",
    "dwrite.dll",
    "iphlpapi.dll",
    "secur32.dll",
    "userenv.dll",
    "winhttp.dll",
    "winmm.dll",
    "winspool.drv",
    "wintrust.dll",
    "ws2_32.dll",
    // Axion's own: wgpu's GL backend imports opengl32.dll, which pulls in gdi32 and user32 when
    // it loads; powrprof.dll comes with cef-dll-sys's wrapper.
    "opengl32.dll",
    "powrprof.dll",
];

// The icon and version resource (Windows MSVC targets only; see the shared file).
include!("../../packaging/windows/embed_rc.rs");
