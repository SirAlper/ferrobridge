// Definitions outside the class or namespace they belong to.
#pragma once

namespace ool {

class Outer {
public:
    class Arg;
    struct Plain;
    enum Old : int;
    enum class New;
    union Either;
    template <class T> class Templated;

    Outer() {}
    int get() const;
    template <class T> T as() const;
    static int count;

private:
    class Hidden;
};

// Members of `Outer`: reported (or bound) where they are declared, not as `ool::Arg`, `ool::get`...
class Outer::Arg {
public:
    Arg() {}
    int value() const { return 1; }
};
struct Outer::Plain {
    int x;
};
enum Outer::Old : int { A };
enum class Outer::New { B };
union Outer::Either {
    int i;
};
template <class T> class Outer::Templated {
    T x;
};
class Outer::Hidden {};
inline int Outer::get() const { return 1; }
template <class T> T Outer::as() const { return T(); }

// Declared here, defined outside the namespace: still `ool::Later`, `ool::Level`, `ool::twice`.
class Later;
enum class Level : int;
int twice(int x);

} // namespace ool

class ool::Later {
public:
    Later() {}
    int get() const { return 2; }
};
enum class ool::Level : int { Low, High = 5 };
inline int ool::twice(int x) { return 2 * x; }

namespace ool {
Later make_later(Level level, const Later& other);
}
