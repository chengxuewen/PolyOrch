#include "cpp_util/cpp_util.hpp"

namespace cpp_util {

int clamp(int value, int lo, int hi) {
  if (value < lo) {
    return lo;
  }
  if (value > hi) {
    return hi;
  }
  return value;
}

std::uint32_t stable_hash(const char* text) {
  std::uint32_t hash = 2166136261u;
  if (text == nullptr) {
    return hash;
  }
  const unsigned char* cursor = reinterpret_cast<const unsigned char*>(text);
  while (*cursor != 0) {
    hash ^= static_cast<std::uint32_t>(*cursor);
    hash *= 16777619u;
    ++cursor;
  }
  return hash;
}

}  // namespace cpp_util
