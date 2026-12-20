//! Game translations (pt_BR.lang from Prism's assets) and default item names.

use std::collections::HashMap;
use std::sync::RwLock;

use mc_world::item_keys::ITEM_KEYS;

const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "lightBlue", "yellow", "lime", "pink", "gray", "silver", "cyan", "purple", "blue",
    "brown", "green", "red", "black",
];
const WOODS: [&str; 6] = ["oak", "spruce", "birch", "jungle", "acacia", "big_oak"];

#[derive(Default)]
pub struct Lang {
    map: HashMap<String, String>,
    keys: HashMap<u16, &'static str>,
}

impl Lang {
    /// Loads `minecraft/lang/<code>.lang` from the whole resource stack (packs on top).
    pub fn load(code: &str) -> Self {
        let mut lang = Lang { map: HashMap::new(), keys: ITEM_KEYS.iter().copied().collect() };
        for text in crate::res::all_text(&format!("assets/minecraft/lang/{code}.lang")) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    lang.map.insert(k.to_string(), v.to_string());
                }
            }
        }
        lang
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(String::as_str)
    }

    /// Merges another language on top (1.8's Locale loads en_US and then the chosen one).
    fn overlay(&mut self, text: &str) {
        for line in text.lines() {
            if line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                self.map.insert(k.to_string(), v.to_string());
            }
        }
    }
}

/// Screen language (I18n.format). Switched by the language screen.
static CURRENT: RwLock<Option<Lang>> = RwLock::new(None);

/// Text of the `.lang` for `code` across the stack (`Locale.loadLocaleData`: one per pack, in order).
fn lang_text(code: &str) -> Option<String> {
    let all = crate::res::all_text(&format!("assets/minecraft/lang/{code}.lang"));
    (!all.is_empty()).then(|| all.join("\n"))
}

/// The en_US of the whole stack (jar and packs), the base of every language.
pub fn en_us_text() -> Option<String> {
    lang_text("en_US")
}

/// Turns on language `code`, with the jar's en_US underneath.
pub fn install(code: &str, en_us: Option<&str>) {
    let mut l = Lang::default();
    if let Some(t) = en_us {
        l.overlay(t);
    }
    if let Some(t) = lang_text(code) {
        l.overlay(&t);
    }
    if let Ok(mut g) = CURRENT.write() {
        *g = Some(l);
    }
}

/// `I18n.format(key)`: the raw key when there is no translation.
pub fn tr(key: &str) -> String {
    trf(key, &[])
}

/// The key's raw pattern, unformatted (`LanguageMap.translateKey` when it exists).
pub fn raw(key: &str) -> Option<String> {
    CURRENT.read().ok().and_then(|g| g.as_ref().and_then(|l| l.get(key).map(str::to_string)))
}

/// `I18n.format(key, args...)` with `%s`, `%d` and `%1$s`.
pub fn trf(key: &str, args: &[&str]) -> String {
    let pattern = CURRENT.read().ok().and_then(|g| g.as_ref().and_then(|l| l.get(key).map(str::to_string)));
    match pattern {
        Some(p) => format_java(&p, args),
        None => key.to_string(),
    }
}

/// The subset of `String.format` that the `.lang` files use.
pub fn format_java(p: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut next = 0;
    let mut chars = p.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        while let Some(&d) = chars.peek() {
            spec.push(d);
            chars.next();
            if d.is_ascii_alphabetic() || d == '%' {
                break;
            }
        }
        if spec == "%" {
            out.push('%');
            continue;
        }
        let idx = match spec.split_once('$') {
            Some((n, _)) => n.parse::<usize>().unwrap_or(1).saturating_sub(1),
            None => {
                next += 1;
                next - 1
            }
        };
        out.push_str(args.get(idx).copied().unwrap_or(""));
    }
    out
}

/// Languages listed in the assets' `pack.mcmeta` that have a file: (code, "Name (Region)").
pub fn available() -> Vec<(String, String)> {
    let Some(mut jar) = crate::res::jar() else { return Vec::new() };
    let Some(meta) = jar.default_bytes("pack.mcmeta") else { return Vec::new() };
    let Ok(m) = serde_json::from_slice::<serde_json::Value>(&meta) else { return Vec::new() };
    let mut out: Vec<(String, String)> = m["language"]
        .as_object()
        .map(|o| {
            o.iter()
                .filter(|(code, _)| code.as_str() == "en_US" || jar.has(&format!("assets/minecraft/lang/{code}.lang")))
                .map(|(code, l)| {
                    (code.clone(), format!("{} ({})", l["name"].as_str().unwrap_or(code), l["region"].as_str().unwrap_or("")))
                })
                .collect()
        })
        .unwrap_or_default();
    // LanguageManager returns a TreeSet sorted by code.
    out.sort();
    out
}

impl Lang {

    /// Default item name (like `ItemStack.getDisplayName` without a custom name).
    pub fn item_name(&self, id: i16, damage: i16) -> Option<String> {
        let base = *self.keys.get(&(id as u16))?;
        let d = damage.max(0) as usize;
        let variant = match base {
            "tile.cloth" | "tile.stainedGlass" | "tile.thinStainedGlass" | "tile.clayHardenedStained" | "tile.woolCarpet" => {
                Some(COLORS[d & 15].to_string())
            }
            "item.dyePowder" => Some(COLORS[15 - (d & 15)].to_string()),
            "tile.wood" | "tile.sapling" | "tile.woodSlab" => Some(WOODS[d.min(5)].to_string()),
            "tile.log" | "tile.leaves" => Some(WOODS[d & 3].to_string()),
            "tile.log2" | "tile.leaves2" => Some(WOODS[4 + (d & 1)].to_string()),
            "tile.stone" => {
                Some(["stone", "granite", "graniteSmooth", "diorite", "dioriteSmooth", "andesite", "andesiteSmooth"][d.min(6)].to_string())
            }
            "tile.sponge" => Some(if d == 1 { "wet" } else { "dry" }.to_string()),
            "item.skull" => Some(["skeleton", "wither", "zombie", "char", "creeper"][d.min(4)].to_string()),
            _ => None,
        };
        let with_variant = variant.and_then(|v| self.get(&format!("{base}.{v}.name")));
        with_variant.or_else(|| self.get(&format!("{base}.name"))).map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "precisa dos assets do Prism nesta máquina"]
    fn portuguese_names() {
        let l = Lang::load("pt_BR");
        assert_eq!(l.item_name(345, 0).as_deref(), Some("Bússola"));
        assert_eq!(l.item_name(35, 3).as_deref(), Some("Lã Azul Claro"));
        assert_eq!(l.item_name(159, 14).as_deref(), Some("Argila Tingida de Vermelho"));
        assert_eq!(l.item_name(58, 0).as_deref(), Some("Bancada de Trabalho"));
        assert_eq!(l.item_name(351, 0).as_deref(), Some("Bolsa de Tinta"));
    }
}
