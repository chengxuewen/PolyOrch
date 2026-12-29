#include <inttypes.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

#include "polyglot_core.h"

int main(void) {
  const uint32_t abi = polyglot_core_abi_version();
  const uint32_t score = polyglot_core_score("polyglot", 150);
  const uint32_t empty = polyglot_core_score("", -5);
  const uint32_t null_label = polyglot_core_score(NULL, -5);
  const uint32_t utf8 = polyglot_core_score("caf\xc3\xa9", 150);
  if (abi != 1 || score != 2966450979u || empty != 2166136261u ||
      null_label != 2166136261u || utf8 != 2821410989u) {
    fprintf(stderr, "c_binding: assertion failed\n");
    return 1;
  }
  printf("polyglot_core: abi=%" PRIu32 " score=%" PRIu32 "\n", abi, score);
  return 0;
}
