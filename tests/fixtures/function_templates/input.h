// Function templates: bound only when instantiated through `[function_templates]` (M14).
#pragma once
#include <stdexcept>
namespace m {

// A function template: not bound without an instantiation.
template <typename T>
T neg(T v) { return -v; }

// An explicit specialization (like PX4's `math::negate<int16_t>`): not bound as a function of its own.
template <>
inline short neg<short>(short v) { return v == -32768 ? 32767 : static_cast<short>(-v); }

// An ordinary function next to them is still bound.
inline int plain(int v) { return v; }

// Two templates with the same name and parameter count: each instantiation is its own function.
template <typename T>
T twice(T v) { return v + v; }
template <typename T>
T* twice(T* p) { return p; }

// Two parameters, given in the order of the template's parameter list.
template <typename T, typename U>
T convert(U v) { return static_cast<T>(v); }

// The pattern's `noexcept` is not trusted: a specialization may throw.
template <typename T>
T clamp(T v, const T& lo, const T& hi) noexcept { return v < lo ? lo : (hi < v ? hi : v); }

// A class template used by a function template: tied to its `[templates]` instantiation.
template <typename T>
struct Pair {
    T a;
    T b;
};
template <typename T>
T sum(const Pair<T>& p) { return p.a + p.b; }

// Declared, then defined: one template, instantiated once.
template <typename T>
T square(T v);
template <typename T>
T square(T v) { return v * v; }

// Not bound, each with a reason.
template <typename T>
typename T::value_type first(const T& c) { return c.front(); }
template <typename T>
auto half(T v) -> decltype(v / 2) { return v / 2; }
template <typename... Ts>
int count(Ts...) { return static_cast<int>(sizeof...(Ts)); }
template <int N>
int scale(int v) { return v * N; }

// A member function template: not a namespace-scope template.
struct Widget {
    template <typename T>
    T get() const { return T(); }
};

// `pick<float>(v)` would be ambiguous here; the shim's cast selects each template by its type.
template <typename T>
int pick(T) { return 1; }
template <typename T>
int pick(const T&) { return 2; }

// The exception specification depends on `T`; the specialization for `int` throws.
template <typename T>
T checked(T v) noexcept(sizeof(T) > 4) { return v; }
template <>
inline int checked<int>(int v) {
    if (v < 0) {
        throw std::invalid_argument("negative");
    }
    return v;
}

// A `const` return (like PX4's `math::expo`): part of the function's type, so the shim's cast keeps it.
template <typename T>
const T damp(const T& v, const T& k) { return v * k; }

// Declared only: defined and explicitly instantiated in `impl.cc` (like ArduPilot's `wrap_180`).
template <typename T>
T cube(T v);

}  // namespace m
