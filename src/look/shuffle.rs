//! A different theme each time the app opens, out of the ones ticked (the phone's
//! src/lib/theme/shuffle.ts, ported whole): the lists as they are kept, a theme put in or taken
//! out, and the draw, never the theme the app was last in where there is another. One list for
//! a theme chosen outright and one for each side of the pair following the light and dark.

/// The lists a draw is made from (Pools): `any` for a theme chosen outright, a side's while the
/// theme follows the system's light and dark.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pools {
    pub any: Vec<String>,
    pub light: Vec<String>,
    pub dark: Vec<String>,
}

/// Which list a tick goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Any,
    Light,
    Dark,
}

impl Pools {
    pub fn of(&self, side: Side) -> &Vec<String> {
        match side {
            Side::Any => &self.any,
            Side::Light => &self.light,
            Side::Dark => &self.dark,
        }
    }

    pub fn of_mut(&mut self, side: Side) -> &mut Vec<String> {
        match side {
            Side::Any => &mut self.any,
            Side::Light => &mut self.light,
            Side::Dark => &mut self.dark,
        }
    }
}

/// The themes a kept list names, in [all]'s order (poolFrom); one no longer a theme is no choice.
pub fn pool_from(stored: Option<&str>, all: &[&str]) -> Vec<String> {
    let named: Vec<&str> = stored.unwrap_or("").split(',').collect();
    all.iter().filter(|id| named.contains(id)).map(|id| id.to_string()).collect()
}

/// What is written down for a list (poolToSetting).
pub fn pool_to_setting(pool: &[String], all: &[&str]) -> String {
    all.iter().filter(|id| pool.iter().any(|one| one == *id)).copied().collect::<Vec<_>>().join(",")
}

/// [pool] with [theme] put in or taken out (withTheme), in [all]'s order.
pub fn with_theme(pool: &[String], theme: &str, on: bool, all: &[&str]) -> Vec<String> {
    all.iter()
        .filter(|id| if **id == theme { on } else { pool.iter().any(|one| one == *id) })
        .map(|id| id.to_string())
        .collect()
}

/// The theme to open in, or none to leave the choice as it stands (drawn): with one in the
/// list, that one; with more, never [last]. [random] throws in [0, 1), only where there is a list.
pub fn drawn(pool: &[String], last: &str, random: impl FnOnce() -> f64) -> Option<String> {
    if pool.is_empty() {
        return None;
    }
    let others: Vec<&String> = if pool.len() > 1 { pool.iter().filter(|theme| *theme != last).collect() } else { pool.iter().collect() };
    if others.is_empty() {
        return None;
    }
    let at = ((random() * others.len() as f64).floor() as usize).min(others.len() - 1);
    Some(others[at].clone())
}

/// A draw for each side of the pair from its own list (drawnPair): a side whose list is empty
/// keeps its theme.
pub fn drawn_pair(pools: &Pools, pair: &(String, String), mut random: impl FnMut() -> f64) -> (String, String) {
    let light = drawn(&pools.light, &pair.0, &mut random).unwrap_or_else(|| pair.0.clone());
    let dark = drawn(&pools.dark, &pair.1, &mut random).unwrap_or_else(|| pair.1.clone());
    (light, dark)
}
