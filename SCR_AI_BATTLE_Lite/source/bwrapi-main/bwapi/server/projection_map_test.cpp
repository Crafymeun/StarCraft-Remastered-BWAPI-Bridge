#include "bwapi44_test_support.h"

#include <BWAPI/BulletType.h>
#include <BWAPI/Position.h>

using namespace BWRAPI::Bwapi44;
using namespace BWRAPI::Bwapi44::Test;

namespace {

// A width x height map: tile (x, y) is buildable when x is even, has height y % 3, and lies in region 1 (x < width / 2) or 2.
void fill_map(Env& env, unsigned width, unsigned height) {
  env.fx.map_width = static_cast<std::uint16_t>(width);
  env.fx.map_height = static_cast<std::uint16_t>(height);
  for (unsigned y = 0; y < height; ++y) {
    for (unsigned x = 0; x < width; ++x) {
      Fixture::TerrainRows::Row tile;
      tile.buildable = x % 2 == 0;
      tile.ground_height = static_cast<std::uint8_t>(y % 3);
      tile.region = x < width / 2 ? 1 : 2;
      tile.region2 = tile.region;
      tile.split_mask = 0;
      tile.region_entry = tile.region;
      env.fx.terrain.rows.push_back(tile);
      Fixture::VisionRows::Row view;
      view.visible = y == 0 ? 0b01 : 0;
      view.explored = x == 0 ? 0b01 : 0;
      view.creep = y == 0 && x < 2;
      view.temporary_creep = y == 0 && x == 1;
      view.occupied = x == 1 && y == 1;
      env.fx.vision.rows.push_back(view);
    }
  }
  for (unsigned y = 0; y < height * 4; ++y) {
    for (unsigned x = 0; x < width * 4; ++x) {
      Fixture::WalkabilityRows::Row walk;
      walk.walkable = x == 5 && y == 6;
      env.fx.walkability.rows.push_back(walk);
    }
  }
}

void tiles_are_transposed_into_the_grids() {
  Env env;
  env.fx.local_player = 0;
  fill_map(env, 4, 3);
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.mapWidth == 4 && d.mapHeight == 3);
  CHECK(d.isBuildable[0][0] && !d.isBuildable[1][0] && d.isBuildable[2][2]);
  CHECK(d.getGroundHeight[3][1] == 1 && d.getGroundHeight[2][2] == 2);
  CHECK(d.mapTileRegionId[0][0] == 1 && d.mapTileRegionId[3][2] == 2);
  CHECK(d.isWalkable[5][6] && !d.isWalkable[6][5]);
  CHECK(d.isVisible[2][0] && !d.isVisible[2][1]);
  CHECK(d.isExplored[0][2] && !d.isExplored[1][2]);
  CHECK(d.hasCreep[0][0] && d.hasCreep[1][0] && !d.hasCreep[2][0]);
  CHECK(!d.isOccupied[1][1]);
}

void fill_large_map(Env& env, unsigned width, unsigned height) {
  env.fx.map_width = static_cast<std::uint16_t>(width);
  env.fx.map_height = static_cast<std::uint16_t>(height);
  for (unsigned y = 0; y < height; ++y) {
    for (unsigned x = 0; x < width; ++x) {
      Fixture::TerrainRows::Row tile;
      tile.buildable = 0;
      tile.ground_height = 0;
      tile.region = 1;
      tile.region2 = 1;
      tile.split_mask = 0;
      tile.region_entry = 1;
      env.fx.terrain.rows.push_back(tile);
      Fixture::VisionRows::Row view;
      // Patterns that differ in x and y, so a swapped axis in the block transpose shows.
      view.visible = (x * 2 + y) % 3 == 0 ? 0b101 : 0;
      view.explored = (x + y * 3) % 4 == 0 ? 0b101 : 0;
      view.creep = static_cast<std::uint8_t>((x + y * 5) % 7 == 0);
      view.temporary_creep = static_cast<std::uint8_t>((x * 5 + y) % 6 == 0);
      view.occupied = static_cast<std::uint8_t>((x * 7 + y) % 5 == 0);
      env.fx.vision.rows.push_back(view);
    }
  }
}

void compare_large_map(Env& env, unsigned width, unsigned height, int self, bool replay, bool complete) {
  const auto& view = [&](unsigned x, unsigned y) -> const Fixture::VisionRows::Row& {
    return env.fx.vision.rows[y * width + x];
  };
  const std::uint16_t seen_mask = replay || self < 0 ? 0xffff : static_cast<std::uint16_t>(1u << self);
  const bool hides = !replay && !complete;
  const auto& d = *env.data;
  for (unsigned y = 0; y < height; ++y) {
    for (unsigned x = 0; x < width; ++x) {
      const bool visible = (view(x, y).visible & seen_mask) != 0;
      const bool explored = (view(x, y).explored & seen_mask) != 0;
      const std::uint8_t creep_raw = replay ? view(x, y).temporary_creep : view(x, y).creep;
      const bool want_creep = (!hides || visible) && creep_raw == 1;
      const bool want_occupied = (!hides || visible) && view(x, y).occupied == 1;
      const bool ok = d.isVisible[x][y] == visible && d.isExplored[x][y] == explored &&
                      d.hasCreep[x][y] == want_creep && d.isOccupied[x][y] == want_occupied;
      if (!ok) {
        std::cerr << "large map tile (" << x << ", " << y << ") self " << self << " replay " << replay
                  << " complete " << complete << ": visible " << d.isVisible[x][y] << " want " << visible
                  << ", explored " << d.isExplored[x][y] << " want " << explored << ", creep " << d.hasCreep[x][y]
                  << " want " << want_creep << ", occupied " << d.isOccupied[x][y] << " want " << want_occupied << '\n';
        CHECK(ok);
        return;
      }
    }
  }
}

void a_block_sized_map_fills_every_grid() {
  const unsigned width = 48, height = 32;
  Env own;
  own.fx.local_player = 0;
  fill_large_map(own, width, height);
  CHECK(own.project());
  compare_large_map(own, width, height, 0, false, false);
  own.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(own.project());
  compare_large_map(own, width, height, 0, false, true);

  Env watch;
  watch.fx.flags = BWR_FRAME_FLAG_REPLAY;
  fill_large_map(watch, width, height);
  CHECK(watch.project());
  compare_large_map(watch, width, height, -1, true, false);
}

void an_unknown_tile_keeps_its_last_value() {
  const unsigned width = 32, height = 32;
  Env env;
  env.fx.local_player = 0;
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  fill_large_map(env, width, height);
  CHECK(env.project());
  const bool creep_before = env.data->hasCreep[20][10];
  const bool occupied_before = env.data->isOccupied[20][10];
  env.fx.vision.rows[10 * width + 20].creep = 5;
  env.fx.vision.rows[10 * width + 20].occupied = 5;
  CHECK(env.project());
  CHECK(env.data->hasCreep[20][10] == creep_before);
  CHECK(env.data->isOccupied[20][10] == occupied_before);
  const auto& view = env.fx.vision.rows[10 * width + 21];
  CHECK(env.data->hasCreep[21][10] == (view.creep == 1));
  CHECK(env.data->isOccupied[21][10] == (view.occupied == 1));
}

void receding_creep_clears_has_creep() {
  Env env;
  env.fx.local_player = 0;
  fill_map(env, 4, 3);
  CHECK(env.project());
  CHECK(env.data->hasCreep[0][0]);
  env.fx.vision.rows[0].creep = 0;
  CHECK(env.project());
  CHECK(!env.data->hasCreep[0][0] && env.data->hasCreep[1][0]);
}

void occupied_on_a_visible_tile() {
  Env env;
  env.fx.local_player = 0;
  fill_map(env, 2, 2);
  env.fx.vision.rows[3].visible = 0b01;
  CHECK(env.project());
  CHECK(env.data->isOccupied[1][1]);
}

void replay_sees_every_bit() {
  Env env;
  env.fx.flags = BWR_FRAME_FLAG_REPLAY;
  fill_map(env, 2, 2);
  env.fx.vision.rows[3].visible = 0b10000;
  CHECK(env.project());
  CHECK(env.data->isVisible[1][1] && env.data->isVisible[1][0]);
  CHECK(env.data->isOccupied[1][1]);
  CHECK(!env.data->hasCreep[0][0] && env.data->hasCreep[1][0]);
}

void a_game_without_a_local_player_sees_what_any_player_sees() {
  Env env;
  env.fx.local_player = 255;
  fill_map(env, 2, 2);
  env.fx.vision.rows[3].visible = 0b10000;
  CHECK(env.project());
  CHECK(env.data->isVisible[1][1] && env.data->isVisible[1][0] && !env.data->isVisible[0][1]);
  CHECK(env.data->isOccupied[1][1] && env.data->hasCreep[0][0]);
}

// Server::onMatchStart copies the game's grid entries and split entries 0 to 4999 as they are; an entry past them is not in GameData.
void split_tiles() {
  Env env;
  env.fx.local_player = 0;
  fill_map(env, 3, 1);
  for (auto& tile : env.fx.terrain.rows) {
    tile.region = 3;
    tile.region2 = 4;
    tile.split_mask = 0x00ff;
  }
  env.fx.terrain.rows[0].region_entry = 0x2000 | 4999;
  env.fx.terrain.rows[1].region_entry = 0x2000 | 7;
  env.fx.terrain.rows[2].region_entry = 0x4000 | 7;
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.mapTileRegionId[0][0] == (0x2000 | 4999) && d.mapTileRegionId[1][0] == (0x2000 | 7));
  CHECK(d.mapTileRegionId[2][0] == (0x4000 | 7));
  for (const int index : {7, 4999})
    CHECK(d.mapSplitTilesRegion1[index] == 3 && d.mapSplitTilesRegion2[index] == 4 &&
          d.mapSplitTilesMiniTileMask[index] == 0x00ff);
  CHECK(d.mapSplitTilesMiniTileMask[0] == 0 && d.mapSplitTilesRegion2[8] == 0);
}

void regions_and_neighbors() {
  Env env;
  env.fx.local_player = 0;
  fill_map(env, 2, 1);
  Fixture::RegionsRows::Row a, b;
  a.id = 1;
  a.group = 7;
  a.center_x = 100;
  a.center_y = 200;
  a.left = 0;
  a.top = 1;
  a.right = 50;
  a.bottom = 60;
  a.accessible = 1;
  a.higher_ground = 0;
  a.priority = 4;
  a.neighbor_start = 0;
  a.neighbor_count = 2;
  b = a;
  b.id = 2;
  b.neighbor_start = 2;
  b.neighbor_count = 1;
  env.fx.regions.rows = {a, b};
  for (const int region : {2, 3, 1}) {
    Fixture::RegionNeighborsRows::Row n;
    n.region = static_cast<std::uint16_t>(region);
    env.fx.region_neighbors.rows.push_back(n);
  }
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.regionCount == 2 && d.regions[0].id == 1 && d.regions[1].id == 2);
  CHECK(d.regions[0].islandID == 7 && d.regions[0].center_x == 100 && d.regions[0].bottomMost == 60);
  CHECK(d.regions[0].isAccessible && !d.regions[0].isHigherGround && d.regions[0].priority == 4);
  CHECK(d.regions[0].neighborCount == 2 && d.regions[0].neighbors[0] == 2 && d.regions[0].neighbors[1] == 3);
  CHECK(d.regions[1].neighborCount == 1 && d.regions[1].neighbors[0] == 1);
}

void static_map_follows_the_match() {
  Env env;
  env.fx.local_player = 0;
  fill_map(env, 2, 2);
  CHECK(env.project());
  CHECK(env.data->isBuildable[0][0]);
  env.fx.terrain.rows[0].buildable = 0;
  CHECK(env.project());
  CHECK(env.data->isBuildable[0][0]);
  env.fx.match_id = 2;
  CHECK(env.project());
  CHECK(!env.data->isBuildable[0][0]);
}

void leaving_the_match_keeps_the_map() {
  Env env;
  env.fx.local_player = 0;
  fill_map(env, 2, 2);
  CHECK(env.project());
  CHECK(env.data->isBuildable[0][0] && env.data->isInGame && env.data->frameCount == 100);
  env.data->elapsedTime = 7;
  env.data->mouseX = 5;
  env.projection.leave_match(*env.data);
  CHECK(env.data->isBuildable[0][0] && !env.data->isInGame && env.data->mapWidth == 2 && env.data->mapHeight == 2);
  // Server::updateSharedMemory of onGameEnd's menu frame, before GameImpl::initializeData.
  CHECK(env.data->frameCount == 100 && env.data->elapsedTime == 7 && env.data->mouseX == 5);
  GameDataProjection::start_menu(*env.data);
  CHECK(env.data->frameCount == 0 && env.data->elapsedTime == 7 && env.data->mouseX == BWAPI::Positions::Unknown.x);
  env.fx.match_id = 2;
  CHECK(env.project());
  CHECK(env.data->isBuildable[0][0]);
}

void bullets() {
  Env env;
  env.fx.local_player = 2;
  env.fx.players.rows = {player_row(2, 0), player_row(3, 0)};
  env.fx.units.rows = {unit_row(1, 0, 2, 10, 10), unit_row(2, 0, 3, 20, 20)};
  env.fx.render.rows = {{unit_id(1), 10, 10, 0b1100}, {unit_id(2), 20, 20, 0b1100}};
  Fixture::BulletsRows::Row shot;
  shot.id = 8;
  shot.bullet_type = BWAPI::BulletTypes::Enum::Gauss_Rifle_Hit;
  shot.owner = 2;
  shot.x = 30;
  shot.y = 40;
  shot.source = unit_id(1);
  shot.target = unit_id(2);
  shot.remove_timer = 9;
  shot.visible_to = 0b100;
  shot.target_x = 25;
  shot.target_y = 26;
  shot.velocity_x = 256;
  shot.direction = 64;
  env.fx.bullets.rows = {shot};
  fill_map(env, 2, 2);
  env.fx.vision.rows[2].visible = 0b100;
  CHECK(env.project());
  const auto& bullet = env.data->bullets[7];
  CHECK(bullet.exists && bullet.type == BWAPI::BulletTypes::Enum::Gauss_Rifle_Hit);
  CHECK(bullet.player == 0 && bullet.positionX == 30 && bullet.removeTimer == 9);
  CHECK(bullet.source == env.sample.units[0].id && bullet.target == env.sample.units[1].id);
  CHECK(bullet.targetPositionX == 25 && bullet.velocityX == 1.0 && bullet.angle == 0.0);
  CHECK(bullet.isVisible[0] && bullet.isVisible[2] && !bullet.isVisible[3] && !bullet.isVisible[8]);
  const int id = bullet.id;
  CHECK(env.project());
  CHECK(env.data->bullets[7].id == id);
  env.fx.bullets.rows[0].bullet_type = BWAPI::BulletTypes::Enum::Burst_Lasers;
  CHECK(env.project());
  CHECK(env.data->bullets[7].id == id);
  env.fx.bullets.rows.clear();
  CHECK(env.project());
  CHECK(!env.data->bullets[7].exists);
  env.fx.bullets.rows = {shot};
  CHECK(env.project());
  CHECK(env.data->bullets[7].id == id + 1);
}

void bullets_keep_their_game_slot() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 0)};
  fill_map(env, 2, 2);
  Fixture::BulletsRows::Row lower;
  lower.id = 4;
  lower.bullet_type = BWAPI::BulletTypes::Enum::Gauss_Rifle_Hit;
  lower.x = 10;
  lower.y = 10;
  lower.visible_to = 0b1;
  Fixture::BulletsRows::Row upper = lower;
  upper.id = 6;
  env.fx.bullets.rows = {lower, upper};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.bullets[3].exists && d.bullets[5].exists && d.bullets[3].id != d.bullets[5].id);
  const int upper_id = d.bullets[5].id;
  const auto& empty = d.bullets[0];
  CHECK(!empty.exists && empty.id == -1 && empty.player == -1 && empty.source == -1 && empty.target == -1);
  CHECK(empty.type == BWAPI::BulletTypes::Enum::Unknown);
  CHECK(empty.positionX == BWAPI::Positions::Unknown.x && empty.targetPositionY == BWAPI::Positions::Unknown.y);
  CHECK(!empty.isVisible[0]);
  env.fx.bullets.rows = {upper};
  CHECK(env.project());
  CHECK(!d.bullets[3].exists && d.bullets[3].id == -1);
  CHECK(d.bullets[5].exists && d.bullets[5].id == upper_id);
}

void bullets_beyond_the_entries_take_free_ones() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 0)};
  fill_map(env, 2, 2);
  Fixture::BulletsRows::Row low;
  low.id = 1;
  low.bullet_type = BWAPI::BulletTypes::Enum::Gauss_Rifle_Hit;
  low.x = 10;
  low.y = 10;
  low.visible_to = 0b1;
  Fixture::BulletsRows::Row first_high = low;
  first_high.id = 251;
  first_high.x = 11;
  Fixture::BulletsRows::Row second_high = low;
  second_high.id = 301;
  second_high.x = 12;
  env.fx.bullets.rows = {second_high, low, first_high};
  CHECK(env.project());
  const auto& d = *env.data;
  CHECK(d.bullets[0].positionX == 10 && d.bullets[1].positionX == 11 && d.bullets[2].positionX == 12);
  CHECK(!d.bullets[3].exists);
}

// GameImpl::updateBullets gives the bullets that appear in one frame their IDs in slot order, whatever the game's list order.
void bullets_that_appear_together_are_numbered_by_slot() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 0)};
  fill_map(env, 2, 2);
  Fixture::BulletsRows::Row low;
  low.id = 2;
  low.bullet_type = BWAPI::BulletTypes::Enum::Gauss_Rifle_Hit;
  low.x = 10;
  low.y = 10;
  low.visible_to = 0b1;
  Fixture::BulletsRows::Row high = low;
  high.id = 9;
  env.fx.bullets.rows = {high, low};
  CHECK(env.project());
  CHECK(env.data->bullets[1].id + 1 == env.data->bullets[8].id);
}

void bullet_visibility_rules() {
  Env env;
  env.fx.local_player = 0;
  env.fx.players.rows = {player_row(0, 0), player_row(1, 0), player_row(2, 0), player_row(3, 0)};
  fill_map(env, 2, 2);
  Fixture::BulletsRows::Row shot;
  shot.id = 1;
  shot.bullet_type = BWAPI::BulletTypes::Enum::Gauss_Rifle_Hit;
  shot.x = 10;
  shot.y = 10;
  shot.visible_to = 0b10;
  env.fx.bullets.rows = {shot};
  CHECK(env.project());
  CHECK(env.data->bullets[0].exists && env.data->bullets[0].isVisible[0] && env.data->bullets[0].isVisible[3]);
  env.fx.bullets.rows[0].y = 40;
  CHECK(env.project());
  const auto& hidden = env.data->bullets[0];
  CHECK(!hidden.exists && !hidden.isVisible[0] && hidden.id == -1);
  CHECK(hidden.type == BWAPI::BulletTypes::Enum::Unknown && hidden.positionX == BWAPI::Positions::Unknown.x);
  env.data->flags[BWAPI::Flag::CompleteMapInformation] = true;
  CHECK(env.project());
  CHECK(env.data->bullets[0].exists && env.data->bullets[0].isVisible[3]);
  env.fx.bullets.rows[0].visible_to = 0xffffffffu;
  CHECK(env.project());
  CHECK(env.data->bullets[0].exists && !env.data->bullets[0].isVisible[0]);
}

void no_bullet_table() {
  Env env;
  env.fx.units.rows = {unit_row(1, 0, 0, 10, 10)};
  CHECK(env.project());
  CHECK(!env.data->bullets[0].exists && env.data->bullets[0].id == -1);
  Env empty;
  empty.fx.carry = BWR_SOURCE_BULLETS;
  CHECK(empty.project());
  CHECK(!empty.data->bullets[0].exists && empty.data->bullets[99].target == -1);
}

}

int main() {
  tiles_are_transposed_into_the_grids();
  a_block_sized_map_fills_every_grid();
  an_unknown_tile_keeps_its_last_value();
  receding_creep_clears_has_creep();
  occupied_on_a_visible_tile();
  replay_sees_every_bit();
  a_game_without_a_local_player_sees_what_any_player_sees();
  split_tiles();
  regions_and_neighbors();
  static_map_follows_the_match();
  leaving_the_match_keeps_the_map();
  bullets();
  bullets_keep_their_game_slot();
  bullets_beyond_the_entries_take_free_ones();
  bullets_that_appear_together_are_numbered_by_slot();
  bullet_visibility_rules();
  no_bullet_table();
  return finish();
}
