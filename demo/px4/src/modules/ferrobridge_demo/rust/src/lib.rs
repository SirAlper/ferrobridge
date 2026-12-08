//! PX4's `geo` and `mathlib`, called from Rust through one bridge generated during PX4's build.
//!
//! The expected values are computed in Rust, so `check` compares two implementations.

#[allow(unsafe_code, clippy::too_many_arguments)] // the generated cxx layer
pub mod px4 {
    ferrobridge::include_external_bridge!("px4");
}

use std::f32::consts::FRAC_PI_4;
use std::f64::consts::{FRAC_PI_2, PI};
use std::panic::catch_unwind;

use px4::{
    AlphaFilterf, Dcmf, FilteredDerivativef, LowPassFilter2pf, MapProjection, NotchFilterf,
    Quaternionf, WelfordMeanf, crosstrack_error_s,
};

/// Zurich, the home position of PX4's simulation.
const HOME: (f64, f64) = (47.397_742, 8.545_594);

/// A value computed by PX4 and what Rust expects.
struct Check {
    name: &'static str,
    px4: f64,
    expected: f64,
    tolerance: f64,
}

impl Check {
    fn new(name: &'static str, px4: impl Into<f64>, expected: f64, tolerance: f64) -> Self {
        Self {
            name,
            px4: px4.into(),
            expected,
            tolerance,
        }
    }

    fn passes(&self) -> bool {
        (self.px4 - self.expected).abs() <= self.tolerance
    }
}

/// `geo`: free functions, output parameters, a class and a struct.
fn geo() -> ferrobridge::Result<Vec<Check>> {
    let (lat, lon) = HOME;
    let radius = px4::CONSTANTS_RADIUS_OF_EARTH;
    let mut checks = Vec::new();

    // 0.001 degrees north.
    let distance = px4::get_distance_to_next_waypoint(lat, lon, lat + 0.001, lon);
    let arc = radius * 0.001_f64.to_radians();
    checks.push(Check::new("distance", distance, arc, 0.01));

    let bearing = px4::get_bearing_to_next_waypoint(0.0, 0.0, 0.0, 1.0);
    checks.push(Check::new("bearing east", bearing, FRAC_PI_2, 1e-6));

    // C++ `double*` outputs are `&mut f64`.
    let (mut target_lat, mut target_lon) = (0.0, 0.0);
    px4::waypoint_from_heading_and_distance(
        lat,
        lon,
        0.0,
        1000.0,
        &mut target_lat,
        &mut target_lon,
    );
    let north = lat + (1000.0 / radius).to_degrees();
    checks.push(Check::new("waypoint latitude", target_lat, north, 1e-9));
    checks.push(Check::new("waypoint longitude", target_lon, lon, 1e-9));

    // A C++ object, owned by Rust.
    let projection = MapProjection::new_f64_f64_u64(lat, lon, 0)?;
    let (mut x, mut y) = (0.0, 0.0);
    projection.project_f64_f64_mut_f32_mut_f32(lat + 0.001, lon + 0.002, &mut x, &mut y);
    let (mut back_lat, mut back_lon) = (0.0, 0.0);
    projection.reproject(x, y, &mut back_lat, &mut back_lon);
    checks.push(Check::new("projection x", x, arc, 0.05));
    checks.push(Check::new(
        "round trip latitude",
        back_lat,
        lat + 0.001,
        1e-8,
    ));
    checks.push(Check::new(
        "round trip longitude",
        back_lon,
        lon + 0.002,
        1e-8,
    ));

    // A C++ struct with public fields is a plain Rust struct. East of a line that goes north.
    let mut error = crosstrack_error_s {
        past_end: false,
        distance: 0.0,
        bearing: 0.0,
    };
    let code = px4::get_distance_to_line(
        &mut error,
        lat,
        lon + 0.001,
        lat - 0.01,
        lon,
        lat + 0.01,
        lon,
    );
    let east = arc * lat.to_radians().cos();
    checks.push(Check::new("crosstrack result", code, 0.0, 0.0));
    checks.push(Check::new(
        "crosstrack distance",
        error.distance.abs(),
        east,
        0.5,
    ));
    Ok(checks)
}

/// `mathlib`: class templates instantiated for `float`, with state on the C++ side.
fn filter() -> ferrobridge::Result<Vec<Check>> {
    let mut checks = Vec::new();

    // The state moves half of the way with each sample.
    let mut alpha = AlphaFilterf::new_noargs()?;
    alpha.setAlpha(0.5);
    alpha.reset(&0.0);
    alpha.update_f32(&1.0);
    let state = *alpha.update_f32(&1.0);
    checks.push(Check::new("alpha filter", state, 0.75, 1e-6));

    // The derivative of a ramp of 2 per second, sampled at 100 Hz.
    let mut derivative = FilteredDerivativef::new()?;
    derivative.setParameters(0.01, 0.001);
    let mut slope = 0.0;
    for i in 0..200_u16 {
        slope = *derivative.update(&(2.0 * 0.01 * f32::from(i)));
    }
    checks.push(Check::new("derivative of a ramp", slope, 2.0, 1e-2));

    // A constant goes through a low-pass filter unchanged.
    let mut low_pass = LowPassFilter2pf::new_f32_f32(1000.0, 30.0)?;
    let mut output = 0.0;
    for _ in 0..1000 {
        output = low_pass.apply(&1.0);
    }
    checks.push(Check::new("low pass of a constant", output, 1.0, 1e-3));

    // A notch removes a sine wave of its own frequency and leaves a constant alone.
    let mut notch = NotchFilterf::new()?;
    notch.setParameters(1000.0, 50.0, 20.0);
    let mut peak = 0.0_f32;
    for i in 0..2000_u16 {
        let sine = (std::f32::consts::TAU * 50.0 * f32::from(i) / 1000.0).sin();
        let filtered = notch.apply(&sine);
        if i >= 1900 {
            peak = peak.max(filtered.abs());
        }
    }
    let at_zero = notch.getMagnitudeResponse(0.0);
    checks.push(Check::new("notch, 50 Hz sine", peak, 0.0, 1e-2));
    checks.push(Check::new("notch at 0 Hz", at_zero, 1.0, 1e-3));

    // `WelfordMean` has no declared constructor; `new` is C++'s implicit one.
    let mut mean = WelfordMeanf::new()?;
    for value in [1.0, 2.0, 3.0, 4.0, 5.0] {
        mean.update(&value);
    }
    checks.push(Check::new("mean", mean.mean(), 3.0, 1e-6));
    checks.push(Check::new("variance", mean.variance(), 2.5, 1e-6));

    let zero = u8::from(px4::isZero_f32(0.0));
    checks.push(Check::new("isZero", zero, 1.0, 0.0));
    Ok(checks)
}

/// `mathlib`: function templates, instantiated with `[function_templates]` in ferrobridge.toml.
fn templates() -> ferrobridge::Result<Vec<Check>> {
    let mut checks = Vec::new();

    // One template, several types: `math::constrain<float>`, `<double>`, `<int>`.
    checks.push(Check::new(
        "constrain float",
        px4::constrain_f32(1.5, 0.0, 1.0),
        1.0,
        0.0,
    ));
    checks.push(Check::new(
        "constrain int",
        px4::constrain_i32(-5, 0, 10),
        0.0,
        0.0,
    ));
    checks.push(Check::new(
        "radians double",
        px4::radians_f64(180.0),
        PI,
        1e-12,
    ));
    // Two templates named `max`, with two and three parameters.
    checks.push(Check::new(
        "max of three",
        px4::max_f32_f32_f32(1.0, 3.0, 2.0),
        3.0,
        0.0,
    ));
    checks.push(Check::new(
        "count trailing zeros",
        px4::countTrailingZeros(8),
        3.0,
        0.0,
    ));

    // `negate<int16_t>` is PX4's explicit specialization, which maps the limits onto each other;
    // the template's `-value` would give -32767 here.
    let negated = px4::negate_i16(i16::MAX);
    checks.push(Check::new(
        "negate specialization",
        negated,
        i16::MIN.into(),
        0.0,
    ));
    checks.push(Check::new("negate float", px4::negate_f32(2.5), -2.5, 0.0));

    // `math::Utilities`: templates over `matrix::Dcm<T>` and `matrix::Quaternion<T>`.
    // A rotation of 90 degrees about the vertical axis.
    let (sin, cos) = FRAC_PI_4.sin_cos();
    let quaternion = Quaternionf::new_f32_f32_f32_f32(cos, 0.0, 0.0, sin)?;
    let yaw = px4::getEulerYaw_Quaternionf(&quaternion);
    checks.push(Check::new("yaw of a quaternion", yaw, FRAC_PI_2, 1e-6));
    let rotation = Dcmf::new_Quaternionf(&quaternion)?;
    let turned = px4::updateYawInRotMat(0.5, &rotation)?;
    checks.push(Check::new(
        "yaw after update",
        px4::getEulerYaw_Dcmf(&turned),
        0.5,
        1e-6,
    ));
    Ok(checks)
}

/// Runs a command and prints its checks. `Ok(true)` if all of them pass.
fn run(command: i32) -> ferrobridge::Result<bool> {
    let checks = match command {
        1 => geo()?,
        2 => filter()?,
        3 => templates()?,
        _ => {
            let mut checks = geo()?;
            checks.extend(filter()?);
            checks.extend(templates()?);
            checks
        }
    };
    let mut failed = 0;
    for check in &checks {
        let mark = if check.passes() { "ok  " } else { "FAIL" };
        failed += usize::from(!check.passes());
        println!(
            "{mark} {:<24} PX4 {:>16.6}  expected {:>16.6}",
            check.name, check.px4, check.expected
        );
    }
    println!("ferrobridge_demo: {} checks, {failed} failed", checks.len());
    Ok(failed == 0)
}

/// Called by the PX4 command (ferrobridge_demo.cpp). Calls from C++ into Rust are outside ferrobridge;
/// this is the only `unsafe` written by hand. A panic must not reach C++: it would abort `px4`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn ferrobridge_demo_run(command: i32) -> i32 {
    match catch_unwind(|| run(command)) {
        Ok(Ok(true)) => 0,
        Ok(Ok(false)) => 1,
        Ok(Err(error)) => {
            println!("ferrobridge_demo: {error}");
            1
        }
        Err(_) => {
            println!("ferrobridge_demo: the Rust code panicked");
            2
        }
    }
}
