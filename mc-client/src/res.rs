//! Global access to the resource stack for those that do not receive the `Jar` as a parameter (languages, screens).

use std::sync::Mutex;

use mc_render::Jar;

static JAR: Mutex<Option<Jar>> = Mutex::new(None);

/// Keeps a handle to the stack (made once, when the game opens).
pub fn install(jar: Jar) {
    if let Ok(mut g) = JAR.lock() {
        *g = Some(jar);
    }
}

/// The global handle. Without `install` (tests, tools), opens once the jar that `setup` would find.
pub fn jar() -> Option<Jar> {
    let mut g = JAR.lock().ok()?;
    if g.is_none() {
        let mut paths = crate::setup::launcher_jars();
        paths.push(crate::setup::data_dir().join("minecraft-1.8.9.jar"));
        *g = paths.iter().find_map(|p| Jar::open(p).ok());
    }
    g.clone()
}

/// All the `path` files of the stack, from the default pack to the top, as UTF-8 text.
pub fn all_text(path: &str) -> Vec<String> {
    jar().map(|mut j| j.all(path).iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect()).unwrap_or_default()
}
