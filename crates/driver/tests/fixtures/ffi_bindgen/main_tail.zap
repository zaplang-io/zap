
def main():
    # calc_add(2,3)=5 ; calc_sum_pair({4,6})=10 ; CALC_BIAS=10 -> 5 + 10 + 10 = 25
    auto p = calc_pair(4, 6)
    print(calc_add(2, 3) + calc_sum_pair(p) + CALC_BIAS)
