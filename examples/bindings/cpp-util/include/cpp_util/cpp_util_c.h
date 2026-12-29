#ifndef CPP_UTIL_C_H
#define CPP_UTIL_C_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

int cpp_util_clamp(int value, int lo, int hi);
uint32_t cpp_util_stable_hash(const char* text);

#ifdef __cplusplus
}
#endif

#endif
