//! Embed the files under assets/ that the app reads into the binary (see
//! src/assets.rs); SKIP lists the rest. The guides are core's (crates/core/build.rs).

use std::fmt::Write;
use std::path::Path;

fn main() {
    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = if manifest.ends_with("packaging/ios") {
        manifest.join("../..").canonicalize().expect("find Fei Notes project root")
    } else { manifest };
    // `cfg(mobile)`: a phone or tablet build (iOS, Android), for what both have in common.
    println!("cargo::rustc-check-cfg=cfg(mobile)");
    println!("cargo::rustc-check-cfg=cfg(fei_uikit)");
    if std::env::var("CARGO_PKG_NAME").as_deref() == Ok("fei_notes_ipad") {
        println!("cargo::rustc-cfg=fei_uikit");
    }
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("ios" | "android")) { println!("cargo::rustc-cfg=mobile"); }
    // The bundled emoji font is for Linux only: macOS and Windows have color emoji fonts GPUI draws.
    let linux = matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("linux" | "freebsd"));
    // Xiaolai (14 MB) is fetched the first time a board needs it (src/font_downloads.rs);
    // `embed-xiaolai` (with `devtools`) keeps it in for tests and screenshots. The
    // site's live demo never has it: boards there draw CJK with the fallbacks.
    let web = std::env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|f| f.split(',').any(|f| f == "wasm"));
    let xiaolai = std::env::var_os("CARGO_FEATURE_EMBED_XIAOLAI").is_some() && !web;
    let skip: Vec<&str> = SKIP.iter().copied().chain((!linux).then_some("fonts/emoji/")).chain((!xiaolai).then_some("fonts/excalidraw/Xiaolai-Regular.ttf.zlib")).collect();
    // On the web the heavy files that the first screen doesn't draw (boards' and math's fonts,
    // cover pictures, the large app icon) come after it, in assets-late.bin beside the page
    // (src/assets.rs; web/build.sh copies it from beside the binary).
    let product_web = std::env::var_os("CARGO_FEATURE_WEB_SYNC").is_some();
    let late: &[&str] = if web && !product_web { LATE } else { &[] };
    // …and so do the guides, which core embeds everywhere else (crates/core/build.rs).
    let guides: Vec<(String, String)> = if web && !product_web { [("shared-mock/library", "guides/"), ("shared-mock/library-zh", "guides-zh/")].iter().flat_map(|(dir, prefix)| {
        let root = root.join(dir);
        println!("cargo:rerun-if-changed={}", root.display());
        let mut files = vec![];
        collect(&root, &root, &mut files);
        files.into_iter().map(move |(rel, abs)| (format!("{prefix}{rel}"), abs))
    }).collect() } else { vec![] };
    embed(&root, "assets", "assets.rs", &skip, late, guides);
    embed(&root, "shared-mock/library", "guides.rs", &[], &[], vec![]);
    embed(&root, "shared-mock/library-zh", "guides_zh.rs", &[], &[], vec![]);
    // rc.exe comes with the MSVC toolchain; the windows-gnu target is only type-checked (CI's quick job), never shipped.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") { windows_resources(); }
    println!("cargo:rustc-env=FEI_TESTFLIGHT_BETA=0");
    println!("cargo:rustc-env=FEI_UPSTREAM_PREVIEW=0");
    let revision = std::process::Command::new("git").arg("-C").arg(&root).args(["rev-parse", "--short=12", "HEAD"])
        .output().ok().filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned()).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=FEI_SOURCE_REVISION={revision}");
    // A candidate may advance without changing Rust files. Do not cache its old revision.
    let branch = std::process::Command::new("git").arg("-C").arg(&root).args(["symbolic-ref", "--quiet", "HEAD"])
        .output().ok().filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    for name in [Some("HEAD"), Some("packed-refs"), branch.as_deref()].into_iter().flatten() {
        if let Ok(output) = std::process::Command::new("git").arg("-C").arg(&root)
            .args(["rev-parse", "--path-format=absolute", "--git-path", name]).output() && output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout);
            if Path::new(path.trim()).exists() { println!("cargo:rerun-if-changed={}", path.trim()); }
        }
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios")
        && std::env::var_os("CARGO_FEATURE_CLOUDKIT_SYNC").is_some() {
        println!("cargo:rerun-if-env-changed=FEI_IOS_PRODUCT_CLOUD");
        println!("cargo:rerun-if-env-changed=FEI_TESTFLIGHT_BETA");
        println!("cargo:rerun-if-env-changed=FEI_IOS_UPSTREAM_PREVIEW");
        let product = std::env::var("FEI_IOS_PRODUCT_CLOUD").as_deref() == Ok("1");
        let preview = std::env::var("FEI_IOS_UPSTREAM_PREVIEW").as_deref() == Ok("1");
        let beta = std::env::var("FEI_TESTFLIGHT_BETA").unwrap_or_else(|_| "0".into());
        assert!(matches!(beta.as_str(), "0" | "1"), "Invalid FEI_TESTFLIGHT_BETA");
        assert!(beta != "1" || (product && std::env::var("PROFILE").as_deref() == Ok("release")
            && std::env::var_os("CARGO_FEATURE_DEVTOOLS").is_none()
            && std::env::var_os("CARGO_FEATURE_MOBILE_QA").is_none()), "TestFlight requires a Production release without QA");
        println!("cargo:rustc-env=FEI_TESTFLIGHT_BETA={beta}");
        assert!(!preview || (!product && beta == "0"), "Upstream previews cannot use the production or TestFlight configuration");
        println!("cargo:rustc-env=FEI_UPSTREAM_PREVIEW={}", if preview { "1" } else { "0" });
        println!("cargo:rustc-env=FEI_CLOUD_NAMESPACE={}", if product { "Production:iCloud.app.feinotes.mac" } else { "Development:iCloud.app.quietmd.cloudlab" });
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
        && std::env::var_os("CARGO_FEATURE_CLOUDKIT_RESTORE").is_some() {
        cloudkit_restore();
    }
}

fn cloudkit_restore() {
    let source = "packaging/macos/CloudRestore.swift";
    let sync = "packaging/macos/CloudSync.swift";
    let share = "packaging/macos/CloudShare.swift";
    let subscription = "packaging/macos/CloudSubscription.swift";
    let subscription_sheet = "packaging/macos/CloudSubscriptionSheet.swift";
    let trial = "packaging/macos/CloudTrial.swift";
    let testflight_install = "packaging/macos/TestFlightInstall.swift";
    let dates = "packaging/ios/Reminders.swift";
    println!("cargo:rerun-if-changed={dates}");
    let handoff = "packaging/macos/DocumentHandoff.swift";
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("Unsupported macOS architecture"),
    };
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-changed={sync}");
    println!("cargo:rerun-if-changed={share}");
    println!("cargo:rerun-if-changed={subscription}");
    println!("cargo:rerun-if-changed={subscription_sheet}");
    println!("cargo:rerun-if-changed={trial}");
    println!("cargo:rerun-if-changed={testflight_install}");
    println!("cargo:rerun-if-changed={handoff}");
    println!("cargo:rerun-if-env-changed=FEI_CLOUD_CONTAINER");
    println!("cargo:rerun-if-env-changed=FEI_CLOUD_ENVIRONMENT");
    println!("cargo:rerun-if-env-changed=FEI_BUNDLE_ID");
    println!("cargo:rerun-if-env-changed=FEI_MAC_UPSTREAM_PREVIEW");
    println!("cargo:rerun-if-env-changed=FEI_UPSTREAM_PREVIEW_CHANNEL");
    println!("cargo:rerun-if-env-changed=FEI_TESTFLIGHT_BETA");
    let container = std::env::var("FEI_CLOUD_CONTAINER").unwrap_or_else(|_| "iCloud.app.quietmd.cloudlab".into());
    let environment = std::env::var("FEI_CLOUD_ENVIRONMENT").unwrap_or_else(|_| "Development".into());
    let bundle = std::env::var("FEI_BUNDLE_ID").unwrap_or_else(|_| "app.quietmd.cloudlab".into());
    let identifier = |name: &str| name.split('.').all(|part| !part.is_empty()
        && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'));
    assert!(container.strip_prefix("iCloud.").is_some_and(identifier), "Invalid FEI_CLOUD_CONTAINER");
    assert!(bundle.contains('.') && identifier(&bundle), "Invalid FEI_BUNDLE_ID");
    assert!(matches!(environment.as_str(), "Development" | "Production"), "Invalid FEI_CLOUD_ENVIRONMENT");
    let qa = std::env::var_os("CARGO_FEATURE_DEVTOOLS").is_some()
        || std::env::var_os("CARGO_FEATURE_CLOUDKIT_SYNC").is_none();
    assert!(environment != "Production" || (!qa && container != "iCloud.app.quietmd.cloudlab"),
        "Production requires a release container and a build without QA");
    let testflight = match std::env::var("FEI_TESTFLIGHT_BETA").as_deref() {
        Err(std::env::VarError::NotPresent) => false,
        Ok("1") => true,
        _ => panic!("Invalid FEI_TESTFLIGHT_BETA"),
    };
    assert!(!testflight || (!qa && environment == "Production"
        && bundle == "app.feinotes.mac" && container == "iCloud.app.feinotes.mac"),
        "TestFlight requires the Fei Notes production bundle and container without QA");
    let preview = std::env::var("FEI_MAC_UPSTREAM_PREVIEW").as_deref() == Ok("1");
    assert!(!preview || (qa && !testflight && environment == "Development" && bundle == "app.quietmd.cloudlab"
        && container == "iCloud.app.quietmd.cloudlab"), "Use the Development CloudLab identity for upstream cloud previews");
    if preview {
        println!("cargo:rustc-env=FEI_UPSTREAM_PREVIEW=1");
        let channel = std::env::var("FEI_UPSTREAM_PREVIEW_CHANNEL").expect("Set the isolated preview channel");
        assert!(channel.len() == 36 && channel.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-'), "Invalid preview channel");
        println!("cargo:rustc-env=FEI_UPSTREAM_PREVIEW_CHANNEL={channel}");
    }
    println!("cargo:rustc-env=FEI_TESTFLIGHT_BETA={}", if testflight { "1" } else { "0" });
    println!("cargo:rustc-env=FEI_CLOUD_NAMESPACE={environment}:{container}");
    println!("cargo:rustc-env=FEI_BUNDLE_ID={bundle}");
    let config = out.join("FeiCloudConfig.swift");
    std::fs::write(&config, format!("let containerID = \"{container}\"\nlet cloudEnvironment = \"{environment}\"\n"))
        .expect("write CloudKit build settings");
    let mut command = std::process::Command::new("xcrun");
    command.args([
        "swiftc", "-swift-version", "6", "-O", "-emit-library", "-module-name", "QuietCloudRestore",
        "-target", &format!("{arch}-apple-macos14.0"), "-module-cache-path", &out.join("swift-cache").to_string_lossy(),
        "-Xlinker", "-install_name", "-Xlinker", "@rpath/libQuietCloudRestore.dylib",
        source, sync, share, subscription, subscription_sheet, trial, testflight_install, handoff, dates,
    ]).arg(config);
    if qa { command.arg("-DFEI_CLOUD_QA"); }
    if testflight { command.arg("-DFEI_TESTFLIGHT_BETA"); }
    let status = command.arg("-o").arg(out.join("libQuietCloudRestore.dylib"))
        .status().expect("swiftc is required for cloudkit-restore");
    assert!(status.success(), "CloudKit restore bridge failed to compile");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=dylib=QuietCloudRestore");
    println!("cargo:rustc-link-arg-bin=quiet_md=-Wl,-rpath,@executable_path/../Frameworks");
}

fn windows_resources() {
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let icon = root.join("assets/branding/app-icon.ico").to_string_lossy().replace('\\', "/");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    // FILEVERSION and PRODUCTVERSION take four numbers; a release candidate's
    // `-rc.2` suffix belongs in the text fields below, since rc.exe rejects it.
    let mut numbers: Vec<&str> = version.split('-').next().unwrap_or(&version).split('.').collect();
    numbers.resize(4, "0");
    let numbers = numbers.join(",");
    let rc = format!(r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Quiet\0"
      VALUE "FileVersion", "{version}\0"
      VALUE "ProductName", "Quiet\0"
      VALUE "ProductVersion", "{version}\0"
      VALUE "OriginalFilename", "quiet_md.exe\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#);
    let source = out.join("quiet-md.rc");
    let resource = out.join("quiet-md.res");
    std::fs::write(&source, rc).unwrap();
    let status = std::process::Command::new("rc.exe").arg("/nologo").arg("/fo").arg(&resource).arg(&source).status().expect("Windows SDK rc.exe is required; build from a Visual Studio developer shell");
    assert!(status.success(), "Windows resource compilation failed");
    println!("cargo:rustc-link-arg-bin=quiet_md={}", resource.display());
}

/// Files under assets/ the binary never reads: source art, the preview's dev
/// icon (scripts/preview.sh), the Windows icon (linked as a resource below and
/// used by the installer), themes (`include_str!` in src/themes.rs) and notes.
/// What the web build loads after its first screen (prefixes ending in `/`, or whole paths).
const LATE: &[&str] = &["fonts/excalidraw/", "fonts/katex/", "covers/", "branding/app-icon.png"];

const SKIP: &[&str] = &["branding/hamster-source.png", "branding/quiet-q/", "branding/app-icon-dev.png", "branding/app-icon.ico", "themes/", "onboarding/README.md", "mermaid/LICENSE"];

fn embed(project: &Path, source: &str, output: &str, skip: &[&str], late: &[&str], extra_late: Vec<(String, String)>) {
    // Read at run time: a compile-time path goes stale when the checkout moves.
    let root = project.join(source);
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = vec![];
    collect(&root, &root, &mut files);
    let apple_product = matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos" | "ios"))
        && std::env::var_os("CARGO_FEATURE_CLOUDKIT_SYNC").is_some();
    let web_product = std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32")
        && std::env::var_os("CARGO_FEATURE_WEB_SYNC").is_some();
    let fei_notes = apple_product || web_product;
    if source == "assets" && fei_notes {
        files.retain_mut(|(path, file)| {
            if path == "icons/LICENSE-nucleo" { return false; }
            if (path.starts_with("icons/") || path.starts_with("editor-icons/")) && path.ends_with(".svg")
                && std::fs::read_to_string(&*file).unwrap().to_ascii_lowercase().contains("nucleo")
            {
                let alternative = root.join("fei-icons").join(path.rsplit('/').next().unwrap());
                assert!(alternative.is_file(), "Add a licensed Fei Notes icon for {path}");
                *file = alternative.to_string_lossy().into_owned();
            }
            true
        });
        let icon = root.join("../packaging/macos/fei-notes.png");
        println!("cargo:rerun-if-changed={}", icon.display());
        files.retain(|(path, _)| !path.starts_with("branding/"));
        files.push(("branding/app-icon.png".into(), icon.to_string_lossy().into_owned()));
    }
    if source == "assets" && web_product {
        // The Web gallery keeps its thumbnails embedded and fetches a full image on selection.
        files.retain(|(path, _)| !path.starts_with("covers/") || path.starts_with("covers/thumb/") || !path.ends_with(".jpg"));
    }
    files.retain(|(path, _)| !path.starts_with("fei-icons/"));
    let matches = |list: &[&str], rel: &str| list.iter().any(|s| if s.ends_with('/') { rel.starts_with(s) } else { rel == *s });
    files.retain(|(rel, _)| !matches(skip, rel));
    files.sort();
    // The late ones: `[u32 name length][name][u32 length][bytes]…`, little-endian.
    let (mut later, now): (Vec<_>, Vec<_>) = files.into_iter().partition(|(rel, _)| matches(late, rel));
    later.extend(extra_late);
    later.sort();
    let files = now;
    let mut bundle = vec![];
    for (rel, abs) in &later {
        let b = std::fs::read(abs).unwrap();
        bundle.extend((rel.len() as u32).to_le_bytes()); bundle.extend(rel.as_bytes());
        bundle.extend((b.len() as u32).to_le_bytes()); bundle.extend(b);
    }
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // Beside the binary too (target/<target>/<profile>/), where web/build.sh picks it up.
    if !later.is_empty() && let Some(dir) = out_dir.ancestors().nth(3) { std::fs::write(dir.join("assets-late.bin"), &bundle).unwrap(); }
    if source == "assets" { std::fs::write(out_dir.join("assets-late.bin"), bundle).unwrap(); }
    let mut out = String::new();
    if source == "shared-mock/library" && fei_notes {
        // The old guide uses Quiet.md branding and screenshots. Fei Notes starts
        // with an empty SQLite library; retain the legacy fixtures only for tests.
        out.push_str("#[cfg(not(test))]\npub static FILES: &[(&str, &[u8])] = &[];\n#[cfg(test)]\n");
    }
    out.push_str("pub static FILES: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in files {
        writeln!(out, "    ({rel:?}, include_bytes!({abs:?})),").unwrap();
    }
    out.push_str("];\n");
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join(output);
    std::fs::write(dest, out).unwrap();
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(root, &p, out);
        } else {
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            out.push((rel, p.to_string_lossy().into_owned()));
        }
    }
}
