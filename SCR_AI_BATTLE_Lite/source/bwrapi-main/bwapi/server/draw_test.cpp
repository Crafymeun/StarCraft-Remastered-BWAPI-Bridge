#include "draw.h"
#include "bwapi44_check.h"

#include <BWAPI/Client/Shape.h>
#include <BWAPI/Color.h>
#include <BWAPI/CoordinateType.h>

#include <windows.h>

#include <cstdio>
#include <cstring>
#include <memory>
#include <string>

using namespace BWRAPI::Bwapi44;

namespace {

void add_text(BWAPI::GameData& data, int x, int y, const char* text, int size) {
  std::snprintf(data.strings[data.stringCount], sizeof(data.strings[0]), "%s", text);
  data.shapes[data.shapeCount++] = BWAPIC::Shape(BWAPIC::ShapeType::Text, BWAPI::CoordinateType::Map, x, y, 0, 0,
                                                 data.stringCount++, size, 0, false);
}

void shapes_become_the_draw_list() {
  auto data = std::make_unique<BWAPI::GameData>();
  data->shapes[data->shapeCount++] = BWAPIC::Shape(BWAPIC::ShapeType::Circle, BWAPI::CoordinateType::Mouse, 1, 2,
                                                   0, 0, 12, 0, BWAPI::Colors::Red, true);
  add_text(*data, 5, 6, "\x03" "frame", 2);
  data->shapes[data->shapeCount++] =
      BWAPIC::Shape(BWAPIC::ShapeType::Text, BWAPI::CoordinateType::Screen, 0, 0, 0, 0, 7, 1, 0, false);
  add_text(*data, 0, 0, "x", 4);
  add_text(*data, 7, 8, "\xc7\xd1", 0);

  DrawList draw;
  const BwrDrawList* list = draw.build(data.get());
  CHECK(list != nullptr && list->size == sizeof(BwrDrawList) && list->count == 3);
  if (list == nullptr || list->count != 3) return;
  const BwrShape& circle = list->shapes[0];
  CHECK(circle.kind == BWR_SHAPE_CIRCLE && circle.coordinates == BWR_COORDINATES_MOUSE && circle.solid == 1);
  CHECK(circle.x1 == 1 && circle.y1 == 2 && circle.extra1 == 12);
  CHECK(list->pixels == nullptr && list->pixel_bytes == 0);
  CHECK(list->colors == BWR_COLORS_PALETTE &&circle.color == static_cast<std::uint32_t>(BWAPI::Colors::Red.getID()));
  const std::string text(list->text, list->text_bytes);
  const BwrShape& frame = list->shapes[1];
  CHECK(frame.kind == BWR_SHAPE_TEXT && frame.coordinates == BWR_COORDINATES_MAP && frame.text_size == 2);
  CHECK(text.substr(frame.data_offset, frame.data_len) == "\x03" "frame");
  const BwrShape& name = list->shapes[2];
  const std::string utf8 = text.substr(name.data_offset, name.data_len);
  CHECK(GetACP() != 949 || utf8 == "\xed\x95\x9c");
  CHECK(!utf8.empty());
  CHECK(draw.build(nullptr) == nullptr);
}

void shapes_bwr_draw_would_refuse_are_left_out() {
  auto data = std::make_unique<BWAPI::GameData>();
  data->shapes[data->shapeCount++] = BWAPIC::Shape(BWAPIC::ShapeType::Box, BWAPI::CoordinateType::None, 0, 0, 5, 5, 0, 0, 0, true);
  data->shapes[data->shapeCount++] = BWAPIC::Shape(BWAPIC::ShapeType::None, BWAPI::CoordinateType::Screen, 0, 0, 5, 5, 0, 0, 0, true);
  data->shapes[data->shapeCount++] = BWAPIC::Shape(BWAPIC::ShapeType::Line, BWAPI::CoordinateType::Screen, 1, 2, 3, 4, 0, 0, 0, false);
  DrawList draw;
  const BwrDrawList* list = draw.build(data.get());
  CHECK(list != nullptr && list->count == 1);
  if (list == nullptr || list->count != 1) return;
  CHECK(list->shapes[0].kind == BWR_SHAPE_LINE && list->shapes[0].x2 == 3);
}

}

int main() {
  shapes_become_the_draw_list();
  shapes_bwr_draw_would_refuse_are_left_out();
  return Test::finish();
}
