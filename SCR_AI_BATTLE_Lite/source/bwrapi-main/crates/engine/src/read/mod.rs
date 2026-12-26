mod actions;
mod bullets;
mod finder;
mod fog;
mod game;
mod groups;
mod lobby_races;
mod net;
mod orders;
mod paths;
mod players;
pub(crate) mod pool;
mod render;
mod replay;
pub(crate) mod rules;
mod sprites;
pub(crate) mod terrain;
mod units;
mod upgrades;
mod vision;

use crate::engine::{Frame, State, Target};
pub(crate) use crate::le::{i16_at, i32_at, u16_at, u32_at};
use crate::tables::{source, MATCH_SOURCES};
use pool::Pool;
use sprites::SpritePools;
use terrain::MAP_SIZED;

const NEEDS_POOL: u64 = source::UNITS
    | source::BULLETS
    | source::SELECTION
    | source::PLAYER_SELECTIONS
    | source::GROUPS
    | source::ORDERS
    | source::UPGRADES
    | source::TECHS
    | source::SLOT_UPGRADES
    | source::SLOT_TECHS
    | source::RENDER
    | source::PATHS
    | source::PATH_POINTS;

const SLOT_SOURCES: u64 =
    source::SLOT_PLAYERS | source::SLOT_UPGRADES | source::SLOT_TECHS | source::SLOT_UNIT_AVAILABILITY | source::SLOT_UNIT_COUNTS;

const NEEDS_SLOTS: u64 =
    source::PLAYERS | source::UNIT_COUNTS | source::UNIT_AVAILABILITY | source::UPGRADES | source::TECHS | source::START_LOCATIONS | SLOT_SOURCES;

const TABLES_FROM_ROOT: u64 = source::SWITCHES | source::LOCATIONS;

const NEEDS_ROOT_SPANS: u64 = source::GAME | TABLES_FROM_ROOT;

const NEEDS_FULL_ROOT: u64 = NEEDS_SLOTS | source::FORCES;

/// The sources whose table was read: a table is credited only when it is wanted and its reader succeeded.
struct Credit {
    sources: u64,
    read: u64,
}

impl Credit {
    fn when(&mut self, bits: u64, fill: impl FnOnce() -> bool) {
        if self.sources & bits != 0 && fill() {
            self.read |= bits;
        }
    }

    fn run(&mut self, bits: u64, fill: impl FnOnce()) {
        self.when(bits, || {
            fill();
            true
        });
    }
}

/// Reads the spans, ascending by offset, into their own offsets of `root`; touching spans are one read.
fn read_spans(target: &Target, root: &mut [u8], spans: &[(usize, usize)]) -> bool {
    let mut at = 0;
    while at < spans.len() {
        let start = spans[at].0;
        let mut end = start + spans[at].1;
        at += 1;
        while at < spans.len() && spans[at].0 <= end {
            end = end.max(spans[at].0 + spans[at].1);
            at += 1;
        }
        if target.read(target.root + start, &mut root[start..end]).is_err() {
            return false;
        }
    }
    true
}

const NEEDS_SPRITE_POOLS: u64 = source::SPRITES | source::IMAGES | source::RENDER | source::FOG_SPRITES;

/// Fills the tables of the wanted sources and returns the sources whose table was read; a table that could not be read is empty and not in the result.
pub(crate) fn fill(target: &Target, state: &mut State, sources: u64, frame: &mut Frame) -> u64 {
    let (mut sprite_buffer, mut image_buffer) = (std::mem::take(&mut state.sprite_pool), std::mem::take(&mut state.image_pool));
    let mut cunit_buffer = std::mem::take(&mut state.cunits);
    let mut path_buffer = std::mem::take(&mut state.path_pool);
    let sprite_pools = if sources & NEEDS_SPRITE_POOLS != 0 { SpritePools::read(target, &mut sprite_buffer, &mut image_buffer) } else { None };
    let read = fill_tables(target, state, sources, frame, sprite_pools.as_ref(), &mut cunit_buffer, &mut path_buffer);
    (state.sprite_pool, state.image_pool, state.cunits, state.path_pool) = (sprite_buffer, image_buffer, cunit_buffer, path_buffer);
    read
}

fn fill_tables(
    target: &Target,
    state: &mut State,
    sources: u64,
    frame: &mut Frame,
    sprite_pools: Option<&SpritePools>,
    cunit_buffer: &mut Vec<u8>,
    path_buffer: &mut Vec<u8>,
) -> u64 {
    let mut credit = Credit { sources, read: 0 };

    if sources & (NEEDS_FULL_ROOT | NEEDS_ROOT_SPANS) != 0 {
        state.root.resize(target.layout.bwgame.read_bytes(), 0);
        let read = if sources & NEEDS_FULL_ROOT != 0 {
            target.read(target.root, &mut state.root).is_ok()
        } else {
            let (spans, len) = game::root_spans(&target.layout.bwgame, sources & source::GAME != 0, sources & TABLES_FROM_ROOT != 0);
            read_spans(target, &mut state.root, &spans[..len])
        };
        if !read {
            state.root.clear();
        }
    }
    if sources & MAP_SIZED != 0 {
        if state.map_size.is_none() {
            state.map_size = vision::map_size(target);
        }
        if let Some((width, height)) = state.map_size {
            frame.map_width = width;
            frame.map_height = height;
        }
    }
    let unread_match_tables = sources & MATCH_SOURCES & !state.shared_have != 0;
    let size = (frame.map_width != 0).then_some((frame.map_width, frame.map_height));
    credit.read |= terrain::get(target, &mut state.shared, &mut state.map_buffers, &mut state.shared_have, sources, size);
    state.shared_stamp += u64::from(unread_match_tables);
    if frame.shared_stamp != state.shared_stamp {
        frame.shared = state.shared.clone();
        frame.shared_stamp = state.shared_stamp;
    }
    credit.when(source::VISION, || vision::vision(target, &mut state.tiles, frame));
    credit.when(source::REPLAY_HEADER, || replay::header(target, &mut frame.replay_header));
    credit.when(source::INITIAL_UNITS, || {
        let Some(units) = &state.initial_units else { return false };
        for row in units.0.iter() {
            frame.initial_units.push(*row);
        }
        true
    });
    credit.when(source::SPRITES | source::IMAGES, || sprite_pools.is_some_and(|pools| sprites::read(target, pools, state, sources, frame)));
    credit.when(source::FOG_SPRITES, || sprite_pools.is_some_and(|pools| fog::read(target, pools, &mut state.fog_pool, &mut frame.fog_sprites)));
    credit.when(source::VIEWPORT, || players::viewport(target, state, &mut frame.viewport));
    credit.when(source::UNIT_FINDER, || finder::read(target, &mut state.finder, &mut frame.unit_finder));
    let pool_bytes: &[u8] = if sources & NEEDS_POOL != 0 {
        pool::read(target, state, cunit_buffer)
    } else {
        state.pool_base = 0;
        &[]
    };
    let bullets_read = sources & source::BULLETS != 0 && bullets::read(target, &mut state.bullets);
    if sources & (source::UPGRADES | source::TECHS | source::SLOT_UPGRADES | source::SLOT_TECHS) != 0 {
        upgrades::fill_progress(target, state, pool_bytes);
    }

    let slots = (sources & NEEDS_SLOTS != 0).then(|| players::read_slots(target)).flatten();
    let player_rows = sources & (source::PLAYERS | source::SLOT_PLAYERS) != 0;
    if let (Some(slots), None, false, true) = (&slots, state.lobby_picks, state.root.is_empty(), player_rows) {
        state.lobby_picks = Some(lobby_races::lobby_picks(target, &state.root, &slots.identities, state.lobby_races.as_ref()));
    }
    if let (Some(slots), None, true) = (&slots, state.start_participation, player_rows) {
        state.start_participation = players::start_participation(target, &state.root, slots);
    }

    let state = &*state;
    let root = state.root();
    let pool = Pool::of(target, state, pool_bytes);
    if let (Some(slots), Some(root)) = (&slots, root) {
        let b = &target.layout.bwgame;
        let players = slots.players();
        credit.run(source::PLAYERS, || players::players(target, state, root, slots, &mut frame.players));
        credit.run(source::UNIT_COUNTS, || players::unit_counts(b, root, &players, &mut frame.unit_counts));
        credit.run(source::UNIT_AVAILABILITY, || game::unit_availability(b, root, &players, &mut frame.unit_availability));
        credit.run(source::UPGRADES, || upgrades::upgrades(b, root, &state.upgrade_progress, &players, &mut frame.upgrades));
        credit.run(source::TECHS, || upgrades::techs(b, root, &state.tech_progress, &players, &mut frame.techs));
        if sources & SLOT_SOURCES != 0 {
            let every = slots.every_slot();
            credit.run(source::SLOT_PLAYERS, || players::slot_players(target, state, root, slots, &mut frame.slot_players));
            credit.run(source::SLOT_UNIT_COUNTS, || players::unit_counts(b, root, &every, &mut frame.slot_unit_counts));
            credit.run(source::SLOT_UNIT_AVAILABILITY, || game::unit_availability(b, root, &every, &mut frame.slot_unit_availability));
            credit.run(source::SLOT_UPGRADES, || upgrades::upgrades(b, root, &state.upgrade_progress, &every, &mut frame.slot_upgrades));
            credit.run(source::SLOT_TECHS, || upgrades::techs(b, root, &state.tech_progress, &every, &mut frame.slot_techs));
        }
    }
    credit.run(source::GAME, || game::game(target, state, root, slots.as_ref(), &mut frame.game));
    credit.run(source::NET, || net::net(target, state, &mut frame.net));
    if let Some(root) = root {
        credit.run(source::SWITCHES, || game::switches(&target.layout.bwgame, root, &mut frame.switches));
        credit.run(source::LOCATIONS, || game::locations(&target.layout.bwgame, root, &mut frame.locations));
        credit.run(source::FORCES, || game::forces(&target.layout.bwgame, root, &mut frame.forces));
        credit.run(source::START_LOCATIONS, || {
            game::start_locations(&target.layout.bwgame, root, state.scenario.as_ref(), slots.as_ref(), &mut frame.start_locations)
        });
    }
    credit.when(source::BULLETS, || bullets_read && bullets::bullets(target, &state.bullets, pool.as_ref(), &mut frame.bullets));
    if let Some(pool) = &pool {
        credit.run(source::UNITS, || units::units(pool, &mut frame.units));
        credit.when(source::SELECTION, || orders::selection(target, pool, &mut frame.selection));
        credit.when(source::PLAYER_SELECTIONS, || orders::player_selections(target, pool, &mut frame.player_selections));
        credit.when(source::GROUPS, || groups::groups(target, pool, &mut frame.groups));
        credit.run(source::ORDERS, || orders::orders(target, pool, &mut frame.orders));
        credit
            .when(source::PATHS | source::PATH_POINTS, || paths::read(target, pool, path_buffer, sources, &mut frame.paths, &mut frame.path_points));
        credit.run(source::RENDER, || render::render(target.layout, pool, sprite_pools, &mut frame.render));
    }
    credit.read
}

fn current_player_cluster(target: &Target) -> Option<[u8; bwrapi_layout::bwgame::CURRENT_PLAYER_ID_CLUSTER_BYTES]> {
    let mut raw = [0; bwrapi_layout::bwgame::CURRENT_PLAYER_ID_CLUSTER_BYTES];
    target.read_module(target.layout.scalars.current_player_id_cluster_offset, &mut raw).ok()?;
    Some(raw)
}

/// The local player (`None` in a replay and when the game names none) and whether that player watches from an observer slot, from one read.
pub(crate) fn local_player_and_observing(target: &Target) -> (Option<u8>, bool) {
    if target.module_u32(target.layout.scenario.is_replay) == Some(1) {
        return (None, false);
    }
    let Some(raw) = current_player_cluster(target) else {
        return (None, false);
    };
    let observing = crate::decode::scalars::read_lobby_player_id(&raw).is_some_and(|id| id >= bwrapi_layout::bwgame::LOBBY_OBSERVER_FIRST_ID);
    (crate::decode::scalars::read_current_player_id_cluster(&raw), observing)
}
