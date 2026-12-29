#include <fmt/core.h>

#include "vcpkg_smoke.h"

int main() {
    fmt::print("vcpkg-fmt-ok {}\n", vcpkg_smoke_version());
    return 0;
}
