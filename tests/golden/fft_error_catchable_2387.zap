# A catchable error raised from inside the FFT runtime must stay catchable on
# every target — including Windows, where the raise unwinds the stack via a
# table-based SEH walk through the optimized `fft.inc.c` frames (zaplang-io/zap
# #2387). An invalid transform length (`n=0`) reaches the runtime check
# `zap_fft_check_length`, which raises a `ValueError` through `zap_fft_1d`'s
# frame; `except ValueError` must catch it rather than the program crashing with
# a `SIGSEGV` during the unwind. See
# decisions/tooling/2383-windows-fft-unwind-sibling-calls.md.
import fft


def main():
    auto x = array[f64]([1.0, 2.0, 3.0, 4.0])
    try:
        auto f = fft.fft(x, n=0)
        print("no raise (wrong)")
    except ValueError:
        print("caught")
