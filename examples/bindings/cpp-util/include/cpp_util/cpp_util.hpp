#pragma once

#include <cstdint>

namespace cpp_util {

int clamp(int value, int lo, int hi);
std::uint32_t stable_hash(const char* text);

}  // namespace cpp_util
