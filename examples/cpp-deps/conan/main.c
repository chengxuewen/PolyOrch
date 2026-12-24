#include <stdio.h>
#include <zlib.h>

int main(void) {
    printf("conan-zlib-ok %s\n", zlibVersion());
    return 0;
}
