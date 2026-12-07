#include "input.h"

namespace m {

template <typename T>
T cube(T v) {
    return v * v * v;
}

// The library decides which instantiations exist.
template float cube<float>(float);
template double cube<double>(double);

}  // namespace m
