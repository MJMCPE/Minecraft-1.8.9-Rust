//! OptiFine graphics options (`optionsof.txt` in the mine-rs config folder): what the player turns off
//! to gain FPS or clean the screen. Without the file, vanilla applies.

use std::collections::HashMap;

/// `Default` = the vanilla game, everything on.
#[derive(Debug, Clone, Copy)]
pub struct Visuals {
    /// Distance fog (`ofFogType:3` turns it off).
    pub fog: bool,
    /// Sky dome, stars, sun and moon (`ofSky`, `ofStars`, `ofSunMoon`).
    pub sky: bool,
    pub stars: bool,
    pub sun_moon: bool,
    /// `ofClouds:3` turns the clouds off.
    pub clouds: bool,
    /// `ofRain:3` does not draw the rain (nor the drops and sound).
    pub rain: bool,
    /// Rain and thunder in the world (`ofWeather:false` leaves it at 0: the sky does not darken).
    pub weather: bool,
    /// `ofDynamicFov:false`: the FOV does not change with sprinting, speed and bow.
    pub dynamic_fov: bool,
    /// Animation of the water, lava and fire textures (`ofAnimatedWater/Lava:2`, `ofAnimatedFire:false`).
    pub anim_water: bool,
    pub anim_lava: bool,
    pub anim_fire: bool,
    /// `ofVignette` (Config.isVignetteEnabled): `None` follows the fancy graphics, 1 turns it off, 2 turns it on.
    pub vignette: Option<bool>,
}

impl Default for Visuals {
    fn default() -> Self {
        Self {
            fog: true,
            sky: true,
            stars: true,
            sun_moon: true,
            clouds: true,
            rain: true,
            weather: true,
            dynamic_fov: true,
            anim_water: true,
            anim_lava: true,
            anim_fire: true,
            vignette: None,
        }
    }
}

impl Visuals {
    /// From the optionsof.txt in the config folder.
    pub fn load() -> Self {
        let of = std::fs::read_to_string(crate::settings::config_dir().join("optionsof.txt")).unwrap_or_default();
        Self::from(&of)
    }

    pub fn from(optionsof: &str) -> Self {
        let of: HashMap<&str, &str> = optionsof.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim(), v.trim())).collect();
        let is = |k: &str, v: &str| of.get(k) == Some(&v);
        Self {
            fog: !is("ofFogType", "3"),
            sky: !is("ofSky", "false"),
            stars: !is("ofStars", "false"),
            sun_moon: !is("ofSunMoon", "false"),
            clouds: !is("ofClouds", "3"),
            rain: !is("ofRain", "3"),
            weather: !is("ofWeather", "false"),
            dynamic_fov: !is("ofDynamicFov", "false"),
            anim_water: !is("ofAnimatedWater", "2"),
            anim_lava: !is("ofAnimatedLava", "2"),
            anim_fire: !is("ofAnimatedFire", "false"),
            vignette: match of.get("ofVignette").copied() {
                Some("1") => Some(false),
                Some("2") => Some(true),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn opcoes_do_optifine() {
        let v = super::Visuals::from("ofFogType:3\nofClouds:3\nofVignette:1\nofAnimatedWater:2\n");
        assert!(!v.fog && !v.clouds && v.sky && !v.anim_water && v.anim_lava);
        assert_eq!(v.vignette, Some(false));
        assert!(super::Visuals::from("").fog);
    }
}
