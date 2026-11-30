//! `tests/fixtures/implicit_constructors`: classes without a declared constructor are created with
//! `new` when C++ can create them without arguments.

use ferrobridge_e2e::implicit_constructors::{LastF64, Mean, Named, Zeroed};

#[test]
fn a_class_with_member_initializers() -> ferrobridge::Result<()> {
    let mut mean = Mean::new()?;
    mean.add(1.0)?;
    mean.add(2.0)?;
    assert_eq!(mean.mean()?, 1.5);
    Ok(())
}

#[test]
fn members_without_an_initializer_are_zero() -> ferrobridge::Result<()> {
    assert_eq!(Zeroed::new()?.value(), 0);
    Ok(())
}

#[test]
fn a_string_member() -> ferrobridge::Result<()> {
    assert_eq!(Named::new()?.name()?, "unnamed");
    Ok(())
}

#[test]
fn an_instantiated_class_template() -> ferrobridge::Result<()> {
    let mut last = LastF64::new()?;
    assert_eq!(last.get()?, 0.0);
    last.set(&4.5)?;
    assert_eq!(last.get()?, 4.5);
    Ok(())
}
