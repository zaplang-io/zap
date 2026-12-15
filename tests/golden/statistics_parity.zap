import math
import statistics


def supplied_centres():
    auto floats = [1.0, 2.0, 3.0]
    auto ints = [1, 2, 3]
    assert statistics.variance(floats, xbar=0.0) == 7.0
    assert statistics.stdev(floats, xbar=0.0) == math.sqrt(7.0)
    assert statistics.pvariance(floats, mu=0.0) == 14.0 / 3.0
    assert math.isclose(statistics.pstdev(floats, mu=0.0), math.sqrt(14.0 / 3.0))
    assert statistics.variance(ints, 0) == 7.0
    assert statistics.stdev(ints, 0) == math.sqrt(7.0)
    assert statistics.pvariance(ints, 0) == 14.0 / 3.0
    assert math.isclose(statistics.pstdev(ints, 0), math.sqrt(14.0 / 3.0))
    assert statistics.variance(floats, 2.0) == statistics.variance(floats)
    assert statistics.stdev(ints, 2) == statistics.stdev(ints)
    assert statistics.pvariance(floats, 2.0) == statistics.pvariance(floats)
    assert statistics.pstdev(ints, 2) == statistics.pstdev(ints)
    assert statistics.pvariance([5], 0.0) == 25.0
    assert statistics.pstdev([5.0], -1.0) == 6.0
    try:
        print(statistics.variance([5], 0.0))
        assert False
    except ValueError:
        pass
    try:
        print(statistics.stdev([5.0], 0.0))
        assert False
    except ValueError:
        pass


def optional_centres(Optional[float64] centre, float64 expected):
    assert statistics.variance([1, 2, 3], xbar=centre) == expected


def mode_counts():
    list[int] increasing = []
    for i in range(80000):
        increasing.append(i)
    assert statistics.mode(increasing) == 0
    auto modes = statistics.multimode(increasing)
    assert len(modes) == 80000
    assert modes[0] == 0
    assert modes[-1] == 79999
    assert statistics.mode([9, 3, 3, 9]) == 9
    assert statistics.multimode([9, 3, 3, 9, 4]) == [9, 3]
    assert statistics.multimode([-0.0, 2.0, 0.0]) == [0.0]


def iterable_data():
    assert statistics.mean(data=(1, 2, 3)) == 2.0
    assert statistics.mean(xs={1, 2, 3}) == 2.0
    assert statistics.mean(data=range(1, 10, 2)) == 5.0
    auto xs = [1.0, 2.0, 3.0]
    assert statistics.fmean(x * 2.0 for x in xs) == 4.0
    auto iterator = iter([4, 5, 6])
    assert next(iterator) == 4
    assert statistics.mean(iterator) == 5.5
    assert statistics.mean([True, False, True]) == 2.0 / 3.0
    assert statistics.covariance(x=(1, 2, 3), y=range(2, 8, 2)) == 2.0
    try:
        print(statistics.mean(iter(range(0))))
        assert False
    except ValueError:
        pass


def selection_types():
    auto ids = [1700000000000000001, 1700000000000000002, 1700000000000000002, 7, 7, 7]
    int64 most = statistics.mode(ids)
    assert most == 7
    list[int64] tied = statistics.multimode((1700000000000000001, 1700000000000000002))
    assert tied == [1700000000000000001, 1700000000000000002]
    int64 low = statistics.median_low([1700000000000000002, 1700000000000000001])
    assert low == 1700000000000000001
    assert statistics.median_high(ids) == 1700000000000000001
    str word = statistics.mode(["red", "blue", "r" + "ed"])
    assert word == "red"
    assert statistics.median_low(["é", "b", "a", "c"]) == "b"
    assert statistics.median_high(["é", "b", "a", "c"]) == "c"
    assert statistics.median_low(("c", "a", "b")) == "b"
    assert statistics.multimode(["b", "a", "b", "a", "c"]) == ["b", "a"]
    assert statistics.multimode("aabbbbccddddeeffffgg") == list("bdf")
    assert statistics.mode([False, True, True])
    assert not statistics.median_low([True, False])
    assert statistics.median_high([True, False])
    assert statistics.mode([b"b", b"a", b"b"]) == b"b"
    assert statistics.median_low([b"b", b"a"]) == b"a"
    assert statistics.median_high([b"b", b"a"]) == b"b"
    list[str] empty = []
    assert len(statistics.multimode(empty)) == 0


def statistics_errors_and_edges():
    list[float64] empty = []
    assert statistics.quantiles([5.0]) == [5.0, 5.0, 5.0]
    assert statistics.quantiles([5], method="inclusive", n=2) == [5.0]
    assert len(statistics.quantiles([5], n=1)) == 0
    assert statistics.harmonic_mean([0.0, 1.0]) == 0.0
    assert statistics.geometric_mean([0.0, 1.0]) == 0.0
    assert math.isnan(statistics.harmonic_mean([math.nan, 1.0]))
    assert math.isnan(statistics.geometric_mean([math.nan, 1.0]))
    assert math.isnan(statistics.mode([math.nan, 1.0]))
    auto most = statistics.multimode([1.0, math.nan, math.nan])
    assert len(most) == 3
    assert most[0] == 1.0
    assert math.isnan(most[1])
    assert math.isnan(most[2])
    try:
        print(statistics.mean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.fmean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.geometric_mean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.harmonic_mean(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.median(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.median_low(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.median_high(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.mode(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.variance([1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.stdev([1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.pvariance(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.pstdev(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.quantiles(empty))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.quantiles([1, 2], n=0))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.quantiles([1, 2], method="invalid"))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.covariance([1], [1, 2]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.correlation([1, 1], [1, 2]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.linear_regression([1, 1], [1, 2]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.geometric_mean([0, -1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        print(statistics.harmonic_mean([0, -1]))
        assert False
    except statistics.StatisticsError:
        pass
    try:
        raise statistics.StatisticsError("test")
    except StatisticsError:
        pass
    try:
        raise StatisticsError("test")
    except ValueError:
        pass


def extreme_values():
    assert statistics.mean([math.inf, 1.0]) == math.inf
    assert statistics.mean([-math.inf, 1.0]) == -math.inf
    assert math.isnan(statistics.mean([math.inf, -math.inf]))
    assert math.isnan(statistics.mean([math.nan, 5.0]))
    assert statistics.mean([1e308, 1e308]) == 1e308
    assert statistics.mean([1e308, 3.0, -1e308]) == 1.0
    assert statistics.geometric_mean([math.inf, 1.0]) == math.inf
    assert math.isnan(statistics.geometric_mean([0.0, math.inf]))
    assert statistics.harmonic_mean([1e-320, 1.0]) == 0.0
    assert statistics.harmonic_mean([1e-320]) == 1e-320
    assert statistics.harmonic_mean([math.inf, 1.0]) == 2.0
    assert statistics.variance([math.inf, 1.0]) == math.inf
    assert statistics.pvariance([-math.inf, 1.0]) == -math.inf
    assert math.isnan(statistics.stdev([math.nan, 1.0]))
    assert statistics.pstdev([-math.inf, 1.0]) == math.inf
    assert statistics.stdev([1e200, -1e200]) == 1.414213562373095e200
    assert statistics.pstdev([1e200, -1e200]) == 1e200
    assert statistics.stdev([1e-200, 2e-200]) == 7.071067811865475e-201
    assert statistics.pstdev([1e-200, 2e-200]) == 5e-201
    assert math.isclose(statistics.correlation([1e100, 2e100, 3e100], [1e100, 2e100, 3e100]), 1.0)
    assert math.isclose(statistics.correlation([1e-100, 2e-100, 3e-100], [3e-100, 2e-100, 1e-100]), -1.0)
    try:
        print(statistics.variance([1e200, -1e200]))
        assert False
    except OverflowError:
        pass
    try:
        print(statistics.pvariance([1e200, -1e200]))
        assert False
    except OverflowError:
        pass


def main():
    supplied_centres()
    extreme_values()
    mode_counts()
    selection_types()
    statistics_errors_and_edges()
    iterable_data()
    optional_centres(None, 1.0)
    optional_centres(Optional.Some(0.0), 7.0)
    assert statistics.pvariance([1, 1], mu=None) == 0.0
    assert statistics.stdev([1, 2, 3], None) == 1.0
    assert statistics.pstdev([1, 1], None) == 0.0
    print("statistics parity ok")
