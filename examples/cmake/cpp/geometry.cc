#include "geometry/geometry.h"

#include <stdexcept>

namespace geometry {

Polygon::Polygon(int32_t sides, double side_length) : sides_(sides), side_length_(side_length) {
    if (sides < 3 || sides > MAX_SIDES) {
        throw std::invalid_argument("a polygon needs 3 to " + std::to_string(MAX_SIDES) + " sides");
    }
}

int32_t Polygon::sides() const { return sides_; }

double Polygon::perimeter() const { return sides_ * side_length_ * METERS_PER_UNIT; }

std::string Polygon::name() const { return std::to_string(sides_) + "-gon"; }

double total_length(const double *lengths, uint32_t count) {
    double total = 0.0;
    for (uint32_t i = 0; i < count; ++i) {
        total += lengths[i];
    }
    return total;
}

} // namespace geometry
