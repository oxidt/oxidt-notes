fn main() {
    // oxidt-ui's build script hands over the path of its theme.
    let theme = std::env::var("DEP_OXIDT_UI_THEME").unwrap();
    let genui = std::env::var("DEP_OXIDT_GENUI_SOURCE").unwrap();
    let import = format!("@import \"{theme}/oxidt.css\";\n@source \"{genui}/**/*.rs\";\n");
    // Rewriting an unchanged file would wake file watchers on every build.
    if std::fs::read_to_string("oxidt-ui.css").ok().as_deref() != Some(import.as_str()) {
        std::fs::write("oxidt-ui.css", import).unwrap();
    }
    for path in [
        "tailwind.css",
        "src",
        "assets",
        "../../src/components",
        "migrations",
    ] {
        println!("cargo::rerun-if-changed={path}");
    }
    println!("cargo::rerun-if-changed={theme}");
    println!("cargo::rerun-if-changed={genui}");
    topcoat::tailwind::BuildConfig::new()
        .input("tailwind.css")
        .render()
        .unwrap();
}
