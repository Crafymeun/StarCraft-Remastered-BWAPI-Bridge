#include "projection.h"
#include "bwapi_rules.h"

#include <BWAPI/BulletType.h>
#include <BWAPI/Position.h>

#include <algorithm>
#include <array>
#include <emmintrin.h>
#include <iterator>

namespace BWRAPI::Bwapi44 {

void GameDataProjection::project_static_map(const BwrFrame& frame, BWAPI::GameData& data) {
  const std::size_t width = frame.map_width;
  const std::size_t height = frame.map_height;
  const std::size_t tile_count = width * height;
  const BwrTerrain* terrain = frame.terrain;
  const BwrWalkability* walk = frame.walkability;
  const BwrRegions* regions = frame.regions;
  const BwrRegionNeighbors* neighbors = frame.region_neighbors;
  const bool map_size = width != 0 && height != 0 && width <= kMaxMapTiles && height <= kMaxMapTiles;
  const bool tiles = map_size && terrain != nullptr && terrain->rows == tile_count;
  const bool buildable = tiles && known(terrain->buildable[0]);
  const bool heights = tiles && known(terrain->ground_height[0]);
  const bool tile_regions = tiles && known(terrain->region_entry[0]);
  const bool walkable = map_size && walk != nullptr && width * 4 <= kMaxWalkTiles &&
                        height * 4 <= kMaxWalkTiles && walk->rows == width * 4 * height * 4 &&
                        known(walk->walkable[0]);
  const bool region_rows = regions != nullptr && regions->rows != 0 && regions->rows <= kMaxRegions;

  if (region_rows) data.regionCount = static_cast<int>(regions->rows);

  const std::array<std::uint64_t, 6> key = {
      match_id_,
      (static_cast<std::uint64_t>(width) << 16) | height,
      tiles ? terrain->rows : 0,
      walkable ? walk->rows : 0,
      region_rows ? regions->rows : 0,
      neighbors != nullptr ? neighbors->rows : 0};
  if (static_map_written_ && key == static_map_key_) return;

  clear_static_map(data);
  // GameData grids are [x][y]; the tables are row-major.
  if (buildable) {
    for (std::size_t x = 0; x < width; ++x) {
      for (std::size_t y = 0; y < height; ++y)
        data.isBuildable[x][y] = terrain->buildable[y * width + x] == 1;
    }
  }
  if (heights) {
    for (std::size_t x = 0; x < width; ++x) {
      for (std::size_t y = 0; y < height; ++y)
        data.getGroundHeight[x][y] = terrain->ground_height[y * width + x];
    }
  }
  // Server::onMatchStart copies the game's grid entries and the first 5000 entries of its split table as they are.
  if (tile_regions) {
    constexpr std::size_t split_capacity = std::size(data.mapSplitTilesMiniTileMask);
    for (std::size_t x = 0; x < width; ++x) {
      for (std::size_t y = 0; y < height; ++y)
        data.mapTileRegionId[x][y] = terrain->region_entry[y * width + x];
    }
    for (std::size_t index = 0; index < tile_count; ++index) {
      const std::uint16_t entry = terrain->region_entry[index];
      if (!Bwapi44Module::is_split_entry(entry)) continue;
      const std::size_t split = Bwapi44Module::split_tile_index(entry);
      if (split_tiles_ != nullptr)
        split_tiles_[split] = {terrain->split_mask[index], terrain->region[index], terrain->region2[index]};
      if (split >= split_capacity) continue;
      data.mapSplitTilesMiniTileMask[split] = terrain->split_mask[index];
      data.mapSplitTilesRegion1[split] = terrain->region[index];
      data.mapSplitTilesRegion2[split] = terrain->region2[index];
    }
  }
  if (region_rows) {
    static_region_rows_ = regions->rows;
    for (std::size_t index = 0; index < regions->rows; ++index) {
      auto& destination = data.regions[index];
      destination.id = regions->id[index];
      destination.islandID = regions->group[index];
      destination.center_x = regions->center_x[index];
      destination.center_y = regions->center_y[index];
      destination.leftMost = regions->left[index];
      destination.rightMost = regions->right[index];
      destination.topMost = regions->top[index];
      destination.bottomMost = regions->bottom[index];
      if (regions->accessible[index] <= 1) destination.isAccessible = regions->accessible[index] == 1;
      if (regions->higher_ground[index] <= 1) destination.isHigherGround = regions->higher_ground[index] == 1;
      if (known(regions->priority[index])) destination.priority = regions->priority[index];
      const std::uint32_t start = regions->neighbor_start[index];
      const std::uint16_t count = regions->neighbor_count[index];
      if (neighbors != nullptr && known(start) && known(count) && count <= 256 &&
          start <= neighbors->rows && count <= neighbors->rows - start) {
        destination.neighborCount = count;
        for (std::size_t neighbor = 0; neighbor < count; ++neighbor)
          destination.neighbors[neighbor] = neighbors->region[start + neighbor];
      }
    }
  }
  if (walkable) {
    const std::size_t columns = width * 4;
    for (std::size_t x = 0; x < columns; ++x) {
      for (std::size_t y = 0; y < height * 4; ++y)
        data.isWalkable[x][y] = walk->walkable[y * columns + x] == 1;
    }
  }
  static_map_written_ = true;
  static_map_key_ = key;
}

void GameDataProjection::clear_static_map(BWAPI::GameData& data) {
  if (static_map_written_) {
    constexpr std::size_t terrain_begin = offsetof(BWAPI::GameData, getGroundHeight);
    constexpr std::size_t terrain_end = offsetof(BWAPI::GameData, isVisible);
    constexpr std::size_t tiles_begin = offsetof(BWAPI::GameData, mapTileRegionId);
    constexpr std::size_t tiles_end = offsetof(BWAPI::GameData, regionCount);
    zero_game_data(data, terrain_begin, terrain_end - terrain_begin);
    zero_game_data(data, tiles_begin, tiles_end - tiles_begin);
    zero_game_data(data, offsetof(BWAPI::GameData, regions),
                   static_region_rows_ * sizeof(BWAPI::RegionData));
    if (split_tiles_ != nullptr) std::fill_n(split_tiles_, Bwapi44Module::kSplitTileIndexes, Bwapi44Module::SplitTile{});
  }
  static_region_rows_ = 0;
  static_map_written_ = false;
}

namespace {

constexpr std::size_t kTileBlock = 16;

void interleave_halves(const __m128i (&from)[kTileBlock], __m128i (&to)[kTileBlock]) {
  for (std::size_t i = 0; i < kTileBlock / 2; ++i) {
    to[2 * i] = _mm_unpacklo_epi8(from[i], from[i + kTileBlock / 2]);
    to[2 * i + 1] = _mm_unpackhi_epi8(from[i], from[i + kTileBlock / 2]);
  }
}

// Sixteen vectors of sixteen bytes become their transpose: four perfect shuffles of the 8 bit address.
void transpose_block(__m128i (&rows)[kTileBlock]) {
  __m128i scratch[kTileBlock];
  interleave_halves(rows, scratch);
  interleave_halves(scratch, rows);
  interleave_halves(rows, scratch);
  interleave_halves(scratch, rows);
}

}

void GameDataProjection::project_map(const BwrFrame& frame, const FrameSample& sample,
                                     BWAPI::GameData& data) {
  const std::size_t width = frame.map_width;
  const std::size_t height = frame.map_height;
  if (width == 0 || height == 0 || width > kMaxMapTiles || height > kMaxMapTiles) return;
  project_static_map(frame, data);

  data.mapWidth = static_cast<int>(width);
  data.mapHeight = static_cast<int>(height);

  const BwrVision* vision = frame.vision;
  const std::size_t tile_count = width * height;
  const bool has_vision = vision != nullptr && vision->rows == tile_count;
  const bool complete_map = data.flags[BWAPI::Flag::CompleteMapInformation];
  const int self = sample.local_player;
  // Hidden tiles read false outside a replay or CompleteMapInformation; without a BWAPI player a tile any player sees is visible.
  if (has_vision) {
    const bool replay = sample.is_replay;
    const std::uint16_t seen_mask = replay || self < 0 ? 0xffff : static_cast<std::uint16_t>(1u << self);
    // A replay reports only the creep that spread during the match.
    const std::uint8_t* creep_source = replay ? vision->temporary_creep : vision->creep;
    const bool hides = !replay && !complete_map;
    // Tile rows are y-major and GameData columns x-major, so tiles move in 16 by 16 blocks.
    const auto scalar_block = [&](std::size_t x0, std::size_t y0, std::size_t x1, std::size_t y1) {
      for (std::size_t x = x0; x < x1; ++x) {
        for (std::size_t y = y0; y < y1; ++y) {
          const std::size_t index = y * width + x;
          const bool visible = (vision->visible[index] & seen_mask) != 0;
          data.isVisible[x][y] = visible;
          data.isExplored[x][y] = (vision->explored[index] & seen_mask) != 0;
          if (hides && !visible) {
            data.hasCreep[x][y] = false;
            data.isOccupied[x][y] = false;
            continue;
          }
          const std::uint8_t creep = creep_source[index];
          if (creep <= 1) data.hasCreep[x][y] = creep == 1;
          if (vision->occupied[index] <= 1) data.isOccupied[x][y] = vision->occupied[index] == 1;
        }
      }
    };
    const __m128i seen = _mm_set1_epi16(static_cast<short>(seen_mask));
    const __m128i zero = _mm_setzero_si128();
    const __m128i one = _mm_set1_epi8(1);
    const auto seen_bytes = [&](const std::uint16_t* source) {
      const __m128i low = _mm_and_si128(_mm_loadu_si128(reinterpret_cast<const __m128i*>(source)), seen);
      const __m128i high = _mm_and_si128(_mm_loadu_si128(reinterpret_cast<const __m128i*>(source + 8)), seen);
      const __m128i none = _mm_packs_epi16(_mm_cmpeq_epi16(low, zero), _mm_cmpeq_epi16(high, zero));
      return _mm_xor_si128(none, _mm_cmpeq_epi8(none, none));
    };
    for (std::size_t y0 = 0; y0 < height; y0 += kTileBlock) {
      const std::size_t y1 = std::min(height, y0 + kTileBlock);
      for (std::size_t x0 = 0; x0 < width; x0 += kTileBlock) {
        const std::size_t x1 = std::min(width, x0 + kTileBlock);
        if (x1 - x0 != kTileBlock || y1 - y0 != kTileBlock) {
          scalar_block(x0, y0, x1, y1);
          continue;
        }
        __m128i visible[kTileBlock], explored[kTileBlock], creep[kTileBlock], occupied[kTileBlock];
        bool all_known = true;
        for (std::size_t row = 0; row < kTileBlock; ++row) {
          const std::size_t index = (y0 + row) * width + x0;
          visible[row] = seen_bytes(vision->visible + index);
          explored[row] = seen_bytes(vision->explored + index);
          const __m128i creep_raw = _mm_loadu_si128(reinterpret_cast<const __m128i*>(creep_source + index));
          const __m128i occupied_raw = _mm_loadu_si128(reinterpret_cast<const __m128i*>(vision->occupied + index));
          const __m128i creep_known = _mm_cmpeq_epi8(_mm_min_epu8(creep_raw, one), creep_raw);
          const __m128i occupied_known = _mm_cmpeq_epi8(_mm_min_epu8(occupied_raw, one), occupied_raw);
          all_known = all_known && _mm_movemask_epi8(_mm_and_si128(creep_known, occupied_known)) == 0xffff;
          const __m128i shown = hides ? visible[row] : _mm_cmpeq_epi8(zero, zero);
          creep[row] = _mm_and_si128(shown, _mm_cmpeq_epi8(creep_raw, one));
          occupied[row] = _mm_and_si128(shown, _mm_cmpeq_epi8(occupied_raw, one));
        }
        if (!all_known) {
          scalar_block(x0, y0, x1, y1);
          continue;
        }
        transpose_block(visible);
        transpose_block(explored);
        transpose_block(creep);
        transpose_block(occupied);
        for (std::size_t column = 0; column < kTileBlock; ++column) {
          const auto store = [&](bool* destination, __m128i bytes) {
            _mm_storeu_si128(reinterpret_cast<__m128i*>(destination + y0), _mm_and_si128(bytes, one));
          };
          store(data.isVisible[x0 + column], visible[column]);
          store(data.isExplored[x0 + column], explored[column]);
          store(data.hasCreep[x0 + column], creep[column]);
          store(data.isOccupied[x0 + column], occupied[column]);
        }
      }
    }
  }
}

static BWAPI::BulletData absent_bullet() {
  BWAPI::BulletData bullet{};
  bullet.id = -1;
  bullet.player = -1;
  bullet.type = BWAPI::BulletTypes::Enum::Unknown;
  bullet.source = -1;
  bullet.positionX = BWAPI::Positions::Unknown.x;
  bullet.positionY = BWAPI::Positions::Unknown.y;
  bullet.target = -1;
  bullet.targetPositionX = BWAPI::Positions::Unknown.x;
  bullet.targetPositionY = BWAPI::Positions::Unknown.y;
  return bullet;
}

void GameDataProjection::project_bullets(const BwrFrame& frame, const FrameSample& sample,
                                         BWAPI::GameData& data) {
  std::fill(std::begin(data.bullets), std::end(data.bullets), absent_bullet());
  const BwrBullets* bullets = frame.bullets;
  if (bullets == nullptr) {
    bullet_slots_.clear();
    bullet_stamp_.clear();
    return;
  }

  // A slot keeps its ID while present in consecutive frames and gets a new one when it was absent in the previous one.
  ++bullet_epoch_;
  const bool complete_map = data.flags[BWAPI::Flag::CompleteMapInformation];
  // Slots beyond the 100 entries take the lowest entries no slot below 100 holds.
  std::array<bool, kMaxBullets> entry_taken{};
  for (std::size_t row = 0; row < bullets->rows; ++row) {
    const std::uint64_t engine_id = bullets->id[row];
    if (known(engine_id) && engine_id != 0 && engine_id <= kMaxBullets) entry_taken[engine_slot(engine_id)] = true;
  }
  // GameImpl::updateBullets numbers the bullets that appear in the order of their slots.
  bullet_order_.resize(bullets->rows);
  for (std::size_t row = 0; row < bullets->rows; ++row) bullet_order_[row] = row;
  std::sort(bullet_order_.begin(), bullet_order_.end(),
            [&](std::size_t a, std::size_t b) { return bullets->id[a] < bullets->id[b]; });
  std::size_t spare_entry = 0;
  for (const std::size_t row : bullet_order_) {
    const std::uint64_t engine_id = bullets->id[row];
    const int type = bullets->bullet_type[row];
    if (type >= BWAPI::BulletTypes::Enum::MAX || engine_id == 0 || !known(engine_id)) continue;
    const auto slot = engine_slot(engine_id);
    std::size_t entry = slot;
    if (slot >= kMaxBullets) {
      while (spare_entry < kMaxBullets && entry_taken[spare_entry]) ++spare_entry;
      if (spare_entry == kMaxBullets) continue;
      entry = spare_entry;
      entry_taken[entry] = true;
    }
    if (slot >= bullet_slots_.size()) {
      bullet_slots_.resize(slot + 1);
      bullet_stamp_.resize(slot + 1, 0);
    }
    BulletSlot& cached = bullet_slots_[slot];
    if (bullet_stamp_[slot] != bullet_epoch_ - 1) cached.id = next_bullet_id_++;
    bullet_stamp_[slot] = bullet_epoch_;

    auto& destination = data.bullets[entry];
    // Visible to a player with an ID under CompleteMapInformation or when the tile under it is visible; a bullet without a sprite is seen by nobody. Otherwise it keeps the official defaults.
    const int tile_x = bullets->x[row] / 32;
    const int tile_y = bullets->y[row] / 32;
    const bool has_sprite = known(bullets->visible_to[row]);
    const bool tile_visible = bullets->x[row] >= 0 && bullets->y[row] >= 0 &&
                              tile_x < data.mapWidth && tile_y < data.mapHeight &&
                              data.isVisible[tile_x][tile_y];
    const bool visible = has_sprite && (complete_map || tile_visible);
    std::fill(std::begin(destination.isVisible), std::end(destination.isVisible), false);
    for (int player = 0; player < 9; ++player)
      destination.isVisible[player] = visible && player_ids_.slot(player) >= 0;
    const int self = player_ids_.id(sample.local_player);
    const bool self_sees = self >= 0 && self < 9
                               ? destination.isVisible[self]
                               : std::any_of(std::begin(destination.isVisible),
                                             std::end(destination.isVisible),
                                             [](bool cell) { return cell; });
    if (!(complete_map || sample.is_replay || self_sees)) continue;
    destination.id = cached.id;
    // The player ID of the source unit's current owner; -1 once the unit is gone or for neutral.
    destination.player = -1;
    const std::uint64_t source_id = bullets->source[row];
    std::size_t source_row = 0;
    if (known(source_id) && source_id != 0 && frame.units != nullptr &&
        unit_row_of(engine_slot(source_id), source_row) && frame.units->id[source_row] == source_id &&
        frame.units->owner[source_row] != kNeutralPlayerId)
      destination.player = player_ids_.listed(frame.units->owner[source_row]);
    destination.type = type;
    destination.positionX = bullets->x[row];
    destination.positionY = bullets->y[row];
    const auto relation = [&](int& cell, std::uint64_t id) {
      cell = -1;
      if (id == 0 || !known(id)) return;
      const auto unit_slot = engine_slot(id);
      if (unit_slot < slot_life_.size() && slot_life_[unit_slot] == id &&
          unit_slot < frame_access_.size() && frame_access_[unit_slot] == 2)
        cell = slot_unit_id_[unit_slot];
    };
    relation(destination.source, bullets->source[row]);
    relation(destination.target, bullets->target[row]);
    destination.targetPositionX = BWAPI::Positions::Unknown.x;
    destination.targetPositionY = BWAPI::Positions::Unknown.y;
    if (known(bullets->target_x[row]) && known(bullets->target_y[row])) {
      destination.targetPositionX = bullets->target_x[row];
      destination.targetPositionY = bullets->target_y[row];
    }
    if (known(bullets->remove_timer[row])) destination.removeTimer = bullets->remove_timer[row];
    if (known(bullets->velocity_x[row])) destination.velocityX = bullets->velocity_x[row] / 256.0;
    if (known(bullets->velocity_y[row])) destination.velocityY = bullets->velocity_y[row] / 256.0;
    if (known(bullets->direction[row])) destination.angle = direction_to_angle(bullets->direction[row]);
    destination.exists = true;
  }
}

}
