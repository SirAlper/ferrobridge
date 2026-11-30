#include "input.h"

namespace own {

Sample::Sample(double value) : value_(value) {}
double Sample::value() const { return value_; }

Buffer::Buffer() : data_(new double[16]), size_(0) {}
Buffer::Buffer(const Buffer& other) : data_(new double[16]), size_(other.size_) {
    for (std::int32_t i = 0; i < size_; ++i) {
        data_[i] = other.data_[i];
    }
}
Buffer::~Buffer() { delete[] data_; }
void Buffer::push(const Sample& sample) { push_value(sample.value()); }
void Buffer::push_value(const double& value) {
    if (size_ < 16) {
        data_[size_++] = value;
    }
}
double Buffer::sum() const {
    double total = 0.0;
    for (std::int32_t i = 0; i < size_; ++i) {
        total += data_[i];
    }
    return total;
}
Buffer Buffer::doubled() const {
    Buffer result(*this);
    for (std::int32_t i = 0; i < result.size_; ++i) {
        result.data_[i] *= 2.0;
    }
    return result;
}

void append(Buffer& to, const Sample& sample) { to.push(sample); }

struct Label::Impl {
    std::string text;
};
Label::Label(const std::string& text) : impl_(new Impl{text}) {}
Label::~Label() { delete impl_; }
std::string Label::text() const { return impl_->text; }

namespace {
class Copying : public Listener {
public:
    explicit Copying(double last) : last_(last) {}
    void on(const Sample& sample) override { last_ = sample.value(); }
    double last() const override { return last_; }

private:
    double last_;
};
} // namespace
std::unique_ptr<Listener> make_listener(const Sample& first) {
    return std::make_unique<Copying>(first.value());
}

Log::Log() : total_(0.0), name_("log") {}
void Log::note(const Sample& sample) { total_ += sample.value() + (name_[0] == 'l' ? 0.0 : 1.0); }
double Log::total() const { return total_; }

Snapshot::Snapshot(double value) : value_(value), unit_("m") {}
double Snapshot::value() const { return unit_[0] == 'm' ? value_ : 0.0; }
Gauge::Gauge(double value) : value_(value) {}
Snapshot Gauge::snapshot() const { return Snapshot(value_); }

Watcher::Watcher() : sample_(nullptr) {}
void Watcher::watch(const Sample& sample) { sample_ = &sample; }
bool Watcher::watching() const { return sample_ != nullptr; }

} // namespace own
