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
    assert statistics.mode(increasing) == 0.0
    auto modes = statistics.multimode(increasing)
    assert len(modes) == 80000
    assert modes[0] == 0.0
    assert modes[-1] == 79999.0
    assert statistics.mode([9, 3, 3, 9]) == 9.0
    assert statistics.multimode([9, 3, 3, 9, 4]) == [9.0, 3.0]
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


def main():
    supplied_centres()
    mode_counts()
    iterable_data()
    optional_centres(None, 1.0)
    optional_centres(Optional.Some(0.0), 7.0)
    assert statistics.pvariance([1, 1], mu=None) == 0.0
    assert statistics.stdev([1, 2, 3], None) == 1.0
    assert statistics.pstdev([1, 1], None) == 0.0
    print("statistics parity ok")
