// The server and the loaders open the objects BWAPIClient's Client::connect names, which the other tests cannot open.
// argv: BWAPIClient's Client.cpp.

#include "bwapi44_check.h"
#include "../loader/common/bwapi_object_names.h"

#include <fstream>
#include <sstream>
#include <string>

namespace {

std::string as_literal(const std::string& text) {
  std::string literal = "\"";
  for (const char c : text) {
    if (c == '\\') literal += '\\';
    literal += c;
  }
  return literal + '"';
}

}  // namespace

int main(int argc, char** argv) {
  if (argc != 2) {
    std::cerr << "usage: bwapi44_object_names_test <Client.cpp>\n";
    return 2;
  }
  std::ifstream in(argv[1]);
  std::stringstream text;
  text << in.rdbuf();
  const std::string client = text.str();
  CHECK(!client.empty());
  for (const char* name : {BWRAPI_GAME_TABLE_NAME, BWRAPI_GAME_DATA_NAME_PREFIX, BWRAPI_PIPE_NAME_PREFIX})
    if (client.find(as_literal(name)) == std::string::npos) {
      std::cerr << name << " is not a name Client::connect opens\n";
      CHECK(false);
    }
  return BWRAPI::Bwapi44::Test::finish();
}
