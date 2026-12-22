from conan import ConanFile


class AcmeConan(ConanFile):
    name = "acme-cpp"
    version = "1.0.0"
    requires = "zlib/1.3.1"
