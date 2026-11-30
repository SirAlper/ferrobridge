#pragma once

#include <cstdint>
#include <string>

namespace imp {

// No declared constructor; every member has an initializer.
class Mean {
 public:
  void add(double value) { sum_ += value; ++count_; }
  double mean() const { return count_ == 0 ? 0.0 : sum_ / count_; }

 private:
  double sum_{0.0};
  std::int32_t count_{0};
};

// No initializer: `T()` sets the members to zero.
class Zeroed {
 public:
  std::int32_t value() const noexcept { return value_; }

 private:
  std::int32_t value_;
};

// The compiler may not assume that creating the string member cannot throw anything else.
class Named {
 public:
  std::string name() const { return name_; }

 private:
  std::string name_ = "unnamed";
};

// A class template; instantiated with `[templates]`.
template <typename T>
class Last {
 public:
  void set(const T& value) { value_ = value; }
  T get() const { return value_; }

 private:
  T value_{};
};

// Not default-constructible, for different reasons: no `new` in Rust.
class Deleted {
 public:
  Deleted() = delete;
  std::int32_t value() const { return 1; }
};

class NoDefault {
 public:
  explicit NoDefault(std::int32_t value) : value_(value) {}
  std::int32_t value() const { return value_; }

 private:
  std::int32_t value_;
};

class HoldsNoDefault {
 public:
  std::int32_t value() const { return inner_.value(); }

 private:
  NoDefault inner_;
};

class Interface {
 public:
  virtual ~Interface() = default;
  virtual std::int32_t value() const = 0;
};

class Hidden {
 public:
  std::int32_t value() const { return 1; }

 protected:
  Hidden() = default;
};

// A value type: created from its fields, so it needs no `new`.
struct Point {
  double x;
  double y;
};

}  // namespace imp
