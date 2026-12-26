#include "command_check.h"

#include <BWAPI/Client/GameData.h>
#include <BWAPI/Client/PlayerImpl.h>
#include <BWAPI/Client/UnitCommand.h>
#include <BWAPI/Client/UnitImpl.h>
#include <BWAPI/EventType.h>
#include <BWAPI/Unit.h>
#include <BWAPI/UnitCommand.h>

#include <algorithm>
#include <cstddef>
#include <cstring>
#include <iterator>

#include "../loader/common/module_host.h"
#include "common.h"

namespace BWRAPI::Bwapi44 {
namespace {

using BWAPI::GameData;

void copy_range(GameData& to, const GameData& from, std::size_t first, std::size_t end) {
  std::memcpy(reinterpret_cast<char*>(&to) + first, reinterpret_cast<const char*>(&from) + first, end - first);
}

template <typename Item>
void copy_items(Item* to, const Item* from, int count, int capacity) {
  std::memcpy(to, from, sizeof(Item) * static_cast<std::size_t>(std::clamp(count, 0, capacity)));
}

}  // namespace

CommandCheck::CommandCheck()
    : data_(Bwapi44Module::new_game_data()), copied_(kMaxUnits, false), is_named_(kMaxUnits, false) {
  const Bwapi44Module::ClientGlobals globals(data_.get(), nullptr);
  game_ = std::make_unique<Bwapi44Module::ModuleGame>(data_.get());
}

CommandCheck::~CommandCheck() = default;

void CommandCheck::read_split_tiles(const Bwapi44Module::SplitTile* table) { game_->read_split_tiles(table); }

void CommandCheck::capture(const GameData& data, const std::vector<int>& unit_ids) {
  update();
  GameData& copy = *data_;
  const auto starts_match = [&data] {
    const int count = std::clamp(data.eventCount, 0, GameData::MAX_EVENTS);
    return std::any_of(data.events, data.events + count,
                       [](const BWAPIC::Event& event) { return event.type == BWAPI::EventType::MatchStart; });
  };
  const bool start = starts_match();
  copy_range(copy, data, 0, offsetof(GameData, units));
  if (start) {
    std::memcpy(copy.units, data.units, sizeof(copy.units));
  } else {
    const auto in_range = [](int id) { return id >= 0 && id < static_cast<int>(kMaxUnits); };
    for (const int id : unit_ids) {
      if (!in_range(id)) continue;
      copy.units[id] = data.units[id];
      copied_[static_cast<std::size_t>(id)] = true;
    }
    for (const int id : unit_ids_)
      if (in_range(id) && !copied_[static_cast<std::size_t>(id)]) copy.units[id] = data.units[id];
    for (const int id : unit_ids)
      if (in_range(id)) copied_[static_cast<std::size_t>(id)] = false;
  }
  unit_ids_ = unit_ids;
  copy_range(copy, data, offsetof(GameData, unitArray), offsetof(GameData, getGroundHeight));
  // Visibility, exploration, creep and occupied tiles change every frame; the rest of the map only with the match.
  if (start) copy_range(copy, data, offsetof(GameData, getGroundHeight), offsetof(GameData, isVisible));
  const std::size_t columns = sizeof(data.isVisible[0]) * static_cast<std::size_t>(std::clamp(data.mapWidth, 0, 256));
  std::memcpy(copy.isVisible, data.isVisible, columns);
  std::memcpy(copy.isExplored, data.isExplored, columns);
  std::memcpy(copy.hasCreep, data.hasCreep, columns);
  std::memcpy(copy.isOccupied, data.isOccupied, columns);
  if (start) copy_range(copy, data, offsetof(GameData, mapTileRegionId), offsetof(GameData, startLocationCount));
  copy_range(copy, data, offsetof(GameData, startLocationCount), offsetof(GameData, events));
  copy_items(copy.events, data.events, data.eventCount, GameData::MAX_EVENTS);
  copy.eventStringCount = data.eventStringCount;
  copy_items(copy.eventStrings, data.eventStrings, data.eventStringCount, GameData::MAX_EVENT_STRINGS);
  copy.unitSearchSize = data.unitSearchSize;
  copy_items(copy.xUnitSearch, data.xUnitSearch, data.unitSearchSize, static_cast<int>(kMaxUnitSearch));
  copy_items(copy.yUnitSearch, data.yUnitSearch, data.unitSearchSize, static_cast<int>(kMaxUnitSearch));
  pending_ = true;
}

void CommandCheck::update() const {
  if (!pending_) return;
  pending_ = false;
  const Bwapi44Module::ClientGlobals globals(data_.get(), game_.get());
  Bwapi44Module::client_update(*game_, *data_);
}

BWAPI::UnitCommand CommandCheck::command_of(const BWAPIC::UnitCommand& command) const {
  update();
  return BWAPI::UnitCommand(game_->getUnit(command.unitIndex), command.type, game_->getUnit(command.targetIndex), command.x,
                            command.y, command.extra);
}

bool CommandCheck::can_issue(const BWAPI::UnitCommand& command) const {
  update();
  // A client unit finds its row through the library's one client object.
  const Bwapi44Module::ClientGlobals globals(data_.get(), game_.get());
  return command.unit != nullptr && command.unit->canIssueCommand(command);
}

bool CommandCheck::can_issue_grouped(const BWAPI::UnitCommand& command) const {
  update();
  const Bwapi44Module::ClientGlobals globals(data_.get(), game_.get());
  return command.unit != nullptr && command.unit->canIssueCommandGrouped(command);
}

BWAPI::Unit CommandCheck::larva_for(const BWAPI::UnitCommand& command) const {
  namespace T = BWAPI::UnitCommandTypes;
  if ((command.type != T::Train && command.type != T::Morph) || !command.unit->getType().producesLarva() ||
      command.getUnitType().whatBuilds().first != BWAPI::UnitTypes::Zerg_Larva)
    return nullptr;
  update();
  const Bwapi44Module::ClientGlobals globals(data_.get(), game_.get());
  for (const BWAPI::Unit larva : command.unit->getLarva())
    if (!larva->isConstructing() && larva->isCompleted() && larva->canCommand()) return larva;
  return nullptr;
}

void CommandCheck::record(const BWAPI::UnitCommand& command) {
  update();
  const Bwapi44Module::ClientGlobals globals(data_.get(), game_.get());
  latency_.record(command);
  for (const BWAPI::Unit unit : {command.unit, command.target}) {
    if (unit == nullptr || is_named_[static_cast<std::size_t>(unit->getID())]) continue;
    is_named_[static_cast<std::size_t>(unit->getID())] = true;
    named_.push_back(unit->getID());
  }
}

void CommandCheck::point_units_at(GameData& data) {
  for (const int id : reached_) static_cast<BWAPI::UnitImpl*>(game_->getUnit(id))->self = &data.units[id];
  for (int id = 0; id < static_cast<int>(std::size(data.players)); ++id)
    static_cast<BWAPI::PlayerImpl*>(game_->BWAPI::GameImpl::getPlayer(id))->self = &data.players[id];
}

void CommandCheck::apply(GameData& data, int frame) {
  const std::size_t frames = latency_.advance(frame);
  if (!latency_.pending()) {
    for (const int id : named_) is_named_[static_cast<std::size_t>(id)] = false;
    named_.clear();
    return;
  }
  update();
  data_->hasLatCom = data.hasLatCom;
  data_->remainingLatencyFrames = data.remainingLatencyFrames;
  reached_ = named_;
  for (const int id : named_)
    if (unit_at(data, data.units[id].buildUnit) != nullptr) reached_.push_back(data.units[id].buildUnit);
  point_units_at(data);
  {
    const Bwapi44Module::ClientGlobals globals(data_.get(), game_.get());
    latency_.apply(frames);
  }
  point_units_at(*data_);
}

void CommandCheck::reset_latency() {
  latency_.reset();
  for (const int id : named_) is_named_[static_cast<std::size_t>(id)] = false;
  named_.clear();
}

}  // namespace BWRAPI::Bwapi44
