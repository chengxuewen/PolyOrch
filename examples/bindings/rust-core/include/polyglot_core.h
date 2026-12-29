#ifndef POLYGLOT_CORE_H
#define POLYGLOT_CORE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ABI version is 1. NULL label is treated as the empty label. raw is any
 * int32_t and the core clamps it to 0..100. Labels are NUL-terminated UTF-8. */
uint32_t polyglot_core_abi_version(void);
uint32_t polyglot_core_score(const char* label, int32_t raw);

#ifdef __cplusplus
}
#endif

#endif
