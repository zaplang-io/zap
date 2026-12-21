# libyaml

Zap embeds the C event parser from libyaml 0.2.5, upstream commit
`2c891fc7a770e8ba2fec34fc6b545c672beb37e6`. See [the release](https://github.com/yaml/libyaml/tree/0.2.5)
and [the MIT license](License).

The copied files are `include/yaml.h` and `src/{api,reader,scanner,parser}.c`
plus `src/yaml_private.h`. The private header uses a relative include and an
include guard for the amalgamated build. Trailing whitespace is normalized.
`scanner.c` has one change, marked `Zap:`, that joins a JSON surrogate pair
(`"\ud83d\ude00"`) into one character. The Zap-owned `zap_libyaml.h` supplies
the release version macros and namespaces the linked C functions.
