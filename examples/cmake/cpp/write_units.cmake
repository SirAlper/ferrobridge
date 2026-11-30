# Writes geometry/units.h from units.txt, as a stand-in for a build step that generates headers.
file(STRINGS "${INPUT}" meters_per_unit LIMIT_COUNT 1)
file(WRITE "${OUTPUT}" "#pragma once\n#define GEOMETRY_METERS_PER_UNIT ${meters_per_unit}\n")
