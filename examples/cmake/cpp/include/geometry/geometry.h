#pragma once

#include <cstdint>
#include <string>

#include "geometry/limits.h"
#include "geometry/units.h" // written during the build from units.txt

namespace geometry {

constexpr int32_t API_VERSION = 1;
constexpr int32_t MAX_SIDES = GEOMETRY_MAX_SIDES;
constexpr double METERS_PER_UNIT = GEOMETRY_METERS_PER_UNIT;
/// The value comes from a define of the CMake target.
constexpr int32_t TOLERANCE_PERCENT = GEOMETRY_TOLERANCE_PERCENT;

/// A regular polygon.
class Polygon {
public:
    /// Throws `std::invalid_argument` unless 3 <= sides <= MAX_SIDES.
    Polygon(int32_t sides, double side_length);

    int32_t sides() const;
    GEOMETRY_NODISCARD double perimeter() const;
    std::string name() const;

private:
    int32_t sides_;
    double side_length_;
};

/// The sum of `count` lengths. `ferrobridge.toml` says that `lengths` is a slice.
double total_length(const double *lengths, uint32_t count);

} // namespace geometry
