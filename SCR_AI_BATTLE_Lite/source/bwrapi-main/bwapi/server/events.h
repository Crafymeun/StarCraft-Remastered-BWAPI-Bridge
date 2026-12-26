#pragma once

#include "projection.h"

#include <BWAPI/EventType.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <string>
#include <vector>

namespace BWRAPI::Bwapi44 {

class EventFrameAdapter {
 public:
  EventFrameAdapter() = default;
  EventFrameAdapter(const EventFrameAdapter&) = delete;
  EventFrameAdapter& operator=(const EventFrameAdapter&) = delete;

  bool append(const FrameSample& frame, const BwrFrame& source, BWAPI::GameData& data,
              std::string& error);
  // MatchFrame and MatchEnd follow what fits of the events still waiting; the rest of them go with the match.
  void stage_match_end(BWAPI::GameData& data, bool win);
  bool stage_pending_menu_frame(BWAPI::GameData& data);
  void stage_menu_frame(BWAPI::GameData& data);
  // ReceiveText: the official server reports a line from another player only while the client enabled user input.
  void queue_chat(bool sent, std::uint32_t player, std::string text);
  // Received lines nobody was attached to hear: kept for the match they came in, handed to the first client a few at a time.
  void hold_chat(std::uint32_t player, std::string text);
  // The lines held so far belong to this match; those of an earlier one go.
  void bind_held_chat(std::uint32_t match_id);
  void drop_held_chat();
  bool holds_chat() const { return !held_.empty(); }
  void release_held_chat(std::uint32_t match_id, std::size_t limit);
  void queue_save(std::string name);
  void reset();
  bool match_active() const { return match_active_; }
  std::uint32_t match_id() const { return match_id_; }

 private:
  struct PendingEvent {
    BWAPI::EventType::Enum type = BWAPI::EventType::None;
    int v1 = 0;
    int v2 = 0;
    std::string text;
  };
  struct TrackedUnit {
    int last_type = -1;
    int last_owner = -1;
    bool was_alive = false;
    bool was_accessible = false;
    bool was_visible = false;
    bool was_completed = false;
  };
  struct PendingChat {
    bool sent = false;
    std::uint32_t player = 0;
    std::string text;
  };

  static void add(BWAPI::GameData& data, BWAPI::EventType::Enum type, int v1 = 0, int v2 = 0);
  // Writes the waiting events in order while GameData has room for each and its string, keeping `reserved` events free; the rest wait for the next frame.
  void emit(BWAPI::GameData& data, int reserved);
  void stage_chat(const BWAPI::GameData& data, bool sent);
  void stage_saves();
  void diff_units(const FrameSample& frame, std::vector<PendingEvent>& secondary);
  void diff_players(const FrameSample& frame, const BwrFrame& source, bool starting_match);
  TrackedUnit* tracked(int id);

  bool match_active_ = false;
  std::uint32_t match_id_ = 0;
  bool pending_menu_ = false;
  std::vector<TrackedUnit> units_;
  std::vector<std::uint64_t> unit_epoch_;
  std::uint64_t epoch_ = 1;
  std::deque<PendingEvent> waiting_;
  std::vector<PendingEvent> secondary_;
  std::vector<PendingChat> chat_;
  std::vector<PendingChat> held_;
  std::uint32_t held_match_ = 0;  // 0 until the first frame of the match is known
  std::vector<std::string> saves_;
  std::vector<int> missing_;
  PlayerIds players_;
  // left_game of the playable slots in the previous frame; kLeftUnknown when not reported.
  static constexpr std::uint8_t kLeftUnknown = 255;
  std::array<std::uint8_t, kPlayablePlayerCount> player_left_{};
};

}  // namespace BWRAPI::Bwapi44
