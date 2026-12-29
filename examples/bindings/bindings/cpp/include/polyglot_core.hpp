#pragma once

#include <cstdint>

#include "polyglot_core.h"

namespace polyglot {

inline std::uint32_t abi_version() noexcept {
  return polyglot_core_abi_version();
}

inline std::uint32_t score(const char* label, std::int32_t raw) noexcept {
  return polyglot_core_score(label, raw);
}

}  // namespace polyglot
