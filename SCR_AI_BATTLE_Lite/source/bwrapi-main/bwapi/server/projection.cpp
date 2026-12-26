#include "projection.h"
#include "bwapi_rules.h"
#include "../loader/common/inaccessible_unit.h"

#include <BWAPI/Flag.h>
#include <BWAPI/GameType.h>
#include <BWAPI/Latency.h>
#include <BWAPI/Order.h>
#include <BWAPI/PlayerType.h>
#include <BWAPI/Race.h>
#include <BWAPI/UnitType.h>
#include <BWAPI/Position.h>

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <limits>
#include <string_view>

namespace BWRAPI::Bwapi44 {

namespace {

constexpr const char* kMapCannotBeOpened = "Error_map_cannot_be_opened";

const std::string& install_path() {
  static const std::string path = [] {
    const std::filesystem::path folder = game_folder();
    if (folder.empty()) return std::string();
    return Bwapi44Text::utf8_from_wide(folder.wstring() + L"\\");
  }();
  return path;
}

std::int64_t ms_since_qpc(std::uint64_t stamp) {
  LARGE_INTEGER now, frequency;
  QueryPerformanceCounter(&now);
  QueryPerformanceFrequency(&frequency);
  return (now.QuadPart - static_cast<std::int64_t>(stamp)) * 1000 / frequency.QuadPart;
}

struct SelfView {
  bool visible = false;
  bool detected = false;
};

// UnitUpdate.cpp isVisible/isDetected: no sprite is not visible; a Scanner Sweep is visible when a tile within 64 pixels is;
// a unit requiring detection hides when still, burrowed, with no Move order and both cooldowns 0.
SelfView self_view(const BwrFrame& frame, std::size_t row, bool sprite_known, std::uint16_t bits,
                   int self) {
  const BwrUnits& t = *frame.units;
  SelfView view;
  if (!sprite_known) return view;
  if (t.unit_type[row] == BWAPI::UnitTypes::Enum::Spell_Scanner_Sweep) {
    const BwrVision* vision = frame.vision;
    const int width = static_cast<int>(frame.map_width);
    const int height = static_cast<int>(frame.map_height);
    const int x = t.x[row];
    const int y = t.y[row];
    // Tiles outside the map are not read (the official read is past the tile array).
    if (vision != nullptr && vision->rows == static_cast<std::size_t>(width) * height) {
      for (int tile_x = (x - 64) / 32; tile_x <= (x + 64) / 32 && !view.visible; ++tile_x)
        for (int tile_y = (y - 64) / 32; tile_y <= (y + 64) / 32; ++tile_y)
          if (tile_x >= 0 && tile_y >= 0 && tile_x < width && tile_y < height &&
              ((vision->visible[static_cast<std::size_t>(tile_y) * width + tile_x] >> self) & 1) != 0) {
            view.visible = true;
            break;
          }
    }
    view.detected = true;
    return view;
  }
  const bool requires_detection = t.requires_detection[row] != 0;
  // The raw detection mask; -1 (every bit) is the official "detected by all".
  const bool detected_bit = ((t.detected_by[row] >> self) & 1) != 0;
  view.visible = ((bits >> self) & 1) != 0;
  if (requires_detection)
    view.visible = view.visible &&
                   (detected_bit || t.moving[row] == 1 || t.order[row] == BWAPI::Orders::Enum::Move ||
                    t.ground_cooldown[row] > 0 || t.air_cooldown[row] > 0 ||
                    t.burrowed[row] != 1);
  view.detected = view.visible && (!requires_detection || detected_bit);
  return view;
}

// UnitUpdate.cpp _getType: mineral variants are Resource_Mineral_Field; a Zerg-morphing building takes the type in its build queue.
int public_unit_type(int type, int order, std::uint16_t queued_type) {
  const std::uint8_t traits = unit_type_traits()[type];
  if ((traits & kTraitMineralField) != 0) return BWAPI::UnitTypes::Enum::Resource_Mineral_Field;
  if ((traits & kTraitBuilding) != 0 && is_morphing_order(order) &&
      queued_type < BWAPI::UnitTypes::Enum::None)
    return queued_type;
  return type;
}

// UnitImpl::canAccess: replay and CompleteMapInformation publish everything; without a local player there is no filter.
bool unit_is_accessible(const UnitSample& unit, int local_player, bool replay,
                        bool complete_map, bool match_started) {
  if (replay || complete_map || local_player < 0 || !unit.visible_known || unit.visible)
    return true;
  return match_started &&
         (unit.owner == static_cast<int>(kNeutralPlayerId) || (unit_type_traits()[unit.type] & kTraitNeutral) != 0);
}

}  // namespace

void GameDataProjection::reset() {
  forget_match();
  reused_data_ = nullptr;
  match_present_ = false;
  match_id_ = 0;
  last_game_ready_ = false;
  frame_metrics_.reset();
}

void GameDataProjection::forget_match() {
  turn_known_ = false;
  last_turn_qpc_ = std::numeric_limits<std::uint64_t>::max();
  unit_slots_->reset(static_cast<std::uint32_t>(pool_slots_));
  // A new match restarts BWAPI UnitIDs from 0, as the official server clears its unit vector.
  slot_life_.clear();
  slot_unit_id_.clear();
  unit_engine_id_.clear();
  bullet_slots_.clear();
  bullet_stamp_.clear();
  bullet_epoch_ = 1;
  active_unit_ids_.clear();
  array_units_.clear();
  unit_accessible_.clear();
  accessible_ids_.clear();
  next_id_ = 0;
  next_bullet_id_ = 0;
  initial_unit_count_ = -1;
  static_units_.clear();
  local_player_seen_ = -1;
  enemy_known_ = false;
  enemy_ = -1;
  player_ids_.clear();
  players_frozen_ = false;
  races_frozen_ = false;
  race_seen_.fill(false);
  left_game_.fill(false);
  participation_known_ = false;
  participation_.fill(false);
  owned_units_.fill(false);
  upgrade_users_.fill(0);
  map_hash_tried_ = false;
  map_hash_.clear();
  unit_track_.clear();
  frame_epoch_ = 0;
  sprite_stamp_.clear();
  sprite_bits_.clear();
  sprite_animation_.clear();
  sprite_frame_set_.clear();
  selected_stamp_.clear();
  row_stamp_.clear();
  row_index_.clear();
  frame_access_.clear();
}

void GameDataProjection::cover_slot(std::size_t slot) {
  if (slot < sprite_stamp_.size()) return;
  sprite_stamp_.resize(slot + 1, 0);
  sprite_bits_.resize(slot + 1, 0);
  sprite_animation_.resize(slot + 1, 0);
  sprite_frame_set_.resize(slot + 1, 0);
  selected_stamp_.resize(slot + 1, 0);
  row_stamp_.resize(slot + 1, 0);
  row_index_.resize(slot + 1, 0);
  frame_access_.resize(slot + 1, 0);
  slot_life_.resize(slot + 1, 0);
  slot_unit_id_.resize(slot + 1, -1);
}

// GameImpl::onGameStart start locations in slot order; in Use Map Settings a slot whose player is an observer has one only if the map offers it.
void GameDataProjection::project_start_locations(const BwrFrame& frame, BWAPI::GameData& data) {
  const BwrStartLocations* locations = frame.start_locations;
  if (locations == nullptr) return;
  const bool map_settings = data.gameType == BWAPI::GameTypes::Use_Map_Settings;
  std::size_t count = 0;
  for (std::size_t row = 0; row < locations->rows && count < kMaxStartLocations; ++row) {
    if (map_settings && known(locations->map_race[row]) && known(locations->map_owner[row])) {
      const int id = known(locations->player[row]) ? player_ids_.listed(locations->player[row]) : -1;
      const std::uint8_t race = locations->map_race[row];
      const std::uint8_t owner = locations->map_owner[row];
      const bool offered = race == BWAPI::Races::Enum::Select &&
                           (owner == BWAPI::PlayerTypes::Enum::Computer || owner == BWAPI::PlayerTypes::Enum::Player ||
                            owner == BWAPI::PlayerTypes::Enum::EitherPreferComputer ||
                            owner == BWAPI::PlayerTypes::Enum::EitherPreferHuman);
      const bool observer = id < 0 || !data.players[id].isParticipating;
      if (observer && !offered) continue;
    }
    data.startLocations[count].x = locations->x[row];
    data.startLocations[count].y = locations->y[row];
    ++count;
  }
  data.startLocationCount = static_cast<int>(count);
}

// GameImpl::getLatencyFrames: the frames a turn lasts at the game speed times (latency + call delay + 1). The game
// sends its turns latency + call delay turns ahead (`depth`) and holds a turn's frames times 1000.
void GameDataProjection::project_latency_frames(const BwrFrame& frame, BWAPI::GameData& data) {
  const BwrGame* game = frame.game;
  const BwrNet* net = frame.net;
  if (net == nullptr || !known(game->turn_frames_milli[0])) return;
  for (std::size_t row = 0; row < net->rows; ++row) {
    if (net->local[row] != 1 || !known(net->depth[row])) continue;
    const std::uint64_t turns = std::uint64_t{net->depth[row]} + 1;
    const auto frames = clamp_i64<int>(static_cast<std::int64_t>((turns * game->turn_frames_milli[0] + 999) / 1000));
    data.latencyFrames = frames;
    if (known(game->frame_ms[0])) {
      data.latencyTime = clamp_i64<int>(std::int64_t{frames} * game->frame_ms[0]);
    }
    return;
  }
}

void GameDataProjection::project_latency(const BwrFrame& frame, BWAPI::GameData& data) {
  const BwrGame* game = frame.game;
  if (game == nullptr || game->rows == 0 || !known(game->turns_sent[0])) return;
  const std::uint32_t turns = game->turns_sent[0];
  if (!turn_known_ || turns != turns_sent_) {
    // A frame counts as done when its update ends: a turn sent before this frame carries this frame's count, also from a paused game.
    last_turn_frame_ = data.frameCount;
    turns_sent_ = turns;
    turn_known_ = true;
  }
  if (known(game->last_turn_qpc[0])) last_turn_qpc_ = game->last_turn_qpc[0];
  derive_remaining_latency_frames(data);
  if (known(last_turn_qpc_)) {
    data.remainingLatencyTime = data.latencyTime - static_cast<int>(ms_since_qpc(last_turn_qpc_));
  }
}

bool GameDataProjection::last_turn_tick(std::uint32_t& tick) const {
  if (!known(last_turn_qpc_)) return false;
  tick = GetTickCount() - static_cast<std::uint32_t>(ms_since_qpc(last_turn_qpc_));
  return true;
}

void GameDataProjection::derive_remaining_latency_frames(BWAPI::GameData& data) const {
  data.remainingLatencyFrames = data.latencyFrames - (data.frameCount - last_turn_frame_);
}

// The header's frame count stays at frameCount + 20 after each frame except in a replay and on the first frame.
bool GameDataProjection::derive_replay_frame_count(BWAPI::GameData& data) {
  if (data.isReplay || data.frameCount <= 0) return false;
  data.replayFrameCount = clamp_i64<int>(std::int64_t{data.frameCount} + 20);
  return true;
}

// GameImpl::update counts the frame after the client's update unless the game is paused, so a match left from the client ends on the count that update leaves.
void GameDataProjection::advance_frame_count(BWAPI::GameData& data) {
  if (data.isPaused || data.frameCount == std::numeric_limits<int>::max()) return;
  ++data.frameCount;
  derive_replay_frame_count(data);
  if (turn_known_) derive_remaining_latency_frames(data);
}

void GameDataProjection::record_match_frame(
    BWAPI::GameData& data, int frame,
    Bwapi44FrameMetrics::Clock::time_point observed_at) noexcept {
  frame_metrics_.on_frame(frame, observed_at);
  data.fps = frame_metrics_.fps();
  data.averageFPS = frame_metrics_.average_fps();
}

void GameDataProjection::zero_game_data(BWAPI::GameData& data, std::size_t offset,
                                        std::size_t bytes) {
  if (bytes == 0) return;
  std::memset(reinterpret_cast<unsigned char*>(&data) + offset, 0, bytes);
}

// The client string table is never cleared; a reused GameData keeps its unit rows and static map members.
void GameDataProjection::prepare_game_data(BWAPI::GameData& data, bool has_lat_com,
                                           bool has_gui, int instance_id,
                                           const std::array<bool, BWAPI::Flag::Max>& flags,
                                           bool keep_map) {
  using Game = BWAPI::GameData;
  const bool full = reused_data_ != &data || force_full_clear_;
  const auto zero_between = [&](std::size_t begin, std::size_t end) {
    zero_game_data(data, begin, end - begin);
  };
  if (full) {
    constexpr std::size_t strings_end = offsetof(Game, strings) + sizeof(Game::strings);
    zero_between(0, offsetof(Game, strings));
    zero_between(strings_end, sizeof(Game));
    static_map_written_ = false;
    static_region_rows_ = 0;
  } else {
    const auto used = [](int count, int capacity) {
      return static_cast<std::size_t>(std::clamp(count, 0, capacity));
    };
    const auto events = used(data.eventCount, Game::MAX_EVENTS);
    const auto event_strings = used(data.eventStringCount, Game::MAX_EVENT_STRINGS);
    const auto shapes = used(data.shapeCount, Game::MAX_SHAPES);
    const auto commands = used(data.commandCount, Game::MAX_COMMANDS);
    const auto unit_commands = used(data.unitCommandCount, Game::MAX_UNIT_COMMANDS);
    zero_between(0, offsetof(Game, units));
    zero_between(offsetof(Game, unitArray), keep_map ? offsetof(Game, mapWidth) : offsetof(Game, getGroundHeight));
    zero_between(offsetof(Game, isVisible), offsetof(Game, mapTileRegionId));
    if (!keep_map) zero_between(offsetof(Game, regionCount), offsetof(Game, regions));
    zero_between(keep_map ? offsetof(Game, isInGame) : offsetof(Game, startLocationCount), offsetof(Game, events));
    zero_game_data(data, offsetof(Game, events), events * sizeof(Game::events[0]));
    zero_between(offsetof(Game, eventStringCount), offsetof(Game, eventStrings));
    zero_game_data(data, offsetof(Game, eventStrings), event_strings * sizeof(Game::eventStrings[0]));
    zero_between(offsetof(Game, stringCount), offsetof(Game, strings));
    zero_between(offsetof(Game, shapeCount), offsetof(Game, shapes));
    zero_game_data(data, offsetof(Game, shapes), shapes * sizeof(Game::shapes[0]));
    zero_between(offsetof(Game, commandCount), offsetof(Game, commands));
    zero_game_data(data, offsetof(Game, commands), commands * sizeof(Game::commands[0]));
    zero_between(offsetof(Game, unitCommandCount), offsetof(Game, unitCommands));
    zero_game_data(data, offsetof(Game, unitCommands), unit_commands * sizeof(Game::unitCommands[0]));
    zero_between(offsetof(Game, unitSearchSize), sizeof(Game));
  }
  reused_data_ = &data;
  force_full_clear_ = false;
  data.client_version = static_cast<int>(kClientVersion);
  data.revision = kBwapiRevision;
  data.isDebug = false;
  data.instanceID = instance_id;
  data.hasLatCom = has_lat_com;
  data.hasGUI = has_gui;
  std::copy(flags.begin(), flags.end(), std::begin(data.flags));
  std::fill(std::begin(data.unitArray), std::end(data.unitArray), -1);
  std::fill(std::begin(data.selectedUnits), std::end(data.selectedUnits), -1);
  std::fill(std::begin(data.xUnitSearch), std::end(data.xUnitSearch),
            BWAPI::unitFinder{-1, -1});
  std::fill(std::begin(data.yUnitSearch), std::end(data.yUnitSearch),
            BWAPI::unitFinder{-1, -1});
  for (auto& player : data.players) {
    player.startLocationX = BWAPI::TilePositions::None.x;
    player.startLocationY = BWAPI::TilePositions::None.y;
  }
}

void GameDataProjection::leave_match(BWAPI::GameData& data) {
  const bool has_lat_com = data.hasLatCom;
  const bool has_gui = data.hasGUI;
  const int instance_id = data.instanceID;
  std::array<bool, BWAPI::Flag::Max> flags{};
  std::copy(std::begin(data.flags), std::end(data.flags), flags.begin());
  // Server::updateSharedMemory of the menu frame that onGameEnd sends still reads the match's frame count, mouse and
  // the game's own counters.
  const auto frame_count = data.frameCount;
  const auto replay_frame_count = data.replayFrameCount;
  const auto random_seed = data.randomSeed;
  const auto elapsed_time = data.elapsedTime;
  const auto countdown_timer = data.countdownTimer;
  const auto mouse_x = data.mouseX;
  const auto mouse_y = data.mouseY;
  prepare_game_data(data, has_lat_com, has_gui, instance_id, flags, true);
  data.frameCount = frame_count;
  data.replayFrameCount = replay_frame_count;
  data.randomSeed = random_seed;
  data.elapsedTime = elapsed_time;
  data.countdownTimer = countdown_timer;
  data.mouseX = mouse_x;
  data.mouseY = mouse_y;
  last_game_ready_ = false;
  data.isInGame = false;
  data.neutral = -1;
  data.self = -1;
  data.enemy = -1;
  frame_metrics_.leave_match(Bwapi44FrameMetrics::Clock::now());
  data.fps = frame_metrics_.fps();
  data.averageFPS = frame_metrics_.average_fps();
}

void GameDataProjection::start_menu(BWAPI::GameData& data) {
  data.frameCount = 0;
  data.mouseX = BWAPI::Positions::Unknown.x;
  data.mouseY = BWAPI::Positions::Unknown.y;
}

bool GameDataProjection::project(const BwrFrame& frame, BWAPI::GameData& data,
                                 FrameSample& sample, std::string& error,
                                 const Compensate& compensate) {
  if (project_frame(frame, data, sample, error, compensate)) return true;
  force_full_clear_ = true;
  return false;
}

static void read_frame_header(const BwrFrame& frame, FrameSample& sample) {
  sample.game_ready = true;
  sample.match_id = frame.match_id;
  sample.frame = frame.game_frame;
  sample.local_player = frame.local_player < kPlayablePlayerCount ? frame.local_player : -1;
  sample.is_replay = (frame.flags & BWR_FRAME_FLAG_REPLAY) != 0;
  sample.screen_x = sample.screen_y = 0;
  if (frame.viewport != nullptr && frame.viewport->rows > 0 && known(frame.viewport->x[0]) &&
      known(frame.viewport->y[0])) {
    sample.screen_x = frame.viewport->x[0];
    sample.screen_y = frame.viewport->y[0];
  }
  if (frame.game != nullptr && frame.game->rows > 0 && known(frame.game->paused[0])) {
    sample.paused_known = true;
    sample.paused = frame.game->paused[0] == 1;
  }
}

void GameDataProjection::project_view(const BwrFrame& frame, const FrameSample& sample,
                                      BWAPI::GameData& data) {
  const InputView unknown{BWAPI::Positions::Unknown.x, BWAPI::Positions::Unknown.y, BWAPI::Positions::Unknown.x,
                          BWAPI::Positions::Unknown.y};
  const bool mouse_known = frame.viewport != nullptr && frame.viewport->rows > 0 &&
                           known(frame.viewport->mouse_x[0]) && known(frame.viewport->mouse_y[0]);
  input_view_ = {sample.screen_x, sample.screen_y, mouse_known ? frame.viewport->mouse_x[0] : unknown.mouse_x,
                 mouse_known ? frame.viewport->mouse_y[0] : unknown.mouse_y};
  const InputView& shown = data.flags[BWAPI::Flag::UserInput] ? input_view_ : unknown;
  data.screenX = shown.screen_x;
  data.screenY = shown.screen_y;
  data.mouseX = shown.mouse_x;
  data.mouseY = shown.mouse_y;
}

void GameDataProjection::project_view(const BwrFrame& frame, BWAPI::GameData& data) {
  FrameSample sample;
  read_frame_header(frame, sample);
  project_view(frame, sample, data);
}

// isFlagEnabled reads CompleteMapInformation true once the match end was called, and indexToUnit then gives every live unit.
void GameDataProjection::reveal_all_units(BWAPI::GameData& data) {
  data.flags[BWAPI::Flag::CompleteMapInformation] = true;
  std::fill(std::begin(data.unitArray), std::end(data.unitArray), -1);
  for (const auto& [slot, id] : array_units_)
    if (slot < static_cast<int>(kMaxUnitArray)) data.unitArray[slot] = id;
}

void GameDataProjection::project_match_end(const BwrFrame& frame, BWAPI::GameData& data) {
  FrameSample sample;
  read_frame_header(frame, sample);
  reveal_all_units(data);
  project_game(frame, sample, data);
  if (frame.players != nullptr) {
    for (std::size_t row = 0; row < frame.players->rows; ++row) {
      const int slot = frame.players->id[row];
      const int id = player_ids_.listed(slot);
      if (id < 0 || slot >= static_cast<int>(kPlayablePlayerCount) || !known(frame.players->victory[row]))
        continue;
      data.players[id].isVictorious = is_victorious_state(frame.players->victory[row]);
      data.players[id].isDefeated = is_defeated_state(frame.players->victory[row]);
    }
  }
  project_map(frame, sample, data);
  record_match_frame(data, data.frameCount);
}

bool GameDataProjection::read_sample(const BwrFrame& frame,
                                     const std::array<bool, BWAPI::Flag::Max>& flags,
                                     FrameSample& sample, std::string& error) {
  sample.units.clear();
  sample.nuke_detects.clear();
  sample.units_unread = frame.units == nullptr;
  read_frame_header(frame, sample);

  if ((sample.match_started || pool_slots_ == 0) && frame.game != nullptr &&
      frame.game->rows > 0 && known(frame.game->unit_slots[0]) &&
      frame.game->unit_slots[0] > 0)
    pool_slots_ = frame.game->unit_slots[0];
  if (sample.match_started) {
    forget_match();
    force_full_clear_ = true;
  }
  if (sample.local_player >= 0)
    local_player_seen_ = sample.local_player;
  else if (!sample.is_replay && (frame.flags & BWR_FRAME_FLAG_OBSERVER) == 0)
    sample.local_player = local_player_seen_;

  const BwrUnits* units = frame.units;
  if (units == nullptr) return true;

  ++frame_epoch_;
  if (frame.render != nullptr)
    for (std::size_t row = 0; row < frame.render->rows; ++row) {
      const std::uint64_t id = frame.render->unit[row];
      if (id == 0 || !known(id)) continue;
      const auto slot = engine_slot(id);
      cover_slot(slot);
      sprite_stamp_[slot] = frame_epoch_;
      sprite_bits_[slot] = frame.render->visible_to[row];
      sprite_animation_[slot] = frame.render->animation[row];
      sprite_frame_set_[slot] = frame.render->frame_set[row];
    }
  if (frame.selection != nullptr)
    for (std::size_t row = 0; row < frame.selection->rows; ++row) {
      const std::uint64_t id = frame.selection->unit[row];
      if (id == 0 || !known(id)) continue;
      const auto slot = engine_slot(id);
      cover_slot(slot);
      selected_stamp_[slot] = frame_epoch_;
    }

  const bool complete_map = flags[BWAPI::Flag::CompleteMapInformation];
  const bool first_frame_known = frame.initial_units != nullptr && frame.initial_units->rows != 0;
  if (sample.match_started && first_frame_known) number_initial_units(*frame.initial_units);
  sample.units.reserve(units->rows);
  for (std::size_t row = 0; row < units->rows; ++row) {
    const int type = units->unit_type[row];
    const int owner = units->owner[row];
    if (type >= BWAPI::UnitTypes::Enum::MAX || owner >= static_cast<int>(kMaxPlayers)) continue;
    const std::uint64_t engine_id = units->id[row];
    if (engine_id == 0) continue;
    const auto slot = engine_slot(engine_id);
    // Turret sub-units are addressable by slot: damage-dealer cooldowns read the turret's row.
    cover_slot(slot);
    row_stamp_[slot] = frame_epoch_;
    row_index_[slot] = row;
    if (is_bwapi_subunit_type(type)) continue;
    if (is_docked_scarab(type, units->transport[row])) continue;
    if (pool_slots_ != 0 && slot >= pool_slots_) continue;
    if (give_unit_id(slot, engine_id) < 0) continue;
    UnitSample unit;
    unit.row = row;
    unit.id = slot_unit_id_[slot];
    unit.engine_id = engine_id;
    unit.owner = owner;
    unit.order = units->order[row];
    unit.type = public_unit_type(type, unit.order, units->train_queue_0[row]);
    unit.x = units->x[row];
    unit.y = units->y[row];
    unit.raw_completed = units->raw_completed[row] != 0;
    unit.selected = selection_has(slot);
    std::uint16_t bits = 0;
    const bool sprite_known = sprite_visibility(slot, bits) && known(bits);
    if (sample.is_replay) {
      if (sprite_known) {
        unit.visible_known = true;
        unit.visible = bits != 0;
      }
    } else if (sample.local_player >= 0) {
      unit.visible_known = true;
      // A unit with a sprite is always visible and detected to its owner; without one it is hidden even from its owner.
      const bool has_sprite = sprite_known || frame.render == nullptr;
      const SelfView view = owner == sample.local_player && has_sprite
                                ? SelfView{true, true}
                                : self_view(frame, row, sprite_known, bits, sample.local_player);
      unit.visible = view.visible;
      unit.detected = view.detected;
    }
    unit.accessible = unit_is_accessible(unit, sample.local_player, sample.is_replay,
                                         complete_map, sample.match_started);
    frame_access_[slot] = static_cast<std::uint8_t>(unit.accessible ? 2 : 1);
    sample.units.push_back(unit);
  }
  // Server::onMatchStart: the first update's unit vector covers every live unit, published or not.
  if (sample.match_started && !first_frame_known) initial_unit_count_ = next_id_;
  for (const int id : active_unit_ids_) {
    const std::uint64_t engine_id = engine_unit_id(id);
    if (engine_id == 0) continue;  // already ended by a slot reuse
    const auto slot = engine_slot(engine_id);
    if (slot < slot_life_.size() && slot_life_[slot] == engine_id &&
        row_stamp_[slot] == frame_epoch_)
      continue;
    if (slot < slot_life_.size() && slot_life_[slot] == engine_id) {
      slot_life_[slot] = 0;
      slot_unit_id_[slot] = -1;
    }
    unit_engine_id_[static_cast<std::size_t>(id)] = 0;
  }
  active_unit_ids_.clear();
  active_unit_ids_.reserve(sample.units.size());
  for (const auto& unit : sample.units) active_unit_ids_.push_back(unit.id);

  // Beyond 1700 rows the slot allocator's eviction order leaves units without an index.
  request_scratch_.clear();
  request_rows_.clear();
  for (std::size_t index = 0; index < sample.units.size(); ++index) {
    const auto& unit = sample.units[index];
    const auto ordinal = engine_slot(unit.engine_id);
    if (pool_slots_ != 0 && ordinal >= pool_slots_) continue;
    request_scratch_.push_back({static_cast<std::uint32_t>(ordinal),
                                ClassifyCunitSlotTier(unit.owner, unit.type, sample.local_player,
                                                      unit.visible_known && unit.visible),
                                unit.engine_id});
    request_rows_.push_back(index);
  }
  if (!unit_slots_->assign(request_scratch_, slot_scratch_, error)) return false;
  array_units_.clear();
  for (std::size_t i = 0; i < request_rows_.size(); ++i) {
    auto& unit = sample.units[request_rows_[i]];
    unit.unit_index = slot_scratch_[i].slot;
    if (unit.unit_index >= 0) array_units_.emplace_back(unit.unit_index, unit.id);
    // BWAPI UnitTarget: (unitArray index + 1) | uniqueness << 11.
    unit.replay_id = slot_scratch_[i].slot >= 0
        ? static_cast<int>((static_cast<std::uint32_t>(slot_scratch_[i].slot) + 1u) |
                           (slot_scratch_[i].uniqueness << 11))
        : 0;
  }
  return true;
}

void GameDataProjection::project_game(const BwrFrame& frame, const FrameSample& sample,
                                      BWAPI::GameData& data) {
  data.isInGame = true;
  data.frameCount = frame.game_frame > static_cast<std::uint32_t>(std::numeric_limits<int>::max())
                        ? std::numeric_limits<int>::max()
                        : static_cast<int>(frame.game_frame);
  data.isReplay = sample.is_replay;

  const BwrGame* game = frame.game;
  const bool has_game = game != nullptr && game->rows > 0;
  if (has_game) {
    if (!sample.is_replay && known(game->game_type[0])) {
      data.gameType = game->game_type[0];
    }
    const auto multiplayer = game->multiplayer[0];
    if (multiplayer <= 1) {
      data.isMultiplayer = multiplayer == 1;
    }
    const auto battle_net = game->battle_net[0];
    if (battle_net <= 1) {
      data.isBattleNet = battle_net == 1;
    }
    if (sample.paused_known) {
      data.isPaused = sample.paused;
    }
    project_latency_frames(frame, data);
    project_latency(frame, data);
    if (known(game->elapsed_seconds[0])) {
      data.elapsedTime = game->elapsed_seconds[0];
    }
    if (known(game->random_seed[0])) {
      data.randomSeed = game->random_seed[0];
    }
    if (!derive_replay_frame_count(data) && known(game->replay_frames[0])) {
      data.replayFrameCount = static_cast<std::int32_t>(game->replay_frames[0]);
    }
    if (known(game->countdown_seconds[0])) {
      data.countdownTimer = static_cast<int>(
          std::min<std::uint32_t>(game->countdown_seconds[0], std::numeric_limits<int>::max()));
    }
    const auto field = [&](const BwrText& cell) { return std::string_view(game->text + cell.offset, cell.length); };
    const auto text = [&](auto& destination, std::string_view source) {
      if (source.empty()) return;
      copy_ansi(destination, sizeof(destination), source);
    };
    const std::string_view path = field(game->map_path[0]);
    const std::string& install = install_path();
    const bool below_install = !install.empty() && path.substr(0, install.size()) == install;
    text(data.mapFileName, field(game->map_file[0]));
    text(data.mapPathName, below_install ? path.substr(install.size()) : path);
    text(data.mapName, field(game->map_title[0]));
    // Map::calculateMapHash: the map file's SHA-1, else that of its scenario.chk, else the error text it leaves.
    if (!map_hash_tried_ && !path.empty()) {
      map_hash_tried_ = true;
      const std::string_view file = field(game->map_sha1[0]);
      const std::string_view scenario = field(game->scenario_sha1[0]);
      map_hash_ = std::string(!file.empty() ? file : !scenario.empty() ? scenario : std::string_view(kMapCannotBeOpened));
    }
  }
  // getLatency: one category in single player; a network match takes the game's setting, and a setting outside 0..2 is Low.
  {
    using L = BWAPI::Latency::Enum;
    const L lan[3] = {L::LanLow, L::LanMedium, L::LanHigh};
    const L battlenet[3] = {L::BattlenetLow, L::BattlenetMedium, L::BattlenetHigh};
    const auto setting = has_game && game->latency[0] <= 2 ? game->latency[0] : 0;
    data.latency = !data.isMultiplayer ? L::SinglePlayer : (data.isBattleNet ? battlenet : lan)[setting];
  }
  if (!map_hash_.empty()) {
    const std::size_t count = std::min(map_hash_.size(), sizeof(data.mapHash) - 1);
    std::memcpy(data.mapHash, map_hash_.data(), count);
    data.mapHash[count] = '\0';
  }

  project_view(frame, sample, data);

  // Server::onMatchStart: the four teams (IDs 0..3), then the neutral force (ID 4); the Client's getForces skips ID 0.
  data.forceCount = kForceCount;
  if (frame.forces != nullptr) {
    for (std::size_t row = 0; row < frame.forces->rows; ++row) {
      const std::uint8_t team = frame.forces->id[row];
      if (team < 1 || team > kTeamCount) continue;
      auto& name = data.forces[force_of_team(team)].name;
      const BwrText& cell = frame.forces->name[row];
      copy_ansi(name, sizeof(name), std::string_view(frame.forces->text + cell.offset, cell.length));
    }
  }

  if (data.flags[BWAPI::Flag::UserInput] && frame.selection != nullptr && frame.units != nullptr) {
    int count = 0;
    for (std::size_t row = 0; row < frame.selection->rows && count < 12; ++row) {
      const std::uint64_t id = frame.selection->unit[row];
      if (id == 0) continue;
      const auto slot = engine_slot(id);
      if (slot >= frame_access_.size() || frame_access_[slot] != 2) continue;
      if (slot >= slot_life_.size() || slot_life_[slot] != id) continue;
      data.selectedUnits[count++] = slot_unit_id_[slot];
    }
    data.selectedUnitCount = count;
  }
}

bool GameDataProjection::project_frame(const BwrFrame& frame, BWAPI::GameData& data,
                                       FrameSample& sample, std::string& error,
                                       const Compensate& compensate) {
  const auto frame_observed_at = Bwapi44FrameMetrics::Clock::now();
  const bool has_lat_com = data.hasLatCom;
  const bool has_gui = data.hasGUI;
  const int instance_id = data.instanceID;
  std::array<bool, BWAPI::Flag::Max> flags{};
  std::copy(std::begin(data.flags), std::end(data.flags), flags.begin());
  sample.match_started = !match_present_ || frame.match_id != match_id_ || !last_game_ready_;
  // initializeData clears every flag on a new match; GameEvents enables all of them for replay playback.
  if (sample.match_started) flags.fill((frame.flags & BWR_FRAME_FLAG_REPLAY) != 0);
  if (!read_sample(frame, flags, sample, error)) return false;
  prepare_game_data(data, has_lat_com, has_gui, instance_id, flags);

  match_present_ = true;
  match_id_ = frame.match_id;
  last_game_ready_ = true;
  data.initialUnitCount = initial_unit_count_ >= 0 ? initial_unit_count_ : 0;
  data.self = -1;
  data.enemy = -1;
  data.neutral = -1;

  project_game(frame, sample, data);
  project_players(frame, sample, data);
  project_start_locations(frame, data);
  if (!sample.units_unread) project_units(frame, sample, data, compensate);
  project_map(frame, sample, data);
  project_bullets(frame, sample, data);
  project_nukes(frame, sample, data);
  sample.players = player_ids_;
  sample.left_game = left_game_;

  // A frame without Units leaves every unit as the last one held it.
  if (!sample.units_unread) {
    if (unit_accessible_.size() < static_cast<std::size_t>(next_id_)) unit_accessible_.resize(next_id_, 0);
    if (published_scratch_.size() < static_cast<std::size_t>(next_id_)) published_scratch_.resize(next_id_, 0);
    for (const auto& source : sample.units) {
      published_scratch_[source.id] = source.accessible ? 2 : 1;
      if (source.accessible && unit_accessible_[source.id] == 0) {
        unit_accessible_[source.id] = 1;
        accessible_ids_.push_back(source.id);
      }
    }
    std::size_t kept = 0;
    for (const int id : accessible_ids_) {
      if (published_scratch_[id] == 2) {
        accessible_ids_[kept++] = id;
        continue;
      }
      // A unit that evades alive got the inaccessible defaults with its row; a destroyed one keeps its last frame's data except exists and
      // selection, so onUnitDestroy still sees its type and owner.
      if (published_scratch_[id] == 0) {
        data.units[id].exists = false;
        data.units[id].isSelected = false;
      }
      unit_accessible_[id] = 0;
    }
    accessible_ids_.resize(kept);
    for (const auto& source : sample.units) published_scratch_[source.id] = 0;
  }
  project_player_races(frame, data);

  record_match_frame(data, data.frameCount, frame_observed_at);
  return true;
}

// A Ghost remembers its NukePaint target; while it holds NukeTrack the target is a nuke dot when visible, and the first NukeTrack frame raises NukeDetect.
void GameDataProjection::project_nukes(const BwrFrame& frame, FrameSample& sample,
                                       BWAPI::GameData& data) {
  sample.nuke_detects.clear();
  if (frame.units == nullptr) return;
  const BwrUnits& t = *frame.units;
  const bool complete_map = data.flags[BWAPI::Flag::CompleteMapInformation];
  const auto visible = [&](int x, int y) {
    const int tile_x = x / 32;
    const int tile_y = y / 32;
    return x >= 0 && y >= 0 && tile_x < data.mapWidth && tile_y < data.mapHeight &&
           data.isVisible[tile_x][tile_y];
  };
  const int kMaxNukeDots = static_cast<int>(sizeof(data.nukeDots) / sizeof(data.nukeDots[0]));
  int dots = 0;
  for (const auto& unit : sample.units) {
    if (unit.type != BWAPI::UnitTypes::Enum::Terran_Ghost) continue;
    auto& track = unit_track(unit.id);
    if ((unit.order == BWAPI::Orders::Enum::NukePaint ||
         unit.order == BWAPI::Orders::Enum::CastNuclearStrike) &&
        known(t.order_target_x[unit.row]) && known(t.order_target_y[unit.row])) {
      track.nuke_x = t.order_target_x[unit.row];
      track.nuke_y = t.order_target_y[unit.row];
    }
    if (unit.order != BWAPI::Orders::Enum::NukeTrack) {
      track.nuke_detected = false;
      continue;
    }
    const bool seen = complete_map || visible(track.nuke_x, track.nuke_y);
    if (seen && dots < kMaxNukeDots) {
      data.nukeDots[dots].x = track.nuke_x;
      data.nukeDots[dots].y = track.nuke_y;
      ++dots;
    }
    if (!track.nuke_detected) {
      track.nuke_detected = true;
      sample.nuke_detects.emplace_back(seen ? track.nuke_x : BWAPI::Positions::Unknown.x,
                                       seen ? track.nuke_y : BWAPI::Positions::Unknown.y);
    }
  }
  data.nukeDotCount = dots;
}

// UnitIDs index the client's fixed 10000 UnitImpl objects and are never reused; -1 once they are all given.
int GameDataProjection::give_unit_id(std::size_t slot, std::uint64_t engine_id) {
  if (slot_life_[slot] == engine_id) return slot_unit_id_[slot];
  if (next_id_ >= static_cast<int>(kMaxUnits)) return -1;
  if (slot_life_[slot] != 0) unit_engine_id_[slot_unit_id_[slot]] = 0;
  slot_life_[slot] = engine_id;
  slot_unit_id_[slot] = next_id_;
  if (static_cast<std::size_t>(next_id_) >= unit_engine_id_.size()) unit_engine_id_.resize(static_cast<std::size_t>(next_id_) + 1, 0);
  unit_engine_id_[next_id_] = engine_id;
  return next_id_++;
}

// GameUnits.cpp gives every unit alive at the match's first frame its ID then, in the order the game holds them, and
// saveInitialState fixes the neutral ones as the static units; a server that starts later gives the same IDs first.
void GameDataProjection::number_initial_units(const BwrInitialUnits& units) {
  static_units_.clear();
  for (std::size_t row = 0; row < units.rows; ++row) {
    const int type = units.unit_type[row];
    const int owner = units.owner[row];
    const std::uint64_t engine_id = units.unit[row];
    if (type >= BWAPI::UnitTypes::Enum::MAX || owner >= static_cast<int>(kMaxPlayers) || engine_id == 0) continue;
    const auto slot = engine_slot(engine_id);
    cover_slot(slot);
    if (is_bwapi_subunit_type(type) || (pool_slots_ != 0 && slot >= pool_slots_)) continue;
    const int id = give_unit_id(slot, engine_id);
    if (id < 0 || owner != static_cast<int>(kNeutralPlayerId)) continue;
    const BWAPI::UnitType unit_type(public_unit_type(type, 0, BWAPI::UnitTypes::Enum::None));
    static_units_.push_back({id, unit_type, units.x[row], units.y[row], points_from_raw(units.hit_points[row]),
                             unit_type.isResourceContainer() ? units.resources[row] : 0});
  }
  initial_unit_count_ = next_id_;
}

void GameDataProjection::write_static_units(Bwapi44Module::ModuleChannel& channel, bool module) const {
  channel.static_units_known = module && initial_unit_count_ >= 0 && !static_units_.empty() ? 1 : 0;
  channel.static_unit_count = 0;
  if (channel.static_units_known == 0) return;
  const std::size_t count = std::min(static_units_.size(), std::size(channel.static_units));
  std::copy_n(static_units_.begin(), count, channel.static_units);
  channel.static_unit_count = static_cast<std::int32_t>(count);
}

}
