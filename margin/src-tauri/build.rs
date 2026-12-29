fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::build();
    // mlua's vendored Lua links unbundled (lua-src prints `static:-bundle`), so it is left
    // out of the static library Xcode links for iOS, and nothing else links it there.
    // Build the same Lua here and bundle it into this crate.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        let lua = lua_src::Build::new().build(lua_src::Lua54);
        println!("cargo:rustc-link-search=native={}", lua.lib_dir().display());
        for lib in lua.libs() {
            println!("cargo:rustc-link-lib=static:+bundle={lib}");
        }
    }
}
