#include "module_host.h"

#include "inaccessible_unit.h"
#include "latency_command.h"
#include "module_channel.h"
#include "module_check.h"
#include "text.h"

#include <BWAPI/Client/Client.h>

#include <algorithm>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <exception>
#include <fstream>
#include <initializer_list>
#include <iostream>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace BWAPI {

extern const SIZE_T bwrapi_game_data_mapping_size = BWRAPI::Bwapi44Module::kGameDataMappingSize;

Game* bwrapi_new_game(GameData* data) { return new BWRAPI::Bwapi44Module::ModuleGame(data); }

Force bwrapi_force_of_player(int force) {
  return static_cast<const BWRAPI::Bwapi44Module::ModuleGame*>(BroodwarPtr)->force_of_player(force);
}

// BWAPI.dll runs every event of a command when GameImpl::addToCommandBuffer takes it; the buffer itself is the server's.
void bwrapi_issue_latency_compensation(const UnitCommand& command) {
  if (BWRAPI::Bwapi44Module::journaling != nullptr) BWRAPI::Bwapi44Module::journaling->journal(command);
  static std::vector<std::vector<Command>> buffer;
  std::move(Command{command}).insertIntoCommandBuffer(buffer);
  for (auto& frame : buffer) frame.clear();
}

void bwrapi_note_game_command(GameData& data) { BWRAPI::Bwapi44Module::note_game_command(data); }

int bwrapi_player_row(Player player) {
  return static_cast<const BWRAPI::Bwapi44Module::ModuleGame*>(BroodwarPtr)->player_row(player);
}

// BWAPI.dll fixes the initial values and the static units at the match's first frame, which the server keeps for a module:
// GameImpl::onMatchStart saves the initial state of those units from their first-frame values, shown for the while.
void bwrapi_show_initial_units(GameData& data, bool begin) {
  struct Kept {
    int id, type, x, y, hit_points, resources;
  };
  static std::vector<Kept> kept;
  const BWRAPI::Bwapi44Module::ModuleChannel& channel = BWRAPI::Bwapi44Module::module_channel(data);
  if (!begin) {
    for (const Kept& unit : kept) {
      UnitData& shown = data.units[unit.id];
      std::tie(shown.type, shown.positionX, shown.positionY, shown.hitPoints, shown.resources) =
          std::tie(unit.type, unit.x, unit.y, unit.hit_points, unit.resources);
    }
    kept.clear();
    return;
  }
  kept.clear();
  if (channel.static_units_known == 0) return;
  const int count = std::clamp(channel.static_unit_count, 0, static_cast<int>(std::size(channel.static_units)));
  for (int at = 0; at < count; ++at) {
    const BWRAPI::Bwapi44Module::StaticUnit& unit = channel.static_units[at];
    if (unit.id < 0 || unit.id >= data.initialUnitCount || unit.id >= static_cast<int>(std::size(data.units))) continue;
    UnitData& shown = data.units[unit.id];
    kept.push_back({unit.id, shown.type, shown.positionX, shown.positionY, shown.hitPoints, shown.resources});
    std::tie(shown.type, shown.positionX, shown.positionY, shown.hitPoints, shown.resources) =
        std::tie(unit.type, unit.x, unit.y, unit.hit_points, unit.resources);
  }
}

void bwrapi_static_units(GameData& data, Unitset& minerals, Unitset& geysers, Unitset& neutrals) {
  const BWRAPI::Bwapi44Module::ModuleChannel& channel = BWRAPI::Bwapi44Module::module_channel(data);
  if (channel.static_units_known == 0) return;
  minerals.clear();
  geysers.clear();
  neutrals.clear();
  const int count = std::clamp(channel.static_unit_count, 0, static_cast<int>(std::size(channel.static_units)));
  for (int at = 0; at < count; ++at) {
    const BWRAPI::Bwapi44Module::StaticUnit& unit = channel.static_units[at];
    const Unit object = BroodwarPtr->getUnit(unit.id);
    if (object == nullptr) continue;
    neutrals.insert(object);
    if (UnitType(unit.type).isMineralField()) minerals.insert(object);
    else if (unit.type == UnitTypes::Resource_Vespene_Geyser) geysers.insert(object);
  }
}

bool bwrapi_grouped_issue = false;

// GameImpl::issueCommand(Unitset) has checked a unit it groups with canIssueCommandGrouped alone.
bool bwrapi_can_issue_command(const UnitInterface& unit, const UnitCommand& command) {
  return bwrapi_grouped_issue || unit.canIssueCommand(command);
}

}  // namespace BWAPI

namespace BWRAPI::Bwapi44Module {

ModuleGame* journaling = nullptr;

namespace {

using GameInitFn = void(__cdecl*)(BWAPI::Game*);
using NewAIModuleFn = BWAPI::AIModule*(__cdecl*)();
using NewTournamentModuleFn = BWAPI::TournamentModule*(__cdecl*)();

// The game's MoveScreen holds the coordinate to its limit compared unsigned; the command keeps a multiple of 8.
int screen_coordinate(int value, std::int32_t max) {
  return static_cast<int>(std::min(static_cast<std::uint32_t>(std::max(value, 0)), static_cast<std::uint32_t>(max)) & ~7u);
}

// CommandOptimizer::add for a unit GameImpl::issueCommand(Unitset) groups, which is no building.
bool optimizer_takes(int level, const BWAPI::UnitCommand& command) {
  namespace T = BWAPI::UnitCommandTypes::Enum;
  const int type = command.getType().getID();
  if (level == 0 || command.isQueued() || type >= T::None) return false;
  if (type == T::Build_Addon || type == T::Land || type == T::Build || type == T::Place_COP || type == T::Research ||
      type == T::Upgrade)
    return false;
  const BWAPI::TechType tech = command.getTechType();
  if (level < 4 && type == T::Use_Tech_Unit &&
      (tech == BWAPI::TechTypes::Archon_Warp || tech == BWAPI::TechTypes::Dark_Archon_Meld))
    return false;
  return level > 2 || (type != T::Attack_Move && type != T::Move && type != T::Patrol && type != T::Right_Click_Position &&
                       type != T::Set_Rally_Position && type != T::Unload_All_Position && type != T::Use_Tech_Position);
}

// An exception from the bot ends the process, as in the official server; the server's frame callbacks would catch it and only drop the client.
template <typename Call>
void call_bot(Call&& call) {
  try {
    call();
  } catch (const std::exception& exception) {
    std::cerr << "[bwapi44] bot exception: " << exception.what() << std::endl;
    std::terminate();
  } catch (...) {
    std::cerr << "[bwapi44] bot exception that is not a std::exception" << std::endl;
    std::terminate();
  }
}

std::string missing_exports(std::initializer_list<std::pair<const char*, bool>> exports) {
  std::string missing;
  for (const auto& [name, present] : exports) {
    if (present) continue;
    if (!missing.empty()) missing += " and ";
    missing += name;
  }
  return missing;
}

// Names the protected members of Interface<T>, which BWAPI.dll's GameImpl reaches as a friend.
template <typename T>
struct InterfaceMembers : T {
  using BWAPI::Interface<T>::clientInfo;
  using BWAPI::Interface<T>::interfaceEvents;
  using BWAPI::Interface<T>::updateEvents;
};

template <typename T>
void run_events(T* object) {
  (object->*&InterfaceMembers<T>::updateEvents)();
}

template <typename T>
void forget_events(T* object) {
  (object->*&InterfaceMembers<T>::interfaceEvents).clear();
}

template <typename T>
void forget(T* object) {
  (object->*&InterfaceMembers<T>::clientInfo).clear();
  forget_events(object);
}

}  // namespace

ClientGlobals::ClientGlobals(BWAPI::GameData* data, BWAPI::Game* game)
    : data_(BWAPI::BWAPIClient.data), game_(BWAPI::BroodwarPtr) {
  BWAPI::BWAPIClient.data = data;
  BWAPI::BroodwarPtr = game;
}

ClientGlobals::~ClientGlobals() {
  BWAPI::BWAPIClient.data = data_;
  BWAPI::BroodwarPtr = game_;
}

void client_update(BWAPI::GameImpl& game, const BWAPI::GameData& data) {
  const int count = std::clamp(data.eventCount, 0, BWAPI::GameData::MAX_EVENTS);
  for (int index = 0; index < count; ++index) {
    const BWAPI::EventType::Enum type = data.events[index].type;
    if (type == BWAPI::EventType::MatchStart) game.onMatchStart();
    if (type == BWAPI::EventType::MatchFrame || type == BWAPI::EventType::MenuFrame) game.onMatchFrame();
  }
  if (game.inGame && !data.isInGame) game.onMatchEnd();
}

ModuleSlotPlayer::ModuleSlotPlayer(BWAPI::PlayerData* data, int slot) : BWAPI::PlayerImpl(0), slot_(slot) { self = data; }

void ModuleGame::open_match() {
  forces_.clear();
  teams_.clear();
  slot_players_.clear();
  sorted_frame_ = -1;
  optimizer_level_ = 0;
  split_tiles_ = module_channel(*data_).split_tiles;
  unit_ids_ = &module_channel(*data_).unit_ids;
  const int count = std::clamp(data_->forceCount, 0, static_cast<int>(std::extent_v<decltype(data_->forces)>));
  const int players = std::clamp(data_->playerCount, 0, static_cast<int>(std::extent_v<decltype(data_->players)>));
  const int neutral_force = count - 1;
  for (int id = 0; id < count; ++id) {
    BWAPI::Playerset members;
    for (int player = 0; player < players; ++player)
      if (data_->players[player].force == id && (id == neutral_force) == (player == data_->neutral))
        members.insert(getPlayer(player));
    const char* name = data_->forces[id].name;
    forces_.push_back(
        std::make_unique<ModuleForce>(std::string(name, strnlen(name, sizeof(data_->forces[id].name))), std::move(members)));
    if (id != neutral_force) teams_.insert(forces_.back().get());
  }
  ModuleChannel& channel = module_channel(*data_);
  for (int slot = 0; slot < static_cast<int>(std::extent_v<decltype(channel.slot_listed)>); ++slot)
    if (channel.slot_listed[slot] != 0) slot_players_.push_back(std::make_unique<ModuleSlotPlayer>(&channel.slot_players[slot], slot));
}

void ModuleGame::close_match() {
  restore_retired_units();
  clientInfo.clear();
  interfaceEvents.clear();
  for (int id = 0; id < static_cast<int>(std::extent_v<decltype(data_->players)>); ++id) forget(GameImpl::getPlayer(id));
  for (const auto& player : slot_players_) forget(static_cast<BWAPI::Player>(player.get()));
  for (int id = 0; id < static_cast<int>(std::extent_v<decltype(data_->units)>); ++id) forget(GameImpl::getUnit(id));
  teams_.clear();
  forces_.clear();
  allies_.clear();
  enemies_.clear();
  observers_.clear();
  sorted_frame_ = -1;
}

void ModuleGame::process_interface_events() {
  updateEvents();
  for (const BWAPI::Unit unit : getAllUnits()) unit->exists() ? run_events(unit) : forget_events(unit);
  for (const BWAPI::Force force : teams_) static_cast<ModuleForce*>(force)->run_events();
  for (const BWAPI::Bullet bullet : getBullets()) bullet->exists() ? run_events(bullet) : forget_events(bullet);
  for (const BWAPI::Region region : getAllRegions()) run_events(region);
  for (const BWAPI::Player player : getPlayers()) run_events(player);
}

// Once a frame, so a set stays whole while a module walks it.
void ModuleGame::sort_players() {
  if (sorted_frame_ == getFrameCount()) return;
  sorted_frame_ = getFrameCount();
  allies_.clear();
  enemies_.clear();
  observers_.clear();
  const BWAPI::Player me = self();
  if (me == nullptr) return;
  BWAPI::Playerset left_now;
  for (const BWAPI::Event& event : getEvents())
    if (event.getType() == BWAPI::EventType::PlayerLeft) left_now.insert(event.getPlayer());
  const auto sort = [&](BWAPI::Player player) {
    if ((player->leftGame() && left_now.count(player) == 0) || player->isDefeated() || player == me) return;
    if (me->isAlly(player)) allies_.insert(player);
    if (me->isEnemy(player)) enemies_.insert(player);
    if (player->isObserver()) observers_.insert(player);
  };
  for (const BWAPI::Player player : getPlayers()) sort(player);
  for (const auto& player : slot_players_) sort(player.get());
}

BWAPI::Playerset& ModuleGame::allies() {
  sort_players();
  return allies_;
}

BWAPI::Playerset& ModuleGame::enemies() {
  sort_players();
  return enemies_;
}

BWAPI::Playerset& ModuleGame::observers() {
  sort_players();
  return observers_;
}

BWAPI::Player ModuleGame::getPlayer(int id) const {
  return id >= 0 && id < data_->playerCount ? GameImpl::getPlayer(id) : nullptr;
}

BWAPI::Unit ModuleGame::getUnit(int id) const { return id >= 0 && id < *unit_ids_ ? GameImpl::getUnit(id) : nullptr; }

int ModuleGame::player_row(BWAPI::Player player) const {
  for (int id = 0; id < data_->playerCount; ++id)
    if (GameImpl::getPlayer(id) == player) return id;
  for (const auto& slot_player : slot_players_)
    if (slot_player.get() == player) return kSlotPlayerIds + slot_player->slot();
  return -1;
}

BWAPI::Force ModuleGame::force_of_player(int force) const {
  return static_cast<std::size_t>(force) < forces_.size() ? forces_[static_cast<std::size_t>(force)].get() : nullptr;
}

void ModuleGame::retire_destroyed_units() {
  for (const BWAPI::Event& event : getEvents()) {
    if (event.getType() != BWAPI::EventType::UnitDestroy || event.getUnit() == nullptr) continue;
    BWAPI::Unit unit = event.getUnit();
    auto& [object, copy] = retired_.emplace_back(static_cast<BWAPI::UnitImpl*>(unit), *static_cast<BWAPI::UnitImpl*>(unit)->self);
    reset_inaccessible_unit(copy, data_->neutral);
    object->self = &copy;
    forget(unit);
  }
}

void ModuleGame::restore_retired_units() {
  for (const auto& [object, copy] : retired_) object->self = &data_->units[object->getID()];
  retired_.clear();
}

ModuleGame::~ModuleGame() {
  if (journaling == this) journaling = nullptr;
}

void ModuleGame::keep_journal(bool on) {
  journaling = on ? this : nullptr;
  journal_units_.clear();
  journal_players_.clear();
}

// The rows CommandTemp::execute writes: the unit, its target, the unit its build points to and its owner's player.
void ModuleGame::journal(const BWAPI::UnitCommand& command) {
  if (command.unit == nullptr) return;
  const auto keep_unit = [this](int id) {
    if (id < 0 || id >= static_cast<int>(std::extent_v<decltype(data_->units)>)) return;
    for (const auto& kept : journal_units_)
      if (kept.first == id) return;
    journal_units_.emplace_back(id, data_->units[id]);
  };
  const int unit = command.unit->getID();
  keep_unit(unit);
  if (command.target != nullptr) keep_unit(command.target->getID());
  if (unit >= 0 && unit < static_cast<int>(std::extent_v<decltype(data_->units)>)) keep_unit(data_->units[unit].buildUnit);
  const BWAPI::Player owner = command.unit->getPlayer() != nullptr ? command.unit->getPlayer() : self();
  const int player = player_row(owner);
  if (player < 0 || player >= static_cast<int>(std::extent_v<decltype(data_->players)>)) return;
  for (const auto& kept : journal_players_)
    if (kept.first == player) return;
  journal_players_.emplace_back(player, data_->players[player]);
}

void ModuleGame::swap_journal() {
  for (auto& [id, row] : journal_units_) std::swap(data_->units[id], row);
  for (auto& [id, row] : journal_players_) std::swap(data_->players[id], row);
}

void ModuleGame::setTextSize(BWAPI::Text::Size::Enum size) {
  if (size < BWAPI::Text::Size::Small) size = BWAPI::Text::Size::Small;
  if (size > BWAPI::Text::Size::Huge) size = BWAPI::Text::Size::Huge;
  if (!authorize(BWAPI::Tournament::SetTextSize, &size)) return;
  BWAPI::GameImpl::setTextSize(size);
}

void ModuleGame::setGUI(bool enabled) {
  if (!authorize(BWAPI::Tournament::SetGUI, &enabled)) return;
  int frame_skip = enabled ? -1 : kNoGuiFrameSkip;
  const bool frame_skip_allowed = authorize(BWAPI::Tournament::SetFrameSkip, &frame_skip);
  const int command_begin = data_->commandCount;
  BWAPI::GameImpl::setGUI(enabled);
  if (!frame_skip_allowed && data_->commandCount > command_begin)
    data_->commands[data_->commandCount - 1].value2 = 1;
  remember_appended_commands(command_begin);
  // GameImpl::setFrameSkip refuses the -1 of GUI on.
  setLastError(frame_skip_allowed && enabled ? BWAPI::Errors::Invalid_Parameter : BWAPI::Errors::None);
}

bool ModuleGame::issueCommand(const BWAPI::Unitset& units, BWAPI::UnitCommand command) {
  std::vector<int> grouped_commands;
  bool grouped = false;
  for (const BWAPI::Unit unit : units) {
    if (!unit->exists()) continue;
    if (!unit->canIssueCommandGrouped(command)) {
      unit->issueCommand(command);
      continue;
    }
    command.unit = unit;
    const int command_count = data_->unitCommandCount;
    BWAPI::bwrapi_grouped_issue = true;
    const bool issued = unit->issueCommand(command);
    BWAPI::bwrapi_grouped_issue = false;
    if (!issued || data_->unitCommandCount == command_count) continue;
    grouped_commands.push_back(command_count);
    grouped = grouped || !optimizer_takes(optimizer_level_, command);
  }
  ModuleChannel& channel = module_channel(*data_);
  for (const int index : grouped_commands) channel.unit_group_end[index] = data_->unitCommandCount;
  return grouped;
}

const BWAPI::Unitset& ModuleGame::getSelectedUnits() const {
  if (!isFlagEnabled(BWAPI::Flag::UserInput)) {
    setLastError(BWAPI::Errors::Access_Denied);
    return BWAPI::Unitset::none;
  }
  return BWAPI::GameImpl::getSelectedUnits();
}

// BW::getRegionAt: a split tile's mini-tile picks its region, and a plain entry past the 5000 regions is none.
BWAPI::Region ModuleGame::getRegionAt(int x, int y) const {
  setLastError();
  const std::uint16_t entry = BWAPI::Position(x, y) ? data_->mapTileRegionId[x / 32][y / 32] : 0xffff;
  if (BWAPI::Position(x, y) && is_split_entry(entry)) {
    const SplitTile& split = split_tiles_[split_tile_index(entry)];
    return getRegion((split.mini_tile_mask >> ((x & 0x1f) / 8 + (y & 0x1f) / 8 * 4)) & 1 ? split.region2 : split.region1);
  }
  if (entry >= std::extent_v<decltype(data_->regions)>) {
    setLastError(BWAPI::Errors::Invalid_Parameter);
    return nullptr;
  }
  return getRegion(entry);
}

// GameImpl::inScreen: a shape is dropped when all its points lie past one edge of the screen buffer (a Map shape's: the part of the
// map it shows); on map coordinates also when all lie past one edge of the map.
bool ModuleGame::in_screen(BWAPI::CoordinateType::Enum ctype, std::initializer_list<BWAPI::Position> points) const {
  if (!data_->hasGUI) return false;
  const ModuleChannel& channel = module_channel(*data_);
  const bool map = ctype == BWAPI::CoordinateType::Map;
  const int map_width = data_->mapWidth * 32;
  const int map_height = data_->mapHeight * 32;
  const int shift_x = map ? -channel.screen_x : ctype == BWAPI::CoordinateType::Mouse ? channel.mouse_x : 0;
  const int shift_y = map ? -channel.screen_y : ctype == BWAPI::CoordinateType::Mouse ? channel.mouse_y : 0;
  const int limit_x = map ? channel.view_width : channel.screen_width;
  const int limit_y = map ? channel.view_height : channel.screen_height;
  bool left = true, above = true, right = true, below = true;
  bool map_left = true, map_above = true, map_right = true, map_below = true;
  for (const BWAPI::Position& point : points) {
    left = left && point.x + shift_x < 0;
    above = above && point.y + shift_y < 0;
    right = right && point.x + shift_x > limit_x;
    below = below && point.y + shift_y > limit_y;
    map_left = map_left && point.x < 0;
    map_above = map_above && point.y < 0;
    map_right = map_right && point.x >= map_width;
    map_below = map_below && point.y >= map_height;
  }
  const bool outside_map = map && points.size() > 1 && (map_left || map_above || map_right || map_below);
  return !(left || above || right || below || outside_map);
}

void ModuleGame::drawBox(BWAPI::CoordinateType::Enum ctype, int left, int top, int right, int bottom, BWAPI::Color color,
                         bool is_solid) {
  if (in_screen(ctype, {{left, top}, {right, bottom}})) BWAPI::GameImpl::drawBox(ctype, left, top, right, bottom, color, is_solid);
}

void ModuleGame::drawTriangle(BWAPI::CoordinateType::Enum ctype, int ax, int ay, int bx, int by, int cx, int cy,
                              BWAPI::Color color, bool is_solid) {
  if (in_screen(ctype, {{ax, ay}, {bx, by}, {cx, cy}}))
    BWAPI::GameImpl::drawTriangle(ctype, ax, ay, bx, by, cx, cy, color, is_solid);
}

void ModuleGame::drawCircle(BWAPI::CoordinateType::Enum ctype, int x, int y, int radius, BWAPI::Color color, bool is_solid) {
  if (in_screen(ctype, {{x - radius, y - radius}, {x + radius, y + radius}}))
    BWAPI::GameImpl::drawCircle(ctype, x, y, radius, color, is_solid);
}

void ModuleGame::drawEllipse(BWAPI::CoordinateType::Enum ctype, int x, int y, int xrad, int yrad, BWAPI::Color color,
                             bool is_solid) {
  if (in_screen(ctype, {{x - xrad, y - yrad}, {x + xrad, y + yrad}}))
    BWAPI::GameImpl::drawEllipse(ctype, x, y, xrad, yrad, color, is_solid);
}

void ModuleGame::drawDot(BWAPI::CoordinateType::Enum ctype, int x, int y, BWAPI::Color color) {
  if (in_screen(ctype, {{x, y}})) BWAPI::GameImpl::drawDot(ctype, x, y, color);
}

void ModuleGame::drawLine(BWAPI::CoordinateType::Enum ctype, int x1, int y1, int x2, int y2, BWAPI::Color color) {
  if (in_screen(ctype, {{x1, y1}, {x2, y2}})) BWAPI::GameImpl::drawLine(ctype, x1, y1, x2, y2, color);
}

int ModuleGame::getRemainingLatencyTime() const {
  const ModuleChannel& channel = module_channel(*data_);
  if (channel.last_turn_known == 0) return BWAPI::GameImpl::getRemainingLatencyTime();
  return getLatencyTime() - static_cast<int>(GetTickCount() - channel.last_turn_tick);
}

void ModuleGame::setFrameSkip(int frame_skip) {
  BWAPI::GameImpl::setLastError(BWAPI::Errors::None);
  if (!authorize(BWAPI::Tournament::SetFrameSkip, &frame_skip)) return;
  const int command_begin = data_->commandCount;
  BWAPI::GameImpl::setFrameSkip(frame_skip);
  remember_appended_commands(command_begin);
}

void ModuleGame::enableFlag(int flag) {
  setLastError();
  if (getFrameCount() > 0) {
    setLastError(BWAPI::Errors::Access_Denied);
    return;
  }
  if (flag < 0 || flag >= BWAPI::Flag::Max) {
    setLastError(BWAPI::Errors::Invalid_Parameter);
    return;
  }
  if (!authorize(BWAPI::Tournament::EnableFlag, &flag)) return;
  const int command_begin = data_->commandCount;
  BWAPI::GameImpl::enableFlag(flag);
  data_->flags[flag] = true;
  if (flag == BWAPI::Flag::UserInput) show_input(*data_);
  remember_appended_commands(command_begin);
}

void ModuleGame::setScreenPosition(int x, int y) {
  setLastError();
  if (!data_->hasGUI) return;
  BWAPI::GameImpl::setScreenPosition(x, y);
  // The game moves its screen at once, with or without UserInput, and the shapes drawn after it are kept to the new screen.
  ModuleChannel& channel = module_channel(*data_);
  channel.screen_x = screen_coordinate(x, channel.screen_max_x);
  channel.screen_y = screen_coordinate(y, channel.screen_max_y);
  if (!data_->flags[BWAPI::Flag::UserInput]) return;
  data_->screenX = channel.screen_x;
  data_->screenY = channel.screen_y;
}

template <typename Call>
void ModuleGame::forward(Call&& call) {
  const int command_begin = data_->commandCount;
  call();
  remember_appended_commands(command_begin);
}

// The client's vPrintf formats into 256 bytes and its setMap opens the file from this process's own folder, so the line
// goes to the GameData's 1024-byte string as it is.
void ModuleGame::forward_text(BWAPIC::CommandType::Enum type, const char* text) {
  if (data_->stringCount >= BWAPI::GameData::MAX_STRINGS || data_->commandCount >= BWAPI::GameData::MAX_COMMANDS) return;
  const int command_begin = data_->commandCount;
  std::snprintf(data_->strings[data_->stringCount], sizeof(data_->strings[0]), "%s", text);
  note_game_command(*data_);
  data_->commands[data_->commandCount++] = BWAPIC::Command(type, data_->stringCount++);
  remember_appended_commands(command_begin);
}

void ModuleGame::forward_send_text(bool to_allies, const char* format, ...) {
  va_list args;
  va_start(args, format);
  forward([&] { BWAPI::GameImpl::vSendTextEx(to_allies, format, args); });
  va_end(args);
}

void ModuleGame::pauseGame() {
  setLastError();
  if (!authorize(BWAPI::Tournament::PauseGame)) return;
  forward([&] { BWAPI::GameImpl::pauseGame(); });
}

void ModuleGame::resumeGame() {
  setLastError();
  if (!authorize(BWAPI::Tournament::ResumeGame)) return;
  forward([&] { BWAPI::GameImpl::resumeGame(); });
}

void ModuleGame::leaveGame() {
  setLastError();
  if (!authorize(BWAPI::Tournament::LeaveGame)) return;
  forward([&] { BWAPI::GameImpl::leaveGame(); });
}

void ModuleGame::restartGame() {
  if (isMultiplayer()) {
    setLastError(BWAPI::Errors::Invalid_Parameter);
    return;
  }
  setLastError();
  forward([&] { BWAPI::GameImpl::restartGame(); });
}

void ModuleGame::pingMinimap(int x, int y) {
  setLastError();
  forward([&] { BWAPI::GameImpl::pingMinimap(x, y); });
}

void ModuleGame::setLocalSpeed(int speed) {
  if (!authorize(BWAPI::Tournament::SetLocalSpeed, &speed)) return;
  forward([&] { BWAPI::GameImpl::setLocalSpeed(speed); });
}

void ModuleGame::setLatCom(bool enabled) {
  if (!authorize(BWAPI::Tournament::SetLatCom, &enabled)) return;
  forward([&] { BWAPI::GameImpl::setLatCom(enabled); });
}

bool ModuleGame::setMap(const char* map_file_name) {
  if (map_file_name == nullptr || std::strlen(map_file_name) >= kMapNameBytes || map_file_name[0] == '\0')
    return setLastError(BWAPI::Errors::Invalid_Parameter);
  if (!BWRAPI::Bwapi44Tournament::map_file_opens(*data_, map_file_name)) return setLastError(BWAPI::Errors::File_Not_Found);
  if (!authorize(BWAPI::Tournament::SetMap, const_cast<char*>(map_file_name))) return setLastError();
  forward_text(BWAPIC::CommandType::SetMap, map_file_name);
  return setLastError();
}

void ModuleGame::setCommandOptimizationLevel(int level) {
  level = std::clamp(level, 0, 4);
  if (!authorize(BWAPI::Tournament::SetCommandOptimizationLevel, &level)) return;
  optimizer_level_ = level;
  forward([&] { BWAPI::GameImpl::setCommandOptimizationLevel(level); });
}

// vsnprintf into the official 512 bytes, which keeps 510 characters.
void ModuleGame::vPrintf(const char* format, va_list args) {
  if (!data_->hasGUI || format == nullptr) return;
  char buffer[512];
  vsnprintf(buffer, sizeof(buffer) - 1, format, args);
  buffer[sizeof(buffer) - 1] = '\0';
  if (!authorize(BWAPI::Tournament::Printf, buffer)) return;
  forward_text(BWAPIC::CommandType::Printf, buffer);
}

// The official 80-byte buffer holds 78 characters, which the game takes whole.
void ModuleGame::vSendTextEx(bool to_allies, const char* format, va_list args) {
  if (format == nullptr) return;
  char buffer[512];
  vsnprintf(buffer, sizeof(buffer) - 1, format, args);
  buffer[sizeof(buffer) - 1] = '\0';
  buffer[Bwapi44Text::ansi_prefix_length(buffer, std::strlen(buffer), Bwapi44Text::kSendTextLimit)] = '\0';
  if (!authorize(BWAPI::Tournament::SendText, buffer)) return;
  forward_send_text(to_allies, "%s", buffer);
}

bool ModuleGame::authorize(BWAPI::Tournament::ActionID action, void* parameter) {
  if (controller_ == nullptr || tournament_call_) return true;
  tournament_call_ = true;
  bool allowed = true;
  call_bot([&] {
    allowed = BWRAPI::Bwapi44Tournament::authorize_immediate_action(*data_, *controller_, action, parameter,
                                                                    immediate_actions_);
  });
  tournament_call_ = false;
  return allowed;
}

void ModuleGame::remember_appended_commands(int command_begin) {
  for (int index = command_begin; index < data_->commandCount; ++index) immediate_actions_.remember_command(index);
}

void dispatch_event(BWAPI::AIModule& module, const BWAPI::Event& event) {
  switch (event.getType()) {
    case BWAPI::EventType::MatchStart:
      module.onStart();
      break;
    case BWAPI::EventType::MatchEnd:
      module.onEnd(event.isWinner());
      break;
    case BWAPI::EventType::MatchFrame:
      module.onFrame();
      break;
    case BWAPI::EventType::MenuFrame:
      break;
    case BWAPI::EventType::SendText:
      module.onSendText(event.getText());
      break;
    case BWAPI::EventType::ReceiveText:
      module.onReceiveText(event.getPlayer(), event.getText());
      break;
    case BWAPI::EventType::PlayerLeft:
      module.onPlayerLeft(event.getPlayer());
      break;
    case BWAPI::EventType::NukeDetect:
      module.onNukeDetect(event.getPosition());
      break;
    case BWAPI::EventType::UnitDiscover:
      module.onUnitDiscover(event.getUnit());
      break;
    case BWAPI::EventType::UnitEvade:
      module.onUnitEvade(event.getUnit());
      break;
    case BWAPI::EventType::UnitShow:
      module.onUnitShow(event.getUnit());
      break;
    case BWAPI::EventType::UnitHide:
      module.onUnitHide(event.getUnit());
      break;
    case BWAPI::EventType::UnitCreate:
      module.onUnitCreate(event.getUnit());
      break;
    case BWAPI::EventType::UnitDestroy:
      module.onUnitDestroy(event.getUnit());
      break;
    case BWAPI::EventType::UnitMorph:
      module.onUnitMorph(event.getUnit());
      break;
    case BWAPI::EventType::UnitRenegade:
      module.onUnitRenegade(event.getUnit());
      break;
    case BWAPI::EventType::SaveGame:
      module.onSaveGame(event.getText());
      break;
    case BWAPI::EventType::UnitComplete:
      module.onUnitComplete(event.getUnit());
      break;
    default:
      break;
  }
}

ModuleSet::~ModuleSet() { unload(); }

template <typename Call>
void ModuleSet::regular_call(ModuleGame& game, Call&& call) {
  if (controller_ == nullptr) {
    call_bot(call);
    return;
  }
  BWRAPI::Bwapi44Tournament::CallbackBoundary boundary;
  BWRAPI::Bwapi44Tournament::capture_boundary(game.data(), boundary);
  game.begin_regular_callback();
  call_bot(call);
  TournamentCallScope tournament_call(game);
  call_bot([&] {
    BWRAPI::Bwapi44Tournament::gate_regular_output(game.data(), boundary, *controller_, game.immediate_actions());
  });
}

LoadResult ModuleSet::load_tournament(const std::wstring& path, ModuleGame& game) {
  LoadResult result;
  tournament_handle_ = Bwapi44Loader::load_module(BWRAPI::Bwapi44Text::utf8_from_wide(path), result.error);
  if (tournament_handle_ == nullptr) {
    result.status = LoadStatus::LoadFailed;
    return result;
  }
  const auto game_init = reinterpret_cast<GameInitFn>(GetProcAddress(tournament_handle_, "gameInit"));
  const auto new_tournament_ai = reinterpret_cast<NewAIModuleFn>(GetProcAddress(tournament_handle_, "newTournamentAI"));
  const auto new_tournament_module =
      reinterpret_cast<NewTournamentModuleFn>(GetProcAddress(tournament_handle_, "newTournamentModule"));
  if (game_init == nullptr || new_tournament_ai == nullptr || new_tournament_module == nullptr) {
    // Official names only the two creators it lists, and frees the DLL.
    result.status = LoadStatus::ExportsMissing;
    result.missing = missing_exports(
        {{"newTournamentAI", new_tournament_ai != nullptr}, {"newTournamentModule", new_tournament_module != nullptr}});
    FreeLibrary(tournament_handle_);
    tournament_handle_ = nullptr;
    return result;
  }
  call_bot([&] {
    game_init(&game);
    tournament_ai_ = new_tournament_ai();
    controller_ = new_tournament_module();
  });
  game.attach_controller(controller_);
  return result;
}

LoadResult ModuleSet::load_ai(const std::wstring& path, ModuleGame& game) {
  LoadResult result;
  ai_handle_ = Bwapi44Loader::load_module(BWRAPI::Bwapi44Text::utf8_from_wide(path), result.error);
  if (ai_handle_ == nullptr) {
    result.status = LoadStatus::LoadFailed;
    return result;
  }
  const auto game_init = reinterpret_cast<GameInitFn>(GetProcAddress(ai_handle_, "gameInit"));
  const auto new_ai_module = reinterpret_cast<NewAIModuleFn>(GetProcAddress(ai_handle_, "newAIModule"));
  if (game_init == nullptr || new_ai_module == nullptr) {
    result.status = LoadStatus::ExportsMissing;
    result.missing = missing_exports({{"gameInit", game_init != nullptr}, {"newAIModule", new_ai_module != nullptr}});
    return result;
  }
  regular_call(game, [&] {
    game_init(&game);
    ai_ = new_ai_module();
  });
  return result;
}

void ModuleSet::process_event(ModuleGame& game, const BWAPI::Event& event) {
  if (tournament_ai_ == nullptr || controller_ == nullptr) {
    call_bot([&] { dispatch_event(ai(), event); });
    return;
  }
  game.set_last_event_time(0);
  // Time spent judging output is not counted as AI callback time.
  DWORD elapsed = 0;
  regular_call(game, [&] {
    const DWORD started = GetTickCount();
    dispatch_event(ai(), event);
    elapsed = GetTickCount() - started;
  });
  game.set_last_event_time(elapsed);
  TournamentCallScope tournament_call(game);
  call_bot([&] { dispatch_event(*tournament_ai_, event); });
}

void ModuleSet::process_events(ModuleGame& game) {
  for (const BWAPI::Event& event : game.getEvents()) process_event(game, event);
  finish_frame(game);
}

void ModuleSet::finish_frame(ModuleGame& game) {
  bool match_frame = false;
  bool match_end = false;
  for (const BWAPI::Event& event : game.getEvents()) {
    match_frame = match_frame || event.getType() == BWAPI::EventType::MatchFrame;
    match_end = match_end || event.getType() == BWAPI::EventType::MatchEnd;
  }
  if (match_frame && !match_end) regular_call(game, [&] { game.process_interface_events(); });
  game.retire_destroyed_units();
}

void ModuleSet::judge_server_commands(ModuleGame& game, int count, bool in_game) {
  if (controller_ == nullptr || count <= 0) return;
  BWRAPI::Bwapi44Tournament::CallbackBoundary boundary;
  BWRAPI::Bwapi44Tournament::capture_boundary(game.data(), boundary);
  boundary.command_count = 0;
  TournamentCallScope tournament_call(game);
  call_bot([&] {
    BWRAPI::Bwapi44Tournament::gate_regular_output(game.data(), boundary, *controller_, {}, in_game);
  });
}

void ModuleSet::run_tournament_events(ModuleGame& game, bool beside_client) {
  // GameImpl::processEvents times the dummy module's callback, which takes no time.
  if (!beside_client) game.set_last_event_time(0);
  game.keep_journal(beside_client);
  for (const BWAPI::Event& event : game.getEvents()) {
    TournamentCallScope tournament_call(game);
    call_bot([&] { dispatch_event(*tournament_ai_, event); });
  }
  BWRAPI::Bwapi44Tournament::capture_boundary(game.data(), client_boundary_);
  game.swap_journal();
}

void ModuleSet::judge_client(ModuleGame& game, DWORD last_event_time, bool in_game) {
  game.set_last_event_time(last_event_time);
  game.swap_journal();
  {
    TournamentCallScope tournament_call(game);
    call_bot([&] {
      BWRAPI::Bwapi44Tournament::gate_regular_output(game.data(), client_boundary_, *controller_, {}, in_game);
    });
  }
  finish_frame(game);
  game.swap_journal();
}

void ModuleSet::judge_text_sizes(ModuleGame& game, bool grid, bool show_fps) {
  bool match_frame = false;
  for (const BWAPI::Event& event : game.getEvents()) match_frame = match_frame || event.getType() == BWAPI::EventType::MatchFrame;
  if (!match_frame) return;
  call_bot([&] {
    if (game.data().hasGUI)
      for (const bool drawn : {grid, show_fps}) {
        if (!drawn) continue;
        game.setTextSize(BWAPI::Text::Size::Small);
        game.setTextSize(BWAPI::Text::Size::Default);
      }
    game.setTextSize(BWAPI::Text::Size::Default);
  });
  game.begin_regular_callback();
}

void ModuleSet::fire_first_advertisement(ModuleGame& game) {
  if (controller_ == nullptr) return;
  TournamentCallScope tournament_call(game);
  call_bot([&] { controller_->onFirstAdvertisement(); });
}

void ModuleSet::unload() {
  call_bot([&] { delete ai_; });
  ai_ = nullptr;
  if (ai_handle_ != nullptr) FreeLibrary(ai_handle_);
  ai_handle_ = nullptr;
  call_bot([&] {
    delete controller_;
    delete tournament_ai_;
  });
  controller_ = nullptr;
  tournament_ai_ = nullptr;
  if (tournament_handle_ != nullptr) FreeLibrary(tournament_handle_);
  tournament_handle_ = nullptr;
}

void ModuleMatch::open(BWAPI::GameData* data) {
  data_ = data;
  {
    const ClientGlobals constructing(data, nullptr);
    game_ = std::make_unique<ModuleGame>(data);
  }
  const ClientGlobals globals(data, game_.get());
  client_update(*game_, *data);
  updated_ = true;
  game_->open_match();
}

LoadResult ModuleMatch::load_tournament(const std::wstring& path) {
  const ClientGlobals globals(data_, game_.get());
  return modules_.load_tournament(path, *game_);
}

LoadResult ModuleMatch::load_ai(const std::wstring& path) {
  const ClientGlobals globals(data_, game_.get());
  return modules_.load_ai(path, *game_);
}

void ModuleMatch::update() {
  if (!updated_) client_update(*game_, *data_);
  updated_ = true;
}

void ModuleMatch::judge_server_commands() {
  update();
  ModuleChannel& channel = module_channel(*data_);
  modules_.judge_server_commands(*game_, channel.server_commands, channel.in_game != 0);
  channel.server_commands = 0;
}

void ModuleMatch::process_events() {
  const ClientGlobals globals(data_, game_.get());
  judge_server_commands();
  updated_ = false;
  modules_.process_events(*game_);
  const ModuleChannel& channel = module_channel(*data_);
  modules_.judge_text_sizes(*game_, channel.grid != 0, channel.show_fps != 0);
}

void ModuleMatch::tournament_events() {
  const ClientGlobals globals(data_, game_.get());
  judge_server_commands();
  updated_ = false;
  modules_.run_tournament_events(*game_, module_channel(*data_).client_attached != 0);
}

void ModuleMatch::judge() {
  const ClientGlobals globals(data_, game_.get());
  const ModuleChannel& channel = module_channel(*data_);
  modules_.judge_client(*game_, static_cast<DWORD>(channel.last_event_time), channel.in_game != 0);
  modules_.judge_text_sizes(*game_, channel.grid != 0, channel.show_fps != 0);
}

void ModuleMatch::first_advertisement() {
  const ClientGlobals globals(data_, game_.get());
  judge_server_commands();
  modules_.fire_first_advertisement(*game_);
}

void ModuleMatch::close() {
  if (game_ == nullptr) return;
  {
    const ClientGlobals globals(data_, game_.get());
    game_->close_match();
    modules_.unload();
  }
  game_.reset();
  updated_ = false;
}

}  // namespace BWRAPI::Bwapi44Module
