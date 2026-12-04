# FFI-7a (#2322): a `pkg_config` probe for a module that pkg-config cannot
# resolve fails the build, naming the module. The name is validated as a bare
# token in the module linker (ZAP5165) first; here the token is valid but the
# module does not exist, so the failure surfaces from the build-time probe.
link:
    pkg_config "zlib_nonexistent_xyz"

def main():
    print(1)
