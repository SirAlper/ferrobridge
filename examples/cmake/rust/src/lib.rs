//! Calls the C++ library `geometry` through the bridge generated during the CMake build.

#[allow(unsafe_code)] // the generated cxx layer
pub mod geometry {
    ferrobridge::include_external_bridge!("geometry");
}

use geometry::Polygon;

fn run() -> ferrobridge::Result<()> {
    println!("api version: {}", geometry::API_VERSION);
    println!("max sides: {}", geometry::MAX_SIDES);
    println!("meters per unit: {}", geometry::METERS_PER_UNIT);
    println!("tolerance percent: {}", geometry::TOLERANCE_PERCENT);

    let hexagon = Polygon::new(6, 2.0)?;
    println!("{}: {} m", hexagon.name()?, hexagon.perimeter()?);
    println!("total: {}", geometry::total_length(&[1.0, 2.0, 3.5])?);

    // The C++ constructor throws; Rust gets an `Err`.
    match Polygon::new(2, 1.0) {
        Ok(_) => println!("a polygon with 2 sides was accepted"),
        Err(error) => println!("error: {error}"),
    }
    Ok(())
}

/// The C++ `main` calls this. Calls from C++ into Rust are outside ferrobridge (see Zngur); one
/// exported function is all this sample needs, and it is the only `unsafe` written by hand.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sample_run() -> i32 {
    match run() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}
