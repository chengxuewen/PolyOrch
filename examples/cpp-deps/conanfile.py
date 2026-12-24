from conan import ConanFile


class CppDepsExample(ConanFile):
    name = "cpp-deps-example"
    version = "1.0.0"
    settings = "os", "arch", "compiler", "build_type"
    requires = "zlib/1.3.1"
    generators = "CMakeToolchain", "CMakeDeps"
