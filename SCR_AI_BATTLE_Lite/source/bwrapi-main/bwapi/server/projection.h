#pragma once

#include "cunit_slots.h"
#include "metrics.h"
#include "session.h"
#include "../loader/common/force_inline.h"
#include "../loader/common/module_channel.h"

#include <BWAPI/UpgradeType.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <limits>
#include <memory>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace BWRAPI::Bwapi44 {

constexpr std::size_t engine_slot(std::uint64_t id) { return (id & BWR_ID_SLOT_MASK) - 1; }

constexpr int kTeamCount = 4;
constexpr int kNeutralForce = kTeamCount;
constexpr int kForceCount = kTeamCount + 1;
// Server::onMatchStart numbers the four teams in the order of a set keyed by their addresses, which can change from run to run;
// team 4 takes ID 0, the one the Client's getForces leaves out, so the force left out is the one most maps leave empty.
constexpr int force_of_team(int team) { return team % kTeamCount; }

// BWAPI player IDs in Server::getPlayerID's first-lookup order: playable slots set and below Closed in slot order, then neutral; a later slot gets the next ID when it first owns a published unit.
class PlayerIds {
 public:
  PlayerIds() { clear(); }
  void clear() {
    id_.fill(-1);
    slot_.fill(-1);
    next_ = 0;
    count_ = 0;
  }
  void assign(const std::array<bool, kPlayablePlayerCount>& listed) {
    clear();
    for (std::size_t slot = 0; slot < kPlayablePlayerCount; ++slot)
      if (listed[slot]) add(static_cast<int>(slot));
    add(static_cast<int>(kNeutralPlayerId));
    count_ = next_;
  }
  bool known() const { return count_ != 0; }
  int count() const { return count_; }
  int id(int slot) const {
    return slot >= 0 && static_cast<std::size_t>(slot) < kMaxPlayers ? id_[slot] : -1;
  }
  int listed(int slot) const {
    const int value = id(slot);
    return value < count_ ? value : -1;
  }
  int slot(int id) const {
    return id >= 0 && static_cast<std::size_t>(id) < kMaxPlayers ? slot_[id] : -1;
  }
  int lookup(int slot) {
    if (!known()) return -1;
    if (id(slot) < 0) add(slot);
    return id(slot);
  }

 private:
  void add(int slot) {
    if (slot < 0 || static_cast<std::size_t>(slot) >= kMaxPlayers || id_[slot] >= 0) return;
    id_[slot] = next_;
    slot_[next_] = slot;
    ++next_;
  }
  std::array<int, kMaxPlayers> id_{};
  std::array<int, kMaxPlayers> slot_{};
  int next_ = 0;
  int count_ = 0;
};

// What the event adapter and slot allocator need from one frame.
struct UnitSample {
  std::size_t row = 0;
  int id = -1;
  std::uint64_t engine_id = 0;
  int unit_index = -1;
  int replay_id = 0;
  int owner = -1;
  int type = 0;
  int order = 0;
  int x = 0;
  int y = 0;
  // The game's Completed flag before the morph filter.
  bool raw_completed = false;
  bool visible = false;
  bool visible_known = false;
  bool detected = false;
  bool selected = false;
  bool accessible = false;
};

struct FrameSample {
  std::vector<UnitSample> units;
  // The frame carried no Units table: units is empty because nothing was read, not because no unit is left.
  bool units_unread = false;
  std::uint32_t match_id = 0;
  std::uint32_t frame = 0;
  int local_player = -1;
  bool game_ready = false;
  bool is_replay = false;
  bool paused_known = false;
  bool paused = false;
  bool match_started = false;
  std::vector<std::pair<int, int>> nuke_detects;
  PlayerIds players;
  // The playable slots that left the match: once true, true for the rest of it.
  std::array<bool, kPlayablePlayerCount> left_game{};
  // Local screen corner in map pixels, 0 when unknown.
  int screen_x = 0;
  int screen_y = 0;
};

struct MatchStartPlayer {
  char name[sizeof(BWAPI::PlayerData::name)];
  int race;
  int type;
  int force;
  int color;
  bool is_ally[kMaxPlayers];
  bool is_enemy[kMaxPlayers];
  bool is_neutral;
  bool is_participating;
  int start_x;
  int start_y;
};

class GameDataProjection {
 public:
  GameDataProjection() = default;
  GameDataProjection(const GameDataProjection&) = delete;
  GameDataProjection& operator=(const GameDataProjection&) = delete;

  // `compensate` runs on the unit data before the unit counts are taken, where GameImpl::updateUnits applies latency compensation.
  using Compensate = std::function<void(BWAPI::GameData&)>;
  bool project(const BwrFrame& frame, BWAPI::GameData& data, FrameSample& sample,
               std::string& error, const Compensate& compensate = {});
  struct MatchOutcome {
    bool decided = false;
    bool win = false;
  };
  MatchOutcome match_outcome(const BwrFrame& frame) const;
  // Projected before players, units and bullets update: they keep the last frame, and CompleteMapInformation reads true so indexToUnit gives every live unit.
  void project_match_end(const BwrFrame& frame, BWAPI::GameData& data);
  void reveal_all_units(BWAPI::GameData& data);
  void project_view(const BwrFrame& frame, BWAPI::GameData& data);
  // The menu frame onGameEnd sends after a match left early keeps the match's frame count and mouse.
  void leave_match(BWAPI::GameData& data);
  // After GameImpl::initializeData the frame count is 0 and, every flag being off, the mouse unknown.
  static void start_menu(BWAPI::GameData& data);
  void advance_frame_count(BWAPI::GameData& data);
  // A paused game keeps sending turns, so paused rounds call it too.
  void project_latency(const BwrFrame& frame, BWAPI::GameData& data);
  void record_match_frame(
      BWAPI::GameData& data, int frame,
      Bwapi44FrameMetrics::Clock::time_point observed_at =
          Bwapi44FrameMetrics::Clock::now()) noexcept;
  void reset();
  std::uint64_t engine_unit_id(int unit_id) const {
    return unit_id >= 0 && static_cast<std::size_t>(unit_id) < unit_engine_id_.size()
               ? unit_engine_id_[unit_id]
               : 0;
  }
  const std::vector<int>& unit_ids() const { return active_unit_ids_; }
  int unit_id_count() const { return next_id_; }
  // A module names a player outside the GameData players by kSlotPlayerIds plus its slot.
  int player_slot(int id) const {
    if (id < Bwapi44Module::kSlotPlayerIds) return player_ids_.slot(id);
    const int slot = id - Bwapi44Module::kSlotPlayerIds;
    return slot < static_cast<int>(kMaxPlayers) && player_ids_.known() && player_ids_.listed(slot) < 0 ? slot : -1;
  }
  bool enemy_of_self(int id) const {
    return id >= 0 && static_cast<std::size_t>(id) < kMaxPlayers && enemy_of_self_[id];
  }
  // The game's alliance value of the local player toward a player id: 0 enemy, 1 allied, 2 allied victory.
  int alliance_of_self(int id) const {
    if (id >= 0 && static_cast<std::size_t>(id) < kMaxPlayers) return alliance_of_self_[id];
    const int slot = player_slot(id);
    return id >= Bwapi44Module::kSlotPlayerIds && slot >= 0 ? slot_alliance_of_self_[slot] : 0;
  }
  void project_slot_players(const BwrFrame& frame, Bwapi44Module::ModuleChannel& channel);
  // The static neutral units of the match's first frame, for a module.
  void write_static_units(Bwapi44Module::ModuleChannel& channel, bool module) const;
  // An AI module runs in BWAPI.dll, whose players read the game each time; a client keeps what Server::onMatchStart copied.
  void set_module_view(bool module) { module_view_ = module; }
  // Where the game's whole split tile table goes with the static map.
  void set_split_tiles(Bwapi44Module::SplitTile* table) { split_tiles_ = table; }
  // Between the two views of a match projected for a module: false keeps the module's player values and puts in the
  // client's, true puts the kept ones back.
  void show_player_view(BWAPI::GameData& data, bool module);
  // The screen corner and mouse of the last frame, which its GameData holds only with UserInput.
  struct InputView {
    int screen_x;
    int screen_y;
    int mouse_x;
    int mouse_y;
  };
  const InputView& input_view() const { return input_view_; }
  // The game's tick count (as GetTickCount counts) at its last sent turn; false before one was seen.
  bool last_turn_tick(std::uint32_t& tick) const;

 private:
  bool project_frame(const BwrFrame& frame, BWAPI::GameData& data, FrameSample& sample,
                     std::string& error, const Compensate& compensate);
  bool read_sample(const BwrFrame& frame, const std::array<bool, BWAPI::Flag::Max>& flags,
                   FrameSample& sample, std::string& error);
  void project_game(const BwrFrame& frame, const FrameSample& sample, BWAPI::GameData& data);
  static void project_latency_frames(const BwrFrame& frame, BWAPI::GameData& data);
  void derive_remaining_latency_frames(BWAPI::GameData& data) const;
  static bool derive_replay_frame_count(BWAPI::GameData& data);
  void project_view(const BwrFrame& frame, const FrameSample& sample, BWAPI::GameData& data);
  void project_players(const BwrFrame& frame, const FrameSample& sample, BWAPI::GameData& data);
  struct PlayerSlots;
  struct PlayerHiding;
  static PlayerSlots read_player_slots(const BwrPlayers* players);
  void number_players(const PlayerSlots& slots, const BwrPlayers* players, BWAPI::GameData& data);
  void write_player_rows(const BwrPlayers* players, BWAPI::GameData& data, PlayerSlots& slots);
  void write_neutral_player(const BwrFrame& frame, BWAPI::GameData& data);
  void decide_participation(const BwrFrame& frame, PlayerSlots& slots, BWAPI::GameData& data);
  void write_alliances(const PlayerSlots& slots, BWAPI::GameData& data);
  void identify_self(const FrameSample& sample, PlayerSlots& slots, BWAPI::GameData& data);
  void pick_enemy(const FrameSample& sample, const PlayerSlots& slots, BWAPI::GameData& data);
  PlayerHiding hide_enemy_information(const PlayerSlots& slots, BWAPI::GameData& data);
  void freeze_match_start(const BwrPlayers* players, const FrameSample& sample, const PlayerSlots& slots,
                          BWAPI::GameData& data);
  void project_start_locations(const BwrFrame& frame, BWAPI::GameData& data);
  void project_player_races(const BwrFrame& frame, BWAPI::GameData& data);
  void project_units(const BwrFrame& frame, FrameSample& sample, BWAPI::GameData& data,
                     const Compensate& compensate);
  void project_map(const BwrFrame& frame, const FrameSample& sample, BWAPI::GameData& data);
  void project_static_map(const BwrFrame& frame, BWAPI::GameData& data);
  void project_bullets(const BwrFrame& frame, const FrameSample& sample, BWAPI::GameData& data);
  void project_nukes(const BwrFrame& frame, FrameSample& sample, BWAPI::GameData& data);
  void project_unit_finder(const BwrFrame& frame, BWAPI::GameData& data);
  class UnitReader;
  void prepare_game_data(BWAPI::GameData& data, bool has_lat_com, bool has_gui,
                         int instance_id, const std::array<bool, BWAPI::Flag::Max>& flags,
                         bool keep_map = false);
  void zero_game_data(BWAPI::GameData& data, std::size_t offset, std::size_t bytes);
  void clear_static_map(BWAPI::GameData& data);
  void forget_match();
  void cover_slot(std::size_t slot);
  int give_unit_id(std::size_t slot, std::uint64_t engine_id);
  void number_initial_units(const BwrInitialUnits& units);
  bool sprite_visibility(std::size_t slot, std::uint16_t& bits) const {
    if (slot >= sprite_stamp_.size() || sprite_stamp_[slot] != frame_epoch_) return false;
    bits = sprite_bits_[slot];
    return true;
  }
  bool sprite_image(std::size_t slot, std::uint8_t& animation, std::uint16_t& frame_set) const {
    if (slot >= sprite_stamp_.size() || sprite_stamp_[slot] != frame_epoch_) return false;
    animation = sprite_animation_[slot];
    frame_set = sprite_frame_set_[slot];
    return true;
  }
  bool selection_has(std::size_t slot) const {
    return slot < selected_stamp_.size() && selected_stamp_[slot] == frame_epoch_;
  }
  bool unit_row_of(std::size_t slot, std::size_t& row) const {
    if (slot >= row_stamp_.size() || row_stamp_[slot] != frame_epoch_) return false;
    row = row_index_[slot];
    return true;
  }

  // 0/-1 mean no life.
  std::vector<std::uint64_t> slot_life_;
  // A change of the game's sent-turn count marks a sent turn.
  bool turn_known_ = false;
  std::uint32_t turns_sent_ = 0;
  int last_turn_frame_ = 0;
  std::uint64_t last_turn_qpc_ = std::numeric_limits<std::uint64_t>::max();
  std::vector<std::int32_t> slot_unit_id_;
  std::vector<std::uint64_t> unit_engine_id_;
  struct BulletSlot {
    int id = -1;
  };
  std::vector<BulletSlot> bullet_slots_;
  std::vector<std::uint64_t> bullet_stamp_;
  std::uint64_t bullet_epoch_ = 1;
  std::vector<std::size_t> bullet_order_;
  std::vector<int> active_unit_ids_;
  std::vector<std::pair<int, int>> array_units_;
  std::vector<std::uint8_t> unit_accessible_;
  std::vector<int> accessible_ids_;
  std::uint64_t frame_epoch_ = 0;
  std::vector<std::uint64_t> sprite_stamp_, selected_stamp_, row_stamp_;
  std::vector<std::uint16_t> sprite_bits_;
  std::vector<std::uint8_t> sprite_animation_;
  std::vector<std::uint16_t> sprite_frame_set_;
  // What the official UnitImpl keeps between frames: previous cooldowns and main-image frame set (isStartingAttack, isAttackFrame), a Ghost's painted nuke target.
  struct UnitTrack {
    int last_ground_cooldown = 0;
    int last_air_cooldown = 0;
    int last_frame_set = -1;
    int nuke_x = 0;
    int nuke_y = 0;
    bool nuke_detected = false;
  };
  std::vector<UnitTrack> unit_track_;
  BWRAPI_FORCEINLINE UnitTrack& unit_track(int id) {
    if (static_cast<std::size_t>(id) >= unit_track_.size()) unit_track_.resize(id + 1);
    return unit_track_[id];
  }
  std::vector<std::size_t> row_index_;
  // 0 no row, 1 alive row, 2 published (accessible) row.
  std::vector<std::uint8_t> frame_access_;
  std::vector<CunitSlotAllocator::Request> request_scratch_;
  std::vector<std::size_t> request_rows_;
  std::vector<CunitSlotAllocator::Slot> slot_scratch_;
  std::vector<int> raw_build_unit_;
  std::vector<std::size_t> carried_scratch_;
  std::vector<std::size_t> linking_scratch_;
  std::vector<std::size_t> spell_scratch_;
  std::vector<std::uint8_t> published_scratch_;
  const BWAPI::GameData* reused_data_ = nullptr;
  bool force_full_clear_ = false;
  bool static_map_written_ = false;
  Bwapi44Module::SplitTile* split_tiles_ = nullptr;
  std::size_t static_region_rows_ = 0;
  std::array<std::uint64_t, 6> static_map_key_{};
  std::uint32_t match_id_ = 0;
  // The match's local player, which a frame that cannot read it (no observer or replay flag) still has.
  int local_player_seen_ = -1;
  bool match_present_ = false;
  int next_id_ = 0;
  int next_bullet_id_ = 0;
  int initial_unit_count_ = -1;
  std::vector<Bwapi44Module::StaticUnit> static_units_;
  bool last_game_ready_ = false;
  // Computed once per match.
  bool enemy_known_ = false;
  int enemy_ = -1;
  PlayerIds player_ids_;
  bool module_view_ = false;
  InputView input_view_{};
  bool players_frozen_ = false;
  bool races_frozen_ = false;
  std::array<MatchStartPlayer, kMaxPlayers> match_start_players_{};
  std::array<MatchStartPlayer, kMaxPlayers> module_players_{};
  std::array<bool, kMaxPlayers> race_seen_{};
  // PlayerImpl::updateData sets leftGame and never clears it in a match.
  std::array<bool, kPlayablePlayerCount> left_game_{};
  std::array<bool, kMaxPlayers> enemy_of_self_{};
  std::array<std::uint8_t, kMaxPlayers> alliance_of_self_{};
  // By slot, from the local player's SlotPlayers row.
  std::array<std::uint8_t, kMaxPlayers> slot_alliance_of_self_{};
  int self_slot_ = -1;
  // Frame-0 column of the engine; without frame 0 slots seen owning or having lost a unit participate.
  bool participation_known_ = false;
  std::array<bool, kPlayablePlayerCount> participation_{};
  std::array<bool, kPlayablePlayerCount> owned_units_{};
  bool map_hash_tried_ = false;
  std::string map_hash_;
  // Upgrades one of whose user types the player had a completed unit of; an enemy's level shows only for those.
  static constexpr std::size_t kUpgradeTypeCount = BWAPI::UpgradeTypes::Enum::None;
  std::array<std::uint64_t, kMaxPlayers> upgrade_users_{};
  std::size_t pool_slots_ = 0;
  Bwapi44FrameMetrics frame_metrics_;
  std::unique_ptr<CunitSlotAllocator> unit_slots_ = std::make_unique<CunitSlotAllocator>();
};

}
