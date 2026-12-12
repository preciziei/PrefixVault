use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=qt/window.cpp");
    println!("cargo:rerun-if-changed=qt/window.h");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    println!("cargo:rerun-if-env-changed=PREFIXVAULT_QT_PREFIX");

    let qt = find_qt();
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .file("qt/window.cpp")
        .include("qt")
        .std("c++17")
        .warnings(false);
    for inc in &qt.includes {
        build.include(inc);
    }
    for define in &qt.defines {
        build.define(define, None);
    }
    build.compile("prefixvault_qt");

    for dir in &qt.lib_dirs {
        println!("cargo:rustc-link-search=native={dir}");
    }
    for lib in &qt.libs {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
}

struct Qt {
    includes: Vec<String>,
    defines: Vec<String>,
    lib_dirs: Vec<String>,
    libs: Vec<String>,
}

fn find_qt() -> Qt {
    if let Some(qt) = from_pkg_config() {
        return qt;
    }
    if let Some(prefix) = std::env::var_os("PREFIXVAULT_QT_PREFIX") {
        if let Some(qt) = from_prefix(Path::new(&prefix)) {
            return qt;
        }
    }
    let bundled = Path::new(env!("CARGO_MANIFEST_DIR")).join(".deps/root/usr");
    if let Some(qt) = from_prefix(&bundled) {
        return qt;
    }
    panic!(
        "Qt 6 Widgets not found. Install qt6-qtbase-devel (Fedora) or qt6-base-dev (Debian), with pkg-config."
    );
}

fn from_pkg_config() -> Option<Qt> {
    let output = Command::new("pkg-config")
        .args(["--cflags", "--libs", "Qt6Widgets"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let qt = parse_pkg_config(&text)?;
    if qt.includes.iter().any(|path| Path::new(path).is_dir()) {
        Some(qt)
    } else {
        None
    }
}

fn parse_pkg_config(text: &str) -> Option<Qt> {
    let mut qt = Qt {
        includes: Vec::new(),
        defines: Vec::new(),
        lib_dirs: Vec::new(),
        libs: Vec::new(),
    };
    for token in text.split_whitespace() {
        if let Some(path) = token
            .strip_prefix("-I")
            .or_else(|| token.strip_prefix("-isystem"))
        {
            qt.includes.push(path.to_string());
        } else if let Some(name) = token.strip_prefix("-D") {
            let name = name.split('=').next().unwrap_or(name);
            if !name.is_empty() {
                qt.defines.push(name.to_string());
            }
        } else if let Some(path) = token.strip_prefix("-L") {
            qt.lib_dirs.push(path.to_string());
        } else if let Some(name) = token.strip_prefix("-l") {
            qt.libs.push(name.to_string());
        }
    }
    if qt.libs.is_empty() {
        None
    } else {
        Some(qt)
    }
}

fn abs(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

fn from_prefix(prefix: &Path) -> Option<Qt> {
    let include = prefix.join("include/qt6");
    if !include.join("QtWidgets/QApplication").is_file() {
        return None;
    }
    let mut includes = vec![
        include.join("QtWidgets"),
        include.join("QtGui"),
        include.join("QtCore"),
        include,
    ];
    let mkspecs = prefix.join("lib64/qt6/mkspecs/linux-g++");
    if mkspecs.is_dir() {
        includes.push(mkspecs);
    }
    Some(Qt {
        includes: includes.iter().map(|path| abs(path)).collect(),
        defines: vec![
            "QT_WIDGETS_LIB".to_string(),
            "QT_GUI_LIB".to_string(),
            "QT_CORE_LIB".to_string(),
        ],
        lib_dirs: vec![abs(&prefix.join("lib64"))],
        libs: vec![
            "Qt6Widgets".to_string(),
            "Qt6Gui".to_string(),
            "Qt6Core".to_string(),
        ],
    })
}
