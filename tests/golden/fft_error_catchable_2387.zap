# A runtime error from inside the FFT module stays catchable: an invalid
# transform length (`n=0`) reaches the runtime check `zap_fft_check_length`,
# which raises a `ValueError` that unwinds through `zap_fft_1d`'s frame and must
# be caught by `except ValueError`. (This was first written for #2387, which
# hypothesized a Windows SEH-unwind crash on the shipping `__cxa_throw` path; a
# diagnostic disproved that — shipping unwinds those frames cleanly — so this
# remains as a plain cross-platform catchable-error correctness check.)
import fft


def main():
    auto x = array[f64]([1.0, 2.0, 3.0, 4.0])
    try:
        auto f = fft.fft(x, n=0)
        print("no raise (wrong)")
    except ValueError:
        print("caught")
