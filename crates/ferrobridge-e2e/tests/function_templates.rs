//! `tests/fixtures/function_templates`: function template instantiations listed in
//! `[function_templates]`. The shim calls each one through a cast to its exact type.

#![allow(clippy::unwrap_used)]

use ferrobridge_e2e::function_templates::{self as m, PairF};

#[test]
fn an_instantiation_reaches_the_explicit_specialization() -> ferrobridge::Result<()> {
    // `neg<short>` is specialized: -(-32768) does not fit, the specialization saturates.
    assert_eq!(m::neg_i16(i16::MIN)?, i16::MAX);
    assert_eq!(m::neg_i16(5)?, -5);
    // The other instantiation uses the template's pattern.
    assert_eq!(m::neg_f32(1.5)?, -1.5);
    Ok(())
}

#[test]
fn instantiations_with_references_and_several_arguments() -> ferrobridge::Result<()> {
    assert_eq!(m::twice(2.5)?, 5.0);
    assert_eq!(m::convert(2.7)?, 2);
    assert_eq!(m::clamp_f32(5.0, &0.0, &1.0)?, 1.0);
    assert_eq!(m::clamp_f64(-5.0, &0.0, &1.0)?, 0.0);
    assert_eq!(m::square(7)?, 49);
    // `const T` return: the cast keeps the `const` through `std::add_const_t`.
    assert_eq!(m::damp(&3.0, &0.5)?, 1.5);
    Ok(())
}

#[test]
fn an_instantiation_taking_a_class_template_instantiation() -> ferrobridge::Result<()> {
    assert_eq!(m::sum(&PairF { a: 1.5, b: 2.0 })?, 3.5);
    Ok(())
}

#[test]
fn templates_of_one_name_are_told_apart_by_their_type() -> ferrobridge::Result<()> {
    // In C++, `pick<float>(v)` would be ambiguous; each cast names one template.
    assert_eq!(m::pick_f32(1.0)?, 1);
    assert_eq!(m::pick_f32_2(&1.0)?, 2);
    Ok(())
}

#[test]
fn a_throwing_specialization_returns_an_error() {
    // The pattern is `noexcept` for `double`, the specialization for `int` throws.
    assert_eq!(m::checked_f64(-2.0).ok(), Some(-2.0));
    assert_eq!(m::checked_i32(3).ok(), Some(3));
    let error = m::checked_i32(-1).unwrap_err();
    assert!(error.to_string().contains("negative"), "{error}");
    assert!(error.to_string().contains("m::checked<int>"), "{error}");
}

#[test]
fn explicit_instantiations_in_the_library_are_linked() -> ferrobridge::Result<()> {
    // `cube` is only declared in the header; `impl.cc` instantiates it.
    assert_eq!(m::cube_f32(2.0)?, 8.0);
    assert_eq!(m::cube_f64(-3.0)?, -27.0);
    Ok(())
}
