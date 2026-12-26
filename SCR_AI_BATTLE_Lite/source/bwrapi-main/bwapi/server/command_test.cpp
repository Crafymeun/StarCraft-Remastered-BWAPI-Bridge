#include "chat.h"
#include "command.h"
#include "command_check.h"
#include "bwapi44_check.h"
#include "../loader/common/module_channel.h"
#include "../loader/common/module_host.h"
#include "../loader/common/tournament_policy.h"

#include <BWAPI/Client/Command.h>
#include <BWAPI/Client/Shape.h>
#include <BWAPI/Client/UnitCommand.h>
#include <BWAPI/Color.h>
#include <BWAPI/EventType.h>
#include <BWAPI/CoordinateType.h>
#include <BWAPI/Position.h>
#include <BWAPI/TechType.h>

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <functional>
#include <iostream>
#include <limits>
#include <memory>
#include <sstream>
#include <string>
#include <vector>

using namespace BWRAPI::Bwapi44;

namespace {

void add_game_command(BWAPI::GameData& data, BWAPIC::CommandType::Enum type, int value1 = 0) {
  data.commands[data.commandCount++] = BWAPIC::Command(type, value1, 0);
}

void local_settings_apply() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasLatCom = true;
  data->hasGUI = true;
  add_game_command(*data, BWAPIC::CommandType::SetLatCom, 0);
  add_game_command(*data, BWAPIC::CommandType::SetGui, 0);
  add_game_command(*data, BWAPIC::CommandType::EnableFlag, BWAPI::Flag::UserInput);
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 2);
  CommandAdapter adapter;
  adapter.start_match();
  adapter.drain(*data, 0, true);
  CHECK(!data->hasLatCom && !data->hasGUI);
  CHECK(data->flags[BWAPI::Flag::UserInput]);
  CHECK(data->commandCount == 0 && data->unitCommandCount == 0 && data->shapeCount == 0 &&
        data->stringCount == 0);
}

void flags_only_on_start() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  CommandAdapter adapter;
  adapter.start_match();
  add_game_command(*data, BWAPIC::CommandType::EnableFlag, BWAPI::Flag::UserInput);
  adapter.drain(*data, 700, true);
  CHECK(data->flags[BWAPI::Flag::UserInput]);
  add_game_command(*data, BWAPIC::CommandType::EnableFlag, BWAPI::Flag::CompleteMapInformation);
  adapter.drain(*data, 701, true);
  CHECK(!data->flags[BWAPI::Flag::CompleteMapInformation]);
  add_game_command(*data, BWAPIC::CommandType::EnableFlag, BWAPI::Flag::CompleteMapInformation);
  adapter.drain(*data, 0, false);
  CHECK(!data->flags[BWAPI::Flag::CompleteMapInformation]);
  adapter.start_match();
  add_game_command(*data, BWAPIC::CommandType::EnableFlag, BWAPI::Flag::CompleteMapInformation);
  adapter.drain(*data, 0, true);
  CHECK(data->flags[BWAPI::Flag::CompleteMapInformation]);
  add_game_command(*data, BWAPIC::CommandType::EnableFlag, 99);
  const auto before = std::make_unique<BWAPI::GameData>(*data);
  before->commandCount = 0;
  adapter.start_match();
  adapter.drain(*data, 0, true);
  CHECK(std::memcmp(before.get(), data.get(), sizeof(BWAPI::GameData)) == 0);
}

void everything_else_is_not_executed() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->unitCommandCount = 3;
  data->shapeCount = 2;
  data->stringCount = 1;
  add_game_command(*data, BWAPIC::CommandType::SendText, 0);
  add_game_command(*data, BWAPIC::CommandType::LeaveGame, 0);
  CommandAdapter adapter;
  adapter.drain(*data, 10, true);
  CHECK(data->commandCount == 0 && data->unitCommandCount == 0 && data->shapeCount == 0);
  CHECK(data->hasLatCom == false && data->hasGUI == false);
}

// The server's state over the test's GameData; every command passes unless `refuse` says otherwise.
struct TestState final : CommandState {
  explicit TestState(BWAPI::GameData& data) : data(&data) {
    const BWRAPI::Bwapi44Module::ClientGlobals globals(&data, nullptr);
    game = std::make_unique<BWRAPI::Bwapi44Module::ModuleGame>(&data);
  }
  BWAPI::UnitCommand command_of(const BWAPIC::UnitCommand& command) const override {
    return BWAPI::UnitCommand(game->getUnit(command.unitIndex), command.type, game->getUnit(command.targetIndex), command.x,
                              command.y, command.extra);
  }
  bool can_issue(const BWAPI::UnitCommand& command) const override { return !refuse || !refuse(command); }
  bool can_issue_grouped(const BWAPI::UnitCommand& command) const override { return can_issue(command); }
  void record(const BWAPI::UnitCommand& command) override { recorded.push_back(command); }

  BWAPI::GameData* data;
  std::unique_ptr<BWRAPI::Bwapi44Module::ModuleGame> game;
  std::function<bool(const BWAPI::UnitCommand&)> refuse;
  std::vector<BWAPI::UnitCommand> recorded;
};

struct FakeSink : CommandSink {
  struct Sent {
    BwrCommand command;
    std::uint64_t actor;
    std::vector<std::uint64_t> units;
  };
  std::vector<Sent> sent;
  int submit_calls = 0;
  BwrStatus submit_status = BWR_OK;
  std::uint64_t next_id = 100;
  std::unique_ptr<TestState> state;
  BwrStatus submit(const BwrCommand* commands, std::uint32_t count, std::uint64_t* ids) override {
    ++submit_calls;
    if (submit_status != BWR_OK) return submit_status;
    for (std::uint32_t i = 0; i < count; ++i) {
      sent.push_back({commands[i], commands[i].unit_count >= 1 ? commands[i].units[0] : 0,
                      {commands[i].units, commands[i].units + commands[i].unit_count}});
      ids[i] = next_id++;
    }
    return BWR_OK;
  }
};

CommandTarget target_for(FakeSink& sink, BWAPI::GameData& data) {
  if (!sink.state || sink.state->data != &data) sink.state = std::make_unique<TestState>(data);
  return {&sink, [](int id) -> std::uint64_t { return id == 99 ? 0 : 1000 + id; },
          [](int id) { return id >= 0 && id <= 5 ? 7 - id : -1; },
          [](int id) { return id == 1; },
          [](int id) { return id == 2 ? 1 : id == 3 ? 2 : 0; },
          sink.state.get()};
}

void add_unit_command(BWAPI::GameData& data, BWAPI::UnitCommandType type, int unit, int target = -1,
                      int x = 0, int y = 0, int extra = 0) {
  data.unitCommands[data.unitCommandCount++] = BWAPIC::UnitCommand{type, unit, target, x, y, extra};
}

std::vector<FakeSink::Sent> submit_one(BWAPI::UnitCommandType type, int target = -1, int x = 0, int y = 0,
                                        int extra = 0) {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_unit_command(*data, type, 5, target, x, y, extra);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.submit_calls == 1);
  CHECK(data->unitCommandCount == 0);
  return sink.sent;
}

void a_command_the_check_refuses_is_not_sent_or_compensated() {
  namespace T = BWAPI::UnitCommandTypes;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_unit_command(*data, T::Move, 5, -1, 32, 32);
  add_unit_command(*data, T::Move, 6, -1, 64, 64);
  FakeSink sink;
  CommandAdapter adapter;
  CommandTarget target = target_for(sink, *data);
  sink.state->refuse = [](const BWAPI::UnitCommand& command) { return command.unit->getID() != 6; };
  adapter.drain(*data, 7, true, target);
  CHECK(sink.sent.size() == 1);
  CHECK(sink.state->recorded.size() == 1);
  CHECK(sink.state->recorded[0].unit->getID() == 6);
  CHECK(adapter.last_actions().commands == 1);
}

void set_alliance_sends_the_official_value() {
  struct Case {
    int player, value, expected;
  };
  // Player 1 is not allied, 2 is allied, 3 is allied with victory.
  for (const Case& c : {Case{1, 1, 1}, Case{1, 2, 2}, Case{2, 2, 3}, Case{3, 1, 3}, Case{2, 1, 1}, Case{2, 0, 0}, Case{3, 0, 0}}) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->commands[data->commandCount++] = BWAPIC::Command(BWAPIC::CommandType::SetAllies, c.player, c.value);
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 1);
    if (sink.sent.size() != 1) continue;
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_SET_ALLIES && sink.sent[0].command.y == c.expected);
  }
}

void unit_commands_map_to_bwr_commands() {
  namespace T = BWAPI::UnitCommandTypes;
  const std::uint32_t queued = BWR_COMMAND_FLAG_QUEUED;
  struct Case {
    BWAPI::UnitCommandType type;
    std::uint32_t kind;
    std::uint32_t flags;
    bool uses_target, uses_position, uses_type, uses_slot;
  };
  const Case cases[] = {
      {T::Move, BWR_COMMAND_MOVE, queued, false, true, false, false},
      {T::Attack_Move, BWR_COMMAND_ATTACK_POSITION, queued, false, true, false, false},
      {T::Attack_Unit, BWR_COMMAND_ATTACK_UNIT, queued, true, false, false, false},
      {T::Patrol, BWR_COMMAND_PATROL, queued, false, true, false, false},
      {T::Hold_Position, BWR_COMMAND_HOLD_POSITION, queued, false, false, false, false},
      {T::Stop, BWR_COMMAND_STOP, queued, false, false, false, false},
      {T::Right_Click_Position, BWR_COMMAND_RIGHT_CLICK_POSITION, queued, false, true, false, false},
      {T::Right_Click_Unit, BWR_COMMAND_SMART_TARGET_UNIT, queued, true, false, false, false},
      {T::Follow, BWR_COMMAND_FOLLOW, queued, true, false, false, false},
      {T::Gather, BWR_COMMAND_GATHER, queued, true, false, false, false},
      {T::Repair, BWR_COMMAND_REPAIR, queued, true, false, false, false},
      {T::Return_Cargo, BWR_COMMAND_RETURN_CARGO, queued, false, false, false, false},
      {T::Load, BWR_COMMAND_LOAD, queued, true, false, false, false},
      {T::Unload_All, BWR_COMMAND_UNLOAD_ALL, queued, false, false, false, false},
      {T::Unload_All_Position, BWR_COMMAND_UNLOAD_ALL_POSITION, queued, false, true, false, false},
      {T::Build, BWR_COMMAND_BUILD, 0, false, true, true, false},
      {T::Train, BWR_COMMAND_TRAIN, 0, false, false, true, false},
      {T::Morph, BWR_COMMAND_MORPH, 0, false, false, true, false},
      {T::Research, BWR_COMMAND_RESEARCH, 0, false, false, true, false},
      {T::Upgrade, BWR_COMMAND_UPGRADE, 0, false, false, true, false},
      {T::Set_Rally_Position, BWR_COMMAND_SET_RALLY_POSITION, 0, false, true, false, false},
      {T::Set_Rally_Unit, BWR_COMMAND_SET_RALLY_UNIT, 0, true, false, false, false},
      {T::Burrow, BWR_COMMAND_BURROW, 0, false, false, false, false},
      {T::Unburrow, BWR_COMMAND_UNBURROW, 0, false, false, false, false},
      {T::Cloak, BWR_COMMAND_CLOAK, 0, false, false, false, false},
      {T::Decloak, BWR_COMMAND_DECLOAK, 0, false, false, false, false},
      {T::Siege, BWR_COMMAND_SIEGE, 0, false, false, false, false},
      {T::Unsiege, BWR_COMMAND_UNSIEGE, 0, false, false, false, false},
      {T::Lift, BWR_COMMAND_LIFT, 0, false, false, false, false},
      {T::Land, BWR_COMMAND_LAND, 0, false, true, false, false},
      {T::Unload, BWR_COMMAND_UNLOAD, 0, true, false, false, false},
      {T::Halt_Construction, BWR_COMMAND_HALT_CONSTRUCTION, 0, false, false, false, false},
      {T::Cancel_Construction, BWR_COMMAND_CANCEL_CONSTRUCTION, 0, false, false, false, false},
      {T::Cancel_Addon, BWR_COMMAND_CANCEL_ADDON, 0, false, false, false, false},
      {T::Cancel_Train, BWR_COMMAND_CANCEL_TRAIN_SLOT, 0, false, false, false, true},
      {T::Cancel_Train_Slot, BWR_COMMAND_CANCEL_TRAIN_SLOT, 0, false, false, false, true},
      {T::Cancel_Morph, BWR_COMMAND_CANCEL_MORPH, 0, false, false, false, false},
      {T::Cancel_Research, BWR_COMMAND_CANCEL_RESEARCH, 0, false, false, false, false},
      {T::Cancel_Upgrade, BWR_COMMAND_CANCEL_UPGRADE, 0, false, false, false, false},
      {T::Use_Tech, BWR_COMMAND_USE_TECH, 0, false, false, true, false},
      {T::Use_Tech_Position, BWR_COMMAND_USE_TECH_POSITION, 0, false, true, true, false},
      {T::Use_Tech_Unit, BWR_COMMAND_USE_TECH_UNIT, 0, true, false, true, false},
      {T::Place_COP, BWR_COMMAND_PLACE_COP, 0, false, true, false, false},
  };
  for (const Case& c : cases) {
    const int extra = c.flags == queued ? 1 : 5;
    const auto sent = submit_one(c.type, 6, 64, 96, extra);
    CHECK(sent.size() == 1);
    if (sent.size() != 1) continue;
    const BwrCommand& got = sent[0].command;
    CHECK(got.unit_count == 1);
    CHECK(sent[0].actor == 1005);
    CHECK(got.kind == c.kind);
    CHECK(got.flags == c.flags);
    CHECK(got.target == (c.uses_target ? 1006u : 0u));
    CHECK(got.x == (c.uses_position ? 64 : 0) && got.y == (c.uses_position ? 96 : 0));
    CHECK(got.type_id == (c.uses_type ? 5u : 0u));
    CHECK(got.slot == (c.uses_slot ? 5u : 0u));
  }
  CHECK(submit_one(T::Move, -1, 1, 2, 0)[0].command.flags == 0);
}

// GameImpl::executeCommand: MakeAddon at the producer's tile plus (4, 1) after makeValid, so never past the map.
void build_addon_places_the_addon_on_the_map() {
  namespace UT = BWAPI::UnitTypes;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->mapWidth = 64;
  data->mapHeight = 64;
  auto& producer = data->units[5];
  producer.type = UT::Terran_Command_Center;
  producer.positionX = 64 * 32 - 64;
  producer.positionY = 48;
  add_unit_command(*data, BWAPI::UnitCommandTypes::Build_Addon, 5, -1, 0, 0, UT::Terran_Comsat_Station);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 1);
  if (sink.sent.size() != 1) return;
  const BwrCommand& got = sink.sent[0].command;
  CHECK(got.kind == BWR_COMMAND_BUILD && got.type_id == static_cast<std::uint32_t>(UT::Terran_Comsat_Station) && got.x == 63 && got.y == 1);
}

void cancel_train_sends_its_extra_as_one_byte() {
  namespace T = BWAPI::UnitCommandTypes;
  for (const auto [extra, byte] : {std::pair{-1, 0xffu}, {-2, 0xfeu}, {-128, 0x80u}}) {
    const auto sent = submit_one(T::Cancel_Train, -1, 0, 0, extra);
    CHECK(sent.size() == 1 && sent[0].command.kind == BWR_COMMAND_CANCEL_TRAIN_SLOT && sent[0].command.slot == byte);
  }
}

void batch_is_submitted_once() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_unit_command(*data, BWAPI::UnitCommandTypes::Move, 1, -1, 10, 20);
  add_unit_command(*data, BWAPI::UnitCommandTypes::Stop, 2);
  add_unit_command(*data, BWAPI::UnitCommandTypes::Attack_Unit, 3, 4);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.submit_calls == 1 && sink.sent.size() == 3);
  CHECK(sink.sent[0].actor == 1001 && sink.sent[1].actor == 1002 && sink.sent[2].actor == 1003);
  CHECK(sink.sent[2].command.target == 1004);
  adapter.drain(*data, 8, true, target_for(sink, *data));
  CHECK(sink.submit_calls == 1);
}

std::string capture_log(const std::function<void()>& run);

// From the client's own setCommandOptimizationLevel and Unit::move to the game: position commands group from level 3 on, twelve units a group.
void a_level_the_client_sets_groups_its_commands() {
  constexpr int kMarines = 15;
  for (const int level : {0, 1, 2, 3}) {
    // The library this process links is the module host's, which marks each game command in the channel past the GameData.
    std::unique_ptr<char[]> memory(new char[BWRAPI::Bwapi44Module::kGameDataMappingSize]());
    BWAPI::GameData* const data = reinterpret_cast<BWAPI::GameData*>(memory.get());
    data->isInGame = true;
    data->playerCount = 1;
    data->self = 0;
    data->enemy = 1;
    data->neutral = 2;
    data->mapWidth = data->mapHeight = 128;
    for (auto& unit : data->units) unit.transport = -1;
    for (int id = 0; id < kMarines; ++id) {
      BWAPI::UnitData& unit = data->units[id];
      unit.id = id;
      unit.exists = true;
      unit.type = BWAPI::UnitTypes::Terran_Marine;
      unit.isCompleted = unit.isPowered = unit.isInterruptible = true;
      unit.positionX = 100 + id;
      unit.positionY = 100;
    }
    data->eventCount = 1;
    data->events[0].type = BWAPI::EventType::MatchStart;
    CommandCheck check;
    check.capture(*data, {});
    {
      std::unique_ptr<BWAPI::GameImpl> client;
      {
        const BWRAPI::Bwapi44Module::ClientGlobals constructing(data, nullptr);
        client = std::make_unique<BWAPI::GameImpl>(data);
      }
      const BWRAPI::Bwapi44Module::ClientGlobals globals(data, client.get());
      BWRAPI::Bwapi44Module::client_update(*client, *data);
      client->setCommandOptimizationLevel(level);
      for (int id = 0; id < kMarines; ++id) CHECK(client->getUnit(id)->move(BWAPI::Position(320, 640)));
    }
    FakeSink sink;
    CommandAdapter adapter;
    const CommandTarget target{&sink, [](int id) -> std::uint64_t { return 1000 + id; }, [](int) { return 0; },
                               [](int) { return false; }, [](int) { return 0; }, &check};
    adapter.drain(*data, 7, true, target);
    if (level < 3) {
      CHECK(sink.sent.size() == kMarines && adapter.last_actions().selections == kMarines);
      for (const FakeSink::Sent& entry : sink.sent)
        CHECK(entry.command.kind == BWR_COMMAND_MOVE && entry.command.unit_count == 1);
    } else {
      CHECK(sink.sent.size() == 2 && adapter.last_actions().selections == 2);
      for (const FakeSink::Sent& entry : sink.sent)
        CHECK(entry.command.kind == BWR_COMMAND_RIGHT_CLICK_POSITION && entry.command.x == 320 && entry.command.y == 640);
      CHECK(sink.sent.size() == 2 && sink.sent[0].units.size() == 12 && sink.sent[1].units.size() == 3);
    }
  }
}

void optimizer_groups_by_level() {
  namespace T = BWAPI::UnitCommandTypes;
  namespace C = BWAPIC::CommandType;
  const auto moves = [](BWAPI::GameData& data) {
    add_unit_command(data, T::Move, 1, -1, 10, 20);
    add_unit_command(data, T::Move, 2, -1, 10, 20);
  };
  const auto stops = [](BWAPI::GameData& data) {
    add_unit_command(data, T::Stop, 3);
    add_unit_command(data, T::Stop, 4);
    add_unit_command(data, T::Stop, 5);
  };
  {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    moves(*data);
    stops(*data);
    add_game_command(*data, C::SetCommandOptimizerLevel, 0);
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 5);
    for (const FakeSink::Sent& entry : sink.sent) CHECK(entry.command.unit_count == 1);
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_MOVE);
  }
  for (const int level : {1, 2}) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    add_game_command(*data, C::SetCommandOptimizerLevel, level);
    moves(*data);
    stops(*data);
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 3);
    if (sink.sent.size() != 3) continue;
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_MOVE);
    CHECK(sink.sent[0].units == std::vector<std::uint64_t>{1001});
    CHECK(sink.sent[1].command.kind == BWR_COMMAND_MOVE);
    CHECK(sink.sent[1].units == std::vector<std::uint64_t>{1002});
    CHECK(sink.sent[2].command.kind == BWR_COMMAND_STOP);
    CHECK(sink.sent[2].units == std::vector<std::uint64_t>({1005, 1004, 1003}));
  }
  {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    add_game_command(*data, C::SetCommandOptimizerLevel, 3);
    moves(*data);
    add_unit_command(*data, T::Move, 3, -1, 11, 21);
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 2);
    if (sink.sent.size() == 2) {
      CHECK(sink.sent[0].command.kind == BWR_COMMAND_RIGHT_CLICK_POSITION);
      CHECK(sink.sent[0].units == std::vector<std::uint64_t>{1003});
      CHECK(sink.sent[0].command.x == 11 && sink.sent[0].command.y == 21);
      CHECK(sink.sent[1].command.kind == BWR_COMMAND_RIGHT_CLICK_POSITION);
      CHECK(sink.sent[1].units == std::vector<std::uint64_t>({1002, 1001}));
      CHECK(sink.sent[1].command.x == 10 && sink.sent[1].command.y == 20);
    }
  }
  {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    add_game_command(*data, C::SetCommandOptimizerLevel, 4);
    add_unit_command(*data, T::Move, 1, -1, 35, 67);
    add_unit_command(*data, T::Move, 2, -1, 40, 72);
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 1);
    if (!sink.sent.empty()) {
      CHECK(sink.sent[0].command.kind == BWR_COMMAND_MOVE);
      CHECK(sink.sent[0].command.x == 32 && sink.sent[0].command.y == 64);
      CHECK(sink.sent[0].units == std::vector<std::uint64_t>({1002, 1001}));
    }
  }
}

void optimizer_groups_only_equal_commands() {
  namespace T = BWAPI::UnitCommandTypes;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  add_unit_command(*data, T::Attack_Unit, 1, 6);
  add_unit_command(*data, T::Attack_Unit, 2, 6);
  add_unit_command(*data, T::Attack_Unit, 3, 7);
  add_unit_command(*data, T::Hold_Position, 4, -1, 0, 0, 1);
  add_unit_command(*data, T::Hold_Position, 5, -1, 0, 0, 1);
  add_unit_command(*data, T::Stop, 6);
  add_unit_command(*data, T::Stop, 6);
  add_unit_command(*data, T::Stop, 7);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 5);
  if (sink.sent.size() == 5) {
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_HOLD_POSITION);
    CHECK(sink.sent[0].command.flags == BWR_COMMAND_FLAG_QUEUED && sink.sent[0].units == std::vector<std::uint64_t>{1004});
    CHECK(sink.sent[1].units.size() == 1 && sink.sent[1].units[0] == 1005);
    CHECK(sink.sent[2].command.kind == BWR_COMMAND_ATTACK_UNIT && sink.sent[2].command.target == 1007);
    CHECK(sink.sent[2].units == std::vector<std::uint64_t>{1003});
    CHECK(sink.sent[3].command.kind == BWR_COMMAND_ATTACK_UNIT && sink.sent[3].command.target == 1006);
    CHECK(sink.sent[3].units == std::vector<std::uint64_t>({1002, 1001}));
    CHECK(sink.sent[4].command.kind == BWR_COMMAND_STOP);
    CHECK(sink.sent[4].units == std::vector<std::uint64_t>({1007, 1006, 1006}));
  }

  auto split = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*split, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  for (int unit = 1; unit <= 30; ++unit) add_unit_command(*split, T::Stop, unit);
  FakeSink split_sink;
  CommandAdapter split_adapter;
  split_adapter.drain(*split, 7, true, target_for(split_sink, *split));
  CHECK(split_sink.sent.size() == 3);
  if (split_sink.sent.size() == 3) {
    CHECK(split_sink.sent[0].command.unit_count == 12 && split_sink.sent[0].units.front() == 1030 &&
          split_sink.sent[0].units.back() == 1019);
    CHECK(split_sink.sent[1].command.unit_count == 12 && split_sink.sent[1].units.front() == 1018 &&
          split_sink.sent[1].units.back() == 1007);
    CHECK(split_sink.sent[2].command.unit_count == 6 && split_sink.sent[2].units.front() == 1006 &&
          split_sink.sent[2].units.back() == 1001);
  }
}

void optimizer_groups_what_official_groups() {
  namespace T = BWAPI::UnitCommandTypes;
  namespace Tech = BWAPI::TechTypes::Enum;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  add_unit_command(*data, T::Train, 1, -1, 0, 0, 7);
  add_unit_command(*data, T::Train, 2, -1, 0, 0, 7);
  add_unit_command(*data, T::Research, 1, -1, 0, 0, 2);
  add_unit_command(*data, T::Research, 2, -1, 0, 0, 2);
  add_unit_command(*data, T::Unload, 1, 6);
  add_unit_command(*data, T::Unload, 2, 6);
  add_unit_command(*data, T::Lift, 1);
  add_unit_command(*data, T::Lift, 2);
  add_unit_command(*data, T::Use_Tech_Unit, 1, 6, 0, 0, Tech::Archon_Warp);
  add_unit_command(*data, T::Use_Tech_Unit, 2, 6, 0, 0, Tech::Archon_Warp);
  add_unit_command(*data, T::Use_Tech, 1, -1, 0, 0, Tech::Tank_Siege_Mode);
  add_unit_command(*data, T::Use_Tech, 2, -1, 0, 0, Tech::Tank_Siege_Mode);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 7);
  if (sink.sent.size() != 7) return;
  const auto& sent = sink.sent;
  CHECK(sent[0].command.kind == BWR_COMMAND_RESEARCH && sent[0].units == std::vector<std::uint64_t>{1001});
  CHECK(sent[1].command.kind == BWR_COMMAND_RESEARCH && sent[1].units == std::vector<std::uint64_t>{1002});
  CHECK(sent[2].command.kind == BWR_COMMAND_TRAIN && sent[2].units == std::vector<std::uint64_t>({1002, 1001}));
  CHECK(sent[3].command.kind == BWR_COMMAND_SIEGE && sent[3].units == std::vector<std::uint64_t>({1002, 1001}));
  CHECK(sent[4].command.kind == BWR_COMMAND_LIFT && sent[4].units == std::vector<std::uint64_t>({1002, 1001}));
  CHECK(sent[5].command.kind == BWR_COMMAND_UNLOAD && sent[5].command.target == 1006 &&
        sent[5].units == std::vector<std::uint64_t>({1002, 1001}));
  CHECK(sent[6].command.kind == BWR_COMMAND_USE_TECH_UNIT && sent[6].command.target == 0 &&
        sent[6].command.type_id == static_cast<std::uint32_t>(Tech::Archon_Warp) &&
        sent[6].units == std::vector<std::uint64_t>({1002, 1001}));
}

// CommandOptimizer::flush hands out 12 units, then goes on from the next command, which may lead another key.
void optimizer_groups_beyond_twelve_in_official_order() {
  namespace T = BWAPI::UnitCommandTypes;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 3);
  add_unit_command(*data, T::Move, 20, -1, 128, 128);
  add_unit_command(*data, T::Move, 21, -1, 64, 64);
  add_unit_command(*data, T::Move, 22, -1, 128, 128);
  for (int unit = 23; unit < 35; ++unit) add_unit_command(*data, T::Move, unit, -1, 64, 64);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 3);
  if (sink.sent.size() != 3) return;
  std::vector<std::uint64_t> twelve;
  for (int unit = 34; unit >= 23; --unit) twelve.push_back(1000 + unit);
  CHECK(sink.sent[0].units == twelve && sink.sent[0].command.x == 64);
  CHECK(sink.sent[1].units == std::vector<std::uint64_t>({1022, 1020}) && sink.sent[1].command.x == 128);
  CHECK(sink.sent[2].units == std::vector<std::uint64_t>{1021} && sink.sent[2].command.x == 64);
  CHECK(adapter.last_actions().selections == 3 && adapter.last_actions().commands == 3);
}

// UnitImpl::prepareIssueCommand gives a Hatchery's Train of a larva's type to a larva of it that can take it; without
// one canIssueCommand refuses it.
void a_hatcherys_train_goes_to_its_larva() {
  namespace UT = BWAPI::UnitTypes;
  for (const bool usable : {true, false}) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->isInGame = true;
    data->playerCount = 1;
    data->self = 0;
    data->enemy = 1;
    data->neutral = 2;
    data->mapWidth = data->mapHeight = 128;
    auto& self = data->players[0];
    self.minerals = self.gas = 1000;
    for (int race = 0; race < 3; ++race) self.supplyTotal[race] = 400;
    std::fill(std::begin(self.isUnitAvailable), std::end(self.isUnitAvailable), true);
    self.completedUnitCount[UT::Zerg_Hatchery] = self.allUnitCount[UT::Zerg_Hatchery] = 1;
    self.completedUnitCount[UT::Zerg_Larva] = self.allUnitCount[UT::Zerg_Larva] = 1;
    for (auto& unit : data->units) unit.transport = unit.hatchery = -1;
    const auto add = [&](int id, BWAPI::UnitType type) -> BWAPI::UnitData& {
      BWAPI::UnitData& unit = data->units[id];
      unit.id = id;
      unit.exists = true;
      unit.type = type;
      unit.isCompleted = unit.isPowered = unit.isInterruptible = true;
      unit.positionX = unit.positionY = 320;
      unit.hitPoints = type.maxHitPoints();
      return unit;
    };
    add(0, UT::Zerg_Hatchery);
    add(1, UT::Zerg_Larva).hatchery = 0;
    if (!usable) data->units[1].isCompleted = false;
    data->initialUnitCount = 2;
    data->eventCount = 1;
    data->events[0].type = BWAPI::EventType::MatchStart;
    CommandCheck check;
    check.capture(*data, {});
    add_unit_command(*data, BWAPI::UnitCommandTypes::Train, 0, -1, 0, 0, UT::Zerg_Drone);
    FakeSink sink;
    CommandAdapter adapter;
    const CommandTarget target{&sink, [](int id) -> std::uint64_t { return 1000 + id; }, [](int) { return 0; },
                               [](int) { return false; }, [](int) { return 0; }, &check};
    adapter.drain(*data, 7, true, target);
    CHECK(sink.sent.size() == (usable ? 1u : 0u));
    if (sink.sent.size() != 1) continue;
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_TRAIN && sink.sent[0].command.type_id == static_cast<std::uint32_t>(UT::Zerg_Drone));
    CHECK(sink.sent[0].actor == 1001u);
  }
}

// CommandOptimizer::flush runs even a group of one without its unit (a Reaver's Stop is the plain Stop), so it goes as a group.
void a_group_of_one_runs_as_a_group() {
  namespace T = BWAPI::UnitCommandTypes;
  for (const int level : {0, 1}) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, level);
    add_unit_command(*data, T::Stop, 5);
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 1);
    if (sink.sent.size() != 1) continue;
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_STOP && sink.sent[0].units == std::vector<std::uint64_t>{1005});
    CHECK(((sink.sent[0].command.flags & BWR_COMMAND_FLAG_AS_GROUP) != 0) == (level == 1));
  }
}

// CommandOptimizer::add rewrites its own copy: a command it does not take runs as the client wrote it.
void a_command_the_optimizer_leaves_keeps_its_form() {
  namespace T = BWAPI::UnitCommandTypes;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->units[5].type = BWAPI::UnitTypes::Protoss_Photon_Cannon;
  data->units[6].player = 1;
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 1);
  add_unit_command(*data, T::Attack_Unit, 5, 6);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 1 && sink.sent[0].command.kind == BWR_COMMAND_ATTACK_UNIT);
}

void optimizer_level_persists_and_resets() {
  namespace T = BWAPI::UnitCommandTypes;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 9);
  add_unit_command(*data, T::Move, 1, -1, 33, 33);
  add_unit_command(*data, T::Move, 2, -1, 33, 33);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 1);
  if (!sink.sent.empty())
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_MOVE && sink.sent[0].command.x == 32 &&
          sink.sent[0].command.y == 32);
  add_unit_command(*data, T::Stop, 1);
  add_unit_command(*data, T::Stop, 2);
  adapter.drain(*data, 8, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 2 && sink.sent[1].command.unit_count == 2);
  adapter.start_match();
  add_unit_command(*data, T::Stop, 1);
  add_unit_command(*data, T::Stop, 2);
  adapter.drain(*data, 9, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 5);
  if (sink.sent.size() != 5) return;
  CHECK(sink.sent[2].command.kind == BWR_COMMAND_SET_LOCAL_ORDERS && sink.sent[2].command.x == 0);
  CHECK(sink.sent[3].command.unit_count == 1 && sink.sent[4].command.unit_count == 1);
}

void optimizer_rewrites_commands_like_official() {
  namespace T = BWAPI::UnitCommandTypes;
  namespace Tech = BWAPI::TechTypes::Enum;
  namespace U = BWAPI::UnitTypes::Enum;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  data->self = 0;
  data->players[0].isEnemy[1] = false;
  data->units[5].type = U::Terran_Marine;
  data->units[6].type = U::Terran_Ghost;
  data->units[6].player = 1;
  data->units[7].type = U::Resource_Mineral_Field;
  data->units[8].type = U::Terran_Command_Center;
  data->units[8].player = 1;
  data->units[9].type = U::Zerg_Queen;
  add_unit_command(*data, T::Attack_Unit, 5, 6);
  add_unit_command(*data, T::Attack_Unit, 5, 7);
  add_unit_command(*data, T::Gather, 5, 7);
  add_unit_command(*data, T::Set_Rally_Position, 1, -1, 10, 20);
  add_unit_command(*data, T::Use_Tech_Unit, 9, 8, 0, 0, Tech::Infestation);
  add_unit_command(*data, T::Train, 5, -1, 0, 0, 7);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 6);
  if (sink.sent.size() != 6) return;
  const auto& sent = sink.sent;
  CHECK(sent[0].command.kind == BWR_COMMAND_ATTACK_UNIT && sent[0].command.target == 1007);
  CHECK(sent[1].command.kind == BWR_COMMAND_TRAIN && sent[1].command.type_id == 7);
  CHECK(sent[2].command.kind == BWR_COMMAND_SET_RALLY_POSITION && sent[2].command.x == 0 &&
        sent[2].command.y == 0);
  CHECK(sent[3].command.kind == BWR_COMMAND_SMART_TARGET_UNIT && sent[3].command.target == 1008);
  CHECK(sent[4].command.kind == BWR_COMMAND_SMART_TARGET_UNIT && sent[4].command.target == 1007);
  CHECK(sent[5].command.kind == BWR_COMMAND_SMART_TARGET_UNIT && sent[5].command.target == 1006 &&
        sent[5].units == std::vector<std::uint64_t>{1005});

  data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 3);
  data->units[1].type = U::Terran_Factory;
  data->units[2].type = U::Protoss_Carrier;
  data->units[3].type = U::Protoss_Reaver;
  add_unit_command(*data, T::Set_Rally_Position, 1, -1, 40, 60);
  add_unit_command(*data, T::Set_Rally_Unit, 1, 4);
  add_unit_command(*data, T::Set_Rally_Position, 2, -1, 40, 60);
  add_unit_command(*data, T::Train, 2, -1, 0, 0, U::Protoss_Scarab);
  add_unit_command(*data, T::Train, 3, -1, 0, 0, U::Protoss_Interceptor);
  FakeSink carrier_sink;
  CommandAdapter carrier_adapter;
  carrier_adapter.drain(*data, 7, true, target_for(carrier_sink, *data));
  CHECK(carrier_sink.sent.size() == 4);
  if (carrier_sink.sent.size() != 4) return;
  const auto& carrier = carrier_sink.sent;
  CHECK(carrier[0].command.kind == BWR_COMMAND_TRAIN &&
        carrier[0].command.type_id == static_cast<std::uint32_t>(U::Protoss_Interceptor) &&
        carrier[0].units == std::vector<std::uint64_t>({1003, 1002}));
  CHECK(carrier[1].command.kind == BWR_COMMAND_SET_RALLY_POSITION);
  CHECK(carrier[2].command.kind == BWR_COMMAND_RIGHT_CLICK_POSITION && carrier[2].command.x == 40 &&
        carrier[2].command.y == 60);
  CHECK(carrier[3].command.kind == BWR_COMMAND_SMART_TARGET_UNIT && carrier[3].command.target == 1004);

  data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  data->units[1].type = U::Terran_Siege_Tank_Siege_Mode;
  data->units[2].type = U::Terran_Siege_Tank_Tank_Mode;
  data->units[3].type = U::Terran_Wraith;
  data->units[3].isCloaked = true;
  data->units[4].type = U::Terran_Wraith;
  data->units[5].type = U::Zerg_Zergling;
  data->units[5].isBurrowed = true;
  add_unit_command(*data, T::Use_Tech, 1, -1, 0, 0, Tech::Tank_Siege_Mode);
  add_unit_command(*data, T::Use_Tech, 2, -1, 0, 0, Tech::Tank_Siege_Mode);
  add_unit_command(*data, T::Use_Tech, 3, -1, 0, 0, Tech::Personnel_Cloaking);
  add_unit_command(*data, T::Use_Tech, 4, -1, 0, 0, Tech::Personnel_Cloaking);
  add_unit_command(*data, T::Use_Tech, 5, -1, 0, 0, Tech::Burrowing);
  FakeSink toggle_sink;
  CommandAdapter toggle_adapter;
  toggle_adapter.drain(*data, 7, true, target_for(toggle_sink, *data));
  CHECK(toggle_sink.sent.size() == 5);
  if (toggle_sink.sent.size() != 5) return;
  CHECK(toggle_sink.sent[0].command.kind == BWR_COMMAND_UNBURROW && toggle_sink.sent[0].units == std::vector<std::uint64_t>{1005});
  CHECK(toggle_sink.sent[1].command.kind == BWR_COMMAND_CLOAK && toggle_sink.sent[1].units == std::vector<std::uint64_t>{1004});
  CHECK(toggle_sink.sent[2].command.kind == BWR_COMMAND_DECLOAK && toggle_sink.sent[2].units == std::vector<std::uint64_t>{1003});
  CHECK(toggle_sink.sent[3].command.kind == BWR_COMMAND_SIEGE && toggle_sink.sent[3].units == std::vector<std::uint64_t>{1002});
  CHECK(toggle_sink.sent[4].command.kind == BWR_COMMAND_UNSIEGE && toggle_sink.sent[4].units == std::vector<std::uint64_t>{1001});
}

void optimizer_splits_groups_by_unit_state() {
  namespace T = BWAPI::UnitCommandTypes;
  namespace Tech = BWAPI::TechTypes::Enum;
  namespace U = BWAPI::UnitTypes::Enum;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  data->units[1].type = U::Terran_Missile_Turret;
  data->units[2].type = U::Terran_Marine;
  data->units[3].type = U::Terran_Marine;
  data->units[3].isCloaked = true;
  data->units[6].type = U::Resource_Mineral_Field;
  data->units[6].player = 11;
  add_unit_command(*data, T::Attack_Unit, 1, 6);
  add_unit_command(*data, T::Attack_Unit, 2, 6);
  add_unit_command(*data, T::Use_Tech, 2, -1, 0, 0, Tech::Stim_Packs);
  add_unit_command(*data, T::Use_Tech, 3, -1, 0, 0, Tech::Stim_Packs);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 4);
  if (sink.sent.size() == 4) {
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_ATTACK_UNIT && sink.sent[0].units.size() == 1);
    CHECK(sink.sent[1].command.kind == BWR_COMMAND_ATTACK_UNIT && sink.sent[1].units.size() == 1);
    CHECK(sink.sent[2].command.kind == BWR_COMMAND_USE_TECH && sink.sent[2].units.size() == 1);
    CHECK(sink.sent[3].command.kind == BWR_COMMAND_USE_TECH && sink.sent[3].units.size() == 1);
  }

  const auto trains = [](BWAPI::GameData& data) {
    add_unit_command(data, T::Train, 1, -1, 0, 0, 0);
    add_unit_command(data, T::Train, 2, -1, 0, 0, 0);
  };
  for (const int level : {1, 2}) {
    auto barracks = BWRAPI::Bwapi44Module::new_game_data();
    add_game_command(*barracks, BWAPIC::CommandType::SetCommandOptimizerLevel, level);
    barracks->units[1].type = U::Terran_Barracks;
    barracks->units[2].type = U::Terran_Barracks;
    trains(*barracks);
    FakeSink barracks_sink;
    CommandAdapter barracks_adapter;
    barracks_adapter.drain(*barracks, 7, true, target_for(barracks_sink, *barracks));
    if (level == 1) {
      CHECK(barracks_sink.sent.size() == 2);
      for (const FakeSink::Sent& entry : barracks_sink.sent) CHECK(entry.command.unit_count == 1);
    } else {
      CHECK(barracks_sink.sent.size() == 1 &&
            barracks_sink.sent[0].units == std::vector<std::uint64_t>({1002, 1001}));
    }
  }
}

void optimizer_level4_rewrites_unit_techs_to_positions() {
  namespace T = BWAPI::UnitCommandTypes;
  namespace Tech = BWAPI::TechTypes::Enum;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  data->units[5].type = BWAPI::UnitTypes::Enum::Terran_Science_Vessel;
  data->units[6].positionX = 101;
  data->units[6].positionY = 205;
  add_unit_command(*data, T::Use_Tech_Unit, 5, 6, 0, 0, Tech::Scanner_Sweep);
  add_unit_command(*data, T::Use_Tech_Position, 4, -1, 96, 192, Tech::Scanner_Sweep);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 2);
  if (sink.sent.size() == 2) {
    CHECK(sink.sent[0].command.x == 96 && sink.sent[0].command.y == 192 &&
          sink.sent[0].units == std::vector<std::uint64_t>{1004});
    CHECK(sink.sent[1].command.kind == BWR_COMMAND_USE_TECH_POSITION &&
          sink.sent[1].command.target == 0 && sink.sent[1].command.x == 101 &&
          sink.sent[1].command.y == 205 && sink.sent[1].units == std::vector<std::uint64_t>{1005});
  }
}

void apm_actions_follow_submitted_groups() {
  namespace T = BWAPI::UnitCommandTypes;
  namespace Tech = BWAPI::TechTypes::Enum;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_unit_command(*data, T::Move, 1, -1, 10, 20);
  add_unit_command(*data, T::Unload, 1, 6);
  add_unit_command(*data, T::Use_Tech_Unit, 1, 6, 0, 0, Tech::Archon_Warp);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(adapter.last_actions().selections == 3 && adapter.last_actions().commands == 3);

  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 2);
  add_unit_command(*data, T::Unload, 1, 6);
  add_unit_command(*data, T::Unload, 2, 6);
  for (int unit = 1; unit <= 30; ++unit) add_unit_command(*data, T::Stop, unit);
  for (int unit = 1; unit <= 12; ++unit) add_unit_command(*data, T::Hold_Position, unit);
  add_unit_command(*data, T::Hold_Position, 1);
  adapter.drain(*data, 8, true, target_for(sink, *data));
  CHECK(adapter.last_actions().selections == 6 && adapter.last_actions().commands == 6);

  add_unit_command(*data, T::Stop, 1);
  adapter.drain(*data, 9, true);
  CHECK(adapter.last_actions().selections == 0 && adapter.last_actions().commands == 0);
  sink.submit_status = BWR_NO_DLL;
  add_unit_command(*data, T::Stop, 1);
  capture_log([&] { adapter.drain(*data, 10, true, target_for(sink, *data)); });
  CHECK(adapter.last_actions().selections == 0 && adapter.last_actions().commands == 0);
}

std::string capture_log(const std::function<void()>& run) {
  std::ostringstream log;
  auto* previous = std::cerr.rdbuf(log.rdbuf());
  run();
  std::cerr.rdbuf(previous);
  return log.str();
}

void unmappable_commands_are_logged() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_unit_command(*data, BWAPI::UnitCommandTypes::Move, 99, -1, 1, 2);
  add_unit_command(*data, BWAPI::UnitCommandTypes::Attack_Unit, 1, 99);
  add_unit_command(*data, BWAPI::UnitCommandTypes::Stop, 1);
  add_unit_command(*data, BWAPI::UnitCommandTypes::None, 1);
  FakeSink sink;
  CommandAdapter adapter;
  const std::string log = capture_log([&] { adapter.drain(*data, 7, true, target_for(sink, *data)); });
  CHECK(sink.sent.size() == 1 && sink.sent[0].command.kind == BWR_COMMAND_STOP);
  CHECK(log.find("status=not_executed reason=unit 99 is not a live unit") != std::string::npos);
  CHECK(log.find("status=not_executed reason=target unit 99 is not a live unit") != std::string::npos);
  CHECK(log.find("has no game command") != std::string::npos);
}

void game_commands_map_to_bwr_commands() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  const std::string path = "maps\\(2)Destination.scx";
  std::memcpy(data->strings[0], path.c_str(), path.size() + 1);
  data->stringCount = 1;
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetAllies, 3, 2);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetAllies, 4, 7);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetVision, 2, 5);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetVision, 9, 1);
  data->commands[data->commandCount++] = BWAPIC::Command(C::PingMinimap, 320, 640);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetRevealAll, 9, 0);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetMap, 0, 0);
  add_unit_command(*data, BWAPI::UnitCommandTypes::Stop, 1);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 7);
  if (sink.sent.size() != 7) return;
  const auto& sent = sink.sent;
  CHECK(sent[0].command.kind == BWR_COMMAND_SET_ALLIES && sent[0].command.x == 4 && sent[0].command.y == 2);
  CHECK(sent[1].command.kind == BWR_COMMAND_SET_ALLIES && sent[1].command.x == 3 && sent[1].command.y == 1);
  CHECK(sent[2].command.kind == BWR_COMMAND_SET_VISION && sent[2].command.x == 5 && sent[2].command.y == 1);
  CHECK(sent[3].command.kind == BWR_COMMAND_PING_MINIMAP && sent[3].command.x == 320 && sent[3].command.y == 640);
  CHECK(sent[4].command.kind == BWR_COMMAND_SET_REVEAL_ALL && sent[4].command.x == 1);
  CHECK(sent[5].command.kind == BWR_COMMAND_SET_MAP && sent[5].command.unit_count == 0);
  CHECK(std::string(sent[5].command.text) == path);
  CHECK(sent[6].command.kind == BWR_COMMAND_STOP);
}

void gui_off_stops_drawing_and_screen_commands() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  std::memcpy(data->strings[0], "hello", 6);
  data->stringCount = 1;
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetGui, 0, 0);
  data->commands[data->commandCount++] = BWAPIC::Command(C::Printf, 0, 0);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetScreenPosition, 64, 64);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetGui, 1, 0);
  data->commands[data->commandCount++] = BWAPIC::Command(C::Printf, 0, 0);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 4);
  if (sink.sent.size() != 4) return;
  CHECK(sink.sent[0].command.kind == BWR_COMMAND_SET_GUI && sink.sent[0].command.x == 0);
  CHECK(sink.sent[1].command.kind == BWR_COMMAND_SET_FRAME_SKIP && sink.sent[1].command.x == 9999999);
  CHECK(sink.sent[2].command.kind == BWR_COMMAND_SET_GUI && sink.sent[2].command.x == 1);
  CHECK(sink.sent[3].command.kind == BWR_COMMAND_PRINT_TEXT);
  CHECK(data->hasGUI);
}

void failed_submit_is_logged() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_unit_command(*data, BWAPI::UnitCommandTypes::Stop, 1);
  FakeSink sink;
  sink.submit_status = BWR_NO_DLL;
  CommandAdapter adapter;
  const std::string log = capture_log([&] { adapter.drain(*data, 7, true, target_for(sink, *data)); });
  CHECK(log.find("bwr_submit failed with status 6") != std::string::npos);
  CHECK(sink.sent.empty());
}

void submitted_commands_keep_client_form() {
  namespace T = BWAPI::UnitCommandTypes;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, 4);
  add_unit_command(*data, T::Move, 1, -1, 37, 45);
  add_unit_command(*data, T::Move, 1, -1, 37, 45);
  add_unit_command(*data, T::Stop, 99);
  FakeSink sink;
  CommandAdapter adapter;
  capture_log([&] { adapter.drain(*data, 7, true, target_for(sink, *data)); });
  const auto& recorded = sink.state->recorded;
  CHECK(recorded.size() == 2);
  for (const auto& command : recorded)
    CHECK(command.type == T::Move && command.unit->getID() == 1 && command.x == 37 && command.y == 45);
}

void chat_commands_parse_official_lines() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  ChatCommands chat;
  const auto line_of = [&](const BWAPIC::Command& command) {
    return std::string(data->strings[command.value1]);
  };
  CHECK(chat.parse("/leave", *data));
  CHECK(data->commandCount == 1 && data->commands[0].type == C::LeaveGame);
  CHECK(chat.parse("/speed 42", *data));
  CHECK(data->commands[1].type == C::SetLocalSpeed && data->commands[1].value1 == 42);
  CHECK(data->commands[2].type == C::Printf && line_of(data->commands[2]) == "Changed game speed");
  CHECK(chat.parse("/speed", *data));
  CHECK(data->commands[3].type == C::SetLocalSpeed && data->commands[3].value1 == -1);
  CHECK(data->commands[4].type == C::Printf && line_of(data->commands[4]) == "Changed game speed");
  CHECK(chat.parse("/fs 3", *data));
  CHECK(data->commands[5].type == C::SetFrameSkip && data->commands[5].value1 == 3);
  CHECK(data->commands[6].type == C::Printf && line_of(data->commands[6]) == "Altered frame skip");
  CHECK(chat.parse("/fs", *data));
  CHECK(data->commands[7].type == C::SetFrameSkip && data->commands[7].value1 == 1);
  CHECK(data->commands[8].type == C::Printf && line_of(data->commands[8]) == "Altered frame skip");
  CHECK(chat.parse("/restart", *data));
  CHECK(data->commands[9].type == C::RestartGame);
  CHECK(chat.parse("/nogui", *data));
  CHECK(data->commands[10].type == C::SetGui && data->commands[10].value1 == 0);
  CHECK(data->commands[11].type == C::Printf && line_of(data->commands[11]) == "GUI: enabled");
  CHECK(chat.parse("/grid", *data) && chat.grid);
  CHECK(data->commands[12].type == C::Printf &&
        line_of(data->commands[12]) == "Matrix grid enabled");
  CHECK(chat.parse("/grid", *data) && !chat.grid);
  CHECK(data->commands[13].type == C::Printf &&
        line_of(data->commands[13]) == "Matrix grid disabled");
  CHECK(chat.parse("/fps", *data) && chat.showfps);
  CHECK(data->commands[14].type == C::Printf &&
        line_of(data->commands[14]) == "FPS display enabled");
  const int before_cheats = data->commandCount;
  CHECK(chat.parse("/cheats", *data));
  CHECK(data->commandCount - before_cheats == 15);
  for (int i = before_cheats; i < data->commandCount; ++i)
    CHECK(data->commands[i].type == C::SendText);
  CHECK(line_of(data->commands[before_cheats]) == "power overwhelming");
  CHECK(line_of(data->commands[before_cheats + 7]) == "something for nothing");
  CHECK(line_of(data->commands[before_cheats + 10]) == "show me the money");
  for (const char* not_a_command : {"", "hello", "/x", "/speedX"})
    CHECK(!chat.parse(not_a_command, *data));
}

// parseText reads the line with a stringstream: the first word picks the command, the rest only feeds an int, and a number
// that does not parse is 0 (past the range, the limit).
void chat_command_arguments_read_as_a_stringstream_does() {
  namespace C = BWAPIC::CommandType;
  const auto run = [](const char* line) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->hasGUI = true;
    ChatCommands chat;
    const bool parsed = chat.parse(line, *data);
    return std::make_pair(parsed, std::move(data));
  };
  auto [leaves, leave] = run("  \t/leave now please");
  CHECK(leaves && leave->commandCount == 1 && leave->commands[0].type == C::LeaveGame);
  auto [words, speed] = run("/speed fast");
  CHECK(words && speed->commands[0].type == C::SetLocalSpeed && speed->commands[0].value1 == 0);
  auto [past, large] = run("/speed 99999999999");
  CHECK(past && large->commands[0].value1 == (std::numeric_limits<int>::max)());
  auto [negative, skip] = run("/fs -2 3");
  CHECK(negative && skip->commands[0].type == C::SetFrameSkip && skip->commands[0].value1 == -2);
  auto [letters, skipped] = run("/fs x");
  CHECK(letters && skipped->commands[0].value1 == 0);
  for (const char* other : {"/LEAVE", "/Speed 3", "/speed3", "/leaveX", "/ speed 3", "speed 3", " "}) {
    auto [parsed, untouched] = run(other);
    CHECK(!parsed && untouched->commandCount == 0 && !ChatCommands::recognizes(other));
  }
}

void recognized_chat_command_reaches_the_game() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  ChatCommands chat;
  CHECK(chat.parse("/speed 42", *data));
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 2);
  if (sink.sent.size() == 2) {
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_SET_SPEED && sink.sent[0].command.x == 42 &&
          sink.sent[0].command.y == 0);
    CHECK(sink.sent[1].command.kind == BWR_COMMAND_PRINT_TEXT);
    CHECK(std::string(sink.sent[1].command.text) == "Changed game speed");
  }
  CHECK(data->commandCount == 0);
}

void set_local_speed_follows_the_speed_override() {
  namespace C = BWAPIC::CommandType;
  const auto speeds_sent = [](int value2, std::optional<int> speed_override) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->commands[data->commandCount++] = BWAPIC::Command(C::SetLocalSpeed, 42, value2);
    FakeSink sink;
    CommandAdapter adapter;
    CommandTarget target = target_for(sink, *data);
    target.speed_override = speed_override;
    adapter.drain(*data, 7, true, target);
    std::vector<BwrCommand> speeds;
    for (const auto& sent : sink.sent)
      if (sent.command.kind == BWR_COMMAND_SET_SPEED) speeds.push_back(sent.command);
    return speeds;
  };
  auto speeds = speeds_sent(0, std::nullopt);
  CHECK(speeds.size() == 1 && speeds[0].x == 42 && speeds[0].y == 0);
  CHECK(speeds_sent(0, 0).empty());
  speeds = speeds_sent(1, 0);
  CHECK(speeds.size() == 1 && speeds[0].x == 42 && speeds[0].y == 0);
  speeds = speeds_sent(1, std::nullopt);
  CHECK(speeds.size() == 1 && speeds[0].x == 42);
}

// A cheat line is the game's cheat command for that one cheat; the game toggles it in the set it holds.
void single_player_cheat_text_becomes_game_cheat() {
  const auto send = [](BWAPI::GameData& data, const char* text) {
    std::memcpy(data.strings[data.stringCount], text, std::strlen(text) + 1);
    data.commands[data.commandCount++] =
        BWAPIC::Command(BWAPIC::CommandType::SendText, data.stringCount++, 0);
  };
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  send(*data, "Power Overwhelming");
  send(*data, "power overwhelming");
  send(*data, "show me the money");
  send(*data, "show me the money");
  send(*data, "hello");
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 5);
  if (sink.sent.size() == 5) {
    CHECK(sink.sent[0].command.kind == BWR_COMMAND_USE_CHEAT && sink.sent[0].command.x == BWR_CHEAT_POWER_OVERWHELMING);
    CHECK(sink.sent[1].command.kind == BWR_COMMAND_USE_CHEAT && sink.sent[1].command.x == BWR_CHEAT_POWER_OVERWHELMING);
    CHECK(sink.sent[2].command.kind == BWR_COMMAND_USE_CHEAT && sink.sent[2].command.x == BWR_CHEAT_SHOW_ME_THE_MONEY);
    CHECK(sink.sent[3].command.kind == BWR_COMMAND_USE_CHEAT && sink.sent[3].command.x == BWR_CHEAT_SHOW_ME_THE_MONEY);
    CHECK(sink.sent[4].command.kind == BWR_COMMAND_SEND_TEXT);
    CHECK(std::string(sink.sent[4].command.text) == "hello");
  }
  data = BWRAPI::Bwapi44Module::new_game_data();
  data->isMultiplayer = true;
  send(*data, "power overwhelming");
  adapter.drain(*data, 8, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 6 && sink.sent[5].command.kind == BWR_COMMAND_SEND_TEXT);
  data = BWRAPI::Bwapi44Module::new_game_data();
  send(*data, "the gathering");
  adapter.drain(*data, 9, true, target_for(sink, *data));
  CHECK(sink.sent.back().command.kind == BWR_COMMAND_USE_CHEAT && sink.sent.back().command.x == BWR_CHEAT_THE_GATHERING);
  adapter.start_match();
  data = BWRAPI::Bwapi44Module::new_game_data();
  send(*data, "the gathering");
  adapter.drain(*data, 10, true, target_for(sink, *data));
  const auto& cheat_sent = sink.sent[sink.sent.size() - 2].command;
  CHECK(cheat_sent.kind == BWR_COMMAND_USE_CHEAT && cheat_sent.x == BWR_CHEAT_THE_GATHERING);
  CHECK(sink.sent.back().command.kind == BWR_COMMAND_SET_LOCAL_ORDERS);
}

// From level 1 on the optimizer takes every Unload, and its flush selects each group before it runs.
void unload_selects_at_every_level() {
  namespace T = BWAPI::UnitCommandTypes;
  for (int level = 0; level <= 4; ++level) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    add_game_command(*data, BWAPIC::CommandType::SetCommandOptimizerLevel, level);
    add_unit_command(*data, T::Unload, 5, 6);
    add_unit_command(*data, T::Stop, 5);
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 2);
    for (const auto& sent : sink.sent) CHECK((sent.command.flags & BWR_COMMAND_FLAG_KEEP_SELECTION) == 0);
  }
}

void add_text_command(BWAPI::GameData& data, BWAPIC::CommandType::Enum type, const std::string& text) {
  std::memcpy(data.strings[data.stringCount], text.c_str(), text.size() + 1);
  data.commands[data.commandCount++] = BWAPIC::Command(type, data.stringCount++, 0);
}

void text_limits_and_special_lines() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  // The game reads bytes that are no UTF-8 as code page 949 when they fit; each syllable is two bytes, so the 78 bytes hold 39 of them.
  std::string syllables;
  for (int i = 0; i < 45; ++i) syllables += "\xB0\xA1";
  add_text_command(*data, C::SendText, std::string(100, 'a'));
  add_text_command(*data, C::SendText, syllables);
  add_text_command(*data, C::SendText, "");
  add_text_command(*data, C::SendText, "/f a");
  add_text_command(*data, C::Printf, std::string(600, 'p'));
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 5);
  if (sink.sent.size() != 5) return;
  CHECK(sink.sent[0].command.kind == BWR_COMMAND_SEND_TEXT && std::string(sink.sent[0].command.text) == std::string(78, 'a'));
  std::string ga;
  for (int i = 0; i < 39; ++i) ga += "\xEA\xB0\x80";
  CHECK(std::string(sink.sent[1].command.text) == ga);
  CHECK(sink.sent[2].command.kind == BWR_COMMAND_SEND_TEXT && std::string(sink.sent[2].command.text).empty());
  CHECK(sink.sent[3].command.kind == BWR_COMMAND_SEND_TEXT && std::string(sink.sent[3].command.text) == "/f a");
  CHECK(sink.sent[4].command.kind == BWR_COMMAND_PRINT_TEXT && std::string(sink.sent[4].command.text) == std::string(510, 'p'));

  data = BWRAPI::Bwapi44Module::new_game_data();
  add_text_command(*data, C::SendText, "hello");
  adapter.drain(*data, 8, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 5);
  data->isMultiplayer = true;
  add_text_command(*data, C::SendText, "hello");
  adapter.drain(*data, 9, true, target_for(sink, *data));
  CHECK(sink.sent.size() == 6 && sink.sent[5].command.kind == BWR_COMMAND_SEND_TEXT);
}

void commands_follow_the_round_scope() {
  namespace C = BWAPIC::CommandType;
  const auto fill = [](BWAPI::GameData& data) {
    data.hasGUI = true;
    add_text_command(data, C::Printf, "hi");
    add_text_command(data, C::SetMap, "maps\\(2)Destination.scx");
    data.commands[data.commandCount++] = BWAPIC::Command(C::SetGui, 0, 0);
    add_unit_command(data, BWAPI::UnitCommandTypes::Stop, 1);
  };
  const auto run = [&](bool in_game, bool in_match, FakeSink& sink, BWRAPI::Bwapi44Module::GameDataBlock& data) {
    data = BWRAPI::Bwapi44Module::new_game_data();
    fill(*data);
    CommandTarget target = target_for(sink, *data);
    target.in_game = in_game;
    target.in_match = in_match;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target);
  };
  BWRAPI::Bwapi44Module::GameDataBlock data;

  FakeSink in_game;
  run(true, true, in_game, data);
  CHECK(in_game.sent.size() == 5 && !data->hasGUI);

  FakeSink menu_after_match;
  run(false, true, menu_after_match, data);
  CHECK(menu_after_match.sent.size() == 3);
  if (menu_after_match.sent.size() == 3) {
    CHECK(menu_after_match.sent[0].command.kind == BWR_COMMAND_SET_MAP);
    CHECK(menu_after_match.sent[1].command.kind == BWR_COMMAND_SET_GUI);
    CHECK(menu_after_match.sent[2].command.kind == BWR_COMMAND_SET_FRAME_SKIP);
  }
  CHECK(!data->hasGUI);

  FakeSink left_match;
  run(true, false, left_match, data);
  CHECK(left_match.sent.size() == 1 && left_match.sent[0].command.kind == BWR_COMMAND_SET_MAP);
  CHECK(!data->hasGUI);
}

void optimizer_level_is_set_only_in_game() {
  namespace C = BWAPIC::CommandType;
  const auto stops_sent = [](bool in_game) {
    CommandAdapter adapter;
    adapter.start_match();
    {
      auto data = BWRAPI::Bwapi44Module::new_game_data();
      add_game_command(*data, C::SetCommandOptimizerLevel, 4);
      FakeSink sink;
      CommandTarget target = target_for(sink, *data);
      target.in_game = in_game;
      adapter.drain(*data, 7, true, target);
    }
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    add_unit_command(*data, BWAPI::UnitCommandTypes::Stop, 3);
    add_unit_command(*data, BWAPI::UnitCommandTypes::Stop, 4);
    FakeSink sink;
    adapter.drain(*data, 8, true, target_for(sink, *data));
    return sink.sent.size();
  };
  CHECK(stops_sent(true) == 1);
  CHECK(stops_sent(false) == 2);
}

void interface_orders_follow_user_input() {
  FakeSink sink;
  CommandAdapter adapter;
  std::size_t sent = 0;
  for (const bool input : {false, true}) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->hasGUI = true;
    if (input) add_game_command(*data, BWAPIC::CommandType::EnableFlag, BWAPI::Flag::UserInput);
    adapter.start_match();
    adapter.drain(*data, 700, true, target_for(sink, *data));
    // A flag turned on is announced in chat before the interface filter is set.
    sent += input ? 2 : 1;
    CHECK(sink.sent.size() == sent);
    if (sink.sent.size() != sent) return;
    CHECK(sink.sent.back().command.kind == BWR_COMMAND_SET_LOCAL_ORDERS &&
          sink.sent.back().command.x == (input ? 1 : 0));
    adapter.drain(*data, 701, true, target_for(sink, *data));
    CHECK(sink.sent.size() == sent);
  }
  auto replay = BWRAPI::Bwapi44Module::new_game_data();
  replay->isReplay = true;
  adapter.start_match();
  adapter.drain(*replay, 700, true, target_for(sink, *replay));
  CHECK(sink.sent.size() == sent);
}

void a_refused_frame_skip_is_not_applied_with_the_gui_off() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetGui, 0, 1);
  FakeSink sink;
  CommandAdapter adapter;
  adapter.drain(*data, 7, true, target_for(sink, *data));
  CHECK(!data->hasGUI);
  CHECK(sink.sent.size() == 1 && sink.sent[0].command.kind == BWR_COMMAND_SET_GUI);
}

void flags_are_announced_unless_a_tournament_module_is_configured() {
  for (const bool tournament : {false, true}) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->hasGUI = true;
    add_game_command(*data, BWAPIC::CommandType::EnableFlag, BWAPI::Flag::CompleteMapInformation);
    FakeSink sink;
    CommandTarget target = target_for(sink, *data);
    target.tournament = tournament;
    CommandAdapter adapter;
    adapter.start_match();
    adapter.drain(*data, 0, true, target);
    CHECK(data->flags[BWAPI::Flag::CompleteMapInformation]);
    CHECK(sink.sent.size() == (tournament ? 1u : 2u));
    if (!tournament && sink.sent.size() == 2)
      CHECK(sink.sent[0].command.kind == BWR_COMMAND_SEND_TEXT &&
            std::string(sink.sent[0].command.text) == "Enabled Flag CompleteMapInformation");
  }
}

void grid_and_fps_shapes_follow_official_form() {
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  ChatCommands chat;
  CHECK(chat.parse("/grid", *data) && chat.grid);
  CHECK(chat.parse("/fps", *data) && chat.showfps);
  data->hasGUI = false;
  chat.append_overlay_shapes(*data, 1280, 480, 1.0f);
  CHECK(data->shapeCount == 0);
  data->hasGUI = true;
  data->screenX = 64;
  data->screenY = 32;
  data->mouseX = 20;
  data->mouseY = 36;
  data->fps = 24;
  data->averageFPS = 23.75;
  chat.append_overlay_shapes(*data, 1280, 480, 1.0f);
  CHECK(data->shapeCount > 2);
  if (data->shapeCount > 0) {
    const BWAPIC::Shape& first = data->shapes[0];
    CHECK(first.type == BWAPIC::ShapeType::Line && first.ctype == BWAPI::CoordinateType::Map);
    CHECK(first.x1 == 96 && first.y1 == 32 && first.x2 == 96 && first.y2 == 34);
  }
  int texts = 0;
  const BWAPIC::Shape* tile = nullptr;
  const BWAPIC::Shape* fps = nullptr;
  for (int i = 0; i < data->shapeCount; ++i) {
    const BWAPIC::Shape& shape = data->shapes[i];
    if (shape.type != BWAPIC::ShapeType::Text) {
      CHECK(shape.type == BWAPIC::ShapeType::Line &&
            shape.ctype == BWAPI::CoordinateType::Map &&
            shape.color == BWAPI::Colors::Grey.getID());
      continue;
    }
    if (shape.x1 == 64 && shape.y1 == 288) tile = &shape;
    if (shape.x1 == 1 && shape.y1 == 1) fps = &shape;
    ++texts;
  }
  CHECK(texts == 2 && tile != nullptr && fps != nullptr);
  if (tile != nullptr) {
    CHECK(std::string(data->strings[tile->extra1]) == std::string("\x04(2, 2)"));
    CHECK(tile->extra2 == BWAPI::Text::Size::Small);
  }
  if (fps != nullptr)
    CHECK(std::string(data->strings[fps->extra1]) ==
          std::string("\x03" "Frame Rate (Logical Frames)\nLFPS: 24\nAvg LFPS:23.750"));

  auto unknown = BWRAPI::Bwapi44Module::new_game_data();
  ChatCommands grid_only;
  grid_only.grid = true;
  unknown->hasGUI = true;
  unknown->screenX = unknown->mouseX = BWAPI::Positions::Unknown.x;
  unknown->screenY = unknown->mouseY = BWAPI::Positions::Unknown.y;
  grid_only.append_overlay_shapes(*unknown, 1280, 480, 1.0f);
  CHECK(unknown->shapeCount == 41 * 16 * 16 + 1);
  if (unknown->shapeCount > 0) {
    const BWAPIC::Shape& last = unknown->shapes[unknown->shapeCount - 1];
    CHECK(last.type == BWAPIC::ShapeType::Text &&
          std::string(unknown->strings[last.extra1]) == std::string("\x04(2000, 2004)"));
  }

  auto unknown_zoomed = BWRAPI::Bwapi44Module::new_game_data();
  unknown_zoomed->hasGUI = true;
  unknown_zoomed->screenX = unknown_zoomed->mouseX = BWAPI::Positions::Unknown.x;
  unknown_zoomed->screenY = unknown_zoomed->mouseY = BWAPI::Positions::Unknown.y;
  grid_only.append_overlay_shapes(*unknown_zoomed, 320, 240, 2.0f);
  if (unknown_zoomed->shapeCount > 0) {
    const BWAPIC::Shape& last = unknown_zoomed->shapes[unknown_zoomed->shapeCount - 1];
    CHECK(last.type == BWAPIC::ShapeType::Text &&
          std::string(unknown_zoomed->strings[last.extra1]) == std::string("\x04(2000, 2004)"));
  }

  auto zoomed = BWRAPI::Bwapi44Module::new_game_data();
  zoomed->hasGUI = true;
  zoomed->screenX = 64;
  zoomed->screenY = 32;
  zoomed->mouseX = 400;
  zoomed->mouseY = 200;
  grid_only.append_overlay_shapes(*zoomed, 320, 240, 2.0f);
  if (zoomed->shapeCount > 0) {
    const BWAPIC::Shape& last = zoomed->shapes[zoomed->shapeCount - 1];
    CHECK(last.type == BWAPIC::ShapeType::Text && std::string(zoomed->strings[last.extra1]) == std::string("\x04(8, 4)"));
  }
}

// GameImpl::updateOverlays covers the game screen buffer, not a fixed window: the map pixels it shows, 480 tall at zoom 1.
void the_grid_covers_the_game_screen_buffer() {
  const auto shapes = [](int width, int height) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    ChatCommands chat;
    chat.grid = true;
    data->hasGUI = true;
    data->screenX = 64;
    data->screenY = 32;
    chat.append_overlay_shapes(*data, width, height, 1.0f);
    return data->shapeCount;
  };
  CHECK(shapes(640, 480) == 21 * 16 * 16 + 1);
  CHECK(shapes(1280, 480) == 41 * 16 * 16 + 1);
  CHECK(shapes(1280, 768) == 41 * 25 * 16 + 1);
}

// setGUI takes effect at once in the official parseText, so the second /nogui of a round is the first one's undo.
void a_second_nogui_line_in_a_round_turns_the_gui_back_on() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  ChatCommands chat;
  CHECK(chat.parse("/nogui", *data) && chat.parse("/nogui", *data));
  std::vector<int> gui;
  for (int i = 0; i < data->commandCount; ++i)
    if (data->commands[i].type == C::SetGui) gui.push_back(data->commands[i].value1);
  CHECK(gui == std::vector<int>({0, 1}));
  CHECK(chat.parse("/nogui", *data));
  CHECK(data->commands[data->commandCount - 2].type == C::SetGui && data->commands[data->commandCount - 2].value1 == 0);
}

// parseText's /wmode is the server's: the game DLL toggles the window and the line is said like any other.
void wmode_is_said_by_the_server() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->hasGUI = true;
  CHECK(ChatCommands::recognizes("/wmode"));
  ChatCommands chat;
  CHECK(chat.parse("/wmode", *data));
  CHECK(data->commandCount == 1 && data->commands[0].type == C::Printf);
  CHECK(std::string(data->strings[data->commands[0].value1]) == "Toggled windowed mode.");
}

// A chat command reaches the game as the official call does: GameImpl::setFrameSkip keeps the frame skip for a number below 1 and the
// line still says it changed; setGUI is judged before the line says what the GUI is, which a GUI that is off does not show; and
// /cheats in a network match is 15 lines of chat.
void chat_commands_reach_the_game_as_the_official_calls_do() {
  struct Sent {
    std::uint32_t kind;
    int x;
    std::string text;
    bool operator==(const Sent& other) const { return kind == other.kind && x == other.x && text == other.text; }
  };
  const auto run = [](const char* line, bool gui, bool multiplayer) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->hasGUI = gui;
    data->isMultiplayer = multiplayer;
    ChatCommands chat;
    CHECK(chat.parse(line, *data));
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    std::vector<Sent> sent;
    for (const auto& entry : sink.sent)
      sent.push_back({entry.command.kind, entry.command.x, entry.command.text != nullptr ? entry.command.text : ""});
    return sent;
  };
  const Sent skip_said{BWR_COMMAND_PRINT_TEXT, 0, "Altered frame skip"};
  for (const char* line : {"/fs 0", "/fs -2", "/fs x"}) CHECK(run(line, true, false) == std::vector<Sent>{skip_said});
  CHECK((run("/fs 3", true, false) == std::vector<Sent>{{BWR_COMMAND_SET_FRAME_SKIP, 3, ""}, skip_said}));
  CHECK((run("/nogui", true, false) ==
         std::vector<Sent>{{BWR_COMMAND_SET_GUI, 0, ""}, {BWR_COMMAND_SET_FRAME_SKIP, BWRAPI::Bwapi44Module::kNoGuiFrameSkip, ""}}));
  CHECK((run("/nogui", false, false) ==
         std::vector<Sent>{{BWR_COMMAND_SET_GUI, 1, ""}, {BWR_COMMAND_PRINT_TEXT, 0, "GUI: enabled"}}));
  const auto cheats = run("/cheats", true, true);
  CHECK(cheats.size() == 15 &&
        std::all_of(cheats.begin(), cheats.end(), [](const Sent& sent) { return sent.kind == BWR_COMMAND_SEND_TEXT; }));
}

// A GUI-less single player or replay prints nothing, but a '/' line is a chat command of the server in any match.
void a_slash_line_is_sent_without_the_gui() {
  namespace C = BWAPIC::CommandType;
  for (const bool replay : {false, true}) {
    auto data = BWRAPI::Bwapi44Module::new_game_data();
    data->isReplay = replay;
    add_text_command(*data, C::SendText, "hello");
    add_text_command(*data, C::SendText, "/f a");
    FakeSink sink;
    CommandAdapter adapter;
    adapter.drain(*data, 7, true, target_for(sink, *data));
    CHECK(sink.sent.size() == 1);
    if (sink.sent.size() == 1)
      CHECK(sink.sent[0].command.kind == BWR_COMMAND_SEND_TEXT && std::string(sink.sent[0].command.text) == "/f a");
  }
}

void an_unknown_player_in_an_alliance_or_vision_command_is_ignored_quietly() {
  namespace C = BWAPIC::CommandType;
  auto data = BWRAPI::Bwapi44Module::new_game_data();
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetAllies, 9, 2);
  data->commands[data->commandCount++] = BWAPIC::Command(C::SetVision, 9, 1);
  FakeSink sink;
  CommandAdapter adapter;
  const std::string log = capture_log([&] { adapter.drain(*data, 7, true, target_for(sink, *data)); });
  CHECK(sink.sent.empty());
  CHECK(log.empty());
}

// Game::printf keeps 510 characters (the official 512-byte buffer), where the client library's own would keep 254.
void a_modules_printf_keeps_the_official_510_characters() {
  std::unique_ptr<char[]> memory(new char[BWRAPI::Bwapi44Module::kGameDataMappingSize]());
  auto* data = reinterpret_cast<BWAPI::GameData*>(memory.get());
  data->hasGUI = true;
  const BWRAPI::Bwapi44Module::ClientGlobals globals(data, nullptr);
  BWRAPI::Bwapi44Module::ModuleGame game(data);
  game.printf("%s", std::string(600, 'p').c_str());
  CHECK(data->commandCount == 1 && data->commands[0].type == BWAPIC::CommandType::Printf);
  if (data->commandCount == 1) CHECK(std::string(data->strings[data->commands[0].value1]) == std::string(510, 'p'));
  data->hasGUI = false;
  game.printf("hidden");
  CHECK(data->commandCount == 1);
}

// A relative map name is the game's folder's, which the channel holds: the module host's own folder may be another.
void a_modules_set_map_reads_the_games_folder() {
  namespace fs = std::filesystem;
  const fs::path root = fs::temp_directory_path() / ("bwrapi_set_map_" + std::to_string(GetCurrentProcessId()));
  const fs::path game_folder = root / "game";
  fs::create_directories(game_folder);
  const fs::path elsewhere = fs::current_path() / ("bwrapi_set_map_here_" + std::to_string(GetCurrentProcessId()) + ".scm");
  std::ofstream(game_folder / "inside.scm") << "map";
  std::ofstream(elsewhere) << "map";
  {
    std::unique_ptr<char[]> memory(new char[BWRAPI::Bwapi44Module::kGameDataMappingSize]());
    auto* data = reinterpret_cast<BWAPI::GameData*>(memory.get());
    const std::string folder = game_folder.string();
    folder.copy(BWRAPI::Bwapi44Module::module_channel(*data).game_folder, folder.size());
    const BWRAPI::Bwapi44Module::ClientGlobals globals(data, nullptr);
    BWRAPI::Bwapi44Module::ModuleGame game(data);
    CHECK(game.setMap("inside.scm") && game.getLastError() == BWAPI::Errors::None);
    CHECK(data->commandCount == 1 && data->commands[0].type == BWAPIC::CommandType::SetMap);
    if (data->commandCount == 1) CHECK(std::string(data->strings[data->commands[0].value1]) == "inside.scm");
    CHECK(!game.setMap(elsewhere.filename().string().c_str()) && game.getLastError() == BWAPI::Errors::File_Not_Found);
    CHECK(game.setMap((game_folder / "inside.scm").string().c_str()));
    CHECK(data->commandCount == 2);
  }
  std::error_code ignored;
  fs::remove(game_folder / "inside.scm", ignored);
  fs::remove(elsewhere, ignored);
  fs::remove(game_folder, ignored);
  fs::remove(root, ignored);
}

// Past the last place of the GameData's command list a command is dropped: the list is followed by the unit command count.
void a_full_command_list_drops_what_comes_after_it() {
  std::unique_ptr<char[]> memory(new char[BWRAPI::Bwapi44Module::kGameDataMappingSize]());
  auto* data = reinterpret_cast<BWAPI::GameData*>(memory.get());
  const BWRAPI::Bwapi44Module::ClientGlobals globals(data, nullptr);
  BWRAPI::Bwapi44Module::ModuleGame game(data);
  data->commandCount = BWAPI::GameData::MAX_COMMANDS - 1;
  game.pauseGame();
  CHECK(data->commandCount == BWAPI::GameData::MAX_COMMANDS);
  game.resumeGame();
  game.sendText("past the end");
  CHECK(data->commandCount == BWAPI::GameData::MAX_COMMANDS && data->unitCommandCount == 0);
  CHECK(BWRAPI::Bwapi44Module::module_channel(*data).slot_listed[0] == 0);
}

// What a TournamentModule adds while it is asked about the commands of a callback goes after them, and the whole list stays inside the GameData.
class ChattyTournamentModule : public BWAPI::TournamentModule {
 public:
  explicit ChattyTournamentModule(BWAPI::GameData& data) : data_(data) {}
  bool onAction(BWAPI::Tournament::ActionID, void*) override {
    for (int i = 0; i < 2 && data_.commandCount < BWAPI::GameData::MAX_COMMANDS; ++i) {
      BWRAPI::Bwapi44Module::note_game_command(data_);
      data_.commands[data_.commandCount++] = BWAPIC::Command(BWAPIC::CommandType::ResumeGame);
    }
    return true;
  }

 private:
  BWAPI::GameData& data_;
};

void a_tournament_modules_own_commands_do_not_overflow_the_command_list() {
  std::unique_ptr<char[]> memory(new char[BWRAPI::Bwapi44Module::kGameDataMappingSize]());
  auto* data = reinterpret_cast<BWAPI::GameData*>(memory.get());
  data->frameCount = 5;
  BWRAPI::Bwapi44Tournament::CallbackBoundary boundary;
  boundary.command_count = BWAPI::GameData::MAX_COMMANDS - 5;
  data->commandCount = boundary.command_count;
  for (int i = 0; i < 3; ++i) data->commands[data->commandCount++] = BWAPIC::Command(BWAPIC::CommandType::SetLocalSpeed, 20, 0);
  ChattyTournamentModule controller(*data);
  const std::string log = capture_log(
      [&] { BWRAPI::Bwapi44Tournament::gate_regular_output(*data, boundary, controller, BWRAPI::Bwapi44Tournament::ImmediateActionTrace{}); });
  CHECK(data->commandCount == BWAPI::GameData::MAX_COMMANDS && data->unitCommandCount == 0);
  CHECK(BWRAPI::Bwapi44Module::module_channel(*data).slot_listed[0] == 0);
  CHECK(log.find("dropped 4 commands") != std::string::npos);
  CHECK(data->commands[boundary.command_count].type == BWAPIC::CommandType::ResumeGame);
}

// A module host's GameData with its channel, in a match of the local player's units.
struct ModuleScene {
  std::unique_ptr<char[]> memory{new char[BWRAPI::Bwapi44Module::kGameDataMappingSize]()};
  BWAPI::GameData& data = *reinterpret_cast<BWAPI::GameData*>(memory.get());
  BWRAPI::Bwapi44Module::ModuleChannel& channel = BWRAPI::Bwapi44Module::module_channel(data);
  std::unique_ptr<BWRAPI::Bwapi44Module::ModuleGame> game;

  ModuleScene() {
    data.isInGame = true;
    data.hasGUI = true;
    data.playerCount = 3;
    data.self = 0;
    data.enemy = 1;
    data.neutral = 2;
    data.mapWidth = data.mapHeight = 128;
    data.regionCount = 5;
    for (int id = 0; id < 5; ++id) data.regions[id].id = id;
    data.players[2].isNeutral = true;
    auto& self = data.players[0];
    self.minerals = self.gas = 1000;
    for (int race = 0; race < 3; ++race) self.supplyTotal[race] = 400;
    std::fill(std::begin(self.isUnitAvailable), std::end(self.isUnitAvailable), true);
    std::fill(std::begin(self.isResearchAvailable), std::end(self.isResearchAvailable), true);
    std::fill(std::begin(self.hasResearched), std::end(self.hasResearched), true);
    for (auto& unit : data.units) unit.transport = unit.hatchery = -1;
  }
  // The slots outside the GameData players, as the server writes them with nothing read of them.
  void outside(int first, int last) {
    for (int slot = first; slot <= last; ++slot) {
      channel.slot_listed[slot] = 1;
      channel.slot_players[slot].race = BWAPI::Races::None;
      channel.slot_players[slot].force = -1;
      channel.slot_players[slot].startLocationX = BWAPI::TilePositions::None.x;
      channel.slot_players[slot].startLocationY = BWAPI::TilePositions::None.y;
    }
  }
  BWAPI::UnitData& add(int id, BWAPI::UnitType type) {
    channel.unit_ids = std::max(channel.unit_ids, id + 1);
    BWAPI::UnitData& unit = data.units[id];
    unit.id = id;
    unit.exists = true;
    unit.type = type;
    unit.isCompleted = unit.isPowered = unit.isInterruptible = true;
    unit.isVisible[0] = true;
    unit.positionX = unit.positionY = 320;
    unit.hitPoints = type.maxHitPoints();
    unit.energy = type.maxEnergy();
    ++data.players[0].completedUnitCount[type];
    ++data.players[0].allUnitCount[type];
    data.initialUnitCount = std::max(data.initialUnitCount, id + 1);
    return unit;
  }
  void start() {
    data.eventCount = 1;
    data.events[0].type = BWAPI::EventType::MatchStart;
    {
      const BWRAPI::Bwapi44Module::ClientGlobals constructing(&data, nullptr);
      game = std::make_unique<BWRAPI::Bwapi44Module::ModuleGame>(&data);
    }
    const BWRAPI::Bwapi44Module::ClientGlobals globals(&data, game.get());
    BWRAPI::Bwapi44Module::client_update(*game, data);
    game->open_match();
  }
};

// GameImpl::issueCommand(Unitset): the units it groups go after the call in selections of 12, each with the command of its
// first unit; one it cannot group goes alone at once; one the optimizer takes is in no group, and with none left it is false.
void a_modules_unitset_goes_in_groups_of_twelve_after_the_call() {
  namespace UT = BWAPI::UnitTypes;
  ModuleScene scene;
  for (int id = 1; id <= 13; ++id) scene.add(id, UT::Terran_Marine);
  scene.add(20, UT::Protoss_Photon_Cannon);
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  BWAPI::Unitset units;
  for (int id = 1; id <= 13; ++id) units.insert(scene.game->getUnit(id));
  units.insert(scene.game->getUnit(20));
  CHECK(scene.game->issueCommand(units, BWAPI::UnitCommand::stop(nullptr)));
  CHECK(scene.data.unitCommandCount == 14);
  int alone = -1;
  for (int index = 0; index < scene.data.unitCommandCount; ++index) {
    if (scene.data.unitCommands[index].unitIndex == 20) alone = index;
    CHECK(scene.channel.unit_group_end[index] == (scene.data.unitCommands[index].unitIndex == 20 ? 0 : 14));
  }
  CHECK(scene.game->getUnit(1)->getLastCommand().getType() == BWAPI::UnitCommandTypes::Stop);
  scene.game->getUnit(5)->move(BWAPI::Position(64, 64));

  FakeSink sink;
  CommandAdapter adapter;
  CommandTarget target = target_for(sink, scene.data);
  target.module = &scene.channel;
  adapter.drain(scene.data, 7, true, target);
  CHECK(sink.sent.size() == 4);
  if (sink.sent.size() == 4) {
    CHECK(sink.sent[0].units == std::vector<std::uint64_t>{1020});
    CHECK(sink.sent[1].units.size() == 12 && sink.sent[2].units.size() == 1);
    CHECK(sink.sent[1].command.kind == BWR_COMMAND_STOP && (sink.sent[1].command.flags & BWR_COMMAND_FLAG_AS_GROUP) == 0);
    CHECK(sink.sent[3].command.kind == BWR_COMMAND_MOVE && sink.sent[3].units == std::vector<std::uint64_t>{1005});
  }
  CHECK(alone >= 0 && adapter.last_actions().selections == 4 && adapter.last_actions().commands == 4);
  CHECK(std::all_of(scene.channel.unit_group_end, scene.channel.unit_group_end + 14, [](int end) { return end == 0; }));

  scene.game->setCommandOptimizationLevel(1);
  CHECK(!scene.game->issueCommand(units, BWAPI::UnitCommand::holdPosition(nullptr)));
  CHECK(scene.game->issueCommand(units, BWAPI::UnitCommand::move(nullptr, BWAPI::Position(96, 96))));
  BWAPI::Unitset none;
  CHECK(!scene.game->issueCommand(none, BWAPI::UnitCommand::stop(nullptr)));
}

// GameImpl::setCommandOptimizationLevel changes the level at once: a module's unit command given before it keeps the old one.
// A client's change, as the official server takes it, comes before all of the update's unit commands.
void a_modules_level_applies_to_the_commands_after_it() {
  namespace T = BWAPI::UnitCommandTypes;
  for (const bool module : {true, false}) {
    std::unique_ptr<char[]> memory(new char[BWRAPI::Bwapi44Module::kGameDataMappingSize]());
    auto& data = *reinterpret_cast<BWAPI::GameData*>(memory.get());
    add_unit_command(data, T::Stop, 1);
    if (module) BWRAPI::Bwapi44Module::module_channel(data).game_command_units[data.commandCount] = data.unitCommandCount;
    data.commands[data.commandCount++] = BWAPIC::Command(BWAPIC::CommandType::SetCommandOptimizerLevel, 1);
    add_unit_command(data, T::Stop, 2);
    add_unit_command(data, T::Stop, 3);
    FakeSink sink;
    CommandAdapter adapter;
    CommandTarget target = target_for(sink, data);
    if (module) target.module = &BWRAPI::Bwapi44Module::module_channel(data);
    adapter.drain(data, 7, true, target);
    CHECK(sink.sent.size() == (module ? 2u : 1u));
    if (sink.sent.empty()) continue;
    if (module) CHECK(sink.sent[0].units == std::vector<std::uint64_t>{1001} &&
                      (sink.sent[0].command.flags & BWR_COMMAND_FLAG_AS_GROUP) == 0);
    CHECK(sink.sent.back().units.size() == (module ? 2u : 3u) &&
          (sink.sent.back().command.flags & BWR_COMMAND_FLAG_AS_GROUP) != 0);
  }
}

// BWAPI.dll runs each call of a module at once: a pause between two unit commands reaches the game between them, and a game
// call after an issueCommand(Unitset) after its groups. A client's game commands all go first, as Server::processCommands runs them.
void a_modules_game_and_unit_commands_go_in_the_order_of_its_calls() {
  namespace UT = BWAPI::UnitTypes;
  for (const bool module : {true, false}) {
    ModuleScene scene;
    for (int id = 1; id <= 3; ++id) scene.add(id, UT::Terran_Marine);
    scene.start();
    const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
    CHECK(scene.game->getUnit(1)->stop());
    scene.game->pauseGame();
    CHECK(scene.game->getUnit(2)->holdPosition());
    BWAPI::Unitset pair;
    pair.insert(scene.game->getUnit(2));
    pair.insert(scene.game->getUnit(3));
    CHECK(scene.game->issueCommand(pair, BWAPI::UnitCommand::stop(nullptr)));
    scene.game->resumeGame();
    scene.game->setCommandOptimizationLevel(1);
    CHECK(scene.game->getUnit(1)->holdPosition());
    FakeSink sink;
    CommandAdapter adapter;
    CommandTarget target = target_for(sink, scene.data);
    if (module) target.module = &scene.channel;
    adapter.drain(scene.data, 7, true, target);
    std::vector<std::uint32_t> kinds;
    for (const auto& sent : sink.sent) kinds.push_back(sent.command.kind);
    if (!module) {
      CHECK(kinds.size() > 2 && kinds[0] == BWR_COMMAND_PAUSE && kinds[1] == BWR_COMMAND_RESUME);
      continue;
    }
    const std::vector<std::uint32_t> in_call_order{BWR_COMMAND_STOP,  BWR_COMMAND_PAUSE,  BWR_COMMAND_HOLD_POSITION,
                                                   BWR_COMMAND_STOP,  BWR_COMMAND_RESUME, BWR_COMMAND_HOLD_POSITION};
    CHECK(kinds == in_call_order);
    const std::vector<std::uint64_t> last_units{1001};
    CHECK(!sink.sent.empty() && sink.sent.back().units == last_units &&
          (sink.sent.back().command.flags & BWR_COMMAND_FLAG_AS_GROUP) != 0);
    CHECK(std::all_of(scene.channel.game_command_units, scene.channel.game_command_units + 3,
                      [](int units) { return units == 0; }));
  }
}

// GameImpl::update sorts the players before it reads whether they left: one that left in this frame is still an enemy.
void a_player_that_left_in_this_frame_is_still_in_the_sets() {
  ModuleScene scene;
  for (int id = 0; id < 3; ++id) scene.data.players[id].isParticipating = true;
  scene.data.players[0].isEnemy[1] = true;
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  const BWAPI::Player foe = scene.game->getPlayer(1);
  CHECK(scene.game->enemies().contains(foe) && !scene.game->observers().contains(foe));
  const auto frame = [&](int number, bool left_now) {
    scene.data.frameCount = number;
    scene.data.players[1].leftGame = true;
    scene.data.eventCount = 1;
    scene.data.events[0].type = BWAPI::EventType::MatchFrame;
    if (left_now) {
      scene.data.events[1].type = BWAPI::EventType::PlayerLeft;
      scene.data.events[1].v1 = 1;
      scene.data.eventCount = 2;
    }
    BWRAPI::Bwapi44Module::client_update(*scene.game, scene.data);
  };
  frame(1, true);
  CHECK(scene.game->enemies().contains(foe));
  frame(2, false);
  CHECK(!scene.game->enemies().contains(foe) && scene.game->allies().empty());
}

// GameImpl::update sorts all 12 slots: in a match of one against one, the neutral player and the nine slots no one plays,
// which have no ID, are its observers. Each reads what the game keeps in its slot, and setAlliance and setVision name it by
// kSlotPlayerIds plus the slot.
void a_modules_observers_hold_the_slots_no_one_plays() {
  ModuleScene scene;
  scene.data.players[0].isParticipating = scene.data.players[1].isParticipating = true;
  scene.data.players[0].isEnemy[1] = scene.data.players[1].isEnemy[0] = true;
  scene.data.players[2].isNeutral = true;
  scene.outside(2, 10);
  std::memcpy(scene.channel.slot_players[9].name, "Nine", 5);
  scene.channel.slot_players[9].minerals = 50;
  scene.channel.slot_players[9].maxUpgradeLevel[BWAPI::UpgradeTypes::Terran_Infantry_Armor] = 3;
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  const BWAPI::Player me = scene.game->self();
  const BWAPI::Playerset& observers = scene.game->observers();
  CHECK(observers.size() == 10 && observers.contains(scene.game->neutral()) && scene.game->getPlayers().size() == 3);
  int slots = 0;
  for (const BWAPI::Player slot : observers) {
    if (slot == scene.game->neutral()) continue;
    ++slots;
    CHECK(slot->getID() == -1 && slot->isObserver() && !slot->isNeutral() && !scene.game->getPlayers().contains(slot));
    CHECK(slot->getType() == BWAPI::PlayerTypes::None && slot->getForce() == nullptr && slot->getUnits().empty());
    CHECK(!me->isAlly(slot) && !me->isEnemy(slot) && !slot->isEnemy(me));
  }
  CHECK(slots == 9 && scene.game->enemies().size() == 1 && scene.game->allies().empty());
  const auto nine = std::find_if(observers.begin(), observers.end(), [](BWAPI::Player slot) { return slot->getName() == "Nine"; });
  CHECK(nine != observers.end());
  if (nine != observers.end()) {
    CHECK((*nine)->minerals() == 50 && (*nine)->getMaxUpgradeLevel(BWAPI::UpgradeTypes::Terran_Infantry_Armor) == 3);
    CHECK(scene.game->setAlliance(*nine, true) && scene.game->setVision(*nine, true));
    CHECK(scene.data.commands[scene.data.commandCount - 2].type == BWAPIC::CommandType::SetAllies &&
          scene.data.commands[scene.data.commandCount - 2].value1 == BWRAPI::Bwapi44Module::kSlotPlayerIds + 9);
    CHECK(scene.data.commands[scene.data.commandCount - 1].value1 == BWRAPI::Bwapi44Module::kSlotPlayerIds + 9);
  }
}

// A listed player that takes no part is an observer until it leaves; in a replay there is no self and no observer.
void a_modules_observers_leave_out_who_left_and_a_replay_has_none() {
  ModuleScene scene;
  scene.data.playerCount = 5;
  scene.data.neutral = 4;
  scene.data.players[2].isNeutral = false;
  scene.data.players[4].isNeutral = true;
  scene.data.players[0].isParticipating = scene.data.players[1].isParticipating = true;
  scene.data.players[3].leftGame = true;
  scene.outside(4, 10);
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  const BWAPI::Playerset& observers = scene.game->observers();
  CHECK(observers.size() == 9 && observers.contains(scene.game->getPlayer(2)) &&
        !observers.contains(scene.game->getPlayer(3)) && !observers.contains(scene.game->getPlayer(1)));

  ModuleScene replay;
  replay.data.self = -1;
  replay.start();
  const BWRAPI::Bwapi44Module::ClientGlobals replay_globals(&replay.data, replay.game.get());
  CHECK(replay.game->observers().empty());
}

// GameEvents.cpp numbers only the playable slots, so the neutral player has getID() -1; Server::getPlayer still gives it for
// its server ID, its units are its own, and setAlliance and setVision name its slot.
void a_modules_neutral_player_has_no_id() {
  ModuleScene scene;
  scene.data.players[0].isParticipating = scene.data.players[1].isParticipating = true;
  scene.data.players[0].isEnemy[1] = scene.data.players[1].isEnemy[0] = true;
  scene.add(5, BWAPI::UnitTypes::Resource_Mineral_Field).player = 2;
  scene.data.players[0].completedUnitCount[BWAPI::UnitTypes::Resource_Mineral_Field] = 0;
  scene.data.players[0].allUnitCount[BWAPI::UnitTypes::Resource_Mineral_Field] = 0;
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  const BWAPI::Player neutral = scene.game->neutral();
  const BWAPI::Player me = scene.game->self();
  CHECK(neutral != nullptr && neutral->getID() == -1 && neutral->isNeutral() && me->getID() == 0);
  CHECK(scene.game->getPlayer(2) == neutral && scene.game->getPlayers().contains(neutral));
  CHECK(scene.game->getUnit(5)->getPlayer() == neutral);
  CHECK(!me->isAlly(neutral) && !me->isEnemy(neutral) && !neutral->isEnemy(me));
  CHECK(scene.game->setAlliance(neutral, true) && scene.game->setVision(neutral, true));
  const BWAPIC::Command& alliance = scene.data.commands[scene.data.commandCount - 2];
  const BWAPIC::Command& vision = scene.data.commands[scene.data.commandCount - 1];
  CHECK(alliance.type == BWAPIC::CommandType::SetAllies && alliance.value1 == 2);
  CHECK(vision.type == BWAPIC::CommandType::SetVision && vision.value1 == 2);
}

// Server::getPlayer and getUnit know the players of getPlayers and the unit IDs given; a region is one of regionCount.
void a_modules_ids_past_the_given_ones_name_nothing() {
  ModuleScene scene;
  scene.add(3, BWAPI::UnitTypes::Terran_Marine);
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  CHECK(scene.game->getPlayer(2) != nullptr && scene.game->getPlayer(3) == nullptr && scene.game->getPlayer(-1) == nullptr);
  CHECK(scene.game->getUnit(3) != nullptr && scene.game->getUnit(0) != nullptr && scene.game->getUnit(4) == nullptr &&
        scene.game->getUnit(-1) == nullptr);
  scene.channel.unit_ids = 9;
  CHECK(scene.game->getUnit(8) != nullptr && !scene.game->getUnit(8)->exists() && scene.game->getUnit(9) == nullptr);
  CHECK(scene.game->getRegion(4) != nullptr && scene.game->getRegion(5) == nullptr && scene.game->getForce(0) == nullptr);
}

// UnitImpl::prepareIssueCommand: the larva that takes a Hatchery's Train has it as its last command, the Hatchery not; both
// templars of a merge have it.
void a_modules_command_is_the_last_of_the_units_that_run_it() {
  namespace UT = BWAPI::UnitTypes;
  ModuleScene scene;
  scene.add(0, UT::Zerg_Hatchery);
  scene.add(1, UT::Zerg_Larva).hatchery = 0;
  scene.add(2, UT::Protoss_High_Templar);
  scene.add(3, UT::Protoss_High_Templar);
  scene.data.frameCount = 40;
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  const BWAPI::Unit hatchery = scene.game->getUnit(0);
  CHECK(hatchery->train(UT::Zerg_Drone));
  CHECK(hatchery->getLastCommand().getType() == BWAPI::UnitCommandTypes::None);
  CHECK(scene.game->getUnit(1)->getLastCommand().getType() == BWAPI::UnitCommandTypes::Train &&
        scene.game->getUnit(1)->getLastCommand().getUnit() == scene.game->getUnit(1));
  CHECK(scene.game->getUnit(1)->getLastCommandFrame() == 40);
  const BWAPI::Unit templar = scene.game->getUnit(2);
  const BWAPI::Unit partner = scene.game->getUnit(3);
  CHECK(templar->useTech(BWAPI::TechTypes::Archon_Warp, partner));
  CHECK(partner->getLastCommand().getType() == BWAPI::UnitCommandTypes::Use_Tech_Unit &&
        partner->getLastCommand().getUnit() == templar && partner->getLastCommandFrame() == 40);
}

// GameImpl::getRegionAt reads the game's split table at any index, and resets the error when it finds a region.
void a_modules_region_at_reads_the_whole_split_table() {
  ModuleScene scene;
  scene.data.mapTileRegionId[1][0] = 0x4000 | 0x2000 | 7;
  scene.data.mapTileRegionId[2][0] = 0x8000 | 7;
  scene.data.mapTileRegionId[3][0] = 6000;
  scene.data.mapTileRegionId[4][0] = 2;
  scene.channel.split_tiles[0x2000 + 7] = {0x0001, 3, 4};
  scene.channel.split_tiles[0x4000 + 7] = {0x0000, 1, 1};
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  const auto region = [&](int x, int y) {
    const BWAPI::Region found = scene.game->getRegionAt(x, y);
    return found == nullptr ? -1 : found->getID();
  };
  CHECK(region(32, 0) == 4 && region(40, 0) == 3);
  CHECK(region(64, 0) == 1 && scene.game->getLastError() == BWAPI::Errors::None);
  CHECK(region(96, 0) == -1 && scene.game->getLastError() == BWAPI::Errors::Invalid_Parameter);
  CHECK(region(128, 0) == 2 && scene.game->getLastError() == BWAPI::Errors::None);
  CHECK(region(-1, 0) == -1 && scene.game->getLastError() == BWAPI::Errors::Invalid_Parameter);
}

// GameImpl::getSelectedUnits needs UserInput; setGUI(true) ends in setFrameSkip(-1)'s error; the text size goes back to the
// default after every frame's events.
void a_modules_selection_gui_and_text_size_are_bwapi_dlls() {
  ModuleScene scene;
  scene.start();
  const BWRAPI::Bwapi44Module::ClientGlobals globals(&scene.data, scene.game.get());
  BWRAPI::Bwapi44Module::ModuleGame& game = *scene.game;
  CHECK(game.getSelectedUnits().empty() && game.getLastError() == BWAPI::Errors::Access_Denied);
  scene.data.flags[BWAPI::Flag::UserInput] = true;
  game.getSelectedUnits();
  CHECK(game.getLastError() == BWAPI::Errors::None);
  game.setGUI(true);
  CHECK(game.getLastError() == BWAPI::Errors::Invalid_Parameter);
  game.setGUI(false);
  CHECK(game.getLastError() == BWAPI::Errors::None);
  game.setGUI(true);

  scene.data.events[0].type = BWAPI::EventType::MatchFrame;
  BWRAPI::Bwapi44Module::client_update(game, scene.data);
  BWRAPI::Bwapi44Module::ModuleSet modules;
  game.setTextSize(BWAPI::Text::Size::Large);
  modules.judge_text_sizes(game, false, false);
  scene.data.shapeCount = scene.data.stringCount = 0;
  game.drawTextScreen(0, 0, "text");
  CHECK(scene.data.shapeCount == 1 && scene.data.shapes[0].extra2 == BWAPI::Text::Size::Default);
}
}

int main() {
  local_settings_apply();
  flags_only_on_start();
  everything_else_is_not_executed();
  a_command_the_check_refuses_is_not_sent_or_compensated();
  set_alliance_sends_the_official_value();
  unit_commands_map_to_bwr_commands();
  cancel_train_sends_its_extra_as_one_byte();
  build_addon_places_the_addon_on_the_map();
  batch_is_submitted_once();
  a_level_the_client_sets_groups_its_commands();
  optimizer_groups_by_level();
  optimizer_groups_only_equal_commands();
  optimizer_groups_what_official_groups();
  optimizer_rewrites_commands_like_official();
  optimizer_splits_groups_by_unit_state();
  optimizer_level4_rewrites_unit_techs_to_positions();
  optimizer_level_persists_and_resets();
  optimizer_groups_beyond_twelve_in_official_order();
  a_group_of_one_runs_as_a_group();
  a_hatcherys_train_goes_to_its_larva();
  a_command_the_optimizer_leaves_keeps_its_form();
  apm_actions_follow_submitted_groups();
  unmappable_commands_are_logged();
  game_commands_map_to_bwr_commands();
  gui_off_stops_drawing_and_screen_commands();
  failed_submit_is_logged();
  submitted_commands_keep_client_form();
  chat_commands_parse_official_lines();
  chat_command_arguments_read_as_a_stringstream_does();
  recognized_chat_command_reaches_the_game();
  set_local_speed_follows_the_speed_override();
  single_player_cheat_text_becomes_game_cheat();
  chat_commands_reach_the_game_as_the_official_calls_do();
  unload_selects_at_every_level();
  text_limits_and_special_lines();
  commands_follow_the_round_scope();
  optimizer_level_is_set_only_in_game();
  interface_orders_follow_user_input();
  a_refused_frame_skip_is_not_applied_with_the_gui_off();
  flags_are_announced_unless_a_tournament_module_is_configured();
  grid_and_fps_shapes_follow_official_form();
  the_grid_covers_the_game_screen_buffer();
  a_second_nogui_line_in_a_round_turns_the_gui_back_on();
  wmode_is_said_by_the_server();
  a_slash_line_is_sent_without_the_gui();
  an_unknown_player_in_an_alliance_or_vision_command_is_ignored_quietly();
  a_modules_printf_keeps_the_official_510_characters();
  a_modules_set_map_reads_the_games_folder();
  a_modules_unitset_goes_in_groups_of_twelve_after_the_call();
  a_modules_level_applies_to_the_commands_after_it();
  a_modules_game_and_unit_commands_go_in_the_order_of_its_calls();
  a_player_that_left_in_this_frame_is_still_in_the_sets();
  a_modules_observers_hold_the_slots_no_one_plays();
  a_modules_observers_leave_out_who_left_and_a_replay_has_none();
  a_modules_neutral_player_has_no_id();
  a_modules_ids_past_the_given_ones_name_nothing();
  a_modules_command_is_the_last_of_the_units_that_run_it();
  a_modules_region_at_reads_the_whole_split_table();
  a_modules_selection_gui_and_text_size_are_bwapi_dlls();
  a_full_command_list_drops_what_comes_after_it();
  a_tournament_modules_own_commands_do_not_overflow_the_command_list();
  return Test::finish();
}
