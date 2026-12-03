/* An "included" header: `lib.h` pulls `struct lib_opts` from here. `zap bindgen`
 * binds the transitive record dependency even though it lives in this file, not
 * the main header (FFI-10e / #2277). */
struct lib_opts {
    int bias;
};
