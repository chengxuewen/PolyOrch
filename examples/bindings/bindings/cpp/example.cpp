#include <cstdint>
#include <cstdio>

#include "polyglot_core.hpp"

int main() {
  const std::uint32_t abi = polyglot::abi_version();
  const std::uint32_t score = polyglot::score("polyglot", 150);
  const std::uint32_t empty = polyglot::score("", -5);
  const std::uint32_t null_label = polyglot::score(nullptr, -5);
  const std::uint32_t utf8 = polyglot::score(u8"café", 150);
  if (abi != 1 || score != 2966450979u || empty != 2166136261u ||
      null_label != 2166136261u || utf8 != 2821410989u) {
    std::fprintf(stderr, "cpp_binding: assertion failed\n");
    return 1;
  }
  std::printf("polyglot_core: abi=%u score=%u\n", abi, score);
  return 0;
}
