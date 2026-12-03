/* Vendored C the generated `link: source` directive compiles + links. */
struct lib_opts { int bias; };
int lib_scaled(struct lib_opts o) { return o.bias * 3; }
int lib_apply(int x, int (*fn)(int)) { return fn(x); }
