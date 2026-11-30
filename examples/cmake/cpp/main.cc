#include <cstdint>

// Defined in Rust (rust/src/lib.rs).
extern "C" int32_t sample_run();

int main() { return sample_run(); }
