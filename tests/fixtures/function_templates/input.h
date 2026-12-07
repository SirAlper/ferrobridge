// Function templates: bound only when instantiated through `[function_templates]` (M14).
#pragma once

namespace m {

// A function template: not bound without an instantiation.
template <typename T>
T neg(T v) { return -v; }

// An explicit specialization (like PX4's `math::negate<int16_t>`): not bound as a function of its own.
template <>
inline short neg<short>(short v) { return v == -32768 ? 32767 : static_cast<short>(-v); }

// An ordinary function next to them is still bound.
inline int plain(int v) { return v; }

}  // namespace m
