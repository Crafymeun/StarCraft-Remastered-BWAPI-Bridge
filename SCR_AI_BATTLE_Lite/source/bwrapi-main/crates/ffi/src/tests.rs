use std::sync::Arc;

use bwrapi_engine::fake::each_layout;
use bwrapi_engine::tables::{source, UnitRow, ViewportRow};
use bwrapi_engine::Frame;

use super::*;

/// What a call that needs the in-game DLL returns on a game without it: other systems support no game at all.
const WITHOUT_DLL: BwrStatus = if cfg!(windows) { BwrStatus::NoDll } else { BwrStatus::Unsupported };

#[test]
fn open_reports_invalid_arguments() {
    unsafe {
        assert_eq!(bwr_open(1, std::ptr::null_mut()), BwrStatus::Invalid);
        let mut session = std::ptr::null_mut();
        let expected = if cfg!(windows) { BwrStatus::Gone } else { BwrStatus::Unsupported };
        assert_eq!(bwr_open(u32::MAX, &mut session), expected);
        assert!(session.is_null());
        assert!(!std::ffi::CStr::from_ptr(bwr_last_error(std::ptr::null())).to_bytes().is_empty());
        let mut frame = std::ptr::null();
        assert_eq!(bwr_acquire(std::ptr::null_mut(), &mut frame), BwrStatus::Invalid);
        assert_eq!(bwr_subscribe(std::ptr::null_mut(), source::UNITS), BwrStatus::Invalid);
    }
    assert_eq!(bwr_abi_version(), 1 << 16);
}

#[cfg(windows)]
#[test]
fn a_process_that_ended_is_gone_for_open_and_inject_alike() {
    let mut child = std::process::Command::new("cmd.exe").args(["/c", "exit"]).spawn().expect("cmd.exe starts");
    child.wait().expect("cmd.exe ends");
    let mut session = std::ptr::null_mut();
    unsafe {
        assert_eq!(bwr_open(child.id(), &mut session), BwrStatus::Gone);
        assert_eq!(bwr_inject(child.id(), std::ptr::null(), std::ptr::null()), BwrStatus::Gone);
        assert_eq!(bwr_inject(u32::MAX, std::ptr::null(), std::ptr::null()), BwrStatus::Gone);
    }
}

#[test]
fn a_configuration_value_is_cut_at_the_buffer_and_reports_its_length() {
    let (section, key) = (c"ai", c"ai");
    let mut buffer = [0x55 as c_char; 8];
    let mut length = 99;
    unsafe {
        assert_eq!(bwr_config_string(std::ptr::null(), key.as_ptr(), buffer.as_mut_ptr(), 8, &mut length), BwrStatus::Invalid);
        assert_eq!(bwr_config_string(section.as_ptr(), key.as_ptr(), std::ptr::null_mut(), 8, &mut length), BwrStatus::Invalid);
        assert_eq!(bwr_config_string(section.as_ptr(), key.as_ptr(), buffer.as_mut_ptr(), 8, std::ptr::null_mut()), BwrStatus::Invalid);
        assert_eq!(bwr_config_string(section.as_ptr(), key.as_ptr(), std::ptr::null_mut(), 0, &mut length), BwrStatus::Ok);
        let whole = length;
        assert_eq!(bwr_config_string(section.as_ptr(), key.as_ptr(), buffer.as_mut_ptr(), 8, &mut length), BwrStatus::Ok);
        assert_eq!(length, whole);
    }
    assert_eq!(buffer[length.min(7) as usize], 0);
}

#[test]
fn a_configuration_integer_needs_its_arguments() {
    let (section, key) = (c"starcraft", c"speed_override");
    let mut value = 99;
    unsafe {
        assert_eq!(bwr_config_int(std::ptr::null(), key.as_ptr(), 5, &mut value), BwrStatus::Invalid);
        assert_eq!(bwr_config_int(section.as_ptr(), std::ptr::null(), 5, &mut value), BwrStatus::Invalid);
        assert_eq!(bwr_config_int(section.as_ptr(), key.as_ptr(), 5, std::ptr::null_mut()), BwrStatus::Invalid);
        assert_eq!(bwr_config_int(section.as_ptr(), key.as_ptr(), 5, &mut value), BwrStatus::Ok);
    }
    assert_eq!(value, 5);
}

#[test]
fn the_instance_number_needs_its_argument_and_counts_this_process() {
    let mut value = 0;
    unsafe {
        assert_eq!(bwr_instance_number(std::ptr::null_mut()), BwrStatus::Invalid);
        assert!(!std::ffi::CStr::from_ptr(bwr_last_error(std::ptr::null())).to_bytes().is_empty());
        assert_eq!(bwr_instance_number(&mut value), BwrStatus::Ok);
    }
    assert!(value >= 1);
}

#[test]
fn the_running_games_are_counted_then_written_as_far_as_the_buffer_goes() {
    let row = std::mem::size_of::<BwrRunningGame>() as u32;
    let mut count = 99;
    unsafe {
        assert_eq!(bwr_games(std::ptr::null_mut(), 0, 0, std::ptr::null_mut()), BwrStatus::Invalid);
        assert_eq!(bwr_games(std::ptr::null_mut(), 1, row, &mut count), BwrStatus::Invalid);
        let mut rows = (0..4).map(|_| std::mem::zeroed::<BwrRunningGame>()).collect::<Vec<_>>();
        assert_eq!(bwr_games(rows.as_mut_ptr(), 4, row - 1, &mut count), BwrStatus::Invalid);
        assert_eq!(count, 0);
        if !cfg!(windows) {
            assert_eq!(bwr_games(std::ptr::null_mut(), 0, 0, &mut count), BwrStatus::Unsupported);
            return;
        }
        assert_eq!(bwr_games(std::ptr::null_mut(), 0, 0, &mut count), BwrStatus::Ok);
        let mut rows = (0..=count).map(|_| std::mem::zeroed::<BwrRunningGame>()).collect::<Vec<_>>();
        let mut again = 0;
        assert_eq!(bwr_games(rows.as_mut_ptr(), rows.len() as u32, row, &mut again), BwrStatus::Ok);
        assert!(again <= count + 1);
        assert!(rows[..again as usize].iter().all(|game| game.pid != 0 && game.reserved == 0));
    }
}

#[test]
fn open_self_opens_the_calling_process_or_reports_why_not() {
    unsafe {
        assert_eq!(bwr_open_self(std::ptr::null_mut()), BwrStatus::Invalid);
        let mut session = std::ptr::null_mut();
        let expected = if cfg!(windows) { BwrStatus::UnsupportedBuild } else { BwrStatus::Failed };
        assert_eq!(bwr_open_self(&mut session), expected);
        assert_eq!(session.is_null(), expected != BwrStatus::Ok);
        bwr_close(session);
    }
}

extern "C" fn recorded_callback(_user: *mut std::ffi::c_void) {}

struct Rig(*mut BwrSession);

impl Drop for Rig {
    fn drop(&mut self) {
        unsafe { bwr_close(self.0) }
    }
}

fn in_game_session(layout: &bwrapi_engine::fake::Layout) -> BwrSession {
    use bwrapi_engine::fake::{in_game, Shared};
    BwrSession::new(bwrapi_engine::Engine::with_memory(Box::new(Shared(in_game(layout, 8)))).unwrap())
}

fn self_session(layout: &bwrapi_engine::fake::Layout) -> BwrSession {
    let mut session = in_game_session(layout);
    session.is_self = true;
    session
}

#[cfg(windows)]
#[test]
fn a_self_session_opened_before_the_hook_takes_the_command_ring_once_the_hook_is_in() {
    use bwrapi_protocol::commands::{init, CommandsBlock};
    use bwrapi_protocol::mapping::create_view;
    use bwrapi_protocol::names::{commands_name, status_name};
    use bwrapi_protocol::status::{hook_state, StatusBlock};

    let mut session = self_session(bwrapi_engine::fake::Layout::SUPPORTED[0]);
    platform::attach_self(&mut session);
    assert_eq!(platform::lookup(&mut session, 1).err(), Some(BwrStatus::NoDll));

    let pid = std::process::id();
    let status = create_view(&status_name(pid), size_of::<StatusBlock>()).unwrap();
    let commands = create_view(&commands_name(pid), size_of::<CommandsBlock>()).unwrap();
    unsafe {
        init(&*commands.view.Value.cast::<CommandsBlock>());
        (*status.view.Value.cast::<StatusBlock>()).version.store(bwrapi_protocol::status::STATUS_VERSION, Ordering::Release);
        (*status.view.Value.cast::<StatusBlock>()).hook_state.store(hook_state::INSTALLED, Ordering::Release);
    }
    assert!(matches!(platform::lookup(&mut session, 1), Ok((bwrapi_protocol::Lookup::Unknown, _))));
}

#[test]
fn the_frame_callback_belongs_to_self_sessions() {
    each_layout(|layout| unsafe {
        assert_eq!(bwr_frame_callback_set(std::ptr::null_mut(), None, std::ptr::null_mut()), BwrStatus::Invalid);
        let mut session = in_game_session(layout);
        session.engine.acquire().unwrap();
        assert_eq!(bwr_frame_callback_set(&mut session, None, std::ptr::null_mut()), BwrStatus::Unsupported);
        assert_eq!(bwr_frame_callback_set(&mut session, Some(recorded_callback), std::ptr::null_mut()), BwrStatus::Unsupported);
    });
}

#[test]
fn the_loop_callback_belongs_to_self_sessions() {
    each_layout(|layout| unsafe {
        assert_eq!(bwr_loop_callback_set(std::ptr::null_mut(), None, std::ptr::null_mut()), BwrStatus::Invalid);
        let mut session = in_game_session(layout);
        session.engine.acquire().unwrap();
        assert_eq!(bwr_loop_callback_set(&mut session, Some(recorded_callback), std::ptr::null_mut()), BwrStatus::Unsupported);
    });
}

#[cfg(windows)]
#[test]
fn a_self_session_without_the_frame_hook_refuses_the_loop_callback() {
    each_layout(|layout| unsafe {
        let mut owned = self_session(layout);
        let session: *mut BwrSession = &mut owned;
        assert_eq!(bwr_loop_callback_set(session, Some(recorded_callback), std::ptr::null_mut()), BwrStatus::Unsupported);
    });
}

extern "C" fn recorded_input(_event: *const BwrInput, _user: *mut std::ffi::c_void) -> i32 {
    0
}

#[test]
fn the_input_callback_belongs_to_self_sessions() {
    each_layout(|layout| unsafe {
        assert_eq!(bwr_input_callback_set(std::ptr::null_mut(), None, std::ptr::null_mut()), BwrStatus::Invalid);
        let mut session = in_game_session(layout);
        session.engine.acquire().unwrap();
        assert_eq!(bwr_input_callback_set(&mut session, Some(recorded_input), std::ptr::null_mut()), BwrStatus::Unsupported);
    });
}

#[cfg(windows)]
#[test]
fn a_self_session_without_the_frame_hook_refuses_the_input_callback() {
    each_layout(|layout| unsafe {
        let mut owned = self_session(layout);
        let session: *mut BwrSession = &mut owned;
        assert_eq!(bwr_input_callback_set(session, Some(recorded_input), std::ptr::null_mut()), BwrStatus::Unsupported);
    });
}

#[cfg(windows)]
#[test]
fn closing_a_self_session_ends_its_frame_callback() {
    each_layout(|layout| {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static RUNS: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn counted(_user: *mut std::ffi::c_void) {
            RUNS.fetch_add(1, Ordering::SeqCst);
        }

        RUNS.store(0, Ordering::SeqCst);
        let owned = Box::new(self_session(layout));
        let owner = &*owned as *const BwrSession as usize;
        bwrapi_game::callback::set(owner, Some(counted), std::ptr::null_mut());
        bwrapi_game::callback::invoke();
        assert_eq!(RUNS.load(Ordering::SeqCst), 1);
        unsafe { bwr_close(Box::into_raw(owned)) };
        bwrapi_game::callback::invoke();
        assert_eq!(RUNS.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn the_render_callback_belongs_to_self_sessions() {
    each_layout(|layout| unsafe {
        assert_eq!(bwr_render_callback_set(std::ptr::null_mut(), None, std::ptr::null_mut()), BwrStatus::Invalid);
        let mut session = in_game_session(layout);
        assert_eq!(bwr_render_callback_set(&mut session, Some(recorded_callback), std::ptr::null_mut()), BwrStatus::Unsupported);
    });
}

#[cfg(windows)]
#[test]
fn a_self_session_without_the_frame_hook_refuses_the_render_callback() {
    each_layout(|layout| unsafe {
        let mut owned = self_session(layout);
        let session: *mut BwrSession = &mut owned;
        assert_eq!(bwr_render_callback_set(session, Some(recorded_callback), std::ptr::null_mut()), BwrStatus::Unsupported);
        assert!(!std::ffi::CStr::from_ptr(bwr_last_error(session)).to_bytes().is_empty());
    });
}

#[cfg(windows)]
#[test]
fn closing_a_self_session_ends_its_render_callback() {
    each_layout(|layout| {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static RUNS: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn counted(_user: *mut std::ffi::c_void) {
            RUNS.fetch_add(1, Ordering::SeqCst);
        }

        RUNS.store(0, Ordering::SeqCst);
        let owned = Box::new(self_session(layout));
        let owner = &*owned as *const BwrSession as usize;
        bwrapi_game::callback::set_render(owner, Some(counted), std::ptr::null_mut());
        bwrapi_game::callback::invoke_render();
        assert_eq!(RUNS.load(Ordering::SeqCst), 1);
        unsafe { bwr_close(Box::into_raw(owned)) };
        bwrapi_game::callback::invoke_render();
        assert_eq!(RUNS.load(Ordering::SeqCst), 1);
    });
}

/// What a drawing call of a `bwr_open` session returns on a game without the in-game DLL.
const OUTSIDE: BwrStatus = if cfg!(windows) { BwrStatus::NoDll } else { BwrStatus::Unsupported };

#[test]
fn the_input_text_needs_a_callback_or_a_poll() {
    each_layout(|layout| unsafe {
        let (mut buffer, mut length) = ([0 as c_char; 8], 0u32);
        assert_eq!(bwr_input_text(std::ptr::null_mut(), buffer.as_mut_ptr(), 8, &mut length), BwrStatus::Invalid);
        let mut session = in_game_session(layout);
        assert_eq!(bwr_input_text(&mut session, buffer.as_mut_ptr(), 8, &mut length), BwrStatus::Invalid);
    });
}

#[cfg(windows)]
#[test]
fn the_input_text_needs_its_arguments_and_an_input_callback() {
    each_layout(|layout| unsafe {
        let mut owned = self_session(layout);
        let session: *mut BwrSession = &mut owned;
        let (mut buffer, mut length) = ([0 as c_char; 8], 0u32);
        assert_eq!(bwr_input_text(session, buffer.as_mut_ptr(), 8, std::ptr::null_mut()), BwrStatus::Invalid);
        assert_eq!(bwr_input_text(session, std::ptr::null_mut(), 8, &mut length), BwrStatus::Invalid);
        assert_eq!(bwr_input_text(session, std::ptr::null_mut(), 0, &mut length), BwrStatus::Invalid);
        assert!(std::ffi::CStr::from_ptr(bwr_last_error(session)).to_bytes().starts_with(b"bwr_input_text"));
    });
}

#[cfg(windows)]
#[test]
fn a_self_session_without_the_frame_hook_refuses_the_callback() {
    each_layout(|layout| unsafe {
        let mut owned = self_session(layout);
        let session: *mut BwrSession = &mut owned;
        assert_eq!(bwr_frame_callback_set(session, Some(recorded_callback), std::ptr::null_mut()), BwrStatus::Unsupported);
        assert!(!std::ffi::CStr::from_ptr(bwr_last_error(session)).to_bytes().is_empty());
    });
}

#[test]
fn a_leased_frame_points_at_the_columns_of_its_subscribed_sources_only() {
    let mut frame = Frame::default();
    (frame.sources, frame.game_frame) = (source::PLAYERS | source::UNITS | source::VIEWPORT, 77);
    frame.units.push(UnitRow { id: 5, unit_type: 7, x: 100, ..UnitRow::UNKNOWN });
    frame.units.push(UnitRow { id: 9, unit_type: 37, x: 200, ..UnitRow::UNKNOWN });
    frame.viewport.push(ViewportRow { x: 640, y: 480, ..ViewportRow::UNKNOWN });
    let lease = Box::into_raw(lease(Arc::new(frame), 3, source::UNITS | source::VIEWPORT | source::GAME)).cast::<BwrFrame>();
    unsafe {
        let view = &*lease;
        assert_eq!((view.game_frame, view.sequence, view.sources), (77, 3, source::UNITS | source::VIEWPORT));
        assert!(view.tables[0].is_null());
        let units = view.tables[1];
        assert_eq!(*units, 2);
        let ids = *units.add(1) as *const u64;
        let types = *units.add(2) as *const u16;
        let xs = *units.add(4) as *const i16;
        assert_eq!(std::slice::from_raw_parts(ids, 2), [5, 9]);
        assert_eq!(std::slice::from_raw_parts(types, 2), [7, 37]);
        assert_eq!(std::slice::from_raw_parts(xs, 2), [100, 200]);
        let viewport = view.tables[7];
        assert_eq!(*(*viewport.add(2) as *const i32), 480);
        bwr_release(lease);
    }
}

#[test]
fn a_call_while_another_thread_is_inside_the_session_is_refused_and_leaves_that_call_alone() {
    each_layout(|layout| unsafe {
        let mut session = in_game_session(layout);
        session.caller.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(bwr_subscribe(&mut session, 1), BwrStatus::Busy);
        assert!(!std::ffi::CStr::from_ptr(bwr_last_error(&session)).to_bytes().is_empty());
        assert_eq!(session.caller.load(std::sync::atomic::Ordering::Relaxed), usize::MAX);
        session.caller.store(0, std::sync::atomic::Ordering::Relaxed);
        assert!(!std::ffi::CStr::from_ptr(bwr_last_error(&session)).to_bytes().is_empty());
        assert_eq!(bwr_subscribe(&mut session, 1), BwrStatus::Ok);
        assert!(std::ffi::CStr::from_ptr(bwr_last_error(&session)).to_bytes().is_empty());
        assert_eq!(session.caller.load(std::sync::atomic::Ordering::Relaxed), 0);
    });
}

#[test]
fn threads_that_share_a_session_get_busy_instead_of_a_panic() {
    each_layout(|layout| {
        let session = Box::into_raw(Box::new(in_game_session(layout))) as usize;
        let threads: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(move || {
                    let session = session as *mut BwrSession;
                    let mut refused = 0;
                    for _ in 0..3000 {
                        let mut frame: *const BwrFrame = std::ptr::null();
                        match unsafe { bwr_acquire(session, &mut frame) } {
                            BwrStatus::Ok => unsafe { bwr_release(frame) },
                            BwrStatus::Busy => refused += 1,
                            _ => {}
                        }
                    }
                    refused
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        unsafe { bwr_close(session as *mut BwrSession) };
    });
}

#[test]
fn the_header_lists_every_column() {
    let header = generate::c_header();
    assert!(header.contains("typedef struct BwrUnits {\n    size_t rows;\n    const uint64_t* id;"));
    assert!(header.contains("const BwrOrders* orders;"));
    assert!(generate::csharp().contains("public BwrUnits? Units => _units == null ? null : *_units;"));
    let python = generate::python();
    assert!(python.contains("(\"units\", POINTER(Units)),"));
    let imports = python.lines().find_map(|line| line.strip_prefix("from ctypes import ")).expect("an import line");
    let imported: Vec<&str> = imports.split(", ").collect();
    assert!(python.contains("(\"enter_scale\", c_int8),") && imported.contains(&"c_int8"), "{imports}");
}

#[test]
fn type_numbers_are_named_once_in_every_output() {
    let header = generate::c_header();
    assert!(header.contains("#define BWR_UNIT_TYPE_TERRAN_SCV 7u"));
    assert!(header.contains("#define BWR_UNIT_TYPE_NONE 228u"));
    assert!(header.contains("#define BWR_ORDER_PLACE_BUILDING 30u"));
    let mut names = std::collections::HashSet::new();
    for line in header.lines().filter_map(|line| line.strip_prefix("#define ")) {
        let name = line.split_whitespace().next().unwrap();
        assert!(names.insert(name), "{name} is defined twice");
    }
    let csharp = generate::csharp();
    assert!(csharp.contains("public enum UnitType : ushort\n{"));
    assert!(csharp.contains("    TerranMarine = 0,"));
    assert!(csharp.contains("public enum PlayerType : byte\n{"));
    assert!(generate::python().contains("\nUNIT_TYPE_TERRAN_MARINE = 0\n"));
    assert!(generate::markdown().contains("| `BWR_TECH_TYPE_STIM_PACKS` | 0 |"));
}

#[test]
fn type_numbers_agree_with_the_layout_numbers() {
    use crate::type_numbers::{ORDER, TECH_TYPE, UNIT_TYPE};

    fn number(entries: &[crate::type_numbers::TypeNumber], name: &str) -> u16 {
        entries.iter().find(|entry| entry.0 == name).unwrap_or_else(|| panic!("no {name}")).1
    }
    for (name, layout) in [
        ("TERRAN_SCV", bwrapi_layout::unit_type::SCV),
        ("TERRAN_MEDIC", bwrapi_layout::unit_type::MEDIC),
        ("ZERG_HYDRALISK", bwrapi_layout::unit_type::HYDRALISK),
        ("PROTOSS_DARK_TEMPLAR", bwrapi_layout::unit_type::DARK_TEMPLAR),
        ("TERRAN_SIEGE_TANK_SIEGE_MODE", bwrapi_layout::unit_type::SIEGE_TANK_SIEGE_MODE),
        ("NONE", bwrapi_layout::unit_type::NONE),
    ] {
        assert_eq!(number(UNIT_TYPE, name), layout, "{name}");
    }
    for (name, layout) in [
        ("MOVE", bwrapi_layout::orders::CUNIT_ORDER_MOVE),
        ("ATTACK_MOVE", bwrapi_layout::orders::CUNIT_ORDER_ATTACK_MOVE),
        ("TOWER_ATTACK", bwrapi_layout::orders::CUNIT_ORDER_TOWER_ATTACK),
        ("PLACE_BUILDING", bwrapi_layout::orders::CUNIT_ORDER_PLACE_BUILDING),
    ] {
        assert_eq!(number(ORDER, name), u16::from(layout), "{name}");
    }
    for (name, layout) in [
        ("STIM_PACKS", bwrapi_layout::tech::STIM_PACKS),
        ("YAMATO_GUN", bwrapi_layout::tech::YAMATO_GUN),
        ("MIND_CONTROL", bwrapi_layout::tech::MIND_CONTROL),
        ("NUCLEAR_STRIKE", bwrapi_layout::tech::NUCLEAR_STRIKE),
    ] {
        assert_eq!(u32::from(number(TECH_TYPE, name)), layout, "{name}");
    }
}

#[test]
fn every_link_inside_the_reference_names_a_heading() {
    let page = generate::markdown();
    let anchors: std::collections::HashSet<String> = page
        .lines()
        .filter_map(|line| line.trim_start_matches('#').strip_prefix(' ').filter(|_| line.starts_with('#')))
        .map(|title| {
            title
                .to_lowercase()
                .chars()
                .filter(|character| character.is_alphanumeric() || matches!(character, ' ' | '-' | '_'))
                .map(|character| if character == ' ' { '-' } else { character })
                .collect()
        })
        .collect();
    let mut checked = 0;
    for part in page.split("](#").skip(1) {
        let anchor = &part[..part.find(')').unwrap()];
        assert!(anchors.contains(anchor), "no heading for #{anchor}");
        checked += 1;
    }
    assert!(checked > 100);
}

#[test]
fn shapes_off_their_alignment_are_copied_rather_than_borrowed() {
    let size = std::mem::size_of::<BwrShape>();
    let mut bytes = vec![0u8; size + 8];
    let base = bytes.as_mut_ptr();
    let off = (1..8).find(|off| !(base as usize + off).is_multiple_of(std::mem::align_of::<BwrShape>())).unwrap();
    let shape = BwrShape { kind: 2, x2: 7, ..BwrShape::default() };
    unsafe {
        std::ptr::copy_nonoverlapping((&shape as *const BwrShape).cast::<u8>(), base.add(off), size);
        let read = elements::<BwrShape>(base.add(off), 1, size as u32).unwrap();
        assert!(matches!(read, std::borrow::Cow::Owned(_)));
        assert_eq!((read[0].kind, read[0].x2), (2, 7));
        assert!(matches!(elements::<BwrShape>((&shape as *const BwrShape).cast(), 1, size as u32), Some(std::borrow::Cow::Borrowed(_))));
    }
}

mod lobby_calls {
    use std::ffi::CStr;

    use bwrapi_engine::fake::{each_layout, encode_pointer, in_game, Layout, Shared};
    use bwrapi_engine::Engine;

    use super::{Rig, WITHOUT_DLL};
    use crate::*;

    fn rig(layout: &Layout) -> Rig {
        let engine = Engine::with_memory(Box::new(Shared(in_game(layout, 8)))).unwrap();
        Rig(Box::into_raw(Box::new(BwrSession::new(engine))))
    }

    fn config() -> BwrLobbyConfig {
        BwrLobbyConfig {
            size: std::mem::size_of::<BwrLobbyConfig>() as u32,
            mode: 1,
            game_type: 2,
            race: 6,
            map: c"(2)Python.scx".as_ptr(),
            game: std::ptr::null(),
            password: std::ptr::null(),
            visibility: 0,
            turn_rate: 0,
            game_subtype: 0,
        }
    }

    fn slot(kind: u32, race: u32) -> BwrLobbySlot {
        BwrLobbySlot { size: std::mem::size_of::<BwrLobbySlot>() as u32, kind, race }
    }

    #[test]
    fn a_lobby_the_abi_cannot_set_is_refused_before_it_is_posted() {
        each_layout(|layout| {
            let rig = rig(layout);
            let mut id = 7;
            let mut wrong_size = config();
            wrong_size.size -= 1;
            let mut no_map = config();
            no_map.map = c"".as_ptr();
            let mut wrong_race = config();
            wrong_race.race = 3;
            let mut wrong_mode = config();
            wrong_mode.mode = 0;
            let mut join_with_map = config();
            join_with_map.mode = 3;
            let mut battle_net_join_with_map = config();
            battle_net_join_with_map.mode = 5;
            let mut wrong_visibility = config();
            wrong_visibility.mode = 4;
            wrong_visibility.visibility = 2;
            let mut public_password = config();
            public_password.mode = 4;
            public_password.password = c"p".as_ptr();
            let long_name = "g".repeat(128) + "\0";
            let mut too_long = config();
            too_long.mode = 4;
            too_long.game = long_name.as_ptr().cast();
            let not_utf8 = [0xffu8, 0];
            let mut bad_text = config();
            bad_text.map = not_utf8.as_ptr().cast();
            unsafe {
                assert_eq!(bwr_lobby_create(std::ptr::null_mut(), &config(), &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_create(rig.0, std::ptr::null(), &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_create(rig.0, &config(), std::ptr::null_mut()), BwrStatus::Invalid);
                for bad in [&wrong_size, &no_map, &wrong_race, &wrong_mode, &join_with_map, &battle_net_join_with_map, &wrong_visibility, &bad_text] {
                    assert_eq!(bwr_lobby_create(rig.0, bad, &mut id), BwrStatus::Invalid);
                }
                for decided_by_the_game in [&public_password, &too_long] {
                    assert_eq!(bwr_lobby_create(rig.0, decided_by_the_game, &mut id), WITHOUT_DLL);
                }
                assert_eq!(bwr_lobby_set_slot(rig.0, 12, &slot(6, 1), &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_set_slot(rig.0, 1, &slot(5, 3), &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_set_slot(rig.0, 1, &slot(3, 1), &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_set_slot(rig.0, 1, &slot(99, 1), &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_move(rig.0, 12, 0, &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_move(rig.0, 0, 12, &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_move(rig.0, 3, 3, &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_lobby_move(rig.0, 0, 8, std::ptr::null_mut()), BwrStatus::Invalid);
            }
        });
    }

    #[test]
    fn a_game_without_the_in_game_dll_takes_no_lobby_request() {
        each_layout(|layout| {
            let rig = rig(layout);
            let mut id = 7;
            let mut result = BwrResult { size: std::mem::size_of::<BwrResult>() as u32, ..BwrResult::default() };
            let request = 1u64 << 63 | 1;
            unsafe {
                assert_eq!(bwr_lobby_create(rig.0, &config(), &mut id), WITHOUT_DLL);
                assert_eq!(id, 0);
                assert_eq!(bwr_lobby_set_slot(rig.0, 1, &slot(5, 1), &mut id), WITHOUT_DLL);
                assert_eq!(bwr_lobby_set_slot(rig.0, 1, &slot(6, 1), &mut id), WITHOUT_DLL);
                assert_eq!(bwr_lobby_set_slot(rig.0, 11, &slot(8, 6), &mut id), WITHOUT_DLL);
                assert_eq!(bwr_lobby_set_slot(rig.0, 8, &slot(12, 6), &mut id), WITHOUT_DLL);
                // What the game makes of a well-formed request is the request's result.
                assert_eq!(bwr_lobby_set_slot(rig.0, 7, &slot(12, 6), &mut id), WITHOUT_DLL);
                assert_eq!(bwr_lobby_set_slot(rig.0, 1, &slot(0, 1), &mut id), WITHOUT_DLL);
                assert_eq!(bwr_lobby_set_slot(rig.0, 8, &slot(9, 6), &mut id), WITHOUT_DLL);
                let battle_net_only: [fn(&mut BwrLobbyConfig); 4] =
                    [|c| c.game = c"g".as_ptr(), |c| c.password = c"p".as_ptr(), |c| c.visibility = 1, |c| c.turn_rate = 24];
                for set in battle_net_only {
                    let mut only_battle_net = config();
                    only_battle_net.mode = 2;
                    set(&mut only_battle_net);
                    assert_eq!(bwr_lobby_create(rig.0, &only_battle_net, &mut id), WITHOUT_DLL);
                }
                assert_eq!(bwr_lobby_move(rig.0, 0, 8, &mut id), WITHOUT_DLL);
                assert_eq!(bwr_lobby_start(rig.0, &mut id), WITHOUT_DLL);
                assert_eq!(bwr_lobby_cancel(rig.0, &mut id), WITHOUT_DLL);
                assert_eq!(bwr_result_poll(rig.0, 0, &mut result), BwrStatus::Invalid);
                assert_eq!(bwr_result_poll(rig.0, 1 << 63, &mut result), BwrStatus::Invalid);
                assert_eq!(bwr_result_poll(rig.0, request, &mut result), WITHOUT_DLL);
                assert_eq!(bwr_result_wait(rig.0, request, 0, &mut result), WITHOUT_DLL);
                let mut length = 9;
                assert_eq!(bwr_result_message(rig.0, request, std::ptr::null_mut(), 0, &mut length), WITHOUT_DLL);
                let mut capabilities = 9;
                let status = bwr_capabilities(rig.0, &mut capabilities);
                if cfg!(windows) {
                    assert_eq!((status, capabilities), (BwrStatus::Ok, 0));
                } else {
                    assert_eq!(status, BwrStatus::Unsupported);
                }
            }
        });
    }

    fn main_menu(layout: &Layout) -> (std::sync::Arc<bwrapi_engine::fake::FakeMemory>, Engine) {
        let memory = in_game(layout, 8);
        let engine = Engine::with_memory(Box::new(Shared(memory.clone()))).unwrap();
        let layout = engine.layout();
        memory.put_module(layout.stage.main_state, &4u32.to_le_bytes());
        memory.put_module(layout.stage.loop_running, &[0]);
        memory.put_module(layout.stage.images_loaded, &[1]);
        memory.put_module(layout.stage.session_active, &[0]);
        memory.put_module(layout.scalars.session_network_in_match_offset, &[0]);
        memory.put_module(layout.scenario.is_replay, &[0]);
        (memory, engine)
    }

    fn main_menu_engine(layout: &Layout) -> Engine {
        main_menu(layout).1
    }

    fn lobby_out() -> BwrLobby {
        BwrLobby { size: std::mem::size_of::<BwrLobby>() as u32, state: 9, kind: [9; 12], race: [9; 8], local_slot: 9, reserved: [9; 3] }
    }

    #[test]
    fn the_lobby_reads_the_observer_slots_after_the_player_slots_and_the_local_players_slot() {
        use bwrapi_layout::bwgame::{
            LOBBY_TABLE_BYTES, PLAYER_IDENTITY_ENTRY_STRIDE as STRIDE, PLAYER_IDENTITY_RACE_OFFSET, PLAYER_IDENTITY_TYPE_OFFSET,
        };
        each_layout(|layout| {
            // The key puts the table of an x64 game above 4 GiB, which a 32-bit process cannot address.
            if layout.pointer_bytes > std::mem::size_of::<usize>() {
                return;
            }
            let (memory, engine) = main_menu(layout);
            let table = 0x5000_0000usize;
            let lobby = layout.lobby_races;
            memory.put_module(lobby.live_subtrahend, &encode_pointer(layout, 0));
            let mask = u64::MAX >> (64 - layout.pointer_bytes * 8);
            memory.put_module(lobby.live_pointer, &encode_pointer(layout, ((table as u64 ^ lobby.live_key) & mask) as usize));
            let mut raw = vec![0u8; LOBBY_TABLE_BYTES];
            let mut row = |index: usize, kind: u8, race: u8| {
                raw[index * STRIDE + PLAYER_IDENTITY_TYPE_OFFSET] = kind;
                raw[index * STRIDE + PLAYER_IDENTITY_RACE_OFFSET] = race;
            };
            row(0, 5, 1);
            row(1, 6, 2);
            row(2, 8, 0);
            row(12, 8, 0);
            row(13, 12, 0);
            row(14, 9, 0);
            row(15, 12, 0);
            memory.put(table, &raw);
            let mut cluster = [0u8; bwrapi_layout::bwgame::CURRENT_PLAYER_ID_CLUSTER_BYTES];
            cluster[0x10] = 0x82;
            memory.put_module(layout.scalars.current_player_id_cluster_offset, &cluster);
            let rig = Rig(Box::into_raw(Box::new(BwrSession::new(engine))));
            let read = || {
                let mut lobby = lobby_out();
                assert_eq!(unsafe { bwr_lobby_read(rig.0, &mut lobby) }, BwrStatus::Ok);
                lobby
            };
            let left = read();
            assert_eq!((left.state, left.kind, left.race, left.local_slot), (0, [0; 12], [u8::MAX; 8], u8::MAX));
            let screen = 0x6000_0000usize;
            let mut dialog = vec![0u8; 0x100];
            dialog[layout.dialogs.control_text..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, screen + 0x80));
            dialog[0x80..0x85].copy_from_slice(b"Chat\0");
            memory.put(screen, &dialog);
            memory.put_module(layout.dialogs.first_dialog, &encode_pointer(layout, screen));
            let lobby = read();
            assert_eq!(lobby.kind, [5, 6, 8, 0, 0, 0, 0, 0, 8, 12, 9, 12]);
            assert_eq!(lobby.race, [1, 2, 0, u8::MAX, u8::MAX, u8::MAX, u8::MAX, u8::MAX]);
            assert_eq!((lobby.state, lobby.local_slot, lobby.reserved), (0, 10, [0; 3]));
            memory.patch(table + 13 * STRIDE + PLAYER_IDENTITY_TYPE_OFFSET, &[8]);
            assert_eq!(read().kind[9], 8);
        });
    }

    #[test]
    fn a_network_lobby_reads_its_table_now_and_no_lobby_reads_no_slot() {
        let table = vec![(6, 0); crate::lobby::LOBBY_SLOTS];
        let mut published = [(0, u8::MAX); crate::lobby::LOBBY_SLOTS];
        published[1] = (5, 2);
        assert_eq!(crate::lobby::shown_slots(Some(table.clone()), Some(published)), table);
        assert_eq!(crate::lobby::shown_slots(None, Some(published)), published.to_vec());
        assert!(crate::lobby::shown_slots(None, None).is_empty());
    }

    #[test]
    fn the_stage_and_the_lobby_are_read_from_the_game_memory() {
        each_layout(|layout| {
            let rig = Rig(Box::into_raw(Box::new(BwrSession::new(main_menu_engine(layout)))));
            let mut stage = BwrStage { size: std::mem::size_of::<BwrStage>() as u32, stage: 9, flags: 9, match_id: 9, game_mode: 9 };
            let mut lobby = lobby_out();
            unsafe {
                assert_eq!(bwr_stage(rig.0, &mut stage), BwrStatus::Ok);
                assert_eq!(stage.size as usize, std::mem::size_of::<BwrStage>());
                assert_eq!((stage.stage, stage.flags, stage.game_mode, stage.match_id), (1, 1, 4, u32::MAX));
                assert_eq!(bwr_lobby_read(rig.0, &mut lobby), BwrStatus::Ok);
                assert_eq!((lobby.state, lobby.kind, lobby.race, lobby.local_slot), (0, [0; 12], [u8::MAX; 8], u8::MAX));
                assert_eq!(bwr_stage(rig.0, std::ptr::null_mut()), BwrStatus::Invalid);
                assert_eq!(bwr_stage(std::ptr::null_mut(), std::ptr::null_mut()), BwrStatus::Invalid);
            }
        });
    }

    #[test]
    fn an_output_struct_is_written_up_to_the_callers_size_and_no_further() {
        each_layout(|layout| {
            #[repr(C)]
            struct Wider {
                stage: BwrStage,
                after: [u8; 8],
            }
            let rig = Rig(Box::into_raw(Box::new(BwrSession::new(main_menu_engine(layout)))));
            let small = std::mem::size_of::<BwrStage>() as u32 - 4;
            let mut short = Wider { stage: BwrStage { size: small, stage: 7, flags: 7, match_id: 7, game_mode: 7 }, after: [0xab; 8] };
            let mut wide = Wider {
                stage: BwrStage { size: std::mem::size_of::<Wider>() as u32, stage: 7, flags: 7, match_id: 7, game_mode: 7 },
                after: [0xab; 8],
            };
            unsafe {
                assert_eq!(bwr_stage(rig.0, &mut short.stage), BwrStatus::Invalid);
                assert_eq!((short.stage.size, short.stage.game_mode, short.after), (small, 7, [0xab; 8]));
                assert_eq!(bwr_stage(rig.0, &mut wide.stage), BwrStatus::Ok);
                assert_eq!(wide.stage.size as usize, std::mem::size_of::<BwrStage>());
                assert_eq!(wide.after, [0xab; 8]);
            }
        });
    }

    #[test]
    fn an_input_struct_with_a_larger_size_is_read_up_to_the_fields_this_dll_knows() {
        each_layout(|layout| {
            #[repr(C)]
            struct Wider {
                config: BwrLobbyConfig,
                after: u64,
            }
            let rig = rig(layout);
            let mut id = 7;
            let mut wide = Wider { config: config(), after: u64::MAX };
            wide.config.size = std::mem::size_of::<Wider>() as u32;
            unsafe {
                assert_eq!(bwr_lobby_create(rig.0, &wide.config, &mut id), WITHOUT_DLL);
                wide.config.race = 3;
                assert_eq!(bwr_lobby_create(rig.0, &wide.config, &mut id), BwrStatus::Invalid);
                assert_eq!(std::ffi::CStr::from_ptr(bwr_last_error(rig.0)).to_str(), Ok("BwrLobbyConfig.race is not 0, 1, 2 or 6"));
            }
        });
    }

    fn put_text(region: &mut [u8], at: usize, text: &[u8]) {
        region[at..at + text.len()].copy_from_slice(text);
    }

    fn main_menu_with_button_and_list(layout: &Layout) -> Rig {
        const BASE: usize = 0x30_0000;
        let memory = in_game(layout, 8);
        let engine = Engine::with_memory(Box::new(Shared(memory.clone()))).unwrap();
        let dialogs = engine.layout().dialogs;
        let mut region = vec![0u8; 0x1000];
        let mut pointer = |at: usize, target: usize| region[at..at + layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, target));
        pointer(dialogs.control_text, BASE + 0x800);
        pointer(dialogs.dialog_first_control, BASE + 0x200);
        pointer(0x200 + dialogs.control_next, BASE + 0x400);
        pointer(0x200 + dialogs.control_text, BASE + 0x820);
        pointer(0x400 + dialogs.list_entry_strings, BASE + 0x600);
        pointer(0x600, BASE + 0x840);
        pointer(0x600 + layout.pointer_bytes, BASE + 0x860);
        let mut word = |at: usize, value: u16| region[at..at + 2].copy_from_slice(&value.to_le_bytes());
        word(0x200 + dialogs.control_id, 3);
        word(0x200 + dialogs.control_type, 14);
        word(0x400 + dialogs.control_id, 5);
        word(0x400 + dialogs.control_type, 12);
        for (base, area) in [(0, [100i16, 50, 739, 529]), (0x200, [10, 20, 110, 60]), (0x400, [-5, 70, 300, 200])] {
            for (index, edge) in area.into_iter().enumerate() {
                word(base + dialogs.control_area + 2 * index, edge as u16);
            }
        }
        region[0x200 + dialogs.control_flags] = 2;
        region[0x400 + dialogs.list_entries] = 2;
        region[0x400 + dialogs.list_selected] = 1;
        put_text(&mut region, 0x800, b"MainMenu");
        put_text(&mut region, 0x820, b"Single");
        put_text(&mut region, 0x840, b"Alpha");
        put_text(&mut region, 0x860, b"Beta");
        memory.put(BASE, &region);
        memory.put_module(dialogs.first_dialog, &encode_pointer(layout, BASE));
        Rig(Box::into_raw(Box::new(BwrSession::new(engine))))
    }

    #[test]
    fn the_open_screens_are_listed_with_their_controls() {
        each_layout(|layout| {
            let rig = main_menu_with_button_and_list(layout);
            let mut count = 99;
            let mut rows: [std::mem::MaybeUninit<BwrMenuControl>; 3] = [const { std::mem::MaybeUninit::zeroed() }; 3];
            let text = |row: &BwrMenuControl| {
                let text = unsafe { CStr::from_ptr(row.text.cast()) }.to_str().unwrap().to_owned();
                assert_eq!(text.len(), row.text_bytes as usize);
                text
            };
            unsafe {
                let row = std::mem::size_of::<BwrMenuControl>() as u32;
                assert_eq!(bwr_menu_read(rig.0, std::ptr::null_mut(), 0, 0, &mut count), BwrStatus::Ok);
                assert_eq!(count, 3);
                assert_eq!(bwr_menu_read(rig.0, std::ptr::null_mut(), 1, row, &mut count), BwrStatus::Invalid);
                assert_eq!(bwr_menu_read(rig.0, rows.as_mut_ptr().cast(), 2, row - 1, &mut count), BwrStatus::Invalid);
                assert_eq!(bwr_menu_read(rig.0, rows.as_mut_ptr().cast(), 2, row, &mut count), BwrStatus::Ok);
                assert_eq!(count, 3);
                assert_eq!(bwr_menu_read(rig.0, rows.as_mut_ptr().cast(), 3, row, &mut count), BwrStatus::Ok);
                let rows = rows.map(|row| row.assume_init());
                assert_eq!((rows[0].flags, rows[0].screen_row, text(&rows[0])), (1, 0, "MainMenu".to_owned()));
                assert_eq!((rows[1].flags, rows[1].id, rows[1].entries), (2, 3, 0));
                assert_eq!((rows[1].screen_row, text(&rows[1])), (0, "Single".to_owned()));
                assert_eq!((rows[2].flags, rows[2].id, rows[2].entries, rows[2].selected), (0, 5, 2, 1));
                let places = rows.map(|row| ([row.left, row.top, row.right, row.bottom], row.kind));
                assert_eq!(places, [([100, 50, 740, 530], 0), ([110, 70, 211, 111], 14), ([95, 120, 401, 251], 12)]);
            }
        });
    }

    #[test]
    fn rows_of_a_larger_caller_struct_step_by_its_size_and_end_in_zeros() {
        each_layout(|layout| {
            #[repr(C)]
            struct Wider {
                row: BwrMenuControl,
                after: [u8; 8],
            }
            let rig = main_menu_with_button_and_list(layout);
            let mut count = 0;
            let mut rows: [std::mem::MaybeUninit<Wider>; 3] = [const { std::mem::MaybeUninit::zeroed() }; 3];
            for row in &mut rows {
                unsafe { row.assume_init_mut().after = [0xab; 8] };
            }
            unsafe {
                let size = std::mem::size_of::<Wider>() as u32;
                assert_eq!(bwr_menu_read(rig.0, rows.as_mut_ptr().cast(), 3, size, &mut count), BwrStatus::Ok);
                let rows = rows.map(|row| row.assume_init());
                assert_eq!([rows[0].row.flags, rows[1].row.id as u32, rows[2].row.entries], [1, 3, 2]);
                assert!(rows.iter().all(|row| row.after == [0; 8]));
            }
        });
    }

    #[test]
    fn an_entry_is_read_by_screen_control_and_index() {
        each_layout(|layout| {
            let rig = main_menu_with_button_and_list(layout);
            let mut out = [1 as c_char; 8];
            let mut short = [1 as c_char; 3];
            let mut length = 99;
            unsafe {
                assert_eq!(bwr_menu_entry(rig.0, c"mainmenu".as_ptr(), 5, 1, out.as_mut_ptr(), 8, &mut length), BwrStatus::Ok);
                assert_eq!(std::ffi::CStr::from_ptr(out.as_ptr()).to_bytes(), b"Beta");
                assert_eq!(length, 4);
                assert_eq!(bwr_menu_entry(rig.0, c"MainMenu".as_ptr(), 5, 0, short.as_mut_ptr(), 3, &mut length), BwrStatus::Ok);
                assert_eq!(std::ffi::CStr::from_ptr(short.as_ptr()).to_bytes(), b"Al");
                assert_eq!(length, 5);
                assert_eq!(bwr_menu_entry(rig.0, c"MainMenu".as_ptr(), 5, 0, std::ptr::null_mut(), 0, &mut length), BwrStatus::Ok);
                assert_eq!(length, 5);
                assert_eq!(bwr_menu_entry(rig.0, c"MainMenu".as_ptr(), 5, 0, std::ptr::null_mut(), 3, &mut length), BwrStatus::Invalid);
                for (screen, id, index) in [(c"Other", 5, 0), (c"MainMenu", 9, 0), (c"MainMenu", 3, 0), (c"MainMenu", 5, 2)] {
                    assert_eq!(bwr_menu_entry(rig.0, screen.as_ptr(), id, index, out.as_mut_ptr(), 8, &mut length), BwrStatus::Failed);
                }
            }
        });
    }

    #[test]
    fn a_menu_request_needs_the_in_game_dll_and_a_screen_name() {
        each_layout(|layout| {
            let rig = main_menu_with_button_and_list(layout);
            let mut id = 7;
            unsafe {
                assert_eq!(bwr_menu_press(rig.0, c"MainMenu".as_ptr(), 3, &mut id), WITHOUT_DLL);
                assert_eq!(bwr_menu_select(rig.0, c"MainMenu".as_ptr(), 5, 1, &mut id), WITHOUT_DLL);
                assert_eq!(bwr_menu_press(rig.0, c"".as_ptr(), 3, &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_menu_press(rig.0, std::ptr::null(), 3, &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_menu_press(rig.0, c"MainMenu".as_ptr(), 32768, &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_menu_select(rig.0, c"MainMenu".as_ptr(), -32769, 1, &mut id), BwrStatus::Invalid);
                assert_eq!(bwr_menu_select(rig.0, c"MainMenu".as_ptr(), 5, 1, std::ptr::null_mut()), BwrStatus::Invalid);
            }
        });
    }

    #[test]
    fn panel_calls_take_a_panel_name() {
        each_layout(|layout| {
            let rig = main_menu_with_button_and_list(layout);
            let mut length = 9;
            unsafe {
                for name in [c"".as_ptr(), c"Game/Create".as_ptr(), c"Game Create".as_ptr(), std::ptr::null()] {
                    assert_eq!(bwr_panel_open(rig.0, name), BwrStatus::Invalid);
                    assert_eq!(bwr_panel_send(rig.0, name, c"StartGame".as_ptr(), std::ptr::null()), BwrStatus::Invalid);
                    assert_eq!(bwr_panel_next(rig.0, name, std::ptr::null_mut(), 0, &mut length, 0), BwrStatus::Invalid);
                    assert_eq!(bwr_panel_close(rig.0, name), BwrStatus::Invalid);
                }
                let panel = c"GameCreatePanel".as_ptr();
                assert_eq!(bwr_panel_send(rig.0, panel, c"".as_ptr(), std::ptr::null()), BwrStatus::Invalid);
                assert_eq!(bwr_panel_next(rig.0, panel, std::ptr::null_mut(), 4, &mut length, 0), BwrStatus::Invalid);
                assert_eq!(bwr_panel_next(rig.0, panel, std::ptr::null_mut(), 0, std::ptr::null_mut(), 0), BwrStatus::Invalid);
                assert_eq!(bwr_panel_close(rig.0, panel), BwrStatus::Ok);
            }
        });
    }

    #[cfg(windows)]
    #[test]
    fn a_panel_the_session_never_opened_fails_to_send_and_to_read() {
        each_layout(|layout| {
            let rig = main_menu_with_button_and_list(layout);
            let mut length = 9;
            unsafe {
                let panel = c"GameCreatePanel".as_ptr();
                assert_eq!(bwr_panel_send(rig.0, panel, c"StartGame".as_ptr(), std::ptr::null()), BwrStatus::Failed);
                assert_eq!(bwr_panel_next(rig.0, panel, std::ptr::null_mut(), 0, &mut length, 0), BwrStatus::Failed);
            }
        });
    }

    fn start_options(executable: *const c_char) -> BwrStartOptions {
        BwrStartOptions {
            size: std::mem::size_of::<BwrStartOptions>() as u32,
            flags: 0,
            executable,
            arguments: std::ptr::null(),
            directory: std::ptr::null(),
            bwrapi: std::ptr::null(),
            environment: std::ptr::null(),
        }
    }

    #[test]
    fn a_game_started_without_arguments_gets_the_launch_argument_and_a_given_string_stays_as_it_is() {
        assert_eq!(command_line_arguments(None), "-launch");
        assert_eq!(command_line_arguments(Some("")), "");
        assert_eq!(command_line_arguments(Some("-launch nosound")), "-launch nosound");
    }

    #[test]
    fn starting_a_game_needs_an_executable_that_exists_and_a_well_formed_environment() {
        let mut pid = 5;
        let missing = c"C:\\bwrapi-no-such-folder\\StarCraft.exe";
        unsafe {
            assert_eq!(bwr_start(std::ptr::null(), &mut pid), BwrStatus::Invalid);
            assert_eq!(bwr_start(&start_options(std::ptr::null()), &mut pid), BwrStatus::Invalid);
            let mut short = start_options(missing.as_ptr());
            short.size -= 1;
            assert_eq!(bwr_start(&short, &mut pid), BwrStatus::Invalid);
            for block in [&b"NAME\0\0"[..], b"=value\0\0", b"A=1\0\xff=2\0\0"] {
                let mut bad = start_options(missing.as_ptr());
                bad.environment = block.as_ptr().cast();
                assert_eq!(bwr_start(&bad, &mut pid), BwrStatus::Invalid);
            }
            let mut options = start_options(missing.as_ptr());
            options.flags = START_OTHER_INSTANCES;
            let block = b"BWAPI_CONFIG_AUTO_MENU__AUTO_MENU=OFF\0EMPTY=\0\0";
            options.environment = block.as_ptr().cast();
            assert_eq!(bwr_start(&options, &mut pid), if cfg!(windows) { BwrStatus::Failed } else { BwrStatus::Unsupported });
            assert_eq!(pid, 0);
            assert!(!std::ffi::CStr::from_ptr(bwr_last_error(std::ptr::null())).to_bytes().is_empty());
        }
    }
}

mod submit {
    use bwrapi_engine::fake::{each_layout, in_game, Layout, Shared};
    use bwrapi_engine::Engine;

    use super::{Rig, WITHOUT_DLL};
    use crate::*;

    fn rig(layout: &Layout) -> Rig {
        let mut engine = Engine::with_memory(Box::new(Shared(in_game(layout, 8)))).unwrap();
        engine.acquire().unwrap();
        Rig(Box::into_raw(Box::new(BwrSession::new(engine))))
    }

    use crate::command::{COMMAND_KINDS, GAME_COMMAND_KINDS};

    fn command(units: &[u64]) -> BwrCommand {
        BwrCommand {
            kind: named!(COMMAND_KINDS, "MOVE"),
            flags: 1,
            type_id: 0,
            slot: 0,
            x: 320,
            y: 64,
            target: 0,
            units: units.as_ptr(),
            text: std::ptr::null(),
            unit_count: units.len() as u32,
            width: 0,
            height: 0,
            reserved: 0,
            shades: 0,
        }
    }

    const SIZE: u32 = std::mem::size_of::<BwrCommand>() as u32;

    #[test]
    fn malformed_calls_are_invalid() {
        each_layout(|layout| {
            let rig = rig(layout);
            let units = [1u64];
            let mut ids = [0u64; 2];
            let good = command(&units);
            let mut null_units = command(&units);
            null_units.units = std::ptr::null();
            unsafe {
                assert_eq!(bwr_submit(std::ptr::null_mut(), &good, 1, SIZE, ids.as_mut_ptr()), BwrStatus::Invalid);
                assert_eq!(bwr_submit(rig.0, std::ptr::null(), 1, SIZE, ids.as_mut_ptr()), BwrStatus::Invalid);
                assert_eq!(bwr_submit(rig.0, &good, 0, SIZE, ids.as_mut_ptr()), BwrStatus::Invalid);
                assert_eq!(bwr_submit(rig.0, &good, 1, SIZE, std::ptr::null_mut()), BwrStatus::Invalid);
                assert_eq!(bwr_submit(rig.0, &good, 1, SIZE - 1, ids.as_mut_ptr()), BwrStatus::Invalid);
                let batch = [null_units, command(&units)];
                assert_eq!(bwr_submit(rig.0, batch.as_ptr(), 2, SIZE, ids.as_mut_ptr()), BwrStatus::Invalid);
                assert_eq!(bwr_submit(rig.0, &good, u32::MAX, 0, ids.as_mut_ptr()), BwrStatus::Invalid);
                for (refused, why) in [
                    (BwrCommand { kind: 0, ..good }, "kind"),
                    (BwrCommand { kind: 99, ..good }, "kind"),
                    (BwrCommand { flags: 8, ..good }, "flags"),
                    (BwrCommand { reserved: 1, ..good }, "reserved"),
                ] {
                    assert_eq!(bwr_submit(rig.0, &refused, 1, SIZE, ids.as_mut_ptr()), BwrStatus::Invalid, "{why}");
                    assert!(std::ffi::CStr::from_ptr(bwr_last_error(rig.0)).to_string_lossy().starts_with(why));
                }
                let mut out = BwrResult { size: std::mem::size_of::<BwrResult>() as u32, ..BwrResult::default() };
                assert_eq!(bwr_result_poll(rig.0, 1, std::ptr::null_mut()), BwrStatus::Invalid);
                assert_eq!(bwr_result_poll(std::ptr::null_mut(), 1, &mut out), BwrStatus::Invalid);
                let mut length = 0;
                assert_eq!(bwr_result_message(rig.0, 1, std::ptr::null_mut(), 0, std::ptr::null_mut()), BwrStatus::Invalid);
                assert_eq!(bwr_result_message(rig.0, 1, std::ptr::null_mut(), 4, &mut length), BwrStatus::Invalid);
            }
            assert_eq!(ids, [0, 0]);
        });
    }

    #[test]
    fn commands_step_by_the_size_given_and_fields_their_kind_does_not_read_are_ignored() {
        each_layout(|layout| {
            #[repr(C)]
            struct Wider {
                command: BwrCommand,
                after: [u64; 3],
            }
            let rig = rig(layout);
            let units = [1u64];
            let mut ids = [0u64; 2];
            let wider = |command: BwrCommand| Wider { command, after: [0; 3] };
            let size = std::mem::size_of::<Wider>() as u32;
            let mut batch = [wider(command(&units)), wider(command(&units))];
            batch[1].command.text = c"ignored by a unit kind".as_ptr();
            batch[1].command.flags = 7;
            let pause =
                BwrCommand { kind: named!(GAME_COMMAND_KINDS, "PAUSE"), units: std::ptr::null(), unit_count: 5, target: 9, ..command(&units) };
            unsafe {
                assert_eq!(bwr_submit(rig.0, &batch[0].command, 2, size, ids.as_mut_ptr()), WITHOUT_DLL);
                assert_eq!(bwr_submit(rig.0, &pause, 1, SIZE, ids.as_mut_ptr()), WITHOUT_DLL);
                batch[1].command.units = std::ptr::null();
                assert_eq!(bwr_submit(rig.0, &batch[0].command, 2, size, ids.as_mut_ptr()), BwrStatus::Invalid);
                assert_eq!(
                    std::ffi::CStr::from_ptr(bwr_last_error(rig.0)).to_str(),
                    Ok("a command of a kind that names units has unit_count above 0 and NULL units")
                );
            }
        });
    }

    #[test]
    fn every_failure_leaves_the_message_of_its_own_call() {
        each_layout(|layout| {
            let rig = rig(layout);
            let units = [1u64];
            let good = command(&units);
            let mut ids = [0u64; 1];
            let last = |session: *const BwrSession| unsafe { std::ffi::CStr::from_ptr(bwr_last_error(session)).to_string_lossy().into_owned() };
            unsafe {
                let mut null_units = command(&units);
                null_units.units = std::ptr::null();
                assert_eq!(bwr_submit(rig.0, &null_units, 1, SIZE, ids.as_mut_ptr()), BwrStatus::Invalid);
                let invalid = last(rig.0);
                assert_eq!(bwr_submit(rig.0, &good, 1, SIZE, ids.as_mut_ptr()), WITHOUT_DLL);
                assert!(!last(rig.0).is_empty() && last(rig.0) != invalid);
                assert_eq!(bwr_subscribe(rig.0, 0), BwrStatus::Ok);
                assert_eq!(last(rig.0), "");
                assert_eq!(bwr_subscribe(std::ptr::null_mut(), 0), BwrStatus::Invalid);
                assert_eq!(last(std::ptr::null()), "session is NULL");
                assert_eq!(bwr_open(1, std::ptr::null_mut()), BwrStatus::Invalid);
                assert_eq!(last(std::ptr::null()), "out is NULL");
                assert_eq!(bwr_inject(1, std::ptr::null(), c"Hook".as_ptr()), BwrStatus::Invalid);
                assert!(last(std::ptr::null()).contains("module"));
            }
        });
    }

    #[test]
    fn an_order_without_units_and_a_group_kind_convert_with_no_units() {
        use bwrapi_engine::command::{acts_on_selection, check, command_kind};
        let order = BwrCommand { units: std::ptr::null(), unit_count: 0, ..command(&[]) };
        let converted = unsafe { crate::command::convert(&order) }.unwrap();
        assert!(converted.units.is_empty() && acts_on_selection(&converted));
        let recall = BwrCommand { kind: command_kind::GROUP_SELECT, slot: 17, ..order };
        let converted = unsafe { crate::command::convert(&recall) }.unwrap();
        assert_eq!((converted.slot, check(&converted)), (17, Ok(())));
        assert!(!acts_on_selection(&converted));
    }

    #[test]
    fn a_game_without_the_in_game_dll_refuses_commands() {
        each_layout(|layout| {
            let rig = rig(layout);
            let units = [1u64];
            let good = command(&units);
            let mut ids = [0u64; 1];
            let mut out = BwrResult { size: std::mem::size_of::<BwrResult>() as u32, ..BwrResult::default() };
            unsafe {
                assert_eq!(bwr_submit(rig.0, &good, 1, SIZE, ids.as_mut_ptr()), WITHOUT_DLL);
                assert_eq!(bwr_result_poll(rig.0, 1, &mut out), WITHOUT_DLL);
                assert_eq!(bwr_result_wait(rig.0, 1, 0, &mut out), WITHOUT_DLL);
            }
        });
    }
}

#[test]
fn text_is_cut_at_a_character_boundary() {
    let mut chat = [0xffu8; 8];
    copy_text(&mut chat, "ab\u{ac00}\u{ac01}".as_bytes());
    assert_eq!(&chat, b"ab\xea\xb0\x80\0\0\0");
    copy_text(&mut chat, b"short");
    assert_eq!(&chat, b"short\0\0\0");
    copy_text(&mut chat, "\u{ac00}\u{ac00}\u{ac00}".as_bytes());
    assert_eq!(std::str::from_utf8(&chat[..6]), Ok("\u{ac00}\u{ac00}"));
    assert_eq!(&chat[6..], [0, 0]);
    assert_eq!(utf8_prefix(&[0x80, 0x80], 1), b"");

    let mut buffer = [0x55 as c_char; 6];
    let mut length = 0;
    unsafe { write_text("ab\u{ac00}\u{ac01}", buffer.as_mut_ptr(), 6, &mut length) };
    assert_eq!(length, 8);
    assert_eq!(buffer.map(|byte| byte as u8), [b'a', b'b', 0xea, 0xb0, 0x80, 0]);
    unsafe { write_text("ab\u{ac00}\u{ac01}", buffer.as_mut_ptr(), 5, &mut length) };
    assert_eq!(buffer.map(|byte| byte as u8)[..3], [b'a', b'b', 0]);
}

mod session_calls {
    use std::sync::Arc;

    use bwrapi_engine::fake::each_layout;
    use bwrapi_engine::tables::source;

    use super::{in_game_session, self_session, WITHOUT_DLL};
    use crate::*;

    fn message(session: *const BwrSession) -> String {
        unsafe { std::ffi::CStr::from_ptr(bwr_last_error(session)).to_string_lossy().into_owned() }
    }

    #[test]
    fn a_step_waits_for_a_newer_frame_than_the_one_acquired() {
        each_layout(|layout| unsafe {
            assert_eq!(bwr_step(std::ptr::null_mut(), 0), BwrStatus::Invalid);
            let mut session = in_game_session(layout);
            assert_eq!(bwr_step(&mut session, 0), BwrStatus::Ok);
            session.engine.acquire().unwrap();
            assert_eq!(bwr_step(&mut session, 1), BwrStatus::Timeout);
        });
    }

    #[test]
    fn a_session_that_reads_the_game_itself_has_no_last_frame_while_its_match_runs() {
        each_layout(|layout| unsafe {
            let mut frame = std::ptr::null();
            assert_eq!(bwr_acquire_last(std::ptr::null_mut(), &mut frame), BwrStatus::Invalid);
            let mut session = in_game_session(layout);
            assert_eq!(bwr_acquire_last(&mut session, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_acquire_last(&mut session, &mut frame), BwrStatus::NotInGame);
            assert!(frame.is_null() && !message(&session).is_empty());
            let mut acquired = std::ptr::null();
            assert_eq!(bwr_acquire(&mut session, &mut acquired), BwrStatus::Ok);
            bwr_release(acquired);
            assert_eq!(bwr_acquire_last(&mut session, &mut frame), BwrStatus::NotInGame, "the match runs on");
            assert!(frame.is_null());
            let mut own = self_session(layout);
            assert_eq!(bwr_acquire_last(&mut own, &mut frame), BwrStatus::NotInGame);
        });
    }

    #[test]
    fn a_dat_read_refuses_what_is_not_a_dat_table_and_reads_nothing_of_a_missing_install() {
        unsafe {
            let mut frame = std::ptr::null();
            let nowhere = CString::new("C:/no/such/install/StarCraft.exe").unwrap();
            assert_eq!(bwr_dat_read(nowhere.as_ptr(), source::DAT_TECH, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_dat_read(nowhere.as_ptr(), source::DAT_TECH | source::UNITS, &mut frame), BwrStatus::Invalid);
            assert!(frame.is_null());
            let not_utf8 = CString::new(vec![0xff, 0xfe]).unwrap();
            assert_eq!(bwr_dat_read(not_utf8.as_ptr(), source::DAT_TECH, &mut frame), BwrStatus::Invalid);
            let expected = if cfg!(windows) { BwrStatus::Failed } else { BwrStatus::Unsupported };
            assert_eq!(bwr_dat_read(nowhere.as_ptr(), source::DAT_TECH, &mut frame), expected);
            assert!(frame.is_null());
            bwr_release(frame);
        }
    }

    #[test]
    fn an_unknown_source_bit_reads_nothing() {
        each_layout(|layout| unsafe {
            let mut session = in_game_session(layout);
            assert_eq!(bwr_subscribe(&mut session, source::UNITS | 1 << 63), BwrStatus::Ok);
            let mut frame = std::ptr::null();
            assert_eq!(bwr_acquire(&mut session, &mut frame), BwrStatus::Ok);
            assert_eq!((*frame).sources, source::UNITS);
            bwr_release(frame);
        });
    }

    #[test]
    fn applying_the_configuration_is_a_request_of_the_in_game_dll() {
        each_layout(|layout| unsafe {
            let mut id = 7;
            assert_eq!(bwr_config_apply(std::ptr::null_mut(), &mut id), BwrStatus::Invalid);
            let mut session = in_game_session(layout);
            assert_eq!(bwr_config_apply(&mut session, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_config_apply(&mut session, &mut id), WITHOUT_DLL);
            assert_eq!(id, 0);
            assert!(!message(&session).is_empty());
            let mut own = self_session(layout);
            assert_eq!(bwr_config_apply(&mut own, &mut id), WITHOUT_DLL);
        });
    }

    #[test]
    fn a_key_and_a_mouse_event_need_a_known_action_and_a_game_window() {
        each_layout(|layout| unsafe {
            assert_eq!(bwr_key(std::ptr::null_mut(), 0x41, 1), BwrStatus::Invalid);
            assert_eq!(bwr_mouse(std::ptr::null_mut(), 0, 0, 1), BwrStatus::Invalid);
            let mut session = in_game_session(layout);
            for action in [0, 5, 0x100, 0x800] {
                assert_eq!(bwr_key(&mut session, 0x41, action), BwrStatus::Invalid, "key action {action:#x}");
            }
            for action in [0, 8, 0x100, 0x800] {
                assert_eq!(bwr_mouse(&mut session, 1, 1, action), BwrStatus::Invalid, "mouse action {action:#x}");
            }
            let no_window = if cfg!(windows) { BwrStatus::Failed } else { BwrStatus::Unsupported };
            assert_eq!(bwr_key(&mut session, 0x41, 1), no_window);
            assert!(!message(&session).is_empty());
            assert_eq!(bwr_key(&mut session, 0x41, 1 | 0x100), WITHOUT_DLL);
            assert_eq!(bwr_mouse(&mut session, 1, 1, 1), WITHOUT_DLL);
        });
    }

    #[test]
    fn chat_calls_check_their_arguments_and_a_session_that_captures_nothing_takes_no_line() {
        each_layout(|layout| unsafe {
            let size = std::mem::size_of::<BwrChat>() as u32;
            let mut line = BwrChat { size, kind: 9, player: 9 };
            let mut text = [1 as c_char; 8];
            let mut length = 9;
            assert_eq!(bwr_chat_capture(std::ptr::null_mut(), 1), BwrStatus::Invalid);
            assert_eq!(bwr_chat_next(std::ptr::null_mut(), &mut line, text.as_mut_ptr(), 8, &mut length), BwrStatus::Invalid);
            let mut other = in_game_session(layout);
            assert_eq!(bwr_chat_capture(&mut other, 2), BwrStatus::Invalid);
            assert_ne!(bwr_chat_capture(&mut other, 1), BwrStatus::Ok, "no game takes the capture");
            assert_eq!(bwr_chat_next(&mut other, &mut line, text.as_mut_ptr(), 8, &mut length), BwrStatus::Ok);
            assert_eq!((line.kind, line.player, length), (0, u32::MAX, 0));

            let mut own = self_session(layout);
            assert_eq!(bwr_chat_next(&mut own, std::ptr::null_mut(), text.as_mut_ptr(), 8, &mut length), BwrStatus::Invalid);
            assert_eq!(bwr_chat_next(&mut own, &mut line, std::ptr::null_mut(), 8, &mut length), BwrStatus::Invalid);
            assert_eq!(bwr_chat_capture(&mut own, 1), BwrStatus::Unsupported);
            assert_eq!(bwr_chat_next(&mut own, &mut line, text.as_mut_ptr(), 8, &mut length), BwrStatus::Ok);
            assert_eq!((line.size, line.kind, line.player, length), (size, 0, u32::MAX, 0));
            assert_eq!(text[0], 0);
        });
    }

    #[test]
    fn a_chat_line_that_does_not_fit_stays_the_next_line() {
        each_layout(|layout| unsafe {
            let mut own = self_session(layout);
            own.chat = Some((2, 3, b"gg wp".to_vec()));
            let mut line = BwrChat { size: std::mem::size_of::<BwrChat>() as u32, kind: 0, player: 0 };
            let mut text = [0x55 as c_char; 8];
            let mut length = 0;
            assert_eq!(bwr_chat_next(&mut own, &mut line, std::ptr::null_mut(), 0, &mut length), BwrStatus::Ok);
            assert_eq!((line.kind, line.player, length), (2, 3, 5));
            assert_eq!(bwr_chat_next(&mut own, &mut line, text.as_mut_ptr(), 5, &mut length), BwrStatus::Ok);
            assert_eq!((length, text[0]), (5, 0x55));
            assert_eq!(bwr_chat_next(&mut own, &mut line, text.as_mut_ptr(), 8, &mut length), BwrStatus::Ok);
            assert_eq!(std::ffi::CStr::from_ptr(text.as_ptr()).to_bytes(), b"gg wp");
            assert!(own.chat.is_none());
        });
    }

    #[test]
    fn the_replay_stream_needs_its_outputs_and_a_capacity_for_one_frame() {
        each_layout(|layout| unsafe {
            let mut session = in_game_session(layout);
            let mut buffer = [0u8; 1024];
            let (mut written, mut next) = (7u32, 7u64);
            let read = |session: *mut BwrSession, buffer: *mut u8, capacity: u32, written: *mut u32, next: *mut u64| {
                bwr_replay_commands(session, 0, buffer, capacity, written, next)
            };
            assert_eq!(read(std::ptr::null_mut(), buffer.as_mut_ptr(), 1024, &mut written, &mut next), BwrStatus::Invalid);
            assert_eq!(read(&mut session, std::ptr::null_mut(), 1024, &mut written, &mut next), BwrStatus::Invalid);
            assert_eq!(read(&mut session, buffer.as_mut_ptr(), 1023, &mut written, &mut next), BwrStatus::Invalid);
            assert_eq!(read(&mut session, buffer.as_mut_ptr(), 1024, std::ptr::null_mut(), &mut next), BwrStatus::Invalid);
            assert_eq!(read(&mut session, buffer.as_mut_ptr(), 1024, &mut written, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!((written, next), (7, 7));
        });
    }

    #[test]
    fn drawing_checks_its_list_and_reaches_the_game_from_outside_through_its_dll() {
        each_layout(|layout| unsafe {
            let mut list: BwrDrawList = std::mem::zeroed();
            list.size = std::mem::size_of::<BwrDrawList>() as u32;
            assert_eq!(bwr_draw(std::ptr::null_mut(), &list), BwrStatus::Invalid);
            let mut other = in_game_session(layout);
            assert_eq!(bwr_draw(&mut other, &list), super::OUTSIDE);

            let mut own = self_session(layout);
            let whole_list = std::mem::size_of::<BwrDrawList>() as u32;
            list.size = whole_list - 1;
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Invalid);
            list.size = whole_list;
            list.colors = 2;
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Invalid);
            list.colors = 0;
            list.resolution = 2;
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Invalid);
            (list.resolution, list.reserved) = (0, 1);
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Invalid);
            (list.reserved, list.resolution) = (0, 1);
            let shapes = [BwrShape { kind: 2, coordinates: 1, x2: 4, y2: 4, ..BwrShape::default() }];
            let whole_shape = std::mem::size_of::<BwrShape>() as u32;
            (list.shapes, list.count, list.shape_size) = (shapes.as_ptr(), 1, whole_shape - 1);
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Invalid);
            list.shape_size = whole_shape;
            list.shapes = std::ptr::null();
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Invalid);
            list.shapes = shapes.as_ptr();
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Unsupported);
            assert_eq!(bwr_draw(&mut own, std::ptr::null()), BwrStatus::Unsupported);
        });
    }

    #[test]
    fn a_list_with_a_value_no_constant_names_is_refused_naming_the_shape_and_its_column() {
        each_layout(|layout| unsafe {
            let mut own = self_session(layout);
            let good = BwrShape { kind: 2, coordinates: 1, x2: 4, y2: 4, ..BwrShape::default() };
            let refused = |shape: BwrShape, column: &str| {
                let shapes = [good, shape];
                let mut list: BwrDrawList = std::mem::zeroed();
                (list.size, list.shapes, list.count, list.shape_size) =
                    (std::mem::size_of::<BwrDrawList>() as u32, shapes.as_ptr(), 2, std::mem::size_of::<BwrShape>() as u32);
                let mut session = self_session(layout);
                assert_eq!(bwr_draw(&mut session, &list), BwrStatus::Invalid, "{column}");
                let message = std::ffi::CStr::from_ptr(bwr_last_error(&session)).to_string_lossy().into_owned();
                assert!(message.contains(&format!("shapes[1].{column}")), "{message}");
            };
            refused(BwrShape { kind: 0, ..good }, "kind");
            refused(BwrShape { kind: 12, ..good }, "kind");
            refused(BwrShape { coordinates: 0, ..good }, "coordinates");
            refused(BwrShape { coordinates: 5, ..good }, "coordinates");
            refused(BwrShape { solid: 2, ..good }, "solid");
            refused(BwrShape { text_size: 4, ..good }, "text_size");
            refused(BwrShape { rotation: f32::NAN, ..good }, "rotation");
            refused(BwrShape { angle: f32::INFINITY, ..good }, "angle");
            refused(BwrShape { arc_start: f32::NAN, ..good }, "arc_start");
            refused(BwrShape { arc_sweep: f32::NEG_INFINITY, ..good }, "arc_sweep");
            refused(BwrShape { align: 3, ..good }, "align");
            refused(BwrShape { valign: 4, ..good }, "valign");
            refused(BwrShape { ease: 5, ..good }, "ease");
            refused(BwrShape { wave: 4, ..good }, "wave");
            refused(BwrShape { enter_scale: -101, ..good }, "enter_scale");
            refused(BwrShape { pulse_scale: -128, ..good }, "pulse_scale");
            refused(BwrShape { spin: f32::NAN, ..good }, "spin");
            refused(BwrShape { image: 1, ..good }, "image");
            refused(BwrShape { kind: 7, radius: 4, ..good }, "radius");
            refused(BwrShape { kind: 1, outline: 1, ..good }, "outline");
            refused(BwrShape { anchor_x: 1, ..good }, "anchor_x");
            refused(BwrShape { span_x: 1.0, ..good }, "span_x");
            refused(BwrShape { duration: 5, ..good }, "duration");
            let unit = named!(SHAPE_TARGETS, "UNIT");
            refused(BwrShape { target: 6, ..good }, "target");
            refused(BwrShape { target: unit, target_box: 2, ..good }, "target_box");
            refused(BwrShape { target: unit, target_edge: 4, ..good }, "target_edge");
            refused(BwrShape { layer: 7, ..good }, "layer");
            refused(BwrShape { layer: named!(DRAW_LAYERS, "OVER_UNIT"), ..good }, "layer");
            refused(BwrShape { target: named!(SHAPE_TARGETS, "PART"), target_id: 1 << 15, ..good }, "target_id");
            refused(BwrShape { target: named!(SHAPE_TARGETS, "PART"), target_id: (1 << 2) | (1 << 5), ..good }, "target_id");
            refused(BwrShape { target: unit, span_y: f32::NAN, ..good }, "span_y");
            refused(BwrShape { target: named!(SHAPE_TARGETS, "CONTROL"), target_name_len: 1, ..good }, "target_name_offset");
            refused(BwrShape { target: named!(SHAPE_TARGETS, "CONTROL"), target_id: 0x1_0001, target_name_len: 7, ..good }, "target_id");
            refused(BwrShape { target: named!(SHAPE_TARGETS, "CONTROL"), target_id: 32768, target_name_len: 7, ..good }, "target_id");

            let named = |kind: &str| SHAPE_KINDS.entries.iter().find(|(name, _)| *name == kind).unwrap().1;
            let opacity = BwrShape { kind: named("OPACITY"), coordinates: 0, color: 0x8000_0000, ..BwrShape::default() };
            let clip = BwrShape { kind: named("CLIP"), coordinates: 2, x2: 10, y2: 10, ..BwrShape::default() };
            let bwapi = BwrShape { kind: named("TEXT"), coordinates: 3, solid: 1, text_size: 3, ..BwrShape::default() };
            let bar = BwrShape {
                target: named!(SHAPE_TARGETS, "UNIT"),
                coordinates: 0,
                layer: named!(DRAW_LAYERS, "UNDER_UNIT"),
                target_edge: named!(TARGET_EDGES, "KEEP") | named!(TARGET_EDGES, "TURN"),
                target_id: 0x0003_0005,
                span_x: 1.0,
                ..good
            };
            let button = BwrShape { target: named!(SHAPE_TARGETS, "CONTROL"), target_id: 12, target_name_len: 7, ..good };
            let part = BwrShape {
                target: named!(SHAPE_TARGETS, "PART"),
                target_id: u64::from(bwrapi_protocol::scene::CURSOR),
                key: 7,
                ease: named!(EASES, "SPRING"),
                wave: named!(WAVES, "SAW"),
                enter_scale: -100,
                pulse_scale: 127,
                spin: -90.0,
                ..good
            };
            let negative = BwrShape { target_id: -2i64 as u64, ..button };
            let shapes = [opacity, clip, good, bwapi, bar, button, part, negative];
            let mut list: BwrDrawList = std::mem::zeroed();
            (list.size, list.shapes, list.count, list.shape_size) =
                (std::mem::size_of::<BwrDrawList>() as u32, shapes.as_ptr(), 8, std::mem::size_of::<BwrShape>() as u32);
            (list.text, list.text_bytes) = (b"GluMain".as_ptr(), 7);
            assert_eq!(bwr_draw(&mut own, &list), BwrStatus::Unsupported, "an opacity has no place to check, nor a shape on a target");
        });
    }

    #[test]
    fn a_target_read_and_a_game_image_check_what_they_name() {
        each_layout(|layout| unsafe {
            let mut own = self_session(layout);
            let mut rect: BwrTargetRect = std::mem::zeroed();
            rect.size = std::mem::size_of::<BwrTargetRect>() as u32;
            let unit = u32::from(named!(SHAPE_TARGETS, "UNIT"));
            assert_eq!(bwr_target_read(&mut own, unit, 0, 5, std::ptr::null(), std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_target_read(&mut own, 0, 0, 5, std::ptr::null(), &mut rect), BwrStatus::Invalid, "NONE");
            assert_eq!(bwr_target_read(&mut own, 256 + unit, 0, 5, std::ptr::null(), &mut rect), BwrStatus::Invalid);
            assert_eq!(bwr_target_read(&mut own, unit, 2, 5, std::ptr::null(), &mut rect), BwrStatus::Invalid);
            let part = u32::from(named!(SHAPE_TARGETS, "PART"));
            assert_eq!(bwr_target_read(&mut own, part, 0, 3, std::ptr::null(), &mut rect), BwrStatus::Invalid, "two bits");
            let control = u32::from(named!(SHAPE_TARGETS, "CONTROL"));
            assert_eq!(bwr_target_read(&mut own, control, 0, 1, std::ptr::null(), &mut rect), BwrStatus::Invalid, "no screen");
            assert_eq!(bwr_target_read(&mut own, control, 0, 1, c"Minimap".as_ptr(), &mut rect), BwrStatus::Unsupported);
            assert_eq!(bwr_target_read(&mut own, control, 0, 1 << 16, c"Minimap".as_ptr(), &mut rect), BwrStatus::Invalid, "past an i16");
            assert_eq!(bwr_target_read(&mut own, control, 0, -1i64 as u64, c"Minimap".as_ptr(), &mut rect), BwrStatus::Unsupported);
            let mut short = BwrTargetRect { size: 8, ..rect };
            assert_eq!(bwr_target_read(&mut own, unit, 0, 5, std::ptr::null(), &mut short), BwrStatus::Invalid);
            assert_eq!(bwr_target_unwatch(&mut own, 0, 0, 5, std::ptr::null()), BwrStatus::Invalid, "NONE");
            assert_eq!(bwr_target_unwatch(&mut own, control, 0, 1, std::ptr::null()), BwrStatus::Invalid, "no screen");
            assert_eq!(bwr_target_unwatch(&mut own, control, 0, 1, c"Minimap".as_ptr()), BwrStatus::Unsupported);
            assert_eq!(bwr_image_game(&mut own, 1, 0, 3, 0), BwrStatus::Invalid);
            assert_eq!(bwr_image_game(&mut own, 1, named!(GAME_IMAGES, "COMMAND_ICON"), 3, 16), BwrStatus::Invalid);
            assert_eq!(bwr_image_game(&mut own, 1, named!(GAME_IMAGES, "COMMAND_ICON"), 3, 0), BwrStatus::Unsupported);
        });
    }

    #[test]
    fn a_picture_read_checks_what_it_names_and_hands_out_nothing_when_the_data_cannot_be_opened() {
        unsafe {
            let icon = named!(GAME_IMAGES, "COMMAND_ICON");
            let ids = [0u32, 7];
            let none = std::ptr::null();
            let mut pictures = std::ptr::dangling::<BwrPictures>();
            assert_eq!(bwr_picture_read(none, icon, ids.as_ptr(), 2, 0, 0, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_picture_read(none, 0, ids.as_ptr(), 2, 0, 0, &mut pictures), BwrStatus::Invalid);
            assert!(pictures.is_null());
            let nearest = named!(IMAGE_FLAGS, "NEAREST");
            assert_eq!(bwr_picture_read(none, icon, ids.as_ptr(), 2, 0, nearest, &mut pictures), BwrStatus::Invalid);
            assert_eq!(bwr_picture_read(none, icon, std::ptr::null(), 2, 0, 0, &mut pictures), BwrStatus::Invalid);
            assert_eq!(bwr_picture_read(c"\xff".as_ptr(), icon, ids.as_ptr(), 2, 0, 0, &mut pictures), BwrStatus::Invalid);
            let flags = named!(IMAGE_FLAGS, "TINT") | named!(IMAGE_FLAGS, "SD");
            let expected = if cfg!(windows) { BwrStatus::Failed } else { BwrStatus::Unsupported };
            assert_eq!(bwr_picture_read(none, icon, ids.as_ptr(), 2, 48, flags, &mut pictures), expected, "a test runs in no game install");
            assert!(pictures.is_null());
            assert!(!std::ffi::CStr::from_ptr(bwr_last_error(std::ptr::null())).to_bytes().is_empty());
            bwr_picture_release(std::ptr::null());
        }
    }

    #[test]
    fn images_have_a_size_and_known_flags() {
        each_layout(|layout| unsafe {
            let pixels = [0u8; 16];
            let mut other = in_game_session(layout);
            assert_eq!(bwr_image_set(&mut other, 1, 2, 2, pixels.as_ptr(), 0), super::OUTSIDE);
            let mut own = self_session(layout);
            assert_eq!(bwr_image_set(&mut own, 1, 0, 2, pixels.as_ptr(), 0), BwrStatus::Invalid);
            assert_eq!(bwr_image_set(&mut own, 1, 2, 16385, pixels.as_ptr(), 0), BwrStatus::Invalid);
            assert_eq!(bwr_image_set(&mut own, 1, 2, 2, pixels.as_ptr(), 4), BwrStatus::Invalid);
            assert_eq!(bwr_image_set(&mut own, 1, 0, 0, std::ptr::null(), 4), BwrStatus::Invalid);
            assert_eq!(bwr_image_set(&mut own, 1, 2, 2, pixels.as_ptr(), 0), BwrStatus::Unsupported);
            let both = named!(IMAGE_FLAGS, "PREMULTIPLIED") | named!(IMAGE_FLAGS, "NEAREST");
            assert_eq!(bwr_image_set(&mut own, 1, 2, 2, pixels.as_ptr(), both), BwrStatus::Unsupported);
            assert_eq!(bwr_image_set(&mut own, 1, 0, 0, std::ptr::null(), 0), BwrStatus::Unsupported);
        });
    }

    #[test]
    fn text_size_checks_its_arguments() {
        each_layout(|layout| unsafe {
            let (text, mut width, mut height) = (b"abc".as_ptr().cast(), 7, 7);
            let size = std::mem::size_of::<BwrShape>() as u32;
            let call = |session: &mut BwrSession, shape: BwrShape, text, bytes, resolution, width: *mut i32, height: *mut i32| {
                bwr_text_size(session, &shape, size, text, bytes, resolution, width, height)
            };
            let plain = BwrShape::default();
            let mut other = in_game_session(layout);
            assert_eq!(call(&mut other, plain, text, 3, 0, &mut width, &mut height), super::OUTSIDE);
            let mut own = self_session(layout);
            assert_eq!(bwr_text_size(&mut own, std::ptr::null(), size, text, 3, 0, &mut width, &mut height), BwrStatus::Invalid);
            assert_eq!(bwr_text_size(&mut own, &plain, size - 1, text, 3, 0, &mut width, &mut height), BwrStatus::Invalid);
            assert_eq!(call(&mut own, plain, std::ptr::null(), 3, 0, &mut width, &mut height), BwrStatus::Invalid);
            assert_eq!(call(&mut own, BwrShape { text_size: 4, ..plain }, text, 3, 0, &mut width, &mut height), BwrStatus::Invalid);
            assert_eq!(call(&mut own, BwrShape { align: 3, font: 1, ..plain }, text, 3, 0, &mut width, &mut height), BwrStatus::Invalid);
            assert_eq!(call(&mut own, BwrShape { valign: 4, font: 1, ..plain }, text, 3, 0, &mut width, &mut height), BwrStatus::Invalid);
            assert_eq!(call(&mut own, plain, text, 3, 2, &mut width, &mut height), BwrStatus::Invalid);
            assert_eq!(call(&mut own, plain, text, 3, 0, std::ptr::null_mut(), &mut height), BwrStatus::Invalid);
            assert_eq!(call(&mut own, plain, text, 3, 1, &mut width, std::ptr::null_mut()), BwrStatus::Invalid);
            let message = std::ffi::CStr::from_ptr(bwr_last_error(&own)).to_string_lossy().into_owned();
            assert!(message.contains("out_width"), "{message}");
            assert_eq!(call(&mut own, plain, text, 3, 1, &mut width, &mut height), BwrStatus::Unsupported, "no frame hook runs in this process");
            assert_eq!(call(&mut own, BwrShape { font: 2, ..plain }, text, 3, 1, &mut width, &mut height), BwrStatus::Unsupported);
            let kind_unread = BwrShape { kind: 0, coordinates: 9, text_size: 3, ..plain };
            assert_eq!(
                call(&mut own, kind_unread, std::ptr::null(), 0, 0, &mut width, &mut height),
                BwrStatus::Unsupported,
                "an empty text is a text"
            );
            assert_eq!(
                call(&mut own, BwrShape { radius: 2, ..plain }, text, 3, 0, &mut width, &mut height),
                BwrStatus::Invalid,
                "a text reads no radius"
            );
            assert_eq!((width, height), (7, 7));
            assert!(!std::ffi::CStr::from_ptr(bwr_last_error(&own)).to_bytes().is_empty());
        });
    }

    #[test]
    fn fonts_check_their_arguments() {
        each_layout(|layout| unsafe {
            use crate::FONT_SOURCES;
            let source = |name: &str| FONT_SOURCES.entries.iter().find(|(known, _)| *known == name).unwrap().1;
            let system = BwrFont {
                size: std::mem::size_of::<BwrFont>() as u32,
                source: source("SYSTEM"),
                game_font: 0,
                pixel_size: 16.0,
                weight: 400,
                italic: 0,
                name: c"Segoe UI".as_ptr(),
            };
            let game = BwrFont { source: source("GAME"), game_font: 3, name: std::ptr::null(), ..system };
            assert_eq!(bwr_font_set(std::ptr::null_mut(), 1, &system), BwrStatus::Invalid);
            let mut other = in_game_session(layout);
            assert_eq!(bwr_font_set(&mut other, 1, &system), super::OUTSIDE);
            let mut own = self_session(layout);
            assert_eq!(bwr_font_set(&mut own, 0, &system), BwrStatus::Invalid);
            let refused = [
                BwrFont { size: 8, ..system },
                BwrFont { source: 0, ..system },
                BwrFont { source: 4, ..system },
                BwrFont { name: c"\xff".as_ptr(), ..system },
                BwrFont { name: std::ptr::null(), ..system },
                BwrFont { game_font: 1, ..system },
                BwrFont { source: source("GAME_DATA"), name: std::ptr::null(), ..system },
                BwrFont { game_font: 4, ..game },
                BwrFont { name: c"Segoe UI".as_ptr(), ..game },
                BwrFont { weight: 1000, ..system },
                BwrFont { italic: 2, ..system },
            ];
            for (index, spec) in refused.iter().enumerate() {
                assert_eq!(bwr_font_set(&mut own, 1, spec), BwrStatus::Invalid, "{index}");
            }
            for size in [0.0, -1.0, 2048.5, f32::NAN, f32::INFINITY] {
                assert_eq!(bwr_font_set(&mut own, 1, &BwrFont { pixel_size: size, ..system }), BwrStatus::Invalid, "{size}");
            }
            for spec in [BwrFont { pixel_size: 2048.0, weight: 0, italic: 1, ..system }, game, BwrFont { source: source("GAME_DATA"), ..system }] {
                assert_eq!(bwr_font_set(&mut own, 1, &spec), BwrStatus::Unsupported, "no frame hook runs in this process");
            }
            assert_eq!(bwr_font_set(&mut own, 1, std::ptr::null()), BwrStatus::Unsupported, "a removal reads no font");
        });
    }

    #[test]
    fn game_faces_are_read_into_rows_of_the_callers_size() {
        each_layout(|layout| unsafe {
            use bwrapi_engine::fake::{in_game, Shared};
            let memory = in_game(layout, 8);
            let mut own = BwrSession::new(bwrapi_engine::Engine::with_memory(Box::new(Shared(Arc::clone(&memory)))).unwrap());
            let row = std::mem::size_of::<BwrGameFace>() as u32;
            let mut rows = [0u8; 4 * 76];
            let mut count = 7;
            assert_eq!(bwr_game_font_read(&mut own, 0, std::ptr::null_mut(), 0, 0, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_game_font_read(&mut own, 4, std::ptr::null_mut(), 0, 0, &mut count), BwrStatus::Invalid);
            assert_eq!(count, 0);
            assert_eq!(bwr_game_font_read(&mut own, 0, std::ptr::null_mut(), 1, row, &mut count), BwrStatus::Invalid);
            assert_eq!(bwr_game_font_read(&mut own, 0, rows.as_mut_ptr().cast(), 2, row - 1, &mut count), BwrStatus::Invalid);
            assert_eq!(
                bwr_game_font_read(&mut own, 3, rows.as_mut_ptr().cast(), 2, row, &mut count),
                BwrStatus::Failed,
                "the font table is unreadable"
            );
            memory.put_module(layout.fonts.table, &vec![0; layout.fonts.count * layout.pointer_bytes]);
            assert_eq!(bwr_game_font_read(&mut own, 3, rows.as_mut_ptr().cast(), 2, row, &mut count), BwrStatus::Ok);
            assert_eq!(count, 0, "a game that loaded no font has no faces");
        });
    }

    #[cfg(windows)]
    #[test]
    fn a_drawing_call_says_what_to_do_next_by_its_status() {
        use bwrapi_game::DrawError;
        let status = crate::platform::draw_status;
        assert_eq!(status(DrawError::OffGameThread), BwrStatus::Invalid, "a call on another thread is fixed in the call");
        assert_eq!(status(DrawError::NoDevice), BwrStatus::Failed, "the device is taken at the next screen update");
        assert_eq!(status(DrawError::NoComposer), BwrStatus::Unsupported);
        assert_eq!(status(DrawError::OutOfMemory), BwrStatus::Failed);
        assert_eq!(status(DrawError::NoFontFamily), BwrStatus::Failed, "the program picks another family");
        assert_eq!(status(DrawError::NoFont), BwrStatus::Invalid, "a font is set before it is measured");
    }

    #[test]
    fn shared_textures_need_a_handle_and_known_flags() {
        each_layout(|layout| unsafe {
            let handle = 0x40 as *mut std::ffi::c_void;
            assert_eq!(bwr_image_share(std::ptr::null_mut(), 1, handle, 0), BwrStatus::Invalid);
            let mut other = in_game_session(layout);
            assert_eq!(bwr_image_share(&mut other, 1, handle, 0), super::OUTSIDE);
            let mut own = self_session(layout);
            assert_eq!(bwr_image_share(&mut own, 1, std::ptr::null_mut(), 0), BwrStatus::Invalid);
            assert_eq!(bwr_image_share(&mut own, 1, handle, 8), BwrStatus::Invalid);
            assert_eq!(
                bwr_image_share(&mut own, 1, handle, named!(IMAGE_FLAGS, "PREMULTIPLIED")),
                BwrStatus::Unsupported,
                "no frame hook runs in this process"
            );
            assert!(!std::ffi::CStr::from_ptr(bwr_last_error(&own)).to_bytes().is_empty());
        });
    }

    #[test]
    fn hiding_the_interface_and_filtering_check_their_arguments() {
        each_layout(|layout| unsafe {
            assert_eq!(bwr_ui_hide(std::ptr::null_mut(), 1), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(std::ptr::null_mut(), 0, 0.0, std::ptr::null(), 0), BwrStatus::Invalid);
            let mut other = in_game_session(layout);
            assert_eq!(bwr_ui_hide(&mut other, 1), super::OUTSIDE);
            assert_eq!(bwr_filter_set(&mut other, 0, 0.0, std::ptr::null(), 0), super::OUTSIDE);

            let mut own = self_session(layout);
            assert_eq!(bwr_ui_hide(&mut own, 1 << 20), BwrStatus::Invalid);
            assert_eq!(bwr_ui_hide(&mut own, 3), BwrStatus::Unsupported);
            assert_eq!(bwr_ui_hide(&mut own, 0xffff), BwrStatus::Unsupported);
            assert_eq!(bwr_ui_hide(&mut own, 0), BwrStatus::Unsupported);

            let options = c"IDD_OPTIONS_POPUP".as_ptr();
            assert_eq!(bwr_menu_hide(std::ptr::null_mut(), options, 1, 1), BwrStatus::Invalid);
            assert_eq!(bwr_menu_hide(&mut other, options, 1, 1), super::OUTSIDE);
            for screen in [std::ptr::null(), c"".as_ptr()] {
                assert_eq!(bwr_menu_hide(&mut own, screen, 1, 1), BwrStatus::Invalid);
            }
            assert_eq!(bwr_menu_hide(&mut own, options, 32768, 1), BwrStatus::Invalid);
            assert_eq!(bwr_menu_hide(&mut own, options, 1, 2), BwrStatus::Invalid);
            assert_eq!(bwr_menu_hide(&mut own, options, -32768, 0), BwrStatus::Unsupported, "no frame hook runs in this process");

            let values = [1.0f32, 0.0, 0.0, 1.0];
            assert_eq!(bwr_filter_set(&mut own, 4, 0.5, values.as_ptr(), 4), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(&mut own, 1, f32::NAN, values.as_ptr(), 4), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(&mut own, 1, 0.5, std::ptr::null(), 4), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(&mut own, 1, 0.5, [1.0, f32::NAN].as_ptr(), 2), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(&mut own, 1, 0.5, values.as_ptr(), 5), BwrStatus::Invalid, "TINT reads 4 values");
            assert_eq!(bwr_filter_set(&mut own, 2, 0.5, values.as_ptr(), 1), BwrStatus::Invalid, "SCANLINE reads none");
            assert_eq!(bwr_filter_set(&mut own, 1, 0.5, [1.5f32].as_ptr(), 1), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(&mut own, 1, f32::INFINITY, values.as_ptr(), 4), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(&mut own, 2, 7.0, std::ptr::null(), 0), BwrStatus::Invalid);
            assert_eq!(bwr_filter_set(&mut own, 1, 0.5, values.as_ptr(), 4), BwrStatus::Unsupported);
            assert_eq!(bwr_filter_set(&mut own, 2, 1.0, std::ptr::null(), 0), BwrStatus::Unsupported);
        });
    }

    #[test]
    fn panel_html_takes_a_panel_name_and_needs_the_game_to_serve_its_pages() {
        each_layout(|layout| unsafe {
            let html = c"<script></script>".as_ptr();
            assert_eq!(bwr_panel_html_set(std::ptr::null_mut(), c"OptionsPanel".as_ptr(), html), BwrStatus::Invalid);
            let mut own = self_session(layout);
            for name in [c"".as_ptr(), c"Options/Panel".as_ptr(), std::ptr::null()] {
                assert_eq!(bwr_panel_html_set(&mut own, name, html), BwrStatus::Invalid);
            }
            assert_eq!(bwr_panel_html_set(&mut own, c"OptionsPanel".as_ptr(), html), BwrStatus::Unsupported, "this process is no game");
            assert_eq!(bwr_panel_html_set(&mut own, c"OptionsPanel".as_ptr(), std::ptr::null()), BwrStatus::Unsupported);
            let mut other = in_game_session(layout);
            assert_eq!(bwr_panel_html_set(&mut other, c"OptionsPanel".as_ptr(), html), super::OUTSIDE);
        });
    }

    #[test]
    fn input_capture_polls_image_states_and_render_waits_check_their_arguments() {
        each_layout(|layout| unsafe {
            let rect = [0, 0, 10, 10];
            let (mut count, mut lost, mut state, mut renders) = (7u32, 7u64, 7u32, 7u64);
            let mut events = [BwrInput::default(); 4];
            let size = std::mem::size_of::<BwrInput>() as u32;
            assert_eq!(bwr_input_capture(std::ptr::null_mut(), 0, 0, rect.as_ptr(), 1), BwrStatus::Invalid);
            let mut other = in_game_session(layout);
            assert_eq!(bwr_input_capture(&mut other, 8, 0, rect.as_ptr(), 1), BwrStatus::Invalid);
            assert_eq!(bwr_input_capture(&mut other, 0, 2, rect.as_ptr(), 1), BwrStatus::Invalid);
            assert_eq!(bwr_input_capture(&mut other, 0, 0, std::ptr::null(), 1), BwrStatus::Invalid);
            assert_eq!(bwr_input_capture(&mut other, 7, 1, rect.as_ptr(), 1), super::OUTSIDE);
            assert_eq!(bwr_input_poll(&mut other, events.as_mut_ptr(), size, 4, std::ptr::null_mut(), &mut lost), BwrStatus::Invalid);
            assert_eq!(bwr_input_poll(&mut other, std::ptr::null_mut(), size, 4, &mut count, &mut lost), BwrStatus::Invalid);
            let first = std::mem::offset_of!(BwrInput, render_y) as u32;
            assert_eq!(bwr_input_poll(&mut other, events.as_mut_ptr(), first, 4, &mut count, &mut lost), BwrStatus::Invalid);
            assert_eq!(bwr_input_poll(&mut other, events.as_mut_ptr(), size, 4, &mut count, &mut lost), super::OUTSIDE);
            assert_eq!((count, lost), (0, 0));
            assert_eq!(bwr_image_state(&mut other, 1, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_image_state(&mut other, 1, &mut state), super::OUTSIDE);
            assert_eq!(state, named!(IMAGE_STATES, "NONE"));
            assert_eq!(bwr_render_wait(&mut other, 0, std::ptr::null_mut()), BwrStatus::Invalid);
            assert_eq!(bwr_render_wait(&mut other, 0, &mut renders), super::OUTSIDE);

            let mut own = self_session(layout);
            assert_eq!(bwr_input_capture(&mut own, 1, 0, std::ptr::null(), 0), BwrStatus::Unsupported, "no frame hook runs in this process");
            if cfg!(windows) {
                assert_eq!(bwr_input_poll(&mut own, events.as_mut_ptr(), size, 4, &mut count, &mut lost), BwrStatus::Ok);
                assert_eq!((count, lost), (0, 0), "a session without a capture reads no events");
            }
            assert_eq!(bwr_image_state(&mut own, 1, &mut state), BwrStatus::Unsupported);
        });
    }

    #[test]
    fn screen_parts_tints_and_the_cursor_check_their_values() {
        each_layout(|layout| unsafe {
            let size = std::mem::size_of::<BwrTint>() as u32;
            let red = [1.0f32, 0.2, 0.2, 1.0];
            let unit = BwrTint { target: 1, target_id: 0x10001, multiply: red, player_color: [0.0, 0.0, 1.0, 1.0], ..BwrTint::default() };
            let slot = BwrTint { target: 2, target_id: 1 << 4, span_x: 0.25, span_y: 0.5, parts: 1 << 15, multiply: red, ..BwrTint::default() };
            let control = BwrTint {
                target: 3,
                target_id: 2,
                target_name_offset: 2,
                target_name_len: 8,
                span_x: 1.0,
                span_y: 1.0,
                multiply: red,
                ..BwrTint::default()
            };
            let text = b"..StatData";
            let set = |session: &mut BwrSession, tints: &[BwrTint]| {
                bwr_tint_set(session, tints.as_ptr(), tints.len() as u32, size, text.as_ptr(), text.len() as u32)
            };
            let mut other = in_game_session(layout);
            assert_eq!(set(&mut other, &[unit, slot, control]), super::OUTSIDE);
            assert_eq!(bwr_cursor_scale(&mut other, 2.0, 0.0, 0.0), super::OUTSIDE);
            assert_eq!(bwr_world_height(&mut other, 1.0), super::OUTSIDE);
            assert_eq!(bwr_unexplored_shade(&mut other, 0.5), super::OUTSIDE);
            let mut read = BwrCursor { size: std::mem::size_of::<BwrCursor>() as u32, ..std::mem::zeroed() };
            assert_eq!(bwr_cursor_read(&mut other, &mut read), super::OUTSIDE);

            let mut own = self_session(layout);
            let refused = [
                BwrTint { target: 0, ..slot },
                BwrTint { target: 9, ..slot },
                BwrTint { reserved: [0, 1, 0], ..slot },
                BwrTint { parts: 1 << 20, ..slot },
                BwrTint { parts: 1 << 14, ..slot },
                BwrTint { parts: 1 << 4, ..slot },
                BwrTint { target_id: 1 << 11, ..slot },
                BwrTint { target_id: 3 << 4, ..slot },
                BwrTint { span_x: f32::NAN, ..slot },
                BwrTint { multiply: [-1.0, 1.0, 1.0, 1.0], ..slot },
                BwrTint { player_color: [1.0; 4], ..slot },
                BwrTint { parts: 1 << 15, ..unit },
                BwrTint { span_x: 1.0, ..unit },
                BwrTint { player_color: [f32::INFINITY; 4], ..unit },
                BwrTint { target_name_len: 9, ..control },
                BwrTint { target_id: 1 << 20, ..control },
                BwrTint { target: 5, target_id: 1, ..slot },
            ];
            for (index, tint) in refused.iter().enumerate() {
                assert_eq!(set(&mut own, &[slot, *tint]), BwrStatus::Invalid, "{index}");
            }
            assert_eq!(bwr_tint_set(&mut own, std::ptr::null(), 1, size, std::ptr::null(), 0), BwrStatus::Invalid);
            assert_eq!(bwr_tint_set(&mut own, [slot].as_ptr(), 1, size - 4, std::ptr::null(), 0), BwrStatus::Invalid);
            assert_eq!(set(&mut own, &[unit, slot, control]), BwrStatus::Unsupported);
            assert_eq!(bwr_tint_set(&mut own, std::ptr::null(), 0, size, std::ptr::null(), 0), BwrStatus::Unsupported);
            assert_eq!(bwr_cursor_scale(&mut own, 0.0, 0.0, 0.0), BwrStatus::Invalid);
            assert_eq!(bwr_cursor_scale(&mut own, f32::INFINITY, 0.0, 0.0), BwrStatus::Invalid);
            assert_eq!(bwr_cursor_scale(&mut own, 2.0, f32::NAN, 0.0), BwrStatus::Invalid);
            assert_eq!(bwr_cursor_scale(&mut own, 2.0, 0.0, 0.0), BwrStatus::Unsupported);
            assert_eq!(bwr_cursor_read(&mut own, std::ptr::null_mut()), BwrStatus::Invalid);
            let mut cursor = BwrCursor {
                size: 4,
                drawn: 0,
                hidden: 0,
                render_left: 0.0,
                render_top: 0.0,
                render_right: 0.0,
                render_bottom: 0.0,
                game_left: 0.0,
                game_top: 0.0,
                game_right: 0.0,
                game_bottom: 0.0,
            };
            assert_eq!(bwr_cursor_read(&mut own, &mut cursor), BwrStatus::Invalid, "a size below the ABI 1.0 struct is refused first");
            cursor.size = std::mem::size_of::<BwrCursor>() as u32;
            assert_eq!(bwr_cursor_read(&mut own, &mut cursor), BwrStatus::Unsupported);
            assert_eq!(bwr_cursor_scale(&mut own, 2.0, f32::INFINITY, 0.0), BwrStatus::Invalid);
            for share in [0.49, 1.01, -1.0, f32::NAN, f32::INFINITY] {
                assert_eq!(bwr_world_height(&mut own, share), BwrStatus::Invalid, "{share}");
            }
            for share in [0.0, 0.5, 1.0] {
                assert_eq!(bwr_world_height(&mut own, share), BwrStatus::Unsupported, "{share}");
            }
            for shade in [-0.01, 1.01, f32::NAN, f32::INFINITY] {
                assert_eq!(bwr_unexplored_shade(&mut own, shade), BwrStatus::Invalid, "{shade}");
            }
            for shade in [0.0, 0.5, 1.0] {
                assert_eq!(bwr_unexplored_shade(&mut own, shade), BwrStatus::Unsupported, "{shade}");
            }
        });
    }

    #[test]
    fn a_file_copy_and_a_save_need_well_formed_names_and_the_in_game_dll() {
        each_layout(|layout| unsafe {
            let mut session = in_game_session(layout);
            let mut id = 99u64;
            let (name, path) = (c"arr/units.dat".as_ptr(), c"units.dat".as_ptr());
            let long = [b'a'; 40_000].iter().copied().chain([0]).collect::<Vec<u8>>();
            let not_utf8 = [0xffu8, 0];

            assert_eq!(bwr_file_copy(std::ptr::null_mut(), name, path, &mut id), BwrStatus::Invalid);
            assert_eq!(bwr_file_copy(&mut session, name, path, std::ptr::null_mut()), BwrStatus::Invalid);
            for (name, path) in [
                (std::ptr::null(), path),
                (name, std::ptr::null()),
                (c"".as_ptr(), path),
                (name, c"".as_ptr()),
                (not_utf8.as_ptr().cast(), path),
                (name, not_utf8.as_ptr().cast()),
            ] {
                id = 99;
                assert_eq!(bwr_file_copy(&mut session, name, path, &mut id), BwrStatus::Invalid);
                assert_eq!(id, 0);
            }
            assert_eq!(bwr_file_copy(&mut session, name, path, &mut id), WITHOUT_DLL);
            assert_eq!(bwr_file_copy(&mut session, long.as_ptr().cast(), long.as_ptr().cast(), &mut id), WITHOUT_DLL, "a path of any length");
            assert_eq!(id, 0);

            let hangul = "\u{ac00}".repeat(9) + "\0";
            let too_long = "a".repeat(28) + "\0";
            assert_eq!(bwr_game_save(std::ptr::null_mut(), c"slot".as_ptr(), &mut id), BwrStatus::Invalid);
            assert_eq!(bwr_game_save(&mut session, c"slot".as_ptr(), std::ptr::null_mut()), BwrStatus::Invalid);
            for name in [
                std::ptr::null(),
                c"".as_ptr(),
                too_long.as_ptr().cast(),
                c"a/b".as_ptr(),
                c"a\nb".as_ptr(),
                c"a?".as_ptr(),
                not_utf8.as_ptr().cast(),
            ] {
                id = 99;
                assert_eq!(bwr_game_save(&mut session, name, &mut id), BwrStatus::Invalid);
                assert_eq!(id, 0);
            }
            assert_eq!(bwr_game_save(&mut session, hangul.as_ptr().cast(), &mut id), WITHOUT_DLL);
            assert_eq!(bwr_game_save(&mut session, c"slot".as_ptr(), &mut id), WITHOUT_DLL);
        });
    }
}

#[test]
fn events_have_one_layout_in_both_bit_widths() {
    assert_eq!(std::mem::size_of::<BwrEvent>(), 56);
    assert_eq!(<BwrEvent as Extensible>::MIN_SIZE, 56);
    assert_eq!([std::mem::offset_of!(BwrEvent, unit), std::mem::offset_of!(BwrEvent, player), std::mem::offset_of!(BwrEvent, x)], [16, 32, 48]);
}

#[test]
fn event_and_sound_calls_check_their_arguments() {
    each_layout(|layout| unsafe {
        let wav: Vec<u8> = {
            let data = [0u8, 0, 0, 64];
            let mut out = b"RIFF".to_vec();
            out.extend_from_slice(&40u32.to_le_bytes());
            out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x04\0\0\0");
            out.extend_from_slice(&data);
            out
        };
        let (mut count, mut lost, mut voice) = (7u32, 7u64, 7u32);
        let mut events = [BwrEvent::default(); 4];
        let size = std::mem::size_of::<BwrEvent>() as u32;
        let create = 1u64 << named!(EVENT_KINDS, "UNIT_CREATE");
        let mute = named!(SOUND_RULES, "MUTE");

        let mut other = in_game_session(layout);
        assert_eq!(bwr_events_subscribe(&mut other, 1 << 63), BwrStatus::Invalid);
        assert_eq!(bwr_events_subscribe(&mut other, create), OUTSIDE);
        assert_eq!(bwr_events_poll(&mut other, events.as_mut_ptr(), size, 4, std::ptr::null_mut(), &mut lost), BwrStatus::Invalid);
        assert_eq!(bwr_events_poll(&mut other, std::ptr::null_mut(), size, 4, &mut count, &mut lost), BwrStatus::Invalid);
        assert_eq!(bwr_events_poll(&mut other, events.as_mut_ptr(), size - 4, 4, &mut count, &mut lost), BwrStatus::Invalid);
        assert_ne!(bwr_events_poll(&mut other, std::ptr::null_mut(), 0, 0, &mut count, &mut lost), BwrStatus::Invalid);
        let polled = bwr_events_poll(&mut other, events.as_mut_ptr(), size, 4, &mut count, &mut lost);
        assert_eq!(polled, if cfg!(windows) { BwrStatus::Ok } else { BwrStatus::Unsupported }, "a session that follows nothing reads nothing");
        assert_eq!((count, lost), (0, 0));

        assert_eq!(bwr_sound_set(&mut other, 0, wav.as_ptr(), wav.len() as u32), BwrStatus::Invalid);
        assert_eq!(bwr_sound_set(&mut other, 1, std::ptr::null(), 4), BwrStatus::Invalid);
        assert_eq!(bwr_sound_set(&mut other, 1, wav.as_ptr(), wav.len() as u32), OUTSIDE);
        for (volume, pan, flags) in [(-1.0, 0.0, 0), (f32::NAN, 0.0, 0), (f32::INFINITY, 0.0, 0), (1.0, 1.5, 0), (1.0, f32::NAN, 0), (1.0, 0.0, 2)] {
            assert_eq!(bwr_sound_play(&mut other, 1, volume, pan, flags, &mut voice), BwrStatus::Invalid, "{volume} {pan} {flags}");
        }
        assert_eq!(bwr_sound_play(&mut other, 1, 1.0, -1.0, 1, std::ptr::null_mut()), OUTSIDE);
        assert_eq!(bwr_sound_rule(&mut other, 3, 9, 1.0, 0), BwrStatus::Invalid);
        assert_eq!(bwr_sound_rule(&mut other, 3, mute, f32::NAN, 0), BwrStatus::Invalid);
        assert_eq!(bwr_sound_rule(&mut other, 3, mute, 1.0, 0), BwrStatus::Unsupported, "a game without the DLL's patches");

        let mut own = self_session(layout);
        assert_eq!(bwr_events_subscribe(&mut own, create), BwrStatus::Unsupported, "no frame hook runs in this process");
        assert_eq!(bwr_sound_set(&mut own, 1, wav.as_ptr(), wav.len() as u32), BwrStatus::Unsupported);
        assert_eq!(bwr_sound_rule(&mut own, 3, mute, 1.0, 0), BwrStatus::Unsupported);
        assert_eq!(bwr_sound_stop(&mut own, 0), BwrStatus::Invalid);
        assert_eq!(bwr_sound_stop(&mut own, u32::MAX), if cfg!(windows) { BwrStatus::Ok } else { BwrStatus::Unsupported });
    });
}
