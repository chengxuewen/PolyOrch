import os
import shutil
from conan import ConanFile
from conan.tools.cmake import CMakeToolchain


class DependenciesExample(ConanFile):
    name = "dependencies-example"
    version = "1.0.0"
    settings = "os", "arch", "compiler", "build_type"
    requires = "zlib/1.3.1"

    def generate(self):
        tc = CMakeToolchain(self)
        # PolyOrch supplies CMAKE_PREFIX_PATH/CMAKE_TOOLCHAIN_FILE from the verified
        # provider prefix; avoid absolute package-folder paths in exported metadata.
        tc.blocks.remove("find_paths")
        tc.generate()
        presets = os.path.join(self.generators_folder, "CMakePresets.json")
        if os.path.isfile(presets):
            os.remove(presets)
        zlib_pkg = self.dependencies["zlib"].package_folder
        out = self.generators_folder
        for sub in ("include", "lib"):
            src = os.path.join(zlib_pkg, sub)
            if os.path.isdir(src):
                shutil.copytree(src, os.path.join(out, sub), dirs_exist_ok=True)
