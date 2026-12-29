#include "cpp_util/cpp_util_c.h"

#include "cpp_util/cpp_util.hpp"

extern "C" int cpp_util_clamp(int value, int lo, int hi) {
  return cpp_util::clamp(value, lo, hi);
}

extern "C" uint32_t cpp_util_stable_hash(const char* text) {
  return cpp_util::stable_hash(text);
}
