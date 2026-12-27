use std::io::Write;

// Embed the app icon into the Windows executable (Explorer, taskbar, shortcuts).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon/icon.ico");
    theme_presets();
    locales();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            // Export `RTSSHooksCompatibility` from the executable so RTSS can read it.
            println!("cargo:rustc-link-arg=/EXPORT:RTSSHooksCompatibility,DATA");
        }
        winresource::WindowsResource::new()
            .set_icon("assets/icon/icon.ico")
            // Windows shows these as the program's name. Unset, they're the package's.
            .set("ProductName", "Aeri")
            .set("FileDescription", "Aeri")
            .set_manifest(MANIFEST)
            .compile()
            .expect("failed to embed Windows icon");
    }
}

// The segment heap returns freed memory to the OS far more readily than the default
// NT heap, which keeps the resident footprint down after bursts (images, JSON).
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
    </windowsSettings>
  </application>
</assembly>
"#;

// Embed every built-in theme (assets/themes/presets/<id>.json) as a table of id and text.
fn theme_presets() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/themes/presets");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    entries.sort();
    let mut out = String::from("&[\n");
    for p in entries {
        println!("cargo:rerun-if-changed={}", p.display());
        let id = p.file_stem().unwrap().to_string_lossy();
        out += &format!("    ({id:?}, include_str!({:?})),\n", p.display().to_string());
    }
    out += "]\n";
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("theme_presets.rs"), out).unwrap();
}

// Embed every language's files (locales/<lang>/*.ftl) as a table of language, its own name for
// itself, and texts: one after the other and compressed (yt-rs: 2.5 MB as they are).
// src/i18n.rs reads only the ones a run shows.
fn locales() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut langs: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    langs.sort();
    let to = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut out = String::from("&[\n");
    for lang in langs {
        println!("cargo:rerun-if-changed={}", lang.display());
        let mut files: Vec<_> = std::fs::read_dir(&lang).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ftl")).collect();
        files.sort();
        let name = lang.file_name().unwrap().to_string_lossy();
        let packed = to.join(format!("{name}.ftl.z"));
        let mut all = String::new();
        for p in files {
            println!("cargo:rerun-if-changed={}", p.display());
            all += &std::fs::read_to_string(&p).unwrap();
            all += "\n";
        }
        let own_name = all.lines().find_map(|line| line.strip_prefix("language-name =")).expect("a language has its name").trim();
        let mut z = flate2::write::ZlibEncoder::new(std::fs::File::create(&packed).unwrap(), flate2::Compression::best());
        z.write_all(all.as_bytes()).unwrap();
        z.finish().unwrap();
        out += &format!("    ({name:?}, {own_name:?}, include_bytes!({:?})),\n", packed.display().to_string());
    }
    out += "]\n";
    std::fs::write(to.join("locales.rs"), out).unwrap();
}
