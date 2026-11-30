// Classes that can hold an address but keep nothing they are given. `ferrobridge.toml` says so.
#pragma once

#include <cstdint>
#include <memory>
#include <string>

namespace own {

class Sample {
public:
    explicit Sample(double value);
    double value() const;

private:
    double value_;
};

// Owns its memory behind a plain pointer: `keeps_references = false` for the class.
class Buffer {
public:
    Buffer();
    Buffer(const Buffer& other);
    ~Buffer();
    void push(const Sample& sample);
    void push_value(const double& value);
    double sum() const;
    Buffer doubled() const;

private:
    Buffer& operator=(const Buffer& other) = delete;
    double* data_;
    std::int32_t size_;
};

void append(Buffer& to, const Sample& sample);

// Its implementation copies: `keeps_references = false` for the class.
class Label {
public:
    explicit Label(const std::string& text);
    ~Label();
    std::string text() const;

private:
    struct Impl;
    Impl* impl_;
};

// Handed out as a subclass that copies: `keeps_references = false` covers subclasses.
class Listener {
public:
    virtual ~Listener() {}
    virtual void on(const Sample& sample) = 0;
    virtual double last() const = 0;
};
std::unique_ptr<Listener> make_listener(const Sample& first);

// One parameter: `borrowed`.
class Log {
public:
    Log();
    void note(const Sample& sample);
    double total() const;

private:
    double total_;
    const char* name_;
};

// The object itself: `this = "borrowed"`.
class Snapshot {
public:
    double value() const;

private:
    friend class Gauge;
    explicit Snapshot(double value);
    double value_;
    const char* unit_;
};
class Gauge {
public:
    explicit Gauge(double value);
    Snapshot snapshot() const;

private:
    double value_;
};

// Really keeps its argument: `skip = true`.
class Watcher {
public:
    Watcher();
    void watch(const Sample& sample);
    bool watching() const;

private:
    const Sample* sample_;
};

} // namespace own
