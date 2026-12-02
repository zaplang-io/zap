/* The vendored C that the generated `link: source` directive compiles+links. */
struct calc_pair { int a; int b; };
int calc_add(int a, int b) { return a + b; }
int calc_sum_pair(struct calc_pair p) { return p.a + p.b; }
