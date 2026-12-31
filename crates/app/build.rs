//! Puts the icon and the name in the program itself on Windows: a shortcut, the task bar and
//! Explorer show the program's own, and Windows' firewall asks about it by the name in it. The
//! packager gives its icon to the installer alone. Nothing to do on the other systems, where a
//! package carries its icon beside the program.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../packaging/icons/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../packaging/icons/icon.ico")
        .set("ProductName", "Jukebox")
        .set("FileDescription", "Jukebox")
        .compile()
        .expect("the icon could not be put in the program");
}
