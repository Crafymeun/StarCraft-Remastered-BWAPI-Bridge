// Text a BWAPI client sees is in the system code page, as the official server writes it; text.h converts it from and to the
// UTF-8 of the C ABI. The exact bytes are checked where the system code page is 949, the properties in any.

#include "bwapi44_check.h"
#include "../loader/common/text.h"

#include <string>

using namespace BWRAPI::Bwapi44Text;

namespace {

constexpr char kHan[] = "\xc7\xd1";
constexpr char kGa[] = "\xb0\xa1";

bool korean() { return GetACP() == 949; }

void conversions_keep_what_the_code_page_has_and_mark_what_it_lacks() {
  CHECK(ansi_from_utf8("Zerg 12") == "Zerg 12");
  CHECK(ansi_from_utf8("").empty());
  CHECK(utf8_from_ansi("", 0).empty());
  CHECK(ansi_from_utf8("a\xf0\x9f\x98\x80z") == (GetACP() == CP_UTF8 ? "a\xf0\x9f\x98\x80z" : "a?z"));
  if (!korean()) return;
  CHECK(ansi_from_utf8("\xed\x95\x9c\xea\xb0\x80") == std::string(kHan) + kGa);
  const std::string ansi = std::string("x") + kHan + kGa;
  CHECK(utf8_from_ansi(ansi.data(), ansi.size()) == "x\xed\x95\x9c\xea\xb0\x80");
}

void a_cut_never_leaves_half_a_character() {
  const std::string text = std::string("a") + kHan + kHan + kHan;
  for (std::size_t capacity = 0; capacity <= text.size() + 2; ++capacity) {
    const std::size_t cut = ansi_prefix_length(text.data(), text.size(), capacity);
    CHECK(cut <= capacity && cut <= text.size());
    std::wstring wide;
    CHECK(cut == 0 || to_wide(CP_ACP, MB_ERR_INVALID_CHARS, text.data(), cut, wide));
  }
  if (!korean()) return;
  CHECK(ansi_prefix_length(text.data(), text.size(), 100) == 7);
  CHECK(ansi_prefix_length(text.data(), text.size(), 7) == 7);
  CHECK(ansi_prefix_length(text.data(), text.size(), 4) == 3);
  CHECK(ansi_prefix_length(text.data(), text.size(), 3) == 3);
  CHECK(ansi_prefix_length(text.data(), text.size(), 2) == 1);
  CHECK(ansi_prefix_length(text.data(), text.size(), 0) == 0);
  CHECK(ansi_prefix_length("abcdef", 6, 3) == 3);
}

void text_for_the_game_is_read_as_the_game_reads_it_whatever_the_system_code_page() {
  const std::string han = std::string(kHan) + kGa;
  CHECK(utf8_from_game_text(han.data(), han.size(), 100) == "\xed\x95\x9c\xea\xb0\x80");
  CHECK(utf8_from_game_text(han.data(), han.size(), 3) == "\xed\x95\x9c");
  CHECK(utf8_from_game_text("\xed\x95\x9c" "a", 4, 100) == "\xed\x95\x9c" "a");
  CHECK(utf8_from_game_text("a\xed\x95\x9c", 4, 3) == "a");
  CHECK(utf8_from_game_text("caf\xe9", 4, 100) == "caf\xc3\xa9");
  CHECK(utf8_from_game_text("\x07" "ab", 3, 2) == "\x07" "a");
  CHECK(utf8_from_game_text("", 0, 10).empty());
}

void a_field_holds_the_text_cut_and_ended() {
  char field[5];
  std::fill(std::begin(field), std::end(field), 'z');
  copy_ansi(field, sizeof(field), "a\xed\x95\x9c\xed\x95\x9c");
  if (korean()) CHECK(std::string(field) == std::string("a") + kHan);
  CHECK(field[4] == '\0' || field[std::strlen(field)] == '\0');
  char empty[3] = {'z', 'z', 'z'};
  copy_ansi(empty, sizeof(empty), "");
  CHECK(empty[0] == '\0');
  char ascii[4];
  std::fill(std::begin(ascii), std::end(ascii), 'z');
  copy_ansi(ascii, sizeof(ascii), std::string_view("abcdef", 6));
  CHECK(std::string(ascii) == "abc");
  std::fill(std::begin(ascii), std::end(ascii), 'z');
  copy_ansi(ascii, sizeof(ascii), std::string_view("ab", 2));
  CHECK(std::string(ascii) == "ab");
}

}  // namespace

int main() {
  conversions_keep_what_the_code_page_has_and_mark_what_it_lacks();
  a_cut_never_leaves_half_a_character();
  text_for_the_game_is_read_as_the_game_reads_it_whatever_the_system_code_page();
  a_field_holds_the_text_cut_and_ended();
  return BWRAPI::Bwapi44::Test::finish();
}
