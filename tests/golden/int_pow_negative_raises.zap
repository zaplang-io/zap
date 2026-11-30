# Golden (#2177, epic #374/B2): the residual divergence after #2177. A
# *statically-constant* negative exponent now promotes `int ** int` to a float
# (`2 ** -1 == 0.5`, matching CPython — see tests/diff/int_pow_neg_exponent.zap),
# but a *runtime*-valued negative exponent cannot change the static result type
# (`int` is a wrapping int64, D-0019), so it stays integer and raises a catchable
# ValueError instead. This pins that runtime path: `e` is a variable, so `2 ** e`
# keeps the integer `zap_ipow` helper and the negative value raises at runtime.
# Promote the base to a float (`2.0 ** e`) for a real negative power. See
# decisions/lang/2177-int-pow-negative-exponent.md.
def main():
    int64 e = -1
    try:
        print(2 ** e)
    except ValueError as ex:
        print("caught")
