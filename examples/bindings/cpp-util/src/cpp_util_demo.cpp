#include <cstdio>

#include "cpp_util/cpp_util.hpp"
#include "cpp_util/cpp_util_c.h"

int main() {
  const std::uint32_t hash = cpp_util::stable_hash("polyglot");
  if (cpp_util::clamp(150, 0, 100) != 100) {
    return 1;
  }
  if (cpp_util_clamp(-5, 0, 100) != 0) {
    return 1;
  }
  if (cpp_util_stable_hash("polyglot") != hash || hash != 2966450879u) {
    return 1;
  }
  std::printf("cpp_util_demo: ok hash=%u\n", hash);
  return 0;
}
