/// Read as BWAPI's `std::getline` loop reads it: instance `n` takes the `n`th entry, an instance past the end the last one,
/// and a list that ends in a comma gives the instances past it nothing.
pub(crate) fn pick_for_instance(list: &str, instance: usize) -> String {
    let mut current = list.split(',').next().unwrap_or("").to_owned();
    let mut rest = list;
    let mut at_end = false;
    for _ in 0..instance {
        if at_end {
            break;
        }
        match rest.find(',') {
            Some(position) => {
                current = rest[..position].to_owned();
                rest = &rest[position + 1..];
            }
            None if rest.is_empty() => {
                current.clear();
                break;
            }
            None => {
                current = rest.to_owned();
                at_end = true;
            }
        }
    }
    unquote(&current)
}

fn unquote(text: &str) -> String {
    text.trim_matches(|c: char| c.is_whitespace()).trim_matches('"').to_owned()
}

/// With several games running, a window that overshoots the bottom or right edge is moved the other way.
pub(crate) fn fit_window(
    (x, y): (i32, i32),
    (width, height): (i32, i32),
    (screen_width, screen_height): (i32, i32),
    several_games: bool,
) -> (i32, i32) {
    let pull = |at: i32, size: i32, screen: i32| {
        let at = at.max(0);
        match (at + size >= screen, several_games) {
            (false, _) => at,
            (true, true) => at - (screen - size),
            (true, false) => screen - size,
        }
    };
    (pull(x, width, screen_width), pull(y, height, screen_height))
}

pub(crate) fn instance_title(title: &str, instance: usize) -> String {
    let game = title.split(" Instance ").next().unwrap_or(title);
    format!("{game} Instance {instance}")
}

pub(crate) mod race {
    pub const ZERG: u32 = 0;
    pub const TERRAN: u32 = 1;
    pub const PROTOSS: u32 = 2;
    pub const RANDOM: u32 = 6;
}

pub(crate) fn race_value(name: &str) -> Option<u32> {
    match normalized(name).as_str() {
        "zerg" => Some(race::ZERG),
        "terran" => Some(race::TERRAN),
        "protoss" => Some(race::PROTOSS),
        "random" => Some(race::RANDOM),
        _ => None,
    }
}

/// A lobby counts either race of a two-race set as chosen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Race {
    pool: &'static [u32],
    pair: bool,
}

impl Race {
    pub(crate) fn number(race: u32) -> Self {
        Self {
            pool: match race {
                race::ZERG => &[race::ZERG],
                race::TERRAN => &[race::TERRAN],
                race::PROTOSS => &[race::PROTOSS],
                _ => &[race::RANDOM],
            },
            pair: false,
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        let name = name.to_uppercase();
        let (pool, pair): (&'static [u32], bool) = match name.as_str() {
            "RANDOMTP" => (&[race::TERRAN, race::PROTOSS], true),
            "RANDOMTZ" => (&[race::TERRAN, race::ZERG], true),
            "RANDOMPZ" => (&[race::PROTOSS, race::ZERG], true),
            "RANDOMTPZ" => (&[race::ZERG, race::TERRAN, race::PROTOSS], false),
            _ => return race_value(&name).map(Self::number),
        };
        Some(Self { pool, pair })
    }

    pub(crate) fn pick(&self, mut draw: impl FnMut(u32) -> u32) -> u32 {
        match self.pool {
            [only] => *only,
            pool => pool[draw(pool.len() as u32) as usize],
        }
    }

    pub(crate) fn accepts(&self, picked: u32, current: u32) -> bool {
        current == picked || (self.pair && self.pool.contains(&current))
    }
}

pub(crate) fn game_type_value(name: &str) -> Option<u32> {
    const NAMES: [(&str, u32); 13] = [
        ("melee", 2),
        ("free_for_all", 3),
        ("one_on_one", 4),
        ("capture_the_flag", 5),
        ("greed", 6),
        ("slaughter", 7),
        ("sudden_death", 8),
        ("ladder", 9),
        ("use_map_settings", 10),
        ("team_melee", 11),
        ("team_free_for_all", 12),
        ("team_capture_the_flag", 13),
        ("top_vs_bottom", 15),
    ];
    let name = normalized(name);
    NAMES.iter().find(|(known, _)| *known == name).map(|(_, value)| *value)
}

fn normalized(name: &str) -> String {
    name.trim().to_lowercase().replace(' ', "_")
}

fn expand_variables(pattern: &str, variable: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let known = after.find('%').and_then(|end| variable(&after[..end]).map(|value| (end, value)));
        match known {
            Some((end, value)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The official order: variables first, every remaining `%` kept literal, then `$` becomes `%` for one `strftime` call.
pub(crate) fn replay_path(pattern: &str, variable: &dyn Fn(&str) -> Option<String>, strftime: &dyn Fn(&str) -> String) -> String {
    let expanded = expand_variables(pattern, &|name| variable(&name.to_uppercase()).or_else(|| std::env::var(name).ok()));
    strftime(&expanded.replace('%', "%%").replace('$', "%"))
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '?' | '*' | '<' | '|' | '>' | '"'))
        .collect()
}

const fn wide<const N: usize>(text: &[u8; N]) -> [u16; N] {
    let mut out = [0u16; N];
    let mut at = 0;
    while at < N {
        out[at] = text[at] as u16;
        at += 1;
    }
    out
}

const LAST_REPLAY: [u16; 14] = wide(b"LastReplay.rep");
const REP: [u16; 4] = wide(b".rep");

fn find(path: &[u16], part: &[u16]) -> Option<usize> {
    path.windows(part.len()).position(|window| window == part)
}

/// BWAPI renames every path that holds `LastReplay.rep`.
pub(crate) fn names_last_replay(path: &[u16]) -> bool {
    find(path, &LAST_REPLAY).is_some()
}

/// With several games running, BWAPI puts the instance number before the first `.rep`, or at the end with `.rep` when there is none.
pub(crate) fn instance_replay(path: &[u16], instance: usize) -> Vec<u16> {
    if instance <= 1 {
        return path.to_vec();
    }
    let end = find(path, &REP).unwrap_or(path.len());
    let mut out = path[..end].to_vec();
    out.extend(format!("[{instance}].rep").encode_utf16());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_takes_its_entry_of_the_list() {
        assert_eq!(pick_for_instance("a.dll,b.dll", 1), "a.dll");
        assert_eq!(pick_for_instance("a.dll,b.dll", 2), "b.dll");
        assert_eq!(pick_for_instance(" \"a b.dll\" , c.dll", 1), "a b.dll");
    }

    #[test]
    fn an_instance_past_the_list_reads_as_the_getline_loop_does() {
        assert_eq!(pick_for_instance("a,b", 5), "b");
        assert_eq!(pick_for_instance("a,b,", 3), "");
        assert_eq!(pick_for_instance("", 1), "");
    }

    #[test]
    fn races_and_game_types_have_bwapis_numbers() {
        assert_eq!(race_value("TERRAN"), Some(1));
        assert_eq!(race_value("Random"), Some(6));
        assert_eq!(race_value("elf"), None);
        assert_eq!(game_type_value("FREE FOR ALL"), Some(3));
        assert_eq!(game_type_value("Use_Map_Settings"), Some(10));
        assert_eq!(game_type_value("bingo"), None);
    }

    #[test]
    fn a_window_is_fitted_to_the_screen_as_bwapi_does() {
        assert_eq!(fit_window((-20, 10), (800, 600), (1920, 1040), false), (0, 10));
        assert_eq!(fit_window((1500, 700), (800, 600), (1920, 1040), false), (1120, 440));
        assert_eq!(fit_window((1500, 700), (800, 600), (1920, 1040), true), (380, 260));
        assert_eq!(fit_window((100, 100), (800, 600), (1920, 1040), true), (100, 100));
    }

    #[test]
    fn a_second_game_is_titled_as_bwapi_titles_it() {
        assert_eq!(instance_title("Brood War", 2), "Brood War Instance 2");
        assert_eq!(instance_title("Brood War Instance 2", 2), "Brood War Instance 2");
    }

    #[test]
    fn a_random_race_draws_from_its_set() {
        assert_eq!(Race::named("RANDOMTP").map(|race| race.pick(|_| 1)), Some(2));
        assert_eq!(Race::named("RANDOMTPZ").map(|race| race.pick(|_| 0)), Some(0));
        assert_eq!(Race::named("protoss").map(|race| race.pick(|_| 0)), Some(2));
        assert!(Race::named("RANDOMTP").unwrap().accepts(1, 2));
        assert!(!Race::named("RANDOMTPZ").unwrap().accepts(1, 2));
    }

    #[test]
    fn the_replay_path_fills_variables_and_hands_the_rest_to_strftime() {
        let variable = |name: &str| (name == "BOTNAME").then(|| "Bot".to_owned());
        let format = |format: &str| format.replace("%Y", "2026").replace("%C", "20").replace("%%", "%");
        assert_eq!(replay_path("replays/%BOTNAME%_$Y$C_%UNKNOWN_NAME%.rep", &variable, &format), "replays/Bot_202620_%UNKNOWN_NAME%.rep");
        let seen = std::cell::RefCell::new(String::new());
        replay_path("$c $G $z 50%", &variable, &|format| {
            *seen.borrow_mut() = format.to_owned();
            String::new()
        });
        assert_eq!(seen.into_inner(), "%c %G %z 50%%");
        assert_eq!(replay_path("a?b*c.rep", &variable, &|text| text.to_owned()), "abc.rep");
        assert_eq!(replay_path("%botname%.rep", &variable, &|text| text.to_owned()), "Bot.rep");
    }

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn a_path_holding_last_replay_in_its_case_is_renamed() {
        assert!(names_last_replay(&utf16(r"\??\C:\Users\player\Documents\StarCraft\Maps\Replays\LastReplay.rep")));
        assert!(names_last_replay(&utf16("LastReplay.rep.bak")));
        assert!(!names_last_replay(&utf16(r"C:\Replays\lastreplay.rep")));
        assert!(!names_last_replay(&utf16(r"C:\Replays\AutoSave\20200101\000000,(2)Map.rep")));
    }

    #[test]
    fn the_instance_number_goes_before_the_first_rep() {
        let named = |path: &str, instance| String::from_utf16(&instance_replay(&utf16(path), instance)).unwrap();
        assert_eq!(named(r"C:\R\LastReplay.rep", 1), r"C:\R\LastReplay.rep");
        assert_eq!(named(r"C:\R\LastReplay.rep", 2), r"C:\R\LastReplay[2].rep");
        assert_eq!(named(r"replays\bot.rep", 3), r"replays\bot[3].rep");
        assert_eq!(named(r"a.rep.d\x.rep", 2), r"a[2].rep");
        assert_eq!(named(r"replays\bot", 2), r"replays\bot[2].rep");
    }
}
