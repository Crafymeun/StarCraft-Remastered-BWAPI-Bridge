#include "events.h"

#include <algorithm>
#include <cstring>

#include <BWAPI/Flag.h>
#include <BWAPI/UnitType.h>

namespace BWRAPI::Bwapi44 {

void EventFrameAdapter::reset() {
  match_active_ = false;
  match_id_ = 0;
  pending_menu_ = false;
  units_.clear();
  unit_epoch_.clear();
  epoch_ = 1;
  waiting_.clear();
  secondary_.clear();
  missing_.clear();
  chat_.clear();
  saves_.clear();
  players_.clear();
  player_left_.fill(kLeftUnknown);
}

void EventFrameAdapter::queue_chat(bool sent, std::uint32_t player, std::string text) {
  // Server::addString keeps the text in a 256-byte event string.
  text = ansi_from_utf8(text);
  text.resize(ansi_prefix_length(text.data(), text.size(), 255));
  chat_.push_back({sent, player, std::move(text)});
}

void EventFrameAdapter::hold_chat(std::uint32_t player, std::string text) {
  held_.push_back({false, player, std::move(text)});
}

void EventFrameAdapter::bind_held_chat(std::uint32_t match_id) {
  if (held_match_ != 0 && held_match_ != match_id) held_.clear();
  held_match_ = match_id;
}

void EventFrameAdapter::drop_held_chat() {
  held_.clear();
  held_match_ = 0;
}

void EventFrameAdapter::release_held_chat(std::uint32_t match_id, std::size_t limit) {
  if (match_id != held_match_) drop_held_chat();
  const std::size_t count = std::min(limit, held_.size());
  for (std::size_t i = 0; i < count; ++i) queue_chat(false, held_[i].player, std::move(held_[i].text));
  held_.erase(held_.begin(), held_.begin() + count);
}

void EventFrameAdapter::queue_save(std::string name) {
  name = ansi_from_utf8(name);
  name.resize(ansi_prefix_length(name.data(), name.size(), 255));
  saves_.push_back(std::move(name));
}

void EventFrameAdapter::stage_saves() {
  for (auto& name : saves_) waiting_.push_back({BWAPI::EventType::SaveGame, 0, 0, std::move(name)});
  saves_.clear();
}

void EventFrameAdapter::stage_chat(const BWAPI::GameData& data, bool sent) {
  for (auto& line : chat_) {
    if (line.sent != sent) continue;
    int player = -1;
    if (!sent) {
      // GameImpl::onReceiveText runs on lines the network receives, which a replay's lines are not.
      if (!data.flags[BWAPI::Flag::UserInput] || data.isReplay) continue;
      player = players_.listed(static_cast<int>(line.player));
      if (player < 0 || player == data.self) continue;
    }
    if (line.text.empty()) continue;
    if (sent)
      waiting_.push_back({BWAPI::EventType::SendText, 0, 0, std::move(line.text)});
    else
      waiting_.push_back({BWAPI::EventType::ReceiveText, player, 0, std::move(line.text)});
  }
}

EventFrameAdapter::TrackedUnit* EventFrameAdapter::tracked(int id) {
  return id >= 0 && static_cast<std::size_t>(id) < units_.size() &&
                 unit_epoch_[id] == epoch_
             ? &units_[id]
             : nullptr;
}

void EventFrameAdapter::add(BWAPI::GameData& data, BWAPI::EventType::Enum type, int v1, int v2) {
  auto& event = data.events[data.eventCount++];
  event.type = type;
  event.v1 = v1;
  event.v2 = v2;
}

// Server::addEvent puts the text of SendText and SaveGame in v1 and of ReceiveText in v2.
void EventFrameAdapter::emit(BWAPI::GameData& data, int reserved) {
  while (!waiting_.empty() && data.eventCount < BWAPI::GameData::MAX_EVENTS - reserved) {
    PendingEvent& event = waiting_.front();
    const bool has_text = event.type == BWAPI::EventType::SendText || event.type == BWAPI::EventType::SaveGame ||
                          event.type == BWAPI::EventType::ReceiveText;
    if (has_text) {
      if (data.eventStringCount >= BWAPI::GameData::MAX_EVENT_STRINGS) break;
      const int index = data.eventStringCount++;
      std::memcpy(data.eventStrings[index], event.text.c_str(), event.text.size() + 1);
      (event.type == BWAPI::EventType::ReceiveText ? event.v2 : event.v1) = index;
    }
    add(data, event.type, event.v1, event.v2);
    waiting_.pop_front();
  }
}

// The saves and received lines queued before stay ahead of the two events, and the typed lines are dropped as initializeData does.
void EventFrameAdapter::stage_match_end(BWAPI::GameData& data, bool win) {
  data.eventCount = 0;
  data.eventStringCount = 0;
  data.isInGame = true;
  drop_held_chat();
  stage_saves();
  stage_chat(data, false);
  chat_.clear();
  emit(data, 2);
  waiting_.clear();
  add(data, BWAPI::EventType::MatchFrame);
  add(data, BWAPI::EventType::MatchEnd, win ? 1 : 0);
  pending_menu_ = true;
}

bool EventFrameAdapter::stage_pending_menu_frame(BWAPI::GameData& data) {
  if (!pending_menu_) return false;
  data.eventCount = 0;
  data.eventStringCount = 0;
  data.isInGame = false;
  add(data, BWAPI::EventType::MenuFrame);
  pending_menu_ = false;
  match_active_ = false;
  units_.clear();
  unit_epoch_.clear();
  return true;
}

void EventFrameAdapter::stage_menu_frame(BWAPI::GameData& data) {
  data.eventCount = 0;
  data.eventStringCount = 0;
  add(data, BWAPI::EventType::MenuFrame);
}

// Diff against the previous frame: a row missing from the new frame is dead, but only a unit that was accessible is evaded and destroyed.
void EventFrameAdapter::diff_units(const FrameSample& frame, std::vector<PendingEvent>& secondary) {
  const auto push = [](auto& events, BWAPI::EventType::Enum type, int id) { events.push_back({type, id, 0}); };
  auto& primary = waiting_;
  ++epoch_;
  for (const auto& unit : frame.units) {
    const auto index = static_cast<std::size_t>(unit.id);
    if (index >= units_.size()) {
      units_.resize(index + 1);
      unit_epoch_.resize(index + 1, 0);
    }
    const bool known = unit_epoch_[index] == epoch_ - 1;
    TrackedUnit& tracked = units_[index];
    if (!known) tracked = TrackedUnit{};
    unit_epoch_[index] = epoch_;
    if (unit.accessible) {
      if (!tracked.was_alive) push(primary, BWAPI::EventType::UnitCreate, unit.id);
      if (!tracked.was_completed && unit.raw_completed) {
        push(primary, BWAPI::EventType::UnitComplete, unit.id);
        tracked.was_completed = true;
      }
      if (!tracked.was_accessible) push(primary, BWAPI::EventType::UnitDiscover, unit.id);
      if (unit.visible != tracked.was_visible)
        push(primary, unit.visible ? BWAPI::EventType::UnitShow : BWAPI::EventType::UnitHide,
             unit.id);
      tracked.was_visible = unit.visible;
      tracked.was_accessible = true;
    } else {
      if (tracked.was_accessible) {
        if (tracked.was_visible) push(primary, BWAPI::EventType::UnitHide, unit.id);
        tracked.was_visible = false;
        push(primary, BWAPI::EventType::UnitEvade, unit.id);
      }
      tracked.was_accessible = false;
    }
    tracked.was_alive = true;
  }

  missing_.clear();
  for (std::size_t id = 0; id < units_.size(); ++id)
    if (unit_epoch_[id] == epoch_ - 1) missing_.push_back(static_cast<int>(id));
  std::sort(missing_.begin(), missing_.end());
  for (const int id : missing_) {
    const TrackedUnit& tracked = units_[id];
    if (tracked.was_accessible) {
      if (tracked.was_visible) push(primary, BWAPI::EventType::UnitHide, id);
      push(primary, BWAPI::EventType::UnitEvade, id);
      push(primary, BWAPI::EventType::UnitDestroy, id);
    }
    unit_epoch_[id] = 0;
  }

  for (const auto& unit : frame.units) {
    const TrackedUnit* tracked = this->tracked(unit.id);
    if (tracked == nullptr || !unit.accessible) continue;
    const int unknown = BWAPI::UnitTypes::Enum::Unknown;
    if (tracked->last_type >= 0 && tracked->last_type != unknown && unit.type != unknown &&
        tracked->last_type != unit.type) {
      units_[unit.id].was_completed = false;
      push(secondary, BWAPI::EventType::UnitMorph, unit.id);
    }
    if (tracked->last_owner >= 0 && unit.owner >= 0 && tracked->last_owner != unit.owner)
      push(secondary, BWAPI::EventType::UnitRenegade, unit.id);
    units_[unit.id].last_type = unit.type;
    units_[unit.id].last_owner = unit.owner;
  }
}

// A match starts with nobody gone, so a slot gone on its first update (a Neutral-typed slot of a Use Map Settings game) raises the event then; a client joining under way sees none.
void EventFrameAdapter::diff_players(const FrameSample& frame, const BwrFrame& source, bool starting_match) {
  std::array<bool, kPlayablePlayerCount> listed{};
  if (source.players != nullptr) {
    for (std::size_t row = 0; row < source.players->rows; ++row) {
      const std::uint8_t id = source.players->id[row];
      if (id < listed.size() && source.players->left_game[row] <= 1) listed[id] = true;
    }
  }
  const bool first_update = starting_match && source.game_frame <= 1;
  for (std::size_t slot = 0; slot < listed.size(); ++slot) {
    if (!listed[slot]) continue;
    const int id = frame.players.listed(static_cast<int>(slot));
    const bool was_present = starting_match ? first_update : player_left_[slot] == 0;
    if (was_present && frame.left_game[slot] && id >= 0) waiting_.push_back({BWAPI::EventType::PlayerLeft, id, 0});
    player_left_[slot] = frame.left_game[slot] ? 1 : 0;
  }
}

bool EventFrameAdapter::append(const FrameSample& frame, const BwrFrame& source,
                               BWAPI::GameData& data, std::string& error) {
  const bool starting_match = !match_active_;
  if (match_active_ && frame.match_id != match_id_) {
    error = "a new match began before the BWAPI client was told that the last one ended";
    return false;
  }
  if (starting_match) {
    units_.clear();
    unit_epoch_.clear();
    player_left_.fill(kLeftUnknown);
    waiting_.clear();
    add(data, BWAPI::EventType::MatchStart);
    match_active_ = true;
    match_id_ = frame.match_id;
  }
  players_ = frame.players;
  // GameImpl queues a save and a received line before the update that lists players and units, and the intercepted sent lines after updateUnits.
  stage_saves();
  stage_chat(data, false);
  diff_players(frame, source, starting_match);
  secondary_.clear();
  if (!frame.units_unread) diff_units(frame, secondary_);
  for (const auto& [x, y] : frame.nuke_detects) waiting_.push_back({BWAPI::EventType::NukeDetect, x, y});
  for (auto& event : secondary_) waiting_.push_back(std::move(event));
  stage_chat(data, true);
  chat_.clear();
  emit(data, 1);
  add(data, BWAPI::EventType::MatchFrame);
  return true;
}

}  // namespace BWRAPI::Bwapi44
