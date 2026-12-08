//! `random` module — runtime-symbol declarations (ticket #98, D-0056; NumPy
//! `Generator` #930/#931, D-0189).
//!
//! Python-style calls take a generator handle, with null selecting the module
//! generator. See runtime/random_python.inc.c for the xoshiro256** and OS paths.
//! NumPy-style calls take a separate PCG64 Generator and supply either a scalar
//! result or an array fill (runtime/accel/random.inc.c).

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let f = cg.ctx.f64_type();
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());

    // Python-style operations use a null handle for the module generator.
    cg.declare_rt("zap_random_new", &[i.into()], Some(p.into()));
    for symbol in ["zap_random_seed", "zap_random_seed_u64"] {
        cg.declare_rt(symbol, &[p.into(), i.into()], None);
    }
    cg.declare_rt("zap_random_seed_f64", &[p.into(), f.into()], None);
    cg.declare_rt("zap_random_seed_entropy", &[p.into()], None);
    cg.declare_rt("zap_random_seed_bigint", &[p.into(), p.into()], None);
    cg.declare_rt("zap_random_seed_buffer", &[p.into(), p.into()], None);
    cg.declare_rt("zap_random_getstate", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_random_setstate", &[p.into(), p.into()], None);
    cg.declare_rt("zap_random_f64", &[p.into()], Some(f.into()));
    cg.declare_rt(
        "zap_random_uniform",
        &[p.into(), f.into(), f.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_randint",
        &[p.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_random_index", &[p.into(), i.into()], Some(i.into()));
    cg.declare_rt("zap_random_shuffle", &[p.into(), p.into()], None);

    cg.declare_rt(
        "zap_random_randrange",
        &[p.into(), i.into(), i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_random_getrandbits",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_random_randbytes",
        &[p.into(), i.into()],
        Some(p.into()),
    );

    cg.declare_rt(
        "zap_random_sample_indices",
        &[p.into(), i.into(), i.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_random_choices_indices",
        &[p.into(), i.into(), i.into(), p.into(), i.into(), i.into()],
        Some(p.into()),
    );

    cg.declare_rt(
        "zap_random_triangular",
        &[p.into(), f.into(), f.into(), f.into(), i.into()],
        Some(f.into()),
    );
    for method in [
        "normalvariate",
        "lognormvariate",
        "gammavariate",
        "betavariate",
        "weibullvariate",
        "vonmisesvariate",
    ] {
        cg.declare_rt(
            &format!("zap_random_{method}"),
            &[p.into(), f.into(), f.into()],
            Some(f.into()),
        );
    }
    for method in ["expovariate", "paretovariate"] {
        cg.declare_rt(
            &format!("zap_random_{method}"),
            &[p.into(), f.into()],
            Some(f.into()),
        );
    }
    cg.declare_rt(
        "zap_random_binomialvariate",
        &[p.into(), i.into(), f.into()],
        Some(i.into()),
    );

    // --- NumPy PCG64 Generator (D-0189) ---
    // Construct a generator handle (opaque GC pointer).
    cg.declare_rt("zap_random_default_rng", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_random_default_rng_entropy", &[], Some(p.into()));

    // Scalar draws: (generator, params...) -> scalar.
    cg.declare_rt("zap_random_gen_random", &[p.into()], Some(f.into()));
    cg.declare_rt(
        "zap_random_gen_uniform",
        &[p.into(), f.into(), f.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_integers",
        &[p.into(), i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_random_gen_standard_normal",
        &[p.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_normal",
        &[p.into(), f.into(), f.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_standard_exponential",
        &[p.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_exponential",
        &[p.into(), f.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_standard_gamma",
        &[p.into(), f.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_gamma",
        &[p.into(), f.into(), f.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_beta",
        &[p.into(), f.into(), f.into()],
        Some(f.into()),
    );
    cg.declare_rt(
        "zap_random_gen_poisson",
        &[p.into(), f.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_random_gen_binomial",
        &[p.into(), i.into(), f.into()],
        Some(i.into()),
    );

    // Array fills: (generator, result_array, params...) -> void. The array is
    // pre-allocated and shaped by codegen; the fill writes `count` draws.
    cg.declare_rt("zap_random_gen_random_fill", &[p.into(), p.into()], None);
    cg.declare_rt(
        "zap_random_gen_uniform_fill",
        &[p.into(), p.into(), f.into(), f.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_integers_fill",
        &[p.into(), p.into(), i.into(), i.into(), i.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_standard_normal_fill",
        &[p.into(), p.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_normal_fill",
        &[p.into(), p.into(), f.into(), f.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_standard_exponential_fill",
        &[p.into(), p.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_exponential_fill",
        &[p.into(), p.into(), f.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_standard_gamma_fill",
        &[p.into(), p.into(), f.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_gamma_fill",
        &[p.into(), p.into(), f.into(), f.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_beta_fill",
        &[p.into(), p.into(), f.into(), f.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_poisson_fill",
        &[p.into(), p.into(), f.into()],
        None,
    );
    cg.declare_rt(
        "zap_random_gen_binomial_fill",
        &[p.into(), p.into(), i.into(), f.into()],
        None,
    );

    // Sampling: choice (fill an i64 index array), shuffle (in place),
    // permutation (int -> shuffled arange / array -> shuffled copy).
    cg.declare_rt(
        "zap_random_gen_choice_fill",
        &[p.into(), p.into(), i.into(), i.into(), p.into(), i.into()],
        None,
    );
    cg.declare_rt("zap_random_gen_shuffle", &[p.into(), p.into()], None);
    cg.declare_rt(
        "zap_random_gen_permutation_n",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_random_gen_permutation",
        &[p.into(), p.into()],
        Some(p.into()),
    );
}
