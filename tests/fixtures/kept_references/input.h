// 20 ways for C++ to keep a reference it is given (ADR-0014). The numbers are the ones of the plan
// `.claude/plans/adr-0014-kept-references.plan.md`. Called from safe Rust, each of them would be a
// use after free, so none may be bound without an annotation, except the last two: nothing in their
// types shows the global variable (a known limit).
//
// This fixture is never compiled or called.
#pragma once

#include <memory>
#include <string>
#include <string_view>
#include <vector>

namespace kept {

class Source {
public:
    explicit Source(double v);
    ~Source();
    double value() const;

private:
    double v;
};

// 1. The constructor keeps the reference.
class Keeper {
    const double& r;

public:
    explicit Keeper(const double& x) : r(x) {}
    double get() const { return r; }
};

// 2. A setter keeps it.
class Setter {
    const Source* s = nullptr;

public:
    Setter() {}
    void set(const Source& x) { s = &x; }
    double get() const;
};

// 3. In a private base class.
class Base {
protected:
    const Source* s = nullptr;
};
class Derived : private Base {
public:
    Derived() {}
    void set(const Source& x) { s = &x; }
};

// 4. In a member.
class Outer {
    Setter inner;

public:
    Outer() {}
    void set(const Source& x) { inner.set(x); }
};

// 5. In a template instantiation (`RefF64`).
template <typename T> class Ref {
    const T* p = nullptr;

public:
    Ref() {}
    void set(const T& x) { p = &x; }
};

// 6. In a view. Rust passes a temporary `std::string`, so it would always dangle.
class View {
    std::string_view v;

public:
    explicit View(const std::string& s) : v(s) {}
};

// 7. Behind a pointer to a class that cannot be seen.
struct Impl;
class Pimpl {
    std::shared_ptr<Impl> impl;

public:
    Pimpl();
    void set(const Source& x);
};

// 8, 9. In the object a function returns.
std::unique_ptr<Keeper> make_keeper(const double& x);
Keeper make_keeper_by_value(const double& x);

// 10. In another parameter.
void attach(Setter& to, const Source& x);

// 11. The object itself is kept by what the method returns.
class Child {
    const Source* p;

public:
    double get() const;
};
class Parent {
    Source s;

public:
    explicit Parent(double v);
    Child child() const;

    // 20. The object itself is kept in a global variable.
    void publish() const;
};

// 12. The copy constructor copies the kept reference.
class Copied {
    const double& r;

public:
    Copied(const Copied& o) : r(o.r) {}
};

// 13. In a container.
class Bag {
    std::vector<const Source*> all;

public:
    Bag() {}
    void add(const Source& x) { all.push_back(&x); }
};

// 14. A reference that is not `const`.
class MutKeeper {
    Source& s;

public:
    explicit MutKeeper(Source& s) : s(s) {}
};

// 15 to 18. `Shape` itself keeps nothing, but the object may be of a subclass that does.
class Shape {
public:
    Shape() {}
    virtual ~Shape() {}
    virtual void on(const Source& s);
    void notify(const Source& s);
};
std::unique_ptr<Shape> make_plain();
std::unique_ptr<Shape> make_shape(const Source& s);
void feed(Shape& to, const Source& s);

// 19. In a global variable.
void set_default(const Source& x);

// No place: bound without an annotation.
double distance(const Source& a, const Source& b);

} // namespace kept
