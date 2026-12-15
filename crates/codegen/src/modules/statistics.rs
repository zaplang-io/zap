//! Native statistics kernel signatures. Numeric lists pass an is_float word
//! flag; selection kernels pass a sort-kind tag and return an index or list.
use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let f = cg.ctx.f64_type();
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    // Single-list `(list, is_float) -> f64`: the means + order statistics.
    for name in [
        "zap_stats_mean",
        "zap_stats_fmean",
        "zap_stats_geometric_mean",
        "zap_stats_harmonic_mean",
        "zap_stats_median",
    ] {
        cg.declare_rt(name, &[p.into(), i.into()], Some(f.into()));
    }
    // Scalar selections return an index, read back with the typed list getter.
    for name in [
        "zap_stats_median_low",
        "zap_stats_median_high",
        "zap_stats_mode",
    ] {
        cg.declare_rt(name, &[p.into(), i.into()], Some(i.into()));
    }
    // `multimode(list, kind) -> list[T]` (ptr).
    cg.declare_rt("zap_stats_multimode", &[p.into(), i.into()], Some(p.into()));
    // `f64_list(list, is_float) -> list[float64]` (ptr): widen a numeric list so
    // the pure-Zap #1827/#1828 helpers take one uniform element type.
    cg.declare_rt("zap_stats_f64_list", &[p.into(), i.into()], Some(p.into()));
    // Spread: `(list, is_float, centre_kind, centre_real, centre_word) -> f64`.
    for name in [
        "zap_stats_variance",
        "zap_stats_pvariance",
        "zap_stats_stdev",
        "zap_stats_pstdev",
    ] {
        cg.declare_rt(
            name,
            &[p.into(), i.into(), i.into(), f.into(), i.into()],
            Some(f.into()),
        );
    }
    // `quantiles(list, is_float, n, method_str) -> list[f64]` (ptr).
    cg.declare_rt(
        "zap_stats_quantiles",
        &[p.into(), i.into(), i.into(), p.into()],
        Some(p.into()),
    );
    // Two-list relationships: `(x, fx, y, fy) -> f64`.
    for name in ["zap_stats_covariance", "zap_stats_correlation"] {
        cg.declare_rt(
            name,
            &[p.into(), i.into(), p.into(), i.into()],
            Some(f.into()),
        );
    }
    // `linear_regression` slope / intercept: `(x, fx, y, fy, proportional) -> f64`.
    for name in ["zap_stats_linreg_slope", "zap_stats_linreg_intercept"] {
        cg.declare_rt(
            name,
            &[p.into(), i.into(), p.into(), i.into(), i.into()],
            Some(f.into()),
        );
    }
}
