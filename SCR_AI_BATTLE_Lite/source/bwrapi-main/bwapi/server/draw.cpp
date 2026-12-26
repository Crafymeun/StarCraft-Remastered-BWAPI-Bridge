#include "draw.h"

#include "common.h"

#include <algorithm>
#include <cstring>

namespace BWRAPI::Bwapi44 {

const BwrDrawList* DrawList::build(const BWAPI::GameData* data) {
  shapes_.clear();
  text_.clear();
  if (data == nullptr) return nullptr;
  const int count = std::clamp(data->shapeCount, 0, int{BWAPI::GameData::MAX_SHAPES});
  const int strings = std::clamp(data->stringCount, 0, int{BWAPI::GameData::MAX_STRINGS});
  for (int index = 0; index < count; ++index) {
    const BWAPIC::Shape& shape = data->shapes[index];
    // bwr_draw refuses a whole list for a kind or coordinates it does not know, so a shape without a place or a kind is left out.
    if (shape.type == BWAPIC::ShapeType::None || shape.type > BWAPIC::ShapeType::Line) continue;
    if (shape.ctype == BWAPI::CoordinateType::None || shape.ctype > BWAPI::CoordinateType::Mouse) continue;
    BwrShape out{};
    out.kind = static_cast<std::uint8_t>(shape.type);
    out.coordinates = static_cast<std::uint8_t>(shape.ctype);
    out.solid = shape.isSolid ? 1 : 0;
    out.x1 = shape.x1;
    out.y1 = shape.y1;
    out.x2 = shape.x2;
    out.y2 = shape.y2;
    out.extra1 = shape.extra1;
    out.extra2 = shape.extra2;
    out.color = static_cast<std::uint8_t>(shape.color);
    if (shape.type == BWAPIC::ShapeType::Text) {
      if (shape.extra1 < 0 || shape.extra1 >= strings || shape.extra2 < 0 || shape.extra2 > 3) continue;
      const char* text = data->strings[shape.extra1];
      out.text_size = static_cast<std::uint8_t>(shape.extra2);
      out.data_offset = static_cast<std::uint32_t>(text_.size());
      const std::size_t length = strnlen(text, sizeof(data->strings[0]));
      text_ += utf8_from_game_text(text, length, length);
      out.data_len = static_cast<std::uint32_t>(text_.size()) - out.data_offset;
    }
    shapes_.push_back(out);
  }
  list_.size = sizeof(BwrDrawList);
  list_.count = static_cast<std::uint32_t>(shapes_.size());
  list_.shapes = shapes_.data();
  list_.shape_size = sizeof(BwrShape);
  list_.text = text_.data();
  list_.text_bytes = static_cast<std::uint32_t>(text_.size());
  list_.colors = BWR_COLORS_PALETTE;
  return &list_;
}

}  // namespace BWRAPI::Bwapi44
