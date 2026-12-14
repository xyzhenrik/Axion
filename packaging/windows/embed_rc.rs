// Shared by the build scripts of `axion-app` and `axion-setup` (`include!`d, Windows MSVC
// targets only): writes a resource script with Axion's icon and a VERSIONINFO block into
// OUT_DIR and compiles it into the executable (`embed-resource`: llvm-rc when cross-compiling
// from Linux, rc.exe on Windows). The script uses numeric constants only, so no Windows SDK
// headers are needed.

/// Embeds the icon (resource id 1: the first icon, which Explorer shows) and the version
/// information. `file_name` is the executable's file name, `description` what Explorer and the
/// task manager call it.
#[allow(dead_code)] // only called for Windows targets
fn embed_icon_and_version(file_name: &str, description: &str) {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into()));
    let icon = std::path::Path::new(&manifest_dir).join("../../assets/icons/axion.ico");
    println!("cargo::rerun-if-changed={}", icon.display());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts = version.split(['.', '-', '+']).map(|p| p.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) =
        (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    // Resource scripts treat backslashes as escapes: forward slashes in the path.
    let icon_path = icon.to_string_lossy().replace('\\', "/");
    let script = format!(
        r#"1 ICON "{icon_path}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3f
FILEFLAGS 0
FILEOS 0x40004
FILETYPE 1
FILESUBTYPE 0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Axion"
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{file_name}"
      VALUE "LegalCopyright", "Axion contributors"
      VALUE "OriginalFilename", "{file_name}"
      VALUE "ProductName", "Axion Browser"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    let rc = out_dir.join("axion.rc");
    if let Err(e) = std::fs::write(&rc, script) {
        println!("cargo::warning=could not write the resource script: {e}");
        return;
    }
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_optional()
        .unwrap_or_else(|e| println!("cargo::warning=icon and version resource not embedded: {e}"));
}
