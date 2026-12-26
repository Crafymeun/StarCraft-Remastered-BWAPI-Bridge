#pragma once

#include "command.h"
#include "latcom.h"

#include <memory>
#include <vector>

namespace BWAPI {
struct GameData;
}  // namespace BWAPI
namespace BWRAPI::Bwapi44Module {
class ModuleGame;
}

namespace BWRAPI::Bwapi44 {

// BWAPI.dll's own state, which Server::processCommands checks each received command against and buffers it on, so each one sees those before it.
// A client's latency compensation writes into the shared GameData, so the state is a copy taken before the client's turn.
class CommandCheck final : public CommandState {
 public:
  CommandCheck();
  ~CommandCheck() override;

  // The projection writes only the rows of the units it holds and of those it held a frame before.
  void capture(const BWAPI::GameData& data, const std::vector<int>& unit_ids);
  // The library's frame update of the copy runs here, or at the first check; the server calls it while the client takes its turn.
  void update() const;

  BWAPI::UnitCommand command_of(const BWAPIC::UnitCommand& command) const override;
  bool can_issue(const BWAPI::UnitCommand& command) const override;
  bool can_issue_grouped(const BWAPI::UnitCommand& command) const override;
  BWAPI::Unit larva_for(const BWAPI::UnitCommand& command) const override;
  void record(const BWAPI::UnitCommand& command) override;

  void read_split_tiles(const Bwapi44Module::SplitTile* table);

  // GameImpl::applyLatencyCompensation over the projected frame.
  void apply(BWAPI::GameData& data, int frame);
  void reset_latency();

 private:
  void point_units_at(BWAPI::GameData& data);

  Bwapi44Module::GameDataBlock data_;
  std::vector<int> unit_ids_;
  std::vector<bool> copied_;
  std::unique_ptr<Bwapi44Module::ModuleGame> game_;
  mutable bool pending_ = false;
  LatencyCompensation latency_;
  // The units the buffered commands name; a command reaches no other unit than these and the one each of them builds.
  std::vector<int> named_;
  std::vector<bool> is_named_;
  std::vector<int> reached_;
};

}  // namespace BWRAPI::Bwapi44
