#pragma once

#include <windows.h>

#include <algorithm>
#include <cstdlib>
#include <initializer_list>
#include <iostream>
#include <string>
#include <vector>

#include "module_check.h"
#include "text.h"

namespace Bwapi44Loader {

struct Options {
  std::vector<std::string> modules;
  DWORD pid = 0;
  bool check_only = false;
};

[[noreturn]] inline void usage(const char* program, const char* modules, const std::string& problem) {
  std::ostream& out = problem.empty() ? std::cout : std::cerr;
  if (!problem.empty()) out << "bwrapi-loader error " << kExitUsage << ": " << problem << "\n";
  out << "usage: " << program << " " << modules << " [--pid <game process id>] [--check]\n"
      << "  --pid <id>  connect to the BWAPI server of that StarCraft process only\n"
      << "  --check     look at the module files (bit width, exports, the DLLs they need), print the result and exit\n"
      << "exit codes: 0 done or game exited, 2 usage,\n"
      << "            11 module file not found, 12 not a 32-bit DLL (the module or a DLL it needs),\n"
      << "            13 required exports missing, 14 a DLL the module needs is missing, 15 module failed to load,\n"
      << "            16 no BWAPI server to connect to, 17 server and client versions differ, or the server is of another release\n";
  std::exit(problem.empty() ? 0 : kExitUsage);
}

// The command line as UTF-8 arguments, whatever the system code page, in the shape of main's argc and argv.
class Arguments {
 public:
  Arguments() {
    int count = 0;
    LPWSTR* wide = CommandLineToArgvW(GetCommandLineW(), &count);
    for (int index = 0; wide != nullptr && index < count; ++index) values_.push_back(BWRAPI::Bwapi44Text::utf8_from_wide(wide[index]));
    LocalFree(wide);
    for (const std::string& value : values_) pointers_.push_back(value.c_str());
  }
  int count() const { return static_cast<int>(pointers_.size()); }
  const char* const* values() const { return pointers_.data(); }

 private:
  std::vector<std::string> values_;
  std::vector<const char*> pointers_;
};

// `counts` are the numbers of module paths the program takes.
inline Options parse_options(int argc, const char* const* argv, std::initializer_list<size_t> counts, const char* modules) {
  Options options;
  for (int index = 1; index < argc; ++index) {
    const std::string argument = argv[index];
    if (argument == "--help" || argument == "-h" || argument == "/?") {
      usage(argv[0], modules, std::string());
    } else if (argument == "--check") {
      options.check_only = true;
    } else if (argument == "--pid") {
      char* end = nullptr;
      const unsigned long value = index + 1 < argc ? std::strtoul(argv[index + 1], &end, 10) : 0;
      if (index + 1 >= argc || end == argv[index + 1] || *end != '\0' || value == 0) {
        usage(argv[0], modules, "--pid needs a process id (a positive number)");
      }
      options.pid = static_cast<DWORD>(value);
      ++index;
    } else if (argument.compare(0, 2, "--") == 0) {
      usage(argv[0], modules, "unknown option " + argument);
    } else {
      options.modules.push_back(argument);
    }
  }
  const bool count_ok = std::find(counts.begin(), counts.end(), options.modules.size()) != counts.end();
  if (!count_ok) usage(argv[0], modules, "expected " + std::string(modules));
  if (options.check_only && options.modules.empty()) usage(argv[0], modules, "--check needs the module path");
  return options;
}

}  // namespace Bwapi44Loader
