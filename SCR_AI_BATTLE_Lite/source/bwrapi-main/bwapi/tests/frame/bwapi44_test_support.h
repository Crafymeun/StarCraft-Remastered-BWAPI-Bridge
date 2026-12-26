#pragma once

#include "bwapi44_check.h"
#include "bwapi44_frame_fixture.h"
#include "../../server/projection.h"

#include <algorithm>
#include <cstdint>
#include <memory>
#include <set>
#include <string>
#include <vector>

namespace BWRAPI::Bwapi44::Test {

inline std::uint64_t unit_id(unsigned slot, unsigned uniqueness = 1) {
  return (static_cast<std::uint64_t>(slot) + 1) | static_cast<std::uint64_t>(uniqueness) << 16;
}

struct Env {
  Bwapi44Module::GameDataBlock data = Bwapi44Module::new_game_data();
  GameDataProjection projection;
  Fixture::FrameData fx;
  FrameSample sample;
  std::string error;

  // The game's unit finder is built from the unit rows unless a test sets its rows and custom_finder.
  std::set<std::uint64_t> outside_finder;
  bool custom_finder = false;
  // A unit the game's unit finder does not hold: loaded, inside a gas building, in production.
  void leave_finder(const Fixture::UnitsRows::Row& row) { outside_finder.insert(row.id); }

  bool project() {
    error.clear();
    if (!custom_finder) build_finder();
    return projection.project(fx.build(), *data, sample, error);
  }
  const BWAPI::UnitData& unit(int id) const { return data->units[id]; }

 private:
  void build_finder() {
    struct Edge {
      std::uint32_t unit;
      std::int32_t value;
    };
    std::vector<Edge> x, y;
    for (const auto& row : fx.units.rows) {
      if (outside_finder.count(row.id) != 0) continue;
      const BWAPI::UnitType type(row.unit_type);
      const auto entry = static_cast<std::uint32_t>(row.id & BWR_ID_SLOT_MASK);
      x.push_back({entry, row.x - type.dimensionLeft()});
      x.push_back({entry, row.x + type.dimensionRight()});
      y.push_back({entry, row.y - type.dimensionUp()});
      y.push_back({entry, row.y + type.dimensionDown()});
    }
    const auto by_value = [](const Edge& left, const Edge& right) { return left.value < right.value; };
    std::stable_sort(x.begin(), x.end(), by_value);
    std::stable_sort(y.begin(), y.end(), by_value);
    fx.unit_finder.rows.clear();
    for (std::size_t i = 0; i < x.size(); ++i) {
      Fixture::UnitFinderRows::Row row;
      row.x_unit = x[i].unit;
      row.x_edge = x[i].value;
      row.y_unit = y[i].unit;
      row.y_edge = y[i].value;
      fx.unit_finder.rows.push_back(row);
    }
  }
};

inline Fixture::UnitsRows::Row unit_row(unsigned slot, int type, int owner, int x, int y,
                                        unsigned uniqueness = 1) {
  Fixture::UnitsRows::Row row;
  row.id = unit_id(slot, uniqueness);
  row.unit_type = static_cast<std::uint16_t>(type);
  row.owner = static_cast<std::uint8_t>(owner);
  row.x = static_cast<std::int16_t>(x);
  row.y = static_cast<std::int16_t>(y);
  row.hit_points = 40 * 256;
  row.order = 3;
  row.completed = 1;
  return row;
}

inline Fixture::PlayersRows::Row player_row(int id, int race) {
  Fixture::PlayersRows::Row row;
  row.id = static_cast<std::uint8_t>(id);
  row.race = static_cast<std::uint8_t>(race);
  return row;
}

inline Fixture::NetRows::Row own_depth(std::uint32_t depth) {
  Fixture::NetRows::Row row;
  row.local = 1;
  row.depth = depth;
  return row;
}

inline void set_text(std::string& text, const char* value) { text = value; }

}
