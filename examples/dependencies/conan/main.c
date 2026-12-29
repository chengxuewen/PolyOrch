#include <stdio.h>
#include <zlib.h>

#include "conan_smoke.h"

int main(void) {
    int version_ok = conan_smoke_version() == 1;
    printf("conan-zlib-ok %s\n", zlibVersion());
    return version_ok ? 0 : 1;
}
